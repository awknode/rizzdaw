//! Control-side lowering only. One portable track recipe becomes parallel
//! native source tracks feeding the existing strip in a temporary document.
//! Neither the session nor the callback owns a second graph or DSP runtime.
use crate::{
    CompileIssue, CompileIssueKind, CompileReport, EngineConfig, MediaProvider, PluginProvider,
    ProcessorFactory, RenderPlan,
    inspire::Tone,
    mix::{Patch, Point, Role},
    plan,
    synth::SynthBudget,
};
use rizz_core::{
    BuiltinKind, Clip, ClipId, ConstantTempoMap, Db, DeviceId, DeviceKind, DeviceSlot, Document,
    ParamValues, Passthrough, Track, TrackId, params::ParamDesc,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{borrow::Cow, collections::BTreeMap, sync::Arc};

const PATTERN: &str = "org.rizzdaw.pattern";

/// A target owns its mapping, so reordering chains or processors cannot
/// redirect one. A reversed pair gives an inverse response.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RackControl {
    pub value: f32,
    pub mapping: Option<(u8, f32, f32)>,
}

impl RackControl {
    pub fn resolve(&self, desc: &ParamDesc, macros: &[f32; 8]) -> f32 {
        let Some((index, a, b)) = self.mapping else {
            return self.value;
        };
        let Some(&x) = macros.get(index as usize) else {
            return self.value;
        };
        if x == 0. {
            return a;
        }
        if x == 1. {
            return b;
        }
        let start = desc.normalize(a);
        desc.denormalize(start + (desc.normalize(b) - start) * x)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RackStage {
    pub kind: BuiltinKind,
    pub enabled: bool,
    pub params: BTreeMap<String, RackControl>,
}

impl RackStage {
    pub fn descriptors(&self) -> impl Iterator<Item = &'static ParamDesc> {
        rizz_dsp::builtin_params(self.kind)
            .iter()
            .filter(|d| d.key != "bpm")
    }

    fn slot(&self, id: DeviceId, macros: &[f32; 8]) -> DeviceSlot {
        let mut values = ParamValues::new();
        for d in self.descriptors() {
            if let Some(c) = self.params.get(d.key) {
                values = values.with(d.key, c.resolve(d, macros));
            }
        }
        DeviceSlot::new(id, DeviceKind::Builtin(self.kind))
            .with_enabled(self.enabled)
            .with_params(values)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RackChain {
    pub name: String,
    pub mute: bool,
    pub gain_db: f32,
    pub pan: f32,
    pub tone: Tone,
    pub keys: [u8; 2],
    pub velocities: [u8; 2],
    pub transpose: i8,
    /// Triangle pan motion in signed stereo balance units, synced to beats.
    pub swing: f32,
    pub beats: u8,
    pub stages: Vec<RackStage>,
}

/// Portable native rack. No paths, instance IDs, plugin states or media.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MusicRack {
    pub version: u8,
    pub name: String,
    pub bypass: bool,
    pub instrument: bool,
    pub labels: [String; 8],
    pub macros: [f32; 8],
    pub chains: Vec<RackChain>,
}

impl MusicRack {
    pub const KEY: &str = "org.rizzdaw.music-rack";
    pub const LIMIT: usize = 128 * 1024;

    pub fn validate(&self) -> Result<(), String> {
        let label = |s: &String| s.chars().count() <= 48 && !s.chars().any(char::is_control);
        if self.version != 1
            || !label(&self.name)
            || !self.labels.iter().all(label)
            || !self.macros.iter().all(|x| (0.0..=1.).contains(x))
            || !(1..=4).contains(&self.chains.len())
        {
            return Err("Expected a v1 rack with eight macros and 1–4 chains".into());
        }
        for chain in &self.chains {
            if !label(&chain.name)
                || !(-60.0..=6.).contains(&chain.gain_db)
                || !(-1.0..=1.).contains(&chain.pan)
                || !(-1.0..=1.).contains(&chain.swing)
                || !(1..=16).contains(&chain.beats)
                || chain.transpose.unsigned_abs() > 24
                || chain.keys[0] > chain.keys[1]
                || chain.keys[1] > 127
                || chain.velocities[0] == 0
                || chain.velocities[0] > chain.velocities[1]
                || chain.velocities[1] > 127
                || chain.stages.len() > 8
            {
                return Err("Invalid rack zone, level or chain length".into());
            }
            for stage in &chain.stages {
                // The wire enum includes reserved CR-016 kinds. An empty
                // params object must not bypass processor admission.
                if rizz_dsp::builtin_params(stage.kind).is_empty() {
                    return Err(format!("Unavailable rack effect: {}", stage.kind.label()));
                }
                for (key, c) in &stage.params {
                    let d = stage
                        .descriptors()
                        .find(|d| d.key == key)
                        .ok_or("Unsupported rack parameter")?;
                    if d.clamp(c.value) != c.value
                        || c.mapping
                            .is_some_and(|(i, a, b)| i >= 8 || d.clamp(a) != a || d.clamp(b) != b)
                    {
                        return Err(format!(
                            "Invalid rack mapping: {} · {key}",
                            stage.kind.label()
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn read(track: &Track) -> Result<Option<Self>, String> {
        let Some(text) = track.passthrough().as_json() else {
            return Ok(None);
        };
        let mut fields: serde_json::Map<String, Value> =
            serde_json::from_str(text).map_err(|e| e.to_string())?;
        let Some(raw) = fields.remove(Self::KEY) else {
            return Ok(None);
        };
        if raw.to_string().len() > Self::LIMIT {
            return Err("Rack exceeds 128 KiB".into());
        }
        let rack: Self =
            serde_json::from_value(raw).map_err(|e| format!("Unsupported rack: {e}"))?;
        rack.validate()?;
        Ok(Some(rack))
    }

    pub fn check_track(&self, track: &Track) -> Result<(), String> {
        if !self.bypass {
            crate::freeze::ensure_editable(track)?;
            if Patch::read(track)?.role != Role::Track
                || track
                    .devices()
                    .iter()
                    .any(|d| matches!(d.kind(), DeviceKind::Clap { .. }))
            {
                return Err("Use a regular track with native devices for Rizz Rack".into());
            }
        }
        Ok(())
    }
}

impl RackChain {
    fn layer(&self, clip: &Clip) -> Option<Passthrough> {
        let mut fields: Value = serde_json::from_str(clip.passthrough().as_json()?).ok()?;
        let midi = &mut fields[PATTERN]["midi"];
        midi["tone"] = serde_json::to_value(self.tone).ok()?;
        midi["notes"].as_array_mut()?.retain_mut(|note| {
            let key = note["key"].as_u64().unwrap_or(128) as u8;
            let velocity = note["velocity"].as_u64().unwrap_or(0) as u8;
            let pitch = i16::from(key) + i16::from(self.transpose);
            if !(self.keys[0]..=self.keys[1]).contains(&key)
                || !(self.velocities[0]..=self.velocities[1]).contains(&velocity)
                || !(0..=127).contains(&pitch)
            {
                return false;
            }
            note["key"] = pitch.into();
            true
        });
        // Never let large unrelated extensions force the original backing WAV
        // into a split layer. Only the temporary copy needs the pattern.
        let recipe = serde_json::json!({(PATTERN): fields[PATTERN]});
        Some(Passthrough::from_json(recipe.to_string()))
    }

    fn motion(&self) -> Vec<Point> {
        if self.swing == 0. {
            return vec![];
        }
        let half = rizz_core::PPQ * i64::from(self.beats) / 2;
        (0..1024)
            .map(|i| Point {
                tick: i * half,
                value: if i % 2 == 0 { -self.swing } else { self.swing },
            })
            .collect()
    }
}

// Plan-only identities. Disjoint lanes within an owner, stable across macro
// edits. Core validates collisions with document IDs before checkout.
fn virtual_id(owner: u128, lane: usize, slot: usize) -> u128 {
    owner.wrapping_mul(0x9e37_79b9_7f4a_7c15_d1b5_4a32_d192_ed03)
        ^ 0x7293_ab13_9071_d057_ac6e_2df1_a000_0000
        ^ ((lane as u128) << 16)
        ^ slot as u128
}

impl RenderPlan {
    /// Control-side meter binding for the original document used to compile
    /// this plan. Include bypassed stages so their readers can follow a carried
    /// processor, but report them and muted lanes as inactive.
    pub fn rack_stage_devices<'a>(
        &'a self,
        doc: &'a Document,
        owner: TrackId,
    ) -> impl Iterator<Item = (DeviceId, BuiltinKind, bool)> + 'a {
        let group = self.find_track(owner).filter(|&i| self.tracks[i].is_bus);
        group
            .into_iter()
            .flat_map(move |i| {
                // A generated ID alone is not provenance. Require an actual
                // predecessor of this group absent from the unexpanded document.
                self.nodes()[i].deps.iter().filter_map(move |&j| {
                    let lane = self.tracks.get(j)?;
                    let id = owner.as_uuid().as_u128();
                    ((0..4).any(|n| lane.id == TrackId::from_u128(virtual_id(id, n, 0)))
                        && doc.track(lane.id).is_none())
                    .then_some(lane)
                })
            })
            .flat_map(|lane| {
                lane.devices.iter().filter_map(move |d| match &d.sig {
                    plan::DeviceSig::Builtin(kind) if d.has_instance => {
                        Some((d.id, *kind, lane.audible && d.enabled))
                    }
                    _ => None,
                })
            })
    }
}

/// Compiler-only provenance. Never infer an owner from a track name, saved
/// extension or a document ID that happens to match a generated lane ID.
pub(crate) type Layers = BTreeMap<TrackId, (TrackId, RackChain)>;

fn expand<'a>(
    doc: &'a Document,
    config: EngineConfig,
    layers_by_id: &mut Layers,
) -> Result<Cow<'a, Document>, String> {
    let mut tracks = Vec::new();
    let mut slots = 0;
    let mut copies = 0;
    let mut layers = 0;
    for (index, track) in doc.tracks().iter().enumerate() {
        // Unknown versions remain opaque, playing the original track.
        let Ok(Some(rack)) = MusicRack::read(track) else {
            continue;
        };
        if rack.bypass || rack.check_track(track).is_err() {
            continue;
        }
        let map =
            ConstantTempoMap::new(doc.tempo(), config.sample_rate).map_err(|e| e.to_string())?;
        let (sources, dry): (Vec<_>, Vec<_>) = track.clips().iter().cloned().partition(|c| {
            !rack.instrument
                || SynthBudget::parse(c, &map, 0, &Default::default()).is_ok_and(|p| p.is_some())
        });
        if sources.is_empty() {
            continue;
        }
        if tracks.is_empty() {
            // Validate the unexpanded identities and routes too: a temporary
            // group must never make an illegal send or duplicate clip valid.
            if let Some(issue) = rizz_core::validate(doc)
                .iter()
                .find(|issue| issue.severity == rizz_core::validate::Severity::Error)
            {
                return Err(issue.to_string());
            }
            crate::mix::validate_graph(doc)?;
            tracks = doc.tracks().to_vec();
        }
        let owner = track.id().as_uuid().as_u128();
        let mut output = Patch::read(track)?;
        output.role = Role::Group;
        tracks[index] = Arc::new(output.apply(track)?.with_clips(vec![]));
        // Ordinary audio on a synth track needs the normal track pan law too.
        if !dry.is_empty() {
            let passthrough = Track::new(
                TrackId::from_u128(virtual_id(owner, 4, 0)),
                "Audio",
                track.color(),
            )
            .with_clips(dry);
            let route = Patch {
                output: Some(track.id()),
                ..Default::default()
            };
            tracks.push(Arc::new(route.apply(&passthrough)?));
            layers += 1;
        }
        let midi = crate::midi_fx::Chain::read(track)?;
        for (i, chain) in rack.chains.iter().enumerate() {
            slots += chain.stages.len();
            copies += sources.len();
            layers += 1;
            if layers > 64 || slots > 128 || copies > 16384 {
                return Err(
                    "Reduce rack size: 64 chains, 128 FX and 16384 layer clips per plan".into(),
                );
            }
            let patch = Patch {
                output: Some(track.id()),
                pan: chain.motion(),
                ..Default::default()
            };
            let devices = chain
                .stages
                .iter()
                .enumerate()
                .map(|(j, stage)| {
                    let id = DeviceId::from_u128(virtual_id(owner, i, j + 1));
                    Arc::new(stage.slot(id, &rack.macros))
                })
                .collect();
            let mut clips = Vec::with_capacity(sources.len());
            for source in &sources {
                let id = ClipId::from_u128(virtual_id(source.id().as_uuid().as_u128(), i, 0));
                let mut clip = (**source).clone().with_id(id);
                if rack.instrument {
                    clip =
                        clip.with_passthrough(chain.layer(source).ok_or("Invalid layer source")?);
                }
                clips.push(Arc::new(clip));
            }
            let lane = Track::new(
                TrackId::from_u128(virtual_id(owner, i, 0)),
                &chain.name,
                track.color(),
            )
            .with_clips(clips)
            .with_devices(devices)
            .with_mute(chain.mute)
            .with_volume_db(Db::new(chain.gain_db).ok_or("Invalid rack gain")?)
            .map_err(|e| e.to_string())?
            .with_pan(chain.pan)
            .map_err(|e| e.to_string())?;
            let lane = match &midi {
                Some(fx) => fx.apply(&lane)?,
                None => lane,
            };
            layers_by_id.insert(lane.id(), (track.id(), chain.clone()));
            tracks.push(Arc::new(patch.apply(&lane)?));
        }
    }
    Ok(if tracks.is_empty() {
        Cow::Borrowed(doc)
    } else {
        Cow::Owned(doc.clone().with_tracks(tracks))
    })
}

fn failure(message: String) -> CompileReport {
    CompileReport {
        errors: vec![CompileIssue {
            kind: CompileIssueKind::Validation,
            message,
        }],
        warnings: vec![],
    }
}

// A layer's old WAV contains *all* the original notes. Never let the ordinary
// over-budget fallback double them or play across a key/velocity split.
fn check_budget(expanded: bool, plan: RenderPlan) -> Result<RenderPlan, CompileReport> {
    if expanded
        && plan
            .report()
            .warnings
            .iter()
            .any(|issue| matches!(issue.kind, CompileIssueKind::SynthBudgetExceeded))
    {
        return Err(failure(
            "Rack project exceeds the native synth budget. Reduce layers or note density.".into(),
        ));
    }
    Ok(plan)
}

/// Compile the arrangement after resolving native track racks. All expansion
/// happens off the audio thread and the original document is never mutated.
pub fn compile(
    doc: &Document,
    media: &dyn MediaProvider,
    processors: &dyn ProcessorFactory,
    plugins: &dyn PluginProvider,
    config: EngineConfig,
) -> Result<RenderPlan, CompileReport> {
    let mut layers = Layers::new();
    let expanded = expand(doc, config, &mut layers).map_err(failure)?;
    let plan = plan::compile(
        (&expanded, doc, &layers),
        media,
        processors,
        plugins,
        config,
    )?;
    check_budget(matches!(expanded, Cow::Owned(_)), plan)
}

/// Recompile with the most recently submitted plan, retaining matching native
/// device state. See [`compile`] for rack processing and validation.
pub fn recompile(
    doc: &Document,
    media: &dyn MediaProvider,
    processors: &dyn ProcessorFactory,
    plugins: &dyn PluginProvider,
    config: EngineConfig,
    previous: &RenderPlan,
) -> Result<RenderPlan, CompileReport> {
    let mut layers = Layers::new();
    let expanded = expand(doc, config, &mut layers).map_err(failure)?;
    let plan = plan::recompile(
        (&expanded, doc, &layers),
        media,
        processors,
        plugins,
        config,
        previous,
    )?;
    check_budget(matches!(expanded, Cow::Owned(_)), plan)
}
