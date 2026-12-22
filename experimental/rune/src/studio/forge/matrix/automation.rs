//! Stopped-playhead edits follow the canonical route controls in the tab ring.
use super::super::editor;
use super::*;
use rizz_engine::{
    automation::{Point, Shape, evaluate},
    forge_node::lanes::Lanes,
};

#[cfg(feature = "workspace-experimental")]
#[path = "automation/curve.rs"]
mod curve;
#[cfg(feature = "workspace-experimental")]
#[path = "automation/precision.rs"]
mod precision;
#[path = "automation/region.rs"]
mod region;

// A shift or scale can empty the playhead bar. In both cases at least one
// point remains after the playhead, so Next is a stable precision stop.
const AFTER_TIME_EDIT: &str = if cfg!(feature = "workspace-experimental") {
    "next"
} else {
    "write"
};

pub(super) fn height(rows: usize) -> f32 {
    if rows == 0 {
        0.
    } else {
        let lines = if cfg!(feature = "workspace-experimental") {
            4.
        } else {
            2.
        };
        MATRIX_SECTION_SPACING + 28. + 36. * lines * rows as f32
    }
}

#[derive(Clone, Copy)]
enum Change {
    Write(f64),
    #[cfg(feature = "workspace-experimental")]
    Segment([Point; 2], Shape),
    Delete,
    Clear,
}

#[derive(Clone, Copy)]
struct Address {
    row: Row,
    session: rizz_core::ProjectId,
    compare: u64,
    revision: u64,
    tick: i64,
}

impl Address {
    fn current(self, s: &Studio) -> bool {
        self.session == s.session_id
            && self.row.current(s)
            && !s.playing
            && !s.record.active()
            && !s.automation.active()
            && s.position.max(0) == self.tick
            && s.song.ctl.document_revision() == self.revision
            && s.forge
                .editor
                .as_ref()
                .is_some_and(|e| !e.dirty() && e.compare.compare_revision() == self.compare)
    }

    fn commit(
        self,
        s: &mut Studio,
        tx: &mut Tx,
        focus: &'static str,
        edit: impl FnOnce(&mut crate::Controller, Target) -> anyhow::Result<()>,
    ) {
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
        s.run(move |ctl| edit(ctl, target));
        if s.notice.is_empty() {
            let changed = s.song.ctl.document_revision() != self.revision;
            if changed && !binding.finish(s) {
                s.notice = "Depth edited · reopen Forge to refresh the editor".into();
            } else if focus == "exact" {
                // Even an unchanged submission retires the input.
                dock::focus(s, tx, format!("forge-deep-matrix.{slot}.depth"));
            } else if changed {
                let key = format!("forge-depth-{slot}-{focus}");
                dock::focus(s, tx, &key);
                tx.scroll_into_view(key);
            }
        }
        tx.instant();
    }

