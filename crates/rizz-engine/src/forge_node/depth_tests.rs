//! Matrix depth is a slot-bound control, not an extra oscillator base.
use super::{
    CONTROLS, CompiledNote, ForgeNode, Hooks, TrackInput,
    lanes::{self, Lanes},
};
use crate::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer,
    alloc_guard::assert_no_alloc,
    automation::{Point, Shape},
    compile,
    forge_patch::RecipeBanks,
    forge_print::BoundSource,
    forge_score::{self, LIVE_MIDI_KEY},
    forge_studio::{Event, StudioInstrument},
};
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, DeviceId, Document, MediaId, MediaRef, NativeInstrumentSlot,
    Passthrough, ProjectId, ProjectMeta, Rgb, TempoBpm, Ticks, Track, TrackId, document::Blake3Hex,
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

const RATE: u32 = 48_000;
const DEPTH: &str = "forge.matrix.16.depth";
const NOTE: CompiledNote = CompiledNote {
    start: 0,
    off: 3200,
    note_tick: 0,
    lane: 0,
    key: 60,
    velocity: 127,
};

fn instrument() -> NativeInstrumentSlot {
    NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: json!({"version":1,"set":{"osc1.level":0.5},"route":[
            {"slot":16,"source":"constant","dest":"osc1.level","depth":0.25}
        ]})
        .to_string(),
    }
}

fn steps(rows: &[(i64, f64)]) -> Vec<Point> {
    rows.iter()
        .map(|&(tick, value)| Point {
            tick,
            value,
            shape: Shape::Step,
        })
        .collect()
}

fn bank(slot: &NativeInstrumentSlot, rows: &[(i64, f64)]) -> Lanes {
    let mut lanes = Lanes::default();
    lanes.set_depth(slot, DEPTH, steps(rows)).unwrap();
    lanes
}

fn node(slot: &NativeInstrumentSlot, lanes: Lanes, notes: &[CompiledNote]) -> ForgeNode {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, RATE).unwrap();
    let mut patch = RecipeBanks::default().bind(&slot.patch_json).unwrap();
    patch.automation = lanes;
    ForgeNode::prepare(map, patch, notes).unwrap()
}

#[test]
fn swapping_depth_and_clearing_it_carries_the_voice_and_one_unfinished_ramp() {
    // An independent continuous host drives the oscillator base directly.
    // Compare PCM too: merely retaining the right target could hide a re-gate.
    struct Base;
    impl Hooks for Base {
        fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
            inputs[4].base_plain = match inputs[4].sample {
                0..25 => 0.25,
                25..145 => 0.75,
                145..265 => 0.,
                _ => 0.75,
            };
        }
    }
    let slot = instrument();
    let mut old = node(&slot, bank(&slot, &[(0, -0.25), (1, 0.25)]), &[NOTE]);
    let mut edited = node(&slot, bank(&slot, &[(0, -0.5)]), &[NOTE]);
    let mut cleared = node(&slot, Lanes::default(), &[NOTE]);
    let mut bare = slot.clone();
    bare.patch_json = json!({"version":1,"set":{},"route":[]}).to_string();
    let mut reference = node(&bare, Lanes::default(), &[NOTE]);
    let mut changed_route = node(&bare, Lanes::default(), &[NOTE]);
    let at: Vec<_> = (0..505).collect();
    let [mut l, mut r, mut a, mut b] = [[0.; 505]; 4];
    assert_no_alloc(|| {
        reference.render_with(&at, &mut a, &mut b, &mut Base);
        old.render(&at[..145], &mut l[..145], &mut r[..145]);
        // Tick one is sample 25. 120 of the 240 destination-ramp frames
        // have elapsed. Interrupt it twice without restarting the voice.
        assert_eq!(old.state.slots[0].values[4], 0.5);
        assert!(edited.transfer_from(&mut old));
        edited.render(&at[145..265], &mut l[145..265], &mut r[145..265]);
        assert_eq!(edited.state.slots[0].values[4], 0.25);
        assert!(cleared.transfer_from(&mut edited));
        cleared.render(&at[265..], &mut l[265..], &mut r[265..]);
        assert_eq!(cleared.state.slots[0].values[4], 0.75);
        assert!(!changed_route.transfer_from(&mut cleared));
    });
    assert!(a.iter().any(|s| s.abs() > 0.001));
    for i in 0..at.len() {
        assert_eq!([l[i], r[i]], [a[i], b[i]], "frame {i}");
    }
}

