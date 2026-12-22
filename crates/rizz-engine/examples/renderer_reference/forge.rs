use super::{
    Capture,
    rt::{LinearSmoother, PositionHistory, StereoDelay},
};
use rizz_core::TempoBpm;
use rizz_engine::{
    MASTER_MIX_PARAMS,
    forge_live::{self as live, AdapterEvent, ControlState, ParameterBank},
    forge_node::LiveGate,
};
use serde_json::{Value, json};
use std::sync::Arc;

enum Input {
    Gate(AdapterEvent),
    Point(usize, i32, f64),
}

// Host decoding is control-side. Carry the exact f32 velocity and signed ID.
fn decode(event: &Value, base: usize) -> Result<Option<Input>, String> {
    let sample = (event[0].as_u64().ok_or("frame")? as usize - base) as u32;
    let field = |i: usize| event[i].as_i64().ok_or_else(|| "integer field".to_owned());
    let point = |index, value| Input::Point(index, sample as i32, value);
    Ok(Some(match event[1].as_str().ok_or("event")? {
        "on" => Input::Gate(AdapterEvent::NoteOn {
            sample,
            channel: field(2)? as u8,
            pitch: field(3)? as u8,
            note_id: field(4)? as i32,
            velocity: event[5].as_f64().ok_or("velocity")? as f32,
        }),
        "off" => Input::Gate(AdapterEvent::NoteOff {
            sample,
            channel: field(2)? as u8,
            pitch: field(3)? as u8,
            note_id: field(4)? as i32,
        }),
        "pressure" => point(live::PRESSURE, field(3)? as f64 / 127.),
        "pitch14" => point(live::BEND, field(3)? as f64 / 16384.),
        "cc64" => point(live::SUSTAIN, field(3)? as f64 / 127.),
        "all_notes_off" => point(live::ALL_NOTES_OFF, 0.),
        "panic" => point(live::PANIC, 0.),
        "tempo" | "fader_db" | "swap" | "reject-stale-generation" => return Ok(None),
        _ => return Err("unmapped event".into()),
    }))
}

