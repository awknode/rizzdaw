//! RW13b: mount the actual docked editor at the measured Compose pane size.
use crate::{Controller, Score, Studio, forge, workspace};
use rizz_vm::forge::envelope::{envelope_adsr_required_height, envelope_adsr_view};
use rizzdaw_rune::controller::MidiNote;
use rune::{Cx, Env, Key, KeyEvent, Runtime};

const PANE: (f32, f32) = (960., 473.4375);

fn key(rt: &mut Runtime<Studio>, key: Key) {
    let event = KeyEvent::from(key);
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.016);
}

fn check_readouts(rt: &Runtime<Studio>) -> String {
    let scene = rt.elements();
    let find = |key: &str| {
        scene
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    };
    let draft = &rt.state.forge.editor.as_ref().unwrap().draft;
    let width = find("forge-adsr1-preview").rect[2];
    let view = envelope_adsr_view(draft, 1, width, envelope_adsr_required_height(true)).unwrap();
    for cv in view.adsr_controls.iter().chain(&view.curve_controls) {
        let [left, top, w, h] = find(&format!("forge-tile-{}", cv.key)).rect;
        let readout = find(&format!("forge-readout-{}", cv.key));
        assert_eq!(readout.text.as_deref(), Some(cv.value_text.as_str()));
        // Source text alone also passed with a painted "200.…". Require space
        // for a full value plus gutters, without shrinking the knob target.
        let [x, y, rw, rh] = readout.rect;
        assert!(
            w >= 96. && left + w <= PANE.0 && top + h <= PANE.1,
            "{}: {w}",
            cv.key
        );
        assert!(x >= left + 4. && x + rw <= left + w - 4. && y + rh <= top + h + 1.);
        let [_, _, kw, kh] = find(&format!("forge-deep-{}", cv.key)).rect;
        assert!(kw >= 56. && kh >= 56.);
    }
    let [rx, ry, rw, rh] = find("forge-adsr1-reset").rect;
    let hint = find("forge-adsr-retrigger-hint");
    let [x, y, w, h] = hint.rect;
    assert_eq!(hint.text.as_deref(), Some(view.retrigger_text.as_str()));
    assert!(rw >= 96. && rx + rw <= PANE.0 && ry + rh <= y);
    assert!(w >= 460. && h >= 32. && x + w <= PANE.0 && y + h <= PANE.1);
    view.retrigger_text
}

#[test]
fn compose_env1_readouts_fit_and_follow_exact_entry_and_retrigger() -> anyhow::Result<()> {
    let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = Controller::create(&folder.path().join("Envelope.rizz"))?;
    let mut song = Score::load(&path, true)?;
    let track = song.ctl.add_forge_track("Gold Finch")?;
    song.ctl.record_midi(
        track,
        0,
        vec![MidiNote {
            start: 0,
            duration: 960,
            key: 48,
            velocity: 100,
        }],
    )?;
    song.reindex();
    let mut s = Studio::new(song);
    s.layout = Default::default();
    workspace::capture(&mut s);
    forge::stop_audition(&mut s);
    assert!(workspace::mounted(&s, workspace::Panel::Forge));
    let mut rt = Runtime::new(
        s,
        |s: &Studio, _: &mut Cx<Studio>| forge::view(s, PANE.0, PANE.1),
        PANE,
        Env::new(true, 1.),
    );
    rt.frame(0.016);
    rt.update(|s, tx| forge::dock::focus(s, tx, "forge-deep-env1.decay"));
    rt.frame(0.016);
    key(&mut rt, Key::Enter);
    rt.frame(0.016);
    assert_eq!(rt.presented_focus_key(), Some("forge-entry-env1.decay"));
    key(&mut rt, Key::Text("200.1 ms".into()));
    key(&mut rt, Key::Enter);
    rt.settle_all();
    assert_eq!(rt.presented_focus_key(), Some("forge-editor"));
    assert!(rt.elements().iter().any(|e| !e.exiting
        && e.key.as_deref() == Some("forge-readout-env1.decay")
        && e.text.as_deref() == Some("200.1 ms")));
    let hint = check_readouts(&rt);
    rt.click("forge-deep-env1.retrigger-forward");
    rt.settle_all();
    assert_ne!(check_readouts(&rt), hint);
    rt.click("forge-adsr1-reset");
    rt.settle_all();
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some("forge-adsr1-reset") && e.disabled)
    );
    Ok(())
}
