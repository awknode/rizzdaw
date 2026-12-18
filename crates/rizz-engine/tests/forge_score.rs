//! CR-014: an editable score is a single source or falls back as a whole.
mod common;

use common::*;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, DeviceId, MediaId, Passthrough, Samples, Track,
    document::Blake3Hex,
};
use rizz_engine::forge_score::{self, KEY, Prepared};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

fn original(media: MediaId, start: i64, notes: Vec<Value>) -> Clip {
    let fields = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":notes
    }},"other.vendor":{"retain":true}});
    clip(media, start, BAR)
        .with_name("Bass")
        .with_passthrough(Passthrough::from_json(fields.to_string()))
}

fn note(start: i64, duration: i64, velocity: u8) -> Value {
    json!({"start":start,"duration":duration,"key":48,"velocity":velocity})
}

struct Fixture {
    p: Proj,
    source: MediaId,
    print: Clip,
    id: DeviceId,
}

impl Fixture {
    fn new() -> Self {
        let mut p = Proj::new();
        let source = p.add_media_native(vec![vec![]], 44100, 88200);
        let backing = p.add_media_native(vec![vec![], vec![]], 48000, 1_536_000);
        Self {
            p,
            source,
            print: clip(backing, 0, 16 * BAR),
            id: DeviceId::new(),
        }
    }

    fn wire(&self, sources: &[Clip]) -> Value {
        forge_score::extension(
            &self.p.doc,
            self.id,
            sources,
            Blake3Hex::new("cd".repeat(32)).unwrap(),
        )
        .unwrap()
    }

    fn track(&self, value: Value) -> Track {
        track(vec![self.print.clone().with_passthrough(
            Passthrough::from_json(json!({(KEY): value}).to_string()),
        )])
    }

    fn read(&self, t: &Track, ids: &mut BTreeSet<ClipId>) -> Result<Prepared, &'static str> {
        let map = ConstantTempoMap::new(self.p.doc.tempo(), 48000).unwrap();
        forge_score::read(&self.p.doc, t, self.id, &map, ids)
    }
}

#[test]
fn adjacent_and_overlapping_trimmed_equal_keys_keep_original_ticks() {
    let f = Fixture::new();
    // Half a beat of source offset at 44.1 kHz maps to exactly 12,000
    // output frames. Keep a third note on the earlier clip beyond the tie.
    let trim = |notes| {
        original(f.source, 480, notes)
            .with_source_offset(Samples(11025))
            .unwrap()
    };
    let clips = [
        trim(vec![note(0, 960, 104), note(960, 240, 90)]),
        trim(vec![note(240, 960, 72)]),
    ];
    let track = f.track(f.wire(&clips));
    let mut ids = BTreeSet::from([f.print.id()]);
    let result = f.read(&track, &mut ids).unwrap();
    assert_eq!(result.clips, clips);
    assert_eq!(result.render_key.as_str(), "cd".repeat(32));
    let events: Vec<_> = result
        .notes
        .iter()
        .map(|n| (n.start, n.off, n.note_tick, n.lane, n.key, n.velocity))
        .collect();
    assert_eq!(
        events,
        [
            (12000, 24000, 0, 0, 48, 104),
            (12000, 30000, 240, 1, 48, 72),
            (24000, 30000, 960, 0, 48, 90)
        ]
    );
    assert!(
        f.read(&track, &mut ids).is_err(),
        "duplicate track must remap nested IDs"
    );
}

#[test]
fn reject_unsupported_or_malformed_score_atomically() {
    let f = Fixture::new();
    let make = || original(f.source, 0, vec![note(0, 960, 99)]);
    let a = make();
    let wire = f.wire(&[a.clone(), make()]);
    for (field, value) in [
        ("/version", json!(2)),
        ("/device", json!(DeviceId::new())),
        ("/renderKey", json!("bad")),
        ("/clips/1/id", json!(a.id())),
        ("/clips/1/id", json!(f.print.id())),
        ("/clips/1/id", json!(f.source)),
        ("/clips/1/id", json!(f.id)),
        ("/clips/1/nativeRate", json!(48000)),
        ("/clips/1/start", json!(i64::MAX)),
        ("/clips/1/fadeIn", json!(-1)),
        ("/clips/1/media", json!(MediaId::new())),
        ("/clips/1/passthrough/org.rizzdaw.pattern/version", json!(2)),
    ] {
        let mut bad = wire.clone();
        *bad.pointer_mut(field).unwrap() = value;
        let mut ids = BTreeSet::from([f.print.id()]);
        assert!(f.read(&f.track(bad), &mut ids).is_err(), "{field}");
        assert_eq!(ids, BTreeSet::from([f.print.id()]));
    }
}

