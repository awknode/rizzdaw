//! CR-014 worker-only compatibility prints. Caller owns patch resolution,
//! upstream dependencies and the subsequent atomic document replacement.
use crate::forge_node::{
    Bank, ForgeNode, Hooks, Patch,
    lanes::{Lanes, RackInputs},
};
use crate::forge_score::{self, CompiledNote};
mod local;
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, DeviceId, Document, MediaId, MediaRef, Passthrough, Rgb,
    Samples, Ticks, TimeMap, Track, TrackId, document::Blake3Hex,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, BufWriter, Read, Result, Seek},
    path::{Path, PathBuf},
    sync::Arc,
};

/// Bump whenever the instrument renderer, edge compiler or print policy changes.
pub const REVISION: &str = "org.rizzdaw.forge-print/1";

/// The worker may pad with zeros once all voices and effects are quiescent.
/// Return true even between echoes or before a delayed effect can sound.
pub trait PrintHooks: Hooks {
    fn tail_pending(&self) -> bool;
}
impl PrintHooks for () {
    fn tail_pending(&self) -> bool {
        false
    }
}

struct Staged(PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Resolved, validated instrument inputs. Include all effective defaults, table
/// identities, macro mappings and values, hook revisions and upstream content
/// digests. Array order matters; object member order does not.
#[derive(Clone, Serialize)]
pub struct Inputs {
    pub patch: Value,
    pub automation: Value,
    pub macros: Value,
    pub modulators: Value,
    pub upstream: Value,
}

/// Validated source and the exact inputs used to key its print. Resolving
/// again on reopen detects a revised table even if its saved name is unchanged.
/// The host supplies current external controls and upstream dependencies.
pub struct BoundSource<'a> {
    slot: &'a rizz_core::NativeInstrumentSlot,
    inputs: Inputs,
    patch: Patch,
    local: Option<crate::modulators::Resolved>,
    track_bases: bool,
}

impl<'a> BoundSource<'a> {
    /// The project binder shared by print verification, live MIDI and detached
    /// preflight. Only local, fully resolved inputs are supported here.
    pub fn for_project(
        track: &Track,
        slot: &'a rizz_core::NativeInstrumentSlot,
        banks: &mut crate::forge_patch::RecipeBanks,
    ) -> Result<Self> {
        if slot.patch_json.len() > rizz_core::NativeInstrumentSlot::MAX_PATCH_BYTES {
            return Err(invalid("Oversized Forge patch"));
        }
        let fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
        let fields = fields
            .as_object()
            .ok_or_else(|| invalid("Invalid track extensions"))?;
        if fields.keys().any(|k| {
            k.starts_with("org.rizzdaw.forge-")
                && k != crate::forge_node::lanes::KEY
                && k != crate::forge_node::lanes::RACK_KEY
        }) || track
            .devices()
            .iter()
            .any(|d| matches!(d.kind(), rizz_core::DeviceKind::Clap { .. }))
        {
            return Err(invalid("Unresolved Forge inputs"));
        }
        let lanes = crate::automation::Lanes::read(track)
            .map_err(|_| invalid("Unsupported effect automation"))?;
        if lanes.lanes.iter().any(|l| l.device == slot.id) {
            return Err(invalid("Unresolved Forge automation"));
        }
        let patch: Value = serde_json::from_str(&slot.patch_json)?;
        // Persistence compares the round-tripped slot byte for byte.
        if serde_json::to_vec(&patch)? != slot.patch_json.as_bytes() {
            return Err(invalid("Use canonical saved patch JSON"));
        }
        let inputs = Inputs {
            patch,
            automation: json!([]),
            macros: json!({}),
            modulators: json!([]),
            upstream: json!([]),
        };
        let source = Self::from_catalog(slot, inputs, banks)?.with_automation(track)?;
        if fields.contains_key(crate::modulators::KEY) {
            source.with_local_modulation(track)
        } else {
            Ok(source)
        }
    }

