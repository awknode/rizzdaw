//! Framework-independent filesystem browser and sample-library index.
//!
//! All directory enumeration, recursive scanning, probing and preference
//! writes happen on worker threads. The UI owns only snapshots and small
//! metadata vectors; source audio is never loaded by this module.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const MAX_DEPTH: usize = 12;
pub const MAX_FILES: usize = 10_000;
pub const MAX_ENTRIES: usize = 50_000;
pub const MAX_LIST_ENTRIES: usize = 10_000;
const SCAN_BATCH: usize = 32;
const RECENT_LIMIT: usize = 12;
const PREFS_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    #[default]
    Other,
    Audio,
    Midi,
    Project,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    #[default]
    Sample,
    Loop,
    OneShot,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserItem {
    pub path: PathBuf,
    pub name: String,
    pub directory: String,
    pub extension: String,
    pub kind: ItemKind,
    pub category: Category,
    pub size: u64,
    pub modified_ms: u64,
    pub duration_seconds: Option<f64>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u16>,
    pub bpm: Option<f64>,
    pub key: Option<String>,
    /// Genre/character facets inferred by the shared catalogue model from
    /// scoped tags, filenames and directories. They back `genre:`/`character:`
    /// search terms; they are not display strings.
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub character: String,
    pub tags: Vec<String>,
    pub search: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    #[default]
    Name,
    Path,
    Size,
    Type,
    Length,
    Bpm,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TypeFilter {
    #[default]
    Any,
    Audio,
    Loops,
    OneShots,
    Midi,
    Projects,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LengthFilter {
    #[default]
    Any,
    UnderTen,
    TenToSixty,
    OverSixty,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BpmFilter {
    #[default]
    Any,
    Under100,
    Mid,
    Over140,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserQuery {
    pub sort: SortKey,
    pub ascending: bool,
    pub type_filter: TypeFilter,
    pub length_filter: LengthFilter,
    pub bpm_filter: BpmFilter,
    pub key: String,
}

impl Default for BrowserQuery {
    fn default() -> Self {
        Self {
            sort: SortKey::Name,
            ascending: true,
            type_filter: TypeFilter::Any,
            length_filter: LengthFilter::Any,
            bpm_filter: BpmFilter::Any,
            key: String::new(),
        }
    }
}

impl BrowserQuery {
    pub fn matches(&self, item: &BrowserItem, text: &str) -> bool {
        let type_ok = match self.type_filter {
            TypeFilter::Any => true,
            TypeFilter::Audio => item.kind == ItemKind::Audio,
            TypeFilter::Loops => item.kind == ItemKind::Audio && item.category == Category::Loop,
            TypeFilter::OneShots => {
                item.kind == ItemKind::Audio && item.category == Category::OneShot
            }
            TypeFilter::Midi => item.kind == ItemKind::Midi,
            TypeFilter::Projects => item.kind == ItemKind::Project,
        };
        if !type_ok {
            return false;
        }
        let length_ok = match self.length_filter {
            LengthFilter::Any => true,
            LengthFilter::Unknown => item.duration_seconds.is_none(),
            LengthFilter::UnderTen => item.duration_seconds.is_some_and(|d| d < 10.0),
            LengthFilter::TenToSixty => item
                .duration_seconds
                .is_some_and(|d| (10.0..=60.0).contains(&d)),
            LengthFilter::OverSixty => item.duration_seconds.is_some_and(|d| d > 60.0),
        };
        if !length_ok {
            return false;
        }
        let bpm_ok = match self.bpm_filter {
            BpmFilter::Any => true,
            BpmFilter::Unknown => item.bpm.is_none(),
            BpmFilter::Under100 => item.bpm.is_some_and(|b| b < 100.0),
            BpmFilter::Mid => item.bpm.is_some_and(|b| (100.0..=140.0).contains(&b)),
            BpmFilter::Over140 => item.bpm.is_some_and(|b| b > 140.0),
        };
        if !bpm_ok {
            return false;
        }
        let key = self.key.trim().to_lowercase();
        if !key.is_empty()
            && !item.key.as_deref().is_some_and(|k| {
                let k = k.to_lowercase();
                k == key || k.starts_with(&key)
            })
        {
            return false;
        }
        let text = normalize(&text.replace('♯', "#").replace('♭', "b"));
        if text.is_empty() {
            return true;
        }
        text.split_whitespace()
            .all(|token| matches_term(item, token))
    }
}

/// Scoped-term search with the shared rizz-vm catalogue semantics: a term
/// carrying a recognized `field:` prefix matches the facet as a word set,
/// `key:` compares whole key words (accidentals already normalized to ASCII
/// on both sides), `type:` maps onto kind/category, and anything else -
/// including unknown fields - falls back to free corpus containment exactly
/// like the shared matcher.
fn matches_term(item: &BrowserItem, term: &str) -> bool {
    let Some((field, query)) = term.split_once(':') else {
        return item.search.contains(term);
    };
    if query.is_empty() {
        return item.search.contains(term);
    }
    let word_match = |values: &str| {
        values
            .split([' ', ',', ';'])
            .any(|word| word.eq_ignore_ascii_case(query))
    };
    match field {
        "key" => item.key.as_deref().is_some_and(word_match),
        "genre" => !item.genre.is_empty() && word_match(&item.genre),
        "character" => !item.character.is_empty() && word_match(&item.character),
        "type" => {
            let kind = query.strip_suffix('s').unwrap_or(query);
            match kind {
                "audio" => item.kind == ItemKind::Audio,
                "loop" => item.kind == ItemKind::Audio && item.category == Category::Loop,
                "oneshot" => item.kind == ItemKind::Audio && item.category == Category::OneShot,
                "sample" => item.kind == ItemKind::Audio,
                "midi" => item.kind == ItemKind::Midi,
                "project" | "song" | "template" => item.kind == ItemKind::Project,
                _ => item.search.contains(term),
            }
        }
        _ => item.search.contains(term),
    }
}

#[derive(Clone, Debug)]
pub struct FsEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub kind: ItemKind,
    pub size: u64,
    pub modified_ms: u64,
}

#[derive(Clone, Debug)]
pub struct DirListing {
    pub path: PathBuf,
    pub entries: Vec<FsEntry>,
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ListStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ScanStatus {
    #[default]
    Idle,
    Running {
        files: usize,
        entries: usize,
    },
    Ready {
        files: usize,
        entries: usize,
        partial: bool,
        errors: Vec<String>,
    },
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserPreferences {
    pub version: u32,
    pub sample_roots: Vec<PathBuf>,
    pub favourites: Vec<PathBuf>,
    pub recents: Vec<PathBuf>,
    pub last_folder: Option<PathBuf>,
    pub query: BrowserQuery,
    pub volume: f32,
    pub cache: Vec<BrowserItem>,
}

impl Default for BrowserPreferences {
    fn default() -> Self {
        Self {
            version: PREFS_VERSION,
            sample_roots: Vec::new(),
            favourites: Vec::new(),
            recents: Vec::new(),
            last_folder: None,
            query: BrowserQuery::default(),
            volume: 0.8,
            cache: Vec::new(),
        }
    }
}

struct ListTask {
    generation: u64,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<DirListing, String>>,
    handle: Option<JoinHandle<()>>,
}

struct ScanTask {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<ScanEvent>,
    handle: Option<JoinHandle<()>>,
}

enum ScanEvent {
    Batch {
        generation: u64,
        items: Vec<BrowserItem>,
        files: usize,
        entries: usize,
    },
    Finished {
        generation: u64,
        files: usize,
        entries: usize,
        partial: bool,
        cancelled: bool,
        errors: Vec<String>,
    },
}

/// Persistent browser locations plus the indexed library snapshot.
pub struct BrowserLibrary {
    config_dir: PathBuf,
    prefs: BrowserPreferences,
    prefs_tx: Option<mpsc::Sender<BrowserPreferences>>,
    prefs_worker: Option<JoinHandle<()>>,
    current_folder: PathBuf,
    listing: Option<DirListing>,
    list_status: ListStatus,
    list_task: Option<ListTask>,
    list_generation: u64,
    items: Vec<BrowserItem>,
    scan_status: ScanStatus,
    scan_task: Option<ScanTask>,
    scan_generation: u64,
}

impl BrowserLibrary {
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        let config_dir = config_dir.into();
        let prefs = load_preferences(&config_dir);
        let (prefs_tx, rx) = mpsc::channel::<BrowserPreferences>();
        let writer_dir = config_dir.clone();
        let prefs_worker = std::thread::Builder::new()
            .name("rune-browser-prefs".into())
            .spawn(move || preferences_writer(writer_dir, rx))
            .ok();
        let current_folder = prefs
            .last_folder
            .clone()
            .or_else(home_dir)
            .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }));
        let items = prefs.cache.clone();
        let scan_status = if items.is_empty() {
            ScanStatus::Idle
        } else {
            ScanStatus::Ready {
                files: items.len(),
                entries: items.len(),
                partial: true,
                errors: vec!["restored persisted index snapshot; rescan to refresh".into()],
            }
        };
        let mut library = Self {
            config_dir,
            prefs,
            prefs_tx: Some(prefs_tx),
            prefs_worker,
            current_folder,
            listing: None,
            list_status: ListStatus::Idle,
            list_task: None,
            list_generation: 0,
            items,
            scan_status,
            scan_task: None,
            scan_generation: 0,
        };
        library.refresh();
        library
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn preferences(&self) -> &BrowserPreferences {
        &self.prefs
    }

    pub fn current_folder(&self) -> &Path {
        &self.current_folder
    }

    pub fn listing(&self) -> Option<&DirListing> {
        self.listing.as_ref()
    }

    pub fn list_status(&self) -> &ListStatus {
        &self.list_status
    }

    pub fn items(&self) -> &[BrowserItem] {
        &self.items
    }

    pub fn scan_status(&self) -> &ScanStatus {
        &self.scan_status
    }

    /// Size/mtime already collected by directory or library workers, without
    /// performing filesystem I/O in the caller.
    pub fn file_stamp(&self, path: &Path) -> Option<(u64, u64)> {
        self.items
            .iter()
            .find(|item| item.path == path)
            .map(|item| (item.size, item.modified_ms))
            .or_else(|| {
                self.listing.as_ref().and_then(|listing| {
                    listing
                        .entries
                        .iter()
                        .find(|entry| entry.path == path)
                        .map(|entry| (entry.size, entry.modified_ms))
                })
            })
    }

    pub fn is_scanning(&self) -> bool {
        matches!(self.scan_status, ScanStatus::Running { .. })
    }

    pub fn query<'a>(&'a self, text: &str, query: &BrowserQuery) -> Vec<&'a BrowserItem> {
        let mut items: Vec<_> = self
            .items
            .iter()
            .filter(|item| query.matches(item, text))
            .collect();
        sort_refs(&mut items, query.sort, query.ascending);
        items
    }

    pub fn navigate_to(&mut self, path: impl Into<PathBuf>) {
        let path = clean_path(path.into());
        if self.current_folder != path {
            self.current_folder = path.clone();
            self.prefs.last_folder = Some(path.clone());
            push_unique_front(&mut self.prefs.recents, path, RECENT_LIMIT);
            self.save_preferences();
        }
        self.refresh();
    }

    pub fn navigate_up(&mut self) {
        if let Some(parent) = self.current_folder.parent().map(Path::to_path_buf) {
            self.navigate_to(parent);
        }
    }

    pub fn refresh(&mut self) {
        self.list_generation = self.list_generation.wrapping_add(1).max(1);
        if let Some(old) = self.list_task.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        let generation = self.list_generation;
        let path = self.current_folder.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("rune-browser-list".into())
            .spawn(move || {
                let result = list_dir(&path, &worker_cancel);
                let _ = tx.send(result);
            })
            .ok();
        self.list_task = Some(ListTask {
            generation,
            cancel,
            rx,
            handle,
        });
        self.list_status = ListStatus::Loading;
    }

    pub fn add_sample_root(&mut self, path: impl Into<PathBuf>) {
        let path = clean_path(path.into());
        if !self.prefs.sample_roots.contains(&path) {
            self.prefs.sample_roots.push(path);
            self.save_preferences();
        }
    }

    pub fn remove_sample_root(&mut self, path: &Path) {
        if self.prefs.sample_roots.iter().any(|p| p == path) {
            self.prefs.sample_roots.retain(|p| p != path);
            self.save_preferences();
        }
    }

    pub fn toggle_favourite(&mut self, path: impl Into<PathBuf>) {
        let path = clean_path(path.into());
        if let Some(index) = self.prefs.favourites.iter().position(|p| *p == path) {
            self.prefs.favourites.remove(index);
        } else {
            self.prefs.favourites.push(path);
            self.prefs.favourites.sort();
        }
        self.save_preferences();
    }

    pub fn is_favourite(&self, path: &Path) -> bool {
        self.prefs.favourites.iter().any(|p| p == path)
    }

    pub fn set_query_options(&mut self, query: BrowserQuery, volume: f32) {
        if self.prefs.query != query || (self.prefs.volume - volume).abs() > f32::EPSILON {
            self.prefs.query = query;
            self.prefs.volume = volume.clamp(0.0, 1.0);
            self.save_preferences();
        }
    }

    pub fn start_scan(&mut self) {
        self.cancel_scan();
        self.scan_generation = self.scan_generation.wrapping_add(1).max(1);
        let generation = self.scan_generation;
        self.items.clear();
        let roots = self.prefs.sample_roots.clone();
        let cache = self
            .prefs
            .cache
            .iter()
            .map(|item| (item.path.clone(), item.clone()))
            .collect();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("rune-browser-scan".into())
            .spawn(move || scan_roots(generation, roots, cache, worker_cancel, tx))
            .ok();
        if handle.is_none() {
            self.scan_status = ScanStatus::Ready {
                files: 0,
                entries: 0,
                partial: true,
                errors: vec!["could not start scan worker".into()],
            };
            return;
        }
        self.scan_task = Some(ScanTask { cancel, rx, handle });
        self.scan_status = ScanStatus::Running {
            files: 0,
            entries: 0,
        };
    }

    pub fn cancel_scan(&mut self) {
        if let Some(task) = self.scan_task.take() {
            task.cancel.store(true, Ordering::Relaxed);
            if matches!(self.scan_status, ScanStatus::Running { .. }) {
                self.scan_status = ScanStatus::Cancelled;
            }
        }
    }

    /// Collect worker results. Returns whether visible browser state changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(task) = &mut self.list_task {
            match task.rx.try_recv() {
                Ok(result) => {
                    if task.generation == self.list_generation {
                        match result {
                            Ok(listing) => {
                                self.listing = Some(listing);
                                self.list_status = ListStatus::Ready;
                            }
                            Err(error) => {
                                self.listing = None;
                                self.list_status = ListStatus::Failed(error);
                            }
                        }
                        changed = true;
                    }
                    if let Some(handle) = task.handle.take()
                        && handle.is_finished()
                    {
                        let _ = handle.join();
                    }
                    self.list_task = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.list_status = ListStatus::Failed("directory worker stopped".into());
                    self.list_task = None;
                    changed = true;
                }
            }
        }

        let mut finish_scan = false;
        let mut finished_items = None;
        if let Some(task) = &mut self.scan_task {
            loop {
                match task.rx.try_recv() {
                    Ok(ScanEvent::Batch {
                        generation,
                        items,
                        files,
                        entries,
                    }) if generation == self.scan_generation => {
                        self.items.extend(items);
                        self.scan_status = ScanStatus::Running { files, entries };
                        changed = true;
                    }
                    Ok(ScanEvent::Finished {
                        generation,
                        files,
                        entries,
                        partial,
                        cancelled,
                        errors,
                    }) if generation == self.scan_generation => {
                        self.scan_status = if cancelled {
                            ScanStatus::Cancelled
                        } else {
                            ScanStatus::Ready {
                                files,
                                entries,
                                partial,
                                errors,
                            }
                        };
                        finished_items = Some(self.items.clone());
                        finish_scan = true;
                        changed = true;
                        break;
                    }
                    Ok(_) => {}
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        if matches!(self.scan_status, ScanStatus::Running { .. }) {
                            self.scan_status = ScanStatus::Ready {
                                files: self.items.len(),
                                entries: self.items.len(),
                                partial: true,
                                errors: vec!["scan worker stopped unexpectedly".into()],
                            };
                        }
                        finish_scan = true;
                        changed = true;
                        break;
                    }
                }
            }
            if finish_scan && let Some(handle) = task.handle.take() {
                let _ = handle.join();
            }
        }
        if finish_scan {
            self.scan_task = None;
        }
        if let Some(items) = finished_items {
            self.prefs.cache = items;
            self.save_preferences();
        }
        changed
    }

    fn save_preferences(&self) {
        if let Some(tx) = &self.prefs_tx {
            let _ = tx.send(self.prefs.clone());
        }
    }
}

