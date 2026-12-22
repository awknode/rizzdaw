//! UP18: Live loop-boundary event trace at stable ties, instrument state
//! continuity across live swap, and exact `applied` order in `seed_producer`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

fn build_forge_loop_session(slot_id: &str) -> Value {
    let track_id = "11111111-1111-4111-8111-111111111111";
    json!({
        "rizz": "project",
        "schema_version": 1,
        "app_version": "0.9.2",
        "project": {
            "id": "00000000-0000-4000-8000-000000000001",
            "title": "up18-live-loop-ties",
            "created_utc": "2026-12-22T00:00:00Z",
            "modified_utc": "2026-12-22T00:00:00Z",
            "tempo_bpm": 120.0,
            "ppq": 960,
            "sample_rate_hint": 48000,
            "loop": {
                "enabled": true,
                "start_ticks": 0,
                "end_ticks": 60
            },
            "media": [],
            "tracks": [
                {
                    "id": track_id,
                    "name": "forge0",
                    "color": "#648cc8",
                    "kind": "audio",
                    "volume_db": -6.0,
                    "pan": 0.0,
                    "clips": [],
                    "devices": [],
                    "org.rizzdaw.mix": {
                        "version": 2,
                        "role": "Track",
                        "output": null,
                        "sends": [],
                        "device_keys": [],
                        "duck_from": null,
                        "volume": [],
                        "pan": [],
                        "position": null
                    },
                    "org.rizzdaw.forge": {
                        "version": 1,
                        "enabled": true,
                        "id": slot_id,
                        "patch": {
                            "version": 1,
                            "set": {
                                "osc1.pos": 0.25,
                                "env1.attack": 0.0
                            },
                            "route": [
                                {
                                    "slot": 1,
                                    "source": "pressure",
                                    "dest": "osc1.pos",
                                    "depth": 0.25
                                }
                            ]
                        }
                    },
                    "org.rizzdaw.live-midi": 1
                }
            ],
            "master": {
                "volume_db": 0.0,
                "devices": []
            }
        }
    })
}

fn run_seed_producer_live(
    dir: &PathBuf,
    session: &Value,
    blocks: &[usize],
    total_frames: usize,
    events: &Value,
) -> (Value, Vec<f32>) {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).unwrap();
    let session_path = dir.join("session.rizz.json");
    let plan_path = dir.join("plan.json");
    fs::write(&session_path, serde_json::to_vec(session).unwrap()).unwrap();
    let plan = json!({
        "schema": "rizz-seeded-graph/v1",
        "rate": 48000,
        "channels": "LR f32le",
        "frames": total_frames,
        "blocks": blocks,
        "events": events,
    });
    fs::write(&plan_path, serde_json::to_vec(&plan).unwrap()).unwrap();

    let bin = env!("CARGO_BIN_EXE_seed_producer");
    let output = Command::new(bin)
        .args([
            "live",
            plan_path.to_str().unwrap(),
            session_path.to_str().unwrap(),
            dir.to_str().unwrap(),
        ])
        .output()
        .expect("launch seed_producer");
    assert!(
        output.status.success(),
        "seed_producer exited {:?}: stderr={}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );

    let receipt: Value =
        serde_json::from_slice(&fs::read(dir.join("receipt.json")).unwrap()).unwrap();
    let raw = fs::read(dir.join("master.f32le")).unwrap();
    assert_eq!(raw.len(), total_frames * 8);
    let samples: Vec<f32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&c| f32::from_le_bytes(c))
        .collect();
    (receipt, samples)
}

