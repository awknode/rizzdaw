use super::*;
use rizz_core::engine_api::MeterFrame;
use rune::{Cx, Env, Runtime};
use std::path::Path;

fn mixer() -> anyhow::Result<(Runtime<Studio>, TrackId)> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow/Afterglow.rizz.json");
    let mut s = Studio::new(crate::score::Score::load(&path, true)?);
    let id = s.song.doc().tracks()[0].id();
    s.mix.detail.open = true;
    s.mix.cursor = Some(MixerStrip::Track(id));
    let rt = Runtime::new(
        s,
        |s: &Studio, _: &mut Cx<Studio>| crate::mix::view(s, 1100., 430.),
        (1100., 430.),
        Env::new(true, 1.),
    );
    Ok((rt, id))
}

fn drain(rt: &mut Runtime<Studio>, id: TrackId, peaks: [f32; 2], rms: [f32; 2]) {
    rt.update(|s, _| {
        let f = s.frame.get_or_insert_with(Telemetry::default);
        f.meter_serial += 1;
        let reading = MeterFrame {
            target: MeterTarget::Track(id),
            peak_l: peaks[0],
            peak_r: peaks[1],
            rms_l: rms[0],
            rms_r: rms[1],
        };
        f.tracks.insert(id, reading);
        f.master = Some(MeterFrame {
            target: MeterTarget::Master,
            ..reading
        });
    });
    rt.frame(0.016);
}

fn field(rt: &Runtime<Studio>, suffix: &str) -> String {
    let key = format!("mix-detail-{suffix}");
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
        .and_then(|e| e.text)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn strip_key(s: &Studio, id: TrackId) -> String {
    format!(
        "mix-{}-{}-{id}",
        s.session_id,
        s.song.ctl.document_revision()
    )
}

#[test]
fn narrow_bank_follows_focus_expires_and_resets_only_the_selected_pair() -> anyhow::Result<()> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow/Afterglow.rizz.json");
    let s = Studio::new(crate::score::Score::load(&path, true)?);
    let doc = s.song.doc().clone();
    let first = doc.tracks()[0].id();
    let next = doc.tracks()[1].id();
    let a = format!("wui-nst-{}", strip_key(&s, first));
    let b = format!("wui-nst-{}", strip_key(&s, next));
    let mut rt = Runtime::new(
        s,
        |s, _| crate::mix::view(s, 680., 180.),
        (680., 180.),
        Env::new(true, 1.),
    );
    let rect = |rt: &Runtime<Studio>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap()
            .rect
    };
    let mark = |rt: &Runtime<Studio>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .and_then(|e| e.text)
    };
    let press = |rt: &mut Runtime<Studio>, key| {
        let event = rune::KeyEvent::from(key);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    };
    drain(&mut rt, first, [1.25, 0.25], [0.5, 0.1]);
    drain(&mut rt, next, [0.25, 1.5], [0.1, 0.5]);
    let bank = rect(&rt, "mix-bank");
    let master = rect(&rt, "mix-strip-master");
    let channel = rect(&rt, &format!("mix-strip-{first}"));
    rt.click(&format!("mix-select-{first}"));
    rt.frame(0.016);
    press(&mut rt, Key::Text("d".into()));
    assert_eq!(rect(&rt, "mix-bank"), bank);
    assert_eq!(rect(&rt, "mix-strip-master"), master);
    assert_eq!(rect(&rt, &format!("mix-strip-{first}")), channel);
    assert_eq!(rect(&rt, &format!("{a}-r-fill"))[3], 12.);
    assert_eq!(rect(&rt, &format!("{b}-r-fill"))[3], 48.);
    assert_eq!(
        mark(&rt, &format!("{a}-tap")).as_deref(),
        Some("Post-fader")
    );
    assert!(rt.find(&format!("{a}-reset")).is_some());
    assert!(rt.find(&format!("{b}-reset")).is_none());
    press(&mut rt, Key::Right);
    assert_eq!(rt.state.mix.cursor, Some(MixerStrip::Track(next)));
    assert!(rt.find(&format!("{a}-reset")).is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("mix-bank"))
    );
    drain(&mut rt, next, [0., 0.], [0., 0.]);
    assert_eq!(mark(&rt, &format!("{b}-state")).as_deref(), Some("silence"));
    rt.click(&format!("{b}-reset"));
    rt.frame(0.016);
    assert!(!rt.state.mix.meters.borrow().buses[&Some(next)].clipped());
    assert!(rt.state.mix.meters.borrow().buses[&Some(first)].clipped());
    assert!(rt.state.mix.meters.borrow().buses[&None].clipped());
    assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
    rt.update(|s, tx| {
        s.mix.meters.get_mut().last.as_mut().unwrap().1 -= std::time::Duration::from_secs(1);
        tx.instant();
    });
    rt.frame(0.016);
    assert_eq!(mark(&rt, &format!("{b}-state")).as_deref(), Some("stale"));
    drain(&mut rt, next, [f32::NAN, 0.], [0., 0.]);
    assert_eq!(mark(&rt, &format!("{b}-state")).as_deref(), Some("missing"));
    assert!(rt.find(&format!("{b}-tap")).is_none());
    assert!(rt.find(&format!("{b}-pair")).is_none());
    press(&mut rt, Key::Down);
    assert!(rt.find(&format!("mix-precision-pan-{next}")).is_some());
    assert!(rt.find(&format!("mix-volume-{next}")).is_some());
    Ok(())
}

