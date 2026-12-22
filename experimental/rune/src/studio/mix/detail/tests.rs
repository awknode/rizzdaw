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
