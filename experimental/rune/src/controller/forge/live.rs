//! Direct MIDI tracks keep their clips and media references. Only the slot,
//! rack and optional draft insert participate in the instrument edit.

use super::*;
use rizz_engine::forge_score::LIVE_MIDI_KEY as LIVE_KEY;

pub(super) fn checked_marker(track: &Track) -> Result<bool> {
    if live_midi(track) {
        return Ok(true);
    }
    ensure!(
        !fields(track)
            .map_err(anyhow::Error::msg)?
            .contains_key(LIVE_KEY),
        "Unsupported live MIDI version · original preserved"
    );
    Ok(false)
}

fn factory_slot(preset: &str) -> Result<NativeInstrumentSlot> {
    ensure!(
        rizz_dsp::forge::presets::find(preset).is_some(),
        "Unknown Forge preset"
    );
    Ok(NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: rizzdaw_cli::forge_edit::patch(None, &json!({"preset":preset}))
            .map_err(anyhow::Error::msg)?,
    })
}

/// Check the same codec used for saving. A failed binding must not silently
/// commit a synth fallback or leave an unsaveable typed slot in history.
fn checked_document(
    doc: &Document,
    track: TrackId,
    slot: NativeInstrumentSlot,
    source: &Path,
) -> Result<Document> {
    let owner = doc.track(track).context("Missing live MIDI track")?;
    let mut data = fields(owner).map_err(anyhow::Error::msg)?;
    ensure!(
        !data.contains_key(FORGE_KEY),
        "Unverified Forge instrument · original preserved"
    );
    data.insert(LIVE_KEY.into(), json!(1));
    let replacement = pack(owner, data).with_native_instrument(Some(slot));
    let next = replace_track(doc, track, replacement)?;
    let owner = next.track(track).context("Missing live MIDI track")?;
    let slot = owner
        .native_instrument()
        .context("Missing live instrument")?;
    let dsp = DspProcessorFactory::new();
    let codec = rizzdaw_cli::forge::ProjectForge::new(source, &Codec, &dsp);
    codec
        .verify(&next, owner, slot)
        .context("Unsupported live Forge patch or MIDI source")?;
    Ok(next)
}

fn install(
    doc: &Document,
    track: TrackId,
    slot: NativeInstrumentSlot,
    source: &Path,
) -> Result<Document> {
    let owner = doc.track(track).context("Select a MIDI track")?;
    ensure!(
        !checked_marker(owner)? && !has_forge(owner),
        "Select a MIDI track without a Forge print or instrument"
    );
    retained::check_assignment(owner)?;
    let patch: Value = serde_json::from_str(&slot.patch_json)?;
    let edited = install_default_rack(doc, track, initial_macro_values(&patch))?;
    checked_document(&edited, track, slot, source)
}

impl DocumentController {
    /// Add an instrument and its initial MIDI phrase in one undo step.
    pub fn add_forge_track(&mut self, preset: &str) -> Result<TrackId> {
        ensure!(
            !self.forge_edit_active(),
            "Another Forge print is still rendering"
        );
        let slot = factory_slot(preset)?;
        let source = self.source.clone();
        self.create_instrument_phrase(preset, move |doc, track| {
            install(&doc, track, slot, &source)
        })
    }

    /// First assignment or preset replacement on a live MIDI track. Never
    /// converts an existing compatibility print, even if it contains a score.
    pub fn assign_live_preset(&mut self, track: TrackId, preset: &str) -> Result<()> {
        let owner = self.project().track(track).context("Select a MIDI track")?;
        if checked_marker(owner)? {
            return self.start_forge_edit(
                track,
                ForgeEdit::ApplyPreset {
                    preset: preset.into(),
                },
            );
        }
        self.ensure_forge_editable(track)?;
        let next = install(self.project(), track, factory_slot(preset)?, self.source())?;
        self.publish_live(next, format!("Assign Forge preset {preset}"))
    }

    pub(super) fn commit_live_edit(
        &mut self,
        edited: Document,
        track: TrackId,
        slot: NativeInstrumentSlot,
        label: String,
    ) -> Result<()> {
        let next = checked_document(&edited, track, slot, self.source())?;
        self.publish_live(next, label)
    }

    fn publish_live(&mut self, next: Document, label: String) -> Result<()> {
        if next == **self.project() {
            return Ok(());
        }
        let next = Arc::new(next);
        self.audio.rebuild(&next)?;
        self.history.push(label, next);
        Ok(())
    }
}