    /// Validate the exact slot (including opaque pre-lift state) and compile
    /// editable MIDI. A wrapper can never enter this path, even if marked.
    pub fn live_midi(
        doc: &Document,
        track: &Track,
        slot: &'a rizz_core::NativeInstrumentSlot,
        map: &ConstantTempoMap,
        banks: &mut crate::forge_patch::RecipeBanks,
    ) -> Result<(Patch, Vec<CompiledNote>)> {
        if doc.track(track.id()).map(Arc::as_ref) != Some(track) || map.tempo() != doc.tempo() {
            return Err(invalid("Stale Forge MIDI track or clock"));
        }
        // The Studio Forge macro bank uses one neutral chain. Do not
        // silently ignore an actual split, effect chain or layered synth.
        if let Some(rack) = crate::music_rack::MusicRack::read(track).map_err(io::Error::other)?
            && !rack.bypass
        {
            let [chain] = rack.chains.as_slice() else {
                return Err(invalid("Layered racks cannot drive Forge MIDI"));
            };
            if !rack.instrument
                || chain.mute
                || chain.gain_db != 0.
                || chain.pan != 0.
                || chain.keys != [0, 127]
                || chain.velocities != [1, 127]
                || chain.transpose != 0
                || chain.swing != 0.
                || !chain.stages.is_empty()
                || crate::forge_node::lanes::RackInputs::read(track)
                    .map_err(io::Error::other)?
                    .is_none()
            {
                return Err(invalid("Expected a neutral Forge macro rack"));
            }
        }
        let notes = forge_score::compile_live_midi(doc, track, map).map_err(invalid)?;
        let source = Self::for_project(track, slot, banks)?;
        PrintPlan::verify_slot(doc, track, slot, &source.inputs)?;
        if let Some(local) = source.local {
            local::Motion::compile(local, map.sample_rate(), doc.tempo().get())?;
        }
        Ok((source.patch, notes))
    }

    /// Use the project's worker cache for both original and reopened prints.
    pub fn from_catalog(
        slot: &'a rizz_core::NativeInstrumentSlot,
        inputs: Inputs,
        banks: &mut crate::forge_patch::RecipeBanks,
    ) -> Result<Self> {
        Self::bind(slot, inputs, |id| banks.resolve(id))
    }

    /// Resolve on the worker. The slot is authoritative: a different cached
    /// patch or a rejected registry key cannot be paired with its audio.
    pub fn bind(
        slot: &'a rizz_core::NativeInstrumentSlot,
        mut inputs: Inputs,
        lookup: impl FnMut(&str) -> Option<Bank>,
    ) -> Result<Self> {
        let patch = crate::forge_patch::bind(&slot.patch_json, lookup)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if serde_json::from_str::<Value>(&slot.patch_json)? != inputs.patch {
            return Err(invalid("Forge patch differs from resolved inputs"));
        }
        let tables = patch
            .tables
            .each_ref()
            .map(|bank| bank.fingerprint().to_hex().to_string());
        // The version covers effective defaults that are absent from `set`.
        // Keep oscillator order; a pair of swapped banks is a different source.
        inputs.upstream = json!({"defaults":1,"tables":tables,"external":inputs.upstream});
        Ok(Self {
            slot,
            inputs,
            patch,
            local: None,
            track_bases: false,
        })
    }

    /// Derive the saved key and the live base curves from the same validated
    /// bank. An absent or cleared bank keeps the v1 no-automation key.
    pub fn with_automation(mut self, track: &Track) -> Result<Self> {
        let bank = Lanes::read(track).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        bank.check_instrument(self.slot)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let rack =
            RackInputs::read(track).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        self.inputs.automation = if bank.lanes.is_empty() {
            json!([])
        } else {
            serde_json::to_value(&bank)?
        };
        self.inputs.macros = match &rack {
            Some(data) => serde_json::to_value(data)?,
            None => json!({}),
        };
        self.patch.automation = bank;
        self.patch.rack = rack;
        self.track_bases = true;
        Ok(self)
    }

