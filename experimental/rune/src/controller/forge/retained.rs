//! The original synth clips live in the CR-014 score. Never put the projected
//! clips in the playing document alongside the wrapper: that would invalidate
//! the slot and schedule both the synth and the compatibility WAV.

use super::*;
use rizz_core::Clip;
use rizz_engine::forge_score;
use rizzdaw_cli::forge::ProjectForge;

fn editable_fields(clip: &Clip) -> Result<Value> {
    let fields: Value = serde_json::from_str(clip.passthrough().as_json().unwrap_or("{}"))?;
    for key in ["locked", "org.rizzdaw.locked"] {
        ensure!(
            fields.get(key).is_none_or(|v| v == false),
            "Unlock the clip first"
        );
    }
    ensure!(
        fields.get("org.rizzdaw.link").is_none(),
        "Unlink the clip first"
    );
    Ok(fields)
}

pub(super) fn check_assignment(track: &Track) -> Result<()> {
    ensure!(
        (1..=256).contains(&track.clips().len()),
        "Select a track with 1–256 editable MIDI clips"
    );
    let data = fields(track).map_err(anyhow::Error::msg)?;
    ensure!(
        !data.contains_key(MusicRack::KEY) && !data.contains_key(RACK_KEY),
        "Choose a MIDI track without an existing rack"
    );
    ensure!(
        !track
            .devices()
            .iter()
            .any(|d| matches!(d.kind(), rizz_core::DeviceKind::Clap { .. })),
        "Choose a MIDI track without external plugins"
    );
    // Bound even the editor-side projection. The worker checks the full
    // encoded CR-014 score (including IDs and other entry metadata).
    let mut bytes = 1_usize << 20;
    let mut remaining = 4096_usize;
    for clip in track.clips() {
        bytes = bytes
            .checked_sub(clip.passthrough().as_json().map_or(0, str::len))
            .context("Forge score exceeds 1 MiB")?;
        let grid = DocumentController::midi_grid(clip)
            .context("Forge needs a dedicated editable MIDI track")?;
        check_source_levels(clip)?;
        remaining = remaining
            .checked_sub(grid.notes.len())
            .context("Forge score exceeds 4096 notes")?;
        ensure!(
            editable_fields(clip)?.get(forge_score::KEY).is_none(),
            "Cannot nest a Forge print"
        );
    }
    Ok(())
}

impl DocumentController {
    /// Explicit first assignment; never silently replace an existing instrument.
    /// Like `start_forge_edit`, commits on successful `poll_forge_edit` only.
    pub fn start_forge_assignment(&mut self, track: TrackId, preset: &str) -> Result<()> {
        let owner = self.project().track(track).context("Select a MIDI track")?;
        ensure!(!has_forge(owner), "Track already has a Forge instrument");
        self.start_forge_edit(
            track,
            ForgeEdit::ApplyPreset {
                preset: preset.into(),
            },
        )
    }

    /// Ordinary clip Arcs for live MIDI, or an editor projection in score
    /// order for prints. Cache the projection only for the current revision.
    /// A printed track must already have been admitted by the project codec;
    /// an opaque or disabled source is never interpreted as editable MIDI.
    pub fn forge_midi_sources(&self, track: TrackId) -> Result<Vec<Arc<Clip>>> {
        let doc = self.project();
        let owner = doc.track(track).context("Missing Forge track")?;
        let slot = owner
            .native_instrument()
            .context("Select a verified Forge instrument")?;
        ensure!(slot.enabled, "Enable Forge before editing MIDI");
        if live::checked_marker(owner)? {
            for clip in owner.clips() {
                Self::midi_grid(clip)?;
            }
            return Ok(owner.clips().to_vec());
        }
        let score = forge_score::read(
            doc,
            owner,
            slot.id,
            &self.audio.map,
            &mut Default::default(),
        )
        .map_err(anyhow::Error::msg)?;
        ensure!(
            score.clips.is_sorted_by_key(Clip::start),
            "Unsupported Forge clip order"
        );
        for clip in &score.clips {
            Self::midi_grid(clip)?;
        }
        Ok(score.clips.into_iter().map(Arc::new).collect())
    }