#[test]
fn up18_live_loop_boundary_ties_preserve_applied_order_instrument_state_and_pcm_invariance() {
    let slot_id = "22222222-2222-4222-8222-222222222222";
    let session = build_forge_loop_session(slot_id);
    // At 120 BPM, 48 kHz, PPQ 960: 1 tick = 25 samples => loop [0, 60) ticks = [0, 1500) samples.
    // Total 4750 frames = 3 full loop wraps (at 1500, 3000, 4500) + 250 samples => final tick 10.
    let total_frames = 4750usize;

    let events = json!([
        [0, "on", slot_id, 0, 60, 101, 0.85],
        // Exact loop wrap 1 (frame 1500): 6-way stable tie combining off + dual on + cc64 + pitch14 + pressure.
        [1500, "off", slot_id, 0, 60, 101],
        [1500, "on", slot_id, 0, 64, 102, 0.80],
        [1500, "on", slot_id, 0, 67, 103, 0.75],
        [1500, "cc64", slot_id, 0, 127],
        [1500, "pitch14", slot_id, 0, 10240],
        [1500, "pressure", slot_id, 0, 88],
        // Exact loop wrap 2 + callback boundary (frame 3000): structural swap + tied MIDI releases/onset.
        [3000, "same-identity"],
        [3000, "cc64", slot_id, 0, 0],
        [3000, "off", slot_id, 0, 64, 102],
        [3000, "on", slot_id, 0, 72, 104, 0.90],
        [3800, "off", slot_id, 0, 67, 103],
        [4200, "off", slot_id, 0, 72, 104]
    ]);

    let base_tmp = std::env::temp_dir().join(format!("up18-live-loop-ties-{}", std::process::id()));
    let dir_mid = base_tmp.join("mid_block_wrap");
    let dir_bnd = base_tmp.join("boundary_wrap");

    // Pattern A: frame 1500 falls mid-block inside [1024, 512] (offset 476); frame 3000 is a boundary.
    let (rec_mid, pcm_mid) = run_seed_producer_live(
        &dir_mid,
        &session,
        &[512, 512, 512, 464, 500, 500],
        total_frames,
        &events,
    );
    // Pattern B: both frame 1500 and frame 3000 fall on exact callback boundaries.
    let (rec_bnd, pcm_bnd) =
        run_seed_producer_live(&dir_bnd, &session, &[500, 500, 500], total_frames, &events);

    let _ = fs::remove_dir_all(&base_tmp);

    // 1. Exact applied order at every stable tie (both mid-block wrap and boundary wrap).
    assert_eq!(rec_mid["mode"], "live");
    assert_eq!(rec_bnd["mode"], "live");
    assert_eq!(rec_mid["gaps"], json!([]));
    assert_eq!(rec_bnd["gaps"], json!([]));
    assert_eq!(rec_mid["applied"], events);
    assert_eq!(rec_bnd["applied"], events);

    // 2. Exact wrapped final transport tick position: 4750 mod 1500 = 250 samples = 10 ticks.
    assert_eq!(rec_mid["state"]["position_ticks"], 10);
    assert_eq!(rec_bnd["state"]["position_ticks"], 10);
    assert_eq!(rec_mid["state"]["playing"], true);
    assert_eq!(rec_bnd["state"]["playing"], true);

    // 3. Finite, non-silent instrument output across pre-wrap, post-wrap-1, and post-swap-2 regions.
    assert!(pcm_mid.iter().all(|s| s.is_finite()));
    let peak_pre = pcm_mid[..3000].iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let peak_wrap1 = pcm_mid[3000..6000]
        .iter()
        .fold(0.0f32, |m, s| m.max(s.abs()));
    let peak_post_swap = pcm_mid[6000..8400]
        .iter()
        .fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(peak_pre > 1e-3, "pre-wrap Forge note silent: {peak_pre}");
    assert!(peak_wrap1 > 1e-3, "post-wrap-1 chord silent: {peak_wrap1}");
    assert!(
        peak_post_swap > 1e-3,
        "post-same-identity-swap instrument silent: {peak_post_swap}"
    );

    // 4. Bit-for-bit identical master PCM & SHA-256 regardless of whether loop wrap 1 fell
    //    mid-block (offset 476) or on a callback boundary.
    assert_eq!(rec_mid["outputs"]["master"], rec_bnd["outputs"]["master"]);
    for (i, (a, b)) in pcm_mid.iter().zip(&pcm_bnd).enumerate() {
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "mid-block vs boundary loop-wrap PCM diverged at sample {i}"
        );
    }
}
