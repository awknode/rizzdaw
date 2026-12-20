//! Native synth patterns live on the clip, never on the shared media or in
//! the legacy extension map. All work here is on the document thread.
mod smf;

use super::{DocumentController, project};
use anyhow::{Context, Result, bail, ensure};
use rizz_core::time::TICKS_PER_BAR as BAR;
use rizz_core::{Clip, ClipId, Document, MediaId, Passthrough, Ticks, TimeMap, Track, TrackId};
use rizz_engine::{
    CompileIssueKind, DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, compile,
    freeze, inspire::Tone,
};
use rizz_media::{ImportOptions, import::VerifiedSnapshot};
use serde_json::{Value, json};
use std::{fs, io::Write, sync::Arc};

const PATTERN: &str = "org.rizzdaw.pattern";
const MAX_BYTES: usize = 1024 * 1024;
const STEPS: [i64; 6] = [960, 480, 320, 240, 160, 120];

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Note {
    pub start: i64,
    pub duration: i64,
    pub key: u8,
    pub velocity: u8,
}

pub struct Grid {
    pub bars: i64,
    pub step: i64,
    pub tone: &'static str,
    /// Key center of the clip's scale, a chromatic pitch class 0..12.
    pub root: u8,
    /// Scale name from the v1 contract: Chromatic, Major, Minor, Dorian or
    /// Pentatonic. Chromatic never highlights.
    pub scale: &'static str,
    pub notes: Vec<Note>,
    fields: Value,
}
/// The exact subdivision of one note's span into `count` ratchet strikes:
/// `(attack, length)` pairs contiguous from the onset, ending exactly at
/// the note end. The base length is `duration / count`; the residual
/// `duration % count` ticks distribute one each to the first strikes, so
/// nothing rounds away and the lengths always sum to the span exactly.
/// `None` when the count cannot gate every strike - fewer than two strikes
/// is no ratchet, more strikes than ticks forces a zero-length gate.
pub fn ratchet_strikes(start: i64, duration: i64, count: usize) -> Option<Vec<(i64, i64)>> {
    if count < 2 || count as i64 > duration {
        return None;
    }
    let count = count as i64;
    let base = duration / count;
    let extra = duration % count;
    let mut strikes = Vec::with_capacity(count as usize);
    let mut attack = start;
    for i in 0..count {
        let len = base + i64::from(i < extra);
        strikes.push((attack, len));
        attack = attack.checked_add(len)?;
    }
    Some(strikes)
}

/// The gated ratchet: the same exact attack lattice as `ratchet_strikes`,
/// but every strike sounds for exactly `numerator / denominator` of its own
/// spacing. The gate never moves an attack and never rounds: a subdivision
/// leaving one strike fractional or silent is no write at all, so `None`
/// unless every sounding length is a whole nonzero tick count. The full
/// gate `1/1` is exactly the legato ratchet.
pub fn ratchet_strikes_gated(
    start: i64,
    duration: i64,
    count: usize,
    numerator: i64,
    denominator: i64,
) -> Option<Vec<(i64, i64)>> {
    if numerator < 1 || numerator > denominator || denominator < 1 {
        return None;
    }
    let lattice = ratchet_strikes(start, duration, count)?;
    let mut attacks = Vec::with_capacity(lattice.len());
    // The legato lattice is contiguous, so each strike's length is exactly
    // its attack spacing - including the last, which ends at the note end.
    for (attack, spacing) in lattice {
        let scaled = spacing.checked_mul(numerator)?;
        if scaled % denominator != 0 {
            return None;
        }
        let sounding = scaled / denominator;
        if sounding < 1 {
            return None;
        }
        attacks.push((attack, sounding));
    }
    Some(attacks)
}

/// The velocity ladder of a repeat batch: copy `k` sounds at exactly
/// `base + k * increment`, cumulative per strike. Every copy must stay
/// inside the velocity range - the first out-of-range result is no write
/// at all, so `None` rather than a clamped or partial ladder.
pub fn repeat_velocities(base: u8, count: usize, increment: i64) -> Option<Vec<u8>> {
    let mut ladder = Vec::with_capacity(count);
    for k in 1..=count {
        let velocity = (k as i64)
            .checked_mul(increment)?
            .checked_add(i64::from(base))?;
        if !(1..=127).contains(&velocity) {
            return None;
        }
        ladder.push(velocity as u8);
    }
    Some(ladder)
}

fn unlocked(fields: &Value) -> Result<()> {
    ensure!(
        fields.is_object() && fields["locked"] != true && fields["org.rizzdaw.locked"] != true,
        "Track or clip is locked"
    );
    Ok(())
}

fn editable(track: &Track) -> Result<()> {
    freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
    unlocked(&serde_json::from_str(
        track.passthrough().as_json().unwrap_or("{}"),
    )?)
}

// Match the engine's v1 synth contract. Future recipes (including extra
// per-note fields) must remain opaque rather than becoming lossy drafts.
fn decode(fields: Value) -> Option<Grid> {
    let recipe = &fields[PATTERN];
    let midi = &recipe["midi"];
    let bars = midi["bars"].as_i64()?;
    let step = midi["step"].as_i64()?;
    let tone: Tone = serde_json::from_value(midi["tone"].clone()).ok()?;
    let root = midi["root"].as_u64()?;
    let scale = midi["scale"].as_str()?;
    let rows = midi["notes"].as_array()?;
    if recipe.as_object()?.len() != 3
        || recipe["version"].as_u64()? != 1
        || recipe["instrument"] != "synth"
        || midi.as_object()?.len() != 7
        || midi["version"].as_u64()? != 1
        || !(1..=16).contains(&bars)
        || midi["root"].as_u64()? >= 12
        || !STEPS.contains(&step)
        || !matches!(
            midi["scale"].as_str()?,
            "Chromatic" | "Major" | "Minor" | "Dorian" | "Pentatonic"
        )
        || rows.len() > 4096
    {
        return None;
    }
    let mut notes = Vec::with_capacity(rows.len());
    for row in rows {
        let start = row["start"].as_i64()?;
        let duration = row["duration"].as_i64()?;
        let key = row["key"].as_u64()?;
        let velocity = row["velocity"].as_u64()?;
        if row.as_object()?.len() != 4
            || !(0..bars * BAR).contains(&start)
            || !(1..=bars * BAR - start).contains(&duration)
            || key > 127
            || !(1..=127).contains(&velocity)
        {
            return None;
        }
        notes.push(Note {
            start,
            duration,
            key: key as u8,
            velocity: velocity as u8,
        });
    }
    Some(Grid {
        bars,
        step,
        tone: tone.name(),
        root: root as u8,
        scale: match scale {
            "Major" => "Major",
            "Minor" => "Minor",
            "Dorian" => "Dorian",
            "Pentatonic" => "Pentatonic",
            _ => "Chromatic",
        },
        notes,
        fields,
    })
}

