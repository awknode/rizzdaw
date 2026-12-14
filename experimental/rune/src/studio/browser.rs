//! Production filesystem, sample-library and project-media browser.
//!
//! The view is a thin shell over `BrowserLibrary` and `BrowserPreview`: filesystem
//! enumeration, recursive indexing, waveform decode, peak construction and import
//! decoding all run on bounded workers owned by the controller layer. Rows are
//! virtualized, in-app drags carry typed file payloads, and corrupt or unreadable
//! files are shown as row/preview errors rather than aborting the browser.

use super::{Palette, Studio};
use rizz_core::{MediaId, MediaRef};
use rizzdaw_rune::controller::{
    BrowserImportPoll,
    browser_index::{
        self, BpmFilter, BrowserItem, BrowserLibrary, BrowserQuery, Category, FsEntry, ItemKind,
        LengthFilter, ListStatus, ScanStatus, SortKey, TypeFilter,
    },
    browser_preview::{BrowserPreview, PreviewData, PreviewStatus},
};
use rune::{
    El, FileDialogOptions, ScrollSpec, Shape, TextEdit, TextStyle, Tx, canvas, col, el, row,
    text_input,
};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Files,
    Library,
    Project,
}

/// Typed in-app payload carried by browser rows.
#[derive(Clone, Debug)]
pub struct BrowserFileDrag {
    pub path: PathBuf,
}

/// Where a browser import is intended to be used. Direct pad mapping is not yet
/// exposed by the sampler controller, so sampler drops currently place the source
/// on the relevant track where it can immediately be sliced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportDestination {
    #[default]
    Arrange,
    SelectedTrack,
    Sampler,
}

pub struct State {
    core: BrowserLibrary,
    preview: BrowserPreview,
    search: TextEdit,
    mode: Mode,
    query: BrowserQuery,
    row_scroll: Rc<Cell<f32>>,
    row_height: Cell<f32>,
    polled_row: isize,
    selected_path: Option<PathBuf>,
    selected_media: Option<MediaId>,
    import_destination: ImportDestination,
}

impl State {
    pub fn new(config_dir: &Path) -> Self {
        let core = BrowserLibrary::new(config_dir);
        let preview = BrowserPreview::new(config_dir.join("browser"));
        let query = core.preferences().query.clone();
        let volume = core.preferences().volume;
        let mut state = Self {
            core,
            preview,
            search: TextEdit::default(),
            mode: Mode::Files,
            query,
            row_scroll: Rc::new(Cell::new(0.0)),
            row_height: Cell::new(32.0),
            polled_row: 0,
            selected_path: None,
            selected_media: None,
            import_destination: ImportDestination::Arrange,
        };
        state.preview.set_volume(volume);
        if !state.core.preferences().sample_roots.is_empty() {
            state.core.start_scan();
        }
        state
    }
}

#[derive(Clone, Debug)]
struct Row {
    path: PathBuf,
    name: String,
    directory: String,
    extension: String,
    kind: ItemKind,
    size: u64,
    modified_ms: u64,
    duration_seconds: Option<f64>,
    bpm: Option<f64>,
    musical_key: Option<String>,
    is_dir: bool,
    media: Option<MediaId>,
}

impl Row {
    fn audio(&self) -> bool {
        !self.is_dir && self.kind == ItemKind::Audio
    }
}

fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    format!(
        "{}…",
        text.chars().take(max.saturating_sub(1)).collect::<String>()
    )
}

fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\")
        .map(str::to_owned)
        .unwrap_or(text)
}

fn path_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| path.display().to_string())
}

fn format_size(size: u64) -> String {
    if size >= 1 << 30 {
        format!("{:.1} GB", size as f64 / f64::from(1u32 << 30))
    } else if size >= 1 << 20 {
        format!("{:.1} MB", size as f64 / f64::from(1u32 << 20))
    } else if size >= 1024 {
        format!("{:.1} KB", size as f64 / 1024.0)
    } else {
        format!("{size} B")
    }
}

fn format_duration(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds else {
        return "—".into();
    };
    let total = seconds.max(0.0).round() as u64;
    if total >= 60 {
        format!("{}:{:02}", total / 60, total % 60)
    } else {
        format!("{seconds:.1}s")
    }
}

fn persist_query(s: &mut Studio) {
    let query = s.browser.query.clone();
    let volume = s.browser.preview.volume();
    s.browser.core.set_query_options(query, volume);
}

fn item_row(item: &BrowserItem) -> Row {
    Row {
        path: item.path.clone(),
        name: item.name.clone(),
        directory: display_path(Path::new(&item.directory)),
        extension: item.extension.clone(),
        kind: item.kind,
        size: item.size,
        modified_ms: item.modified_ms,
        duration_seconds: item.duration_seconds,
        bpm: item.bpm,
        musical_key: item.key.clone(),
        is_dir: false,
        media: None,
    }
}

fn entry_matches(entry: &FsEntry, text: &str, query: &BrowserQuery) -> bool {
    if entry.is_dir {
        return true;
    }
    let tags = browser_index::normalize(&entry.name)
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let item = BrowserItem {
        path: entry.path.clone(),
        name: entry.name.clone(),
        directory: entry.path.parent().map(display_path).unwrap_or_default(),
        extension: entry
            .path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_lowercase(),
        kind: entry.kind,
        category: Category::Sample,
        size: entry.size,
        modified_ms: entry.modified_ms,
        duration_seconds: None,
        sample_rate: None,
        channels: None,
        bpm: None,
        key: None,
        search: browser_index::normalize(&format!("{} {}", entry.name, entry.path.display())),
        tags,
    };
    query.matches(&item, text)
}

fn entry_row(entry: &FsEntry) -> Row {
    Row {
        path: entry.path.clone(),
        name: entry.name.clone(),
        directory: entry.path.parent().map(display_path).unwrap_or_default(),
        extension: if entry.is_dir {
            "folder".into()
        } else {
            entry
                .path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_lowercase()
        },
        kind: entry.kind,
        size: entry.size,
        modified_ms: entry.modified_ms,
        duration_seconds: None,
        bpm: None,
        musical_key: None,
        is_dir: entry.is_dir,
        media: None,
    }
}

fn project_row(media: &MediaRef) -> Row {
    let path = PathBuf::from(media.path_absolute());
    Row {
        name: path_name(&path),
        directory: media
            .path_relative()
            .unwrap_or(media.path_absolute())
            .rsplit(['/', '\\'])
            .nth(1)
            .unwrap_or("Project media")
            .to_owned(),
        extension: Path::new(media.path_absolute())
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_lowercase(),
        kind: ItemKind::Audio,
        size: media.length_frames() * u64::from(media.channels()) * 4,
        modified_ms: 0,
        duration_seconds: Some(media.length_frames() as f64 / f64::from(media.native_rate())),
        bpm: None,
        musical_key: None,
        is_dir: false,
        media: Some(media.id()),
        path,
    }
}