#[test]
fn chase_resolves_shared_and_per_voice_depth_at_the_destination_sample() {
    let mut slot = instrument();
    slot.patch_json = json!({"version":1,"set":{"osc1.level":0.5,"osc2.level":0.5},"route":[
        {"slot":1,"source":"constant","dest":"osc2.level","depth":0.0},
        {"slot":2,"source":"constant","dest":"osc1.level","depth":0.75},
        {"slot":16,"source":"constant","via":"velocity","dest":"osc1.level","depth":0.0}
    ]})
    .to_string();
    let mut lanes = bank(&slot, &[(0, -0.5), (4, -1.)]);
    let mut line = steps(&[(2, -0.25), (6, 0.25)]);
    line[0].shape = Shape::Linear;
    lanes
        .set_depth(&slot, "forge.matrix.1.depth", line)
        .unwrap();
    let quiet = CompiledNote {
        lane: 1,
        velocity: 64,
        ..NOTE
    };
    let mut synth = node(&slot, lanes, &[NOTE, quiet]);
    assert_no_alloc(|| {
        // Each jump chases both held notes; no previous depth or ramp may
        // leak through the wrap, the stopped sample, or either endpoint.
        for (at, depth, shared) in [
            (200, -1., 0.75),
            (75, -0.5, 0.375),
            (100, -1., 0.5),
            (25, -0.5, 0.25),
        ] {
            synth.render(&[at], &mut [0.], &mut [0.]);
            assert_eq!(synth.state.used, 2);
            for (voice, velocity) in synth.state.slots[..2].iter().zip([127., 64.]) {
                // Add the two offsets before the sole clamp. A shared sum
                // or an early clamp on the +0.75 slot gives a different value.
                let expected = (1.25_f32 + depth * (velocity / 127.)).min(1.);
                assert!((voice.values[4] - expected).abs() < 1e-6);
                assert_eq!(voice.values[5], shared);
            }
            if at == 100 {
                synth.render(&[-1], &mut [0.], &mut [0.]);
            }
        }
    });
}

fn owner(slot: &NativeInstrumentSlot, fields: Value) -> Track {
    Track::new(TrackId::new(), "Lead", Rgb::new(0, 0, 0))
        .with_native_instrument(Some(slot.clone()))
        .with_passthrough(Passthrough::from_json(fields.to_string()))
}

fn document() -> Document {
    Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Depth",
        "2026-12-22T00:00:00Z",
        "0.9.3",
    ))
}

#[test]
fn stopped_monitor_holds_depth_at_cursor_while_the_note_keeps_running() {
    let slot = instrument();
    let lanes = bank(&slot, &[(0, 0.25), (1, -0.5), (2, 0.25)]);
    let track = owner(&slot, json!({(LIVE_MIDI_KEY):1,(lanes::KEY):lanes}));
    let mut live = StudioInstrument::prepare_following(&track, RATE, 800, 120.).unwrap();
    // Hold tick 1 for 300 frames, then roll from tick 2. A continuously
    // scored note with the equivalent step at tick 12 must be identical.
    let mut score = node(&slot, bank(&slot, &[(0, -0.5), (12, 0.25)]), &[NOTE]);
    let at: Vec<_> = (0..800).collect();
    let positions: Vec<_> = at
        .iter()
        .map(|&t| if t < 300 { -1 } else { t - 250 })
        .collect();
    let events = [Event::NoteOn {
        sample: 0,
        channel: 0,
        pitch: 60,
        note_id: 1,
        velocity: 1.,
    }];
    let [mut l, mut r, mut a, mut b] = [[0.; 800]; 4];
    assert_no_alloc(|| {
        live.process_following(&events, &positions, 25, &mut l, &mut r)
            .unwrap();
        score.render(&at, &mut a, &mut b);
    });
    assert!(a[..300].iter().all(|&s| s == 0.));
    assert!(a[540..].iter().any(|s| s.abs() > 0.001));
    for i in 0..at.len() {
        assert_eq!([l[i], r[i]], [a[i], b[i]], "frame {i}");
    }
}