impl Drop for BrowserLibrary {
    fn drop(&mut self) {
        if let Some(task) = self.scan_task.take() {
            task.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(task) = self.list_task.take() {
            task.cancel.store(true, Ordering::Relaxed);
        }
        drop(self.prefs_tx.take());
        if let Some(worker) = self.prefs_worker.take() {
            let _ = worker.join();
        }
    }
}

fn sort_refs(items: &mut Vec<&BrowserItem>, key: SortKey, ascending: bool) {
    items.sort_by(|a, b| {
        let order = match key {
            SortKey::Name => {
                compare_case_insensitive(&a.name, &b.name).then_with(|| a.path.cmp(&b.path))
            }
            SortKey::Path => a.path.cmp(&b.path),
            SortKey::Size => a.size.cmp(&b.size).then_with(|| a.name.cmp(&b.name)),
            SortKey::Type => kind_rank(a.kind)
                .cmp(&kind_rank(b.kind))
                .then_with(|| a.name.cmp(&b.name)),
            SortKey::Length => {
                option_cmp(a.duration_seconds, b.duration_seconds).then_with(|| a.name.cmp(&b.name))
            }
            SortKey::Bpm => option_cmp(a.bpm, b.bpm).then_with(|| a.name.cmp(&b.name)),
        };
        if ascending { order } else { order.reverse() }
    });
}

fn compare_case_insensitive(a: &str, b: &str) -> std::cmp::Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

fn kind_rank(kind: ItemKind) -> u8 {
    match kind {
        ItemKind::Audio => 0,
        ItemKind::Midi => 1,
        ItemKind::Project => 2,
        ItemKind::Other => 3,
    }
}

fn option_cmp<T: PartialOrd>(a: Option<T>, b: Option<T>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

pub fn is_audio_extension(extension: &str) -> bool {
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "wav" | "wave" | "aif" | "aiff" | "aifc" | "flac" | "mp3" | "ogg" | "oga"
    )
}

fn kind_for(path: &Path) -> ItemKind {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if is_audio_extension(&extension) {
        ItemKind::Audio
    } else if matches!(extension.as_str(), "mid" | "midi") {
        ItemKind::Midi
    } else if matches!(extension.as_str(), "rizz" | "json") {
        ItemKind::Project
    } else {
        ItemKind::Other
    }
}

/// Search normalization keeps `#` (key accidentals) and `:` (scoped query
/// terms like `key:f#`); every other non-alphanumeric becomes a word break.
pub fn normalize(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '#' || c == ':' {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Filename/category metadata extraction is the shared rizz-vm catalogue
/// semantics: `catalog::file` parses BPM (20-999 range, `NNbpm` affixes),
/// musical keys (Unicode accidentals normalized, ambiguous multi-key names
/// rejected), and Loop/Kit/Sample categorization from the path relative to
/// the scan root. Rune's OneShot category then derives from the shared
/// unpitchedness judgment (`tuning` -> Unpitched): percussive filenames and
/// kit folders are one-shots, everything else stays a plain sample.
struct NameMetadata {
    category: Category,
    bpm: Option<f64>,
    key: Option<String>,
    genre: String,
    character: String,
}

fn metadata_from_path(path: &Path, root: &Path) -> NameMetadata {
    let relative = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned();
    let absolute = path.to_string_lossy().into_owned();
    let fallback = |key, bpm| NameMetadata {
        category: Category::Sample,
        bpm,
        key,
        genre: String::new(),
        character: String::new(),
    };
    let Some(sample) = rizz_vm::browser::catalog::file(&absolute, &relative, false) else {
        return fallback(None, None);
    };
    let category = if sample.category == "Loops" {
        Category::Loop
    } else if rizz_vm::browser::audition::tuning(&sample, 60)
        == rizz_vm::browser::audition::Tuning::Unpitched
    {
        Category::OneShot
    } else {
        Category::Sample
    };
    NameMetadata {
        category,
        bpm: sample.bpm,
        key: (!sample.key.is_empty()).then_some(sample.key),
        genre: sample.genre,
        character: sample.character,
    }
}

fn file_time_ms(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as u64)
}

fn make_item(path: PathBuf, metadata: &fs::Metadata, root: &Path) -> BrowserItem {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let directory = path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let kind = kind_for(&path);
    let metadata_extract = metadata_from_path(&path, root);
    let (category, bpm, key) = (
        metadata_extract.category,
        metadata_extract.bpm,
        metadata_extract.key,
    );
    let mut item = BrowserItem {
        path,
        name,
        directory,
        extension,
        kind,
        category,
        size: metadata.len(),
        modified_ms: file_time_ms(metadata),
        duration_seconds: None,
        sample_rate: None,
        channels: None,
        bpm,
        key,
        genre: metadata_extract.genre,
        character: metadata_extract.character,
        tags: Vec::new(),
        search: String::new(),
    };
    if kind == ItemKind::Audio
        && let Some(probe) = probe_audio(&item.path)
    {
        item.duration_seconds = Some(probe.duration_seconds);
        item.sample_rate = Some(probe.sample_rate);
        item.channels = Some(probe.channels);
    }
    item.search = normalize(
        &format!(
            "{} {} {} {}",
            item.name,
            item.directory,
            item.extension,
            item.key.as_deref().unwrap_or_default(),
        )
        .replace('♯', "#")
        .replace('♭', "b"),
    );
    item
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Probe {
    duration_seconds: f64,
    sample_rate: u32,
    channels: u16,
}

fn probe_audio(path: &Path) -> Option<Probe> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "wav" | "wave" => probe_wav(path),
        "flac" => probe_flac(path),
        "aif" | "aiff" | "aifc" => probe_aiff(path),
        _ => None,
    }
}

fn probe_wav(path: &Path) -> Option<Probe> {
    let mut file = fs::File::open(path).ok()?;
    let mut riff = [0; 12];
    file.read_exact(&mut riff).ok()?;
    if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" {
        return None;
    }
    let mut format: Option<(u16, u32, u16)> = None;
    let mut data_bytes = None;
    for _ in 0..512 {
        let mut head = [0; 8];
        if file.read_exact(&mut head).is_err() {
            break;
        }
        let len = u64::from(u32::from_le_bytes(head[4..].try_into().ok()?));
        let mut consumed = 0u64;
        match &head[..4] {
            b"fmt " if len >= 16 => {
                let mut fmt = [0; 16];
                file.read_exact(&mut fmt).ok()?;
                consumed = 16;
                let channels = u16::from_le_bytes(fmt[2..4].try_into().ok()?);
                let rate = u32::from_le_bytes(fmt[4..8].try_into().ok()?);
                let align = u16::from_le_bytes(fmt[12..14].try_into().ok()?);
                format = Some((channels.max(1), rate, align.max(1)));
            }
            b"data" => data_bytes = Some(len),
            _ => {}
        }
        let skip = len.saturating_sub(consumed) + len % 2;
        if file.seek(SeekFrom::Current(skip as i64)).is_err() {
            break;
        }
        if format.is_some() && data_bytes.is_some() {
            break;
        }
    }
    let (channels, rate, align) = format?;
    let bytes = data_bytes?;
    let frames = bytes / u64::from(align.max(1));
    (rate > 0 && frames > 0).then_some(Probe {
        duration_seconds: frames as f64 / f64::from(rate),
        sample_rate: rate,
        channels,
    })
}

