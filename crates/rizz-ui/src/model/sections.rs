//! Musical-time sections and point markers. The CR-002 envelope stays on
//! the document snapshot, so history, autosave and exports see the same map.
use rizz_core::{Document, Passthrough};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const KEY: &str = "org.rizzdaw.sections";
const PROTECTED: &str = "Unrecognized section data. Editing is disabled to preserve it.";
pub(crate) const LABEL_LIMIT: usize = 64;
const LAST_TICK: i64 = 1_000_000 * 3840;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sheet {
    version: u32,
    cues: Vec<Cue>,
}

/// A section `[start, end)` or a marker at `start`, in project ticks.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cue {
    /// Single-line display name.
    pub label: String,
    /// Index in the twelve-colour track palette.
    pub color: u8,
    /// Absolute start, 960 PPQ.
    pub start_ticks: i64,
    /// Exclusive end for sections; absent for point markers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_ticks: Option<i64>,
}

impl Cue {
    pub(crate) fn kind(&self) -> &'static str {
        if self.end_ticks.is_some() {
            "Section"
        } else {
            "Marker"
        }
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.label.trim().is_empty()
            || self.label.chars().any(char::is_control)
            || self.label.chars().count() > LABEL_LIMIT
        {
            return Err("Enter a label of 1–64 characters.");
        }
        if usize::from(self.color) >= crate::theme::TRACK_COLORS.len() {
            return Err("Choose a palette color.");
        }
        if !(0..=LAST_TICK).contains(&self.start_ticks)
            || self.end_ticks.is_some_and(|e| e > LAST_TICK)
        {
            return Err("Position outside the first million bars.");
        }
        if self.end_ticks.is_some_and(|e| e <= self.start_ticks) {
            return Err("End must be after start.");
        }
        Ok(())
    }

    /// Keep drafts open on conflicts so the user can adjust the range.
    pub(crate) fn validate_draft(
        &self,
        cues: &[Cue],
        before: Option<&Cue>,
    ) -> Result<(), &'static str> {
        self.validate()?;
        for cue in cues.iter().filter(|c| Some(*c) != before) {
            match (self.end_ticks, cue.end_ticks) {
                (Some(end), Some(other)) if self.start_ticks < other && cue.start_ticks < end => {
                    return Err("Sections cannot overlap.");
                }
                (None, None) if self.start_ticks == cue.start_ticks => {
                    return Err("There is already a marker here.");
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn check(cues: &mut [Cue]) -> Result<(), &'static str> {
    if cues.len() > 2048 {
        return Err("Limit of 2048 sections and markers reached.");
    }
    cues.sort_unstable_by_key(|c| (c.start_ticks, c.end_ticks));
    let mut last_end = 0;
    let mut marker = None;
    for cue in cues {
        cue.validate()?;
        if let Some(end) = cue.end_ticks {
            if cue.start_ticks < last_end {
                return Err("Sections cannot overlap.");
            }
            last_end = end;
        } else if marker.replace(cue.start_ticks) == Some(cue.start_ticks) {
            return Err("There is already a marker here.");
        }
    }
    Ok(())
}

fn envelope(doc: &Document) -> Result<Map<String, Value>, &'static str> {
    serde_json::from_str(doc.passthrough().as_json().unwrap_or("{}")).map_err(|_| PROTECTED)
}

pub(super) fn read(doc: &Document) -> Result<Vec<Cue>, &'static str> {
    let Some(mut extensions) = envelope(doc)?.remove("extensions") else {
        return Ok(Vec::new());
    };
    let Some(data) = extensions.as_object_mut().ok_or(PROTECTED)?.remove(KEY) else {
        return Ok(Vec::new());
    };
    let mut sheet: Sheet = serde_json::from_value(data).map_err(|_| PROTECTED)?;
    if sheet.version != 1 {
        return Err(PROTECTED);
    }
    check(&mut sheet.cues)?;
    Ok(sheet.cues)
}

/// Compare the original value on edit/delete: a stale editor must never
/// act on a different cue which now occupies the same sorted row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CueEdit {
    /// Create a section or marker.
    Add(Cue),
    /// Replace the first value with the second.
    Replace(Cue, Cue),
    /// Delete this exact cue.
    Delete(Cue),
}

impl CueEdit {
    pub(super) fn label(&self) -> String {
        match self {
            Self::Add(c) => format!("Add {}", c.kind()),
            Self::Replace(c, _) => format!("Edit {}", c.kind()),
            Self::Delete(c) => format!("Delete {}", c.kind()),
        }
    }

