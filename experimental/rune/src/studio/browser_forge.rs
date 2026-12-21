//! Factory-preset filtering and application for the Forge browser mode.
//! Preset metadata is static DSP data; rendering and document mutation remain
//! in the controller's verified print worker.

use rizz_dsp::forge::presets::{self, Preset};
use rizz_vm::browser::catalog::{Filter, Sample};
#[cfg(test)]
use rizzdaw_rune::controller::browser_index;
use rizzdaw_rune::controller::forge::{ForgeEdit, read_forge_slot};
use std::sync::OnceLock;

use super::{Page, Studio};

/// The shared catalogue snapshot of the factory library. Indices into this
/// table are indices into `presets::ALL`; construction order is the factory
/// order, so `Sort::Original` searching preserves the library's own curation.
fn catalog() -> &'static [Sample] {
    static CATALOG: OnceLock<Vec<Sample>> = OnceLock::new();
    CATALOG.get_or_init(|| presets::ALL.iter().map(Sample::forge).collect())
}

/// Facets are word sets in the shared model: a multiword value such as the
/// character "wide sweep" composes as `character:wide character:sweep`,
/// matching every preset carrying both words regardless of adjacency. That
/// is the same semantics the catalogue's own scoped-term search uses.
fn push_scoped(query: &mut String, field: &str, value: &str) {
    for word in value.split_whitespace() {
        if !query.is_empty() {
            query.push(' ');
        }
        query.push_str(field);
        query.push(':');
        query.push_str(word);
    }
}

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

#[cfg(test)]
fn key_accepts(preset: &Preset, filter: &str) -> bool {
    let Some(root) = key_root(filter) else {
        return true;
    };
    (preset.key_range[0]..=preset.key_range[1]).any(|note| note % 12 == root)
}

/// Filter the factory library through the shared rizz-vm catalogue: scoped
/// facet terms (`bank:`/`genre:`/`character:`/`key:` — octave-aware keys,
/// Unicode accidentals) and free text share one matcher with every other
/// rizz browser. Indices the search returns map directly onto `presets::ALL`.
pub fn filtered(
    text: &str,
    bank: &str,
    genre: &str,
    character: &str,
    key: &str,
) -> Vec<&'static Preset> {
    let mut query = String::new();
    for (field, value) in [
        ("bank", bank),
        ("genre", genre),
        ("character", character),
        ("key", key),
    ] {
        push_scoped(&mut query, field, value.trim());
    }
    if !query.is_empty() && !text.trim().is_empty() {
        query.push(' ');
    }
    query.push_str(text.trim());
    let mut rows = Vec::new();
    Filter::default().search(catalog(), &query, &mut rows);
    rows.into_iter().map(|index| &presets::ALL[index]).collect()
}