#[test]
fn source_budgets_count_the_encoded_bytes_before_normalization() {
    let f = Fixture::new();
    let wire = f.wire(&[original(f.source, 0, vec![note(0, 960, 99)])]);
    let encoded = json!({(KEY): wire}).to_string();
    for (prefix, padding) in [
        ("\"clips\":[{", 128 * 1024),
        ("\"org.rizzdaw.forge-score\":{", 1024 * 1024),
    ] {
        let padded = encoded.replacen(prefix, &format!("{prefix}{}", " ".repeat(padding)), 1);
        assert_eq!(padded.len(), encoded.len() + padding);
        let clip = f
            .print
            .clone()
            .with_passthrough(Passthrough::from_json(padded));
        let mut ids = BTreeSet::new();
        let error = f.read(&track(vec![clip]), &mut ids).unwrap_err();
        assert!(error.contains("size"), "{error}");
        assert!(ids.is_empty());
    }
}

#[test]
fn lane_budget_and_wrapper_edits_require_complete_fallback() {
    let mut f = Fixture::new();
    for n in [32, 33] {
        let t = f.track(f.wire(&[original(f.source, 0, vec![note(0, 960, 90); n])]));
        assert_eq!(f.read(&t, &mut BTreeSet::new()).is_ok(), n == 32);
    }
    let score = f.wire(&[original(f.source, 0, vec![note(0, 240, 100)])]);
    f.print = f.print.with_source_offset(Samples(1)).unwrap();
    assert!(f.read(&f.track(score), &mut BTreeSet::new()).is_err());
}

struct ApprovedPatch;

impl rizz_engine::adapters::ProcessorFactory for ApprovedPatch {
    fn create(
        &self,
        kind: rizz_core::BuiltinKind,
        _: &rizz_core::DeviceSlot,
    ) -> Result<Box<dyn rizz_core::processor::Processor>, String> {
        rizz_dsp::create_builtin(kind).map_err(str::to_owned)
    }

    fn forge_patch(
        &self,
        _: &rizz_core::Document,
        _: &Track,
        score: &Prepared,
    ) -> Result<rizz_engine::forge_node::Patch, &'static str> {
        if score.render_key.as_str() != "cd".repeat(32) {
            return Err("stale print");
        }
        Ok(rizz_engine::forge_node::Patch::wobble())
    }
}

#[test]
fn trimmed_midi_fx_expansions_share_the_instrument_plan_budget() {
    use rizz_engine::{
        NoPlugins, compile,
        midi_fx::{Chain, Effect},
    };
    let mut f = Fixture::new();
    let media = f.p.add_media(vec![dc(0.25, 96000), dc(-0.125, 96000)]);
    let chain = Chain::new(vec![Effect::Ratchet {
        division: "1/16".into(),
        count: 8,
        ramp: 0,
    }])
    .unwrap();
    // 512 × 8 hits per owner. A 44.1 kHz source trim just past tick
    // 3600 leaves only the final sixteenth of the second half audible.
    let mut notes = vec![note(0, 1920, 100); 511];
    notes.push(note(1920, 1920, 90));
    for i in 1..=17 {
        f.id = DeviceId::new();
        f.print = clip(media, 0, BAR);
        let source = original(f.source, 3600, notes.clone())
            .with_source_offset(Samples(82688))
            .unwrap();
        let t = chain
            .apply(&f.track(f.wire(&[source])))
            .unwrap()
            .with_native_instrument(Some(rizz_core::NativeInstrumentSlot {
                id: f.id,
                enabled: true,
                patch_json: json!({"version":1,"set":{}}).to_string(),
            }));
        if i == 1 {
            assert_eq!(f.read(&t, &mut BTreeSet::new()).unwrap().notes.len(), 1);
        }
        f.p.add_track(t);
        if i < 16 {
            continue;
        }
        let plan = compile(&f.p.doc, &f.p.media, &ApprovedPatch, &NoPlugins, cfg(64)).unwrap();
        let warnings = &plan.report().warnings;
        assert_eq!(warnings.len(), i - 16, "{warnings:?}");
        if i == 17 {
            assert!(
                warnings[0].message.contains(
                    "Plan exceeds 65536 instrument notes; using Forge compatibility print"
                )
            );
        }
    }
}

