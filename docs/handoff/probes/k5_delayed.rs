//! LX-K5PDC-01: live Forge → delay → automated gate across two tempo swaps.
mod common;

use common::*;
use rizz_core::document::Blake3Hex;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::processor::{ParamBlock, Processor};
use rizz_core::{
    BuiltinKind, DeviceId, DeviceSlot, Document, NativeInstrumentSlot, Passthrough, TempoBpm,
    Ticks, Track,
};
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
use rizz_engine::forge_node::Patch;
use rizz_engine::midi_fx::{Chain, Effect};
use rizz_engine::{OfflineRenderer, ProcessorFactory, compile, forge_score};
use serde_json::json;
use std::sync::Arc;

// Preserve the actual Forge signal, but make the lane edges observable without smoothing.
struct Gate;
impl Processor for Gate {
    fn params(&self) -> &'static [rizz_core::params::ParamDesc] {
        GAIN_PARAMS
    }
    fn set_sample_rate(&mut self, _: u32, _: usize) {}
    fn reset(&mut self) {}
    fn process(&mut self, l: &mut [f32], r: &mut [f32], n: usize, params: &ParamBlock) {
        if params.get(0) < 0. {
            l[..n].fill(0.);
            r[..n].fill(0.);
        }
    }
}

struct Fixture<'a>(&'a [u8]);
impl ProcessorFactory for Fixture<'_> {
    fn create(&self, kind: BuiltinKind, _: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        assert_eq!(kind, BuiltinKind::GainPan);
        Ok(Box::new(Gate))
    }

    fn forge_patch(
        &self,
        _: &Document,
        _: &Track,
        score: &forge_score::Prepared,
    ) -> Result<Patch, &'static str> {
        // Check every replacement plan too: a second chord pass would add 55 and 62.
        assert_eq!(
            score.notes.iter().map(|n| n.key).collect::<Vec<_>>(),
            self.0
        );
        Ok(Patch::wobble())
    }
}

const DELAY: usize = 337;
const BLOCK: usize = 127;

fn play(keys: &[u8], fx: Chain, expected: &[u8], delay: usize) -> [Vec<f32>; 2] {
    let mut p = Proj::new();
    let source = p.add_media_native(vec![vec![]], SR, 96_000);
    let backing = p.add_media_native(vec![vec![], vec![]], SR, 96_000);
    let notes: Vec<_> = keys
        .iter()
        .map(|key| json!({"start":0,"duration":960,"key":key,"velocity":90}))
        .collect();
    let fields = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
        "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":notes
    }}});
    let original =
        clip(source, 0, BAR).with_passthrough(Passthrough::from_json(fields.to_string()));
    let id = DeviceId::new();
    let score = forge_score::extension(
        &p.doc,
        id,
        &[original],
        Blake3Hex::new("cd".repeat(32)).unwrap(),
    )
    .unwrap();
    let wrapper = clip(backing, 0, BAR).with_passthrough(Passthrough::from_json(
        json!({(forge_score::KEY):score}).to_string(),
    ));
    let gain = builtin(BuiltinKind::GainPan);
    let mut lanes = Lanes::default();
    lanes.lanes.push(Lane {
        device: gain.id(),
        parameter: Parameter::Builtin {
            kind: BuiltinKind::GainPan,
            key: "gain_db".into(),
        },
        points: [(0, 0.), (120, -12.), (123, 0.), (150, -12.)]
            .into_iter()
            .map(|(tick, value)| Point {
                tick,
                value,
                shape: Shape::Step,
            })
            .collect(),
    });
    let owner = track(vec![])
        .with_native_instrument(Some(NativeInstrumentSlot {
            id,
            enabled: true,
            patch_json: json!({"version":1,"set":{}}).to_string(),
        }))
        .with_devices(vec![
            Arc::new(plugin_slot(&format!("test.latency{delay}"))),
            Arc::new(gain),
        ]);
    let extra = lanes.apply(&owner).unwrap();
    let live = fx.apply(&owner.with_passthrough(extra)).unwrap();
    let build = |bpm, ticks| {
        // Keep the wrapper exactly 96,000 frames long at each tempo; the score stays in ticks.
        let print = wrapper.clone().with_length(Ticks(ticks)).unwrap();
        let doc = p
            .doc
            .clone()
            .with_tempo(TempoBpm::new(bpm).unwrap())
            .with_tracks(vec![Arc::new(
                live.clone().with_clips(vec![Arc::new(print)]),
            )]);
        let plan = compile(
            &doc,
            &p.media,
            &Fixture(expected),
            &TestPlugins::default(),
            cfg(BLOCK),
        )
        .unwrap();
        assert!(plan.report().is_clean(), "{:?}", plan.report());
        assert_eq!(plan.device_available(id), Some(true));
        assert_eq!(plan.output_latency(), delay);
        Arc::new(plan)
    };
    let mut player = OfflineRenderer::new(build(120., BAR), BLOCK).unwrap();
    let mut l = vec![0.; 4400 + delay];
    let mut r = l.clone();
    let mut from = 0;
    // Swap at exact tick anchors 121 and 126, both inside one delay span.
    for (at, bpm, ticks) in [(3025, 150., 4800), (3125, 90., 2880)] {
        assert_no_alloc(|| player.render_into(&mut l[from..at], &mut r[from..at]));
        player.handle_mut().submit_plan(build(bpm, ticks)).unwrap();
        from = at;
    }
    assert_no_alloc(|| player.render_into(&mut l[from..], &mut r[from..]));
    assert!(!player.engine_mut().is_faulted());
    [l, r]
}

#[test]
fn forge_chord_and_downstream_gate_follow_in_flight_audio() {
    let dry = play(&[48], Chain::default(), &[48], 0);
    let baked = play(&[48, 55], Chain::default(), &[48, 55], 0);
    let chord = Chain::new(vec![Effect::Chord { intervals: vec![7] }]).unwrap();
    let delayed = play(&[48], chord, &[48, 55], DELAY);
    for ((root, reference), actual) in dry.iter().zip(&baked).zip(&delayed) {
        assert!(
            root[..3000]
                .iter()
                .zip(reference)
                .any(|(x, y)| (x - y).abs() > 1e-4)
        );
        // At 48 kHz: close at 120 × 25, open at 3025 + 2 × 20,
        // close again at 3125 + 24 × (100/3) as the transport preserves ticks.
        assert!(reference[3000..3065].iter().all(|&x| x == 0.));
        assert!(reference[3065..3125].iter().any(|x| x.abs() > 1e-5));
        assert!(reference[3125..3925].iter().any(|x| x.abs() > 1e-4));
        assert!(reference[3925..].iter().all(|&x| x == 0.));
        assert!(actual[..DELAY].iter().all(|&x| x == 0.));
        let mismatch = actual[DELAY..]
            .iter()
            .zip(reference)
            .position(|(x, y)| x.to_bits() != y.to_bits());
        assert_eq!(mismatch, None, "first mismatched source frame");
    }
}