    /// Edit one retained pattern by original clip ID. Use the same grid
    /// operation as the piano roll; only `notes` and `step` are editable.
    /// Returning false or leaving the pattern unchanged starts no job.
    pub fn start_forge_midi_edit(
        &mut self,
        track: TrackId,
        revision: u64,
        source: ClipId,
        label: &str,
        edit: impl FnOnce(&mut Grid) -> Result<bool>,
    ) -> Result<()> {
        ensure!(
            revision == self.document_revision(),
            "Forge MIDI changed · select the pattern again"
        );
        self.ensure_forge_editable(track)?;
        let mut clips = self.forge_midi_sources(track)?;
        let owner = self.project().track(track).context("Missing Forge track")?;
        let slot = owner
            .native_instrument()
            .context("Missing Forge instrument")?
            .clone();
        let live = live::checked_marker(owner)?;
        if !live {
            let [wrapper] = owner.clips() else {
                anyhow::bail!("Expected one Forge print");
            };
            editable_fields(wrapper)?;
        }
        let clip = clips
            .iter_mut()
            .find(|c| c.id() == source)
            .context("Forge MIDI clip removed")?;
        let mut fields = editable_fields(clip)?;
        let mut grid = Self::midi_grid(clip)?;
        let original = (grid.bars, grid.tone);
        if !edit(&mut grid)? {
            return Ok(());
        }
        ensure!(
            original == (grid.bars, grid.tone),
            "Only notes and grid step are editable"
        );
        ensure!(grid.notes.len() <= 4096, "Too many notes for Forge");
        let midi = &mut fields["org.rizzdaw.pattern"]["midi"];
        let notes = serde_json::to_value(&grid.notes)?;
        if midi["notes"] == notes && midi["step"] == grid.step {
            return Ok(());
        }
        midi["notes"] = notes;
        midi["step"] = json!(grid.step);
        fields.sort_all_objects();
        *clip = Arc::new(
            (**clip)
                .clone()
                .with_passthrough(Passthrough::from_json(fields.to_string())),
        );
        Self::midi_grid(clip).context("Invalid Forge MIDI edit")?;

        if live {
            let edited = replace_track(self.project(), track, (**owner).clone().with_clips(clips))?;
            return self.commit_live_edit(edited, track, slot, label.to_owned());
        }

        // Worker-only shadow. Never submit this document to the engine or undo.
        let shadow = (**owner)
            .clone()
            .with_native_instrument(None)
            .with_clips(clips);
        let edited = replace_track(self.project(), track, shadow)?;
        self.queue_forge_edit(track, edited, slot, PrintInput::Midi, label.to_owned())
    }
}

/// `regenerate` keeps its output immediately. Use staged conversion instead
/// so a stale/cancelled edit still owns a rollback receipt. The old WAV is
/// checked, never sampled. Only the edited score drives the new print.
pub(super) fn stage(
    host: &ProjectForge<'_>,
    original: &Document,
    edited: &Document,
    owner: TrackId,
    slot: NativeInstrumentSlot,
) -> Result<(Document, PendingPrint)> {
    let old = original.track(owner).context("Missing Forge track")?;
    host.verify(original, old, &slot)?
        .context("Disabled Forge instrument")?;
    let [wrapper] = old.clips() else {
        anyhow::bail!("Expected one Forge print");
    };
    let rate = original
        .media()
        .get(&wrapper.media())
        .context("Missing Forge print")?
        .native_rate();
    let plan = host.plan_conversion(edited, owner, &slot, rate)?;
    check_budget(plan.span().frames).map_err(anyhow::Error::msg)?;
    let (converted, receipt) = host.stage_conversion(edited, owner, slot.clone(), rate)?;
    let track = converted
        .track(owner)
        .context("Missing converted Forge track")?;
    let [fresh] = track.clips() else {
        anyhow::bail!("Expected one new Forge print");
    };
    // Keep arrangement selection and all unrelated wrapper metadata. Recheck
    // the finished wrapper with its original identity before handing it off.
    let mut fields = editable_fields(wrapper)?;
    fields[forge_score::KEY] = plan.score().clone();
    let replacement = (**fresh)
        .clone()
        .with_id(wrapper.id())
        .with_name(wrapper.name())
        .with_color(wrapper.color())
        .with_fades(Ticks::ZERO, Ticks::ZERO, wrapper.fade_shape())?
        .with_passthrough(Passthrough::from_json(fields.to_string()));
    let track = (**track).clone().with_clips(vec![Arc::new(replacement)]);
    let next = replace_track(&converted, owner, track)?;
    let verified = next.track(owner).context("Missing updated Forge track")?;
    host.verify(&next, verified, &slot)?
        .context("Disabled Forge instrument")?;
    Ok((next, receipt))
}