fn project_matches(media: &MediaRef, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let path = Path::new(media.path_absolute());
    let haystack = browser_index::normalize(&format!("{} {}", path_name(path), path.display()));
    needle
        .split_whitespace()
        .all(|token| haystack.contains(token))
}

fn compare_case_insensitive(a: &str, b: &str) -> std::cmp::Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

fn compare_entries(a: &FsEntry, b: &FsEntry, query: &BrowserQuery) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.is_dir != b.is_dir {
        return if a.is_dir {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    let ordering = match query.sort {
        SortKey::Name => compare_case_insensitive(&a.name, &b.name),
        SortKey::Path => a.path.cmp(&b.path),
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Type => a
            .path
            .extension()
            .cmp(&b.path.extension())
            .then_with(|| a.name.cmp(&b.name)),
        SortKey::Length | SortKey::Bpm => compare_case_insensitive(&a.name, &b.name),
    }
    .then_with(|| compare_case_insensitive(&a.name, &b.name));
    if query.ascending {
        ordering
    } else {
        ordering.reverse()
    }
}

fn compare_rows(a: &Row, b: &Row, query: &BrowserQuery) -> std::cmp::Ordering {
    let ordering = match query.sort {
        SortKey::Name => compare_case_insensitive(&a.name, &b.name),
        SortKey::Path => a.path.cmp(&b.path),
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Type => a
            .extension
            .cmp(&b.extension)
            .then_with(|| compare_case_insensitive(&a.name, &b.name)),
        SortKey::Length => option_cmp(a.duration_seconds, b.duration_seconds)
            .then_with(|| compare_case_insensitive(&a.name, &b.name)),
        SortKey::Bpm => {
            option_cmp(a.bpm, b.bpm).then_with(|| compare_case_insensitive(&a.name, &b.name))
        }
    }
    .then_with(|| compare_case_insensitive(&a.name, &b.name));
    if query.ascending {
        ordering
    } else {
        ordering.reverse()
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

/// Collect only the rows that can intersect the viewport. Filtering and sorting
/// still inspect lightweight metadata, but large libraries do not allocate a UI
/// row for every indexed file on every frame.
fn collect_rows_window(s: &Studio, first: usize, visible: usize) -> (usize, Vec<(usize, Row)>) {
    let text = s.browser.search.text.clone();
    match s.browser.mode {
        Mode::Project => {
            let needle = browser_index::normalize(&text);
            let refs = s
                .song
                .doc()
                .media()
                .values()
                .filter(|media| project_matches(media, &needle))
                .collect::<Vec<_>>();
            let mut rows = refs
                .into_iter()
                .map(|media| project_row(media))
                .collect::<Vec<_>>();
            rows.sort_by(|a, b| compare_rows(a, b, &s.browser.query));
            let total = rows.len();
            let first = first.min(total.saturating_sub(visible));
            let rows = rows
                .into_iter()
                .enumerate()
                .skip(first)
                .take(visible)
                .collect();
            (total, rows)
        }
        Mode::Library => {
            let refs = s.browser.core.query(&text, &s.browser.query);
            let total = refs.len();
            let first = first.min(total.saturating_sub(visible));
            let rows = refs
                .into_iter()
                .enumerate()
                .skip(first)
                .take(visible)
                .map(|(index, item)| (index, item_row(item)))
                .collect();
            (total, rows)
        }
        Mode::Files => {
            let mut refs = s
                .browser
                .core
                .listing()
                .map(|listing| {
                    listing
                        .entries
                        .iter()
                        .filter(|entry| entry_matches(entry, &text, &s.browser.query))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            refs.sort_by(|a, b| compare_entries(a, b, &s.browser.query));
            let total = refs.len();
            let first = first.min(total.saturating_sub(visible));
            let rows = refs
                .into_iter()
                .enumerate()
                .skip(first)
                .take(visible)
                .map(|(index, entry)| (index, entry_row(entry)))
                .collect();
            (total, rows)
        }
    }
}

fn select_row(s: &mut Studio, row: &Row) {
    if row.is_dir {
        s.browser.mode = Mode::Files;
        s.browser.core.navigate_to(row.path.clone());
        s.browser.row_scroll.set(0.0);
        s.browser.polled_row = 0;
        return;
    }
    s.browser.selected_path = Some(row.path.clone());
    s.browser.selected_media = row.media;
    if row.audio() {
        s.browser
            .preview
            .select_with_output(row.path.clone(), row.size, row.modified_ms, !s.null);
    }
}

pub fn start_file_import(
    s: &mut Studio,
    path: &Path,
    lane: Option<usize>,
    tick: i64,
    destination: ImportDestination,
) {
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(browser_index::is_audio_extension)
    {
        s.notice = format!("{} is not a browser audio file", path.display());
        return;
    }
    let mut track = lane.and_then(|lane| s.song.doc().tracks().get(lane).map(|t| t.id()));
    if track.is_none() && destination != ImportDestination::Arrange {
        track = s.song.doc().tracks().get(s.track).map(|track| track.id());
    }
    // A missing lane means a new arrangement lane. Defer its creation to the
    // controller completion so `AddTrack` + `AddMedia` + `AddClip` are one undo
    // entry rather than a synchronous half-created target.
    let creates_track = track.is_none();
    match s
        .song
        .ctl
        .start_browser_import(path, track, tick, Some(s.browser.preview.peak_cache()))
    {
        Ok(()) => {
            let target = match destination {
                ImportDestination::Arrange => "arrangement",
                ImportDestination::SelectedTrack => "selected track",
                ImportDestination::Sampler => "track for slicing",
            };
            s.notice = format!(
                "Importing {} to {target}{}",
                path.display(),
                if creates_track { " on a new track" } else { "" }
            );
        }
        Err(error) => s.notice = format!("Browser import: {error:#}"),
    }
}

pub fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    let mut changed = s.browser.core.poll();
    let row_height = s.browser.row_height.get().max(1.0);
    let row = (s.browser.row_scroll.get() / row_height).floor() as isize;
    if row != s.browser.polled_row {
        s.browser.polled_row = row;
        changed = true;
    }
    changed |= s.browser.preview.poll();
    let auditioning = s.browser.preview.sync_playback(!s.null);
    let import_active = s.song.ctl.browser_import_active();
    match s.song.ctl.poll_browser_import() {
        BrowserImportPoll::None | BrowserImportPoll::Running => {}
        BrowserImportPoll::Finished(Ok(done)) => {
            let location = s
                .song
                .doc()
                .tracks()
                .iter()
                .position(|track| track.id() == done.track)
                .and_then(|track_index| {
                    s.song.doc().tracks()[track_index]
                        .clips()
                        .iter()
                        .position(|clip| clip.id() == done.clip)
                        .map(|clip_index| (track_index, clip_index))
                });
            if let (Some((track_index, clip_index)), Some(peaks)) = (location, done.peaks.clone()) {
                let media = s.song.doc().tracks()[track_index].clips()[clip_index].media();
                s.song.peaks.insert(media, peaks);
            }
            // Reindex after inserting worker-built peaks. This keeps both hit-testing
            // and waveform construction off the interactive import completion path.
            s.song.reindex();
            if let Some((track_index, clip_index)) = location {
                s.select_clip(track_index, clip_index);
            }
            s.notice = format!(
                "Imported {}{}",
                display_path(&done.path),
                if done.created_track {
                    " on a new track"
                } else {
                    ""
                }
            );
            changed = true;
        }
        BrowserImportPoll::Finished(Err(error)) => {
            s.notice = format!("Browser import failed: {error}");
            changed = true;
        }
    }
    if auditioning
        || import_active
        || s.browser.preview.is_busy()
        || s.browser.core.is_scanning()
        || matches!(s.browser.core.list_status(), ListStatus::Loading)
    {
        // Background workers do not wake the app by themselves. Keep a light
        // timer while one is active; idle browsers still draw no frames.
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    if changed {
        tx.instant();
    }
    changed
}

fn mode_button(p: &Palette, mode: Mode, current: Mode, name: &str, width: f32) -> El {
    p.control(
        &format!("browser-mode-{name}"),
        name,
        width,
        mode == current,
        move |s| {
            s.browser.mode = mode;
            s.browser.row_scroll.set(0.0);
            s.browser.polled_row = 0;
        },
    )
}

fn location_button(p: &Palette, key: String, path: PathBuf, width: f32) -> El {
    let name = path_name(&path);
    let audio = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(browser_index::is_audio_extension);
    p.control(&key, &short(&name, 23), width, false, move |_| {})
        .label(format!("Open {}", path.display()))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if audio {
                let (size, modified_ms) = s.browser.core.file_stamp(&path).unwrap_or((0, 0));
                s.browser
                    .preview
                    .select_with_output(path.clone(), size, modified_ms, !s.null);
                s.browser.selected_path = Some(path.clone());
            } else {
                s.browser.mode = Mode::Files;
                s.browser.core.navigate_to(path.clone());
                s.browser.row_scroll.set(0.0);
                s.browser.polled_row = 0;
            }
            tx.instant();
        })
}

fn breadcrumb_segments(path: &Path) -> (bool, Vec<PathBuf>) {
    let mut segments: Vec<PathBuf> = path.ancestors().map(Path::to_path_buf).collect();
    segments.reverse();
    let omitted = segments.len() > 4;
    if omitted {
        let keep_from = segments.len() - 4;
        segments = segments.split_off(keep_from);
    }
    (omitted, segments)
}

fn breadcrumb_width(path: &Path) -> f32 {
    (path_name(path).chars().count() as f32 * 6.5 + 24.).clamp(46., 150.)
}

fn sidebar(s: &Studio, p: &Palette, width: f32, height: f32) -> El {
    let u = p.scale;
    let logical_w = (width / u - 20.).max(120.);
    let mut panel = col()
        .key("browser-sidebar")
        .size(width, height)
        .padding(10. * u)
        .gap(6. * u)
        .fill(p.bg)
        .scroll(ScrollSpec::default())
        .child(p.label("BROWSER", 13., 780., p.accent).h(22. * u))
        .child(
            row()
                .gap(4. * u)
                .h(30. * u)
                .child(mode_button(p, Mode::Files, s.browser.mode, "Files", 58.))
                .child(mode_button(
                    p,
                    Mode::Library,
                    s.browser.mode,
                    "Library",
                    66.,
                ))
                .child(mode_button(
                    p,
                    Mode::Project,
                    s.browser.mode,
                    "Project",
                    66.,
                )),
        )
        .child(p.label("PLACES", 10.5, 760., p.dim).h(18. * u));
    for (index, path) in browser_index::system_locations().into_iter().enumerate() {
        panel = panel.child(location_button(
            p,
            format!("browser-place-{index}"),
            path,
            logical_w,
        ));
    }
    panel = panel.child(p.label("SAMPLE LOCATIONS", 10.5, 760., p.dim).h(18. * u));
    for (index, path) in s
        .browser
        .core
        .preferences()
        .sample_roots
        .iter()
        .cloned()
        .enumerate()
    {
        let remove = path.clone();
        panel = panel.child(
            row()
                .gap(4. * u)
                .h(30. * u)
                .child(location_button(
                    p,
                    format!("browser-root-{index}"),
                    path,
                    logical_w - 36.,
                ))
                .child(
                    p.control(
                        &format!("browser-root-remove-{index}"),
                        "×",
                        28.,
                        false,
                        move |s| {
                            s.browser.core.remove_sample_root(&remove);
                            s.browser.core.start_scan();
                        },
                    )
                    .label("Remove sample location"),
                ),
        );
    }
    panel = panel.child(
        p.control(
            "browser-add-root",
            "Add sample folder…",
            logical_w,
            false,
            |_s| {},
        )
        .on_press(|_s: &mut Studio, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: "Add sample folder".into(),
                ..Default::default()
            };
            tx.open_folder(options, |s: &mut Studio, answer, _| match answer {
                Ok(Some(path)) => {
                    s.browser.core.add_sample_root(path.clone());
                    s.browser.core.navigate_to(path);
                    s.browser.core.start_scan();
                    s.browser.mode = Mode::Library;
                }
                Ok(None) => {}
                Err(error) => s.notice = format!("Add sample folder: {error}"),
            });
        }),
    );
    panel = panel.child(
        row()
            .gap(4. * u)
            .h(30. * u)
            .child(
                p.control(
                    "browser-scan",
                    if s.browser.core.is_scanning() {
                        "Scanning…"
                    } else {
                        "Rescan library"
                    },
                    logical_w - 70.,
                    false,
                    |s| s.browser.core.start_scan(),
                )
                .label("Rebuild the incremental sample index"),
            )
            .child(
                p.control("browser-scan-cancel", "Cancel", 62., false, |s| {
                    s.browser.core.cancel_scan()
                })
                .label("Cancel library scan"),
            ),
    );
    if !s.browser.core.preferences().favourites.is_empty() {
        panel = panel.child(p.label("FAVOURITES", 10.5, 760., p.dim).h(18. * u));
        for (index, path) in s
            .browser
            .core
            .preferences()
            .favourites
            .iter()
            .take(20)
            .cloned()
            .enumerate()
        {
            panel = panel.child(location_button(
                p,
                format!("browser-favourite-{index}"),
                path,
                logical_w,
            ));
        }
    }
    if !s.browser.core.preferences().recents.is_empty() {
        panel = panel.child(p.label("RECENTS", 10.5, 760., p.dim).h(18. * u));
        for (index, path) in s
            .browser
            .core
            .preferences()
            .recents
            .iter()
            .take(10)
            .cloned()
            .enumerate()
        {
            panel = panel.child(location_button(
                p,
                format!("browser-recent-{index}"),
                path,
                logical_w,
            ));
        }
    }
    panel
}

fn cycle_sort(key: SortKey) -> SortKey {
    match key {
        SortKey::Name => SortKey::Path,
        SortKey::Path => SortKey::Size,
        SortKey::Size => SortKey::Type,
        SortKey::Type => SortKey::Length,
        SortKey::Length => SortKey::Bpm,
        SortKey::Bpm => SortKey::Name,
    }
}

fn cycle_type(filter: TypeFilter) -> TypeFilter {
    match filter {
        TypeFilter::Any => TypeFilter::Audio,
        TypeFilter::Audio => TypeFilter::Loops,
        TypeFilter::Loops => TypeFilter::OneShots,
        TypeFilter::OneShots => TypeFilter::Midi,
        TypeFilter::Midi => TypeFilter::Projects,
        TypeFilter::Projects => TypeFilter::Any,
    }
}

fn cycle_length(filter: LengthFilter) -> LengthFilter {
    match filter {
        LengthFilter::Any => LengthFilter::UnderTen,
        LengthFilter::UnderTen => LengthFilter::TenToSixty,
        LengthFilter::TenToSixty => LengthFilter::OverSixty,
        LengthFilter::OverSixty => LengthFilter::Unknown,
        LengthFilter::Unknown => LengthFilter::Any,
    }
}

fn cycle_bpm(filter: BpmFilter) -> BpmFilter {
    match filter {
        BpmFilter::Any => BpmFilter::Under100,
        BpmFilter::Under100 => BpmFilter::Mid,
        BpmFilter::Mid => BpmFilter::Over140,
        BpmFilter::Over140 => BpmFilter::Unknown,
        BpmFilter::Unknown => BpmFilter::Any,
    }
}

fn filter_name(filter: TypeFilter) -> &'static str {
    match filter {
        TypeFilter::Any => "All types",
        TypeFilter::Audio => "Audio",
        TypeFilter::Loops => "Loops",
        TypeFilter::OneShots => "One-shots",
        TypeFilter::Midi => "MIDI",
        TypeFilter::Projects => "Projects",
    }
}

