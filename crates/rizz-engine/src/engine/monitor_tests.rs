use crate::mix::v2::{Patch, Role, Send, Tap};
use crate::{
    DspProcessorFactory, Engine, EngineConfig, EngineParts, MediaBuffer, MediaProvider, NoPlugins,
    TrackMonitor, VecMediaBuffer, alloc_guard, compile,
};
use rizz_core::document::Blake3Hex;
use rizz_core::engine_api::{EngineCommandSink, TransportCmd};
use rizz_core::{
    BuiltinKind, Clip, ClipId, Db, DeviceId, DeviceKind, DeviceSlot, Document, MediaId, MediaRef,
    NativeInstrumentSlot, ParamValues, Passthrough, ProjectId, ProjectMeta, Rgb, Ticks, Track,
    TrackId,
};
use std::sync::Arc;

mod isolation;
mod returns;

const FRAMES: usize = 86;
type Stereo = ([f32; FRAMES], [f32; FRAMES]);
const SILENCE: Stereo = ([0.; FRAMES], [0.; FRAMES]);

// Opposing ramps make a channel swap, a mono fold and a clock reset distinguishable.
fn sample(at: i64) -> (f32, f32) {
    let x = at.rem_euclid(128) as f32;
    ((x + 1.) / 512., (128. - x) / 256.)
}

struct Ramp {
    target: (TrackId, DeviceId),
    frames: usize,
    stopped: usize,
    keep_stopped: bool,
}

impl TrackMonitor for Ramp {
    fn target(&self) -> (TrackId, DeviceId) {
        self.target
    }

    fn mix(
        &mut self,
        positions: &[i64],
        stopped_at: i64,
        left: &mut [f32],
        right: &mut [f32],
    ) -> bool {
        for ((l, r), &pos) in left.iter_mut().zip(right).zip(positions) {
            let at = if pos == -1 {
                self.stopped += 1;
                stopped_at
            } else {
                pos
            };
            let (a, b) = sample(at);
            *l += a;
            *r += b;
            self.frames += 1;
        }
        self.keep_stopped
    }
}

struct RampMedia;

impl MediaProvider for RampMedia {
    fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
        let (l, r) = (0..250).map(sample).unzip();
        Some(Arc::new(VecMediaBuffer::new(vec![l, r])))
    }
}

fn project() -> Document {
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "monitor",
        "2026-12-19T00:00:00Z",
        "1",
    ))
}

fn track() -> Track {
    Track::new(TrackId::new(), "track", Rgb::new(1, 2, 3))
}

fn direct(track: Track) -> (Track, Ramp) {
    let slot = NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        // Project binding checks the canonical serialized bytes, not just
        // the equivalent JSON object accepted by a stand-alone live voice.
        patch_json: serde_json::json!({"version":1,"set":{}}).to_string(),
    };
    let source = Ramp {
        target: (track.id(), slot.id),
        frames: 0,
        stopped: 0,
        keep_stopped: true,
    };
    let track = track
        .with_native_instrument(Some(slot))
        .with_passthrough(Passthrough::from_json(r#"{"org.rizzdaw.live-midi":1}"#));
    (track, source)
}

fn wet(track: Track) -> Track {
    let fx = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::GainPan))
        .with_params(ParamValues::new().with("phase_invert_l", 1.));
    track
        .with_devices(vec![Arc::new(fx)])
        .with_volume_db(Db::new(-6.).unwrap())
        .unwrap()
        .with_pan(0.5)
        .unwrap()
}

fn submit(p: &mut EngineParts, doc: Document) {
    let plan = compile(
        &doc,
        &RampMedia,
        &DspProcessorFactory,
        &NoPlugins,
        p.engine.config(),
    )
    .unwrap();
    p.handle.submit_plan(Arc::new(plan)).unwrap();
}

fn fixture(doc: Document) -> EngineParts {
    assert!(alloc_guard::is_installed());
    let mut p = Engine::create(EngineConfig::new(48_000, 17)).unwrap();
    submit(&mut p, doc);
    p
}

fn block(p: &mut EngineParts, source: &mut Ramp, expected_route: bool) -> Stereo {
    let (mut l, mut r) = ([1.; FRAMES], [1.; FRAMES]);
    let before = source.frames;
    let routed = alloc_guard::assert_no_alloc(|| {
        p.engine
            .process_block_with_monitor(&mut [&mut l, &mut r], FRAMES, source)
    });
    assert!(!p.engine.is_faulted());
    assert_eq!(routed, expected_route);
    assert_eq!(
        source.frames - before,
        if expected_route { FRAMES } else { 0 }
    );
    (l, r)
}

fn check_wet(l: f32, r: f32, at: i64, left_copies: f32) {
    let (a, b) = sample(at);
    // Invert L, centred insert pan, -6 dB fader, track pan +0.5 (3π/8).
    let gain = std::f32::consts::FRAC_1_SQRT_2 * 10_f32.powf(-6. / 20.);
    assert!(
        (l + left_copies * a * gain * 0.382_683_43).abs() < 1e-6,
        "L at {at}: {l}"
    );
    assert!((r - b * gain * 0.923_879_5).abs() < 1e-6, "R at {at}: {r}");
}

#[test]
fn stopped_monitor_uses_insert_fader_and_stereo_pan_at_the_parked_cursor() {
    let (t, mut source) = direct(wet(track()));
    let mut p = fixture(project().with_track(Arc::new(t)));
    p.handle.transport(TransportCmd::Seek(Ticks(3))).unwrap();
    let (l, r) = block(&mut p, &mut source, true);
    assert_eq!(source.stopped, FRAMES);
    assert!(!p.engine.is_playing());
    assert_eq!(p.engine.position_samples(), 75);
    for (a, b) in l.into_iter().zip(r) {
        check_wet(a, b, 75, 1.);
    }
    // Declining stopped playback gates the mix, not the routing receipt.
    source.keep_stopped = false;
    assert_eq!(block(&mut p, &mut source, true), SILENCE);
}

