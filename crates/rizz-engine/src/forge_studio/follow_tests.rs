//! Signal oracles use the arrangement binder and ordinary scored gates. Never
//! chase a held score note to approximate a live key surviving a transport jump.
use super::{Event, StudioInstrument};
use crate::{
    alloc_guard::{assert_no_alloc, is_installed},
    forge_node::{CompiledNote, ForgeNode, lanes},
    forge_patch::RecipeBanks,
    forge_print::BoundSource,
    forge_score::LIVE_MIDI_KEY,
    music_rack::MusicRack,
    rack::macro_lanes,
};
use rizz_core::{
    ConstantTempoMap, DeviceId, Document, NativeInstrumentSlot, Passthrough, ProjectId,
    ProjectMeta, Rgb, TempoBpm, Track, TrackId,
};
use serde_json::json;
use std::sync::Arc;

const RATE: u32 = 48_000;
const BPM: f64 = 150.; // 20 samples per tick at 960 PPQ
const FRAMES: usize = 2000;

// Each row specifies tick, direct oscillator level, rack cutoff macro and
// outgoing shape. Use stereo scatter so the attack's project tick matters.
fn track(rows: &[(i64, f64, f64, &str)], rack: bool, lfo_depth: f64) -> Track {
    let points = |macro_lane: bool| {
        rows.iter()
            .map(|&(tick, level, cutoff, shape)| {
                let value = if macro_lane { cutoff } else { level };
                json!({"tick":tick,"value":value,"shape":shape})
            })
            .collect::<Vec<_>>()
    };
    let mut fields = json!({
        (LIVE_MIDI_KEY): 1,
        (lanes::KEY): {"version":1,"lanes":[{"target":"forge.osc1.level","points":points(false)}]}
    });
    if rack {
        fields[MusicRack::KEY] = json!({"version":1,"name":"Forge","instrument":true,"bypass":false,
            "labels":["Cutoff","Two","Three","Four","Five","Six","Seven","Eight"],
            "macros":[0.5,0,0,0,0,0,0,0],
            "chains":[{"name":"Forge","mute":false,"gain_db":0,"pan":0,"tone":"Silk",
                "keys":[0,127],"velocities":[1,127],"transpose":0,"swing":0,"beats":1,"stages":[]}]});
        fields[lanes::RACK_KEY] = json!({"version":1,"mappings":[
            {"macro":1,"target":"forge.filter1.cutoff","start":8000,"end":120}
        ]});
        fields[macro_lanes::KEY] = json!({"version":1,"lanes":[
            {"target":"rack.macro.1","points":points(true)}
        ]});
    }
    let patch = json!({"version":1,
        "set":{"osc1.unison":3,"osc1.random":0.75,"env1.release":0,
            "lfo1.sync":"1/16","lfo1.global":true},
        "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":lfo_depth}]
    });
    Track::new(TrackId::new(), "Follow", Rgb::new(1, 2, 3))
        .with_native_instrument(Some(NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: true,
            patch_json: patch.to_string(),
        }))
        .with_passthrough(Passthrough::from_json(fields.to_string()))
}

fn score(owner: &Track, start_tick: i64) -> [Vec<f32>; 2] {
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Follow",
        "2026-01-01T00:00:00Z",
        "0.1.0",
    ))
    .with_tempo(TempoBpm::new(BPM).unwrap())
    .with_track(Arc::new(owner.clone()));
    let map = ConstantTempoMap::new(doc.tempo(), RATE).unwrap();
    let (patch, _) = BoundSource::live_midi(
        &doc,
        owner,
        owner.native_instrument().unwrap(),
        &map,
        &mut RecipeBanks::default(),
    )
    .unwrap();
    // A physical release under sustain is a single longer scored note. Render
    // the silent prefix too, so a seek never invokes the score's chase fade.
    let note = CompiledNote {
        start: (start_tick + 5) * 20,
        off: (start_tick + 85) * 20,
        note_tick: start_tick + 5,
        key: 60,
        velocity: 127,
        lane: 0,
    };
    let mut node = ForgeNode::prepare(map, patch, &[note]).unwrap();
    let prefix = (start_tick * 20) as usize;
    let positions: Vec<_> = (0..(prefix + FRAMES) as i64).collect();
    let mut left = vec![0.; positions.len()];
    let mut right = left.clone();
    assert_no_alloc(|| node.render(&positions, &mut left, &mut right));
    assert_eq!(node.invalid_samples(), 0);
    [left.split_off(prefix), right.split_off(prefix)]
}

