//! Forge conversion, verified reprint jobs and track macro state.
//!
//! Rendering is always prepared off the controller thread. The worker returns a
//! complete document plus decoded replacement media; only the poll completion
//! publishes cache entries, rebuilds the engine and pushes one undo entry.

use super::*;
use rizz_core::{ClipId, DeviceId, NativeInstrumentSlot, Passthrough, Track};
use rizz_engine::DspProcessorFactory;
use rizz_engine::forge_node::lanes::{Mappings, RACK_KEY, RackInputs};
use rizz_engine::mix::{MusicRack, RackChain};
use rizz_media::{ImportOptions, import::VerifiedSnapshot};
use rizz_persist::ParamCodec;
use rizz_persist::paths::{MediaLocation, resolve_verified_media};
use rizzdaw_cli::forge::PendingPrint;
use serde_json::{Map, Value, json};
use std::sync::mpsc;

pub const FORGE_KEY: &str = "org.rizzdaw.forge";
const PRINT_LIMIT: u64 = 64 << 20;

/// One UI-requested Forge mutation. Drafts carry the shared v1 wire values;
/// the single-control shortcut and rack macros use normalized values.
#[derive(Clone, Debug)]
pub enum ForgeEdit {
    ApplyDraft(rizz_vm::forge::Request),
    ApplyPreset {
        preset: String,
    },
    SetPatchValue {
        key: String,
        value: f64,
    },
    SetMacro {
        index: usize,
        value: f32,
    },
    EditMacroLane {
        index: usize,
        old: Option<rizz_engine::automation::Point>,
        new: Option<rizz_engine::automation::Point>,
    },
    ReplaceMacroLane {
        index: usize,
        points: Vec<rizz_engine::automation::Point>,
    },
}

#[derive(Clone, Debug)]
pub struct ForgeEditDone {
    pub track: TrackId,
    pub clip: ClipId,
    pub media: MediaId,
    pub label: String,
    pub path: PathBuf,
    pub peaks: Option<Arc<rizz_media::PeakPyramid>>,
}

pub enum ForgeEditPoll {
    None,
    Running,
    Finished(Result<ForgeEditDone, String>),
}

pub(super) struct ForgeJob {
    rx: mpsc::Receiver<Result<PreparedForge, String>>,
    original: Arc<Document>,
    source: PathBuf,
    revision: u64,
    track: TrackId,
    label: String,
}

struct PreparedForge {
    receipt: PendingPrint,
    doc: Document,
    media: rizz_core::MediaRef,
    clip: ClipId,
    output: rizz_media::ImportOutput,
}

/// The forge slot either in its typed live form or as the opaque v1 track
/// extension left in place when verification did not admit it.
#[derive(Clone, Debug, PartialEq)]
pub struct ForgeSlotView {
    pub id: DeviceId,
    pub enabled: bool,
    pub patch_json: String,
    pub opaque: bool,
}