impl DocumentController {
    pub fn midi_grid(clip: &Clip) -> Result<Grid> {
        let raw = clip
            .passthrough()
            .as_json()
            .context("Select a synth MIDI clip or start a new pattern")?;
        ensure!(raw.len() <= MAX_BYTES, "Oversized pattern · read only");
        let fields: Value = serde_json::from_str(raw)?;
        ensure!(
            fields.get(PATTERN).is_some(),
            "Select a synth MIDI clip or start a new pattern"
        );
        decode(fields).context("Unsupported MIDI recipe · read only")
    }

    // An over-budget synth silently falls back to its original WAV. Preflight
    // before submitting so an accepted edit always plays the new notes.
    fn publish_midi(&mut self, next: Arc<Document>, label: &str) -> Result<()> {
        let plan = compile(
            &next,
            &MediaCacheProvider::new(self.audio.cache.clone()),
            &DspProcessorFactory::new(),
            &NoPlugins,
            EngineConfig::new(self.audio.map.sample_rate(), 4096),
        )
        .map_err(|r| anyhow::anyhow!("Compiling pattern: {:?}", r.errors))?;
        ensure!(
            !plan
                .report()
                .warnings
                .iter()
                .any(|w| w.kind == CompileIssueKind::SynthBudgetExceeded),
            "Synth voice limit reached · reduce overlapping notes"
        );
        drop(plan);
        self.audio.rebuild(&next)?;
        self.history.push(label, next);
        Ok(())
    }

    fn change_midi(
        &mut self,
        source: &Arc<Clip>,
        label: &str,
        edit: impl FnOnce(&mut Grid) -> Result<bool>,
    ) -> Result<()> {
        let doc = self.project();
        let mut tracks = doc.tracks().to_vec();
        let track = tracks
            .iter_mut()
            .find(|t| t.clip(source.id()).is_some())
            .context("Clip removed")?;
        editable(track)?;
        let mut clips = track.clips().to_vec();
        let clip = clips
            .iter_mut()
            .find(|c| Arc::ptr_eq(c, source))
            .context("MIDI clip changed · select the note again")?;
        let mut grid = Self::midi_grid(clip)?;
        unlocked(&grid.fields)?;
        ensure!(
            grid.fields.get("org.rizzdaw.link").is_none(),
            "Unlink clip before editing notes"
        );
        if !edit(&mut grid)? {
            return self.audio.ensure_ready();
        }
        let midi = &mut grid.fields[PATTERN]["midi"];
        midi["step"] = json!(grid.step);
        midi["root"] = json!(grid.root);
        midi["scale"] = json!(grid.scale);
        midi["notes"] = json!(grid.notes);
        grid.fields.sort_all_objects();
        let raw = grid.fields.to_string();
        ensure!(raw.len() <= MAX_BYTES, "Pattern too large");
        *clip = Arc::new(
            (**clip)
                .clone()
                .with_passthrough(Passthrough::from_json(raw)),
        );
        *track = Arc::new((**track).clone().with_clips(clips));
        self.publish_midi(Arc::new((**doc).clone().with_tracks(tracks)), label)
    }

    pub fn add_note(
        &mut self,
        source: &Arc<Clip>,
        start: i64,
        key: u8,
        velocity: u8,
    ) -> Result<()> {
        self.change_midi(source, "Add note", |grid| {
            let length = grid.bars * BAR;
            ensure!(
                grid.notes.len() < 4096,
                "Pattern holds the 4096-note ceiling"
            );
            ensure!(
                (0..length).contains(&start) && key <= 127 && (1..=127).contains(&velocity),
                "Note does not fit inside the clip"
            );
            grid.notes.push(Note {
                start,
                duration: grid.step.min(length - start),
                key,
                velocity,
            });
            Ok(true)
        })
    }

    /// Step entry: one note of an explicit duration at an explicit position.
    /// Unlike [`Self::add_note`], which sizes to the grid step for pointer
    /// input, the whole shape is caller-chosen — and the write refuses
    /// entirely when any part of the note would fall outside the clip, so a
    /// stopped insert can never partially write or silently skip.
    pub fn insert_note(
        &mut self,
        source: &Arc<Clip>,
        start: i64,
        key: u8,
        duration: i64,
        velocity: u8,
    ) -> Result<()> {
        self.change_midi(source, "Insert note", |grid| {
            let length = grid.bars * BAR;
            ensure!(
                grid.notes.len() < 4096
                    && (0..length).contains(&start)
                    && key <= 127
                    && (1..=127).contains(&velocity)
                    && duration >= 1
                    && start + duration <= length,
                "Note does not fit inside the clip"
            );
            grid.notes.push(Note {
                start,
                duration,
                key,
                velocity,
            });
            Ok(true)
        })
    }

