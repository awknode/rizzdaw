//! Mount as native_part::discovery to share the Notes editor's private guards.
use super::{Studio, draft_pending, selected, ui, workspace_sync};

pub(crate) fn busy(s: &Studio) -> bool {
    s.native.job.is_some()
        || draft_pending(s)
        || s.native.panel.as_ref().is_some_and(|p| {
            p.pending_instance_switch.is_some()
                || p.replacement.is_some()
                || !p.parked.is_empty()
                || p.editor
                    .as_ref()
                    .is_some_and(|e| e.stale || e.pending_switch.is_some() || e.descriptor_mismatch)
        })
}

pub(crate) fn eligible(s: &Studio) -> bool {
    s.song
        .doc()
        .tracks()
        .get(s.track)
        .is_some_and(|track| track.clips().is_empty())
        && selected(s).is_some()
}

pub(crate) fn stage(s: &mut Studio, name: &str) -> Result<(), &'static str> {
    if busy(s) || !eligible(s) {
        return Err("Select a live Strings track with no pending draft");
    }
    workspace_sync(s);
    let panel = s
        .native
        .panel
        .as_mut()
        .ok_or("Strings editor unavailable")?;
    let index = panel
        .presets
        .iter()
        .position(|p| p.name == name)
        .ok_or("Strings preset unavailable")?;
    // SelectPreset only updates the shared draft. Only Strings Apply emits edits.
    ui::reduce(panel, ui::Action::SelectPreset(index)).map_err(|_| "Strings draft unavailable")?;
    workspace_sync(s);
    Ok(())
}