    /// Bind the original owner (including its random seed) and complete graph.
    /// Local M2 replaces caller hooks: no unkeyed external input can participate.
    pub fn with_local_modulation(mut self, track: &Track) -> Result<Self> {
        let (key, resolved) = local::resolve(track)?;
        self.inputs.modulators = key;
        self.local = Some(resolved);
        Ok(self)
    }

    /// Check the full score, clock, patch and local graph for a dry run. This
    /// consumes the binding so no stale plan can be used to publish later.
    pub fn preflight(
        self,
        doc: &Document,
        clips: &[Clip],
        rate: u32,
        occupied: &BTreeSet<ClipId>,
    ) -> Result<PrintPlan> {
        let plan = PrintPlan::prepare(doc, self.slot.id, clips, rate, &self.inputs, occupied)?;
        if let Some(local) = self.local {
            local::Motion::compile(local, rate, doc.tempo().get())?;
        }
        ForgeNode::prepare(plan.map, self.patch, &plan.notes)
            .map_err(|_| invalid("Invalid Forge patch or schedule"))?;
        Ok(plan)
    }

    /// Prepare and publish through the same resolved patch. Never accept a
    /// second, independently supplied `Patch` between keying and rendering.
    pub fn publish(
        self,
        doc: &Document,
        clips: &[Clip],
        rate: u32,
        occupied: &BTreeSet<ClipId>,
        path: &Path,
        hooks: &mut impl PrintHooks,
    ) -> Result<(PrintPlan, Blake3Hex)> {
        let plan = PrintPlan::prepare(doc, self.slot.id, clips, rate, &self.inputs, occupied)?;
        let hash = if let Some(local) = self.local {
            let mut motion = local::Motion::compile(local, rate, doc.tempo().get())?;
            plan.publish(path, self.patch, &mut motion)?
        } else {
            plan.publish(path, self.patch, hooks)?
        };
        Ok((plan, hash))
    }