#[test]
fn ambiguous_nested_owners_use_both_prints_in_every_order() {
    use rizz_engine::{NoPlugins, compile};
    let mut f = Fixture::new();
    let media = f.p.add_media(vec![dc(0.25, 96000), dc(-0.125, 96000)]);
    f.print = clip(media, 0, BAR);
    let wire = f.wire(&[original(f.source, 0, vec![note(240, 960, 88)])]);
    let slot = rizz_core::NativeInstrumentSlot {
        id: f.id,
        enabled: true,
        patch_json: json!({"version":1,"set":{}}).to_string(),
    };
    let good = Arc::new(
        f.track(wire.clone())
            .with_native_instrument(Some(slot.clone())),
    );
    f.print = clip(media, 0, BAR);
    let mut stale = wire;
    let mut other = slot;
    other.id = DeviceId::new();
    stale["device"] = json!(other.id);
    stale["renderKey"] = json!("ab".repeat(32));
    for enabled in [false, true] {
        other.enabled = enabled;
        let second = Arc::new(
            f.track(stale.clone())
                .with_native_instrument(Some(other.clone())),
        );
        for tracks in [
            vec![good.clone(), second.clone()],
            vec![second.clone(), good.clone()],
        ] {
            f.p.doc = f.p.doc.clone().with_tracks(tracks);
            let actual =
                compile(&f.p.doc, &f.p.media, &ApprovedPatch, &NoPlugins, cfg(64)).unwrap();
            let expected = render(f.p.compile(64), 64, 512);
            assert_eq!(render(actual, 64, 512), expected);
        }
    }
}

#[test]
fn a_pattern_on_a_print_never_replaces_the_backing_audio() {
    use rizz_engine::{NoPlugins, compile};
    let mut f = Fixture::new();
    let media = f.p.add_media(vec![dc(0.25, 96000), dc(-0.125, 96000)]);
    let bare = clip(media, 0, BAR);
    let id = f.p.add_track(track(vec![bare.clone()]));
    let reference = render(f.p.compile(64), 64, 12001);
    assert!(reference.0[0] > 0. && reference.1[0] < 0.);
    let mut data: Value = serde_json::from_str(
        original(f.source, 0, vec![])
            .passthrough()
            .as_json()
            .unwrap(),
    )
    .unwrap();
    data[KEY] = f.wire(&[original(f.source, 0, vec![note(0, 480, 77)])]);
    let wrapper = Arc::new(bare.with_passthrough(Passthrough::from_json(data.to_string())));
    for enabled in [None, Some(false), Some(true)] {
        let slot = enabled.map(|enabled| rizz_core::NativeInstrumentSlot {
            id: f.id,
            patch_json: json!({"version":1,"set":{}}).to_string(),
            enabled,
        });
        let source =
            f.p.track(id)
                .with_clips(vec![wrapper.clone()])
                .with_native_instrument(slot);
        f.p.replace_track(source);
        let plan = compile(&f.p.doc, &f.p.media, &ApprovedPatch, &NoPlugins, cfg(64)).unwrap();
        let audio = render(plan, 64, 12001);
        for (actual, expected) in [(&audio.0, &reference.0), (&audio.1, &reference.1)] {
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                "{enabled:?}"
            );
        }
    }
}

