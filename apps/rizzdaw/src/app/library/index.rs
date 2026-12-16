use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use rizz_ui::app_shell::docks::{Sample, SoundKind};

const MAX_DEPTH: usize = 12;
const MAX_FILES: usize = 10_000;
const MAX_ENTRIES: usize = 50_000;

#[derive(Default)]
pub(super) struct Index {
    pub samples: Vec<Sample>,
    pub partial: bool,
    visited: usize,
    pub notice: String,
}

#[derive(serde::Deserialize)]
struct Row {
    path: String,
    name: String,
    tags: String,
    genre: Option<String>,
    character: Option<String>,
    bpm: Option<f64>,
    key: Option<String>,
    category: String,
}

fn factory_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()?
        .parent()?
        .join("examples/factory");
    [
        bin.join("examples/factory"),
        bin.join("factory"),
        bin.join("../examples/factory"),
        repo,
    ]
    .into_iter()
    .find(|dir| dir.join("catalog.json").is_file())
}

pub(super) fn combined(user: Option<&Path>, cancel: &AtomicBool) -> Result<Index, String> {
    let mut index = Index::default();
    if let Some(root) = factory_root()
        && let Err(e) = index.catalog(&root, cancel)
    {
        index.notice = format!("Factory: {e}");
    }
    if let Some(root) = user {
        match scan(root, cancel) {
            Ok(mut user) => {
                index.partial |= user.partial;
                user.samples.append(&mut index.samples);
                index.samples = user.samples;
            }
            Err(e) => index.notice = e,
        }
    }
    add_native(&mut index.samples);
    Ok(index)
}

fn add_native(items: &mut Vec<Sample>) {
    let mut add = |kind: SoundKind, category: &str, name: &str, tags: &str| {
        let mut s = Sample::new(format!("rizz://{category}/{name}"), name);
        s.kind = kind;
        s.name = name.into();
        s.category = category.into();
        s.tags = tags.into();
        s.factory = true;
        if let SoundKind::Style(id) = kind {
            let (keys, bpm) = match id {
                "dubstep" => ("Fm Em Gm", 140.),
                _ => ("Dm Am", 114.),
            };
            s.key = keys.into();
            s.bpm = Some(bpm);
        }
        s.index_metadata();
        items.push(s);
    };
    for kind in rizz_dsp::available_builtins() {
        add(
            SoundKind::Device(kind),
            "Devices",
            kind.label(),
            "native effect",
        );
    }
    for &(group, name, _) in rizz_dsp::chains::FACTORY {
        add(SoundKind::Chain(name), "Chains", name, group);
    }
    for &name in &crate::session::rack::factory::NAMES {
        if let Ok(rack) = super::racks::music(name) {
            add(
                SoundKind::MusicRack(name),
                "Racks",
                name,
                if rack.instrument {
                    "instrument layered"
                } else {
                    "parallel FX"
                },
            );
        }
    }
    for &(name, title) in super::racks::KITS {
        if super::racks::kit(name).is_ok() {
            add(SoundKind::DrumKit(name), "Kits", title, "drum pattern");
        }
    }
    for tone in crate::midi::Tone::presets() {
        add(
            SoundKind::Inspire(tone.name()),
            "Inspire",
            tone.name(),
            tone.bank(),
        );
    }
    add(
        SoundKind::Style("minimal"),
        "Styles",
        "Glass Orchard",
        "study light · Dm Am · 114 BPM · new song",
    );
    add(
        SoundKind::Style("dubstep"),
        "Styles",
        "Dubstep · Pressure Lock",
        "dubstep half-time wobble · Fm Em Gm · 140 BPM · 64 bars · new song",
    );
    items.extend(rizz_dsp::forge::presets::ALL.iter().map(Sample::forge));
}

fn kind(relative: &str) -> Option<SoundKind> {
    let lower = relative.to_lowercase();
    match lower.rsplit_once('.')?.1 {
        "wav" | "flac" | "mp3" | "ogg" => Some(SoundKind::Audio),
        "mid" | "midi" => Some(SoundKind::Midi),
        "rizz" | "json" => Some(SoundKind::Project),
        _ => None,
    }
}