#[cfg(test)]
fn filtered_legacy(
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

/// An empty lane is a first-use target only if it has no instrument. Leave
/// opaque or malformed slots to the same verification path as live ones.
pub(super) fn needs_notes(s: &Studio, lane: usize) -> bool {
    !super::forge::editing(s)
        && s.song.doc().tracks().get(lane).is_some_and(|track| {
            track.clips().is_empty() && matches!(read_forge_slot(track), Ok(None))
        })
}

/// Creating a MIDI clip publishes a separate undo step, and converting it
/// immediately would replace the editable roll with a silent print. Instead
/// open the real note editor on the requested lane before any document edit.
fn prompt_for_notes(s: &mut Studio, lane: usize, preset: &str) {
    let track = &s.song.doc().tracks()[lane];
    let name: String = track.name().chars().take(18).collect();
    let external = track
        .devices()
        .iter()
        .any(|device| matches!(device.kind(), rizz_core::DeviceKind::Clap { .. }));
    match s.song.ctl.track_locked(track.id()) {
        Err(error) => s.notice = error.to_string(),
        Ok(true) => s.notice = format!("Unlock {name} before adding MIDI for {preset}"),
        Ok(false) if rizz_engine::freeze::is_frozen(track) => {
            s.notice = format!("Unfreeze {name} before adding MIDI for {preset}");
        }
        Ok(false) if external => {
            s.notice = format!("For {preset}, choose a track without external plugins");
        }
        Ok(false) => {
            s.switch(Page::Notes);
            if s.page == Page::Notes {
                s.select_track(lane);
                s.notice = format!(
                    "{name} is empty. Click + MIDI at end, draw notes, then select {preset} in Browser and click Apply to track."
                );
            }
        }
    }
}

/// A preset on MIDI changes the instrument only. Existing compatibility
/// prints still use the verified asynchronous reprint path.
pub fn apply(s: &mut Studio, preset: &'static str, lane: usize) {
    let Some(track) = s.song.doc().tracks().get(lane) else {
        s.notice = "Drop the preset on an existing track".into();
        return;
    };
    let live =
        track.native_instrument().is_none() || rizzdaw_rune::controller::forge::live_midi(track);
    let track = track.id();
    if super::forge::select_for_editor(s, track, preset) {
        return;
    }
    if s.song.ctl.forge_edit_active() {
        s.notice = "Wait for the current Forge print to finish".into();
        return;
    }
    if needs_notes(s, lane) && presets::find(preset).is_some() {
        prompt_for_notes(s, lane, preset);
        return;
    }
    if live {
        s.run(|ctl| ctl.assign_live_preset(track, preset));
        if s.notice.is_empty() {
            super::browser::stop_preview(s);
            s.select_track(lane);
            s.forge.open = true;
            s.notice =
                format!("{preset} · MIDI retained · open Notes to play A W S E D F T G Y H U J K");
        }
        return;
    }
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

    /// Migration contract over every concrete facet combination the factory
    /// library uses: the shared-catalogue filtering never EXCLUDES a preset
    /// the legacy exact-string matching accepted. Expansion is the shared
    /// word-set facet semantics — a preset characterized "wide sweep" is
    /// genuinely wide, so the wider result set is the correct one.
    #[test]
    fn catalog_filtering_never_loses_legacy_matches() {
        let keys = ["", "C", "F#", "A", "B"];
        let texts = [
            "",
            "wobble",
            "lock",
            "dark",
            "sweep",
            "basic",
            "definitely-not-a-preset",
        ];
        let mut differences = Vec::new();
        let mut bank_values = vec![String::new()];
        bank_values.extend(banks().iter().map(|s| (*s).to_owned()));
        let mut genre_values = vec![String::new()];
        genre_values.extend(genres().iter().map(|s| (*s).to_owned()));
        let mut character_values = vec![String::new()];
        character_values.extend(characters().iter().map(|s| (*s).to_owned()));
        for bank in &bank_values {
            for genre in &genre_values {
                for character in &character_values {
                    for key in keys {
                        for text in texts {
                            let new = filtered(text, bank, genre, character, key);
                            let old = filtered_legacy(text, bank, genre, character, key);
                            let missing: Vec<_> = old
                                .iter()
                                .filter(|preset| !new.iter().any(|n| n.name == preset.name))
                                .map(|preset| preset.name)
                                .collect();
                            if !missing.is_empty() {
                                differences.push(format!(
                                    "bank={bank} genre={genre} character={character} \
                                     key={key} text={text}: lost {missing:?}"
                                ));
                            }
                        }
                    }
                }
            }
        }
        assert!(differences.is_empty(), "{}", differences.join("\n"));
    }

    #[test]
    fn catalog_filtering_is_a_strict_improvement_on_keys_and_scoped_terms() {
        // Unicode sharps and lowercase keys now parse: legacy key_root
        // accepted only uppercase ASCII sharps. Flats stay unparsed in the
        // shared key: term model — consistent across every rizz browser.
        assert!(!filtered("", "", "", "", "F♯").is_empty());
        assert!(!filtered("", "", "", "", "f#").is_empty());
        let unicode = filtered("", "", "", "", "F♯");
        let ascii = filtered("", "", "", "", "F#");
        assert!(
            unicode.len() == ascii.len()
                && unicode
                    .iter()
                    .zip(ascii.iter())
                    .all(|(a, b)| a.name == b.name)
        );
        // Free text composes with scoped terms typed straight into the query,
        // which the legacy dropdown-only model could not express.
        let typed = filtered("bank:lead", "", "", "", "");
        let dropdown = filtered("", "Lead", "", "", "");
        assert!(
            typed.len() == dropdown.len()
                && typed
                    .iter()
                    .zip(dropdown.iter())
                    .all(|(a, b)| a.name == b.name)
        );
        // Every factory preset is reachable through the catalogue in factory order.
        let all = filtered("", "", "", "", "");
        assert_eq!(all.len(), presets::ALL.len());
        assert!(
            all.iter()
                .zip(presets::ALL.iter())
                .all(|(a, b)| a.name == b.name)
        );
    }
}