#[test]
fn rolling_monitor_matches_stereo_clip_through_post_fader_send_across_wraps() {
    // A hard-left return doubles only the processed left channel.
    let bus = Patch {
        role: Role::Return,
        ..Default::default()
    }
    .apply(&track().with_pan(-1.).unwrap())
    .unwrap();
    let send = Patch {
        sends: vec![Send {
            target: bus.id(),
            db: 0.,
            tap: Tap::PostFader,
        }],
        ..Default::default()
    };
    let doc = project().with_track(Arc::new(bus));
    let strip = wet(track());
    let (live, mut source) = direct(strip.clone());
    let mut monitored = fixture(doc.clone().with_track(Arc::new(send.apply(&live).unwrap())));

    let id = MediaId::new();
    let media = MediaRef::new(
        id,
        "ramp.wav",
        Blake3Hex::new("42".repeat(32)).unwrap(),
        2,
        48_000,
        250,
    )
    .unwrap();
    let clip = Clip::new(ClipId::new(), id, Ticks::ZERO, Ticks(10)).unwrap();
    let audio = send.apply(&strip.with_clip(Arc::new(clip))).unwrap();
    let mut recorded = fixture(doc.with_media(Arc::new(media)).with_track(Arc::new(audio)));
    for p in [&mut monitored, &mut recorded] {
        p.engine.start_without_fade();
        p.handle.transport(TransportCmd::Seek(Ticks(3))).unwrap();
        p.handle
            .transport(TransportCmd::SetLoop(Some((Ticks(2), Ticks(4))), true))
            .unwrap();
    }
    let actual = block(&mut monitored, &mut source, true);
    let (mut l, mut r) = SILENCE;
    alloc_guard::assert_no_alloc(|| recorded.engine.process_block(&mut [&mut l, &mut r], FRAMES));
    assert_eq!(actual, (l, r));
    assert_eq!(source.stopped, 0);
    for (i, at) in (75..100).chain(50..100).chain(50..61).enumerate() {
        check_wet(l[i], r[i], at, 2.);
    }
}

#[test]
fn monitor_adds_to_the_scheduled_forge_voice_instead_of_replacing_it() {
    let id = MediaId::new();
    let media = MediaRef::new(
        id,
        "pattern.wav",
        Blake3Hex::new("ab".repeat(32)).unwrap(),
        1,
        48_000,
        96_000,
    )
    .unwrap();
    let pattern = serde_json::json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic",
        "notes":[{"start":0,"duration":960,"key":48,"velocity":100}]
    }}});
    let clip = Clip::new(ClipId::new(), id, Ticks::ZERO, Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let (t, mut source) = direct(wet(track()).with_clip(Arc::new(clip)));
    let doc = project()
        .with_media(Arc::new(media))
        .with_track(Arc::new(t));
    let mut score = fixture(doc.clone());
    let mut live = fixture(doc);
    score.engine.start_without_fade();
    live.engine.start_without_fade();
    // Subtract the ordinary callback through the same linear strip. Include
    // enough frames to hear the note beyond the instrument's lookahead.
    let mut heard_note = false;
    for _ in 0..12 {
        let start = score.engine.position_samples();
        let (mut a, mut b) = SILENCE;
        alloc_guard::assert_no_alloc(|| score.engine.process_block(&mut [&mut a, &mut b], FRAMES));
        let (l, r) = block(&mut live, &mut source, true);
        for i in 0..FRAMES {
            heard_note |= a[i].abs() + b[i].abs() > 1e-5;
            check_wet(l[i] - a[i], r[i] - b[i], start + i as i64, 1.);
        }
    }
    assert!(heard_note);
}

#[test]
fn mute_and_solo_gate_audio_without_losing_the_monitor_route() {
    for (mute, solo, other_solo, audible) in [
        (false, true, false, true),
        (true, false, false, false),
        (true, true, false, false),
        (false, false, true, false),
    ] {
        let (t, mut source) = direct(track().with_mute(mute).with_solo(solo));
        let doc = project()
            .with_track(Arc::new(track().with_solo(other_solo)))
            .with_track(Arc::new(t));
        let mut p = fixture(doc);
        let out = block(&mut p, &mut source, true);
        assert_eq!(
            out != SILENCE,
            audible,
            "mute={mute}, solo={solo}, other={other_solo}"
        );
    }
}

#[test]
fn stale_track_or_slot_and_disabled_replacement_never_consume_the_monitor() {
    let (t, mut source) = direct(wet(track()));
    let (other, _) = direct(track());
    let mut p = fixture(
        project()
            .with_track(Arc::new(t.clone()))
            .with_track(Arc::new(other.clone())),
    );
    let valid = source.target;
    // Both IDs exist, but they don't belong together. A real insert on the
    // correct track is not a Forge slot either.
    source.target = (other.id(), valid.1);
    assert_eq!(block(&mut p, &mut source, false), SILENCE);
    source.target = (valid.0, t.devices()[0].id());
    assert_eq!(block(&mut p, &mut source, false), SILENCE);
    source.target = valid;
    assert_ne!(block(&mut p, &mut source, true), SILENCE);

    let mut slot = t.native_instrument().unwrap().clone();
    slot.enabled = false;
    submit(
        &mut p,
        project().with_track(Arc::new(t.with_native_instrument(Some(slot)))),
    );
    assert_eq!(block(&mut p, &mut source, false), SILENCE);
}