    /// Set the clip's key center and scale. The scale constrains nothing -
    /// it exists so the editor can highlight the rows that belong to the
    /// key while chromatic writing stays exactly as free as before. Both
    /// values validate against the v1 contract before the write; setting
    /// the key the clip already carries writes nothing.
    pub fn set_midi_key(&mut self, source: &Arc<Clip>, root: u8, scale: &str) -> Result<()> {
        self.change_midi(source, "Set key", |grid| {
            ensure!(root < 12, "Key center is a chromatic pitch class");
            ensure!(
                matches!(
                    scale,
                    "Chromatic" | "Major" | "Minor" | "Dorian" | "Pentatonic"
                ),
                "Unknown scale"
            );
            if grid.root == root && grid.scale == scale {
                return Ok(false);
            }
            grid.root = root;
            grid.scale = match scale {
                "Major" => "Major",
                "Minor" => "Minor",
                "Dorian" => "Dorian",
                "Pentatonic" => "Pentatonic",
                _ => "Chromatic",
            };
            Ok(true)
        })
    }

    /// Chord stamp: several tones of one shape at one position, written as a
    /// single edit. The whole chord validates before anything writes — every
    /// tone inside the pitch range, the shape inside the clip, the batch
    /// inside the note ceiling — so a chord that cannot fit never partially
    /// lands: either every tone commits in one undo entry or nothing does.
    pub fn insert_notes(
        &mut self,
        source: &Arc<Clip>,
        start: i64,
        keys: &[u8],
        duration: i64,
        velocity: u8,
    ) -> Result<()> {
        self.change_midi(source, "Insert chord", |grid| {
            let length = grid.bars * BAR;
            ensure!(
                grid.notes.len() + keys.len() <= 4096,
                "Pattern holds the 4096-note ceiling"
            );
            ensure!(
                (0..length).contains(&start)
                    && duration >= 1
                    && start + duration <= length
                    && (1..=127).contains(&velocity)
                    && keys.iter().all(|&key| key <= 127),
                "Chord does not fit inside the clip"
            );
            for &key in keys {
                grid.notes.push(Note {
                    start,
                    duration,
                    key,
                    velocity,
                });
            }
            Ok(true)
        })
    }

    /// Repeat a note `count` times at an explicit tick interval: copies of
    /// the whole shape — key, duration, velocity — landing exactly on
    /// `start + k * interval`. Every copy validates before anything writes,
    /// so a repeat that would cross the clip end or the note ceiling never
    /// partially lands: either every copy commits in one undo entry or none
    /// does.
    pub fn repeat_note(
        &mut self,
        source: &Arc<Clip>,
        index: usize,
        count: usize,
        interval: i64,
        increment: i64,
    ) -> Result<()> {
        self.change_midi(source, "Repeat note", |grid| {
            let length = grid.bars * BAR;
            let Some(note) = grid.notes.get(index).copied() else {
                bail!("Note moved · select it again");
            };
            ensure!(
                count >= 1 && interval >= 1,
                "Repeat needs a count and an interval"
            );
            ensure!(
                count <= 4096usize.saturating_sub(grid.notes.len()),
                "Pattern holds the 4096-note ceiling"
            );
            let Some(velocities) = repeat_velocities(note.velocity, count, increment) else {
                bail!(
                    "The velocity increment leaves the 1-127 range before the last copy - use a smaller step · nothing was written"
                );
            };
            let mut starts = Vec::with_capacity(count);
            for k in 1..=count {
                let Some(start) = (k as i64)
                    .checked_mul(interval)
                    .and_then(|offset| note.start.checked_add(offset))
                else {
                    bail!("Repeat passes the clip end");
                };
                ensure!(
                    start + note.duration <= length,
                    "Repeat passes the clip end"
                );
                starts.push(start);
            }
            for (start, velocity) in starts.into_iter().zip(velocities) {
                grid.notes.push(Note {
                    start,
                    velocity,
                    ..note
                });
            }
            Ok(true)
        })
    }

    pub fn remove_note(&mut self, source: &Arc<Clip>, index: usize) -> Result<()> {
        self.change_midi(source, "Remove note", |grid| {
            ensure!(index < grid.notes.len(), "Note not found");
            grid.notes.remove(index);
            Ok(true)
        })
    }

    pub fn set_note_velocity(
        &mut self,
        source: &Arc<Clip>,
        index: usize,
        velocity: u8,
    ) -> Result<()> {
        self.set_note_velocities(source, &[(index, velocity)])
    }

    /// Ratchet one note into `count` strikes inside its own span: the
    /// original is replaced by copies of itself on the exact attack
    /// lattice, residual ticks distributed to the first attacks, every
    /// strike sounding for exactly `gate` of its own spacing. The batch
    /// validates as a whole before anything writes - a subdivision forcing
    /// zero-length or fractional strikes, breaking the note ceiling, or
    /// landing an attack inside a stationary same-pitch note refuses
    /// entirely, one undo entry or none.
    pub fn ratchet_note(
        &mut self,
        source: &Arc<Clip>,
        index: usize,
        count: usize,
        gate: (i64, i64),
    ) -> Result<()> {
        self.change_midi(source, "Ratchet note", |grid| {
            let Some(note) = grid.notes.get(index).copied() else {
                bail!("Note moved · select it again");
            };
            if ratchet_strikes(note.start, note.duration, count).is_none() {
                bail!("Strikes would be zero-length - use a smaller count");
            }
            let Some(strikes) =
                ratchet_strikes_gated(note.start, note.duration, count, gate.0, gate.1) else {
                bail!(
                    "The gate does not divide this subdivision into whole ticks - use a different count or gate"
                );
            };
            ensure!(
                grid.notes.len() + count - 1 <= 4096,
                "Pattern holds the 4096-note ceiling"
            );
            for (attack, _) in &strikes {
                let collides = grid.notes.iter().enumerate().any(|(i, n)| {
                    i != index
                        && n.key == note.key
                        && (n.start..n.start + n.duration).contains(attack)
                });
                ensure!(!collides, "Strike attacks collide with a stationary note");
            }
            grid.notes.remove(index);
            for (attack, len) in strikes {
                grid.notes.push(Note {
                    start: attack,
                    duration: len,
                    key: note.key,
                    velocity: note.velocity,
                });
            }
            Ok(true)
        })
    }