    pub(super) fn apply(
        &self,
        doc: &Document,
        current: &Result<Vec<Cue>, &'static str>,
    ) -> Result<Option<Document>, &'static str> {
        let mut cues = current.clone()?;
        if let Self::Replace(original, _) | Self::Delete(original) = self {
            let index = cues
                .iter()
                .position(|c| c == original)
                .ok_or("This cue has changed.")?;
            cues.remove(index);
        }
        if let Self::Replace(_, cue) | Self::Add(cue) = self {
            cues.push(cue.clone());
        }
        check(&mut cues)?;
        if current.as_ref() == Ok(&cues) {
            return Ok(None);
        }
        write(doc, cues).map(Some)
    }
}

pub(super) fn replace(doc: &Document, mut cues: Vec<Cue>) -> Result<Document, &'static str> {
    // Protect unknown or malformed sheets even when deleting all annotations.
    let current = read(doc)?;
    check(&mut cues)?;
    if current == cues {
        return Ok(doc.clone());
    }
    write(doc, cues)
}

fn write(doc: &Document, cues: Vec<Cue>) -> Result<Document, &'static str> {
    let mut data = envelope(doc)?;
    // An explicit empty sheet overrides any stale compatibility side map
    // after deleting the last annotation of a reopened project.
    let sheet = serde_json::to_value(Sheet { version: 1, cues }).map_err(|_| PROTECTED)?;
    data.entry("extensions")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or(PROTECTED)?
        .insert(KEY.into(), sheet);
    let mut value = Value::Object(data);
    value.sort_all_objects();
    Ok(doc
        .clone()
        .with_passthrough(Passthrough::from_json(value.to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DocumentController, ModelAction, UiModel};
    use std::sync::Arc;

    fn intro() -> Cue {
        Cue {
            label: "Intro".into(),
            color: 0,
            start_ticks: 0,
            end_ticks: Some(3840),
        }
    }

    #[test]
    fn sections_history_is_atomic_and_stale_edits_are_rejected() {
        let mut editor = DocumentController::empty();
        let before = editor.document().clone();
        editor
            .apply(ModelAction::Cue(CueEdit::Add(intro())))
            .unwrap();
        let renamed = Cue {
            label: "Chorus".into(),
            color: 3,
            start_ticks: 960,
            end_ticks: Some(7680),
        };
        editor
            .apply(ModelAction::Cue(CueEdit::Replace(intro(), renamed.clone())))
            .unwrap();
        let after = editor.document().clone();
        assert_eq!(editor.doc().end_ticks(), 7680);
        assert_eq!(editor.undo_label().as_deref(), Some("Edit Section"));
        editor
            .apply(ModelAction::Cue(CueEdit::Replace(
                renamed.clone(),
                renamed.clone(),
            )))
            .unwrap();
        for bad in [
            CueEdit::Delete(intro()),
            CueEdit::Add(intro()),
            CueEdit::Add(Cue {
                start_ticks: 3840,
                ..intro()
            }),
            CueEdit::Add(Cue {
                label: " ".into(),
                ..intro()
            }),
            CueEdit::Add(Cue {
                start_ticks: -1,
                ..intro()
            }),
            CueEdit::Add(Cue {
                end_ticks: Some(i64::MAX),
                ..intro()
            }),
        ] {
            assert!(editor.apply(ModelAction::Cue(bad)).is_err());
        }
        assert_eq!(editor.undo_len(), 2);
        assert!(Arc::ptr_eq(&after, editor.document()));
        editor.apply(ModelAction::Undo).unwrap();
        assert_eq!(editor.doc().cues, Ok(vec![intro()]));
        editor.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(&before, editor.document()));
        editor.apply(ModelAction::Redo).unwrap();
        editor.apply(ModelAction::Redo).unwrap();
        assert_eq!(editor.doc().cues, Ok(vec![renamed]));
        assert!(Arc::ptr_eq(&after, editor.document()));
    }

    #[test]
    fn future_or_corrupted_sections_remain_opaque() {
        for value in [
            serde_json::json!({"version":2,"cues":[]}),
            serde_json::json!({"version":1,"cues":[],"future":1}),
            Value::Null,
        ] {
            let data = serde_json::json!({"extensions":{(KEY):value}});
            let doc = Arc::new(
                (**DocumentController::empty().document())
                    .clone()
                    .with_passthrough(Passthrough::from_json(data.to_string())),
            );
            let mut editor = DocumentController::new(doc.clone());
            assert_eq!(editor.doc().cues, Err(PROTECTED));
            assert!(
                editor
                    .apply(ModelAction::Cue(CueEdit::Add(intro())))
                    .is_err()
            );
            assert!(Arc::ptr_eq(&doc, editor.document()));
            assert!(!editor.is_dirty());
        }
    }
}
