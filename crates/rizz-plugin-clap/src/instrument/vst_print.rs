//! VST3 printing uses the same prevalidated, sorted score as CLAP. The app
//! runs this work in a disposable child after checking instrument consent.
use super::{
    BLOCK, InstrumentParameter, InstrumentPrint, MAX_INSTRUMENT_PARAMETERS, Message, Patch, Score,
    TIMEOUT_ERROR,
};
use crate::{InstrumentEvents, vst3::VstInstance};
use rizz_core::plugin_api::PluginInstance;
use std::{ffi::CString, path::Path, time::Instant};

pub(super) fn open(path: &Path, id: &CString, patch: Patch) -> Result<VstInstance, String> {
    if !rizz_plugin::is_vst3_binary(path) {
        return Err("Invalid VST3 module path".into());
    }
    let mut instance = VstInstance::load_for_role(
        path,
        id.to_str().map_err(|_| "Invalid VST3 ID")?,
        Some(true),
    )
    .map_err(|e| e.to_string())?;
    instance.enable_instrument().map_err(|e| e.to_string())?;
    if let Patch::Restore(bytes) = patch {
        instance.load_state(&bytes).map_err(|e| e.to_string())?;
    }
    Ok(instance)
}

pub(super) fn parameters(instance: &VstInstance) -> Result<Vec<InstrumentParameter>, String> {
    let ids = instance.automatable();
    let params = instance.params();
    if params.len() > MAX_INSTRUMENT_PARAMETERS as usize {
        return Err("Too many VST3 instrument parameters".into());
    }
    Ok(params
        .into_iter()
        .filter(|p| !p.is_read_only && !p.is_stepped && !p.is_hidden && ids.contains(&p.id))
        .filter_map(|p| {
            let current = crate::param_ui::normalize_param(&p, instance.param_value(p.id)?)?;
            Some(InstrumentParameter {
                id: p.id,
                name: p.name,
                min: p.min,
                max: p.max,
                current,
            })
        })
        .collect())
}

pub(super) fn render(
    path: &Path,
    id: &CString,
    patch: Patch,
    mut score: Score,
    deadline: Instant,
) -> Result<InstrumentPrint, String> {
    let capture = !matches!(patch, Patch::Default);
    let mut instance = open(path, id, patch)?;
    if score
        .edges
        .iter()
        .any(|e| matches!(e.message, Message::Parameter(_)))
    {
        super::parameters::resolve(&mut score.edges, &parameters(&instance)?)?;
    }
    instance
        .activate(score.rate, BLOCK as u32)
        .map_err(|e| e.to_string())?;
    let latency = instance.latency_samples() as usize;
    let limit = 10 * score.rate as usize;
    if latency > limit {
        return Err("Excessive VST3 latency".into());
    }
    let last = score
        .edges
        .iter()
        .rev()
        .find(|e| matches!(e.message, Message::Off(_)))
        .ok_or("No notes")?
        .frame;
    let mut audio = instance.take_processor().map_err(|e| e.to_string())?;
    let length = score
        .frames
        .max(last + instance.tail_samples().min(limit as u32) as usize);
    let end = (length + latency).max(last + 1);
    let mut frames = Vec::new();
    frames
        .try_reserve_exact(length)
        .map_err(|_| "Instrument render too large")?;
    let mut pending = score.edges.as_slice();
    let mut events = InstrumentEvents::with_capacity(pending.len());
    let mut left = [0.0; BLOCK];
    let mut right = [0.0; BLOCK];
    for pos in (0..end).step_by(BLOCK) {
        if Instant::now() >= deadline {
            return Err(TIMEOUT_ERROR.into());
        }
        let n = BLOCK.min(end - pos);
        let (now, rest) = pending.split_at(pending.partition_point(|e| e.frame < pos + n));
        if now.len() > crate::vst3::VstProcessor::PRINT_EVENT_LIMIT {
            return Err("Too many events in a VST3 print block".into());
        }
        pending = rest;
        events.clear();
        for edge in now {
            let at = (edge.frame - pos) as u32;
            match &edge.message {
                Message::Parameter(e) => events.parameter(
                    at,
                    e.param_id().ok_or("Invalid VST3 parameter")?.get(),
                    e.value(),
                ),
                Message::On(e) => events.note(
                    at,
                    e.pckn().raw_note_id() as u32,
                    e.pckn().raw_key() as u8,
                    (e.velocity() * 127.).round() as u8,
                ),
                Message::Off(e) => events.note(
                    at,
                    e.pckn().raw_note_id() as u32,
                    e.pckn().raw_key() as u8,
                    0,
                ),
            }
        }
        left.fill(0.0);
        right.fill(0.0);
        let time = crate::PluginTransport::new(&score.map, pos as i64, true, None);
        audio.play(&mut left[..n], &mut right[..n], &events, Some(time));
        let requests = instance.poll_main_thread();
        // Poll applied feedback to the controller. There is no UI consumer in
        // the print child, so release the notifications after each block.
        drop(instance.take_param_changes());
        if instance.processing_failed() {
            return Err("VST3 instrument failed during print".into());
        }
        if requests.restart || requests.latency_changed {
            return Err("VST3 instrument requested a layout or latency restart; retry print after reactivation".into());
        }
        for i in latency.saturating_sub(pos)..n.min((length + latency).saturating_sub(pos)) {
            if !left[i].is_finite() || !right[i].is_finite() {
                return Err("Invalid VST3 output".into());
            }
            frames.push([left[i], right[i]]);
        }
    }
    drop(audio);
    instance.deactivate();
    let state = if capture {
        instance.save_state().map_err(|e| e.to_string())?
    } else {
        Vec::new()
    };
    Ok(InstrumentPrint { frames, state })
}