fn length_name(filter: LengthFilter) -> &'static str {
    match filter {
        LengthFilter::Any => "Any length",
        LengthFilter::UnderTen => "< 10 s",
        LengthFilter::TenToSixty => "10–60 s",
        LengthFilter::OverSixty => "> 60 s",
        LengthFilter::Unknown => "Unknown length",
    }
}

fn bpm_name(filter: BpmFilter) -> &'static str {
    match filter {
        BpmFilter::Any => "Any BPM",
        BpmFilter::Under100 => "< 100 BPM",
        BpmFilter::Mid => "100–140 BPM",
        BpmFilter::Over140 => "> 140 BPM",
        BpmFilter::Unknown => "Unknown BPM",
    }
}

fn cycle_key_filter(key: &str) -> String {
    const KEYS: [&str; 25] = [
        "", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B", "Cm", "C#m", "Dm",
        "D#m", "Em", "Fm", "F#m", "Gm", "G#m", "Am", "A#m", "Bm",
    ];
    let index = KEYS
        .iter()
        .position(|candidate| candidate.eq_ignore_ascii_case(key))
        .unwrap_or(0);
    KEYS[(index + 1) % KEYS.len()].to_owned()
}

fn sort_name(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "Name",
        SortKey::Path => "Path",
        SortKey::Size => "Size",
        SortKey::Type => "Type",
        SortKey::Length => "Length",
        SortKey::Bpm => "BPM",
    }
}

