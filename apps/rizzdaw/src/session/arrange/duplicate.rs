//! A track copy shares media, never a device instance or a linked editor group.
use super::{CROSSFADE, Clip, ClipId, DocumentController, Edit, ModelAction, Track, UiModel};
use rizz_core::edit::{DeviceTarget, TrackMix};
use rizz_core::{
    ConstantTempoMap, DeviceId, DeviceKind, Document, Passthrough, PluginInstanceId, TrackId,
};
use rizz_engine::forge_score;
use rizz_engine::mix::{Patch, Role, validate_graph};
use rizz_ui::model::{Selection, linked};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

fn encoded(fields: Map<String, Value>) -> Passthrough {
    let mut data = Value::Object(fields);
    data.sort_all_objects();
    Passthrough::from_json(data.to_string())
}

fn copy_clip(c: &Clip, ids: &HashMap<ClipId, ClipId>) -> Result<Clip, String> {
    let mut copy = c.clone().with_id(ids[&c.id()]);
    let Some(text) = c.passthrough().as_json() else {
        return Ok(copy);
    };
    let mut data: Map<String, Value> = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if let Some(value) = data.get(linked::KEY) {
        if value["version"] != 1
            || value.as_object().is_none_or(|m| m.len() != 2)
            || value["group"]
                .as_str()
                .and_then(|s| s.parse::<ClipId>().ok())
                .is_none()
        {
            return Err("Unknown clip link. Original retained.".into());
        }
        data.remove(linked::KEY);
    }
    if let Some(from) = data.get_mut(CROSSFADE)
        && let Some(id) = from.as_str().and_then(|s| s.parse::<ClipId>().ok())
    {
        if let Some(new) = ids.get(&id) {
            *from = json!(new);
        } else {
            data.remove(CROSSFADE);
        }
    }
    if let Some(pair) = data
        .get_mut("org.rizzdaw.comp.v1")
        .and_then(Value::as_array_mut)
        && pair.len() == 2
        && pair[0] == json!(c.id())
        && let Some(take) = pair[1].as_str().and_then(|s| s.parse::<ClipId>().ok())
        && let Some(new) = ids.get(&take)
    {
        pair[0] = json!(copy.id());
        pair[1] = json!(new);
    }
    copy = copy.with_passthrough(encoded(data));
    Ok(copy)
}

fn devices(
    source: &Track,
    track: TrackId,
    commands: &mut Vec<Edit>,
    native: Option<(DeviceId, DeviceId)>,
) -> Result<Passthrough, String> {
    let mut instances = HashMap::new();
    let mut device_ids: HashMap<_, _> = native.into_iter().collect();
    for (index, slot) in source.devices().iter().enumerate() {
        // No command can attach an opaque device envelope. Never silently
        // discard future settings or put them in a non-undoable side map.
        if !slot.passthrough().is_empty() {
            return Err("Cannot safely copy unknown device settings. Original retained.".into());
        }
        let id = DeviceId::new();
        device_ids.insert(slot.id(), id);
        let mut kind = slot.kind().clone();
        if let DeviceKind::Clap { instance, .. } = &mut kind {
            let fresh = PluginInstanceId::new();
            instances.insert(*instance, fresh);
            *instance = fresh;
        }
        commands.push(Edit::AddDevice {
            target: DeviceTarget::Track(track),
            index,
            id,
            kind,
        });
        if !slot.enabled() {
            commands.push(Edit::SetDeviceEnabled {
                device: id,
                enabled: false,
            });
        }
        for (key, value) in slot.params().iter() {
            commands.push(Edit::SetParam {
                device: id,
                key: key.into(),
                value,
            });
        }
    }
    let mut data: Map<String, Value> =
        serde_json::from_str(source.passthrough().as_json().unwrap_or("{}"))
            .map_err(|e| e.to_string())?;
    if data.contains_key("org.rizzdaw.forge") {
        return Err(
            "Cannot safely duplicate an unsupported Forge patch. Original retained.".into(),
        );
    }
    if let Some(steps) = data.get_mut("org.rizzdaw.live-params") {
        let target = steps["instance"]
            .as_str()
            .and_then(|s| s.parse::<PluginInstanceId>().ok())
            .and_then(|id| instances.get(&id))
            .filter(|_| steps["version"] == 1)
            .ok_or("Cannot safely rebind this track's plugin automation.")?;
        steps["instance"] = json!(target);
    }
    let mut lanes = rizz_engine::automation::Lanes::read(source)?;
    if lanes.master {
        return Err("The master automation track cannot be duplicated.".into());
    }
    if lanes.lanes.is_empty() {
        return Ok(encoded(data));
    }
    for lane in &mut lanes.lanes {
        lane.device = *device_ids
            .get(&lane.device)
            .ok_or("Restore the missing effect before duplicating its automation.")?;
    }
    lanes.apply(&source.clone().with_passthrough(encoded(data)))
}