/// Accept a whole tonic token only. In particular, never guess a root from
/// the first letter of a word or from the first of several catalog keys.
fn tonic(token: &str) -> Option<i8> {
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

pub(super) fn tuning(item: &Sample, key: u8) -> super::Tuning {
    use super::Tuning;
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

fn user_item(path: &str, relative: &str) -> Option<Sample> {
    let mut sample = Sample::new(path.to_owned(), relative);
    sample.kind = kind(relative)?;
    if relative.to_lowercase().ends_with(".json")
        && !relative.to_lowercase().ends_with(".rizz.json")
        && crate::studio::read_kit(Path::new(path)).is_ok()
    {
        sample.kind = SoundKind::Rack;
    }
    // Normalize before splitting: a Unicode accidental is part of the key,
    // never a delimiter after a natural. Keep the original import path.
    let normalized = relative.replace('♯', "#").replace('♭', "b");
    let parts: Vec<_> = normalized
        .split(|c: char| !c.is_alphanumeric() && c != '#')
        .collect();
    let has = |tag| parts.iter().any(|p| p.eq_ignore_ascii_case(tag));
    sample.category = match sample.kind {
        SoundKind::Rack => "Kits",
        _ if has("kit") || has("kits") => "Kits",
        SoundKind::Midi => "MIDI",
        SoundKind::Audio if has("loop") || has("loops") => "Loops",
        SoundKind::Audio => "Samples",
        SoundKind::Project if has("template") || has("templates") => "Templates",
        SoundKind::Project
            if relative.to_lowercase().ends_with(".json") && !has("rizz") && !has("songs") =>
        {
            return None;
        }
        SoundKind::Project => "Songs",
        _ => return None,
    }
    .into();
    let mut ambiguous = false;
    for token in parts {
        let lower = token.to_lowercase();
        if let Ok(bpm) = lower.trim_end_matches("bpm").parse::<u16>()
            && (20..=999).contains(&bpm)
        {
            sample.bpm = Some(f64::from(bpm));
        }
        if tonic(token).is_some() {
            ambiguous |= !sample.key.is_empty() && !sample.key.eq_ignore_ascii_case(token);
            sample.key = token.into();
        }
    }
    if ambiguous && sample.kind == SoundKind::Audio {
        sample.key.clear();
    }
    sample.index_metadata();
    Some(sample)
}

pub(super) fn scan(root: &Path, cancel: &AtomicBool) -> Result<Index, String> {
    if !fs::symlink_metadata(root).is_ok_and(|meta| meta.is_dir()) {
        return Err("Folder unavailable or linked".into());
    }
    let mut index = Index::default();
    index.visit(root, root, 0, cancel)?;
    index.samples.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(index)
}

impl Index {
    pub(super) fn catalog(&mut self, root: &Path, cancel: &AtomicBool) -> Result<(), String> {
        let path = root.join("catalog.json");
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 4_194_304) {
            return Err("Invalid catalog".into());
        }
        let file = fs::File::open(path).map_err(|e| e.to_string())?;
        let rows: Vec<serde_json::Value> =
            serde_json::from_reader(file.take(4_194_304)).map_err(|e| e.to_string())?;
        let mut seen = std::collections::HashSet::new();
        for row in rows {
            if cancel.load(Relaxed) {
                return Err("Cancelled".into());
            }
            if self.samples.len() >= MAX_FILES {
                self.partial = true;
                break;
            }
            let Some(sample) = serde_json::from_value(row)
                .ok()
                .and_then(|row| Self::item(root, row))
            else {
                self.partial = true;
                continue;
            };
            if seen.insert(sample.path.clone()) {
                self.samples.push(sample);
            }
        }
        Ok(())
    }

    fn item(root: &Path, row: Row) -> Option<Sample> {
        let kind = kind(&row.path)?;
        if !matches!(
            (row.category.as_str(), kind),
            ("Samples" | "Loops", SoundKind::Audio)
                | ("Kits", _)
                | ("MIDI", SoundKind::Midi)
                | ("Templates" | "Songs", SoundKind::Project)
        ) {
            return None;
        }
        let mut path = root.to_owned();
        for part in row.path.split(['/', '\\']) {
            if matches!(part, "" | "." | "..") || part.contains(':') {
                return None;
            }
            path.push(part);
            if fs::symlink_metadata(&path).ok()?.is_symlink() {
                return None;
            }
        }
        if !path.is_file() || row.name.trim().is_empty() {
            return None;
        }
        let mut sample = Sample::new(path.to_str()?.to_owned(), &row.path);
        sample.factory = true;
        sample.kind = if row.category == "Kits"
            && row.path.to_lowercase().ends_with(".json")
            && !row.path.to_lowercase().ends_with(".rizz.json")
        {
            SoundKind::Rack
        } else {
            kind
        };
        sample.name = row.name;
        sample.tags = row.tags;
        sample.genre = row.genre.unwrap_or_default();
        sample.character = row.character.unwrap_or_default();
        sample.category = row.category;
        sample.bpm = row.bpm.filter(|b| (20.0..=999.0).contains(b));
        sample.key = row
            .key
            .unwrap_or_default()
            .replace('♯', "#")
            .replace('♭', "b");
        sample.index_metadata();
        Some(sample)
    }

    fn visit(
        &mut self,
        root: &Path,
        folder: &Path,
        depth: usize,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if depth == 0 => return Err(error.to_string()),
            Err(_) => {
                self.partial = true;
                return Ok(());
            }
        };
        for item in entries {
            if cancel.load(Relaxed) {
                return Err("Cancelled".into());
            }
            if self.visited >= MAX_ENTRIES || self.samples.len() >= MAX_FILES {
                self.partial = true;
                break;
            }
            self.visited += 1;
            let Ok((entry, kind)) = item.and_then(|entry| Ok((entry.path(), entry.file_type()?)))
            else {
                self.partial = true;
                continue;
            };
            // DirEntry::file_type does not follow symlinks.
            if kind.is_dir() {
                if depth < MAX_DEPTH {
                    self.visit(root, &entry, depth + 1, cancel)?;
                } else {
                    self.partial = true;
                }
            } else if kind.is_file() {
                let Some(path) = entry.to_str() else {
                    self.partial = true;
                    continue;
                };
                let relative = entry
                    .strip_prefix(root)
                    .ok()
                    .and_then(Path::to_str)
                    .unwrap_or(path);
                if let Some(item) = user_item(path, relative) {
                    self.samples.push(item);
                }
            }
        }
        Ok(())
    }
}
