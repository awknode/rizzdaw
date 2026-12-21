use super::*;
use crate::{
    alloc_guard::{assert_no_alloc, is_installed},
    forge_node::{CompiledNote, lanes::RACK_KEY},
    forge_print::BoundSource,
    forge_score::LIVE_MIDI_KEY,
};
use rizz_core::{DeviceId, Document, Passthrough, ProjectId, ProjectMeta, Rgb, TrackId};
use serde_json::{Value, json};
use std::sync::Arc;

const RATE: u32 = 48_000;
const FRAMES: usize = 1024;
const STEP: usize = 400; // 16 ticks at 120 BPM
type Stereo = [[f32; FRAMES]; 2];

fn stock() -> Value {
    json!({
        (LIVE_MIDI_KEY): 1,
        (MusicRack::KEY): {"version":1,"name":"Forge","instrument":true,"bypass":false,
            "labels":["Cutoff","Filter 2","Table 1","Table 2","Osc 1","Osc 2","Glide","Macro 8"],
            "macros":[0.5,0.25,0.3,0.8,0.75,0,0.5,0.5],
            "chains":[{"name":"Forge","mute":false,"gain_db":0,"pan":0,"tone":"Silk",
                "keys":[0,127],"velocities":[1,127],"transpose":0,"swing":0,"beats":1,"stages":[]}]},
        (RACK_KEY): {"version":1,"mappings":[
            {"macro":1,"target":"forge.filter1.cutoff","start":80,"end":8000},
            {"macro":2,"target":"forge.filter2.cutoff","start":200,"end":12000},
            {"macro":3,"target":"forge.osc1.pos","start":0,"end":1},
            {"macro":4,"target":"forge.osc2.pos","start":0,"end":1},
            {"macro":5,"target":"forge.osc1.level","start":0,"end":1},
            {"macro":6,"target":"forge.osc2.level","start":0,"end":1},
            {"macro":7,"target":"forge.glide.time","start":0,"end":0.25}
        ]}
    })
}

fn track(fields: Value) -> Track {
    Track::new(TrackId::new(), "Forge", Rgb::new(1, 2, 3))
        .with_native_instrument(Some(NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: true,
            patch_json: json!({"version":1,"set":{"mode":"legato","glide.time":0,"osc1.level":0.3},
                "route":[{"slot":1,"source":"pressure","dest":"osc1.level","depth":-0.5}]})
            .to_string(),
        }))
        .with_passthrough(Passthrough::from_json(fields.to_string()))
}

fn play(mut instrument: StudioInstrument, pressure: f32) -> Stereo {
    assert!(is_installed());
    let on = |sample, pitch| Event::NoteOn {
        sample,
        channel: 0,
        pitch,
        note_id: i32::from(pitch),
        velocity: 1.,
    };
    let events = [
        on(0, 48),
        Event::Pressure {
            sample: 200,
            value: pressure,
        },
        on(STEP as u32, 72),
    ];
    let [mut l, mut r] = [[f32::NAN; FRAMES]; 2];
    assert_no_alloc(|| instrument.process(&events, &mut l, &mut r)).unwrap();
    assert!(l.iter().chain(&r).all(|x| x.is_finite()));
    [l, r]
}

fn live(track: &Track, pressure: f32) -> Stereo {
    play(
        StudioInstrument::prepare_for_track(track, RATE, FRAMES).unwrap(),
        pressure,
    )
}

#[test]
fn stock_manual_bases_match_direct_midi_and_glide_changes_the_second_note() {
    let mut fields = stock();
    let owner = track(fields.clone());
    let actual = live(&owner, 0.);
    assert!(actual[0].iter().any(|x| x.abs() > 0.001));

    // Bind through the arrangement path, supplying the two overlapping gates
    // explicitly so this comparison needs neither backing media nor a mixer.
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Live",
        "2026-01-01T00:00:00Z",
        "0.1.0",
    ))
    .with_track(Arc::new(owner.clone()));
    let map = ConstantTempoMap::new(doc.tempo(), RATE).unwrap();
    let (patch, _) = BoundSource::live_midi(
        &doc,
        &owner,
        owner.native_instrument().unwrap(),
        &map,
        &mut RecipeBanks::default(),
    )
    .unwrap();
    let notes =
        [(0, 0, 48, 0), (400, 1, 72, 16)].map(|(start, lane, key, note_tick)| CompiledNote {
            start,
            lane,
            key,
            note_tick,
            velocity: 127,
            off: 2400,
        });
    let mut score = ForgeNode::prepare(map, patch, &notes).unwrap();
    let positions = std::array::from_fn::<_, FRAMES, _>(|i| i as i64);
    let [mut left, mut right] = [[0.; FRAMES]; 2];
    assert_no_alloc(|| score.render(&positions, &mut left, &mut right));
    for (channel, expected) in [left, right].iter().enumerate() {
        for (frame, x) in expected.iter().enumerate() {
            assert_eq!(
                actual[channel][frame].to_bits(),
                x.to_bits(),
                "{channel}:{frame}"
            );
        }
    }

    fields[MusicRack::KEY]["macros"][6] = json!(0);
    let instant = live(&track(fields.clone()), 0.);
    assert_eq!(instant[0][..STEP], actual[0][..STEP]);
    assert_ne!(instant[0][STEP..], actual[0][STEP..]);
    fields[MusicRack::KEY]["macros"][4] = json!(0);
    assert_eq!(live(&track(fields), 0.), [[0.; FRAMES]; 2]);
}

#[test]
fn manual_snapshot_ignores_macro_playback_but_keeps_live_pressure() {
    let mut fields = stock();
    let plain = live(&track(fields.clone()), 0.);
    fields[macro_lanes::KEY] = json!({"version":1,"lanes":[{"target":"rack.macro.5",
        "points":[{"tick":0,"value":0,"shape":"step"}]}]});
    let owner = track(fields);
    assert_eq!(live(&owner, 0.), plain);
    let pressed = live(&owner, 1.);
    assert_eq!(plain[0][..200], pressed[0][..200]);
    assert_ne!(plain[0][200..], pressed[0][200..]);
}

#[test]
fn no_rack_and_bypass_keep_the_normal_patch_signal() {
    let owner = track(json!({}));
    let patch = &owner.native_instrument().unwrap().patch_json;
    let original = play(
        StudioInstrument::prepare(patch, RATE, FRAMES).unwrap(),
        0.25,
    );
    assert!(original[0].iter().any(|x| x.abs() > 0.001));
    assert_eq!(live(&owner, 0.25), original);
    let mut bypass = stock();
    bypass[MusicRack::KEY]["bypass"] = json!(true);
    assert_eq!(live(&track(bypass), 0.25), original);
}

#[test]
fn requires_enabled_typed_slot_and_valid_mapping() {
    let owner = track(stock());
    let mut disabled = owner.native_instrument().unwrap().clone();
    disabled.enabled = false;
    let mut invalid = stock();
    invalid[RACK_KEY]["mappings"][0]["macro"] = json!(9);
    for bad in [
        owner.clone().with_native_instrument(None),
        owner.with_native_instrument(Some(disabled)),
        track(invalid),
    ] {
        assert!(matches!(
            StudioInstrument::prepare_for_track(&bad, RATE, FRAMES),
            Err(ForgeLiveError::InvalidPatch)
        ));
    }
}