    /// Spread several notes to new onsets in one edit, keeping every
    /// release fixed: each move is (index, new start), the duration shrinks
    /// or grows by exactly the shift. The batch validates as a whole before
    /// anything writes - a zero or negative length, an onset outside the
    /// clip, or a moved span overlapping a stationary same-key note refuses
    /// the entire strum. Member notes may overlap each other exactly as
    /// they did before: spreading doubles apart is the point.
    pub fn strum_notes(&mut self, source: &Arc<Clip>, moves: &[(usize, i64)]) -> Result<()> {
        self.change_midi(source, "Strum notes", |grid| {
            let length = grid.bars * BAR;
            let members: std::collections::BTreeSet<usize> =
                moves.iter().map(|(i, _)| *i).collect();
            ensure!(members.len() == moves.len(), "Strum moves each note once");
            let mut plan = Vec::with_capacity(moves.len());
            for &(index, new_start) in moves {
                let Some(note) = grid.notes.get(index).copied() else {
                    bail!("Note moved · select it again");
                };
                let end = note.start + note.duration;
                let duration = end - new_start;
                ensure!(
                    new_start >= 0 && new_start < length && duration >= 1,
                    "Strum keeps every attack inside the clip with nonzero length"
                );
                plan.push((index, new_start, duration, note.key));
            }
            // Collision: no moved span may overlap a stationary same-key
            // note. Members are exempt - simultaneous doubles separate by
            // design, and their mutual overlap is the musician's own.
            for &(index, new_start, duration, key) in &plan {
                let span = new_start..new_start + duration;
                let collides = grid.notes.iter().enumerate().any(|(i, n)| {
                    !members.contains(&i)
                        && i != index
                        && n.key == key
                        && n.start < span.end
                        && span.start < n.start + n.duration
                });
                ensure!(!collides, "Strum collides with a stationary note");
            }
            for &(index, new_start, duration, _) in &plan {
                if let Some(note) = grid.notes.get_mut(index) {
                    note.start = new_start;
                    note.duration = duration;
                }
            }
            Ok(true)
        })
    }

    /// One undo step and plan swap for an entire stroke. Reject duplicate
    /// targets so the result does not depend on pointer sampling order.
    pub fn set_note_velocities(
        &mut self,
        source: &Arc<Clip>,
        changes: &[(usize, u8)],
    ) -> Result<()> {
        self.change_midi(source, "Note velocity", |grid| {
            ensure!(
                changes.len() <= grid.notes.len(),
                "Too many velocity changes"
            );
            let mut seen = vec![false; grid.notes.len()];
            let mut changed = false;
            for &(index, velocity) in changes {
                ensure!((1..=127).contains(&velocity), "Velocity must be 1–127");
                let note = grid.notes.get_mut(index).context("Note not found")?;
                ensure!(!seen[index], "Repeated note in velocity stroke");
                seen[index] = true;
                changed |= note.velocity != velocity;
                note.velocity = velocity;
            }
            Ok(changed)
        })
    }

    pub fn move_note(
        &mut self,
        source: &Arc<Clip>,
        index: usize,
        start: i64,
        key: u8,
    ) -> Result<()> {
        self.change_midi(source, "Move note", |grid| {
            let note = grid.notes.get_mut(index).context("Note not found")?;
            ensure!(
                key <= 127 && (0..=grid.bars * BAR - note.duration).contains(&start),
                "Move outside pattern or MIDI range"
            );
            let changed = (note.start, note.key) != (start, key);
            note.start = start;
            note.key = key;
            Ok(changed)
        })
    }

    pub fn resize_note(&mut self, source: &Arc<Clip>, index: usize, duration: i64) -> Result<()> {
        self.change_midi(source, "Resize note", |grid| {
            let note = grid.notes.get_mut(index).context("Note not found")?;
            ensure!(
                (1..=grid.bars * BAR - note.start).contains(&duration),
                "Invalid note length"
            );
            let changed = note.duration != duration;
            note.duration = duration;
            Ok(changed)
        })
    }

    pub fn transpose_midi(&mut self, source: &Arc<Clip>, semitones: i8) -> Result<()> {
        self.change_midi(source, "Transpose pattern", |grid| {
            for note in &mut grid.notes {
                note.key = note
                    .key
                    .checked_add_signed(semitones)
                    .filter(|&k| k <= 127)
                    .context("Transpose would exceed MIDI pitch range")?;
            }
            Ok(semitones != 0 && !grid.notes.is_empty())
        })
    }

    /// Changing the drawing grid never quantizes existing notes implicitly.
    pub fn set_midi_step(&mut self, source: &Arc<Clip>, step: i64) -> Result<()> {
        self.change_midi(source, "MIDI grid", |grid| {
            ensure!(STEPS.contains(&step), "Unsupported MIDI step");
            let changed = grid.step != step;
            grid.step = step;
            Ok(changed)
        })
    }

    pub fn quantize_midi(&mut self, source: &Arc<Clip>) -> Result<()> {
        self.change_midi(source, "Quantize pattern", |grid| {
            let length = grid.bars * BAR;
            let step = grid.step;
            let mut changed = false;
            for note in &mut grid.notes {
                let start = ((note.start + step / 2) / step * step).min(length - step);
                changed |= start != note.start;
                note.start = start;
                note.duration = note.duration.min(length - start);
            }
            Ok(changed)
        })
    }

    /// Append one bar. Even empty synth clips need real, resolvable media.
    /// Use a new silent PCM file so fallback never plays unrelated audio.
    pub fn append_midi(&mut self, id: TrackId) -> Result<ClipId> {
        self.append_phrase(id, None)
    }

    pub fn import_midi(&mut self, id: TrackId, path: &std::path::Path) -> Result<ClipId> {
        self.append_phrase(id, Some(path))
    }