    /// Recompute the key and verify the resolved backing on the worker.
    /// A disabled instrument may be saved but cannot replace its backing.
    pub fn verify(
        self,
        doc: &Document,
        owner: TrackId,
        rate: u32,
        media: MediaId,
        path: &Path,
    ) -> Result<Option<Patch>> {
        if self.track_bases {
            let track = doc
                .track(owner)
                .ok_or_else(|| invalid("Missing automation owner"))?;
            if Lanes::read(track).as_ref() != Ok(&self.patch.automation)
                || RackInputs::read(track).as_ref() != Ok(&self.patch.rack)
            {
                return Err(invalid("Stale Forge automation or rack mapping"));
            }
        }
        if self.local.is_some() {
            let track = doc
                .track(owner)
                .ok_or_else(|| invalid("Missing modulation owner"))?;
            let (key, resolved) = local::resolve(track)?;
            if key != self.inputs.modulators {
                return Err(invalid("Stale Forge modulation"));
            }
            local::Motion::compile(resolved, rate, doc.tempo().get())?;
        }
        PrintPlan::verify_track(doc, owner, self.slot, rate, &self.inputs, media, path)?;
        Ok(self.slot.enabled.then_some(self.patch))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub frames: i64,
    pub ticks: Ticks,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl Span {
    /// Check both limits *after* padding to the first representable tick.
    pub fn preflight(map: &ConstantTempoMap, last_off: i64) -> Result<Self> {
        let rate = i64::from(map.sample_rate());
        if !(44100..=192000).contains(&rate) || !(0..=3570 * rate).contains(&last_off) {
            return Err(invalid("Forge rate or duration out of range"));
        }
        let end = last_off + 30 * rate;
        let mut ticks = map.samples_to_ticks(Samples(end));
        if map.ticks_to_samples(ticks).get() < end {
            ticks = Ticks(ticks.get() + 1);
        }
        let frames = map.ticks_to_samples(ticks).get();
        if frames > 3600 * rate || frames * 8 > (2_i64 << 30) {
            return Err(invalid("Forge print exceeds 3600 seconds or 2 GiB"));
        }
        Ok(Self { frames, ticks })
    }
}

pub struct PrintPlan {
    map: ConstantTempoMap,
    span: Span,
    score: Value,
    render_key: Blake3Hex,
    notes: Vec<CompiledNote>,
}

fn digest(hash: blake3::Hash) -> Blake3Hex {
    Blake3Hex::new(hash.to_hex().to_string()).expect("BLAKE3 produces 64 hex digits")
}

impl PrintPlan {
    /// Worker only. Verify the current document snapshot before lifting a slot
    /// or reusing its backing. The resolver supplies the media ID corresponding
    /// to `path` and the registry-validated inputs (including the saved patch).
    /// Disabled slots may be verified for saving but still play audio only.
    pub fn verify_track(
        doc: &Document,
        owner: TrackId,
        slot: &rizz_core::NativeInstrumentSlot,
        rate: u32,
        inputs: &Inputs,
        media: MediaId,
        path: &Path,
    ) -> Result<Self> {
        let track = doc
            .track(owner)
            .ok_or_else(|| invalid("Missing Forge track"))?;
        Self::verify_slot(doc, track, slot, inputs)?;
        let map =
            ConstantTempoMap::new(doc.tempo(), rate).map_err(|_| invalid("Invalid print rate"))?;
        Span::preflight(&map, 0)?;
        let saved =
            forge_score::read(doc, track, slot.id, &map, &mut BTreeSet::new()).map_err(invalid)?;
        let expected = Self::prepare(doc, slot.id, &saved.clips, rate, inputs, &BTreeSet::new())?;
        let [wrapper] = track.clips() else {
            return Err(invalid("Expected one Forge backing"));
        };
        let reference = doc
            .media()
            .get(&media)
            .ok_or_else(|| invalid("Missing Forge media"))?;
        if wrapper.media() != media
            || reference.id() != media
            || reference.native_rate() != rate
            || wrapper.length() != expected.span.ticks
            || reference.length_frames() != expected.span.frames as u64
        {
            return Err(invalid("Mismatched Forge media or span"));
        }
        expected.verify(path, &saved.render_key, reference.content_hash())?;
        Ok(expected)
    }

    fn verify_slot(
        doc: &Document,
        track: &Track,
        slot: &rizz_core::NativeInstrumentSlot,
        inputs: &Inputs,
    ) -> Result<()> {
        let owner = track.id();
        if slot.patch_json.len() > rizz_core::NativeInstrumentSlot::MAX_PATCH_BYTES
            || inputs.patch["version"] != 1
            || !inputs.patch["set"].is_object()
            || serde_json::from_str::<Value>(&slot.patch_json)? != inputs.patch
            || doc
                .tracks()
                .iter()
                .any(|t| t.id() != owner && t.native_instrument().is_some_and(|s| s.id == slot.id))
            || doc
                .tracks()
                .iter()
                .flat_map(|t| t.devices())
                .chain(doc.master().devices())
                .any(|s| s.id() == slot.id)
        {
            return Err(invalid("Invalid Forge patch or device identity"));
        }
        // On load the codec sees an opaque extension, before slot promotion.
        let fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
        let opaque = fields.get("org.rizzdaw.forge");
        let matches = match track.native_instrument() {
            Some(s) => s == slot && opaque.is_none(),
            None => {
                opaque
                    == Some(
                        &json!({"version":1,"id":slot.id,"enabled":slot.enabled,"patch":inputs.patch}),
                    )
            }
        };
        if !matches {
            return Err(invalid("Mismatched Forge slot"));
        }
        Ok(())
    }

    /// `occupied` reserves all other ordinary and embedded clip IDs, excluding
    /// the originals being replaced. No existing backing or file is required.
    pub fn prepare(
        doc: &Document,
        device: DeviceId,
        clips: &[Clip],
        rate: u32,
        inputs: &Inputs,
        occupied: &BTreeSet<ClipId>,
    ) -> Result<Self> {
        let map =
            ConstantTempoMap::new(doc.tempo(), rate).map_err(|_| invalid("Invalid print rate"))?;
        Span::preflight(&map, 0)?;
        let placeholder = digest(blake3::hash(&[]));
        let mut score =
            forge_score::extension(doc, device, clips, placeholder.clone()).map_err(invalid)?;
        score
            .as_object_mut()
            .ok_or_else(|| invalid("Expected score object"))?
            .remove("renderKey");
        let mut key_data = json!({"revision":REVISION,"score":score,"inputs":inputs,"tempoBits":map.tempo().get().to_bits(),"sampleRate":rate});
        key_data.sort_all_objects();
        let mut hash = blake3::Hasher::new();
        serde_json::to_writer(&mut hash, &key_data)?;
        let render_key = digest(hash.finalize());
        score["renderKey"] = json!(render_key.as_str());

        // Exercise the exact reopen compiler with a private, one-tick media
        // reference. Ephemeral identities are never hashed, saved or published.
        let media = MediaId::new();
        let frames = map.ticks_to_samples(Ticks(1)).get() as u64;
        let reference = MediaRef::new(media, "", placeholder, 2, rate, frames)
            .map_err(|_| invalid("Invalid provisional media"))?;
        let shadow = doc.clone().with_media(Arc::new(reference));
        let fields = json!({(forge_score::KEY):score});
        let wrapper = Clip::new(ClipId::new(), media, Ticks::ZERO, Ticks(1))
            .map_err(|_| invalid("Invalid provisional wrapper"))?
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        let track = Track::new(TrackId::new(), "", Rgb::new(0, 0, 0)).with_clip(Arc::new(wrapper));
        let prepared = forge_score::read(&shadow, &track, device, &map, &mut occupied.clone())
            .map_err(invalid)?;
        let last_off = prepared.notes.iter().map(|n| n.off).max().unwrap_or(0);
        Ok(Self {
            map,
            span: Span::preflight(&map, last_off)?,
            score,
            render_key,
            notes: prepared.notes,
        })
    }

    pub fn span(&self) -> Span {
        self.span
    }
    pub fn notes(&self) -> &[CompiledNote] {
        &self.notes
    }
    pub fn render_key(&self) -> &Blake3Hex {
        &self.render_key
    }
    /// Value for the wrapper's `org.rizzdaw.forge-score` field.
    pub fn score(&self) -> &Value {
        &self.score
    }

    fn spec(&self) -> hound::WavSpec {
        hound::WavSpec {
            channels: 2,
            sample_rate: self.map.sample_rate(),
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        }
    }

    /// Recheck both provenance and the complete file digest before reusing
    /// a print. Call on a freshly prepared plan with the saved key and hash.
    pub fn verify(
        &self,
        path: &Path,
        saved_key: &Blake3Hex,
        content_hash: &Blake3Hex,
    ) -> Result<()> {
        if saved_key != &self.render_key {
            return Err(invalid("Stale Forge render key"));
        }
        if self.inspect(path, None)? != *content_hash {
            return Err(invalid("Damaged Forge print"));
        }
        Ok(())
    }

    fn inspect(&self, path: &Path, expected_pcm: Option<blake3::Hash>) -> Result<Blake3Hex> {
        if !path.symlink_metadata()?.is_file() {
            return Err(invalid("Expected a regular Forge WAV"));
        }
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let payload = self.span.frames as u64 * 8;
        if !(payload + 44..=payload + 4096).contains(&length) {
            return Err(invalid("Incorrect Forge print length"));
        }
        {
            let reader = hound::WavReader::new(&mut file).map_err(io::Error::other)?;
            if reader.spec() != self.spec() || i64::from(reader.duration()) != self.span.frames {
                return Err(invalid("Incorrect Forge WAV format or duration"));
            }
        }
        let header = file.stream_position()?;
        if header + payload != length {
            return Err(invalid("Truncated or trailing Forge data"));
        }
        file.rewind()?;
        let mut full = blake3::Hasher::new();
        let mut pcm = blake3::Hasher::new();
        let mut buf = [0; 16384];
        file.read_exact(&mut buf[..header as usize])?;
        full.update(&buf[..header as usize]);
        let mut remaining = payload;
        while remaining != 0 {
            let n = remaining.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..n])?;
            full.update(&buf[..n]);
            if expected_pcm.is_some() {
                pcm.update(&buf[..n]);
            }
            remaining -= n as u64;
        }
        if expected_pcm.is_some_and(|expected| expected != pcm.finalize()) {
            return Err(invalid("Forge PCM read-back mismatch"));
        }
        Ok(digest(full.finalize()))
    }