pub(super) fn run(case: &Value) -> Result<Capture, String> {
    if case["preset"] != "Wobble 1/8T" {
        return Err("unmapped preset".into());
    }
    let mut cap = Capture::new(case);
    let patch = live::factory_patch();
    let params = live::patch_parameters(&patch);
    let mut control = ControlState::new(Arc::new(ParameterBank::new(params)));
    control.sample_rate = 48000;
    control.maxblock = 512;
    let mut prepare = || {
        control
            .prepare_generation(&patch, params)
            .map_err(|err| format!("prepare {err:?}"))
    };
    let mut active = prepare()?;
    let values = &active.params.values;
    let render = &mut active.render;
    cap.state.push(
        json!({"patch_blake3":blake3::hash(patch.as_bytes()).to_hex().to_string(), "params":params,
        "node_latency":render.node.as_ref().ok_or("node")?.latency_frames()}),
    );
    let events = case["events"].as_array().ok_or("events")?;
    let mut tempos = Vec::new();
    let mut faders = Vec::new();
    for event in events {
        let at = event[0].as_i64().ok_or("sample")?;
        match event[1].as_str() {
            Some("tempo") => tempos.push((
                at,
                TempoBpm::new(event[2].as_f64().ok_or("bpm")?).map_err(|_| "bpm")?,
            )),
            Some("fader_db") => faders.push((
                at,
                rizz_dsp::db_to_lin(event[2].as_f64().ok_or("db")? as f32),
            )),
            _ => (),
        }
    }
    cap.latency = case["latency"].as_u64().unwrap_or(0) as usize;
    if cap.latency > 512 {
        return Err("delay bound".into());
    }
    let latency = cap.latency;
    let mut history = PositionHistory::for_plan(latency, true);
    let mut delay = StereoDelay::new(latency);
    let mut fader = LinearSmoother::new(
        1.,
        LinearSmoother::ramp_samples(MASTER_MIX_PARAMS[0].smoothing_ms, 48000),
    );
    let mut clock = vec![(-1_i64, 0_f64, 0_f32); case["frames"].as_u64().unwrap() as usize];
    let mut bpm = TempoBpm::DEFAULT;
    let mut anchor = (0_i64, 0_f64);
    match case["id"].as_str() {
        Some("forge-expression") => cap.gaps.push("Adapter performance controls are global, not per MIDI channel".into()),
        Some("tempo-history") => cap.gaps.push("Component chain: live transport + production delay/history/smoother; no document tempo plan swap".into()),
        Some("swap-active") => cap.gaps.push("Forge node transfers only; unity bus topology and stale graph admission unsupported".into()),
        _ => return Err("unknown Forge scenario".into()),
    }
    let (mut l, mut r) = ([0_f32; 512], [0_f32; 512]);
    for (start, len) in cap.spans.clone() {
        let end = start + len;
        let swap = events.iter().find(|e| e[0] == start && e[1] == "swap");
        let mut replacement = if swap.is_some() {
            Some(prepare()?)
        } else {
            None
        };
        // Keep the outer callback unchanged. Only host tempo anchors require a subspan.
        let mut cuts = vec![start];
        cuts.extend(
            tempos
                .iter()
                .map(|(at, _)| *at as usize)
                .filter(|&at| start < at && at < end),
        );
        cuts.push(end);
        let mut parts = Vec::new();
        for pair in cuts.windows(2) {
            let (base, stop) = (pair[0], pair[1]);
            let mut input = Vec::new();
            for e in events {
                if (base..stop).contains(&(e[0].as_u64().ok_or("offset")? as usize))
                    && let Some(item) = decode(e, base)?
                {
                    input.push(item);
                }
            }
            parts.push((base, stop, input));
        }
        let mut gates = [None; 32];
        let mut used = 0;
        let ok = cap.measure(|| {
            if let Some(next) = &mut replacement {
                let (Some(new), Some(old)) = (&mut next.render.node, &mut render.node) else {
                    return false;
                };
                if !new.transfer_from(old) {
                    return false;
                }
                std::mem::swap(new, old);
            }
            for (base, stop, inputs) in &parts {
                let (base, stop) = (*base, *stop);
                let n = (stop - base) as i32;
                if let Some(&(_, next)) = tempos.iter().find(|(at, _)| *at == base as i64) {
                    anchor.1 += (base as i64 - anchor.0) as f64 * bpm.get() / 2880000.;
                    anchor.0 = base as i64;
                    bpm = next;
                    let Some(node) = &mut render.node else {
                        return false;
                    };
                    node.set_live_transport(bpm.get(), anchor.0, anchor.1);
                }
                render.adapter_events.clear();
                render.automation.reset(values);
                for input in inputs {
                    match *input {
                        Input::Gate(e) => live::push_adapter(render, e),
                        Input::Point(index, offset, value) => {
                            // Prevent the adapter's interpolation from anticipating a MIDI step.
                            if offset > 0 && matches!(index, live::BEND | live::PRESSURE) {
                                let held = render.automation.value_at(index, offset - 1);
                                render.automation.push(index, offset - 1, held, n);
                            }
                            render.automation.push(index, offset, value, n);
                        }
                    }
                }
                render.sort_adapter_events();
                render.merge_and_convert(n);
                for gate in &render.live_events {
                    if used == gates.len() {
                        return false;
                    }
                    gates[used] = Some((base + gate.sample as usize, gate.gate));
                    used += 1;
                }
                let (left, right) = (
                    &mut l[base - start..stop - start],
                    &mut r[base - start..stop - start],
                );
                if !render.render_live_block(base as i64, left, right) {
                    return false;
                }
                render.finish_control_levels(n);
                live::flush_automation_params(values, &render.automation, n);
                if latency != 0 {
                    delay.process(left, right);
                    let positions = &render.positions[..n as usize];
                    for (i, (at, tempo)) in history.clocked(latency, positions, bpm).enumerate() {
                        if let Some(&(_, target)) = faders.iter().find(|(frame, _)| *frame == at) {
                            fader.set_target(target);
                        }
                        let gain = fader.next_value();
                        clock[base + i] = (at, tempo.get(), gain);
                        left[i] *= gain;
                        right[i] *= gain;
                    }
                    history.record(positions, bpm);
                }
            }
            true
        });
        if !ok || render.dropped_events != 0 {
            return Err(format!("render/transfer failed at {start}"));
        }
        let [left, right] = cap.audio.get_mut("master").ok_or("master")?;
        left[start..end].copy_from_slice(&l[..len]);
        right[start..end].copy_from_slice(&r[..len]);
        let node = render.node.as_ref().ok_or("node")?;
        if node.invalid_samples() != 0 {
            return Err(format!("invalid DSP at {start}"));
        }
        let emitted: Vec<_> = gates
            .iter()
            .flatten()
            .map(|(at, gate)| match gate {
                LiveGate::NoteOn {
                    lane,
                    key,
                    velocity,
                } => json!([at, "on", lane, key, velocity]),
                LiveGate::NoteOff { lane } => json!([at, "off", lane]),
                LiveGate::Panic => json!([at, "panic"]),
            })
            .collect();
        cap.state.push(json!({"end":end,"transfer":swap.is_some(),"gates":emitted,
            "lanes":render.lanes.lane_note_id,"keys":render.lanes.lane_key,"sustain":render.lanes.sustain,
            "sustained":render.lanes.sustained,"tail":node.has_pending_tail(),"cutoff0":node.cutoff_hz(0),
            "bend":render.automation.final_value(live::BEND,len as i32),
            "pressure":render.automation.final_value(live::PRESSURE,len as i32)}));
    }
    if latency != 0 {
        let mut changes = Vec::new();
        for (i, &(at, bpm, gain)) in clock.iter().enumerate() {
            let expected = if i < latency {
                -1
            } else {
                (i - latency) as i64
            };
            if at != expected || (at >= 0 && bpm != if at < 23999 { 120. } else { 90. }) {
                return Err(format!("wrong clock at {i}"));
            }
            if (23998..=24002).contains(&at) {
                changes.push((i, at, bpm, gain));
            }
        }
        cap.state.push(json!({"clock_edges":changes}));
    }
    Ok(cap)
}