#[test]
fn v1_base_survives_upgrade_and_clear_but_cannot_smuggle_an_unbound_depth() {
    let slot = instrument();
    let v1 = json!({"version":1,"lanes":[{"target":"forge.osc1.level","points":[
        {"tick":0,"value":0.375,"shape":"linear"}
    ]}]});
    let old = owner(&slot, json!({(lanes::KEY):v1}));
    let mut lanes = Lanes::read(&old).unwrap();
    assert_eq!(serde_json::to_value(&lanes).unwrap(), v1);
    lanes
        .set_depth(&slot, DEPTH, steps(&[(0, -0.125)]))
        .unwrap();
    let track = old.clone().with_passthrough(lanes.apply(&old).unwrap());
    let mut reopened = Lanes::read(&track).unwrap();
    let mut both = node(&slot, reopened.clone(), &[NOTE]);
    both.render(&[0], &mut [0.], &mut [0.]);
    assert_eq!(both.state.slots[0].values[4], 0.25);
    reopened.set_depth(&slot, DEPTH, vec![]).unwrap();
    assert_eq!(serde_json::to_value(&reopened).unwrap(), v1);
    let mut restored = node(&slot, reopened, &[NOTE]);
    restored.render(&[0], &mut [0.], &mut [0.]);
    assert_eq!(restored.state.slots[0].values[4], 0.625);
    let mut unbound = v1;
    unbound["lanes"][0]["target"] = json!(DEPTH);
    assert!(Lanes::read(&owner(&slot, json!({(lanes::KEY):unbound}))).is_err());
}

#[test]
fn direct_midi_and_following_monitor_refuse_stale_instrument_or_via() {
    let slot = instrument();
    let fields = json!({(LIVE_MIDI_KEY):1,(lanes::KEY):bank(&slot, &[(0,0.5)])});
    let mut other_id = slot.clone();
    other_id.id = DeviceId::new();
    let mut other_via = slot.clone();
    let mut patch: Value = serde_json::from_str(&slot.patch_json).unwrap();
    patch["route"][0]["via"] = json!("key");
    other_via.patch_json = patch.to_string();
    let media = MediaCacheProvider::from(rizz_media::MediaCache::new());
    for (instrument, valid) in [(slot, true), (other_id, false), (other_via, false)] {
        let track = owner(&instrument, fields.clone());
        let following = StudioInstrument::prepare_following(&track, RATE, 128, 120.);
        assert_eq!(following.is_ok(), valid);
        let doc = document().with_track(Arc::new(track));
        let plan = compile(
            &doc,
            &media,
            &DspProcessorFactory::new(),
            &NoPlugins,
            EngineConfig::new(RATE, 128),
        );
        assert_eq!(plan.is_ok(), valid);
        if let Ok(plan) = plan {
            assert!(plan.tracks[0].forge.is_some());
        }
    }
}