/// Copy a modelled native instrument, remapping both levels of clip IDs.
/// The two tracks may share the immutable print until the save worker
/// refreshes the digest, which includes the new score identities.
fn native_score(
    doc: &Document,
    source: &Track,
    old: DeviceId,
    new: DeviceId,
) -> Result<Value, String> {
    let wrapper = source.clips().first().ok_or("Missing Forge print")?;
    let rate = doc
        .media()
        .get(&wrapper.media())
        .ok_or("Missing Forge media")?
        .native_rate();
    let map = ConstantTempoMap::new(doc.tempo(), rate).map_err(|e| e.to_string())?;
    let mut occupied = doc
        .tracks()
        .iter()
        .flat_map(|t| t.clips())
        .map(|c| c.id())
        .collect();
    let score = forge_score::read(doc, source, old, &map, &mut occupied)?;
    let ids = score
        .clips
        .iter()
        .map(|c| (c.id(), ClipId::new()))
        .collect();
    let clips = score
        .clips
        .iter()
        .map(|c| copy_clip(c, &ids))
        .collect::<Result<Vec<_>, _>>()?;
    forge_score::extension(doc, new, &clips, score.render_key).map_err(str::to_owned)
}

pub(super) fn track(editor: &mut DocumentController) -> Result<(), String> {
    let id = editor.selection().track.ok_or("Choose a track first.")?;
    let doc = editor.document();
    let index = editor
        .doc()
        .track_index(id)
        .ok_or("Track no longer exists.")?;
    let source = &doc.tracks()[index];
    rizz_engine::freeze::ensure_editable(source)?;
    let mut patch = Patch::read(source)?;
    if patch.role != Role::Track {
        return Err("Choose a source track, not a group or return.".into());
    }
    if [patch.output, patch.send, patch.duck_from]
        .into_iter()
        .flatten()
        .any(|to| doc.track(to).is_none() || to == id)
    {
        return Err("Repair missing or self routes in Mix Map first.".into());
    }
    patch.position = None;
    let track = TrackId::new();
    let base: String = source.name().chars().take(110).collect();
    let mut name = format!("{base} copy");
    let mut n = 1;
    while doc.tracks().iter().any(|t| t.name() == name) {
        n += 1;
        name = format!("{base} copy {n}");
    }
    let mut commands = vec![Edit::AddTrack {
        id: track,
        name,
        color: source.color(),
        index: Some(index + 1),
    }];
    for mix in [
        TrackMix::Volume(source.volume_db()),
        TrackMix::Pan(source.pan()),
        TrackMix::Mute(source.mute()),
    ] {
        commands.push(Edit::SetTrackMix { track, mix });
    }
    let ids = source
        .clips()
        .iter()
        .map(|c| (c.id(), ClipId::new()))
        .collect();
    let mut native = None;
    let mut replacement = None;
    if let Some(slot) = source.native_instrument() {
        let mut new = slot.clone();
        new.id = DeviceId::new();
        replacement = Some(native_score(doc, source, slot.id, new.id)?);
        native = Some((slot.id, new.id));
        commands.push(Edit::SetNativeInstrument {
            track,
            slot: Some(new),
        });
    }
    for c in source.clips() {
        let mut clip = copy_clip(c, &ids)?;
        if let Some(score) = replacement.take() {
            let mut fields: Map<String, Value> =
                serde_json::from_str(clip.passthrough().as_json().ok_or("Missing Forge score")?)
                    .map_err(|e| e.to_string())?;
            fields.insert(forge_score::KEY.to_owned(), score);
            clip = clip.with_passthrough(encoded(fields));
        }
        commands.push(Edit::AddClip { track, clip });
    }
    let patched = patch.apply(source)?;
    let fields = devices(&patched, track, &mut commands, native)?;
    // Stage metadata and commands together. Publish only after graph validation.
    let mut next = editor.clone();
    next.apply(ModelAction::BeginGesture("Duplicate track".into()))?;
    next.edit_batch(&commands).map_err(|e| e.to_string())?;
    next.edit_recipes("Copy track settings", track, fields, |_| Ok(None))?;
    validate_graph(next.document())?;
    next.apply(ModelAction::EndGesture)?;
    next.apply(ModelAction::Select(Selection {
        track: Some(track),
        clips: vec![],
    }))?;
    *editor = next;
    Ok(())
}
