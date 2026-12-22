//! A VST3 restart can suspend processing with an editor edit still queued.
//! Capture needs a callback, so waiting for capture before returning that
//! checkout would leave the effect suspended forever. Keep the component,
//! editor and edit queue alive across the temporary plan without its slot.
use super::*;

impl DocumentController {
    pub(super) fn retry_dirty_restart(&mut self) -> Result<()> {
        let rack = &self.audio.plugins;
        let mut keep = HashSet::new();
        let mut resume = Vec::new();
        let mut submit = false;
        for slot in slots(self.project()) {
            let DeviceKind::Clap {
                instance,
                plugin_id,
                ..
            } = slot.kind()
            else {
                continue;
            };
            if !rack.restart.contains(instance) || !rack.dirty.contains_key(instance) {
                continue;
            }
            // This is not permission to restore a different module or state.
            // Only recycle a checkout of the exact already-hosted effect.
            if !slot.enabled()
                || !plugin_id.starts_with("vst3:")
                || rack.loaded.get(instance) != Some(slot.kind())
                || rack.retiring.contains(instance)
                || rack.host.instance_plugin_id(*instance).as_deref() != Some(plugin_id.as_str())
                || rack.host.is_missing(*instance)
                || rack.host.is_instrument(*instance)
            {
                return Ok(());
            }
            match self.audio.plan.device_available(slot.id()) {
                Some(true) => submit = true,
                // host.poll drains collector releases and deactivates the
                // component. Never check it out again while still active.
                None if !rack.host.is_active(*instance) => resume.push(*instance),
                None => {}
                Some(false) => return Ok(()),
            }
            keep.insert(*instance);
        }
        if !submit && resume.is_empty() {
            return Ok(());
        }

        // Scope the exception to this synchronous submission of the unchanged
        // document. A user edit must still pass the usual retirement guard.
        let rack = &mut self.audio.plugins;
        for id in &resume {
            rack.restart.remove(id);
            keep.remove(id);
        }
        rack.keep_hosted = keep;
        let result = self.audio.rebuild(self.history.current());
        let rack = &mut self.audio.plugins;
        rack.keep_hosted.clear();
        if result.is_err() {
            rack.restart.extend(resume);
        }
        // No history or dirty-bit change here: only a successful subsequent
        // capture can commit the edit, even if reactivation succeeded.
        result
    }
}