    /// Commit one recorded MIDI take at its exact arrangement position.
    /// Placement refuses overlap with recorded clips: clipping a performance
    /// silently would be worse than asking the musician to move the playhead.
    /// Empty starter clips inside the take range are absorbed instead — they
    /// carry no music, so blocking the recording would be pure friction.
    ///
    /// The editor's recipe contract caps a pattern at sixteen bars, so a
    /// longer take splits into contiguous readable pieces in this one undo
    /// step; notes straddling a seam fragment with their sounding span
    /// preserved. Every rejection happens before any mutation, so a failed
    /// commit leaves the pending take retryable.
    pub fn record_midi(&mut self, id: TrackId, start: i64, notes: Vec<Note>) -> Result<ClipId> {
        ensure!(!notes.is_empty(), "No notes played");
        ensure!(start >= 0, "Invalid take position");
        ensure!(notes.len() <= 4096, "Take exceeds the pattern note ceiling");
        let mut end_tick = 0i64;
        for note in &notes {
            ensure!(
                note.start >= 0
                    && note.duration >= 1
                    && note.key <= 127
                    && (1..=127).contains(&note.velocity),
                "Invalid recorded note"
            );
            end_tick = end_tick.max(
                note.start
                    .checked_add(note.duration)
                    .context("Take too long")?,
            );
        }
        let bars = end_tick.checked_add(BAR - 1).context("Take too long")? / BAR;
        ensure!(
            (1..=128).contains(&bars),
            "Take exceeds the 128-bar recording bound"
        );
        let length = bars.checked_mul(BAR).context("Take too long")?;
        let track = self.project().track(id).context("Select a track")?;
        let end = start.checked_add(length).context("Track too long")?;
        // Overlapping clips decide the commit's fate by content, not shape:
        // anything holding notes blocks the placement, while empty starters
        // — the four-bar sketching clip a new idea begins with — fold into
        // the commit, since removing them loses no music.
        let mut absorb = Vec::new();
        for clip in track.clips() {
            if clip.end().get() <= start || clip.start().get() >= end {
                continue;
            }
            let empty = DocumentController::midi_grid(clip)
                .map(|grid| grid.notes.is_empty())
                .unwrap_or(false);
            ensure!(empty, "A clip already occupies the take range");
            absorb.push(clip.id());
        }
        // Split the take at sixteen-bar seams relative to its own start.
        // Each piece re-anchors its fragments, so every committed clip
        // satisfies the recipe contract the editor decodes.
        let pieces = (bars + 15) / 16;
        let mut placement = Vec::new();
        for piece in 0..pieces {
            let lo = piece * 16 * BAR;
            let piece_bars = (bars - piece * 16).min(16);
            let hi = lo + piece_bars * BAR;
            let mut fragments = Vec::new();
            for note in &notes {
                let note_end = note.start + note.duration;
                if note.start < hi && note_end > lo {
                    let from = note.start.max(lo);
                    let to = note_end.min(hi);
                    fragments.push(Note {
                        start: from - lo,
                        duration: to - from,
                        key: note.key,
                        velocity: note.velocity,
                    });
                }
            }
            placement.push((start + lo, piece_bars, fragments));
        }
        self.place_phrases(id, placement, absorb, "Record MIDI")
    }

    fn append_phrase(&mut self, id: TrackId, path: Option<&std::path::Path>) -> Result<ClipId> {
        let (bars, notes, label) = if let Some(path) = path {
            let (bars, notes) = smf::load(path)?;
            (bars, notes, "Import MIDI")
        } else {
            (1, vec![], "Create MIDI clip")
        };
        let track = self.project().track(id).context("Select a track")?;
        let end = track
            .clips()
            .iter()
            .map(|c| c.end().get())
            .max()
            .unwrap_or(0);
        let start = end.checked_add(BAR - 1).context("Track too long")? / BAR * BAR;
        self.place_phrase(id, start, bars, notes, label)
    }

    fn place_phrase(
        &mut self,
        id: TrackId,
        start: i64,
        bars: i64,
        notes: Vec<Note>,
        label: &str,
    ) -> Result<ClipId> {
        self.place_phrases(id, vec![(start, bars, notes)], Vec::new(), label)
    }

