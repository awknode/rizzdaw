//! Stopped-playhead edits follow the canonical route controls in the tab ring.
use super::super::editor;
use super::*;
use rizz_engine::{
    automation::{Point, Shape, evaluate},
    forge_node::lanes::Lanes,
};

#[cfg(feature = "workspace-experimental")]
#[path = "automation/precision.rs"]
mod precision;

pub(super) fn height(rows: usize) -> f32 {
    if rows == 0 {
        0.
    } else {
        let lines = if cfg!(feature = "workspace-experimental") {
            2.
        } else {
            1.
        };
        MATRIX_SECTION_SPACING + 28. + 36. * lines * rows as f32
    }
}

#[derive(Clone, Copy)]
enum Change {
    Write(f64),
    Delete,
    Clear,
}

#[derive(Clone, Copy)]
struct Address {
    row: Row,
    revision: u64,
    tick: i64,
}

impl Address {
    fn current(self, s: &Studio) -> bool {
        self.row.current(s)
            && !s.playing
            && !s.record.active()
            && s.position.max(0) == self.tick
            && s.song.ctl.document_revision() == self.revision
            && s.forge.editor.as_ref().is_some_and(|e| !e.dirty())
    }

    fn apply(self, s: &mut Studio, tx: &mut Tx, change: Change, action: &'static str) {
        if tx.key_repeat() || !self.current(s) {
            return;
        }
        let Ok(Some(binding)) = editor::prepare_binding(s) else {
            return;
        };
        let target = Target {
            revision: self.revision,
            ..self.row.target
        };
        let slot = self.row.slot;
        let tick = self.tick;
        s.run(move |ctl| {
            let track = ctl
                .project()
                .track(target.track)
                .ok_or_else(|| anyhow::anyhow!("Missing Forge track"))?;
            let bank = Lanes::read(track).map_err(anyhow::Error::msg)?;
            let key = format!("forge.matrix.{slot}.depth");
            let mut points = bank
                .lanes
                .into_iter()
                .find(|l| l.target == key)
                .map(|l| l.points)
                .unwrap_or_default();
            let at = points.binary_search_by_key(&tick, |p| p.tick);
            match (change, at) {
                (Change::Write(value), Ok(i)) => points[i].value = value,
                (Change::Write(value), Err(i)) => points.insert(
                    i,
                    Point {
                        tick,
                        value,
                        shape: Shape::Linear,
                    },
                ),
                (Change::Delete, Ok(i)) => {
                    points.remove(i);
                }
                (Change::Delete, Err(_)) => return Ok(()),
                (Change::Clear, _) => points.clear(),
            }
            ctl.edit_matrix_depth(target, slot as u8, points)
        });
        if s.notice.is_empty() {
            let changed = s.song.ctl.document_revision() != self.revision;
            if changed && !binding.finish(s) {
                s.notice = "Depth edited · reopen Forge to refresh the editor".into();
            } else if action == "exact" {
                // Even an unchanged submission retires the input.
                dock::focus(s, tx, format!("forge-deep-matrix.{slot}.depth"));
            } else if changed {
                let field = match (action, change) {
                    ("down", Change::Write(v)) if v > -1. => "down",
                    ("up", Change::Write(v)) if v < 1. => "up",
                    _ => "write",
                };
                let focus = format!("forge-depth-{slot}-{field}");
                dock::focus(s, tx, &focus);
                tx.scroll_into_view(focus);
            }
        }
        tx.instant();
    }
}

