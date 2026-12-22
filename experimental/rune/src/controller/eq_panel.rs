//! Finalize one EQ gesture. A history gesture around two scalar writes
//! cannot roll back the first write if the second fails. Stage both first.

use super::DocumentController;
use anyhow::{Context, Result, ensure};
use rizz_core::edit::{DeviceTarget, EditCommand, apply};
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, TrackId};
use rizz_dsp::{FilterMode, equalizer};

impl DocumentController {
    /// `band` is zero-based. `values` is [Hz, dB, Q] in plain units; absent
    /// axes stay absent in the document. One successful edit, one undo.
    pub fn set_eq_band(
        &mut self,
        track: TrackId,
        device: DeviceId,
        revision: u64,
        band: usize,
        values: [Option<f32>; 3],
    ) -> Result<()> {
        ensure!(self.document_revision() == revision, "Equalizer changed");
        ensure!(
            !self.undo_stack().in_gesture(),
            "Finish the current gesture first"
        );
        let target = DeviceTarget::Track(track);
        let slot = self
            .editable_chain(target)?
            .iter()
            .find(|d| {
                d.id() == device
                    && d.enabled()
                    && matches!(d.kind(), DeviceKind::Builtin(BuiltinKind::Equalizer))
            })
            .context("No active Equalizer")?;
        let row = equalizer::ROWS.get(band).context("Unknown EQ band")?;
        let bands = equalizer::bands(|_, d| slot.params().get(d.key));
        let b = bands[band];
        ensure!(
            b.enabled && !bands.iter().any(|b| b.enabled && b.solo),
            "Band unavailable during bypass or solo"
        );
        ensure!(
            values[1].is_none()
                || matches!(
                    b.mode,
                    FilterMode::Peak | FilterMode::LowShelf | FilterMode::HighShelf
                ),
            "Band has no gain control"
        );
        let mut next = self.project().clone();
        let mut writes = [None; 3];
        for ((desc, value), write) in row[2..5].iter().zip(values).zip(&mut writes) {
            let Some(value) = value else { continue };
            ensure!(
                !self
                    .extensions()
                    .params
                    .get(&device)
                    .is_some_and(|raw| raw.contains_key(desc.key)),
                "Unrecognized saved EQ value"
            );
            ensure!(
                value.is_finite() && desc.clamp(value) == value,
                "Invalid value for {}",
                desc.name
            );
            if desc.key == row[2].key {
                ensure!(
                    value <= self.render_rate() as f32 * 0.5,
                    "Frequency above Nyquist"
                );
            }
            if slot.params().get(desc.key).unwrap_or(desc.default) != value {
                next = apply(
                    &next,
                    &EditCommand::SetParam {
                        device,
                        key: desc.key.into(),
                        value,
                    },
                )?;
                *write = Some((desc.key, value));
            }
        }
        if std::sync::Arc::ptr_eq(&next, self.project()) {
            return Ok(());
        }
        // Resolve every destination on the same pinned plan before the first
        // scalar write. No fallible work or graph rebuild between axes.
        self.audio.ensure_ready()?;
        let plan = &self.audio.plan;
        let block = plan
            .device_params(device)
            .context("Equalizer unavailable")?;
        let descs = plan
            .device_param_descs(device)
            .context("Equalizer unavailable")?;
        let mut slots = [None; 3];
        for ((key, value), dest) in writes.into_iter().flatten().zip(&mut slots) {
            let index = descs
                .iter()
                .position(|d| d.key == key)
                .filter(|&i| i < block.len())
                .context("Equalizer parameter unavailable")?;
            *dest = Some((index, value));
        }
        for (index, value) in slots.into_iter().flatten() {
            block.set(index, value);
        }
        self.history.push("Adjust Equalizer band", next);
        Ok(())
    }
}
