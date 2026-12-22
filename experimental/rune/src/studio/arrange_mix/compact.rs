//! Mount the Compose Notes adapter at its minimum, independent of window chrome.
use super::*;
use crate::{Score, art::arrange_mix, layout::BottomTab, workspace};
use rizzdaw_cli::Staging;
use rune::{Cx, Env, Key, KeyEvent, Runtime};

fn settle(rt: &mut Runtime<Studio>) {
    rt.settle_all();
    rt.frame(1. / 60.);
}

fn focused_at(rt: &Runtime<Studio>, tick: i64) {
    assert_eq!(rt.presented_focus_key(), Some("notes-grid"));
    let clip = current(&rt.state).unwrap();
    let selected = selected_note_index(&rt.state, clip).expect("selected attack");
    assert_eq!(
        Controller::midi_grid(clip).unwrap().notes[selected].start,
        tick
    );
}

fn arrow(rt: &mut Runtime<Studio>, key: Key, tick: i64) {
    let event = KeyEvent::from(key);
    rt.key(event.clone());
    rt.key_up(event);
    settle(rt);
    focused_at(rt, tick);
}

fn geometry(rt: &Runtime<Studio>, expected: Option<(&str, &str)>) -> [[f32; 4]; 2] {
    let elements = rt.elements();
    let find = |key: &str| {
        elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
    };
    let rect = |key: &str| find(key).unwrap_or_else(|| panic!("missing {key}")).rect;
    let grid = rect("notes-grid");
    let lane = rect("notes-velocity-lane");
    let strip = rect("notes-new-velocity-1");
    assert!(grid[3] >= 48. && grid[1] + grid[3] <= lane[1]);
    assert!(lane[3] >= 30. && lane[1] + lane[3] < strip[1]);
    assert!(strip[1] + strip[3] <= 260.);
    if let Some((face, detail)) = expected {
        let cue = find("compose-notes-mix").expect("visible mix cue");
        assert_eq!(cue.text.as_deref(), Some(face));
        assert!(cue.label.as_deref().unwrap().contains(detail));
        assert!(!cue.focusable);
        let [x, y, w, h] = cue.rect;
        let nav = rect("notes-prev-bar");
        assert!(x >= 0. && w > 0. && h > 0.);
        assert!(nav[1] + nav[3] <= y && y + h <= grid[1]);
        assert!(x + w <= rect("notes-ruler-0")[0]);
    } else {
        assert!(find("compose-notes-mix").is_none());
    }
    [grid, lane]
}

#[test]
fn minimum_compose_roll_keeps_velocity_and_focused_arrows_across_mute() -> anyhow::Result<()> {
    let dir = Staging::new(&std::env::temp_dir())?;
    let path = Controller::create(&dir.path().join("Compact.rizz"))?;
    let mut song = Score::load(&path, true)?;
    let other = song.doc().tracks()[0].id();
    let id = song.ctl.add_forge_track("Gold Finch")?;
    for (start, pitch) in [(0, 60), (480, 64)] {
        let clip = song.doc().track(id).unwrap().clips()[0].clone();
        song.ctl.insert_note(&clip, start, pitch, 240, 100)?;
    }
    song.reindex();
    let mut s = Studio::new(song);
    s.switch(Page::Arrange);
    s.layout = Default::default();
    s.layout.bottom_open = true;
    s.layout.bottom_tab = BottomTab::Editor;
    s.select_clip(1, 0);
    workspace::open(&mut s);
    let first = format!("notes-cell-{}-60-0", current(&s).unwrap().id());
    let mut rt = Runtime::new(
        s,
        |s: &Studio, _: &mut Cx<Studio>| {
            let p = Palette::new(s.style, 760., 260., 1.);
            arrange_mix::notes(s, &p, 760., 260.)
        },
        (760., 260.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    settle(&mut rt);
    rt.click(&first);
    settle(&mut rt);
    focused_at(&rt, 0);
    let before = geometry(&rt, None);
    rt.update(|s, _| s.run(|c| c.set_mute(id, true)));
    settle(&mut rt);
    assert_eq!(geometry(&rt, Some(("Muted", "Unmute in Mixer"))), before);
    focused_at(&rt, 0);
    arrow(&mut rt, Key::Right, 480);
    rt.update(|s, _| s.run(|c| c.set_mute(id, false)));
    settle(&mut rt);
    assert_eq!(geometry(&rt, None), before);
    focused_at(&rt, 480);
    arrow(&mut rt, Key::Left, 0);
    rt.update(|s, _| s.run(|c| c.set_solo(other, true)));
    settle(&mut rt);
    assert_eq!(
        geometry(&rt, Some(("Solo cut", "Excluded by solo"))),
        before
    );
    arrow(&mut rt, Key::Right, 480);
    Ok(())
}
