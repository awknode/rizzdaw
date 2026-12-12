//! Editable synth clips. The recipe travels with the clip, not the backing
//! media (which may be shared by many duplicates and undo snapshots).
use super::{MidiStudio, print};
use rizz_core::{Clip, ClipId, Document, MediaId, Passthrough, Samples, TempoBpm, Ticks, TrackId};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

const KEY: &str = "org.rizzdaw.pattern";
const STALE: &str = "MIDI clip changed or removed. Load the selected clip again.";

fn fields(clip: &Clip) -> Result<Value, String> {
    let text = clip.passthrough().as_json().ok_or("Not a MIDI clip")?;
    serde_json::from_str(text).map_err(|e| e.to_string())
}

fn restore(midi: &mut MidiStudio, data: &Value) -> Result<(), String> {
    let recipe = &data[KEY];
    if recipe["version"].as_u64() != Some(1)
        || recipe["instrument"] != "synth"
        || recipe.as_object().is_none_or(|o| o.len() != 3)
    {
        return Err("Not a supported synth MIDI clip".into());
    }
    midi.restore(&recipe["midi"])
}

/// Keep the exact source revision opened in the roll. Timeline-only changes
/// (move, trim, gain, etc.) are rebased at commit, never copied from here.
#[derive(Clone)]
pub(crate) struct Source(pub Arc<Clip>);

impl Source {
    fn current<'a>(&self, doc: &'a Document) -> Result<(TrackId, &'a Clip), String> {
        doc.tracks()
            .iter()
            .find_map(|t| t.clip(self.0.id()).map(|c| (t.id(), c.as_ref())))
            .filter(|(_, c)| c.media() == self.0.media() && c.passthrough() == self.0.passthrough())
            .ok_or_else(|| STALE.into())
    }
}

#[derive(Clone)]
pub(crate) struct Edit {
    source: Option<Source>,
    midi: Value,
    length: Ticks,
    at: Ticks,
    tempo: TempoBpm,
    rate: u32,
}

impl Edit {
    pub fn label(&self) -> &'static str {
        if self.source.is_some() {
            "Update MIDI clip"
        } else {
            "Add MIDI clip"
        }
    }

    /// Worker only. Always allocate a new path, including on update.
    pub fn render(&self, folder: PathBuf) -> Result<PathBuf, String> {
        let mut roll = MidiStudio::default();
        roll.restore(&self.midi)?;
        let frames = roll.render(self.tempo.get(), self.rate)?;
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let path = folder.join(format!("MIDI {}.wav", uuid::Uuid::new_v4()));
        print::write(&path, &frames, self.rate).map_err(|e| format!("{}: {e}", path.display()))?;
        std::path::absolute(path).map_err(|e| e.to_string())
    }

    /// Called against the *latest* snapshot after decode. No timeline edit
    /// has been published yet, even when an update fails validation.
    pub fn build(&self, doc: &Document, media: MediaId) -> Result<(Option<TrackId>, Clip), String> {
        if self.tempo != doc.tempo() {
            return Err("Tempo changed while rendering. Try again.".into());
        }
        let (track, clip, mut data) = if let Some(source) = &self.source {
            let (track, old) = source.current(doc)?;
            let data = fields(old)?;
            let mut original = MidiStudio::default();
            restore(&mut original, &data)?;
            let full = Ticks(original.length_ticks().into());
            let length = if old.length() == full && old.source_offset() == Samples::ZERO {
                self.length
            } else {
                if full != self.length {
                    return Err(
                        "Keep the same bar count for a trimmed clip or add a new MIDI clip.".into(),
                    );
                }
                old.length()
            };
            let clip = Clip::new(old.id(), media, old.start(), length)
                .and_then(|c| c.with_source_offset(old.source_offset()))
                .and_then(|c| c.with_gain_db(old.gain_db()))
                .and_then(|c| c.with_fades(old.fade_in(), old.fade_out(), old.fade_shape()))
                .map_err(|e| e.to_string())?
                .with_color(old.color())
                .with_name(old.name());
            (Some(track), clip, data)
        } else {
            let clip = Clip::new(ClipId::new(), media, self.at, self.length)
                .map_err(|e| e.to_string())?
                .with_name("MIDI · Synth");
            (None, clip, json!({}))
        };
        data[KEY] = json!({"version":1,"midi":self.midi,"instrument":"synth"});
        data.sort_all_objects();
        Ok((
            track,
            clip.with_passthrough(Passthrough::from_json(data.to_string())),
        ))
    }
}
