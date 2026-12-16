//! Factory-preset filtering and application for the Forge browser mode.
//! Preset metadata is static DSP data; rendering and document mutation remain
//! in the controller's verified print worker.

use rizz_dsp::forge::presets::{self, Preset};
use rizzdaw_rune::controller::browser_index;
use rizzdaw_rune::controller::forge::ForgeEdit;

use super::Studio;

pub fn key_root(filter: &str) -> Option<u8> {
    let filter = filter.trim();
    if filter.is_empty() {
        return None;
    }
    let mut chars = filter.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let base = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    Some((base + u8::from(chars.next() == Some('#'))) % 12)
}

pub fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[usize::from(note % 12)],
        (note / 12) as i16 - 1
    )
}

pub fn key_range_name(preset: &Preset) -> String {
    format!(
        "{}–{}",
        note_name(preset.key_range[0]),
        note_name(preset.key_range[1])
    )
}

fn key_accepts(preset: &Preset, filter: &str) -> bool {
    let Some(root) = key_root(filter) else {
        return true;
    };
    (preset.key_range[0]..=preset.key_range[1]).any(|note| note % 12 == root)
}

pub fn filtered(
    text: &str,
    bank: &str,
    genre: &str,
    character: &str,
    key: &str,
) -> Vec<&'static Preset> {
    let needle = browser_index::normalize(text);
    presets::ALL
        .iter()
        .filter(|preset| {
            (bank.is_empty() || preset.bank.eq_ignore_ascii_case(bank))
                && (genre.is_empty() || preset.genre.eq_ignore_ascii_case(genre))
                && (character.is_empty() || preset.character.eq_ignore_ascii_case(character))
                && key_accepts(preset, key)
        })
        .filter(|preset| {
            if needle.is_empty() {
                return true;
            }
            let haystack = browser_index::normalize(&format!(
                "{} {} {} {} {}",
                preset.name,
                preset.bank,
                preset.genre,
                preset.character,
                preset.tags.join(" ")
            ));
            needle
                .split_whitespace()
                .all(|token| haystack.contains(token))
        })
        .collect()
}

fn options(select: fn(&Preset) -> &'static str) -> Vec<&'static str> {
    let mut values = presets::ALL.iter().map(select).collect::<Vec<_>>();
    values.sort_unstable();
    values.dedup();
    values
}

pub fn banks() -> Vec<&'static str> {
    options(|preset| preset.bank)
}

pub fn genres() -> Vec<&'static str> {
    options(|preset| preset.genre)
}

pub fn characters() -> Vec<&'static str> {
    options(|preset| preset.character)
}

pub fn cycle_option(options: &[&'static str], current: &str) -> String {
    if options.is_empty() {
        return String::new();
    }
    let index = options
        .iter()
        .position(|candidate| candidate.eq_ignore_ascii_case(current))
        .map(|index| index + 1)
        .unwrap_or(0);
    if index >= options.len() {
        String::new()
    } else {
        options[index].to_owned()
    }
}

/// Pick a real MIDI note for audition. A key filter selects that pitch class
/// inside the preset's playable range; otherwise middle C is clamped into it.
pub fn audition_key(preset: &Preset, filter: &str) -> u8 {
    let [low, high] = preset.key_range;
    if let Some(root) = key_root(filter) {
        let mut best = None;
        for note in low..=high {
            if note % 12 == root {
                let distance = note.abs_diff(60);
                if best.is_none_or(|(_, old)| distance < old) {
                    best = Some((note, distance));
                }
            }
        }
        if let Some((note, _)) = best {
            return note;
        }
    }
    60.clamp(low, high)
}

/// Apply a factory preset to an existing Forge instrument, or convert the
/// target track's synth-pattern clips when it does not have one yet.
pub fn apply(s: &mut Studio, preset: &'static str, lane: usize) {
    let Some(track) = s.song.doc().tracks().get(lane) else {
        s.notice = "Drop the preset on an existing track".into();
        return;
    };
    let track = track.id();
    s.run(|ctl| {
        ctl.start_forge_edit(
            track,
            ForgeEdit::ApplyPreset {
                preset: preset.into(),
            },
        )
    });
    if s.song.ctl.forge_edit_active() {
        s.notice = format!("Rendering Forge preset {preset}");
        s.pending = 6;
        s.forge.open = true;
    }
}

/// Arrangement drops use `None` for the empty area below existing lanes. That
/// is deliberately not the selected track: an instrument preset must have an
/// explicit target lane rather than surprising the user by editing another
/// track.
pub fn apply_drop(s: &mut Studio, preset: &'static str, lane: Option<usize>) {
    match lane {
        Some(lane) => apply(s, preset, lane),
        None => s.notice = "Drop the preset on an existing track".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_filters_and_audition_key_are_real() {
        let preset = &presets::ALL[0];
        assert!(!filtered("", preset.bank, "", "", "").is_empty());
        assert!(filtered("definitely-not-a-preset", "", "", "", "").is_empty());
        let key = audition_key(preset, "C");
        assert_eq!(key % 12, 0);
        assert!((preset.key_range[0]..=preset.key_range[1]).contains(&key));
        assert!((preset.key_range[0]..=preset.key_range[1]).contains(&audition_key(preset, "")));
    }
}