struct PrintFile(PathBuf);
impl Drop for PrintFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn print_bakes_depth_and_only_the_matching_curve_can_reuse_it() {
    let slot = instrument();
    let lanes = bank(&slot, &[(0, -0.5), (50, 0.25)]);
    let track = owner(&slot, json!({(lanes::KEY):lanes}));
    let source = MediaId::new();
    let reference = MediaRef::new(
        source,
        "source.wav",
        Blake3Hex::new("ab".repeat(32)).unwrap(),
        1,
        RATE,
        96_000,
    )
    .unwrap();
    let doc = document().with_media(Arc::new(reference));
    let pattern = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic",
        "notes":[{"start":0,"duration":128,"key":60,"velocity":127}]
    }}});
    let clip = Clip::new(ClipId::new(), source, Ticks::ZERO, Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(pattern.to_string()));
    let clips = [clip];
    let backing = MediaId::new();
    let file = PrintFile(std::env::temp_dir().join(format!("depth-{backing}.wav")));
    let mut banks = RecipeBanks::default();
    let mut bind = |t: &Track| BoundSource::for_project(t, &slot, &mut banks).unwrap();
    let (plan, hash) = bind(&track)
        .publish(&doc, &clips, RATE, &Default::default(), &file.0, &mut ())
        .unwrap();
    assert_eq!(plan.notes(), &[NOTE]);
    let changed = bank(&slot, &[(0, -0.5), (51, 0.25)]);
    let edited = track
        .clone()
        .with_passthrough(changed.apply(&track).unwrap());
    let new_plan = bind(&edited)
        .preflight(&doc, &clips, RATE, &Default::default())
        .unwrap();
    assert_ne!(new_plan.render_key(), plan.render_key());
    assert!(new_plan.verify(&file.0, plan.render_key(), &hash).is_err());

    let media = MediaRef::new(
        backing,
        file.0.to_string_lossy().into_owned(),
        hash,
        2,
        RATE,
        plan.span().frames as u64,
    )
    .unwrap();
    let wrapper = Clip::new(ClipId::new(), backing, Ticks::ZERO, plan.span().ticks)
        .unwrap()
        .with_passthrough(Passthrough::from_json(
            json!({(forge_score::KEY):plan.score()}).to_string(),
        ));
    let wrapper_id = wrapper.id();
    let wrapped = track.with_clip(Arc::new(wrapper));
    let reopened = doc
        .with_media(Arc::new(media))
        .with_track(Arc::new(wrapped.clone()));
    let patch = bind(&wrapped)
        .verify(&reopened, wrapped.id(), RATE, backing, &file.0)
        .unwrap()
        .unwrap();
    let mut synth = ForgeNode::prepare(
        ConstantTempoMap::new(reopened.tempo(), RATE).unwrap(),
        patch,
        plan.notes(),
    )
    .unwrap();
    let mut left = vec![0.; 3200];
    let mut right = left.clone();
    synth.render(&(0..3200).collect::<Vec<_>>(), &mut left, &mut right);
    assert!(left[..1250].iter().all(|&s| s == 0.));
    assert!(left[1600..].iter().any(|s| s.abs() > 0.001));

    // A host without a print verifier must select only the wrapper. Its
    // decoded WAV already includes the lane; never add a second synth.
    let cache = rizz_media::MediaCache::new();
    let decoded = cache.get_or_load(backing, RATE, &file.0).unwrap();
    assert!(decoded.channel(0)[..3200] == left);
    assert!(decoded.channel(1)[..3200] == right);
    let fallback = compile(
        &reopened,
        &MediaCacheProvider::from(cache),
        &DspProcessorFactory::new(),
        &NoPlugins,
        EngineConfig::new(RATE, 127),
    )
    .unwrap();
    assert!(fallback.tracks[0].forge.is_none());
    assert_eq!(fallback.tracks[0].clips.len(), 1);
    assert_eq!(fallback.tracks[0].clips[0].id, wrapper_id);
    assert!(
        fallback
            .report()
            .warnings
            .iter()
            .any(|w| w.message.contains("compatibility print"))
    );
    let (audio, _) = OfflineRenderer::new(fallback.into(), 127)
        .unwrap()
        .render(3200);
    assert!(audio[..1250].iter().all(|&s| s == 0.));
    assert!(audio[1600..].iter().any(|s| s.abs() > 0.001));
}
