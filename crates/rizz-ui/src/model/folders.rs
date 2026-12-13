//! Arrangement folders live on member tracks, so deletion, undo and save all
//! follow stable track IDs. Names are unique within the project. No bus or
//! synthetic track is added to the document.
use super::{DocView, DocumentController, TrackView, UiModel};
use rizz_core::{Passthrough, Track, TrackId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;

const KEY: &str = "org.rizzdaw.folder";

/// The same record is written atomically to each member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Folder {
    /// Folder name and grouping key.
    pub name: String,
    /// Hide the members in the arrangement.
    pub collapsed: bool,
}

impl TrackView {
    /// Whether this track is folded away in the arrangement.
    #[must_use]
    pub fn folded(&self) -> bool {
        self.folder.as_ref().is_some_and(|f| f.collapsed)
    }
}

/// Each variant is a single history entry, even for disjoint member tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderEdit {
    /// Create, rename, or change membership. Checked tracks move from any
    /// previous folder. Unchecked former members return to the top level.
    Set {
        /// Existing name, or None for a new folder.
        previous: Option<String>,
        /// New name.
        name: String,
        /// Complete, nonempty member set.
        tracks: Vec<TrackId>,
    },
    /// Toggle a folder by name.
    Toggle(String),
    /// Remove a folder, keeping all the tracks.
    Ungroup(String),
}

fn fields(track: &Track) -> Result<Map<String, Value>, String> {
    track.passthrough().as_json().map_or_else(
        || Ok(Map::new()),
        |text| serde_json::from_str(text).map_err(|e| e.to_string()),
    )
}

fn parse(data: &Map<String, Value>) -> Result<Option<Folder>, String> {
    let Some(value) = data.get(KEY).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let folder: Folder =
        serde_json::from_value(value.clone()).map_err(|_| "Unsupported folder data")?;
    if !valid_name(&folder.name) {
        return Err("Invalid folder name".into());
    }
    Ok(Some(folder))
}

pub(super) fn read(track: &Track) -> Option<Folder> {
    parse(&fields(track).ok()?).ok().flatten()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && !name.contains(char::is_control)
        && name.chars().count() <= 64
}

pub(crate) fn check_name(
    doc: &DocView,
    previous: Option<&str>,
    name: &str,
) -> Result<(), &'static str> {
    if !valid_name(name) {
        return Err("Use a folder name of 1–64 characters.");
    }
    if doc
        .tracks
        .iter()
        .filter_map(|t| t.folder.as_ref())
        .any(|f| Some(f.name.as_str()) != previous && f.name.eq_ignore_ascii_case(name))
    {
        return Err("That folder name is already in use.");
    }
    Ok(())
}

impl FolderEdit {
    pub(super) fn apply(self, editor: &mut DocumentController) -> Result<(), String> {
        let doc = editor.doc();
        let (previous, name, tracks, label) = match self {
            Self::Set {
                previous,
                name,
                tracks,
            } => {
                let name = name.trim().to_owned();
                check_name(doc, previous.as_deref(), &name)?;
                if tracks.is_empty() || tracks.iter().any(|&t| doc.track_index(t).is_none()) {
                    return Err("Choose at least one existing track.".into());
                }
                let label = if previous.is_some() {
                    "Edit Folder"
                } else {
                    "Create Folder"
                };
                (
                    previous,
                    Some(name),
                    Some(tracks.into_iter().collect::<HashSet<_>>()),
                    label,
                )
            }
            Self::Toggle(name) => (Some(name.clone()), Some(name), None, "Toggle Folder"),
            Self::Ungroup(name) => (Some(name), None, None, "Ungroup Tracks"),
        };
        let member = |f: &Folder| Some(&f.name) == previous.as_ref();
        let old = doc
            .tracks
            .iter()
            .filter_map(|t| t.folder.as_ref())
            .find(|f| member(f));
        if previous.is_some() && old.is_none() {
            return Err("Folder no longer exists.".into());
        }
        let collapsed = match (&tracks, old) {
            (None, Some(folder)) => !folder.collapsed,
            (_, Some(folder)) => folder.collapsed,
            _ => false,
        };
        let next = name.map(|name| Folder { name, collapsed });
        let affected: HashSet<_> = doc
            .tracks
            .iter()
            .filter(|t| t.folder.as_ref().is_some_and(member))
            .map(|t| t.id)
            .collect();
        editor.edit_track_data(
            label,
            None,
            None,
            |track| {
                let was_member = affected.contains(&track.id());
                let include = tracks
                    .as_ref()
                    .map_or(was_member, |ids| ids.contains(&track.id()));
                if !was_member && !include {
                    return Ok(None);
                }
                let mut data = fields(track)?;
                let current = parse(&data)?;
                let target = if include { next.as_ref() } else { None };
                if current.as_ref() == target {
                    return Ok(None);
                }
                // Explicit null overrides stale compatibility fields on re-save.
                data.insert(KEY.into(), serde_json::json!(target));
                let mut value = Value::Object(data);
                value.sort_all_objects();
                Ok(Some(Passthrough::from_json(value.to_string())))
            },
            |_| Ok(()),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ModelAction;
    use rizz_core::{Rgb, edit::EditCommand};
    use std::sync::Arc;

    #[test]
    fn rename_reassign_and_reject_stale_requests_atomically() {
        let mut editor = DocumentController::empty();
        let [a, b] = [TrackId::new(), TrackId::new()];
        for id in [a, b] {
            editor
                .edit(EditCommand::AddTrack {
                    id,
                    index: None,
                    name: "Part".into(),
                    color: Rgb::new(1, 2, 3),
                })
                .unwrap();
        }
        let set = |previous: Option<&str>, name: &str, tracks| {
            ModelAction::Folder(FolderEdit::Set {
                previous: previous.map(str::to_owned),
                name: name.to_owned(),
                tracks,
            })
        };
        editor.apply(set(None, "Group", vec![a, b])).unwrap();
        editor.apply(set(None, "New", vec![b])).unwrap();
        editor.apply(set(Some("Group"), "Keys", vec![a])).unwrap();
        assert_eq!(editor.doc().tracks[0].folder.as_ref().unwrap().name, "Keys");
        assert_eq!(editor.doc().tracks[1].folder.as_ref().unwrap().name, "New");
        let saved = editor.document().clone();
        for invalid in [
            set(None, " ", vec![b]),
            set(None, "Missing", vec![]),
            set(Some("New"), "Keys", vec![b]),
            set(Some("Gone"), "A", vec![a]),
            set(Some("Keys"), "A", vec![a, TrackId::new()]),
        ] {
            assert!(editor.apply(invalid).is_err());
            assert!(Arc::ptr_eq(&saved, editor.document()));
        }
    }
}