    /// Place pattern clips as one undo step, absorbing any empty starters in
    /// `absorb`. Every piece validates, budgets and snapshots before the
    /// single history push, and a failure anywhere removes every file and
    /// cache entry the attempt created — the commit is atomic or nothing
    /// happened at all.
    fn place_phrases(
        &mut self,
        id: TrackId,
        pieces: Vec<(i64, i64, Vec<Note>)>,
        absorb: Vec<ClipId>,
        label: &str,
    ) -> Result<ClipId> {
        ensure!(
            self.extensions.newer_schema.is_none(),
            "Newer project is read-only"
        );
        ensure!(
            !self.history.in_gesture() && !self.plugin_changes_pending(),
            "Finish pending edits first"
        );
        ensure!(!self.track_locked(id)?, "Unlock the track first");
        self.audio.ensure_ready()?;
        let track = self.project().track(id).context("Select a track")?;
        editable(track)?;
        let rate = self.audio.map.sample_rate();

        // Validate every piece's geometry and accumulate the resident cost
        // before the first file exists: rejection here mutates nothing.
        let mut cost = 0u64;
        for (start, bars, _) in &pieces {
            let length = bars.checked_mul(BAR).context("Track too long")?;
            ensure!(
                start.checked_add(length).is_some_and(|n| self
                    .audio
                    .map
                    .ticks_to_samples(Ticks(n))
                    .get()
                    < i64::MAX / 2),
                "Track too long"
            );
            let frames = u64::try_from(self.audio.map.ticks_to_samples(Ticks(length)).get())?;
            cost = cost
                .checked_add(frames * 4)
                .context("Recording too large")?;
        }
        ensure!(
            cost <= 64 << 20 && cost * 2 + 44 <= self.import_remaining,
            "Insufficient resident audio budget"
        );

        // Write the silent pattern media and build the clips. A failure
        // mid-way cleans up everything this attempt already created.
        let mut created: Vec<(MediaId, std::path::PathBuf)> = Vec::new();
        let built = (|| -> Result<Vec<(rizz_core::MediaRef, Clip)>> {
            let mut out = Vec::new();
            for (start, bars, notes) in pieces {
                let length = bars * BAR;
                let frames = u32::try_from(self.audio.map.ticks_to_samples(Ticks(length)).get())?;
                let mid = MediaId::new();
                let name = format!("Pattern-{mid}.wav");
                let path = self.source.with_file_name(&name);
                let mut file = fs::File::create_new(&path)?;
                created.push((mid, path.clone()));
                let bytes = frames * 2;
                file.write_all(b"RIFF")?;
                file.write_all(&(36 + bytes).to_le_bytes())?;
                file.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
                file.write_all(&rate.to_le_bytes())?;
                file.write_all(&(rate * 2).to_le_bytes())?;
                file.write_all(b"\x02\0\x10\0data")?;
                file.write_all(&bytes.to_le_bytes())?;
                file.set_len(44 + u64::from(bytes))?;
                file.sync_all()?;
                drop(file);
                let options = ImportOptions {
                    media_id: Some(mid),
                    ..Default::default()
                };
                let media = rizz_media::import_blocking(&path, &options)?
                    .media_ref()?
                    .with_path_relative(Some(name));
                let cid = ClipId::new();
                let mut data = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
                    "version":1,"bars":bars,"root":0,"scale":"Chromatic","step":240,"tone":Tone::SILK,"notes":notes
                }}});
                data.sort_all_objects();
                let clip = Clip::new(cid, mid, Ticks(start), Ticks(length))?
                    .with_name("MIDI pattern")
                    .with_passthrough(Passthrough::from_json(data.to_string()));
                out.push((media, clip));
            }
            Ok(out)
        })();
        let built = match built {
            Ok(built) => built,
            Err(error) => {
                for (mid, path) in created {
                    self.audio.cache.evict(mid);
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        };

        // Assemble the document: absorbed starters leave, pieces land in one
        // track rebuild, so the history entry is the whole commit.
        let result = (|| -> Result<ClipId> {
            let first = built.first().map(|(_, clip)| clip.id());
            let mut tracks = self.project().tracks().to_vec();
            let track = tracks
                .iter_mut()
                .find(|t| t.id() == id)
                .context("Track removed")?;
            let mut clips: Vec<Arc<Clip>> = track
                .clips()
                .iter()
                .filter(|c| !absorb.contains(&c.id()))
                .cloned()
                .collect();
            for (_, clip) in &built {
                clips.push(Arc::new(clip.clone()));
            }
            *track = Arc::new((**track).clone().with_clips(clips));
            let mut next = Arc::new((**self.project()).clone().with_tracks(tracks));
            for (media, _) in &built {
                next = Arc::new((*next).clone().with_media(Arc::new(media.clone())));
            }
            let limit = project::admission(&next, rate, self.source())?;
            for (media, _) in &built {
                let name = media
                    .path_relative()
                    .context("Missing pattern path")?
                    .to_string();
                let path = self.source.with_file_name(&name);
                VerifiedSnapshot::capture(&path, media, limit)?.import(ImportOptions {
                    engine_rate: Some(rate),
                    cache: Some(self.audio.cache.clone()),
                    ..Default::default()
                })?;
            }
            self.publish_midi(next, label)?;
            self.import_remaining -= cost;
            first.context("No pieces")
        })();
        if result.is_err() {
            for (mid, path) in created {
                self.audio.cache.evict(mid);
                let _ = fs::remove_file(path);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::edit::TrimEdge;
    use std::path::PathBuf;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn record_midi_boundaries_are_readable_atomic_and_lossless() -> Result<()> {
        let dir = Folder(std::env::temp_dir().join(format!("take-{}", ClipId::new())));
        fs::create_dir(&dir.0)?;
        let path = DocumentController::create(&dir.0.join("Song.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let track = ctl.project().tracks()[0].id();
        let note = |start: i64, duration: i64| Note {
            start,
            duration,
            key: 60,
            velocity: 96,
        };
        let grids = |ctl: &DocumentController| -> Vec<(i64, i64, Vec<Note>)> {
            let mut out: Vec<_> = ctl.project().tracks()[0]
                .clips()
                .iter()
                .map(|c| {
                    let grid = DocumentController::midi_grid(c)
                        .expect("every committed clip must decode in the editor");
                    (c.start().get(), grid.bars, grid.notes)
                })
                .collect();
            out.sort_by_key(|&(start, _, _)| start);
            out
        };

        // A sixteen-bar take roundtrips as one readable clip.
        ctl.record_midi(track, 0, vec![note(0, 100), note(16 * BAR - 5, 5)])?;
        let clips = grids(&ctl);
        assert_eq!(clips.len(), 1, "sixteen bars need no split");
        assert_eq!(clips[0].1, 16, "clip rounds to whole bars");
        assert_eq!(clips[0].2.len(), 2, "both notes roundtrip");
        assert!(ctl.undo()?, "single undo removes the commit");
        assert!(ctl.project().tracks()[0].clips().is_empty());

        // Seventeen bars must never become one unreadable clip: the take
        // splits into contiguous editor-readable clips of sixteen plus one.
        ctl.record_midi(track, 20 * BAR, vec![note(0, 100), note(16 * BAR, 5)])?;
        let clips = grids(&ctl);
        assert_eq!(clips.len(), 2, "seventeen bars split into two clips");
        assert_eq!(clips[0].0, 20 * BAR);
        assert_eq!(clips[0].1, 16, "first piece is a full sixteen bars");
        assert_eq!(clips[1].0, 36 * BAR, "second piece is contiguous");
        assert_eq!(clips[1].1, 1, "second piece carries the remaining bar");
        assert_eq!(clips[0].2, vec![note(0, 100)]);
        assert_eq!(
            clips[1].2,
            vec![note(0, 5)],
            "the second piece re-anchors its notes to its own start"
        );

        // A note straddling the split boundary fragments across both pieces
        // with the sounding span preserved exactly.
        ctl.record_midi(track, 60 * BAR, vec![note(16 * BAR - 10, 20)])?;
        let clips: Vec<_> = grids(&ctl);
        let pair: Vec<_> = clips.iter().filter(|(s, _, _)| *s >= 60 * BAR).collect();
        assert_eq!(pair.len(), 2);
        assert_eq!(
            pair[0].2,
            vec![note(16 * BAR - 10, 10)],
            "the first fragment ends at the boundary"
        );
        assert_eq!(
            pair[1].2,
            vec![note(0, 10)],
            "the second fragment resumes at the boundary"
        );

        // One undo retracts a split commit atomically.
        let occupied = ctl.project().tracks()[0].clips().len();
        assert!(ctl.undo()?);
        assert_eq!(
            ctl.project().tracks()[0].clips().len(),
            occupied - 2,
            "one undo removes both pieces of the split"
        );
        ctl.record_midi(track, 60 * BAR, vec![note(16 * BAR - 10, 20)])?;

        // The 128-bar lifecycle ceiling splits into eight readable clips
        // with no arithmetic overflow at the far end of the timeline.
        ctl.record_midi(track, 200 * BAR, vec![note(128 * BAR - 5, 5)])?;
        let far: Vec<_> = grids(&ctl)
            .into_iter()
            .filter(|(s, _, _)| *s >= 200 * BAR)
            .collect();
        assert_eq!(far.len(), 8, "128 bars split into eight sixteen-bar clips");
        assert!(far.iter().all(|(_, bars, _)| *bars == 16));
        for (i, (start, _, _)) in far.iter().enumerate() {
            assert_eq!(*start, (200 + 16 * i as i64) * BAR, "pieces are contiguous");
        }
        assert_eq!(far[7].2, vec![note(16 * BAR - 5, 5)]);
        assert!(ctl.undo()?, "the 128-bar split is one undo step");
        assert!(
            ctl.project().tracks()[0]
                .clips()
                .iter()
                .all(|c| c.start().get() < 200 * BAR)
        );

        // Contract violations reject before any mutation — retry-safe.
        let stable = ctl.project().clone();
        for bad in [note(-1, 5), note(0, 0), note(129 * BAR, 5)] {
            assert!(ctl.record_midi(track, 400 * BAR, vec![bad]).is_err());
        }
        assert!(
            ctl.record_midi(
                track,
                400 * BAR,
                vec![Note {
                    start: 0,
                    duration: 5,
                    key: 60,
                    velocity: 0,
                }]
            )
            .is_err()
        );
        assert!(
            ctl.record_midi(
                track,
                400 * BAR,
                vec![Note {
                    start: 0,
                    duration: 5,
                    key: 60,
                    velocity: 200,
                }]
            )
            .is_err()
        );
        assert!(
            Arc::ptr_eq(&stable, ctl.project()),
            "rejected takes never mutate the document"
        );

        // A non-empty overlap still rejects, retry-safe.
        assert!(
            ctl.record_midi(track, 60 * BAR, vec![note(0, 100)])
                .is_err()
        );
        assert!(Arc::ptr_eq(&stable, ctl.project()));

        // An empty starter clip in the take range is absorbed atomically
        // rather than blocking the recording.
        let starter = ctl.append_midi(track)?;
        // The coordinator scenario is a four-bar starter: extend the one-bar
        // creation default, then park it in an empty region.
        ctl.trim_clip(starter, TrimEdge::End, 3 * BAR)?;
        let at = ctl.project().tracks()[0]
            .clip(starter)
            .unwrap()
            .start()
            .get();
        ctl.move_clip(starter, 500 * BAR - at)?;
        ctl.record_midi(track, 500 * BAR, vec![note(0, 100)])?;
        let region: Vec<_> = ctl.project().tracks()[0]
            .clips()
            .iter()
            .filter(|c| c.start().get() >= 500 * BAR && c.start().get() < 520 * BAR)
            .collect();
        assert_eq!(region.len(), 1, "the starter is replaced, not layered");
        assert_eq!(
            DocumentController::midi_grid(region[0])?.notes,
            vec![note(0, 100)]
        );
        Ok(())
    }

    #[test]
    fn smf_import_is_atomic_and_export_never_clobbers() -> Result<()> {
        let dir = Folder(std::env::temp_dir().join(format!("smf-{}", ClipId::new())));
        fs::create_dir(&dir.0)?;
        let path = DocumentController::create(&dir.0.join("Song.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let track = ctl.project().tracks()[0].id();
        let input = dir.0.join("phrase.mid");
        let output = dir.0.join("export.mid");
        // Type 1, 480 PPQ, two bars including silence, running status zero-off.
        let raw = b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0";
        let before = ctl.project().clone();
        fs::write(&input, &raw[..raw.len() - 1])?;
        assert!(ctl.import_midi(track, &input).is_err());
        fs::File::create(&input)?.set_len((2 << 20) + 1)?;
        assert!(ctl.import_midi(track, &input).is_err());
        assert!(Arc::ptr_eq(&before, ctl.project()));
        fs::write(&input, raw)?;
        ctl.set_track_locked(track, true)?;
        assert!(ctl.import_midi(track, &input).is_err());
        assert!(ctl.undo()?);
        let id = ctl.import_midi(track, &input)?;
        let source = ctl.project().tracks()[0].clip(id).unwrap().clone();
        assert_eq!(source.end().get(), 7680);
        let expected = Note {
            start: 480,
            duration: 960,
            key: 64,
            velocity: 96,
        };
        assert_eq!(DocumentController::midi_grid(&source)?.notes, [expected]);
        assert!(ctl.export_midi(&source, &input).is_err());
        assert_eq!(fs::read(&input)?, raw);
        ctl.export_midi(&source, &output)?;
        assert_eq!(smf::load(&output)?, (2, vec![expected]));
        assert!(ctl.undo()?);
        assert!(ctl.project().media().is_empty());
        assert!(ctl.export_midi(&source, &dir.0.join("stale.mid")).is_err());
        Ok(())
    }

    #[test]
    fn native_notes_survive_history_and_reopen() -> Result<()> {
        let dir = Folder(std::env::temp_dir().join(format!("notes-{}", ClipId::new())));
        fs::create_dir(&dir.0)?;
        let path = DocumentController::create(&dir.0.join("MIDI.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let track = ctl.project().tracks()[0].id();
        let id = ctl.append_midi(track)?;
        let clip = |ctl: &DocumentController| ctl.project().tracks()[0].clip(id).unwrap().clone();
        let empty = clip(&ctl);
        assert!(ctl.add_note(&empty, 3840, 60, 96).is_err());
        ctl.add_note(&empty, 73, 60, 96)?;
        assert!(ctl.remove_note(&empty, 0).is_err());
        let before = clip(&ctl);
        assert!(ctl.set_note_velocity(&before, 0, 0).is_err());
        ctl.set_note_velocity(&before, 0, 127)?;
        let revised = clip(&ctl);
        let rendered = freeze::render_native(&revised, &ctl.audio.map, 1_000_000)
            .map_err(anyhow::Error::msg)?;
        assert!(rendered.iter().any(|v| v[0] != 0.));
        ctl.remove_note(&revised, 0)?;
        assert!(DocumentController::midi_grid(&clip(&ctl))?.notes.is_empty());
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&clip(&ctl), &revised));
        ctl.set_note_velocity(&revised, 0, 127)?;
        assert!(ctl.undo_stack().can_redo());
        let reopened = DocumentController::open(ctl.save_copy()?, true)?;
        let note = DocumentController::midi_grid(&clip(&reopened))?.notes[0];
        assert_eq!(
            (note.start, note.duration, note.key, note.velocity),
            (73, 240, 60, 127)
        );
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&clip(&ctl), &before));
        assert!(ctl.undo()?);
        assert!(ctl.undo()?);
        assert!(ctl.project().media().is_empty());
        Ok(())
    }

    #[test]
    fn grid_and_note_edits_are_bounded_atomic_and_persistent() -> Result<()> {
        let dir = Folder(std::env::temp_dir().join(format!("notes-{}", ClipId::new())));
        fs::create_dir(&dir.0)?;
        let path = DocumentController::create(&dir.0.join("Edit.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let track = ctl.project().tracks()[0].id();
        let id = ctl.append_midi(track)?;
        let clip = |c: &DocumentController| c.project().tracks()[0].clip(id).unwrap().clone();
        ctl.add_note(&clip(&ctl), 73, 60, 91)?;
        let before = clip(&ctl);
        assert!(ctl.set_midi_step(&before, 0).is_err());
        assert!(ctl.move_note(&before, 0, i64::MAX, 60).is_err());
        assert!(ctl.move_note(&before, 0, -1, 60).is_err());
        assert!(ctl.move_note(&before, 0, 0, 128).is_err());
        assert!(ctl.resize_note(&before, 0, 0).is_err());
        assert!(ctl.resize_note(&before, 0, 3768).is_err());
        assert!(ctl.resize_note(&before, 1, 10).is_err());
        ctl.set_midi_step(&before, 320)?;
        assert!(ctl.move_note(&before, 0, 0, 42).is_err());
        let unchanged = DocumentController::midi_grid(&clip(&ctl))?.notes[0];
        assert_eq!((unchanged.start, unchanged.duration), (73, 240));
        ctl.move_note(&clip(&ctl), 0, 3360, 71)?;
        ctl.resize_note(&clip(&ctl), 0, 480)?;
        ctl.add_note(&clip(&ctl), 16, 127, 39)?;
        let chord = clip(&ctl);
        assert!(ctl.transpose_midi(&chord, 1).is_err());
        assert!(ctl.set_note_velocities(&chord, &[(0, 22), (1, 0)]).is_err());
        assert!(
            ctl.set_note_velocities(&chord, &[(0, 22), (0, 23)])
                .is_err()
        );
        assert!(Arc::ptr_eq(&chord, &clip(&ctl)));
        ctl.set_note_velocities(&chord, &[(0, 127), (1, 1)])?;
        let painted = DocumentController::midi_grid(&clip(&ctl))?;
        assert_eq!(
            (painted.notes[0].velocity, painted.notes[1].velocity),
            (127, 1)
        );
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&chord, &clip(&ctl)));
        ctl.transpose_midi(&chord, -12)?;
        let transposed = clip(&ctl);
        ctl.quantize_midi(&transposed)?;
        let quantized = clip(&ctl);
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&transposed, &clip(&ctl)));
        ctl.move_note(&transposed, 0, 3360, 59)?;
        ctl.resize_note(&transposed, 0, 480)?;
        ctl.set_midi_step(&transposed, 320)?;
        assert!(ctl.redo()?);
        assert!(Arc::ptr_eq(&quantized, &clip(&ctl)));
        let reopened = DocumentController::open(ctl.save_copy()?, true)?;
        let grid = DocumentController::midi_grid(&clip(&reopened))?;
        assert_eq!(grid.step, 320);
        let a = grid.notes[0];
        let b = grid.notes[1];
        assert_eq!(
            (a.start, a.duration, a.key, a.velocity),
            (3520, 320, 59, 91)
        );
        assert_eq!((b.start, b.duration, b.key, b.velocity), (0, 320, 115, 39));
        Ok(())
    }

    #[test]
    fn unknown_fields_are_preserved_or_refused() {
        let mut data = json!({"other": 9007199254740993_u64,"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"bars":2,"root":0,"scale":"Chromatic","step":240,"tone":"Silk",
            "notes":[{"key":70,"start":10,"duration":410,"velocity":23}]
        }}});
        assert_eq!(decode(data.clone()).unwrap().fields, data);
        data[PATTERN]["midi"]["notes"][0]["future"] = json!(true);
        assert!(decode(data).is_none());
    }
}
