//! Host-neutral PCM side of scripts/verify_portable.py. The companion lib
//! tests exercise the actual adapter; this is not a plugin loader.
use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap};
use rizz_dsp::forge::presets;
use rizz_engine::{
    alloc_guard, compose,
    forge_live::{
        AdapterEvent, RenderState, decode_session_state, factory_patch, patch_parameters,
        push_adapter,
    },
    forge_node::ForgeNode,
    forge_patch::RecipeBanks,
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;

fn pcm(mut render: RenderState, frames: usize) -> Vec<u8> {
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    alloc_guard::assert_no_alloc(|| {
        render.sort_adapter_events();
        render.merge_and_convert(frames as i32);
        render.adapter_events.clear();
        assert!(render.render_live_block(0, &mut left, &mut right));
    });
    assert_eq!(render.dropped_events, 0);
    left.into_iter()
        .zip(right)
        .flat_map(|(l, r)| [l, r])
        .flat_map(f32::to_le_bytes)
        .collect()
}

// Same generated D-minor short hook, transport and tail as dry_hook_fixture
// and direct_dry_hook_render in src/tests.rs, independent of the Linux loader.
fn hook_state(banks: &mut RecipeBanks) -> RenderState {
    let pattern = compose::generate(&json!({
        "style": "hook", "root": 62, "scale": "minor", "bars": 1,
    }))
    .unwrap();
    let map = ConstantTempoMap::new(TempoBpm::new(124.).unwrap(), 48000).unwrap();
    let frames = map.ticks_to_samples(Ticks::BAR + Ticks::BEAT).get() as usize;
    assert_eq!(frames, 116_129);
    let patch = factory_patch();
    let mut node = ForgeNode::prepare(map, banks.bind(&patch).unwrap(), &[]).unwrap();
    node.set_live_transport(124., 0, 0.);
    let mut render = RenderState::prepared(node, frames);
    render.automation.initial = patch_parameters(&patch);
    let notes = pattern["notes"].as_array().unwrap();
    let expected = [(62, 100), (65, 84), (69, 96), (65, 94), (64, 80), (62, 102)];
    assert_eq!(notes.len(), expected.len());
    for (i, note) in notes.iter().enumerate() {
        let pitch = note["key"].as_u64().unwrap() as u8;
        let velocity = note["velocity"].as_u64().unwrap() as u8;
        assert_eq!((pitch, velocity), expected[i]);
        let start = note["start"].as_i64().unwrap();
        let end = start + note["duration"].as_i64().unwrap();
        let note_id = 40 + i as i32;
        push_adapter(
            &mut render,
            AdapterEvent::NoteOn {
                sample: map.ticks_to_samples(Ticks(start)).get() as u32,
                channel: 0,
                pitch,
                note_id,
                velocity: f32::from(velocity) / 127.,
            },
        );
        push_adapter(
            &mut render,
            AdapterEvent::NoteOff {
                sample: map.ticks_to_samples(Ticks(end)).get() as u32,
                channel: 0,
                pitch,
                note_id,
            },
        );
    }
    render
}

#[test]
#[ignore = "run via scripts/verify_portable.py run OUTPUT"]
fn capture_portable_pcm() {
    let out = PathBuf::from(std::env::var_os("FORGE_PORTABLE_OUTPUT").unwrap());
    let plan: Value = serde_json::from_slice(&fs::read(out.join("plan.json")).unwrap()).unwrap();
    let mut banks = RecipeBanks::default();
    assert_eq!(presets::ALL.len(), 128);
    for (index, preset) in presets::ALL.iter().enumerate() {
        let case = &plan["cases"][index];
        assert_eq!(case["name"], preset.name);
        let frames = case["frames"].as_u64().unwrap() as usize;
        let rate = case["rate"].as_u64().unwrap() as u32;
        let mut capture = |class: &str| {
            let file = case[class].as_str().unwrap();
            let bytes = fs::read(format!("fixtures/portable-state/{file}")).unwrap();
            let state = decode_session_state(&bytes).unwrap();
            assert_eq!(state.patch_json, preset.patch_json());
            let map = ConstantTempoMap::new(TempoBpm::DEFAULT, rate).unwrap();
            let patch = banks.bind(&state.patch_json).unwrap();
            let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
            // Mirror the reactivation history in render_matrix_batch.
            if index > 0 {
                node.reset_live();
            }
            let mut render = RenderState::prepared(node, frames);
            render.automation.initial = state.params;
            push_adapter(
                &mut render,
                AdapterEvent::NoteOn {
                    sample: 1,
                    channel: 0,
                    pitch: case["key"].as_u64().unwrap() as u8,
                    velocity: case["velocity"].as_f64().unwrap() as f32,
                    note_id: -1,
                },
            );
            pcm(render, frames)
        };
        let exact = capture("exact");
        assert!(exact == capture("legacy"), "legacy PCM: {}", preset.name);
        fs::write(out.join(format!("{index:03}.f32le")), exact).unwrap();
    }
    fs::write(out.join("128.f32le"), pcm(hook_state(&mut banks), 116_129)).unwrap();
}

// Separate test-only replay. Compare each observed prefix to the original
// local capture before using any checkpoint for cross-platform diagnosis.
#[test]
#[ignore = "requires validated FORGE_PORTABLE_OUTPUT and fresh FORGE_TRACE_FILE"]
fn trace_portable_state() {
    let out = PathBuf::from(std::env::var_os("FORGE_PORTABLE_OUTPUT").unwrap());
    let trace = PathBuf::from(std::env::var_os("FORGE_TRACE_FILE").unwrap());
    let plan: Value = serde_json::from_slice(&fs::read(out.join("plan.json")).unwrap()).unwrap();
    let mut banks = RecipeBanks::default();
    let mut rows = Vec::new();
    for index in 0..=128usize {
        let case = &plan["cases"][index];
        let frames = case["frames"].as_u64().unwrap() as usize;
        let expected = fs::read(out.join(format!("{index:03}.f32le"))).unwrap();
        assert_eq!(expected.len(), frames * 8);
        let mut prepare = || {
            if index == 128 {
                return hook_state(&mut banks);
            }
            let file = case["exact"].as_str().unwrap();
            let bytes = fs::read(format!("fixtures/portable-state/{file}")).unwrap();
            let state = decode_session_state(&bytes).unwrap();
            let rate = case["rate"].as_u64().unwrap() as u32;
            let map = ConstantTempoMap::new(TempoBpm::DEFAULT, rate).unwrap();
            let patch = banks.bind(&state.patch_json).unwrap();
            let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
            if index > 0 {
                node.reset_live();
            }
            let mut render = RenderState::prepared(node, frames);
            render.automation.initial = state.params;
            push_adapter(
                &mut render,
                AdapterEvent::NoteOn {
                    sample: 1,
                    channel: 0,
                    pitch: case["key"].as_u64().unwrap() as u8,
                    velocity: case["velocity"].as_f64().unwrap() as f32,
                    note_id: -1,
                },
            );
            render
        };
        let mut ends = vec![1, 2, 256, 1024, frames];
        if index == 128 {
            for event in prepare().adapter_events {
                let at = event.sample() as usize;
                ends.extend([at, at + 1]);
            }
        }
        ends.sort_unstable();
        ends.dedup();
        for end in ends.into_iter().filter(|&end| end > 0 && end <= frames) {
            let mut render = prepare();
            render
                .adapter_events
                .retain(|e| (e.sample() as usize) < end);
            let mut l = vec![0.; end];
            let mut r = vec![0.; end];
            alloc_guard::assert_no_alloc(|| {
                render.sort_adapter_events();
                render.merge_and_convert(end as i32);
                render.adapter_events.clear();
                assert!(render.render_live_block(0, &mut l, &mut r));
            });
            let prefix = l
                .into_iter()
                .zip(r)
                .flat_map(|(l, r)| [l, r])
                .flat_map(f32::to_le_bytes);
            assert!(
                prefix.eq(expected[..8 * end].iter().copied()),
                "case {index}, prefix {end}"
            );
            let node = render.node.as_ref().unwrap();
            assert_eq!(render.frame, end as i64);
            assert_eq!(node.invalid_samples(), 0);
            assert_eq!(render.dropped_events, 0);
            let cutoff = (0..32).map(|slot| node.cutoff_hz(slot)).collect::<Vec<_>>();
            assert!(cutoff.iter().all(|x| x.is_finite()));
            rows.push(json!({
                "index": index, "end": end, "frame": render.frame,
                "events": format!("{:?}", render.live_events), "tail": node.has_pending_tail(),
                "keys": render.lanes.lane_key, "notes": render.lanes.lane_note_id,
                "sustain": render.lanes.sustain, "serial": render.lanes.serial,
                "parameters": render.automation.initial, "cutoff_hz": cutoff,
            }));
        }
    }
    let file = fs::File::create_new(trace).unwrap();
    serde_json::to_writer(file, &rows).unwrap();
}