#[test]
fn forge_limiter_lookahead_aligns_with_a_parallel_audio_marker() {
    use rizz_core::{BuiltinKind, DeviceKind, DeviceSlot};
    use rizz_engine::{NoPlugins, compile};

    let mut f = Fixture::new();
    let score = f.wire(&[original(f.source, 0, vec![note(240, 960, 64)])]);
    let live = f
        .track(score)
        .with_native_instrument(Some(rizz_core::NativeInstrumentSlot {
            id: f.id,
            enabled: true,
            patch_json: json!({"version":1,"set":{}}).to_string(),
        }));
    f.p.add_track(live.clone());

    // Marker before the note isolates the dry path; after tick 240 only the
    // instrument is audible. At 48 kHz and 120 BPM a tick is 25 frames.
    const MARK: usize = 120 * 25;
    const ON: usize = 240 * 25;
    const FRAMES: usize = 14113;
    const DELAY: usize = 128;
    let mut pulse = vec![0.; 24000];
    pulse[MARK] = 0.25;
    let media = f.p.mono(pulse);
    f.p.add_track(track(vec![clip(media, 0, 960)]));
    let build = |p: &Proj, block| {
        compile(&p.doc, &p.media, &ApprovedPatch, &NoPlugins, cfg(block)).unwrap()
    };
    let direct = build(&f.p, 256);
    assert_eq!(direct.output_latency(), 0);
    let reference = render(direct, 256, FRAMES);

    // ApprovedPatch delegates built-ins to the production factory. Below
    // threshold the limiter's audio FIFO should be an exact unity delay.
    let id = DeviceId::new();
    let limiter = DeviceSlot::new(id, DeviceKind::Builtin(BuiltinKind::Limiter));
    f.p.replace_track(live.with_devices(vec![limiter.into()]));
    for block in [64, 256, 480, 512, 4096] {
        let plan = build(&f.p, block);
        assert!(plan.report().warnings.is_empty());
        assert_eq!(plan.device_latency(f.id), Some(0));
        assert_eq!(plan.device_latency(id), Some(128));
        assert_eq!(plan.output_latency(), 128);
        // common::render guards the whole OfflineRenderer::render_into call.
        let (l, r) = render(plan, block, FRAMES + DELAY);
        for (actual, expected) in [(&l, &reference.0), (&r, &reference.1)] {
            assert_eq!(expected[..ON].iter().position(|x| *x != 0.), Some(MARK));
            assert!(expected[ON..].iter().any(|x| x.abs() > 1e-4));
            assert_eq!(actual.iter().position(|x| *x != 0.), Some(MARK + DELAY));
            assert_eq!(
                actual[DELAY..]
                    .iter()
                    .zip(expected)
                    .position(|(x, y)| x.to_bits() != y.to_bits()),
                None,
                "block {block}"
            );
        }
    }
}

#[test]
fn compiled_transport_triplets_wrap_bar_eight_to_one_on_the_origin_grid() {
    use rizz_core::Ticks;
    use rizz_engine::{NoPlugins, OfflineRenderer, compile};
    let mut f = Fixture::new();
    let score = f.wire(&[
        original(f.source, 0, vec![note(0, 960, 100)]),
        original(f.source, 7 * BAR, vec![note(3600, 240, 100)]),
    ]);
    let track = f
        .track(score)
        .with_native_instrument(Some(rizz_core::NativeInstrumentSlot {
            id: f.id,
            enabled: true,
            patch_json: json!({"version":1,"set":{}}).to_string(),
        }));
    f.p.add_track(track);
    // 120 BPM, 48 kHz: each quarter is 24,000 samples. The 1/8T
    // transport oscillator completes 96 periods over eight 4/4 bars.
    // Reference: a fresh, unlooped start in a different block partition.
    let linear = compile(&f.p.doc, &f.p.media, &ApprovedPatch, &NoPlugins, cfg(64)).unwrap();
    let reference = render(linear, 64, 16000);
    let looped =
        f.p.doc
            .clone()
            .with_loop(Some((Ticks(0), Ticks(8 * BAR))), true)
            .unwrap();
    let plan = compile(&looped, &f.p.media, &ApprovedPatch, &NoPlugins, cfg(480)).unwrap();
    assert_eq!(plan.device_available(f.id), Some(true));
    assert!(plan.report().warnings.is_empty());
    let mut player = OfflineRenderer::new(Arc::new(plan), 480).unwrap();
    // Begin before the final note; put the wrap inside a callback.
    const BEFORE: usize = 6271;
    player
        .engine_mut()
        .set_position_samples(768000 - BEFORE as i64);
    player.engine_mut().start_without_fade();
    let mut left = vec![0.; BEFORE + 16000];
    let mut right = left.clone();
    assert_no_alloc(|| player.render_into(&mut left, &mut right));
    assert_eq!(player.engine_mut().position_samples(), 16000);
    for (pcm, origin) in [(&left, &reference.0), (&right, &reference.1)] {
        assert!(pcm[BEFORE - 512..BEFORE].iter().any(|x| x.abs() > 1e-4));
        assert!(pcm[BEFORE..].iter().all(|x| x.is_finite()));
        assert!(origin[512..].iter().any(|x| x.abs() > 1e-4));
        // The one-millisecond live transition completes in 48 samples.
        // Check the first blend against the last outgoing sample as well.
        let first = (f64::from(pcm[BEFORE - 1]) * 47. + f64::from(origin[0])) / 48.;
        assert!((f64::from(pcm[BEFORE]) - first).abs() < 1e-6);
        assert_eq!(
            pcm[BEFORE + 48..]
                .iter()
                .zip(&origin[48..])
                .position(|(x, y)| x.to_bits() != y.to_bits()),
            None
        );
    }
}