pub(super) fn view(
    s: &Studio,
    draft: &Draft,
    t: Tokens,
    w: f32,
    enabled: bool,
    dock: &Dock,
    view: &MatrixSectionView,
) -> El {
    let target = draft.target();
    let tick = s.position.max(0);
    let revision = s.song.ctl.document_revision();
    let bank = s
        .song
        .doc()
        .track(target.track)
        .filter(|track| rizz_engine::forge_score::live_midi(track))
        .and_then(|track| Lanes::read(track).ok());
    let reason = if bank.is_none() {
        Some("Depth automation needs editable Forge MIDI")
    } else if s.playing || s.record.active() {
        Some("Stop playback to edit depth points")
    } else if draft.dirty() {
        Some("Apply the patch before editing depth points")
    } else if !enabled {
        Some("Depth automation unavailable")
    } else {
        None
    };
    let title = reason
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Depth automation · tick {tick} · ±1% per step"));
    let mut body = col()
        .size(w, height(view.rows.len()) - MATRIX_SECTION_SPACING)
        .gap(6.)
        .child(
            text(title)
                .font(CAPTION)
                .color(t.accent)
                .key("forge-depth-status"),
        );
    for route in &view.rows {
        let slot = route.slot;
        let address = Address {
            row: Row {
                target,
                revision: draft.edit_revision(),
                slot,
                t,
                enabled,
            },
            revision,
            tick,
        };
        let key = format!("matrix.{slot}.depth");
        let manual = draft.plain(&key);
        let target_key = format!("forge.{key}");
        let points = bank
            .as_ref()
            .and_then(|b| b.lanes.iter().find(|l| l.target == target_key))
            .map_or(&[][..], |l| l.points.as_slice());
        let at = points.binary_search_by_key(&tick, |p| p.tick).is_ok();
        let value = evaluate(points, tick).or(manual);
        let label = value.map_or_else(
            || format!("{slot:02}  —"),
            |v| format!("{slot:02}  {:+.1}%", v * 100.),
        );
        let mut line = row().items_center().gap(4.).child(
            text(label)
                .w(98.)
                .font(NUMBER)
                .color(if at { t.accent } else { t.secondary })
                .help(format!(
                    "Matrix {slot} · {} points · lane replaces manual depth during playback",
                    points.len()
                )),
        );
        let current = value.unwrap_or_default();
        for (id, name, width, action, allowed, help) in [
            (
                "down",
                "−",
                28.,
                Change::Write((current - 0.01).max(-1.)),
                current > -1.,
                "Write one percentage point lower",
            ),
            (
                "up",
                "+",
                28.,
                Change::Write((current + 0.01).min(1.)),
                current < 1.,
                "Write one percentage point higher",
            ),
            (
                "write",
                if at { "Reset" } else { "Write" },
                56.,
                Change::Write(manual.unwrap_or_default()),
                true,
                "Write the applied manual depth at the playhead",
            ),
            (
                "delete",
                "Delete",
                58.,
                Change::Delete,
                at,
                "Delete only this point",
            ),
            (
                "clear",
                "Clear",
                48.,
                Change::Clear,
                !points.is_empty(),
                "Clear this lane before changing the route · undoable",
            ),
        ] {
            let key = format!("forge-depth-{slot}-{id}");
            let active = reason.is_none() && allowed && manual.is_some();
            let button = fx::button(t, &key, name, width, id == "write" && at, active, |_| {})
                .label(format!("Matrix {slot} · {help} · tick {tick}"))
                .help(reason.unwrap_or(help));
            line = line.child(if active {
                dock.button(button, key, move |s, tx| address.apply(s, tx, action, id))
            } else {
                button
            });
        }
        body = body.child(line);
        #[cfg(feature = "workspace-experimental")]
        {
            body = body.child(precision::strip(s, address, points, manual, reason, dock));
        }
    }
    body
}

#[cfg(test)]
#[test]
fn matrix_depth_writes_two_ticks_and_clears_without_losing_editor() -> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = crate::Controller::create(&folder.path().join("Depth.rizz"))?;
    let mut score = crate::Score::load(&path, true)?;
    let id = score.ctl.add_forge_track("Gold Finch")?;
    score.reindex();
    let mut s = Studio::new(score);
    crate::forge::open_first_editor_matrix(&mut s);
    let mut rt = rune::Runtime::new(
        s,
        |s: &Studio, _: &mut rune::Cx<Studio>| crate::forge::view(s, 960., 840.),
        (960., 840.),
        rune::Env::new(true, 1.),
    );
    let lanes = |s: &Studio| Lanes::read(s.song.doc().track(id).unwrap()).unwrap().lanes;
    rt.frame(0.016);
    rt.click("forge-depth-1-write");
    rt.frame(0.016);
    let first = lanes(&rt.state)[0].points[0];
    assert_eq!(first.tick, 0);
    for field in ["source", "via", "dest", "route"] {
        rt.click(&format!("forge-matrix-1-{field}"));
        rt.frame(0.016);
        assert!(rt.state.notice.contains("Clear Matrix 1 depth automation"));
        assert!(!rt.state.forge.editor.as_ref().unwrap().dirty());
    }
    rt.update(|s, tx| {
        s.position = 960;
        tx.instant();
    });
    rt.frame(0.016);
    rt.click("forge-depth-1-down");
    rt.frame(0.016);
    let bank = lanes(&rt.state);
    assert_eq!(bank[0].points.len(), 2);
    assert_eq!(bank[0].points[1].tick, 960);
    assert!((bank[0].points[1].value - first.value + 0.01).abs() < 1e-7);
    rt.click("forge-depth-1-delete");
    rt.frame(0.016);
    assert_eq!(lanes(&rt.state)[0].points, vec![first]);
    rt.click("forge-depth-1-clear");
    rt.frame(0.016);
    assert!(lanes(&rt.state).is_empty());
    assert!(rt.state.forge.editor.as_ref().unwrap().current(&rt.state));
    Ok(())
}
