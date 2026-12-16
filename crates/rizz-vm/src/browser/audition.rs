//! Audition policy for indexed sounds. Decoding, cancellation and playback are host jobs.
use super::{SoundKind, catalog::Sample};
use std::sync::Arc;

/// The host binds the exact path and a request ticket before dispatch.
/// A missing catalogue item uses the ordinary file preview path.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub kind: SoundKind,
    pub title: String,
    pub key: u8,
    pub tempo: f64,
    pub looped: bool,
    pub sync_from: Option<f64>,
    pub tuning: Tuning,
}

impl Plan {
    pub fn new(item: Option<&Sample>, key: u8, tempo: f64, sync: bool) -> Self {
        let looped = item.is_some_and(|s| s.category == "Loops");
        Self {
            kind: item.map_or(SoundKind::Audio, |s| s.kind),
            title: item.map_or_else(String::new, |s| s.name.clone()),
            key,
            tempo,
            looped,
            sync_from: item.filter(|_| sync && looped).and_then(|s| s.bpm),
            tuning: item
                .filter(|s| s.kind == SoundKind::Audio)
                .map_or(Tuning::Unknown, |s| tuning(s, key)),
        }
    }

    /// A tonic change cancels these jobs, including completed but uncollected audio.
    pub fn keyed(&self) -> bool {
        matches!(
            self.kind,
            SoundKind::Inspire(_)
                | SoundKind::Forge(_)
                | SoundKind::Device(_)
                | SoundKind::Chain(_)
                | SoundKind::MusicRack(_)
        ) || matches!(self.tuning, Tuning::Shift(_))
    }
}

/// Promote only after successful playback, import or application. Keep the
/// existing catalogue snapshot identity when the shelf has not changed.
pub fn remember(recent: &mut Arc<Vec<String>>, path: &str) {
    if path.is_empty() || recent.first().is_some_and(|p| p == path) {
        return;
    }
    let recent = Arc::make_mut(recent);
    recent.retain(|p| p != path);
    recent.insert(0, path.to_owned());
    recent.truncate(64);
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tuning {
    #[default]
    Unknown,
    Unpitched,
    Shift(i8),
}

/// Accept a whole tonic token only. In particular, never guess a root from
/// the first letter of a word or from the first of several catalog keys.
pub(super) fn tonic(token: &str) -> Option<i8> {
    let mut chars = token.trim().chars();
    let root: i8 = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let root = match chars.clone().next() {
        Some('#' | '♯') => {
            chars.next();
            root + 1
        }
        Some('b' | 'B' | '♭') => {
            chars.next();
            root - 1
        }
        _ => root,
    };
    let suffix = chars.as_str();
    ["", "m", "min", "maj", "minor", "major"]
        .iter()
        .any(|s| suffix.trim_start().eq_ignore_ascii_case(s))
        .then_some(root.rem_euclid(12))
}

pub fn tuning(item: &Sample, key: u8) -> Tuning {
    const UNPITCHED: &[&str] = &[
        "unpitched",
        "atonal",
        "noise",
        "drum",
        "drums",
        "kick",
        "snare",
        "clap",
        "hat",
        "hats",
        "hihat",
        "shaker",
        "rim",
        "cymbal",
        "crash",
        "perc",
        "percussion",
    ];
    // Percussive files sometimes carry the key of the surrounding pack.
    if item.category == "Kits"
        || [&item.name, &item.tags, &item.directory]
            .into_iter()
            .any(|field| {
                field
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|word| UNPITCHED.iter().any(|tag| word.eq_ignore_ascii_case(tag)))
            })
    {
        return Tuning::Unpitched;
    }
    let Some(root) = tonic(&item.key) else {
        return Tuning::Unknown;
    };
    Tuning::Shift(((key % 12) as i8 - root + 6).rem_euclid(12) - 6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::catalog::file;

    #[test]
    fn loop_and_kit_previews_follow_musical_metadata_and_kind() {
        let path = "Z:/Set/Loops/125bpm_B♭m_Glass.wav";
        let sample = file(path, "Loops/125bpm_B♭m_Glass.wav", false).unwrap();
        let plan = Plan::new(Some(&sample), 60, 140., true);
        assert_eq!(sample.path, path);
        assert!(plan.keyed() && plan.looped);
        assert_eq!(plan.sync_from, Some(125.));
        assert_eq!(plan.tuning, Tuning::Shift(2));
        assert_eq!(Plan::new(Some(&sample), 60, 140., false).sync_from, None);
        let sample = file("kick.wav", "Kits/F#_Kick.wav", false).unwrap();
        let plan = Plan::new(Some(&sample), 60, 140., true);
        assert!(!plan.keyed() && !plan.looped);
        assert_eq!(plan.tuning, Tuning::Unpitched);
        assert!(file("unknown.json", "unknown.json", false).is_none());
        assert_eq!(
            file("kit.json", "kit.json", true).unwrap().kind,
            SoundKind::Rack
        );
        assert_eq!(
            file("set.rizz.json", "set.rizz.json", true).unwrap().kind,
            SoundKind::Project
        );
    }

    #[test]
    fn forge_root_is_keyed_and_recents_keep_the_exact_shelf_identity() {
        let sample = Sample::forge(&rizz_dsp::forge::presets::ALL[0]);
        let plan = Plan::new(Some(&sample), 42, 150., false);
        assert!(matches!(plan.kind, SoundKind::Forge(_)) && plan.keyed());
        assert_eq!((plan.key, plan.tempo), (42, 150.));
        let mut recent = Arc::new((0..64).map(|i| i.to_string()).collect::<Vec<_>>());
        let old = recent.clone();
        remember(&mut recent, "0");
        remember(&mut recent, "");
        assert!(Arc::ptr_eq(&old, &recent));
        remember(&mut recent, &sample.path);
        remember(&mut recent, "22");
        assert_eq!(recent.len(), 64);
        assert_eq!(recent[0], "22");
        assert_eq!(recent[1], sample.path);
        assert_eq!(recent.last().unwrap(), "62");
        assert_eq!(old.last().unwrap(), "63");
    }
}