#[test]
fn engine_renders_the_live_instrument_or_the_print_exactly_once() {
    use rizz_engine::{NoPlugins, OfflineRenderer, compile};
    let mut f = Fixture::new();
    let media = f.p.add_media(vec![dc(0.25, 96000), dc(-0.125, 96000)]);
    f.print = clip(media, 0, BAR);
    let score = f.wire(&[original(f.source, 0, vec![note(240, 1680, 100)])]);
    let mut slot = rizz_core::NativeInstrumentSlot {
        id: f.id,
        enabled: true,
        patch_json: json!({"version":1,"set":{}}).to_string(),
    };
    let source = f.track(score).with_native_instrument(Some(slot.clone()));
    let id = f.p.add_track(source.clone());
    let build = |p: &Proj, block| {
        compile(&p.doc, &p.media, &ApprovedPatch, &NoPlugins, cfg(block)).unwrap()
    };
    let frames = 23517;
    let reference = render(build(&f.p, 512), 512, frames);
    // First 240 ticks are silent live, but the print contains DC throughout.
    assert!(reference.0[..6000].iter().all(|x| *x == 0.));
    assert!(reference.0[6000..].iter().any(|x| x.abs() > 1e-4));
    for block in [64, 256, 480, 512, 4096] {
        let first = Arc::new(build(&f.p, block));
        assert!(first.report().warnings.is_empty());
        assert_eq!(first.device_available(slot.id), Some(true));
        assert_eq!(first.device_latency(slot.id), Some(0));
        let mut player = OfflineRenderer::new(first, block).unwrap();
        let mut l = vec![0.; frames];
        let mut r = vec![0.; frames];
        let cut = 10239;
        assert_no_alloc(|| player.render_into(&mut l[..cut], &mut r[..cut]));
        let replacement = Arc::new(build(&f.p, block));
        player
            .handle_mut()
            .submit_plan(replacement.clone())
            .unwrap();
        assert_no_alloc(|| player.render_into(&mut l[cut..], &mut r[cut..]));
        assert_eq!(replacement.device_nonfinite_count(slot.id), Some(0));
        for (actual, expected) in [(&l, &reference.0), (&r, &reference.1)] {
            let mismatch = actual
                .iter()
                .zip(expected)
                .position(|(a, b)| a.to_bits() != b.to_bits());
            assert_eq!(mismatch, None, "swap at {cut}, block {block}");
        }
    }
    let fallback = f.p.compile(512);
    assert!(!fallback.report().warnings.is_empty());
    let print = render(fallback, 512, frames);
    assert!(print.0[0] > 0. && print.1[0] < 0.);
    slot.enabled = false;
    f.p.replace_track(source.with_native_instrument(Some(slot)));
    let disabled = build(&f.p, 512);
    assert!(disabled.report().warnings.is_empty());
    assert_eq!(render(disabled, 512, frames), print);
    let plain = f.p.track(id).with_native_instrument(None);
    f.p.replace_track(plain);
    assert_eq!(render(build(&f.p, 512), 512, frames), print);
}