fn check(owner: &Track, positions: &[i64], blocks: &[(usize, i64)], expected: &[Vec<f32>; 2]) {
    assert!(is_installed());
    assert_eq!(positions.len(), FRAMES);
    let mut live = StudioInstrument::prepare_following(owner, RATE, FRAMES, BPM).unwrap();
    let [mut left, mut right] = [[f32::NAN; FRAMES]; 2];
    let mut start = 0;
    for &(end, stopped_at) in blocks {
        let mut events = Vec::new();
        for at in [100, 271, 317, 1700] {
            if !(start..end).contains(&at) {
                continue;
            }
            let sample = (at - start) as u32;
            events.push(match at {
                100 => Event::NoteOn {
                    sample,
                    channel: 0,
                    pitch: 60,
                    note_id: 1,
                    velocity: 1.,
                },
                317 => Event::NoteOff {
                    sample,
                    channel: 0,
                    pitch: 60,
                    note_id: 1,
                },
                _ => Event::Sustain {
                    sample,
                    on: at == 271,
                },
            });
        }
        assert_no_alloc(|| {
            live.process_following(
                &events,
                &positions[start..end],
                stopped_at,
                &mut left[start..end],
                &mut right[start..end],
            )
        })
        .unwrap();
        start = end;
    }
    assert_eq!(start, FRAMES);
    for (channel, actual) in [left, right].iter().enumerate() {
        // Witness sound during pedal hold and silence after the short release.
        assert!(actual[1400..1700].iter().any(|&x| x != 0.));
        assert!(actual[1900..].iter().all(|&x| x == 0.));
        for (i, &x) in actual.iter().enumerate() {
            assert!(x.is_finite());
            assert_eq!(
                x.to_bits(),
                expected[channel][i].to_bits(),
                "channel {channel}, frame {i}"
            );
        }
    }
}

#[test]
fn seek_before_attack_matches_score_including_seed_sync_and_subtick_ramps() {
    let rows = [
        (0, 0.125, 0.9, "linear"),
        (73, 0.875, 0.1, "curved"),
        (126, 0.25, 0.7, "step"),
    ];
    let positions: Vec<_> = (900..2900).collect(); // seek to tick 45
    for rack in [false, true] {
        let owner = track(&rows, rack, 0.125);
        let expected = score(&owner, 45);
        check(&owner, &positions, &[(FRAMES, 0)], &expected);
        check(
            &owner,
            &positions,
            &[
                (101, 0),
                (271, 0),
                (318, 0),
                (559, 0),
                (560, 0),
                (1223, 0),
                (1700, 0),
                (FRAMES, 0),
            ],
            &expected,
        );
    }
}

#[test]
fn pedal_survives_two_wraps_and_a_forward_seek_inside_callbacks() {
    // Play ticks [0,30), repeat [10,30) twice, then seek to [90,120).
    // Unfold the same sweeps onto a linear score, leaving the gate intact.
    let positions: Vec<_> = (0..600)
        .chain(200..600)
        .chain(200..600)
        .chain(1800..2400)
        .collect();
    let owner = track(
        &[
            (0, 0.5, 0.5, "step"),
            (10, 0.25, 1., "linear"),
            (20, 0.75, 0., "step"),
            (90, 0.375, 0.75, "curved"),
            (120, 1., 0., "step"),
        ],
        true,
        0.,
    );
    let unfolded = track(
        &[
            (0, 0.5, 0.5, "step"),
            (10, 0.25, 1., "linear"),
            (20, 0.75, 0., "step"),
            (30, 0.25, 1., "linear"),
            (40, 0.75, 0., "step"),
            (50, 0.25, 1., "linear"),
            (60, 0.75, 0., "step"),
            (70, 0.375, 0.75, "curved"),
            (100, 1., 0., "step"),
        ],
        true,
        0.,
    );
    let expected = score(&unfolded, 0);
    check(&owner, &positions, &[(FRAMES, 0)], &expected);
    check(
        &owner,
        &positions,
        &[
            (317, 0),
            (599, 0),
            (817, 0),
            (1001, 0),
            (1453, 0),
            (FRAMES, 0),
        ],
        &expected,
    );
}

#[test]
fn stopped_scrub_holds_both_bases_but_the_voice_and_synced_lfo_run_on() {
    let owner = track(
        &[
            (0, 0.5, 0.5, "step"),
            (20, 0.25, 1., "linear"),
            (22, 0.75, 0., "step"),
        ],
        true,
        0.125,
    );
    // Stop at tick 20. At elapsed tick 45 scrub to sample 430 (tick 21.5),
    // three quarters through both ramps. Resume at elapsed tick 65. Write
    // only those base changes into the score; its LFO never stops or seeks.
    let held = track(
        &[
            (0, 0.5, 0.5, "step"),
            (20, 0.25, 1., "step"),
            (45, 0.625, 0.25, "step"),
            (65, 0.75, 0., "step"),
        ],
        true,
        0.125,
    );
    let mut positions: Vec<_> = (0..2000).collect();
    positions[400..900].fill(-1);
    positions[900..1300].fill(-7);
    check(
        &owner,
        &positions,
        &[
            (481, 400),
            (900, 400),
            (1019, 430),
            (1543, 430),
            (FRAMES, 0),
        ],
        &score(&held, 0),
    );
}