#[test]
fn shared_strip_uses_the_header_latch_and_preserves_bank_geometry() -> anyhow::Result<()> {
    let (mut rt, id) = mixer()?;
    let doc = rt.state.song.doc().clone();
    let prefix = format!("wui-stm-{}", strip_key(&rt.state, id));
    let fader = format!("mix-volume-{id}");
    rt.state.mix.detail.open = false;
    drain(&mut rt, id, [1.25, 1.], [0.5, 0.25]);
    let before = rt.find(&fader).unwrap();
    assert!(rt.find("mix-detail-strip").is_none());
    rt.click("mix-detail-toggle");
    drain(&mut rt, id, [0.5, 0.25], [0.25, 0.125]);
    assert_eq!(rt.find(&fader), Some(before));
    assert!(rt.find(&format!("{prefix}-l-clip")).is_some());
    assert!(rt.find(&format!("{prefix}-r-clip")).is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("L -6.0 dBFS R -12.0 dBFS"))
    );
    rt.click(&format!("{prefix}-clip-reset"));
    rt.frame(0.016);
    assert_eq!(field(&rt, "hold-L"), "Hold -6.0 dBFS");
    assert_eq!(rt.state.mix.detail.ui.gesture_seq, 1);
    assert!(!rt.state.mix.meters.borrow().buses[&Some(id)].clipped());
    assert!(rt.state.mix.meters.borrow().buses[&None].clipped());
    assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
    drain(&mut rt, id, [0., f32::NAN], [0., 0.]);
    assert!(rt.find(&format!("{prefix}-unavail")).is_some());
    rt.update(|s, _| s.mix.cursor = Some(MixerStrip::Master));
    rt.frame(0.016);
    assert!(rt.find("mix-detail-strip").is_none());
    Ok(())
}

#[test]
fn shared_strip_ages_the_same_drain_and_escapes_to_the_bank() -> anyhow::Result<()> {
    let (mut rt, id) = mixer()?;
    let prefix = format!("wui-stm-{}", strip_key(&rt.state, id));
    drain(&mut rt, id, [0.0001, 1.2], [0., 0.3]);
    assert!(rt.find(&format!("{prefix}-r-clip")).is_some());
    // The existing meter's -60 dB floor cannot supply a truthful linear pair.
    assert!(rt.find(&format!("{prefix}-l-held")).is_none());
    assert!(rt.find(&format!("{prefix}-r-held")).is_none());
    rt.update(|s, tx| {
        let (_, received) = s.mix.meters.get_mut().last.as_mut().unwrap();
        *received -= std::time::Duration::from_secs(1);
        tx.focus(prefix.clone(), false);
        tx.instant();
    });
    rt.frame(0.016);
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Stale · ")))
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(prefix.as_str()))
    );
    rt.key(rune::KeyEvent::from(Key::Escape));
    rt.frame(0.016);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("mix-bank"))
    );
    Ok(())
}

#[test]
fn shared_strip_commits_once_and_rejects_stale_or_busy_actions() -> anyhow::Result<()> {
    use crate::workspace_ui::strip_meter::{StripMeterAction, StripMeterHost};
    let (mut rt, id) = mixer()?;
    rt.state.song.ctl.set_volume(id, -6.)?;
    rt.state.song.ctl.set_pan(id, 0.4)?;
    drain(&mut rt, id, [0., 0.], [0., 0.]);
    let start = rt.state.song.doc().clone();
    let key = strip_key(&rt.state, id);
    rt.click(&format!("wui-stm-{key}-gain-up"));
    rt.frame(0.016);
    assert_eq!(
        rt.state.song.doc().track(id).unwrap().volume_db().get(),
        -5.9
    );
    let after_gain = rt.state.song.doc().clone();
    rt.state
        .strip_meter_intent(StripMeterAction::CenterPan { key });
    assert!(Arc::ptr_eq(&after_gain, rt.state.song.doc()));
    let key = strip_key(&rt.state, id);
    rt.click(&format!("wui-stm-{key}-pan-center"));
    rt.frame(0.016);
    assert_eq!(rt.state.song.doc().track(id).unwrap().pan(), 0.);
    assert!(rt.state.song.ctl.undo()?);
    assert!(Arc::ptr_eq(&after_gain, rt.state.song.doc()));
    assert!(rt.state.song.ctl.undo()?);
    assert!(Arc::ptr_eq(&start, rt.state.song.doc()));
    let key = strip_key(&rt.state, id);
    rt.state.mix.popup = Some(RoutingPopup::AddReturn);
    rt.state
        .strip_meter_intent(StripMeterAction::CenterPan { key: key.clone() });
    rt.state.mix.popup = None;
    rt.state.lost = true;
    rt.state
        .strip_meter_intent(StripMeterAction::CenterPan { key });
    assert!(Arc::ptr_eq(&start, rt.state.song.doc()));
    Ok(())
}