fn row_view(s: &Studio, p: &Palette, row: Row, index: usize, y: f32, width: f32) -> El {
    let u = p.scale;
    let selected = s.browser.selected_path.as_ref() == Some(&row.path)
        || (s.browser.selected_media.is_some() && s.browser.selected_media == row.media);
    let text_color = if row.is_dir { p.accent } else { p.ink };
    let name_x = 8. * u;
    let dir_x = width * 0.36;
    let type_x = width * 0.61;
    let size_x = width * 0.70;
    let len_x = width * 0.79;
    let bpm_x = width * 0.87;
    let key_x = width * 0.94;
    let row_height = 32. * u;
    let click = row.clone();
    let double = row.clone();
    let mut element = el()
        .key(format!("browser-row-{index}"))
        .size(width, row_height)
        .absolute(0., y)
        .radius(3. * u)
        .role("button")
        .label(if row.is_dir {
            format!("Open folder {}", row.name)
        } else {
            format!("Select {}", row.name)
        })
        .focusable(true)
        .focus_ring(1., 1., p.accent)
        .fill(if selected { p.grid } else { p.panel })
        .hover_fill(p.grid.alpha(0.75))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            select_row(s, &click);
            tx.instant();
        })
        .on_double_press(move |s: &mut Studio, tx: &mut Tx| {
            if double.audio() {
                let tick = s.position;
                start_file_import(s, &double.path, None, tick, s.browser.import_destination);
                tx.instant();
            }
        })
        .child(
            p.label(
                format!(
                    "{}{}",
                    if row.is_dir { "▸ " } else { "" },
                    short(&row.name, 34)
                ),
                12.,
                if row.is_dir { 720. } else { 560. },
                text_color,
            )
            .absolute(name_x, 7. * u),
        )
        .child(
            p.label(short(&row.directory, 28), 10.5, 480., p.dim)
                .absolute(dir_x, 9. * u),
        )
        .child(
            p.label(short(&row.extension, 8), 10.5, 560., p.dim)
                .absolute(type_x, 9. * u),
        )
        .child(
            p.label(
                if row.is_dir {
                    "—".into()
                } else {
                    format_size(row.size)
                },
                10.5,
                560.,
                p.dim,
            )
            .absolute(size_x, 9. * u),
        )
        .child(
            p.label(format_duration(row.duration_seconds), 10.5, 560., p.dim)
                .absolute(len_x, 9. * u),
        )
        .child(
            p.label(
                row.bpm.map_or("—".into(), |bpm| format!("{bpm:.0}")),
                10.5,
                560.,
                p.dim,
            )
            .absolute(bpm_x, 9. * u),
        )
        .child(
            p.label(
                row.musical_key.clone().unwrap_or_else(|| "—".into()),
                10.5,
                560.,
                p.dim,
            )
            .absolute(key_x, 9. * u),
        );
    if row.audio() {
        element = element.drag_payload(BrowserFileDrag {
            path: row.path.clone(),
        });
    }
    element
}

fn rows_viewport(
    s: &Studio,
    p: &Palette,
    total_rows: usize,
    rows: Vec<(usize, Row)>,
    area: (f32, f32, f32, f32),
) -> El {
    let (x, y, width, height) = area;
    let u = p.scale;
    let row_h = 32. * u;
    let total_h = (total_rows as f32 * row_h).max(height);
    let mut content = el().key("browser-row-content").size(width, total_h);
    for (index, row) in rows {
        content = content.child(row_view(s, p, row, index, index as f32 * row_h, width));
    }
    let scroll_state = s.browser.row_scroll.clone();
    el().key("browser-rows-viewport")
        .size(width, height)
        .absolute(x, y)
        .clip_soft(0.)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |pos| scroll_state.set(pos.offset[1]))
        .child(content)
}