impl ForgeSlotView {
    fn slot(&self) -> NativeInstrumentSlot {
        NativeInstrumentSlot {
            id: self.id,
            enabled: self.enabled,
            patch_json: self.patch_json.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ForgeRackView {
    pub labels: [String; 8],
    pub macros: [f32; 8],
    pub mapped: [bool; 8],
    pub bypass: bool,
}

fn fields(track: &Track) -> Result<Map<String, Value>, String> {
    serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
        .map_err(|e| format!("Invalid track extensions: {e}"))
}

fn pack(track: &Track, fields: Map<String, Value>) -> Track {
    track
        .clone()
        .with_passthrough(Passthrough::from_json(Value::Object(fields).to_string()))
}

fn wire_slot(slot: &NativeInstrumentSlot) -> Result<Value, String> {
    let patch: Value = serde_json::from_str(&slot.patch_json).map_err(|e| e.to_string())?;
    Ok(json!({"version":1,"id":slot.id,"enabled":slot.enabled,"patch":patch}))
}

fn decode_wire(value: &Value) -> Option<NativeInstrumentSlot> {
    let fields = value.as_object()?;
    if fields.len() != 4 || fields.get("version")?.as_u64()? != 1 {
        return None;
    }
    let id = fields.get("id")?.as_str()?.parse::<DeviceId>().ok()?;
    let enabled = fields.get("enabled")?.as_bool()?;
    let patch = fields.get("patch")?;
    if patch.get("version")?.as_u64()? != 1 || !patch.get("set")?.is_object() {
        return None;
    }
    let patch_json = serde_json::to_string(patch).ok()?;
    (patch_json.len() <= NativeInstrumentSlot::MAX_PATCH_BYTES).then_some(NativeInstrumentSlot {
        id,
        enabled,
        patch_json,
    })
}

/// Read the slot without resolving or trusting its backing print.
pub fn read_forge_slot(track: &Track) -> Result<Option<ForgeSlotView>, String> {
    if let Some(slot) = track.native_instrument() {
        return Ok(Some(ForgeSlotView {
            id: slot.id,
            enabled: slot.enabled,
            patch_json: slot.patch_json.clone(),
            opaque: false,
        }));
    }
    let data = fields(track)?;
    let Some(raw) = data.get(FORGE_KEY) else {
        return Ok(None);
    };
    let Some(slot) = decode_wire(raw) else {
        return Err("Unsupported Forge instrument · original preserved".into());
    };
    Ok(Some(ForgeSlotView {
        id: slot.id,
        enabled: slot.enabled,
        patch_json: slot.patch_json,
        opaque: true,
    }))
}

pub fn has_forge(track: &Track) -> bool {
    if track.native_instrument().is_some() {
        return true;
    }
    fields(track)
        .ok()
        .is_some_and(|data| data.contains_key(FORGE_KEY))
}

pub fn forge_rack(track: &Track) -> Result<Option<ForgeRackView>, String> {
    let Some(rack) = MusicRack::read(track)? else {
        return Ok(None);
    };
    let mappings = Mappings::read(track)?;
    let mapped = std::array::from_fn(|i| mappings.as_ref().is_some_and(|m| m.uses(i)));
    Ok(Some(ForgeRackView {
        labels: rack.labels,
        macros: rack.macros,
        mapped,
        bypass: rack.bypass,
    }))
}

pub fn patch_preset(patch_json: &str) -> Option<String> {
    serde_json::from_str::<Value>(patch_json)
        .ok()?
        .get("preset")?
        .as_str()
        .map(str::to_owned)
}

pub fn patch_control(patch_json: &str, key: &str) -> Option<f64> {
    serde_json::from_str::<Value>(patch_json)
        .ok()?
        .get("set")?
        .get(key)?
        .as_f64()
}

fn replace_track(doc: &Document, track: TrackId, replacement: Track) -> Result<Document> {
    let mut tracks = doc.tracks().to_vec();
    let index = tracks
        .iter()
        .position(|t| t.id() == track)
        .context("Forge track removed")?;
    tracks[index] = Arc::new(replacement);
    Ok(doc.clone().with_tracks(tracks))
}

fn opaque_track(track: &Track, slot: &NativeInstrumentSlot) -> Result<Track, String> {
    let mut data = fields(track)?;
    data.insert(FORGE_KEY.into(), wire_slot(slot)?);
    Ok(pack(track, data).with_native_instrument(None))
}

fn opaque_document(
    doc: &Document,
    owner: TrackId,
    slot: &NativeInstrumentSlot,
) -> Result<Document, String> {
    let track = doc.track(owner).ok_or("Missing Forge track")?;
    let replacement = opaque_track(track, slot)?;
    let mut tracks = doc.tracks().to_vec();
    let index = tracks
        .iter()
        .position(|t| t.id() == owner)
        .ok_or("Missing Forge track")?;
    tracks[index] = Arc::new(replacement);
    Ok(doc.clone().with_tracks(tracks))
}

fn macro_value(patch: &Value, target: &str, start: f64, end: f64) -> f32 {
    let Some(desc) = rizz_dsp::forge::params::V1::get(target) else {
        return 0.;
    };
    let default = desc.normalize(f64::from(desc.default)).unwrap_or(0.);
    let target_n = patch
        .get("set")
        .and_then(|set| set.get(target))
        .and_then(Value::as_f64)
        .unwrap_or(default)
        .clamp(0., 1.);
    let (Some(start_n), Some(end_n)) = (desc.normalize(start), desc.normalize(end)) else {
        return 0.;
    };
    let width = end_n - start_n;
    if width.abs() < 1e-9 {
        return 0.;
    }
    (((target_n - start_n) / width).clamp(0., 1.)) as f32
}

fn initial_macro_values(patch: &Value) -> [f32; 8] {
    [
        macro_value(patch, "filter1.cutoff", 80., 8000.),
        macro_value(patch, "filter2.cutoff", 200., 12000.),
        macro_value(patch, "osc1.pos", 0., 1.),
        macro_value(patch, "osc2.pos", 0., 1.),
        macro_value(patch, "osc1.level", 0., 1.),
        macro_value(patch, "osc2.level", 0., 1.),
        macro_value(patch, "glide.time", 0., 0.25),
        0.5,
    ]
}

fn default_rack(macros: [f32; 8]) -> MusicRack {
    let mut labels: [String; 8] = std::array::from_fn(|i| format!("Macro {}", i + 1));
    for (label, name) in labels.iter_mut().zip([
        "Cutoff", "Filter 2", "Table 1", "Table 2", "Osc 1", "Osc 2", "Glide",
    ]) {
        *label = name.into();
    }
    MusicRack {
        version: 1,
        name: "Forge".into(),
        bypass: false,
        instrument: true,
        labels,
        macros,
        chains: vec![RackChain {
            name: "Forge".into(),
            mute: false,
            gain_db: 0.,
            pan: 0.,
            tone: rizz_engine::inspire::Tone::SILK,
            keys: [0, 127],
            velocities: [1, 127],
            transpose: 0,
            swing: 0.,
            beats: 1,
            stages: vec![],
        }],
    }
}

fn install_default_rack(doc: &Document, owner: TrackId, macros: [f32; 8]) -> Result<Document> {
    let track = doc.track(owner).context("Missing Forge track")?;
    let mut data: Map<String, Value> =
        serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
    if !data.contains_key(MusicRack::KEY) && !data.contains_key(RACK_KEY) {
        data.insert(
            MusicRack::KEY.into(),
            serde_json::to_value(default_rack(macros))?,
        );
        data.insert(
            RACK_KEY.into(),
            json!({"version":1,"mappings":[
                {"macro":1,"target":"forge.filter1.cutoff","start":80.0,"end":8000.0},
                {"macro":2,"target":"forge.filter2.cutoff","start":200.0,"end":12000.0},
                {"macro":3,"target":"forge.osc1.pos","start":0.0,"end":1.0},
                {"macro":4,"target":"forge.osc2.pos","start":0.0,"end":1.0},
                {"macro":5,"target":"forge.osc1.level","start":0.0,"end":1.0},
                {"macro":6,"target":"forge.osc2.level","start":0.0,"end":1.0},
                {"macro":7,"target":"forge.glide.time","start":0.0,"end":0.25}
            ]}),
        );
    }
    let replacement = pack(track, data);
    RackInputs::read(&replacement).map_err(anyhow::Error::msg)?;
    replace_track(doc, owner, replacement)
}

fn set_macro_values(doc: &Document, owner: TrackId, macros: [f32; 8]) -> Result<Document> {
    let track = doc.track(owner).context("Missing Forge track")?;
    let Some(mut rack) = MusicRack::read(track).map_err(anyhow::Error::msg)? else {
        return install_default_rack(doc, owner, macros);
    };
    if rack.macros == macros {
        return Ok(doc.clone());
    }
    rack.macros = macros;
    let mut data: Map<String, Value> =
        serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
    data.insert(MusicRack::KEY.into(), serde_json::to_value(&rack)?);
    let replacement = pack(track, data);
    RackInputs::read(&replacement).map_err(anyhow::Error::msg)?;
    replace_track(doc, owner, replacement)
}

fn set_macro(doc: &Document, owner: TrackId, index: usize, value: f32) -> Result<Document> {
    ensure!(index < 8, "Forge macro must be 1–8");
    ensure!((0.0..=1.0).contains(&value), "Forge macro must be 0–1");
    let track = doc.track(owner).context("Missing Forge track")?;
    let mappings = Mappings::read(track)
        .map_err(anyhow::Error::msg)?
        .context("Forge track has no macro mappings")?;
    ensure!(
        mappings.uses(index),
        "Macro {} is not mapped to a Forge control",
        index + 1
    );
    let mut rack = MusicRack::read(track)
        .map_err(anyhow::Error::msg)?
        .context("Forge track has no macro rack")?;
    if rack.macros[index] == value {
        return Ok(doc.clone());
    }
    rack.macros[index] = value;
    let mut data: Map<String, Value> =
        serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
    data.insert(MusicRack::KEY.into(), serde_json::to_value(&rack)?);
    let replacement = pack(track, data);
    RackInputs::read(&replacement).map_err(anyhow::Error::msg)?;
    replace_track(doc, owner, replacement)
}

struct Codec;

impl ParamCodec for Codec {
    fn models_number(&self, ty: &str, key: &str) -> bool {
        rizz_core::BuiltinKind::from_type_str(ty)
            .is_some_and(|kind| rizz_dsp::builtin_params(kind).iter().any(|p| p.key == key))
    }

    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        let desc = rizz_dsp::builtin_params(rizz_core::BuiltinKind::from_type_str(ty)?)
            .iter()
            .find(|p| p.key == key)?;
        desc.is_discrete().then_some(desc.choices)
    }
}

struct Work {
    source: PathBuf,
    original: Document,
    edited: Document,
    owner: TrackId,
    old_slot: Option<NativeInstrumentSlot>,
    new_slot: NativeInstrumentSlot,
    conversion: bool,
    patch: Option<(Value, bool)>,
    rate: u32,
}

fn check_budget(frames: i64) -> Result<(), String> {
    let bytes = (frames as u64)
        .checked_mul(8)
        .and_then(|n| n.checked_add(4096))
        .ok_or("Forge print is too large")?;
    if bytes > PRINT_LIMIT {
        return Err(format!(
            "Forge print exceeds 64 MiB ({:.1} MiB)",
            bytes as f64 / f64::from(1 << 20)
        ));
    }
    Ok(())
}

fn render_forge(work: Work) -> Result<PreparedForge, String> {
    let dsp = DspProcessorFactory::new();
    let codec = Codec;
    let host = rizzdaw_cli::forge::ProjectForge::new(&work.source, &codec, &dsp);
    let (next, receipt) = if work.conversion {
        let plan = host
            .plan_conversion(&work.edited, work.owner, &work.new_slot, work.rate)
            .map_err(|e| e.to_string())?;
        check_budget(plan.span().frames)?;
        host.stage_conversion(&work.edited, work.owner, work.new_slot, work.rate)
            .map_err(|e| e.to_string())?
    } else {
        let old = work.old_slot.ok_or("Missing Forge instrument")?;
        if !old.enabled {
            return Err("Enable Forge before editing its print".into());
        }
        let original = opaque_document(&work.original, work.owner, &old)?;
        let edited = opaque_document(&work.edited, work.owner, &old)?;
        let score = rizzdaw_cli::forge::RecipeScore::read(&host, &original, work.owner, &old)
            .map_err(|e| e.to_string())?;
        let plan = score
            .plan(&host, &edited, &work.new_slot)
            .map_err(|e| e.to_string())?;
        check_budget(plan.span().frames)?;
        if let Some((body, replace)) = work.patch {
            // Use the typed track, including any staged post-instrument Grit
            // change. stage_patch verifies the old backing and pins both WAVs.
            host.stage_patch(&work.edited, work.owner, old.id, &body, replace)
                .map_err(|e| format!("Verify Forge source and stage patch: {e}"))?
        } else {
            // The edited rack changes the render key. Only RecipeScore can
            // validate the old rack while rendering the new one.
            score
                .stage(&host, &edited, &work.new_slot)
                .map_err(|e| e.to_string())?
        }
    };
    let (media_id, clip) = {
        let track = next
            .track(work.owner)
            .ok_or("Forge conversion lost its track")?;
        let [wrapper] = track.clips() else {
            return Err("Forge conversion did not produce exactly one print".into());
        };
        (wrapper.media(), wrapper.id())
    };
    let media = (**next
        .media()
        .get(&media_id)
        .ok_or("Forge conversion lost its media reference")?)
    .clone();
    let path =
        match resolve_verified_media(&media, Some(&work.source)).map_err(|e| e.to_string())? {
            MediaLocation::Relative(path) | MediaLocation::Absolute(path) => path,
            MediaLocation::Missing => return Err("Forge print file is missing".into()),
        };
    let output = VerifiedSnapshot::capture(&path, &media, PRINT_LIMIT)
        .and_then(|snapshot| {
            snapshot.import(ImportOptions {
                media_id: Some(media_id),
                engine_rate: Some(work.rate),
                cache: None,
                peaks: None,
            })
        })
        .map_err(|e| format!("Decode Forge print: {e}"))?;
    Ok(PreparedForge {
        receipt,
        doc: next,
        media,
        clip,
        output,
    })
}

impl DocumentController {
    /// Start a conversion or verified reprint. The document is intentionally
    /// left untouched until completion; concurrent edits make the result stale
    /// and cause the generated print to be discarded instead.
    /// An unchanged draft returns Ok with `forge_edit_active()` false.
    pub fn start_forge_edit(&mut self, track: TrackId, edit: ForgeEdit) -> Result<()> {
        ensure!(
            self.forge_job.is_none(),
            "Another Forge print is still rendering"
        );
        ensure!(!self.history.in_gesture(), "Finish the current edit first");
        self.audio.ensure_ready()?;
        let source_track = self
            .project()
            .track(track)
            .context("Select a Forge track first")?;
        rizz_engine::freeze::ensure_editable(source_track).map_err(anyhow::Error::msg)?;
        let current = read_forge_slot(source_track).map_err(anyhow::Error::msg)?;
        let mut edited = (**self.project()).clone();
        let mut conversion = false;
        let mut patch = None;
        let (old_slot, new_slot, label) = match edit {
            ForgeEdit::ApplyDraft(request) => {
                let slot = current.context("Track has no Forge instrument")?;
                ensure!(
                    request.target.track == track
                        && request.target.slot == slot.id
                        && request.target.revision == self.document_revision(),
                    "The project changed. Reopen Forge to edit this track."
                );
                ensure!(slot.enabled, "Enable Forge before editing its patch");
                ensure!(!slot.opaque, "Unverified Forge sources cannot be reprinted");
                let previous = (!request.replace).then_some(slot.patch_json.as_str());
                let patch_json = rizzdaw_cli::forge_edit::patch(previous, &request.body)
                    .map_err(anyhow::Error::msg)?;
                // Stage only the local insert change. Even a factory selection
                // in the deep editor preserves the current rack and mappings.
                if let Some(grit) = request.grit
                    && let Some(updated) = rizzdaw_cli::forge_edit::shaper_grit(source_track, grit)
                        .map_err(anyhow::Error::msg)?
                    && updated.devices() != source_track.devices()
                {
                    edited = replace_track(&edited, track, updated)?;
                } else if patch_json == slot.patch_json {
                    return Ok(());
                }
                let mut new_slot = slot.slot();
                new_slot.patch_json = patch_json;
                patch = Some((request.body, request.replace));
                (Some(slot.slot()), new_slot, "Apply Forge draft".to_owned())
            }
            ForgeEdit::ApplyPreset { preset } => {
                ensure!(
                    rizz_dsp::forge::presets::find(&preset).is_some(),
                    "Unknown Forge preset"
                );
                if let Some(slot) = current {
                    ensure!(slot.enabled, "Enable Forge before applying a preset");
                    ensure!(!slot.opaque, "Unverified Forge sources cannot be reprinted");
                    let patch_json = rizzdaw_cli::forge_edit::patch(
                        Some(&slot.patch_json),
                        &json!({"preset":preset}),
                    )
                    .map_err(anyhow::Error::msg)?;
                    let patch: Value =
                        serde_json::from_str(&patch_json).context("Invalid Forge factory patch")?;
                    edited = set_macro_values(&edited, track, initial_macro_values(&patch))?;
                    let mut new_slot = slot.slot();
                    new_slot.patch_json = patch_json;
                    (
                        Some(slot.slot()),
                        new_slot,
                        format!("Apply Forge preset {preset}"),
                    )
                } else {
                    conversion = true;
                    let patch_json =
                        rizzdaw_cli::forge_edit::patch(None, &json!({"preset":preset}))
                            .map_err(anyhow::Error::msg)?;
                    let patch: Value =
                        serde_json::from_str(&patch_json).context("Invalid Forge factory patch")?;
                    edited = install_default_rack(&edited, track, initial_macro_values(&patch))?;
                    (
                        None,
                        NativeInstrumentSlot {
                            id: DeviceId::new(),
                            enabled: true,
                            patch_json,
                        },
                        format!("Apply Forge preset {preset}"),
                    )
                }
            }
            ForgeEdit::SetPatchValue { key, value } => {
                let slot = current.context("Track has no Forge instrument")?;
                ensure!(slot.enabled, "Enable Forge before editing its patch");
                ensure!(!slot.opaque, "Unverified Forge sources cannot be reprinted");
                ensure!((0.0..=1.0).contains(&value), "Forge control must be 0–1");
                let body = json!({"set":{key.clone():value}});
                let patch_json = rizzdaw_cli::forge_edit::patch(Some(&slot.patch_json), &body)
                    .map_err(anyhow::Error::msg)?;
                patch = Some((body, false));
                if patch_json == slot.patch_json {
                    return self.audio.ensure_ready();
                }
                let mut new_slot = slot.slot();
                new_slot.patch_json = patch_json;
                (Some(slot.slot()), new_slot, format!("Adjust Forge {key}"))
            }
            ForgeEdit::SetMacro { index, value } => {
                let slot = current.context("Track has no Forge instrument")?;
                ensure!(slot.enabled, "Enable Forge before editing macros");
                ensure!(!slot.opaque, "Unverified Forge sources cannot be reprinted");
                edited = set_macro(&edited, track, index, value)?;
                if edited == **self.project() {
                    return self.audio.ensure_ready();
                }
                (
                    Some(slot.slot()),
                    slot.slot(),
                    format!("Adjust Forge macro {}", index + 1),
                )
            }
            ForgeEdit::EditMacroLane { index, old, new } => {
                let slot = current.context("Track has no Forge instrument")?;
                ensure!(slot.enabled, "Enable Forge before editing macros");
                ensure!(!slot.opaque, "Unverified Forge sources cannot be reprinted");
                let Some(next) = self.macro_lane_edit_document(track, index, old, new)? else {
                    return self.audio.ensure_ready();
                };
                edited = next;
                (
                    Some(slot.slot()),
                    slot.slot(),
                    "Edit rack macro automation".to_owned(),
                )
            }
            ForgeEdit::ReplaceMacroLane { index, points } => {
                let slot = current.context("Track has no Forge instrument")?;
                ensure!(slot.enabled, "Enable Forge before editing macros");
                ensure!(!slot.opaque, "Unverified Forge sources cannot be reprinted");
                let Some(next) = self.macro_lane_replacement_document(track, index, points)? else {
                    return self.audio.ensure_ready();
                };
                edited = next;
                (
                    Some(slot.slot()),
                    slot.slot(),
                    "Edit macro automation range".to_owned(),
                )
            }
        };

        let work = Work {
            source: self.source.clone(),
            original: (**self.project()).clone(),
            edited,
            owner: track,
            old_slot,
            new_slot,
            conversion,
            patch,
            rate: self.audio.map.sample_rate(),
        };
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("rune-forge-print".into())
            .spawn(move || {
                let outcome = render_forge(work);
                let _ = tx.send(outcome);
            })
            .context("starting Forge print worker")?;
        self.forge_job = Some(ForgeJob {
            rx,
            original: self.project().clone(),
            source: self.source.clone(),
            revision: self.document_revision(),
            track,
            label,
        });
        Ok(())
    }

    pub fn forge_edit_active(&self) -> bool {
        self.forge_job.is_some()
    }

    pub fn cancel_forge_edit(&mut self) {
        self.forge_job = None;
    }

    pub fn poll_forge_edit(&mut self) -> ForgeEditPoll {
        enum Outcome {
            Empty,
            Failed(String),
            Ready(Box<PreparedForge>),
        }
        let Some(pending) = &self.forge_job else {
            return ForgeEditPoll::None;
        };
        // A gesture can begin without advancing the revision. Leave the
        // result (including its receipt) queued until it has its own undo.
        if self.history.in_gesture() {
            return ForgeEditPoll::Running;
        }
        let outcome = match pending.rx.try_recv() {
            Ok(Ok(prepared)) => Outcome::Ready(Box::new(prepared)),
            Ok(Err(error)) => Outcome::Failed(error),
            Err(mpsc::TryRecvError::Empty) => Outcome::Empty,
            Err(mpsc::TryRecvError::Disconnected) => {
                Outcome::Failed("Forge print worker stopped".into())
            }
        };
        if matches!(outcome, Outcome::Empty) {
            return ForgeEditPoll::Running;
        }
        let Some(pending) = self.forge_job.take() else {
            return ForgeEditPoll::Finished(Err("Forge print state disappeared".into()));
        };
        let result = match outcome {
            Outcome::Ready(prepared) => self.finish_forge_edit(pending, *prepared),
            Outcome::Failed(error) => Err(error),
            Outcome::Empty => Err("Forge print worker stopped".into()),
        };
        ForgeEditPoll::Finished(result)
    }

    fn finish_forge_edit(
        &mut self,
        pending: ForgeJob,
        prepared: PreparedForge,
    ) -> Result<ForgeEditDone, String> {
        let result = (|| -> Result<ForgeEditDone> {
            ensure!(
                self.document_revision() == pending.revision
                    && Arc::ptr_eq(self.project(), &pending.original)
                    && self.source == pending.source,
                "Project changed while Forge rendered · print discarded"
            );
            let next = Arc::new(prepared.doc);
            let rate = self.audio.map.sample_rate();
            let media = prepared.media;
            project::admission(&next, rate, self.source())?;
            let frames = media.length_frames();
            let engine_frames = if rate == media.native_rate() {
                0
            } else {
                frames
                    .checked_mul(u64::from(rate))
                    .context("Conversion too large")?
                    .div_ceil(u64::from(media.native_rate()))
            };
            let cost = frames
                .checked_add(engine_frames)
                .and_then(|n| n.checked_mul(4 * u64::from(media.channels())))
                .context("Forge print too large")?;
            let remaining = self
                .import_remaining
                .checked_sub(cost)
                .context("Resident audio budget exhausted")?;
            ensure!(
                prepared.receipt.current(),
                "Forge media changed during render · print discarded"
            );
            self.audio
                .cache
                .insert_native(media.id(), prepared.output.native.clone());
            if let Some(resampled) = &prepared.output.resampled {
                self.audio.cache.insert(media.id(), resampled.clone());
            }
            if let Err(error) = self.audio.rebuild(&next) {
                self.audio.cache.evict(media.id());
                return Err(error);
            }
            self.retire_empty_macro_mirror(pending.track, &next);
            self.warnings
                .extend(prepared.output.warnings.iter().map(ToString::to_string));
            self.import_remaining = remaining;
            self.history.push(pending.label.clone(), next);
            prepared.receipt.keep();
            Ok(ForgeEditDone {
                track: pending.track,
                clip: prepared.clip,
                media: media.id(),
                label: pending.label,
                path: prepared.output.path.clone(),
                peaks: prepared.output.peaks.clone(),
            })
        })();
        result.map_err(|e| format!("{e:#}"))
    }

    /// Toggle the verified source selector. This does not mute the track: a
    /// disabled Forge source intentionally falls back to its compatibility print.
    pub fn set_forge_enabled(&mut self, track: TrackId, enabled: bool) -> Result<()> {
        let current = self
            .project()
            .track(track)
            .context("Select a Forge track")?;
        let view = read_forge_slot(current)
            .map_err(anyhow::Error::msg)?
            .context("Track has no Forge instrument")?;
        if view.enabled == enabled {
            return self.audio.ensure_ready();
        }
        if !view.opaque {
            let mut slot = view.slot();
            slot.enabled = enabled;
            return self.edit(EditCommand::SetNativeInstrument {
                track,
                slot: Some(slot),
            });
        }
        let mut data: Map<String, Value> =
            serde_json::from_str(current.passthrough().as_json().unwrap_or("{}"))?;
        let value = wire_slot(&NativeInstrumentSlot {
            id: view.id,
            enabled,
            patch_json: view.patch_json.clone(),
        })
        .map_err(anyhow::Error::msg)?;
        data.insert(FORGE_KEY.into(), value);
        let replacement = pack(current, data);
        let next = Arc::new(replace_track(self.project(), track, replacement)?);
        self.audio.rebuild(&next)?;
        self.history.push(
            if enabled {
                "Enable Forge"
            } else {
                "Disable Forge"
            },
            next,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::ProjectId;
    use std::fs;
    use std::time::Duration;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn folder(label: &str) -> Result<Folder> {
        let path = std::env::temp_dir().join(format!("rune-forge-{label}-{}", ProjectId::new()));
        fs::create_dir(&path)?;
        Ok(Folder(path))
    }

    fn midi_file(dir: &Path) -> Result<PathBuf> {
        let path = dir.join("phrase.mid");
        // Type 1, 480 PPQ, two bars including silence, one C4 quarter note.
        let raw = b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0";
        fs::write(&path, raw)?;
        Ok(path)
    }

    fn finish(ctl: &mut DocumentController) -> Result<ForgeEditDone> {
        for _ in 0..2_000 {
            match ctl.poll_forge_edit() {
                ForgeEditPoll::Finished(result) => return result.map_err(anyhow::Error::msg),
                ForgeEditPoll::Running => std::thread::sleep(Duration::from_millis(2)),
                ForgeEditPoll::None => anyhow::bail!("Forge job disappeared"),
            }
        }
        anyhow::bail!("Forge job did not finish")
    }

    // Requeue the actual completed worker result so polling, cancellation and
    // file replacement below never depend on racing the render thread.
    fn ready(ctl: &mut DocumentController) -> Result<(PathBuf, MediaId)> {
        let job = ctl.forge_job.as_mut().context("Missing Forge job")?;
        let prepared = job
            .rx
            .recv_timeout(Duration::from_secs(30))?
            .map_err(anyhow::Error::msg)?;
        let result = (prepared.output.path.clone(), prepared.media.id());
        let (tx, rx) = mpsc::channel();
        job.rx = rx;
        tx.send(Ok(prepared))
            .map_err(|_| anyhow::anyhow!("Cannot queue Forge result"))?;
        Ok(result)
    }

    fn draft_fixture(
        dir: &Path,
    ) -> Result<(DocumentController, ForgeEditDone, rizz_vm::forge::Request)> {
        use rizz_vm::forge::{Draft, Mapping, Target};

        let source = DocumentController::create(&dir.join("Song.rizz"))?;
        let mut ctl = DocumentController::open(source, true)?;
        let track = ctl.project().tracks()[0].id();
        ctl.import_midi(track, &midi_file(dir)?)?;
        ctl.start_forge_edit(
            track,
            ForgeEdit::ApplyPreset {
                preset: rizz_dsp::forge::presets::ALL[0].name.into(),
            },
        )?;
        let print = finish(&mut ctl)?;
        ctl.insert_builtin(
            rizz_core::edit::DeviceTarget::Track(track),
            0,
            rizz_core::BuiltinKind::Shaper,
        )?;
        let slot = ctl
            .project()
            .track(track)
            .unwrap()
            .native_instrument()
            .unwrap();
        let target = Target {
            track,
            slot: slot.id,
            revision: ctl.document_revision(),
        };
        let mut draft = Draft::new(target, serde_json::from_str(&slot.patch_json)?)
            .map_err(anyhow::Error::msg)?;
        draft
            .set("filter1.resonance", json!(0.375))
            .map_err(anyhow::Error::msg)?;
        draft
            .performance(
                &Mapping {
                    label: "Grit".into(),
                    key: "filter1.drive".into(),
                },
                9.,
            )
            .map_err(anyhow::Error::msg)?;
        Ok((ctl, print, draft.request().unwrap()))
    }

    #[test]
    fn completed_draft_waits_for_an_independent_undo_entry() -> Result<()> {
        let dir = folder("draft-gesture")?;
        let (mut ctl, original, request) = draft_fixture(&dir.0)?;
        let before = ctl.project().clone();
        let depth = ctl.history.undo_len();
        ctl.start_forge_edit(original.track, ForgeEdit::ApplyDraft(request))?;
        let (path, media) = ready(&mut ctl)?;
        ctl.begin_gesture("Unrelated control");
        assert!(matches!(ctl.poll_forge_edit(), ForgeEditPoll::Running));
        assert!(path.is_file() && ctl.native_audio(media).is_none());
        assert!(Arc::ptr_eq(&before, ctl.project()));
        ctl.end_gesture();
        assert_eq!(finish(&mut ctl)?.media, media);
        assert_eq!(ctl.history.undo_len(), depth + 1);
        assert_eq!(ctl.history.undo_label(), Some("Apply Forge draft"));
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(path.is_file(), "redo still owns the accepted print");
        Ok(())
    }

    #[test]
    fn replacing_macro_lane_range_reprints_verifies_undo_and_reopen() -> Result<()> {
        let dir = folder("macro-range")?;
        let (mut ctl, original, _) = draft_fixture(&dir.0)?;
        let track = original.track;
        let before = ctl.project().clone();
        let depth = ctl.history.undo_len();
        let points = vec![
            rizz_engine::automation::Point {
                tick: 0,
                value: 0.2,
                shape: rizz_engine::automation::Shape::Linear,
            },
            rizz_engine::automation::Point {
                tick: 480,
                value: 0.7,
                shape: rizz_engine::automation::Shape::Curved,
            },
        ];
        ctl.start_forge_edit(
            track,
            ForgeEdit::ReplaceMacroLane {
                index: 1,
                points: points.clone(),
            },
        )?;
        assert!(ctl.forge_edit_active());
        assert!(Arc::ptr_eq(&before, ctl.project()));
        let done = finish(&mut ctl)?;
        assert_eq!(done.label, "Edit macro automation range");
        assert_eq!(ctl.history.undo_len(), depth + 1);
        assert_eq!(ctl.rack_macro_lane(track, 1)?.points, points);
        let copy = ctl.save_copy()?;
        let reopened = DocumentController::open(copy, true)?;
        assert_eq!(reopened.rack_macro_lane(track, 1)?.points, points);
        assert!(ctl.undo()?);
        assert!(ctl.rack_macro_lane(track, 1)?.points.is_empty());
        assert!(ctl.redo()?);
        assert_eq!(ctl.rack_macro_lane(track, 1)?.points, points);
        Ok(())
    }

    #[test]
    fn cancelling_completed_draft_reclaims_only_the_new_print() -> Result<()> {
        let dir = folder("draft-cancel")?;
        let (mut ctl, original, request) = draft_fixture(&dir.0)?;
        let before = ctl.project().clone();
        let revision = ctl.document_revision();
        ctl.start_forge_edit(original.track, ForgeEdit::ApplyDraft(request))?;
        let (path, media) = ready(&mut ctl)?;
        assert!(path.is_file());
        ctl.cancel_forge_edit();
        assert!(!path.exists());
        assert!(original.path.is_file());
        assert!(ctl.native_audio(media).is_none());
        assert_eq!(ctl.document_revision(), revision);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rack_reprint_never_deletes_a_substituted_file_on_cancellation() -> Result<()> {
        let dir = folder("rack-cancel")?;
        let (mut ctl, original, _) = draft_fixture(&dir.0)?;
        let before = ctl.project().clone();
        let track = original.track;
        let rack = forge_rack(before.track(track).unwrap())
            .map_err(anyhow::Error::msg)?
            .context("missing rack")?;
        let value = if rack.macros[0] < 0.5 { 0.75 } else { 0.25 };
        ctl.start_forge_edit(track, ForgeEdit::SetMacro { index: 0, value })?;
        let (path, media) = ready(&mut ctl)?;
        let displaced = dir.0.join("displaced.wav");
        fs::rename(&path, &displaced)?;
        fs::write(&path, b"replacement owned by someone else")?;
        ctl.cancel_forge_edit();
        assert_eq!(fs::read(&path)?, b"replacement owned by someone else");
        assert!(original.path.is_file() && displaced.is_file());
        assert!(ctl.native_audio(media).is_none());
        assert!(Arc::ptr_eq(&before, ctl.project()));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn completed_draft_rejects_same_bytes_on_a_replaced_inode() -> Result<()> {
        for replace_input in [false, true] {
            let dir = folder("draft-substitution")?;
            let (mut ctl, original, request) = draft_fixture(&dir.0)?;
            let before = ctl.project().clone();
            let revision = ctl.document_revision();
            let remaining = ctl.import_remaining;
            ctl.start_forge_edit(original.track, ForgeEdit::ApplyDraft(request))?;
            let (path, media) = ready(&mut ctl)?;
            let target = if replace_input { &original.path } else { &path };
            // Admission checks content, so only the pending receipt can catch
            // this identical copy replacing the verified input or output.
            let copy = dir.0.join("replacement.wav");
            fs::copy(target, &copy)?;
            fs::rename(&copy, target)?;
            let error = finish(&mut ctl).unwrap_err();
            assert!(error.to_string().contains("Forge media changed"), "{error}");
            assert!(target.is_file(), "never remove the replacement");
            assert_eq!(path.exists(), !replace_input);
            assert!(ctl.native_audio(media).is_none());
            assert_eq!(ctl.import_remaining, remaining);
            assert_eq!(ctl.document_revision(), revision);
            assert!(Arc::ptr_eq(&before, ctl.project()));
        }
        Ok(())
    }

    #[test]
    fn draft_applies_patch_and_grit_in_one_verified_undo_step() -> Result<()> {
        let dir = folder("draft")?;
        let (mut ctl, original, mut request) = draft_fixture(&dir.0)?;
        let owner = original.track;
        let before = ctl.project().clone();
        let old = before.track(owner).unwrap();
        let rack = forge_rack(old).map_err(anyhow::Error::msg)?.unwrap();
        let insert = old.devices()[0].id();
        assert_ne!(old.devices()[0].params().get("drive_db"), Some(18.));
        ctl.start_forge_edit(owner, ForgeEdit::ApplyDraft(request.clone()))?;
        assert!(ctl.forge_edit_active());
        assert!(Arc::ptr_eq(ctl.project(), &before));
        let result = finish(&mut ctl)?;
        assert_eq!(result.clip, original.clip);
        assert_ne!(result.media, original.media);
        assert!(result.path.is_file() && original.path.is_file());
        assert!(ctl.native_audio(result.media).is_some());
        let after = ctl.project().clone();
        let track = after.track(owner).unwrap();
        let slot = track.native_instrument().unwrap();
        assert_eq!(slot.id, request.target.slot);
        assert!(slot.enabled);
        assert_eq!(track.clips()[0].media(), result.media);
        assert_eq!(
            patch_control(&slot.patch_json, "filter1.resonance"),
            Some(0.375)
        );
        assert_eq!(patch_control(&slot.patch_json, "filter1.drive"), Some(0.25));
        assert_eq!(track.devices()[0].id(), insert);
        assert_eq!(track.devices()[0].params().get("drive_db"), Some(18.));
        assert_eq!(forge_rack(track).map_err(anyhow::Error::msg)?, Some(rack));

        // An exact replay with a fresh binding is an explicit no-op.
        request.target.revision = ctl.document_revision();
        ctl.start_forge_edit(owner, ForgeEdit::ApplyDraft(request.clone()))?;
        assert!(!ctl.forge_edit_active());
        assert_eq!(ctl.document_revision(), request.target.revision);
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(ctl.project(), &before));
        assert!(ctl.redo()?);
        assert!(Arc::ptr_eq(ctl.project(), &after));
        // Same document pointer after redo, but the editor lease is stale.
        assert!(
            ctl.start_forge_edit(owner, ForgeEdit::ApplyDraft(request))
                .is_err()
        );
        assert!(!ctl.forge_edit_active());
        Ok(())
    }

    #[test]
    fn draft_rejects_wrong_binding_invalid_edits_and_missing_backing() -> Result<()> {
        let dir = folder("draft-refusal")?;
        let (mut ctl, print, mut request) = draft_fixture(&dir.0)?;
        let owner = print.track;
        let before = ctl.project().clone();
        let mut wrong_owner = request.clone();
        wrong_owner.target.track = TrackId::new();
        let mut wrong_slot = request.clone();
        wrong_slot.target.slot = DeviceId::new();
        let mut bad_patch = request.clone();
        bad_patch.body["set"]["filter1.drive"] = json!(1.5);
        let mut bad_grit = request.clone();
        bad_grit.grit = Some(f64::NAN);
        for bad in [wrong_owner, wrong_slot, bad_patch, bad_grit] {
            assert!(
                ctl.start_forge_edit(owner, ForgeEdit::ApplyDraft(bad))
                    .is_err()
            );
            assert!(!ctl.forge_edit_active());
            assert!(Arc::ptr_eq(&before, ctl.project()));
        }
        ctl.set_forge_enabled(owner, false)?;
        request.target.revision = ctl.document_revision();
        assert!(
            ctl.start_forge_edit(owner, ForgeEdit::ApplyDraft(request.clone()))
                .is_err()
        );
        assert!(!ctl.forge_edit_active());
        assert!(ctl.undo()?);
        request.target.revision = ctl.document_revision();
        fs::remove_file(print.path)?;
        ctl.start_forge_edit(owner, ForgeEdit::ApplyDraft(request))?;
        let error = finish(&mut ctl).unwrap_err();
        assert!(error.to_string().contains("Verify Forge source"), "{error}");
        assert!(Arc::ptr_eq(&before, ctl.project()));
        Ok(())
    }

    #[test]
    fn stale_forge_completion_is_rejected_and_print_is_deleted() -> Result<()> {
        let dir = folder("stale")?;
        let source = DocumentController::create(&dir.0.join("Song.rizz"))?;
        let mut ctl = DocumentController::open(source, true)?;
        let track_id = ctl.project().tracks()[0].id();
        let midi = midi_file(&dir.0)?;
        ctl.import_midi(track_id, &midi)?;

        ctl.start_forge_edit(
            track_id,
            ForgeEdit::ApplyPreset {
                preset: rizz_dsp::forge::presets::ALL[0].name.into(),
            },
        )?;
        ctl.set_pan(track_id, 0.25)?;
        let outcome = loop {
            match ctl.poll_forge_edit() {
                ForgeEditPoll::Finished(result) => break result,
                ForgeEditPoll::Running => std::thread::sleep(Duration::from_millis(2)),
                ForgeEditPoll::None => anyhow::bail!("Forge job disappeared"),
            }
        };
        let error = outcome.expect_err("a concurrent edit must reject the rendered print");
        assert!(
            error.contains("Project changed while Forge rendered"),
            "unexpected error: {error}"
        );
        assert!(
            ctl.project()
                .track(track_id)
                .unwrap()
                .native_instrument()
                .is_none()
        );
        assert!(
            !fs::read_dir(&dir.0)?
                .filter_map(std::result::Result::ok)
                .any(|entry| entry.file_name().to_string_lossy().starts_with("forge-")),
            "stale render output is removed"
        );
        Ok(())
    }

    #[test]
    fn preset_conversion_macro_patch_enabled_and_undo_are_one_entry_each() -> Result<()> {
        let dir = folder("edit")?;
        let source = DocumentController::create(&dir.0.join("Song.rizz"))?;
        let mut ctl = DocumentController::open(source, true)?;
        let track_id = ctl.project().tracks()[0].id();
        let midi = midi_file(&dir.0)?;
        ctl.import_midi(track_id, &midi)?;

        let preset = rizz_dsp::forge::presets::ALL[0].name;
        ctl.start_forge_edit(
            track_id,
            ForgeEdit::ApplyPreset {
                preset: preset.into(),
            },
        )?;
        let converted = finish(&mut ctl)?;
        assert_eq!(converted.track, track_id);
        assert!(converted.path.exists());
        let track = ctl.project().track(track_id).unwrap();
        assert!(track.native_instrument().is_some());
        assert_eq!(track.clips().len(), 1);
        assert_eq!(
            patch_preset(&track.native_instrument().unwrap().patch_json).as_deref(),
            Some(preset)
        );
        let initial_rack = forge_rack(track).map_err(anyhow::Error::msg)?.unwrap();
        assert!(initial_rack.macros[0] > 0.0);
        assert!(
            (initial_rack.macros[4] - 0.45).abs() < 0.001,
            "factory osc1.level 0.45 initializes its macro rather than jumping to zero: {:?}",
            initial_rack.macros
        );

        let second = rizz_dsp::forge::presets::ALL[1].name;
        ctl.start_forge_edit(
            track_id,
            ForgeEdit::ApplyPreset {
                preset: second.into(),
            },
        )?;
        finish(&mut ctl)?;
        let second_track = ctl.project().track(track_id).unwrap();
        assert_eq!(
            patch_preset(&second_track.native_instrument().unwrap().patch_json).as_deref(),
            Some(second)
        );
        let second_rack = forge_rack(second_track)
            .map_err(anyhow::Error::msg)?
            .unwrap();
        assert_ne!(
            second_rack.macros[0], initial_rack.macros[0],
            "applying another factory preset reinitializes macro-controlled patch values"
        );

        ctl.start_forge_edit(
            track_id,
            ForgeEdit::SetMacro {
                index: 0,
                value: 0.75,
            },
        )?;
        finish(&mut ctl)?;
        let rack = forge_rack(ctl.project().track(track_id).unwrap())
            .map_err(anyhow::Error::msg)?
            .unwrap();
        assert_eq!(rack.macros[0], 0.75);
        assert!(rack.mapped[0]);

        ctl.start_forge_edit(
            track_id,
            ForgeEdit::SetPatchValue {
                key: "filter1.cutoff".into(),
                value: 0.25,
            },
        )?;
        finish(&mut ctl)?;
        let slot = ctl
            .project()
            .track(track_id)
            .unwrap()
            .native_instrument()
            .unwrap()
            .clone();
        assert_eq!(
            patch_control(&slot.patch_json, "filter1.cutoff"),
            Some(0.25)
        );

        ctl.set_forge_enabled(track_id, false)?;
        assert!(
            !ctl.project()
                .track(track_id)
                .unwrap()
                .native_instrument()
                .unwrap()
                .enabled
        );
        assert!(ctl.undo()?);
        assert!(
            ctl.project()
                .track(track_id)
                .unwrap()
                .native_instrument()
                .unwrap()
                .enabled
        );
        assert!(ctl.undo()?);
        assert_ne!(
            patch_control(
                &ctl.project()
                    .track(track_id)
                    .unwrap()
                    .native_instrument()
                    .unwrap()
                    .patch_json,
                "filter1.cutoff"
            ),
            Some(0.25)
        );
        assert!(ctl.redo()?);
        assert_eq!(
            patch_control(
                &ctl.project()
                    .track(track_id)
                    .unwrap()
                    .native_instrument()
                    .unwrap()
                    .patch_json,
                "filter1.cutoff"
            ),
            Some(0.25)
        );

        let saved = ctl.save_as_verified(&dir.0.join("Saved.rizz"))?;
        assert!(saved.is_some());
        let reopened = DocumentController::open(dir.0.join("Saved.rizz"), true)?;
        assert!(
            reopened
                .project()
                .track(track_id)
                .unwrap()
                .native_instrument()
                .is_some()
        );
        Ok(())
    }
}