fn probe_flac(path: &Path) -> Option<Probe> {
    let mut file = fs::File::open(path).ok()?;
    let mut marker = [0; 4];
    file.read_exact(&mut marker).ok()?;
    if &marker != b"fLaC" {
        return None;
    }
    loop {
        let mut head = [0; 4];
        file.read_exact(&mut head).ok()?;
        let kind = head[0] & 0x7f;
        let len = u32::from_be_bytes([0, head[1], head[2], head[3]]) as usize;
        if kind == 0 && len >= 34 {
            let mut data = [0; 34];
            file.read_exact(&mut data).ok()?;
            let packed = u64::from_be_bytes(data[10..18].try_into().ok()?);
            let rate = ((packed >> 44) & 0xf_ffff) as u32;
            let channels = (((packed >> 41) & 0x7) + 1) as u16;
            let frames = packed & 0xf_ffff_ffff;
            return (rate > 0 && frames > 0).then_some(Probe {
                duration_seconds: frames as f64 / f64::from(rate),
                sample_rate: rate,
                channels,
            });
        }
        file.seek(SeekFrom::Current(len as i64)).ok()?;
        if head[0] & 0x80 != 0 {
            return None;
        }
    }
}

fn probe_aiff(path: &Path) -> Option<Probe> {
    let mut file = fs::File::open(path).ok()?;
    let mut form = [0; 12];
    file.read_exact(&mut form).ok()?;
    if &form[..4] != b"FORM" || !matches!(&form[8..], b"AIFF" | b"AIFC") {
        return None;
    }
    for _ in 0..256 {
        let mut head = [0; 8];
        if file.read_exact(&mut head).is_err() {
            return None;
        }
        let len = u32::from_be_bytes(head[4..].try_into().ok()?) as i64;
        if &head[..4] == b"COMM" && len >= 18 {
            let mut comm = [0; 18];
            file.read_exact(&mut comm).ok()?;
            let channels = u16::from_be_bytes(comm[0..2].try_into().ok()?);
            let frames = u32::from_be_bytes(comm[2..6].try_into().ok()?);
            let exponent = u16::from_be_bytes(comm[8..10].try_into().ok()?) as i32;
            let mantissa = u64::from_be_bytes(comm[10..18].try_into().ok()?);
            let rate = if exponent == 0 || mantissa == 0 {
                0.0
            } else {
                (mantissa as f64) * 2f64.powi(exponent - 16383 - 63)
            };
            let rate = rate.round() as u32;
            return (rate > 0 && frames > 0).then_some(Probe {
                duration_seconds: f64::from(frames) / f64::from(rate),
                sample_rate: rate,
                channels,
            });
        }
        file.seek(SeekFrom::Current(len + len % 2)).ok()?;
    }
    None
}