fn draw_waveform(p: &Palette, data: &PreviewData, width: f32, height: f32, position: f64) -> Shape {
    let mut shape = Shape::new();
    shape = shape.rounded_rect([0., 0., width, height], 5. * p.scale, p.bg);
    let mid = height * 0.5;
    shape = shape.rect([0., mid, width, 1.], p.grid.alpha(0.7));
    let pixels = width.max(1.) as usize;
    let frames = data.audio.frames().max(1) as f64;
    let samples_per_pixel = frames / pixels as f64;
    let level_index = data
        .peaks
        .level_for_samples_per_pixel(samples_per_pixel.max(1.0));
    let level = &data.peaks.levels()[level_index];
    let channels = data.peaks.channels() as usize;
    for x in 0..pixels {
        let sample = x as f64 * samples_per_pixel;
        let pair = (sample / level.samples_per_pair() as f64) as usize;
        let Some((lo, hi)) = (0..channels)
            .filter_map(|channel| level.min_max(channel, pair))
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
        else {
            continue;
        };
        if lo == 0.0 && hi == 0.0 {
            continue;
        }
        let top = mid - hi.clamp(-1.0, 1.0) * (mid - 3.0);
        let bottom = mid - lo.clamp(-1.0, 1.0) * (mid - 3.0);
        shape = shape.rect(
            [x as f32, top, 1.0, (bottom - top).max(1.0)],
            p.accent.alpha(0.85),
        );
    }
    if data.truncated {
        shape = shape.rect([width - 3., 0., 3., height], p.accent.alpha(0.35));
    }
    let cursor = (position.clamp(0.0, 1.0) as f32 * width).clamp(0., width - 1.5);
    shape.rect([cursor, 0., 1.5, height], p.ink)
}

