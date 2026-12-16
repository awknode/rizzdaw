//! Expand an A7 wobble into the same M2 graph used by the live plan and
//! compatibility printer. Never rewrite a preset or an existing insert.
use super::{
    Arc, Document, Track, Value, catalog, device, effect_limit, modulate, text, track_index,
};
use rizz_core::{BuiltinKind, DeviceId, DeviceKind};
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
use serde_json::json;

fn window(bars: &Value) -> Result<(i64, i64), String> {
    let Some([first, last]) = bars.as_array().map(Vec::as_slice) else {
        return Err("bars: expected [first, last]".into());
    };
    let bar = |v: &Value| {
        v.as_i64()
            .filter(|b| (1..=catalog::LAST_TICK / 3840).contains(b))
            .ok_or("bars: expected positive whole bars in the project timeline")
    };
    let (first, last) = (bar(first)?, bar(last)?);
    if first > last {
        return Err("bars: last bar precedes first".into());
    }
    Ok(((first - 1) * 3840, last * 3840))
}

// A zero LFO depth alone leaves a low-pass in the signal path. A newly
// created insert also needs an exact dry step on each side of the range.
fn wet_lane(track: &Track, device: DeviceId, start: i64, end: i64) -> Result<Track, String> {
    let mut bank = Lanes::read(track)?;
    let point = |tick, value| Point {
        tick,
        value,
        shape: Shape::Step,
    };
    let mut points = Vec::with_capacity(3);
    if start != 0 {
        points.push(point(0, 0.));
    }
    points.extend([point(start, 100.), point(end, 0.)]);
    bank.lanes.push(Lane {
        device,
        parameter: Parameter::Builtin {
            kind: BuiltinKind::AutoFilter,
            key: "mix".into(),
        },
        points,
    });
    Ok(track.clone().with_passthrough(bank.apply(track)?))
}

// A reused filter keeps its mode and wet automation. Don't report a vowel
// assignment on a mode that ignores it, or target a wholly dry span (e.g.
// a second disjoint request on a previously range-gated insert).
fn reusable(
    track: &Track,
    slot: &rizz_core::DeviceSlot,
    range: Option<(i64, i64)>,
    vowel: bool,
) -> Result<(), String> {
    if vowel {
        let mode = rizz_dsp::builtin_params(BuiltinKind::AutoFilter)
            .iter()
            .find(|p| p.key == "mode")
            .ok_or("Auto Filter mode missing")?;
        let current = slot.params().get("mode").unwrap_or(mode.default);
        if mode
            .choice_index("formant")
            .is_none_or(|i| current != i as f32)
        {
            return Err("vowel: existing Auto Filter must be in formant mode".into());
        }
    }
    let (start, end) = range.unwrap_or((0, catalog::LAST_TICK + 1));
    let bank = Lanes::read(track)?;
    let mix=bank.lanes.iter().find(|lane|lane.device==slot.id() && matches!(&lane.parameter, Parameter::Builtin{kind:BuiltinKind::AutoFilter,key} if key=="mix") && !lane.points.is_empty());
    let wet = match mix {
        Some(lane) => {
            [start, end - 1]
                .into_iter()
                .any(|t| lane.at(t).is_some_and(|x| x > 0.))
                || lane
                    .points
                    .iter()
                    .any(|p| (start..end).contains(&p.tick) && p.value > 0.)
        }
        None => slot.params().get("mix").unwrap_or(100.) > 0.,
    };
    if !wet {
        return Err("track: existing Auto Filter mix is dry throughout the requested range".into());
    }
    Ok(())
}

pub(in crate::agent) fn wobble(
    doc: &Document,
    a: &Value,
    instrument: bool,
    remaining: &mut usize,
) -> Result<Arc<Document>, String> {
    let index = track_index(doc, text(a, "track")?)?;
    let track = &doc.tracks()[index];
    rizz_engine::freeze::ensure_editable(track)?;
    let range = a.get("bars").map(window).transpose()?;
    let rates = a["pattern"]
        .as_array()
        .filter(|v| (1..=32).contains(&v.len()))
        .ok_or("pattern: expected 1–32 divisions")?;
    if rates.iter().all(|v| v == "hold") {
        return Err("pattern: include a synced division".into());
    }
    let length = a
        .get("step")
        .map_or(Ok("1/4"), |v| v.as_str().ok_or("step: expected a division"))?;
    let steps: Vec<_> = rates
        .iter()
        .map(|rate| json!({"length":length,"rate":rate}))
        .collect();
    let mut source = json!({"type":"lfo","shape":"sine","sync":"1/4","phase_deg":90.,
        "pattern":{"mode":"reset","steps":steps}});
    rizz_engine::modulators::rate_pattern(&source["pattern"], "pattern")?;
    if let Some((start, end)) = range {
        source["depth_window"] = json!({"start_tick":start,"end_tick":end});
    }
    let depth = a["depth"].as_f64().unwrap_or(0.7);
    if depth as f32 <= 0. || depth > 1. {
        return Err("depth: expected a positive representable amount up to 1".into());
    }
    let vowel = a["vowel"].as_bool().unwrap_or(false);
    let mut updated = doc.clone();
    let mut targets = Vec::new();
    if instrument {
        targets.push(json!({"param":"forge:filter1.cutoff","depth":depth}));
        if vowel {
            targets.push(json!({"param":"forge:osc1.pos","depth":depth}));
        }
    } else {
        let mut filters = track
            .devices()
            .iter()
            .filter(|d| matches!(d.kind(), DeviceKind::Builtin(BuiltinKind::AutoFilter)));
        let id = if let Some(existing) = filters.next() {
            if filters.next().is_some() || !existing.enabled() {
                return Err("track: expected one enabled Auto Filter or none".into());
            }
            reusable(track, existing, range, vowel)?;
            existing.id()
        } else {
            *remaining = remaining
                .checked_sub(1 + usize::from(range.is_some()))
                .ok_or("Expanded wobble exceeds the recipe action limit")?;
            let mode = if vowel { "formant" } else { "low_pass" };
            updated = device::edit(
                doc,
                &json!({"track":track.id(),"type":"builtin.auto_filter",
                "params":{"mode":mode,"cutoff_hz":800.,"lfo_depth":0.}}),
                "insert",
            )?;
            let new = &updated.tracks()[index];
            let id = new.devices().last().ok_or("Missing Auto Filter")?.id();
            if let Some((start, end)) = range {
                let wet = wet_lane(new, id, start, end)?;
                effect_limit(&updated, index, &wet)?;
                let mut tracks = updated.tracks().to_vec();
                tracks[index] = wet.into();
                updated = updated.with_tracks(tracks);
            }
            id
        };
        targets.push(json!({"device":id,"param":"cutoff_hz","depth":depth}));
        if vowel {
            targets.push(json!({"device":id,"param":"vowel","depth":depth,"polarity":"unipolar"}));
        }
    }
    let mut tracks = updated.tracks().to_vec();
    tracks[index] = modulate::append(
        &updated,
        &tracks[index],
        &json!({"source":source,"targets":targets}),
    )?
    .into();
    Ok(Arc::new(updated.with_tracks(tracks)))
}