    fn apply(self, s: &mut Studio, tx: &mut Tx, change: Change, action: &'static str) {
        let focus = match (action, change) {
            ("down", Change::Write(v)) if v > -1. => "down",
            ("up", Change::Write(v)) if v < 1. => "up",
            ("exact", _) => "exact",
            #[cfg(feature = "workspace-experimental")]
            (_, Change::Segment(..)) => "segment",
            _ => "write",
        };
        let slot = self.row.slot;
        let tick = self.tick;
        self.commit(s, tx, focus, move |ctl, target| {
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
                #[cfg(feature = "workspace-experimental")]
                (Change::Segment(expected, shape), _) => {
                    let Some((index, pair)) = curve::segment(&points, tick) else {
                        return Ok(());
                    };
                    anyhow::ensure!(pair == expected, "Depth segment changed · review the curve");
                    points[index].shape = shape;
                }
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
    }

    fn bar_button(self, points: &[Point], copy: bool, reason: Option<&str>, dock: &Dock) -> El {
        let (id, name) = if copy {
            ("copy-bar", "Copy bar")
        } else {
            ("move-bar", "Move bar")
        };
        let slot = self.row.slot;
        let tick = self.tick;
        let key = format!("forge-depth-{slot}-{id}");
        let range = crate::Controller::matrix_depth_bar_range(points, tick, copy);
        let active = reason.is_none() && range.is_ok();
        let detail = match (reason, range) {
            (Some(why), _) | (None, Err(why)) => why.to_owned(),
            (None, Ok(range)) => format!(
                "{} depth points · one bar from tick {tick} to the next bar at tick {} · undoable",
                range.len(),
                tick + rizz_core::time::TICKS_PER_BAR
            ),
        };
        let label = format!("Matrix {slot} · {name} · {detail}");
        // 336 px for the point controls, then two 74 px buttons and two gaps.
        let face = fx::button(self.row.t, &key, name, 74., false, active, |_| {})
            .label(label.clone())
            .help(label);
        if !active {
            return face;
        }
        dock.button(face, key, move |s, tx| {
            self.commit(s, tx, AFTER_TIME_EDIT, |ctl, target| {
                ctl.shift_matrix_depth_bar(target, slot as u8, tick, copy)
            });
        })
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
    } else if s.automation.active() {
        Some("Finish the automation pass before editing depth points")
    } else if s.playing || s.record.active() {
        Some("Stop playback to edit depth points")
    } else if draft.dirty() {
        Some("Apply the patch before editing depth points")
    } else if !enabled {
        Some("Depth automation unavailable")
    } else {
        None
    };
    let title = reason.map(str::to_owned).unwrap_or_else(|| {
        format!("Depth automation · tick {tick} · ±1% · Bar starts at playhead")
    });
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
            session: s.session_id,
            compare: s
                .forge
                .editor
                .as_ref()
                .map_or(0, |e| e.compare.compare_revision()),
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
        let bar_reason = reason.or_else(|| {
            (!address.current(s) || manual.is_none())
                .then_some("Finish the current Forge edit first")
        });
        for copy in [true, false] {
            line = line.child(address.bar_button(points, copy, bar_reason, dock));
        }
        body = body.child(line);
        #[cfg(feature = "workspace-experimental")]
        {
            body = body.child(precision::strip(s, address, points, manual, reason, dock));
            // Never present a saved lane as belonging to a different draft
            // route. Playback can still inspect the applied curve read-only.
            let applied = bank.is_some() && !draft.dirty() && address.row.writable(s);
            body = body.child(curve::strip(address, points, applied, bar_reason, dock));
        }
        body = body.child(region::strip(address, points, bar_reason, dock));
    }
    body
}

#[cfg(test)]
#[test]
fn compact_bar_controls_copy_by_keyboard_and_move_by_click() -> anyhow::Result<()> {
    use std::sync::Arc;
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = crate::Controller::create(&folder.path().join("MatrixBars.rizz"))?;
    let mut score = crate::Score::load(&path, true)?;
    let id = score.ctl.add_forge_track("Gold Finch")?;
    score.reindex();
    let mut s = Studio::new(score);
    crate::forge::open_first_editor_matrix(&mut s);
    let mut rt = rune::Runtime::new(
        s,
        |s: &Studio, _: &mut rune::Cx<Studio>| crate::forge::view(s, 516., 1100.),
        (516., 1100.),
        rune::Env::new(true, 1.),
    );
    let ticks = |s: &Studio| {
        let lanes = Lanes::read(s.song.doc().track(id).unwrap()).unwrap();
        lanes.lanes[0]
            .points
            .iter()
            .map(|p| p.tick)
            .collect::<Vec<_>>()
    };
    rt.frame(0.016);
    rt.click("forge-depth-1-write");
    rt.frame(0.016);
    let before = rt.state.song.doc().clone();
    let revision = rt.state.song.ctl.document_revision();
    let copy = "forge-depth-1-copy-bar";
    let move_bar = "forge-depth-1-move-bar";
    let (cx, cy) = rt.find(copy).unwrap();
    let (mx, my) = rt.find(move_bar).unwrap();
    assert!(mx >= cx + 74. && mx + 37. <= 516. && cy == my);
    rt.update(|s, tx| dock::focus(s, tx, copy));
    rt.frame(0.016);
    let enter = rune::KeyEvent::from(Key::Enter);
    rt.key(enter.clone());
    rt.key_up(enter);
    rt.frame(0.016);
    assert_eq!(ticks(&rt.state), [0, 3840]);
    let copied = rt.state.song.doc().clone();
    rt.click(move_bar); // occupied destination
    rt.frame(0.016);
    assert!(Arc::ptr_eq(&copied, rt.state.song.doc()));
    rt.update(|s, tx| {
        s.position = 3840;
        tx.instant();
    });
    rt.frame(0.016);
    rt.click(move_bar);
    rt.frame(0.016);
    assert_eq!(ticks(&rt.state), [0, 7680]);
    assert_eq!(rt.state.song.ctl.document_revision(), revision + 2);
    assert!(rt.state.forge.editor.as_ref().unwrap().current(&rt.state));
    assert!(rt.state.song.ctl.undo()? && Arc::ptr_eq(&copied, rt.state.song.doc()));
    assert!(rt.state.song.ctl.undo()? && Arc::ptr_eq(&before, rt.state.song.doc()));
    Ok(())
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