fn preview_panel(s: &Studio, p: &Palette, x: f32, width: f32, height: f32) -> El {
    let u = p.scale;
    let inner = width - 24. * u;
    let wave_h = 148. * u;
    let name = s
        .browser
        .preview
        .current()
        .map(|data| path_name(&data.key.path))
        .or_else(|| s.browser.preview.selected_path().map(path_name))
        .unwrap_or_else(|| "No file selected".into());
    let status = match s.browser.preview.status() {
        PreviewStatus::Idle => "Select an audio file".into(),
        PreviewStatus::Loading(progress) => format!("Decoding preview {:.0}%", progress * 100.),
        PreviewStatus::Ready => s
            .browser
            .preview
            .current()
            .map(|data| {
                format!(
                    "{:.1}s · {} Hz · {} ch{}",
                    data.duration_seconds(),
                    data.audio.sample_rate(),
                    data.audio.num_channels(),
                    if data.truncated {
                        " · preview truncated"
                    } else {
                        ""
                    }
                )
            })
            .unwrap_or_else(|| "Ready".into()),
        PreviewStatus::Failed(error) => format!("Preview failed: {}", short(error, 72)),
    };
    let playing = s.browser.preview.is_playing();
    let position = s.browser.preview.position_fraction();
    let mut panel = el()
        .key("browser-preview-panel")
        .size(width, height)
        .absolute(x, 0.)
        .fill(p.bg)
        .child(
            p.label("PREVIEW", 12., 780., p.accent)
                .absolute(12. * u, 12. * u),
        )
        .child(
            p.label(short(&name, 34), 13., 680., p.ink)
                .absolute(12. * u, 38. * u),
        )
        .child(
            p.label(short(&status, 46), 10.5, 520., p.dim)
                .absolute(12. * u, 60. * u),
        );
    if let Some(data) = s.browser.preview.current() {
        let wave = draw_waveform(p, data, inner, wave_h, position);
        panel = panel.child(
            canvas(wave.view_box(inner, wave_h))
                .size(inner, wave_h)
                .absolute(12. * u, 82. * u)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Some(point) = tx.press_point() {
                        let fraction = if inner > 0.0 {
                            f64::from((point.x / inner).clamp(0.0, 1.0))
                        } else {
                            0.0
                        };
                        s.browser.preview.seek_fraction(fraction);
                        tx.instant();
                    }
                })
                .on_drag(move |s: &mut Studio, drag: &mut rune::Drag, tx: &mut Tx| {
                    let fraction = if drag.w > 0.0 {
                        f64::from((drag.x / drag.w).clamp(0.0, 1.0))
                    } else {
                        0.0
                    };
                    s.browser.preview.seek_fraction(fraction);
                    tx.instant();
                }),
        );
    } else {
        panel = panel.child(
            el().size(inner, wave_h)
                .absolute(12. * u, 82. * u)
                .radius(5. * u)
                .fill(p.panel)
                .child(
                    p.label("No waveform", 12., 520., p.dim)
                        .absolute(12. * u, wave_h * 0.45),
                ),
        );
    }
    let controls_y = 244. * u;
    panel = panel
        .child(
            p.control(
                "browser-play",
                if playing { "Stop" } else { "Play" },
                62.,
                playing,
                move |s| s.browser.preview.toggle_playback(!s.null),
            )
            .absolute(12. * u, controls_y),
        )
        .child(
            p.control(
                "browser-loop",
                "Loop",
                56.,
                s.browser.preview.looping(),
                |s| {
                    let looping = !s.browser.preview.looping();
                    s.browser.preview.set_looping(looping);
                },
            )
            .absolute(80. * u, controls_y),
        )
        .child(
            p.control("browser-clear", "Clear", 56., false, |s| {
                s.browser.preview.clear();
                s.browser.selected_path = None;
                s.browser.selected_media = None;
            })
            .absolute(142. * u, controls_y),
        );
    let volume_y = controls_y + 42. * u;
    let volume_w = inner.max(80. * u);
    let volume = s.browser.preview.volume().clamp(0.0, 1.0);
    panel = panel
        .child(
            p.label(format!("Volume {:.0}%", volume * 100.), 10.5, 560., p.dim)
                .absolute(12. * u, volume_y - 18. * u),
        )
        .child(
            el().key("browser-preview-volume")
                .size(volume_w, 14. * u)
                .absolute(12. * u, volume_y)
                .radius(7. * u)
                .fill(p.grid)
                .role("slider")
                .label("Preview volume")
                .focusable(true)
                .on_drag(move |s: &mut Studio, drag: &mut rune::Drag, tx: &mut Tx| {
                    let value = if drag.w > 0.0 {
                        (drag.x / drag.w).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    s.browser.preview.set_volume(value);
                    persist_query(s);
                    tx.instant();
                })
                .child(
                    el().size(volume_w * volume, 14. * u)
                        .radius(7. * u)
                        .fill(p.accent),
                ),
        );
    let destination_y = volume_y + 36. * u;
    panel = panel
        .child(
            p.label("DROP / DOUBLE-CLICK TARGET", 10., 720., p.dim)
                .absolute(12. * u, destination_y),
        )
        .child(
            p.control(
                "browser-target-arrange",
                "Arrange",
                70.,
                s.browser.import_destination == ImportDestination::Arrange,
                |s| s.browser.import_destination = ImportDestination::Arrange,
            )
            .absolute(12. * u, destination_y + 20. * u),
        )
        .child(
            p.control(
                "browser-target-track",
                "Track",
                58.,
                s.browser.import_destination == ImportDestination::SelectedTrack,
                |s| s.browser.import_destination = ImportDestination::SelectedTrack,
            )
            .absolute(88. * u, destination_y + 20. * u),
        )
        .child(
            p.control(
                "browser-target-sampler",
                "Sampler",
                68.,
                s.browser.import_destination == ImportDestination::Sampler,
                |s| s.browser.import_destination = ImportDestination::Sampler,
            )
            .absolute(152. * u, destination_y + 20. * u),
        );
    if let Some(error) = s.browser.preview.playback_error() {
        panel = panel.child(
            p.label(
                format!("Playback: {}", short(error, 58)),
                10.5,
                560.,
                p.accent,
            )
            .absolute(12. * u, destination_y + 58. * u),
        );
    }
    panel
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let sidebar_w = 238. * u;
    let preview_w = (334. * u).min((w * 0.34).max(280. * u));
    let list_x = sidebar_w + 10. * u;
    let list_w = (w - list_x - preview_w - 12. * u).max(280. * u);
    let preview_x = list_x + list_w + 8. * u;
    let rows_y = 142. * u;
    let rows_h = (h - rows_y - 14. * u).max(32. * u);
    let row_h = 32. * u;
    s.browser.row_height.set(row_h);
    let visible_rows = (rows_h / row_h).ceil().max(1.) as usize + 2;
    let first_row = (s.browser.row_scroll.get() / row_h).floor().max(0.) as usize;
    let (total_rows, rows) = collect_rows_window(s, first_row, visible_rows);
    let mut tree = el()
        .key("production-browser")
        .size(w, h)
        .fill(p.panel)
        .child(sidebar(s, p, sidebar_w, h))
        .child(
            p.control("browser-up", "Up", 42., false, |s| {
                s.browser.mode = Mode::Files;
                s.browser.core.navigate_up();
                s.browser.row_scroll.set(0.0);
                s.browser.polled_row = 0;
            })
            .absolute(list_x, 8. * u),
        )
        .child(
            p.control("browser-refresh", "↻", 38., false, |s| {
                s.browser.core.refresh()
            })
            .label("Refresh current folder")
            .absolute(list_x + 46. * u, 8. * u),
        );
    let favourite_path = s
        .browser
        .selected_path
        .clone()
        .unwrap_or_else(|| s.browser.core.current_folder().to_path_buf());
    let favoured = s.browser.core.is_favourite(&favourite_path);
    tree = tree.child(
        p.control("browser-favourite", "Fav", 42., favoured, move |s| {
            s.browser.core.toggle_favourite(&favourite_path)
        })
        .label("Toggle favourite for the selected file or current folder")
        .absolute(list_x + 88. * u, 8. * u),
    );
    let (omitted, segments) = breadcrumb_segments(s.browser.core.current_folder());
    let mut crumb_x = list_x + 132. * u;
    if omitted {
        tree = tree.child(p.label("…", 12., 700., p.dim).absolute(crumb_x, 16. * u));
        crumb_x += 18. * u;
    }
    for (index, path) in segments.into_iter().enumerate() {
        let width = breadcrumb_width(&path);
        if crumb_x + width * u > list_x + list_w {
            break;
        }
        tree = tree.child(
            location_button(p, format!("browser-breadcrumb-{index}"), path, width)
                .absolute(crumb_x, 8. * u),
        );
        crumb_x += (width + 4.) * u;
    }
    tree = tree.child(
        text_input(&s.browser.search, TextStyle::new(13. * u, 500.))
            .key("browser-search")
            .label("Search browser files")
            .single_line()
            .placeholder("Search name, path, BPM or key", p.dim)
            .size(list_w, 34. * u)
            .padding(8. * u)
            .color(p.ink)
            .fill(p.bg)
            .radius(4. * u)
            .focus_ring(1., 1., p.accent)
            .on_edit(|s: &mut Studio| {
                s.browser.row_scroll.set(0.0);
                s.browser.polled_row = 0;
                &mut s.browser.search
            })
            .absolute(list_x, 48. * u),
    );
    let filter_y = 90. * u;
    tree = tree
        .child(
            p.control(
                "browser-sort",
                &format!("Sort: {}", sort_name(s.browser.query.sort)),
                108.,
                false,
                |s| {
                    s.browser.query.sort = cycle_sort(s.browser.query.sort);
                    persist_query(s);
                },
            )
            .absolute(list_x, filter_y),
        )
        .child(
            p.control(
                "browser-sort-dir",
                if s.browser.query.ascending {
                    "↑"
                } else {
                    "↓"
                },
                34.,
                false,
                |s| {
                    s.browser.query.ascending = !s.browser.query.ascending;
                    persist_query(s);
                },
            )
            .absolute(list_x + 114. * u, filter_y),
        )
        .child(
            p.control(
                "browser-type-filter",
                filter_name(s.browser.query.type_filter),
                88.,
                false,
                |s| {
                    s.browser.query.type_filter = cycle_type(s.browser.query.type_filter);
                    persist_query(s);
                },
            )
            .absolute(list_x + 154. * u, filter_y),
        )
        .child(
            p.control(
                "browser-length-filter",
                length_name(s.browser.query.length_filter),
                88.,
                false,
                |s| {
                    s.browser.query.length_filter = cycle_length(s.browser.query.length_filter);
                    persist_query(s);
                },
            )
            .absolute(list_x + 248. * u, filter_y),
        )
        .child(
            p.control(
                "browser-bpm-filter",
                bpm_name(s.browser.query.bpm_filter),
                82.,
                false,
                |s| {
                    s.browser.query.bpm_filter = cycle_bpm(s.browser.query.bpm_filter);
                    persist_query(s);
                },
            )
            .absolute(list_x + 342. * u, filter_y),
        )
        .child(
            p.control(
                "browser-key-filter",
                &format!(
                    "Key: {}",
                    if s.browser.query.key.is_empty() {
                        "Any"
                    } else {
                        s.browser.query.key.as_str()
                    }
                ),
                76.,
                false,
                |s| {
                    s.browser.query.key = cycle_key_filter(&s.browser.query.key);
                    persist_query(s);
                },
            )
            .absolute(list_x + 430. * u, filter_y),
        );
    let x_name = list_x + 8. * u;
    let x_dir = list_x + list_w * 0.36;
    let x_type = list_x + list_w * 0.61;
    let x_size = list_x + list_w * 0.70;
    let x_len = list_x + list_w * 0.79;
    let x_bpm = list_x + list_w * 0.87;
    let x_key = list_x + list_w * 0.94;
    let header_y = 124. * u;
    for (x, title) in [
        (x_name, "NAME"),
        (x_dir, "LOCATION"),
        (x_type, "TYPE"),
        (x_size, "SIZE"),
        (x_len, "LEN"),
        (x_bpm, "BPM"),
        (x_key, "KEY"),
    ] {
        tree = tree.child(p.label(title, 9.5, 760., p.dim).absolute(x, header_y));
    }
    let status = match s.browser.core.scan_status() {
        ScanStatus::Idle => match s.browser.mode {
            Mode::Library => format!("{} indexed files", total_rows),
            Mode::Project => format!("{} project media files", total_rows),
            Mode::Files => format!("{} entries", total_rows),
        },
        ScanStatus::Running { files, entries } => {
            format!("Scanning: {files} files / {entries} entries")
        }
        ScanStatus::Ready {
            files,
            entries,
            partial,
            errors,
        } => format!(
            "Indexed {files} files / {entries} entries{}{}",
            if *partial { " / partial" } else { "" },
            if errors.is_empty() {
                String::new()
            } else {
                format!(" / {} unreadable", errors.len())
            }
        ),
        ScanStatus::Cancelled => "Scan cancelled".into(),
    };
    tree = tree
        .child(
            p.label(short(&status, 78), 10.5, 560., p.dim)
                .absolute(list_x, h - 12. * u),
        )
        .child(rows_viewport(
            s,
            p,
            total_rows,
            rows,
            (list_x, rows_y, list_w, rows_h),
        ))
        .child(preview_panel(s, p, preview_x, preview_w, h));
    tree
}

