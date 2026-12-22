use super::{
    Capture,
    rt::{LinearSmoother, PositionHistory, StereoDelay},
};
use rizz_core::TempoBpm;
use rizz_dsp::forge::presets;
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
    Ramp(usize, i32, f64),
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
        "ramp14" => Input::Ramp(live::BEND, sample as i32, field(3)? as f64 / 16384.),
        "ramp_pressure" => Input::Ramp(live::PRESSURE, sample as i32, field(3)? as f64 / 127.),
        "cc64" => point(live::SUSTAIN, field(3)? as f64 / 127.),
        "wheel" => point(live::WHEEL, field(3)? as f64 / 127.),
        "control" => {
            let index = field(2)?;
            let value = event[3].as_f64().ok_or("value")?;
            if !(0..7).contains(&index) || !(0.0..=1.0).contains(&value) {
                return Err("control range".into());
            }
            point(index as usize, value)
        }
        "all_notes_off" => point(live::ALL_NOTES_OFF, 0.),
        "panic" => point(live::PANIC, 0.),
        "tempo" | "fader_db" | "swap" | "program" | "reject-stale-generation" => return Ok(None),
        _ => return Err("unmapped event".into()),
    }))
}

pub(super) fn run(case: &Value) -> Result<Capture, String> {
    let preset = presets::find(case["preset"].as_str().ok_or("preset")?).ok_or("unknown preset")?;
    if let Some(index) = case["factory_index"].as_u64()
        && presets::ALL.get(index as usize).map(|p| p.name) != Some(preset.name)
    {
        return Err("catalog drift".into());
    }
    let mut cap = Capture::new(case);
    let mut patch = preset.patch_json();
    if let Some(copies) = case.get("probe_unison") {
        if !case["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("music-cost-"))
            || !matches!(copies.as_u64(), Some(1 | 3 | 7 | 16))
        {
            return Err("invalid cost probe".into());
        }
        let mut raw: Value = serde_json::from_str(&patch).map_err(|e| e.to_string())?;
        raw["set"]["osc1.unison"] = copies.clone();
        raw["set"]["osc1.detune"] = json!(0.18);
        patch = raw.to_string();
    }
    let params = live::patch_parameters(&patch);
    let mut control = ControlState::new(Arc::new(ParameterBank::new(params)));
    control.sample_rate = 48000;
    control.maxblock = 512;
    let mut prepare = |raw: &str| {
        control
            .prepare_generation(raw, live::patch_parameters(raw))
            .map_err(|err| format!("prepare {err:?}"))
    };
    let mut active = prepare(&patch)?;
    cap.state.push(
        json!({"patch_blake3":blake3::hash(patch.as_bytes()).to_hex().to_string(), "params":params,
        "node_latency":active.render.node.as_ref().ok_or("node")?.latency_frames()}),
    );
    let events = case["events"].as_array().ok_or("events")?;
    for event in events {
        if matches!(event[1].as_str(), Some("swap" | "program"))
            && !cap.spans.iter().any(|(s, _)| event[0] == *s)
        {
            return Err("generation change not at boundary".into());
        }
    }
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
        Some(id) if id.starts_with("music-") => (),
        _ => return Err("unknown Forge scenario".into()),
    }
    let (mut l, mut r) = ([0_f32; 512], [0_f32; 512]);
    for (start, len) in cap.spans.clone() {
        let end = start + len;
        let swap = events.iter().find(|e| e[0] == start && e[1] == "swap");
        let program = events.iter().find(|e| e[0] == start && e[1] == "program");
        let mut replacement = if let Some(change) = program {
            let new_patch = presets::find(change[2].as_str().ok_or("program")?)
                .ok_or("unknown program")?
                .patch_json();
            Some(prepare(&new_patch)?)
        } else if swap.is_some() {
            Some(prepare(&patch)?)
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
        let mut gates = [None; 128];
        let mut used = 0;
        let ok = cap.measure(|| {
            // The incoming generation is fully prepared. Retain the outgoing
            // box until after measurement, including all its voice resources.
            if program.is_some()
                && let Some(next) = &mut replacement
            {
                std::mem::swap(&mut active, next);
            }
            let values = &active.params.values;
            let render = &mut active.render;
            if swap.is_some()
                && let Some(next) = &mut replacement
            {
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
                        Input::Ramp(index, offset, value) => {
                            render.automation.push(index, offset, value, n)
                        }
                        Input::Point(index, offset, value) => {
                            // Prevent the adapter's interpolation from anticipating a MIDI step.
                            if offset > 0 && index <= live::BEND {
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
        let render = &active.render;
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
        if case.get("factory_index").is_some() {
            let row = cap.state.last_mut().ok_or("missing trace")?;
            row["program"] = json!(program.map(|e| &e[2]));
            row["controls"] = json!(
                (0..live::PARAM_COUNT)
                    .map(|i| render.automation.final_value(i, len as i32))
                    .collect::<Vec<_>>()
            );
            let mut edges = Vec::new();
            for event in events.iter().filter(|e| e[1] == "control") {
                let at = event[0].as_u64().ok_or("frame")? as usize;
                let index = event[2].as_u64().ok_or("index")? as usize;
                for frame in [at.saturating_sub(1), at] {
                    if (start..end).contains(&frame) && index < 7 {
                        edges.push(json!([
                            frame,
                            index,
                            render.automation.value_at(index, (frame - start) as i32)
                        ]));
                    }
                }
            }
            row["automation_edges"] = json!(edges);
        }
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