#[test]
fn muted_track_keeps_asymmetric_readings_and_full_scale_units() -> anyhow::Result<()> {
    let (mut rt, id) = mixer()?;
    rt.state.song.ctl.set_mute(id, true)?;
    assert!(rt.state.song.doc().track(id).unwrap().mute());
    drain(&mut rt, id, [1.25, 0.25], [0.5, 0.0001]);
    for (key, expected) in [
        ("status", "MUTED · dBFS"),
        ("peak-L", "Peak +1.9 dBFS"),
        ("peak-R", "Peak -12.0 dBFS"),
        ("rms-L", "RMS -6.0 dBFS"),
        ("rms-R", "RMS -80.0 dBFS"),
        ("hold-L", "Hold +1.9 dBFS"),
        ("hold-R", "Hold -12.0 dBFS"),
        ("gr", "GR no reading"),
    ] {
        assert_eq!(field(&rt, key), expected);
    }
    rt.update(|s, _| s.mix.cursor = Some(MixerStrip::Master));
    rt.frame(0.016);
    assert_eq!(field(&rt, "status"), "METER · dBFS");
    Ok(())
}

#[test]
fn missing_side_is_not_silence_or_a_stale_stereo_hold() -> anyhow::Result<()> {
    let (mut rt, id) = mixer()?;
    drain(&mut rt, id, [1., 0.5], [0.5, 0.25]);
    assert_eq!(field(&rt, "peak-L"), "Peak +0.0 dBFS");
    assert!(rt.find("mix-detail-reset").is_some());
    drain(&mut rt, id, [0., f32::NAN], [-1., 0.]);
    assert_eq!(field(&rt, "peak-L"), "Peak -inf dBFS");
    assert_eq!(field(&rt, "peak-R"), "Peak no reading");
    assert_eq!(field(&rt, "rms-L"), "RMS no reading");
    assert_eq!(field(&rt, "rms-R"), "RMS -inf dBFS");
    // The shared latch only observes complete stereo peak pairs.
    for key in ["hold-L", "hold-R"] {
        assert_eq!(field(&rt, key), "Hold no reading");
    }
    assert!(rt.find("mix-detail-reset").is_none());
    Ok(())
}

#[test]
fn reset_press_cannot_follow_a_new_strip_but_accepts_a_new_drain() -> anyhow::Result<()> {
    let (mut rt, id) = mixer()?;
    let doc = rt.state.song.doc().clone();
    drain(&mut rt, id, [1.25, 0.75], [0.5, 0.25]);
    drain(&mut rt, id, [0.5, 0.25], [0.25, 0.125]);
    let (x, y) = rt.find("mix-detail-reset").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.update(|s, tx| {
        s.mix.cursor = Some(MixerStrip::Master);
        tx.instant();
    });
    rt.frame(0.016);
    assert_eq!(field(&rt, "name"), "Master");
    assert_eq!(rt.find("mix-detail-reset"), Some((x, y)));
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.mix.detail.ui.gesture_seq, 0);
    assert!(rt.state.mix.meters.borrow().buses[&None].clipped());

    rt.pointer_down(x, y);
    rt.frame(0.016);
    drain(&mut rt, id, [0.125, 0.5], [0.0625, 0.25]);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.mix.detail.ui.gesture_seq, 1);
    assert_eq!(field(&rt, "hold-L"), "Hold -18.1 dBFS");
    assert_eq!(field(&rt, "hold-R"), "Hold -6.0 dBFS");
    assert!(!rt.state.mix.meters.borrow().buses[&None].clipped());
    assert!(rt.state.mix.meters.borrow().buses[&Some(id)].clipped());
    assert!(Arc::ptr_eq(&doc, rt.state.song.doc()));
    Ok(())
}
