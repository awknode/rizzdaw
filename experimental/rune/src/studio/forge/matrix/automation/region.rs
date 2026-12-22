//! The same playhead bar as Copy / Move. Work from the complete stored lane,
//! not the precision strip's small window of neighbouring points.
use super::*;
use crate::Controller;

pub(super) fn strip(address: Address, points: &[Point], reason: Option<&str>, dock: &Dock) -> El {
    let slot = address.row.slot;
    let tick = address.tick;
    let t = address.row.t;
    let range = Controller::matrix_depth_region(points, tick);
    let reason = reason.or_else(|| range.as_ref().err().copied());
    let selected = range.map_or(&[][..], |r| &points[r]);
    let count = selected.len();
    let summary = format!("Matrix {slot} · {count} depth points · one bar from tick {tick}");
    let mut line = row().items_center().gap(4.).child(
        text(format!("Bar · {count} pts"))
            .w(98.)
            .font(CAPTION)
            .color(t.secondary)
            .label(summary.clone())
            .help(reason.unwrap_or("Includes the playhead, excludes the tick one bar later")),
    );
    for (id, name, shape) in [
        ("step-bar", "Step", Shape::Step),
        ("linear-bar", "Linear", Shape::Linear),
        ("curved-bar", "Curved", Shape::Curved),
    ] {
        let key = format!("forge-depth-{slot}-{id}");
        let current = count > 0 && selected.iter().all(|p| p.shape == shape);
        let detail = reason.unwrap_or(if current {
            "All outgoing segments already use this shape"
        } else {
            "Set the outgoing shape of every point, including the last · undoable"
        });
        let label = format!("{summary} · {name} · {detail}");
        let face = fx::button(t, &key, name, 68., current, reason.is_none(), |_| {})
            .label(label.clone())
            .help(label);
        line = line.child(if reason.is_none() {
            dock.button(face, key, move |s, tx| {
                address.commit(s, tx, id, |ctl, target| {
                    ctl.shape_matrix_depth_bar(target, slot as u8, tick, shape)
                });
            })
        } else {
            face
        });
    }
    for (id, name, double, action) in [
        (
            "half-time",
            "½ time",
            false,
            "Halve tick offsets from the playhead · half ticks round up",
        ),
        (
            "double-time",
            "2× time",
            true,
            "Double tick offsets from the playhead",
        ),
    ] {
        let key = format!("forge-depth-{slot}-{id}");
        let blocked =
            reason.or_else(|| Controller::matrix_depth_scale_range(points, tick, double).err());
        let label = format!("{summary} · {action} · {}", blocked.unwrap_or("undoable"));
        let face = fx::button(t, &key, name, 80., false, blocked.is_none(), |_| {})
            .label(label.clone())
            .help(label);
        line = line.child(if blocked.is_none() {
            dock.button(face, key, move |s, tx| {
                address.commit(s, tx, AFTER_TIME_EDIT, |ctl, target| {
                    ctl.scale_matrix_depth_bar(target, slot as u8, tick, double)
                });
            })
        } else {
            face
        });
    }
    line
}

#[cfg(test)]
#[test]
fn compact_depth_region_uses_the_mounted_bar_and_commits_once_per_gesture() -> anyhow::Result<()> {
    use std::sync::Arc;
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = Controller::create(&dir.path().join("Region.rizz"))?;
    let mut score = crate::Score::load(&path, true)?;
    let track = score.ctl.add_forge_track("Gold Finch")?;
    let target = Target {
        track,
        slot: score
            .doc()
            .track(track)
            .unwrap()
            .native_instrument()
            .unwrap()
            .id,
        revision: score.ctl.document_revision(),
    };
    let point = |tick, value| Point {
        tick,
        value,
        shape: Shape::Linear,
    };
    let boundary = point(3840, -1.);
    score.ctl.edit_matrix_depth(
        target,
        1,
        vec![point(0, -0.5), point(960, 0.25), point(1920, 1.), boundary],
    )?;
    score.reindex();
    let mut s = Studio::new(score);
    crate::forge::open_first_editor_matrix(&mut s);
    let mut rt = rune::Runtime::new(
        s,
        |s: &Studio, _: &mut rune::Cx<Studio>| crate::forge::view(s, 516., 1100.),
        (516., 1100.),
        rune::Env::new(true, 1.),
    );
    let points = |s: &Studio| {
        Lanes::read(s.song.doc().track(track).unwrap())
            .unwrap()
            .lanes[0]
            .points
            .clone()
    };
    let original = rt.state.song.doc().clone();
    let revision = rt.state.song.ctl.document_revision();
    let curved = "forge-depth-1-curved-bar";
    let double = "forge-depth-1-double-time";
    let press = |rt: &mut rune::Runtime<Studio>| {
        let enter = rune::KeyEvent::from(Key::Enter);
        rt.key(enter.clone());
        rt.key_up(enter);
        rt.frame(0.016);
    };
    rt.frame(0.016);
    let (x, _) = rt.find(double).unwrap();
    assert!(x + 40. <= 516.);
    rt.click(double); // would land on the next bar's first point
    rt.frame(0.016);
    rt.update(|s, tx| dock::focus(s, tx, curved));
    rt.frame(0.016);
    rt.state.position = 1; // seek after mounting, before the next frame
    press(&mut rt);
    rt.update(|s, tx| {
        s.position = 0;
        s.playing = true;
        tx.instant();
    });
    rt.frame(0.016);
    rt.click("forge-depth-1-half-time");
    rt.frame(0.016);
    assert!(Arc::ptr_eq(&original, rt.state.song.doc()));
    rt.update(|s, tx| {
        s.playing = false;
        tx.instant();
    });
    rt.frame(0.016);
    rt.update(|s, tx| dock::focus(s, tx, curved));
    rt.frame(0.016);
    press(&mut rt);
    let shaped = rt.state.song.doc().clone();
    let mut expected = vec![point(0, -0.5), point(960, 0.25), point(1920, 1.), boundary];
    for p in &mut expected[..3] {
        p.shape = Shape::Curved;
    }
    assert_eq!(points(&rt.state), expected);
    press(&mut rt); // already curved, no extra history
    assert!(Arc::ptr_eq(&shaped, rt.state.song.doc()));
    rt.click("forge-depth-1-half-time");
    rt.frame(0.016);
    expected[1].tick = 480;
    expected[2].tick = 960;
    assert_eq!(points(&rt.state), expected);
    assert_eq!(rt.state.song.ctl.document_revision(), revision + 2);
    assert!(rt.state.forge.editor.as_ref().unwrap().current(&rt.state));
    assert!(rt.state.song.ctl.undo()? && Arc::ptr_eq(&shaped, rt.state.song.doc()));
    assert!(rt.state.song.ctl.undo()? && Arc::ptr_eq(&original, rt.state.song.doc()));
    Ok(())
}