    /// Supply the verified patch and fresh hooks matching `Inputs`. Returns
    /// the whole-file media digest; the destination must be a new filename.
    pub fn publish(
        &self,
        path: &Path,
        patch: Patch,
        hooks: &mut impl PrintHooks,
    ) -> Result<Blake3Hex> {
        if path.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let mut node = ForgeNode::prepare(self.map, patch, &self.notes)
            .map_err(|_| invalid("Invalid Forge patch or schedule"))?;
        let temp = path.with_file_name(format!(".forge-{}.tmp", MediaId::new()));
        let file = File::create_new(&temp)?;
        let staged = Staged(temp);
        let rendered = self.stream(file, &mut node, hooks)?;
        let hash = self.inspect(&staged.0, Some(rendered))?;
        // Same-directory hard link creates one complete name or fails without
        // replacing a racing publisher's media. Never fall back to a copy.
        fs::hard_link(&staged.0, path)?;
        Ok(hash)
    }

    fn stream(
        &self,
        file: File,
        node: &mut ForgeNode,
        hooks: &mut impl PrintHooks,
    ) -> Result<blake3::Hash> {
        const BLOCK: usize = 1024;
        let mut writer =
            hound::WavWriter::new(BufWriter::new(&file), self.spec()).map_err(io::Error::other)?;
        let mut pcm = blake3::Hasher::new();
        let mut left = [0.; BLOCK];
        let mut right = left;
        let mut buf = [0; BLOCK * 8];
        let off = self.notes.iter().map(|n| n.off).max().unwrap_or(0);
        let end = off + 30 * i64::from(self.map.sample_rate());
        let mut at = 0;
        while at < self.span.frames {
            let active = at < off || node.has_pending_tail() || hooks.tail_pending();
            if at >= end && active {
                return Err(invalid("Forge tail exceeds 30 seconds"));
            }
            let limit = if active { end } else { self.span.frames };
            let n = (limit - at).min(BLOCK as i64) as usize;
            if active {
                let positions: [i64; BLOCK] = std::array::from_fn(|i| at + i as i64);
                node.render_with(&positions[..n], &mut left[..n], &mut right[..n], hooks);
                if node.invalid_samples() != 0 {
                    return Err(invalid("Nonfinite Forge output"));
                }
            } else {
                left.fill(0.);
                right.fill(0.);
            }
            let samples = (0..n).flat_map(|i| [left[i], right[i]]);
            for (dest, x) in buf.as_chunks_mut::<4>().0.iter_mut().zip(samples) {
                *dest = x.to_le_bytes();
                writer.write_sample(x).map_err(io::Error::other)?;
            }
            pcm.update(&buf[..8 * n]);
            at += n as i64;
        }
        if node.has_pending_tail() || hooks.tail_pending() {
            return Err(invalid("Forge tail exceeds 30 seconds"));
        }
        writer.finalize().map_err(io::Error::other)?;
        file.sync_all()?;
        Ok(pcm.finalize())
    }
}