fn list_dir(path: &Path, cancel: &AtomicBool) -> Result<DirListing, String> {
    let read = fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut entries = Vec::new();
    let mut truncated = false;
    for result in read {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        if entries.len() >= MAX_LIST_ENTRIES {
            truncated = true;
            break;
        }
        let Ok(entry) = result else { continue };
        let file_type = entry.file_type().ok();
        if file_type.is_some_and(|t| t.is_symlink()) {
            continue;
        }
        let is_dir = file_type.is_some_and(|t| t.is_dir());
        let meta = entry.metadata().ok();
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push(FsEntry {
            kind: if is_dir {
                ItemKind::Other
            } else {
                kind_for(&path)
            },
            path,
            name,
            is_dir,
            size: meta.as_ref().map_or(0, fs::Metadata::len),
            modified_ms: meta.as_ref().map_or(0, file_time_ms),
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(DirListing {
        path: path.to_path_buf(),
        entries,
        truncated,
    })
}

fn scan_roots(
    generation: u64,
    roots: Vec<PathBuf>,
    cache: HashMap<PathBuf, BrowserItem>,
    cancel: Arc<AtomicBool>,
    tx: mpsc::Sender<ScanEvent>,
) {
    let mut files = 0usize;
    let mut entries_seen = 0usize;
    let mut partial = false;
    let mut errors = Vec::new();
    let mut visited = HashSet::new();
    let mut batch = Vec::new();
    let mut last_send = Instant::now();

    'outer: for root in roots {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let root = root.canonicalize().unwrap_or(root);
        let scan_root = root.clone();
        let mut stack = vec![(root, 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            if cancel.load(Ordering::Relaxed) {
                break 'outer;
            }
            if depth > MAX_DEPTH {
                partial = true;
                continue;
            }
            if entries_seen >= MAX_ENTRIES || files >= MAX_FILES {
                partial = true;
                break 'outer;
            }
            if !visited.insert(dir.clone()) {
                continue;
            }
            let read = match fs::read_dir(&dir) {
                Ok(read) => read,
                Err(e) => {
                    if errors.len() < 8 {
                        errors.push(format!("{}: {e}", dir.display()));
                    }
                    continue;
                }
            };
            for result in read {
                if cancel.load(Ordering::Relaxed) {
                    break 'outer;
                }
                entries_seen += 1;
                if entries_seen >= MAX_ENTRIES || files >= MAX_FILES {
                    partial = true;
                    break 'outer;
                }
                let Ok(entry) = result else { continue };
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_symlink() {
                    continue;
                }
                let path = entry.path();
                if file_type.is_dir() {
                    if depth < MAX_DEPTH {
                        stack.push((path, depth + 1));
                    } else {
                        partial = true;
                    }
                    continue;
                }
                if !file_type.is_file() {
                    continue;
                }
                let kind = kind_for(&path);
                if kind == ItemKind::Other {
                    continue;
                }
                let Ok(meta) = entry.metadata() else { continue };
                let item = match cache.get(&path) {
                    Some(cached)
                        if cached.size == meta.len()
                            && cached.modified_ms == file_time_ms(&meta) =>
                    {
                        cached.clone()
                    }
                    _ => make_item(path, &meta, &scan_root),
                };
                batch.push(item);
                files += 1;
                if batch.len() >= SCAN_BATCH || last_send.elapsed() > Duration::from_millis(80) {
                    if tx
                        .send(ScanEvent::Batch {
                            generation,
                            items: std::mem::take(&mut batch),
                            files,
                            entries: entries_seen,
                        })
                        .is_err()
                    {
                        return;
                    }
                    last_send = Instant::now();
                }
            }
        }
    }
    if !batch.is_empty() {
        let _ = tx.send(ScanEvent::Batch {
            generation,
            items: batch,
            files,
            entries: entries_seen,
        });
    }
    let cancelled = cancel.load(Ordering::Relaxed);
    let _ = tx.send(ScanEvent::Finished {
        generation,
        files,
        entries: entries_seen,
        partial: partial || cancelled,
        cancelled,
        errors,
    });
}

pub fn system_locations() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(home) = home_dir() {
        out.push(home.clone());
        for child in ["Desktop", "Downloads", "Music", "Documents"] {
            out.push(home.join(child));
        }
    }
    out.push(PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }));
    out
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn clean_path(path: PathBuf) -> PathBuf {
    if path.as_os_str().is_empty() {
        home_dir().unwrap_or(path)
    } else {
        path
    }
}

fn push_unique_front(values: &mut Vec<PathBuf>, path: PathBuf, limit: usize) {
    values.retain(|p| *p != path);
    values.insert(0, path);
    values.truncate(limit);
}

fn preferences_path(dir: &Path) -> PathBuf {
    dir.join("browser").join("browser.json")
}

fn load_preferences(dir: &Path) -> BrowserPreferences {
    let path = preferences_path(dir);
    let Ok(bytes) = fs::read(path) else {
        return BrowserPreferences::default();
    };
    let mut prefs: BrowserPreferences = serde_json::from_slice(&bytes).unwrap_or_default();
    if prefs.version != PREFS_VERSION {
        prefs = BrowserPreferences::default();
    }
    prefs
}

fn preferences_writer(dir: PathBuf, rx: mpsc::Receiver<BrowserPreferences>) {
    while let Ok(mut prefs) = rx.recv() {
        while let Ok(newer) = rx.try_recv() {
            prefs = newer;
        }
        let path = preferences_path(&dir);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let Ok(bytes) = serde_json::to_vec(&prefs) else {
            continue;
        };
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, bytes).is_ok() {
            // `std::fs::rename` replaces an existing target on supported desktop
            // platforms; removing first would create an unnecessary crash gap.
            let _ = fs::rename(&tmp, &path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_metadata_uses_shared_catalogue_semantics() {
        let root = Path::new("/library");
        let extract = |relative: &str| metadata_from_path(&root.join(relative), root);
        // Shared extraction: BPM affixes, ASCII and Unicode keys, loop words.
        let meta = extract("Night Pad 128bpm C#m loop.wav");
        assert_eq!(meta.category, Category::Loop);
        assert_eq!(meta.bpm, Some(128.0));
        assert_eq!(meta.key.as_deref(), Some("C#m"));
        // Percussive filenames are one-shots through the shared unpitchedness
        // judgment, even without any Rune-specific token list.
        assert_eq!(extract("Snare hit 03.wav").category, Category::OneShot);
        // Kit folders route through the shared Kits category to one-shots;
        // note the shared model matches whole words: "Kits" qualifies, a
        // pluralized "Kicks" directory does not - consistent everywhere.
        assert_eq!(extract("Kits/Deep 808.wav").category, Category::OneShot);
        assert_eq!(
            extract("Snare/Kicks Deep 808.wav").category,
            Category::OneShot
        );
        // Loop categorization comes from the path, not only the file name.
        assert_eq!(extract("Loops/Atmos Texture.wav").category, Category::Loop);
        // Unicode accidentals survive; ambiguous multi-key names drop the key.
        assert_eq!(
            extract("Pads/95bpm Bbm Glass loop.wav").key.as_deref(),
            Some("Bbm")
        );
        assert_eq!(extract("Pads/Cm Fm Gm ambiguous.wav").key, None);
        // The shared BPM window is wider than the legacy 40-240 clamp.
        assert_eq!(extract("75bpm half-time loop.wav").bpm, Some(75.0));
        // A pithed but keyless file stays an uncategorized sample, not a one-shot.
        assert_eq!(extract("Pads/Atmos Pad.wav").category, Category::Sample);
    }

    #[test]
    fn query_filters_and_sorts() {
        let mut item = BrowserItem {
            path: PathBuf::from("/samples/kick 90bpm.wav"),
            name: "kick 90bpm.wav".into(),
            directory: "/samples".into(),
            extension: "wav".into(),
            kind: ItemKind::Audio,
            category: Category::OneShot,
            size: 12,
            duration_seconds: Some(1.0),
            bpm: Some(90.0),
            search: normalize("kick 90bpm /samples wav"),
            ..Default::default()
        };
        item.tags.push("kick".into());
        let query = BrowserQuery {
            type_filter: TypeFilter::OneShots,
            length_filter: LengthFilter::UnderTen,
            bpm_filter: BpmFilter::Under100,
            ..Default::default()
        };
        assert!(query.matches(&item, "kick"));
        assert!(!query.matches(&item, "missing"));
        let mut items = vec![&item];
        sort_refs(&mut items, SortKey::Size, true);
        assert_eq!(items[0].size, 12);
    }

    #[test]
    fn scoped_query_terms_use_shared_catalogue_semantics() {
        let item =
            |name: &str, key: &str, category: Category, genre: &str, character: &str| BrowserItem {
                path: PathBuf::from(format!("/library/{name}")),
                name: name.into(),
                directory: "/library".into(),
                extension: "wav".into(),
                kind: ItemKind::Audio,
                category,
                bpm: Some(128.0),
                key: (!key.is_empty()).then(|| key.to_owned()),
                genre: genre.into(),
                character: character.into(),
                search: normalize(&format!("{name} /library wav {key}")),
                ..Default::default()
            };
        let query = BrowserQuery::default();
        let pad = item(
            "glass pad 128bpm.wav",
            "F#m",
            Category::Loop,
            "ambient",
            "wide warm",
        );
        // key:/genre:/character: match as word sets, case-insensitively.
        assert!(query.matches(&pad, "key:f#m"));
        assert!(query.matches(&pad, "key:F#M"));
        assert!(query.matches(&pad, "genre:ambient"));
        assert!(query.matches(&pad, "character:wide"));
        assert!(query.matches(&pad, "character:warm"));
        // Word-set semantics are exact-word, not substring.
        assert!(!query.matches(&pad, "key:f"));
        assert!(!query.matches(&pad, "key:f#"));
        assert!(!query.matches(&pad, "genre:ambi"));
        // Unicode accidentals in the query normalize onto ASCII keys.
        assert!(query.matches(&pad, "key:f♯m"));
        // type: maps onto kind and category, plurals strip.
        assert!(query.matches(&pad, "type:loop"));
        assert!(query.matches(&pad, "type:loops"));
        assert!(query.matches(&pad, "type:audio"));
        assert!(!query.matches(&pad, "type:oneshot"));
        let snare = item("snare hit.wav", "", Category::OneShot, "", "");
        assert!(query.matches(&snare, "type:oneshot"));
        assert!(query.matches(&snare, "type:oneshots"));
        // Scoped terms compose conjunctively with free text.
        assert!(query.matches(&pad, "glass key:f#m genre:ambient"));
        assert!(!query.matches(&pad, "glass key:f#m genre:techno"));
        // Unknown fields fall back to corpus containment, exactly like the
        // shared matcher - they never silently match everything.
        assert!(!query.matches(&pad, "bogusfield:glass"));
        // Facet-less items simply do not match facet terms.
        assert!(!query.matches(&snare, "genre:ambient"));
    }

    #[test]
    fn scan_populates_facets_from_the_shared_model() {
        let root = Path::new("/library");
        let meta = metadata_from_path(
            &root.join("Loops/ambient dusty glass 128bpm loop.wav"),
            root,
        );
        assert_eq!(meta.category, Category::Loop);
        assert!(meta.genre.split_whitespace().any(|w| w == "ambient"));
        assert!(meta.character.split_whitespace().any(|w| w == "dusty"));
    }

    fn write_test_wav(path: &Path, frames: usize) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..frames {
            let sample = ((i as f32 / 32.0).sin() * 8_000.0) as i16;
            writer.write_sample(sample).unwrap();
            writer.write_sample(-sample).unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn generated_corpus_scans_incrementally_and_tolerates_corrupt_files() {
        let base = std::env::temp_dir().join(format!(
            "rune-browser-index-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let samples = base.join("samples");
        fs::create_dir_all(samples.join("nested")).unwrap();
        let wav = samples.join("nested/Kick 128bpm Cm loop.wav");
        write_test_wav(&wav, 4_410);
        fs::write(samples.join("broken.wav"), b"not a riff file").unwrap();
        fs::write(samples.join("notes.txt"), b"not indexed as audio").unwrap();

        let mut library = BrowserLibrary::new(base.join("config"));
        library.add_sample_root(&samples);
        library.start_scan();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            library.poll();
            if matches!(library.scan_status(), ScanStatus::Ready { .. }) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            matches!(library.scan_status(), ScanStatus::Ready { .. }),
            "scan did not finish: {:?}",
            library.scan_status()
        );
        let canonical_wav = wav.canonicalize().unwrap();
        let item = library
            .items()
            .iter()
            .find(|item| item.path == canonical_wav)
            .unwrap()
            .clone();
        assert_eq!(item.kind, ItemKind::Audio);
        assert_eq!(item.category, Category::Loop);
        assert_eq!(item.bpm, Some(128.0));
        assert_eq!(item.key.as_deref(), Some("Cm"));
        assert_eq!(item.sample_rate, Some(44_100));
        assert_eq!(item.channels, Some(2));
        assert!((item.duration_seconds.unwrap() - 0.1).abs() < 0.01);
        let broken = library
            .items()
            .iter()
            .find(|item| item.name == "broken.wav")
            .unwrap();
        assert_eq!(broken.kind, ItemKind::Audio);
        assert_eq!(broken.duration_seconds, None);
        assert!(
            library
                .query(
                    "128bpm",
                    &BrowserQuery {
                        type_filter: TypeFilter::Loops,
                        ..Default::default()
                    }
                )
                .iter()
                .any(|item| item.path == canonical_wav)
        );
        drop(library);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn scan_worker_honours_cancellation_before_io() {
        let base = std::env::temp_dir().join(format!(
            "rune-browser-cancel-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&base).unwrap();
        let cancel = Arc::new(AtomicBool::new(true));
        let (tx, rx) = mpsc::channel();
        scan_roots(7, vec![base.clone()], HashMap::new(), cancel, tx);
        let events: Vec<_> = rx.into_iter().collect();
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, ScanEvent::Batch { .. }))
        );
        assert!(events.iter().any(|event| matches!(
            event,
            ScanEvent::Finished {
                generation: 7,
                files: 0,
                cancelled: true,
                ..
            }
        )));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn preferences_flush_latest_state_before_drop_returns() {
        let base = std::env::temp_dir().join(format!(
            "rune-browser-prefs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let config = base.join("config");
        let root = base.join("samples");
        fs::create_dir_all(&root).unwrap();
        {
            let mut library = BrowserLibrary::new(&config);
            library.add_sample_root(&root);
            library.toggle_favourite(&root);
        }
        let prefs = load_preferences(&config);
        assert_eq!(prefs.sample_roots, vec![root.clone()]);
        assert_eq!(prefs.favourites, vec![root]);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn preferences_round_trip() {
        let prefs = BrowserPreferences {
            sample_roots: vec![PathBuf::from("/samples")],
            favourites: vec![PathBuf::from("/favourite")],
            recents: vec![PathBuf::from("/recent")],
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&prefs).unwrap();
        let back: BrowserPreferences = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back.sample_roots, prefs.sample_roots);
        assert_eq!(back.favourites, prefs.favourites);
    }
}