/// Compact vertical-stack browser for the left dock of the unified window.
///
/// The full-page browser spreads horizontally (sidebar / list columns /
/// preview panel); the dock compresses to a single column: navigation and
/// mode controls on top, search, two compact filter rows, the virtualized
/// file list, and the preview panel pinned to the bottom edge. Drag-to-
/// arrange, double-click import, audition, and search semantics are shared
/// with the full page because the same row-selection and preview machinery
/// backs both layouts.
pub fn dock_view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let row_h = 34. * u;
    s.browser.row_height.set(row_h);
    let preview_h = if s.browser.selected_path.is_some() || s.browser.preview.current().is_some() {
        (232. * u).min(h * 0.38)
    } else {
        0.0
    };
    let rows_y = 158. * u;
    let rows_h = (h - rows_y - preview_h - 18. * u).max(row_h);
    let visible_rows = (rows_h / row_h).ceil().max(1.) as usize + 2;
    let first_row = (s.browser.row_scroll.get() / row_h).floor().max(0.) as usize;
    let (total_rows, rows) = collect_rows_window(s, first_row, visible_rows);
    let list_w = w - 4. * u;

    let mut tree = el()
        .key("browser-dock")
        .size(w, h)
        .fill(p.panel)
        .child(
            el().size(1., h)
                .fill(p.dim)
                .absolute(w - 1., 0.)
                .a11y_hidden(),
        )
        .child(
            p.control("browser-up", "Up", 34., false, |s| {
                s.browser.mode = Mode::Files;
                s.browser.core.navigate_up();
                s.browser.row_scroll.set(0.0);
                s.browser.polled_row = 0;
            })
            .absolute(8. * u, 6. * u),
        )
        .child(
            p.control("browser-refresh", "↻", 30., false, |s| {
                s.browser.core.refresh()
            })
            .label("Refresh current folder")
            .absolute(46. * u, 6. * u),
        );
    let favourite_path = s
        .browser
        .selected_path
        .clone()
        .unwrap_or_else(|| s.browser.core.current_folder().to_path_buf());
    let favoured = s.browser.core.is_favourite(&favourite_path);
    tree = tree.child(
        p.control("browser-favourite", "Fav", 40., favoured, move |s| {
            s.browser.core.toggle_favourite(&favourite_path)
        })
        .label("Toggle favourite for the selected file or current folder")
        .absolute(80. * u, 6. * u),
    );
    // Mode cycle: Files → Library → Project. Compact replacement for the sidebar.
    let mode_name = match s.browser.mode {
        Mode::Files => "Files",
        Mode::Library => "Library",
        Mode::Project => "Project",
    };
    tree = tree.child(
        p.control("browser-mode-cycle", mode_name, 66., false, |s| {
            s.browser.mode = match s.browser.mode {
                Mode::Files => Mode::Library,
                Mode::Library => Mode::Project,
                Mode::Project => Mode::Files,
            };
            s.browser.row_scroll.set(0.0);
            s.browser.polled_row = 0;
        })
        .label("Switch browser mode: files, indexed library, project media")
        .absolute(124. * u, 6. * u),
    );
    tree = tree
        .child(
            p.control("browser-dock-float", "❏", 30., false, |_| {})
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    super::float::float(s, super::float::Panel::Browser, tx);
                })
                .label("Detach the browser into its own window")
                .absolute(w - 112. * u, 6. * u),
        )
        .child(
            p.control("browser-dock-zoom", "⤢", 30., false, |s| {
                s.switch(super::Page::Browser)
            })
            .label("Open the browser as a full page")
            .absolute(w - 76. * u, 6. * u),
        )
        .child(
            p.control("browser-dock-close", "×", 30., false, |s| {
                s.layout.browser_open = false;
                s.layout.mark();
            })
            .label("Close the browser panel  ·  Ctrl+7 reopens it")
            .absolute(w - 40. * u, 6. * u),
        );
    // Current location, truncated to fit — the compact breadcrumb.
    let folder = s.browser.core.current_folder().to_path_buf();
    tree = tree.child(
        p.label(
            short(&display_path(&folder), ((w / u) as usize / 8).max(18)),
            10.5,
            560.,
            p.dim,
        )
        .absolute(10. * u, 40. * u),
    );
    tree = tree.child(
        text_input(&s.browser.search, TextStyle::new(12.5 * u, 500.))
            .key("browser-search")
            .label("Search browser files")
            .single_line()
            .placeholder("Search name, BPM or key", p.dim)
            .size(w - 16. * u, 30. * u)
            .padding(7. * u)
            .color(p.ink)
            .fill(p.bg)
            .radius(4. * u)
            .focus_ring(1., 1., p.accent)
            .on_edit(|s: &mut Studio| {
                s.browser.row_scroll.set(0.0);
                s.browser.polled_row = 0;
                &mut s.browser.search
            })
            .absolute(8. * u, 60. * u),
    );
    // Two compact filter rows.
    let fy1 = 96. * u;
    let fy2 = 126. * u;
    tree = tree
        .child(
            p.control(
                "browser-sort",
                &format!("Sort: {}", sort_name(s.browser.query.sort)),
                100.,
                false,
                |s| {
                    s.browser.query.sort = cycle_sort(s.browser.query.sort);
                    persist_query(s);
                },
            )
            .absolute(8. * u, fy1),
        )
        .child(
            p.control(
                "browser-sort-dir",
                if s.browser.query.ascending {
                    "↑"
                } else {
                    "↓"
                },
                30.,
                false,
                |s| {
                    s.browser.query.ascending = !s.browser.query.ascending;
                    persist_query(s);
                },
            )
            .absolute(112. * u, fy1),
        )
        .child(
            p.control(
                "browser-type-filter",
                filter_name(s.browser.query.type_filter),
                76.,
                false,
                |s| {
                    s.browser.query.type_filter = cycle_type(s.browser.query.type_filter);
                    persist_query(s);
                },
            )
            .absolute(146. * u, fy1),
        )
        .child(
            p.control(
                "browser-length-filter",
                length_name(s.browser.query.length_filter),
                76.,
                false,
                |s| {
                    s.browser.query.length_filter = cycle_length(s.browser.query.length_filter);
                    persist_query(s);
                },
            )
            .absolute(8. * u, fy2),
        )
        .child(
            p.control(
                "browser-bpm-filter",
                bpm_name(s.browser.query.bpm_filter),
                72.,
                false,
                |s| {
                    s.browser.query.bpm_filter = cycle_bpm(s.browser.query.bpm_filter);
                    persist_query(s);
                },
            )
            .absolute(88. * u, fy2),
        )
        .child(
            p.control(
                "browser-key-filter",
                &format!(
                    "Key: {}",
                    if s.browser.query.key.is_empty() {
                        "Any"
                    } else {
                        s.browser.query.key.as_str()
                    }
                ),
                64.,
                false,
                |s| {
                    s.browser.query.key = cycle_key_filter(&s.browser.query.key);
                    persist_query(s);
                },
            )
            .absolute(164. * u, fy2),
        );
    // Rows.
    let total_h = (total_rows as f32 * row_h).max(rows_h);
    let mut content = el().key("browser-row-content").size(list_w, total_h);
    for (index, row) in rows {
        content = content.child(compact_row_view(
            s,
            p,
            row,
            index,
            index as f32 * row_h,
            list_w,
        ));
    }
    let scroll_state = s.browser.row_scroll.clone();
    tree = tree.child(
        el().key("browser-rows-viewport")
            .size(list_w, rows_h)
            .absolute(2. * u, rows_y)
            .clip_soft(0.)
            .scroll(ScrollSpec::default())
            .on_scroll_offset(move |pos| scroll_state.set(pos.offset[1]))
            .child(content),
    );
    // Status line tucked above the preview.
    let status = match s.browser.core.scan_status() {
        ScanStatus::Idle => match s.browser.mode {
            Mode::Library => format!("{} indexed files", total_rows),
            Mode::Project => format!("{} project media files", total_rows),
            Mode::Files => format!("{} entries", total_rows),
        },
        ScanStatus::Running { files, entries } => {
            format!("Scanning: {files} files / {entries} entries")
        }
        ScanStatus::Ready {
            files,
            entries,
            partial,
            errors,
        } => format!(
            "Indexed {files} files / {entries} entries{}{}",
            if *partial { " / partial" } else { "" },
            if errors.is_empty() {
                String::new()
            } else {
                format!(" / {} unreadable", errors.len())
            }
        ),
        ScanStatus::Cancelled => "Scan cancelled".into(),
    };
    tree = tree.child(
        p.label(short(&status, 40), 10., 560., p.dim)
            .absolute(8. * u, h - preview_h - 15. * u),
    );
    if preview_h > 0.0 {
        tree = tree.child(
            el().size(w, preview_h)
                .absolute(0., h - preview_h)
                .child(preview_panel(s, p, 0., w, preview_h)),
        );
    }
    tree
}

/// Single-line compact row: name, then BPM/key/size trailing meta. The
/// interaction contract (click select, double-click import, drag payload,
/// accessibility labels) matches the full-width rows exactly.
fn compact_row_view(s: &Studio, p: &Palette, row: Row, index: usize, y: f32, width: f32) -> El {
    let u = p.scale;
    let selected = s.browser.selected_path.as_ref() == Some(&row.path)
        || (s.browser.selected_media.is_some() && s.browser.selected_media == row.media);
    let text_color = if row.is_dir { p.accent } else { p.ink };
    let row_height = 34. * u;
    let click = row.clone();
    let double = row.clone();
    let meta = if row.is_dir {
        "folder".to_owned()
    } else {
        let mut parts = vec![format_size(row.size)];
        if let Some(bpm) = row.bpm {
            parts.push(format!("{bpm:.0}"));
        }
        if let Some(key) = &row.musical_key {
            parts.push(key.clone());
        }
        parts.join(" · ")
    };
    let meta_w = (meta.len() as f32 * 5.6 + 10.) * u;
    let name_chars = (((width - meta_w - 20. * u) / u) as usize / 6).max(8);
    let mut element = el()
        .key(format!("browser-row-{index}"))
        .size(width, row_height)
        .absolute(0., y)
        .radius(3. * u)
        .role("button")
        .label(if row.is_dir {
            format!("Open folder {}", row.name)
        } else {
            format!("Select {}", row.name)
        })
        .focusable(true)
        .focus_ring(1., 1., p.accent)
        .fill(if selected { p.grid } else { p.panel })
        .hover_fill(p.grid.alpha(0.75))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            select_row(s, &click);
            tx.instant();
        })
        .on_double_press(move |s: &mut Studio, tx: &mut Tx| {
            if double.audio() {
                let tick = s.position;
                start_file_import(s, &double.path, None, tick, s.browser.import_destination);
                tx.instant();
            }
        })
        .child(
            p.label(
                format!(
                    "{}{}",
                    if row.is_dir { "▸ " } else { "" },
                    short(&row.name, name_chars)
                ),
                11.5,
                if row.is_dir { 720. } else { 560. },
                text_color,
            )
            .absolute(8. * u, 9. * u),
        )
        .child(
            p.label(meta, 9.5, 520., p.dim)
                .absolute((width - meta_w - 4. * u).max(width * 0.5), 11. * u),
        );
    if row.audio() {
        element = element.drag_payload(BrowserFileDrag {
            path: row.path.clone(),
        });
    }
    element
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breadcrumbs_keep_the_current_leaf_when_deep_paths_are_truncated() {
        let deep = if cfg!(windows) {
            PathBuf::from(r"C:\Users\person\AppData\Local\Temp\sample-library")
        } else {
            PathBuf::from("/home/person/music/sample-library")
        };
        let leaf = deep.clone();
        let (omitted, segments) = breadcrumb_segments(&deep);
        assert!(omitted);
        assert!(segments.len() <= 4);
        assert_eq!(segments.last(), Some(&leaf));

        let shallow = if cfg!(windows) {
            PathBuf::from(r"C:\Samples")
        } else {
            PathBuf::from("/samples")
        };
        let leaf = shallow.clone();
        let (omitted, segments) = breadcrumb_segments(&shallow);
        assert!(!omitted);
        assert_eq!(segments.last(), Some(&leaf));
    }
}
