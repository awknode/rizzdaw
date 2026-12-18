//! Startup welcome screen: a full-window hub in the Studio One Start Page /
//! Bitwig Dashboard tradition — recents beside creation, demos, learning and
//! setup — rendered instead of the studio chrome until the musician enters.
//!
//! The demonstration project loads underneath, so "explore the demo" is just
//! a dismissal, and every other action goes through the ordinary session
//! transition machinery with its dirty-guards and integrity checks intact.
//!
//! Metadata is genuine: document title, tempo, track count and arrangement
//! length are peeked from the project file itself, a few per poll tick so a
//! long recent list never blocks the first frame. Nothing is fabricated —
//! rows without a finished peek show the path alone.

use super::projmeta::{Peek, peek};
use super::templates::{self, TemplateSpec};
use super::{Palette, Studio};
use crate::session::Transition;
use rizzdaw_rune::controller::recovery::{RecentOffer, recent_offers};
use rizzdaw_rune::design::tooltip_keys;
use rune::{Cx, El, ScrollSpec, Tx, col, el};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

#[derive(Default)]
pub struct State {
    /// Lazily peeked metadata per project path; `None` means unreadable.
    peeks: BTreeMap<PathBuf, Option<Peek>>,
    queue: VecDeque<PathBuf>,
    /// Verified per-project recovery offers, newest first — validated on the
    /// scan worker for identity, generation, contents and staleness.
    pub recovery: Vec<RecentOffer>,
    /// Session-scoped dismissal: hides the offers until the next launch, never
    /// touches the checkpoints or projects on disk.
    pub recovery_dismissed: bool,
    scan: Option<JoinHandle<Vec<RecentOffer>>>,
    scan_started: bool,
}

impl State {
    pub fn queue(&mut self, path: PathBuf) {
        if !self.peeks.contains_key(&path) && !self.queue.contains(&path) {
            self.queue.push_back(path);
        }
    }

    pub fn peeked(&self, path: &Path) -> Option<&Peek> {
        self.peeks.get(path).and_then(Option::as_ref)
    }

    /// No metadata work outstanding — captures and tests can rely on this
    /// rather than guessing how many frames the queue needs.
    pub fn idle(&self) -> bool {
        self.queue.is_empty()
    }

    /// One decode per tick: the UI stays live while a long list fills in.
    pub fn tick(&mut self) -> bool {
        let mut worked = false;
        if let Some(path) = self.queue.pop_front() {
            let result = peek(&path);
            self.peeks.insert(path, result);
            worked = true;
        }
        worked
    }

    /// Start the one-shot recovery scan on a worker thread. Discovery decodes
    /// project containers — real IO that must never run in the view — so it
    /// is bounded to the recent-project paths and joined asynchronously.
    pub fn start_scan(&mut self, recents: &[PathBuf]) {
        if self.scan_started {
            return;
        }
        self.scan_started = true;
        if recents.is_empty() {
            return;
        }
        let paths = recents.to_vec();
        self.scan = std::thread::Builder::new()
            .name("welcome-recovery-scan".into())
            .spawn(move || recent_offers(&paths))
            .ok();
    }

    /// Join the scan worker when it finishes. True means offers changed and
    /// the memoized welcome subtree must repaint. A panicking worker is not
    /// fatal: recovery is a safety net, never a startup blocker.
    pub fn collect_scan(&mut self) -> bool {
        let finished = self.scan.as_ref().is_some_and(|s| s.is_finished());
        if !finished {
            return false;
        }
        if let Some(worker) = self.scan.take() {
            self.recovery = worker.join().unwrap_or_default();
        }
        true
    }

    /// Offers to present: everything the scan verified, unless the musician
    /// dismissed them this session.
    pub fn offers(&self) -> &[RecentOffer] {
        if self.recovery_dismissed {
            &[]
        } else {
            &self.recovery
        }
    }
}

/// The demonstration projects, exe-adjacent in packaged layouts with the
/// source tree as the development fallback — the same resolution as startup.
pub fn demo_projects() -> Vec<(String, PathBuf, &'static str)> {
    // Resolution must verify content, not just directories: cargo creates an
    // empty target/debug/examples for example binaries, which must not shadow
    // the real tree. Packaged layouts ship examples beside the executable;
    // development runs fall back to the source tree.
    let night_rel = Path::new("night-market").join("Night Market.rizz.json");
    let candidates = [
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.join("examples"))),
        Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples")),
    ];
    let base = candidates
        .into_iter()
        .flatten()
        .find(|base| base.join(&night_rel).is_file());
    let mut out = Vec::new();
    let Some(base) = base else {
        return out;
    };
    out.push((
        "Night Market".to_string(),
        base.join(&night_rel),
        "The flagship listening-tour project — a full produced arrangement.",
    ));
    let glow = base.join("afterglow").join("Afterglow-Mix.rizz.json");
    if glow.is_file() {
        out.push((
            "Afterglow".to_string(),
            glow,
            "A smaller mixed session — quick to explore, easy to remix.",
        ));
    }
    out
}

fn card_key(prefix: &str, i: usize) -> String {
    format!("{prefix}-{i}")
}

/// Render the recents list rows into `parent`, returning the updated parent.
/// Rows show genuine peeked metadata when available, the path otherwise.
#[allow(clippy::too_many_arguments)]
fn recent_rows(
    s: &Studio,
    p: &Palette,
    x: f32,
    y0: f32,
    width: f32,
    row_h: f32,
    max_rows: usize,
) -> Vec<El> {
    let u = p.scale;
    let mut rows = Vec::new();
    let welcome = s.welcome.as_ref();
    let entries: Vec<_> = s.layout.recents.entries.iter().take(max_rows).collect();
    for (i, entry) in entries.iter().enumerate() {
        let y = y0 + row_h * i as f32;
        let exists = entry.path.is_file();
        let file_name = entry
            .path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .trim_end_matches(".rizz")
            .to_string();
        let name = welcome
            .and_then(|w| w.peeked(&entry.path))
            .map(|p| p.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or(file_name);
        let ink = if exists { p.ink } else { p.dim };
        let mut row = el()
            .key(card_key("welcome-recent", i))
            .role("button")
            .label(format!(
                "Open {name}{}{} — {}",
                if entry.pinned { ", pinned" } else { "" },
                if exists { "" } else { " (file missing)" },
                entry.path.to_string_lossy()
            ))
            .size(width, row_h - 6. * u)
            .radius(6. * u)
            .fill(p.panel)
            .hover_fill(p.bg)
            .child(
                p.label(
                    format!("{} {}", if entry.pinned { "★" } else { " " }, name),
                    15.,
                    620.,
                    ink,
                )
                .absolute(12. * u, 8. * u),
            );
        if let Some(peek) = welcome.and_then(|w| w.peeked(&entry.path)) {
            let modified = crate::projmeta::display_modified(&entry.path, &peek.modified_utc);
            let facts = format!(
                "{:.0} BPM · {} tracks · {} bars{}{}",
                peek.tempo_bpm,
                peek.track_count,
                peek.length_bars,
                if modified.is_empty() {
                    String::new()
                } else {
                    format!("  ·  {modified}")
                },
                if peek.interchange {
                    "  ·  demo format"
                } else {
                    ""
                },
            );
            row = row.child(p.label(facts, 12., 500., p.dim).absolute(12. * u, 30. * u));
        }
        let path_text = if exists {
            // Two lines fit the row: name + facts. The full path stays in the
            // row's tooltip for orientation without crowding.
            String::new()
        } else {
            format!("Missing — {}", entry.path.to_string_lossy())
        };
        row = row.child(
            p.label(path_text, 11., 450., p.dim)
                .size(width - 84. * u, 14. * u)
                .truncate()
                .absolute(12. * u, (row_h - 24.) * u),
        );
        let path = entry.path.clone();
        row = row.on_press(move |s: &mut Studio, tx: &mut Tx| {
            if path.is_file() {
                s.request(Transition::Open(path.clone()), tx);
            } else {
                // Locate moved project: remember the stale entry so the
                // successful open replaces it rather than duplicating.
                s.relocating = Some(path.clone());
                crate::session::open(s, tx);
            }
        });
        rows.push(row.absolute(x, y));
        // Pin and remove are small siblings drawn over the row's right edge —
        // nested buttons inside the row would fight over hit-testing.
        let pin_path = entry.path.clone();
        let pinned = entry.pinned;
        rows.push(
            el().key(format!("welcome-pin-{i}"))
                .role("button")
                .label(if pinned {
                    "Unpin this project".to_string()
                } else {
                    "Pin this project".to_string()
                })
                .focusable(true)
                .focus_ring(2., 1., p.accent)
                .size(26. * u, 26. * u)
                .center()
                .radius(4. * u)
                .hover_fill(p.panel)
                .on_press(move |s: &mut Studio, _tx: &mut Tx| {
                    s.layout.recents.set_pinned(&pin_path, !pinned);
                    s.layout.mark();
                })
                .child(
                    p.label(if pinned { "★" } else { "☆" }, 14., 600., p.accent)
                        .absolute(6. * u, 3. * u),
                )
                .absolute(x + width - 62. * u, y + 8. * u),
        );
        let remove_path = entry.path.clone();
        rows.push(
            el().key(format!("welcome-remove-{i}"))
                .role("button")
                .label("Remove from recent projects")
                .focusable(true)
                .focus_ring(2., 1., p.accent)
                .size(26. * u, 26. * u)
                .center()
                .radius(4. * u)
                .hover_fill(p.panel)
                .on_press(move |s: &mut Studio, _tx: &mut Tx| {
                    s.layout.recents.remove(&remove_path);
                    s.layout.mark();
                })
                .child(p.label("×", 16., 600., p.dim).absolute(7. * u, 2. * u))
                .absolute(x + width - 32. * u, y + 8. * u),
        );
    }
    rows
}

/// One row of the recovery surface: a verified offer with presentation data
/// resolved (project name, age, location) — never fabricated scan output.
struct RecoveryRow {
    name: String,
    checkpoint: PathBuf,
    age: String,
    dir: String,
}

/// Collect every verified recovery offer from the worker scan, in the scan's
/// delivery order — newest checkpoint first. The scan order is the contract:
/// the consumer must never re-sort or second-guess it.
fn recovery_rows(s: &Studio) -> Vec<RecoveryRow> {
    fn row(offer: &RecentOffer) -> RecoveryRow {
        RecoveryRow {
            name: offer
                .source
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .trim_end_matches(".rizz")
                .to_string(),
            checkpoint: offer.checkpoint.clone(),
            age: age_label(offer.modified),
            dir: elide_middle(
                &offer
                    .source
                    .parent()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default(),
                34,
            ),
        }
    }
    s.welcome
        .as_ref()
        .map(|w| w.offers().iter().map(row).collect())
        .unwrap_or_default()
}

/// Middle-elide a display path to fit the card: enough of the tail to
/// recognize the folder, never a bleed past the Recover action.
fn elide_middle(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let keep_tail = max_chars / 2;
    let keep_head = max_chars - keep_tail;
    let head: String = text.chars().take(keep_head).collect();
    let tail: String = text
        .chars()
        .rev()
        .take(keep_tail)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{head}…{tail}")
}

/// Relative age of a checkpoint, the way a musician thinks about it —
/// precision matters more than timezone locality here.
fn age_label(modified: std::time::SystemTime) -> String {
    let secs = modified.elapsed().map(|e| e.as_secs()).unwrap_or(0);
    if secs < 90 {
        return "just now".into();
    }
    let mins = secs / 60;
    if mins < 90 {
        return format!("{mins} min ago");
    }
    let hours = mins / 60;
    if hours < 36 {
        return if hours == 1 {
            "1 hr ago".into()
        } else {
            format!("{hours} hr ago")
        };
    }
    let days = hours / 24;
    if days == 1 {
        return "yesterday".into();
    }
    format!("{days} days ago")
}

/// Recovery band metrics at scale `u` with the card anchored at `y_card`:
/// card height and how far the columns must shift down so nothing ever
/// overlaps. Zero shift when there is no offer — the welcome layout is
/// unchanged in the common case. The anchor is a parameter because the
/// card must move below the notice band when one is active: anchoring it
/// independently of the band painted the two over each other.
///
/// The card height is capped against the bottom strip: at compact heights
/// and high zoom the natural height for several offers would cross
/// `strip_y = h - 250u` and paint EXPLORE DEMOS / LEARN over the rows and
/// their Recover actions. The card keeps whatever genuinely remains above
/// the strip with the standard gap instead — even a sliver — and its
/// interior scrolls, so every offer and action stays reachable while the
/// strip below is never painted over. The zoomed viewport divides the
/// window height, so this bound is what protects exactly QA's compact
/// high-zoom cases.
fn recovery_layout(count: usize, y_card: f32, u: f32, h: f32) -> (f32, f32) {
    if count == 0 {
        return (0., 0.);
    }
    let natural = if count == 1 {
        56. * u
    } else {
        // Title row, up to four visible rows (the rest scroll), breathing room.
        30. * u + (count.min(4) as f32) * 30. * u + 10. * u
    };
    let cap = (h - 250. * u - 18. * u - 8. * u - y_card).max(0.);
    let card = natural.min(cap);
    let shift = (y_card + card + 14. * u - 128. * u).max(0.);
    (card, shift)
}

/// The notice band's vertical slot: reserved directly under the header
/// block (which bottoms out at 94u), 31u tall. The recovery card anchors
/// below this whenever a notice is active.
fn notice_band_top(u: f32) -> f32 {
    95.5 * u
}

/// The recovery card anchor given the notice state: directly below the
/// notice band with a breathing gap when a notice is showing, the
/// verified 96u slot otherwise — the no-notice layout is unchanged.
fn recovery_anchor(notice_active: bool, u: f32) -> f32 {
    if notice_active {
        notice_band_top(u) + 31. * u + 6. * u
    } else {
        96. * u
    }
}

/// The scroll-bounded columns region bottom: strictly above the bottom
/// strip at every height. A floor here once guaranteed minimum column
/// height by painting into EXPLORE DEMOS / LEARN at compact sizes — an
/// overlap is never the right trade. Scrolling keeps every control
/// reachable inside whatever height genuinely remains, and when nothing
/// remains the region is empty rather than overlapping.
fn columns_region_bottom(h: f32, top: f32, u: f32) -> f32 {
    let strip_y = h - 250. * u;
    (strip_y - 18. * u - 8. * u).max(top)
}

/// Two-line word wrap for the welcome notice band: the first line takes as
/// many whole words as fit the character budget, the second takes the rest
/// (elided). Long notices — OneDrive-redirected project homes, the audio
/// fallback warning — keep their reason on line one and their retry guidance
/// visible on line two instead of losing the tail to a single-line elision.
fn wrap_notice(notice: &str, budget: usize) -> (String, Option<String>) {
    if notice.chars().count() <= budget {
        return (notice.to_owned(), None);
    }
    let mut end = 0;
    let mut last_space = None;
    for (count, (i, ch)) in notice.char_indices().enumerate() {
        if count == budget {
            break;
        }
        if ch == ' ' {
            last_space = Some(i);
        }
        end = i + ch.len_utf8();
    }
    let split = last_space.filter(|sp| *sp > budget / 2).unwrap_or(end);
    let first = notice[..split].trim_end().to_owned();
    let rest = notice[split..].trim_start();
    (first, Some(crate::art::short(rest, budget)))
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32, _cx: &mut Cx<Studio>) -> El {
    let u = p.scale;
    let margin = 56. * u;
    let col_w = (w - margin * 3.) / 2.;
    let rows_data = recovery_rows(s);
    // Unified vertical flow below the header: the notice band owns its
    // slot first, the recovery card anchors below it, and the columns
    // shift clear of both — no pair may ever paint over another.
    let notice_active = !s.notice.is_empty();
    let y_card = recovery_anchor(notice_active, u);
    let (recovery_card_h, recovery_shift) = recovery_layout(rows_data.len(), y_card, u, h);

    let mut root = el()
        .key("welcome-screen")
        .size(w, h)
        .fill(p.bg)
        .absolute(0., 0.);

    // Header: wordmark and version.
    root = root.child(
        p.label("RizzDAW", 34. * u, 750., p.accent)
            .absolute(margin, 34. * u),
    );
    root = root.child(
        p.label("make something you love", 14., 500., p.dim)
            .absolute(margin + 4. * u, 78. * u),
    );
    root = root.child(
        p.label("0.9.1 · Rune", 12., 500., p.dim)
            .absolute(w - margin - 120. * u, 40. * u),
    );

    // Enter studio / explore-demo dismissal, top right.
    root = root.child(
        tooltip_keys(
            p.control("welcome-enter", "Enter Studio  →", 170. * u, true, |s| {
                s.welcome = None;
            }),
            "Close this screen and explore the loaded demo project",
            ["Esc"],
        )
        .absolute(w - margin - 170. * u, 66. * u),
    );

    // CREATE and RECENT columns live inside a scroll-bounded region between
    // the recovery band and the bottom strip. The welcome content is taller
    // than what fits at cramped heights even without offers — clipping plus
    // scrolling keeps every control reachable and nothing ever collides with
    // the strip below.
    let top = 128. * u + recovery_shift;
    let strip_y = h - 250. * u;
    let region_bottom = columns_region_bottom(h, top, u);
    let mut columns = el()
        .key("welcome-columns")
        .size(w - margin * 2., region_bottom - top)
        .scroll(ScrollSpec::default());
    columns = columns.child(p.label("CREATE", 12., 700., p.dim).absolute(0., 0.));
    let mut y = 22. * u;
    for (i, t) in templates::TEMPLATES.iter().enumerate() {
        let spec: &'static TemplateSpec = t;
        let card = el()
            .key(card_key("welcome-template", i))
            .role("button")
            .label(format!("New project: {}", t.name))
            .size(col_w, 54. * u)
            .radius(6. * u)
            .fill(p.panel)
            .hover_fill(p.bg)
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                s.pending_template = Some(spec);
                crate::session::save_dialog(s, tx, true);
            })
            .child(p.label(t.name, 15., 650., p.ink).absolute(12. * u, 8. * u))
            .child(
                p.label(t.description, 12., 450., p.dim)
                    .absolute(12. * u, 30. * u),
            );
        columns = columns.child(card.absolute(0., y));
        y += 60. * u;
    }
    columns = columns.child(
        el().key("welcome-open")
            .role("button")
            .label("Open project…")
            .focusable(true)
            .focus_ring(2., 1., p.accent)
            .size(col_w.min(220. * u), 28. * u)
            .center()
            .radius(4. * u)
            .fill(p.panel)
            .hover_fill(p.bg)
            .on_press(|s: &mut Studio, tx: &mut Tx| crate::session::open(s, tx))
            .child(p.label("Open project…", 13., 600., p.ink))
            .absolute(0., y),
    );

    // RECENT column.
    let recent_x = margin * 2. + col_w;
    let recent_rel = recent_x - margin;
    columns = columns.child(
        p.label("RECENT PROJECTS", 12., 700., p.dim)
            .absolute(recent_rel, 0.),
    );
    if s.layout.recents.entries.is_empty() {
        columns = columns.child(
            p.label(
                "Projects you open will appear here.\nStart with a template or explore the demo below.",
                13.,
                500.,
                p.dim,
            )
            .absolute(recent_rel, 26. * u),
        );
    } else {
        for row in recent_rows(s, p, recent_rel, 22. * u, col_w, 62. * u, 6) {
            columns = columns.child(row);
        }
        columns = columns.child(
            el().key("welcome-clear-recents")
                .role("button")
                .label("Clear recent project history")
                .focusable(true)
                .focus_ring(2., 1., p.accent)
                .size(130. * u, 24. * u)
                .center()
                .radius(4. * u)
                .hover_fill(p.panel)
                .on_press(|s: &mut Studio, _tx: &mut Tx| {
                    s.layout.recents.clear();
                    s.layout.mark();
                })
                .child(p.label("Clear history", 12., 500., p.dim))
                .absolute(recent_rel, 22. * u + 62. * u * 6. + 4. * u),
        );
    }
    root = root.child(columns.absolute(margin, top));

    // Recovery band: verified offers in a card that reserves real layout
    // space — the columns shifted down above rather than overlapping. One
    // offer stays a straightforward card; competing projects get a row each,
    // scrolling past four. Dismissal is session-scoped and never touches disk.
    if !rows_data.is_empty() {
        let card_w = (w - 64. * u).min(720. * u);
        let rx = (w - card_w) / 2.;
        let single = rows_data.len() == 1;
        let mut card = el()
            .key("welcome-recovery")
            .size(card_w, recovery_card_h)
            .fill(p.panel)
            .radius(6. * u)
            .border(1., p.accent);
        // Everything the card shows lives inside one scroll viewport clipped
        // to the capped height: at natural size nothing scrolls and the
        // layout is pixel-identical, and when the strip cap constrains the
        // card every row and action stays reachable by scrolling instead of
        // painting into the strip below. The dismiss action stays fixed
        // outside the viewport so it never scrolls away.
        let mut interior = el()
            .key("welcome-recovery-interior")
            .size(card_w, recovery_card_h)
            .scroll(ScrollSpec::default());
        if single {
            let row = &rows_data[0];
            interior = interior
                .child(
                    p.label(
                        format!("Unsaved work found in {} — your changes are safe", row.name),
                        13.5,
                        650.,
                        p.accent,
                    )
                    .absolute(16. * u, 8. * u),
                )
                .child(
                    p.label(
                        format!(
                            "Autosaved {} · {} — the original stays untouched.",
                            row.age, row.dir
                        ),
                        11.5,
                        500.,
                        p.dim,
                    )
                    .absolute(16. * u, 30. * u),
                );
        } else {
            interior = interior.child(
                p.label(
                    format!(
                        "Unsaved work in {} projects — choose what to recover",
                        rows_data.len()
                    ),
                    13.5,
                    650.,
                    p.accent,
                )
                .absolute(16. * u, 7. * u),
            );
        }
        // Per-row recovery in a clipped scroll region: every offer stays
        // reachable however many projects crashed, while the card itself
        // never grows past four visible rows. Each row is the full-width
        // recovery target with its own keyboard-focusable action.
        let row_h = 30. * u;
        let rows_top = if single { 0. } else { 30. * u };
        let visible_rows = rows_data.len().min(4);
        if !single {
            let name_width = (card_w - 250. * u).max(120. * u);
            let mut list = col()
                .key("welcome-recover-list")
                .size(card_w - 24. * u, visible_rows as f32 * row_h)
                .scroll(ScrollSpec::default());
            for (i, row) in rows_data.iter().enumerate() {
                let checkpoint = row.checkpoint.clone();
                list = list.child(
                    el().key(format!("welcome-recover-row-{i}"))
                        .size(card_w - 30. * u, row_h - 4. * u)
                        .radius(4. * u)
                        .hover_fill(p.bg)
                        .child(
                            p.label(row.name.clone(), 13., 600., p.ink)
                                .size(name_width, row_h - 4. * u)
                                .absolute(0., 0.),
                        )
                        .child(
                            p.label(
                                format!("autosaved {} · {}", row.age, row.dir),
                                11.5,
                                500.,
                                p.dim,
                            )
                            .absolute(0., 15. * u),
                        )
                        .child(
                            el().key(format!("welcome-recover-open-{i}"))
                                .role("button")
                                .label(format!("Recover unsaved work in {}", row.name))
                                .focusable(true)
                                .focus_ring(2., 1., p.accent)
                                .size(86. * u, 22. * u)
                                .center()
                                .radius(4. * u)
                                .fill(p.accent)
                                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                    s.request(Transition::Open(checkpoint.clone()), tx);
                                })
                                .child(p.label("Recover", 11.5, 650., p.bg))
                                .absolute(card_w - 30. * u - 96. * u, 3. * u),
                        ),
                );
            }
            interior = interior.child(list.absolute(12. * u, rows_top));
        }
        // The single-offer Recover action sits inside the compact card.
        if single {
            let checkpoint = rows_data[0].checkpoint.clone();
            interior = interior.child(
                el().key("welcome-recover-open")
                    .role("button")
                    .label(format!("Recover unsaved work in {}", rows_data[0].name))
                    .focusable(true)
                    .focus_ring(2., 1., p.accent)
                    .size(104. * u, 26. * u)
                    .center()
                    .radius(4. * u)
                    .fill(p.accent)
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.request(Transition::Open(checkpoint.clone()), tx);
                    })
                    .child(p.label("Recover", 12.5, 650., p.bg))
                    .absolute(card_w - 128. * u, 15. * u),
            );
        }
        card = card.child(interior.absolute(0., 0.));
        // Dismiss: session-scoped — checkpoints stay exactly where they are.
        card = card.child(
            el().key("welcome-recovery-dismiss")
                .role("button")
                .label("Dismiss recovery offers for this session")
                .focusable(true)
                .focus_ring(2., 1., p.accent)
                .size(22. * u, 22. * u)
                .center()
                .radius(4. * u)
                .hover_fill(p.bg)
                .on_press(|s: &mut Studio, _tx: &mut Tx| {
                    if let Some(welcome) = &mut s.welcome {
                        welcome.recovery_dismissed = true;
                    }
                    s.recovery.dismiss();
                })
                .child(p.label("×", 14., 600., p.dim))
                .absolute(card_w - 30. * u, 6. * u),
        );
        root = root.child(card.absolute(rx, y_card));
    }

    // Bottom strip: demos, learn, setup.
    root = root.child(
        el().size(w - margin * 2., 1.)
            .fill(p.dim.alpha(0.4))
            .absolute(margin, strip_y - 18. * u),
    );

    let demos = demo_projects();
    root = root.child(
        p.label("EXPLORE DEMOS", 12., 700., p.dim)
            .absolute(margin, strip_y),
    );
    for (i, (name, path, blurb)) in demos.iter().enumerate() {
        let path = path.clone();
        let card = el()
            .key(card_key("welcome-demo", i))
            .role("button")
            .label(format!("Open demo project {name}"))
            .size(col_w, 54. * u)
            .radius(6. * u)
            .fill(p.panel)
            .hover_fill(p.bg)
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                if path.is_file() {
                    s.request(Transition::Open(path.clone()), tx);
                }
            })
            .child(
                p.label(name.clone(), 15., 650., p.accent)
                    .absolute(12. * u, 8. * u),
            )
            .child(p.label(*blurb, 12., 450., p.dim).absolute(12. * u, 30. * u));
        root = root.child(card.absolute(margin, strip_y + 22. * u + 60. * u * i as f32));
    }

    // LEARN column.
    let learn_x = recent_x;
    root = root.child(
        p.label("LEARN", 12., 700., p.dim)
            .absolute(learn_x, strip_y),
    );
    type LearnItem = (&'static str, &'static str, fn(&mut Studio, &mut Tx));
    let learn_items: [LearnItem; 3] = [
        (
            "Quick tour",
            "A two-minute guided look at the essentials",
            |s, _| {
                s.tour = Some(crate::tour::State::new());
                s.welcome = None;
            },
        ),
        (
            "Keyboard shortcuts",
            "Every shortcut in one searchable list",
            |s, _| {
                crate::commands::open(s);
                s.welcome = None;
            },
        ),
        (
            "Documentation",
            "Guides included with the application",
            |s, _| {
                crate::dock::help(s);
                s.welcome = None;
            },
        ),
    ];
    for (i, (name, blurb, action)) in learn_items.iter().enumerate() {
        let action = *action;
        let card = el()
            .key(card_key("welcome-learn", i))
            .role("button")
            .label(*name)
            .size(col_w, 40. * u)
            .radius(6. * u)
            .fill(p.panel)
            .hover_fill(p.bg)
            .on_press(move |s: &mut Studio, tx: &mut Tx| action(s, tx))
            .child(p.label(*name, 14., 600., p.ink).absolute(12. * u, 4. * u))
            .child(p.label(*blurb, 11., 450., p.dim).absolute(12. * u, 22. * u));
        root = root.child(card.absolute(learn_x, strip_y + 22. * u + 46. * u * i as f32));
    }

    // A session notice — for example the new-project refusal when the
    // project home cannot be created — must stay visible on the welcome
    // screen too: the studio footer that ordinarily carries it is not
    // rendered here, and an invisible refusal reads as a dead button.
    // The slot is reserved, measured and bounded: the band between the
    // header block (Enter Studio bottoms out at 94u) and the column headers
    // (at 128u) is free across the full width at every window size, unlike
    // the footer strip where the LEARN cards end a few points above it.
    // The text elides against the actual window width — OneDrive-redirected
    // project homes and the longer audio warnings run long — keeping the
    // reason and the retry guidance readable rather than clipping mid-glyph
    // off the window edge.
    if !s.notice.is_empty() {
        let band_w = w - margin * 2.;
        let budget = ((band_w - 16. * u) / (12. * 0.62 * u)).max(12.) as usize;
        let (line1, line2) = wrap_notice(&s.notice, budget);
        let band = el()
            .key("welcome-notice")
            .size(band_w, 31. * u)
            .radius(5. * u)
            .fill(p.panel)
            .child(
                p.label(line1, 12., 600., p.accent)
                    .absolute(10. * u, 2.5 * u),
            );
        let band = if let Some(second) = line2 {
            band.child(
                p.label(second, 12., 600., p.accent)
                    .absolute(10. * u, 15.5 * u),
            )
        } else {
            band
        };
        root = root.child(band.absolute(margin, notice_band_top(u)));
    }
    // Footer: startup behavior + audio status.
    let foot_y = h - 84. * u;
    let behavior = s.layout.startup;
    root = root.child(
        p.label(
            format!("Startup: {} — click to change", behavior.name()),
            13.,
            550.,
            p.dim,
        )
        .absolute(margin, foot_y + 8. * u),
    );
    root = root.child(
        p.control(
            "welcome-startup-next",
            behavior.name(),
            200. * u,
            false,
            |s| {
                s.layout.startup = s.layout.startup.next();
                s.layout.mark();
            },
        )
        .absolute(margin, foot_y + 28. * u),
    );

    let audio = if s.null {
        "No audio device — playback is silent"
    } else {
        "Audio device ready"
    };
    root = root.child(
        p.label(audio, 13., 550., if s.null { p.accent } else { p.dim })
            .absolute(recent_x, foot_y + 8. * u),
    );
    root = root.child(
        p.control(
            "welcome-audio-settings",
            "Audio settings…",
            200. * u,
            false,
            |s| {
                s.welcome = None;
                s.switch(crate::session::Page::Settings);
            },
        )
        .absolute(recent_x, foot_y + 28. * u),
    );
    root
}

/// Poll hook: incrementally fill metadata and drive the recovery scan worker.
pub fn poll(s: &mut Studio) -> bool {
    let Some(welcome) = &mut s.welcome else {
        return false;
    };
    let mut dirty = welcome.tick();
    if !welcome.scan_started {
        let paths: Vec<PathBuf> = s
            .layout
            .recents
            .entries
            .iter()
            .map(|e| e.path.clone())
            .collect();
        let welcome = s.welcome.as_mut().expect("checked above");
        welcome.start_scan(&paths);
    }
    if let Some(welcome) = &mut s.welcome
        && welcome.collect_scan()
    {
        dirty = true;
    }
    if dirty {
        // Queue any recents not yet peeked.
        let paths: Vec<PathBuf> = s
            .layout
            .recents
            .entries
            .iter()
            .map(|e| e.path.clone())
            .collect();
        let welcome = s.welcome.as_mut().expect("checked above");
        for path in paths {
            welcome.queue(path);
        }
    }
    dirty
}

#[cfg(test)]
mod tests {
    use super::{columns_region_bottom, notice_band_top, recovery_anchor, recovery_layout};
    use crate::{Controller, Score, Studio, view};
    use rune::{Env, Runtime};
    use std::path::PathBuf;

    fn demo_studio() -> Studio {
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let source = manifest.join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        Studio::new(Score::load(&source, true).expect("demo loads"))
    }

    fn iso_root(name: &str) -> PathBuf {
        // Not the system temp dir: recent-project memory deliberately excludes
        // temp-tree paths as test fixtures and transient copies, and these
        // tests exercise the real recording path end to end. target/ is the
        // repo's standard scratch space and is cleaned with the build tree.
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        manifest
            .join("target")
            .join(format!("welcome-test-{name}-{}", std::process::id()))
    }

    #[test]
    fn welcome_renders_and_enter_dismisses() -> anyhow::Result<()> {
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.frame(0.);
        assert!(rt.find("welcome-screen").is_some(), "welcome must render");
        assert!(rt.find("welcome-enter").is_some());
        rt.click("welcome-enter");
        rt.frame(0.016);
        assert!(
            rt.find("welcome-screen").is_none(),
            "entering must dismiss the welcome screen"
        );
        assert!(rt.find("studio").is_some(), "studio chrome returns");
        Ok(())
    }

    /// Produce a checkpoint through the real writer: open the project, edit,
    /// snapshot, and wait for the worker's file to land beside the project.
    /// Tests must never fabricate the internal filename format.
    fn genuine_checkpoint(project: &std::path::Path, tempo: f64) -> anyhow::Result<PathBuf> {
        use rizzdaw_rune::controller::recovery::Recovery;
        let mut ctl = Controller::open(project, true)?;
        ctl.set_tempo(tempo)?;
        let mut recovery = Recovery::default();
        // Generations embed real time: only a checkpoint written after this
        // marker belongs to this edit — earlier generations of the same
        // project may already exist beside it.
        let marker = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        anyhow::ensure!(
            recovery.snapshot(&ctl)?,
            "snapshot must accept a dirty edit"
        );
        let dir = project.parent().unwrap().to_path_buf();
        let owner = project.file_name().unwrap().to_string_lossy().to_string();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let _ = recovery.tick(&ctl);
            let fresh = std::fs::read_dir(&dir)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let name = p.file_name().unwrap().to_string_lossy().to_string();
                    name.starts_with(&format!("{owner}.rune_")) && name.ends_with(".rizz")
                })
                .find(|p| embedded_time(p) >= marker);
            if let Some(found) = fresh {
                return Ok(found);
            }
            anyhow::ensure!(
                std::time::Instant::now() < deadline,
                "checkpoint writer never produced a file"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Parse the embedded generation time out of a genuine checkpoint name —
    /// tests use this only to craft ordering controls, never to validate.
    fn embedded_time(checkpoint: &std::path::Path) -> u128 {
        let stem = checkpoint
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let suffix = stem.rsplit(".rune_").next().unwrap().to_string();
        let mut fields = suffix.split('_');
        let _id = fields.next().unwrap();
        fields.next().unwrap().parse().unwrap()
    }

    fn frames(rt: &mut Runtime<Studio>, n: usize) {
        for i in 0..n {
            rt.frame(0.016 * (i as f64 + 1.));
        }
    }

    #[test]
    fn recovery_card_appears_for_crashed_recent_project() -> anyhow::Result<()> {
        // QA journey E6: a project crashes with an autosave checkpoint beside
        // it; bare relaunch must surface the recovery card even though the
        // boot project (the demo) itself has no recovery candidate. The
        // checkpoint here is genuine writer output, not a fabricated name.
        let root = iso_root("recovery");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let crashed = root.join("RecoveryTest.rizz");
        Controller::create(&crashed)?;
        let checkpoint = genuine_checkpoint(&crashed, 177.)?;
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        studio.layout.recents.record(&crashed);
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        // The production poll hook: the scan completes asynchronously after
        // the first frames, exactly as on a real launch — the memo
        // invalidation must repaint it.
        rt.poll = Some(crate::poll);
        frames(&mut rt, 6);
        assert!(
            rt.find("welcome-recovery").is_some(),
            "the recovery card must render for a crashed recent project"
        );
        assert!(
            rt.find("welcome-recover-open").is_some(),
            "the single-offer recover action must be present"
        );
        rt.click("welcome-recover-open");
        rt.frame(0.2);
        assert_eq!(
            rt.state.song.ctl.source(),
            checkpoint.as_path(),
            "recover opens the genuine checkpoint: {}",
            rt.state.song.ctl.source().display()
        );
        assert_eq!(
            rt.state.song.doc().tempo().get(),
            177.,
            "the restored session carries the autosaved edit, not the original"
        );
        assert!(
            rt.state.target.is_none(),
            "a recovered checkpoint is never promoted to an ordinary save target"
        );
        let checkpoint_bytes = std::fs::read(&checkpoint)?;
        rt.frame(0.216);
        assert_eq!(
            std::fs::read(&checkpoint)?,
            checkpoint_bytes,
            "the checkpoint artifact itself is never rewritten by recovery"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn recovery_selects_newest_project_first_in_either_recent_order() -> anyhow::Result<()> {
        // QA's competing-checkpoint control: two genuinely recoverable
        // projects — alphabetical and recents order must be irrelevant, and
        // the musician must be able to choose either row.
        let root = iso_root("competing");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        // Names chosen so alphabetical order opposes recency: AlphaStale is
        // the older edit, ZetaFresh the newer one.
        let alpha = root.join("AlphaStale91.rizz");
        let zeta = root.join("ZetaFresh177.rizz");
        Controller::create(&alpha)?;
        Controller::create(&zeta)?;
        let _alpha_cp = genuine_checkpoint(&alpha, 91.)?;
        let zeta_cp = genuine_checkpoint(&zeta, 177.)?;
        for order in [(&alpha, &zeta), (&zeta, &alpha)] {
            let mut studio = demo_studio();
            studio.welcome = Some(crate::welcome::State::default());
            studio.layout.recents.record(order.0);
            studio.layout.recents.record(order.1);
            let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
            rt.poll = Some(crate::poll);
            frames(&mut rt, 6);
            assert!(
                rt.find("welcome-recovery").is_some(),
                "chooser renders in either order"
            );
            assert!(
                rt.find("welcome-recover-row-0").is_some()
                    && rt.find("welcome-recover-row-1").is_some(),
                "both recoverable projects must be selectable"
            );
            // Zeta's edit is the newer generation: it rows first either way.
            rt.click("welcome-recover-open-0");
            rt.frame(0.2);
            assert_eq!(
                rt.state.song.doc().tempo().get(),
                177.,
                "newest project rows first regardless of recents order"
            );
            assert_eq!(
                rt.state.song.ctl.source(),
                zeta_cp.as_path(),
                "row 0 recovers Zeta's checkpoint"
            );
        }
        // The second row must recover Alpha, the older edit — the musician's
        // choice is honored, never silently overridden.
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        studio.layout.recents.record(&alpha);
        studio.layout.recents.record(&zeta);
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        frames(&mut rt, 6);
        rt.click("welcome-recover-open-1");
        rt.frame(0.2);
        assert_eq!(
            rt.state.song.doc().tempo().get(),
            91.,
            "choosing the second row recovers the older project"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn recovery_prefers_newest_generation_within_one_project() -> anyhow::Result<()> {
        // Multiple generations of one project: the scan must offer the newest
        // valid edit, never the first directory entry. Both checkpoints are
        // genuine writer output; directory enumeration order is arbitrary.
        let root = iso_root("generations");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let project = root.join("GenTest.rizz");
        Controller::create(&project)?;
        let older = genuine_checkpoint(&project, 150.)?;
        // A second, later edit produces a newer generation.
        let newer = genuine_checkpoint(&project, 177.)?;
        assert_ne!(older, newer, "each generation is its own file");
        assert!(
            embedded_time(&newer) > embedded_time(&older),
            "writer generations must increase"
        );
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        studio.layout.recents.record(&project);
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        frames(&mut rt, 6);
        assert!(rt.find("welcome-recovery").is_some());
        rt.click("welcome-recover-open");
        rt.frame(0.2);
        assert_eq!(
            rt.state.song.doc().tempo().get(),
            177.,
            "the newest generation is offered, not the first directory entry"
        );
        assert_eq!(rt.state.song.ctl.source(), newer.as_path());
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn recovery_ignores_invalid_stale_and_reverted_checkpoints() -> anyhow::Result<()> {
        // The invalid matrix — each control exercises exactly one validation
        // path: torn bytes, wrong identity, future generation, a directory
        // wearing a checkpoint name, staleness and the reverted edit.
        let root = iso_root("invalid");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let project = root.join("Mix.rizz");
        Controller::create(&project)?;
        let genuine = genuine_checkpoint(&project, 150.)?;
        let time = embedded_time(&genuine);
        let name = genuine.file_name().unwrap().to_string_lossy().to_string();
        let owner_prefix = "Mix.rizz.rune_";
        let suffix = name.trim_start_matches(owner_prefix);
        let mut fields = suffix.trim_end_matches(".rizz").split('_');
        let id = fields.next().unwrap().to_string();
        let _t = fields.next().unwrap();
        let writer = fields.next().unwrap().to_string();
        let genuine_bytes = std::fs::read(&genuine)?;
        // Staleness control: rewrite the project with identical content so
        // its mtime passes the genuine checkpoint — the checkpoint is valid
        // in every other way, so only the mtime validation can exclude it.
        std::thread::sleep(std::time::Duration::from_millis(30));
        let bytes = std::fs::read(&project)?;
        std::fs::write(&project, &bytes)?;
        // Everything below is written after the rewrite, so none of these
        // controls is stale — each must fall to its own validation path.
        // Torn bytes under a plausible newer-generation name:
        std::fs::write(
            root.join(format!("{owner_prefix}{id}_{}_{writer}.rizz", time + 10)),
            b"torn",
        )?;
        // Valid bytes but the wrong project id:
        std::fs::write(
            root.join(format!(
                "{owner_prefix}00000000-0000-0000-0000-000000000000_{}_{writer}.rizz",
                time + 11
            )),
            &genuine_bytes,
        )?;
        // Valid bytes but a generation impossibly far in the future:
        std::fs::write(
            root.join(format!(
                "{owner_prefix}{id}_{}_{writer}.rizz",
                u128::MAX / 2
            )),
            &genuine_bytes,
        )?;
        // A directory wearing a checkpoint name:
        std::fs::create_dir(root.join(format!("{owner_prefix}{id}_{}_{writer}.rizz", time + 12)))?;
        // Reverted edit: the project's own bytes as the newest generation.
        // Valid in every way — but identical to the saved document, so there
        // is nothing to recover.
        std::fs::write(
            root.join(format!("{owner_prefix}{id}_{}_{writer}.rizz", time + 13)),
            &bytes,
        )?;
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        studio.layout.recents.record(&project);
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        frames(&mut rt, 6);
        assert!(
            rt.find("welcome-recovery").is_none(),
            "invalid, stale and reverted checkpoints must produce no offer"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn recovery_chooser_rows_are_keyboard_reachable_in_scan_order() -> anyhow::Result<()> {
        // Keyboard traversal: the recover actions and the dismissal must be
        // reachable by Tab alone, in the scan's presentation order, and a
        // focused row must activate with Enter — recovery is never mouse-only.
        let root = iso_root("keyboard");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let alpha = root.join("AlphaKeys.rizz");
        let zeta = root.join("ZetaKeys.rizz");
        Controller::create(&alpha)?;
        Controller::create(&zeta)?;
        let _ = genuine_checkpoint(&alpha, 91.)?;
        let _ = genuine_checkpoint(&zeta, 177.)?;
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        studio.layout.recents.record(&alpha);
        studio.layout.recents.record(&zeta);
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        frames(&mut rt, 6);
        assert!(rt.find("welcome-recovery").is_some());
        let tab = |rt: &mut Runtime<Studio>| {
            let event = rune::KeyEvent {
                key: rune::Key::Tab,
                mods: rune::Mods::default(),
            };
            rt.key(event.clone());
            rt.key_up(event);
            rt.frame(0.016);
        };
        // Walk the whole focus ring, collecting where recovery controls sit.
        let mut order = Vec::new();
        for _ in 0..40 {
            tab(&mut rt);
            if let Some(key) = rt.presented_focus_key().map(str::to_string)
                && key.starts_with("welcome-recover")
                && !order.contains(&key)
            {
                order.push(key);
            }
        }
        let pos = |needle: &str| order.iter().position(|k| k == needle);
        assert!(
            pos("welcome-recover-open-0").is_some()
                && pos("welcome-recover-open-1").is_some()
                && pos("welcome-recovery-dismiss").is_some(),
            "every recovery control is keyboard-reachable: {order:?}"
        );
        assert!(
            pos("welcome-recover-open-0") < pos("welcome-recover-open-1"),
            "rows focus in scan order: {order:?}"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn recovery_within_project_follows_generation_not_mtime() -> anyhow::Result<()> {
        // QA control 3: within one project, writer generation order decides —
        // even when file mtimes say otherwise. The older edit is stamped with
        // the NEWER mtime: selection must still restore the newer generation.
        let root = iso_root("gen-vs-mtime");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let project = root.join("GenMtime.rizz");
        Controller::create(&project)?;
        let older = genuine_checkpoint(&project, 150.)?;
        let newer = genuine_checkpoint(&project, 177.)?;
        assert!(embedded_time(&newer) > embedded_time(&older));
        // Invert the mtimes with forward stamps: the stale generation looks
        // newer to the filesystem while both stay newer than their owner.
        let now = std::time::SystemTime::now();
        let hour = std::time::Duration::from_secs(3600);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&newer)?
            .set_modified(now + hour)?;
        std::fs::OpenOptions::new()
            .write(true)
            .open(&older)?
            .set_modified(now + hour * 2)?;
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        studio.layout.recents.record(&project);
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        frames(&mut rt, 6);
        assert!(rt.find("welcome-recovery").is_some());
        rt.click("welcome-recover-open");
        rt.frame(0.2);
        assert_eq!(
            rt.state.song.doc().tempo().get(),
            177.,
            "writer generation decides within a project, never file mtime"
        );
        assert_eq!(rt.state.song.ctl.source(), newer.as_path());
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn recovery_scan_gone_stale_fails_cleanly_without_touching_originals() -> anyhow::Result<()> {
        // QA control 7: the scan is a startup snapshot. If the checkpoint
        // vanishes before the musician clicks, the guarded open must fail
        // with a notice — no panic, no half-opened session, originals intact.
        let root = iso_root("stale-scan");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let project = root.join("Vanished.rizz");
        Controller::create(&project)?;
        let original_bytes = std::fs::read(&project)?;
        let checkpoint = genuine_checkpoint(&project, 177.)?;
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        studio.layout.recents.record(&project);
        let boot_source = studio.song.ctl.source().to_path_buf();
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        frames(&mut rt, 6);
        assert!(rt.find("welcome-recover-open").is_some());
        // The crash victim pulls the plug on the checkpoint itself.
        std::fs::remove_file(&checkpoint)?;
        rt.click("welcome-recover-open");
        rt.frame(0.2);
        assert_eq!(
            rt.state.song.ctl.source(),
            boot_source.as_path(),
            "a vanished checkpoint never replaces the live session"
        );
        assert!(
            rt.state.notice.contains("Open:"),
            "the failure surfaces as a notice: {}",
            rt.state.notice
        );
        assert_eq!(
            std::fs::read(&project)?,
            original_bytes,
            "the original project is byte-identical throughout"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn recovered_session_saves_as_sibling_and_survives_rapid_close() -> anyhow::Result<()> {
        // QA control 6: recover, then explicit guarded Save As beside the
        // original — the save succeeds, recents persist through an immediate
        // close, and a reopen carries the recovered content.
        let root = iso_root("save-continuity");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let project = root.join("Continuity.rizz");
        Controller::create(&project)?;
        let original_bytes = std::fs::read(&project)?;
        let _checkpoint = genuine_checkpoint(&project, 177.)?;
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        studio.layout.recents.record(&project);
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        frames(&mut rt, 6);
        rt.click("welcome-recover-open");
        rt.frame(0.2);
        assert_eq!(rt.state.song.doc().tempo().get(), 177.);
        assert!(
            rt.state.target.is_none(),
            "recovery never adopts the checkpoint"
        );
        // The session reset rebuilds paths; redirect layout writes to scratch
        // only afterwards so nothing here can touch the real profile.
        rt.state.paths.local = root.join("config");
        // Explicit Save As to a sibling — the musician's explicit choice,
        // driven through the production file-menu flow.
        let saved = root.join("Continuity Recovered.rizz");
        rt.click("menu-file");
        rt.click("save-as");
        rt.resolve_file_dialog(Some(saved.clone())).unwrap();
        rt.frame(0.2);
        assert!(saved.exists(), "guarded save-as wrote the sibling");
        assert_eq!(
            std::fs::read(&project)?,
            original_bytes,
            "the original project is never overwritten as a side effect"
        );
        // Rapid close straight after the save: the teardown flush must carry
        // the recents entry to disk.
        rt.update(|s, tx| {
            let _ = crate::session::close_request(s, tx);
        });
        let on_disk = std::fs::read_to_string(root.join("config").join("layout.json"))?;
        assert!(
            on_disk.contains("Continuity Recovered.rizz"),
            "the saved sibling persists in recents through rapid close: {on_disk}"
        );
        // Reopening the saved sibling carries the recovered content.
        let reopen = crate::Score::load(&saved, true)?;
        assert_eq!(
            reopen.doc().tempo().get(),
            177.,
            "the saved project reopens with the recovered edit"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn welcome_columns_scroll_to_reveal_overflowed_controls() -> anyhow::Result<()> {
        // The scroll region is functional, not decorative: with the recovery
        // band pushing the columns down, the Open-project control starts
        // clipped below the visible region and the wheel must bring it up.
        let root = iso_root("scrolling");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let project = root.join("ScrollTest.rizz");
        Controller::create(&project)?;
        let _ = genuine_checkpoint(&project, 150.)?;
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        studio.layout.recents.record(&project);
        // A cramped window guarantees overflow even without the card.
        let mut rt = Runtime::new(studio, view, (1280., 700.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        frames(&mut rt, 6);
        assert!(rt.find("welcome-recovery").is_some());
        let (_, before) = rt.find("welcome-open").expect("open control exists");
        for step in 0..30 {
            rt.wheel_event(rune::WheelEvent::new(0., -1.).at(640., 300.));
            rt.frame(0.016 + step as f64 * 0.016);
        }
        let (_, after) = rt.find("welcome-open").expect("open control exists");
        assert!(
            after < before - 20.,
            "scrolling raises overflowed controls into view: before={before} after={after}"
        );
        // And the region itself stays put — only its content moved.
        let region_before = rt.find("welcome-columns").expect("region exists");
        for step in 0..2 {
            rt.wheel_event(rune::WheelEvent::new(0., 1.).at(640., 300.));
            rt.frame(0.2 + step as f64 * 0.016);
        }
        let region_after = rt.find("welcome-columns").expect("region exists");
        assert_eq!(
            region_before, region_after,
            "the scroll region never drifts — content moves inside it"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn recovery_band_never_overlaps_columns_at_any_scale() {
        // The layout contract behind QA's overlap finding: whenever offers
        // exist the columns shift exactly far enough that the card clears the
        // header band, at standard and scaled densities.
        for u in [0.55, 0.8, 1.0, 1.5] {
            for count in 0..9 {
                for notice in [false, true] {
                    let y_card = recovery_anchor(notice, u);
                    let (card, shift) = recovery_layout(count, y_card, u, 800.);
                    if count == 0 {
                        assert_eq!(shift, 0., "no offers means no shift");
                        continue;
                    }
                    let top = 128. * u + shift;
                    assert!(
                        y_card + card + 14. * u <= top + 0.01,
                        "card bottom must clear the columns: count={count} u={u} notice={notice}"
                    );
                }
            }
        }
    }

    #[test]
    fn recovery_card_never_crosses_the_strip_at_any_zoom() {
        // QA's W4/W7/W8 respin matrix (comment-7853267005): the zoomed
        // viewport divides the window height, so 1024x640 logical lays out at
        // h=512 under 125% zoom and h=426.7 under 150% — leaving the natural
        // multi-row card no room above the strip. The card must cap into what
        // genuinely remains and scroll its interior, never crossing
        // strip_y - 26u. u stays at its 1.0 floor at these widths; the zoom
        // enters through h. Sweep count over QA's exact {0,1,2,4,8} with and
        // without an active notice; zero offers renders no card at all.
        for (h, u) in [(640., 1.0_f32), (512., 1.0), (426.6667, 1.0)] {
            for count in [0usize, 1, 2, 4, 8] {
                for notice in [false, true] {
                    let y_card = recovery_anchor(notice, u);
                    let (card, _) = recovery_layout(count, y_card, u, h);
                    let strip_bound = h - 250. * u - 18. * u - 8. * u;
                    if count == 0 {
                        assert_eq!(card, 0., "no offers means no card: h={h} notice={notice}");
                        continue;
                    }
                    assert!(
                        y_card + card <= strip_bound + 0.01,
                        "card bottom crosses the strip: h={h} count={count} notice={notice} bottom={} bound={strip_bound}",
                        y_card + card
                    );
                }
            }
        }
        // QA's literal requested sweep: h=640 across scales u in {1.0,1.25,1.5}
        // with and without an active notice — a conservative superset of what
        // the framework produces at that height, covering any future scale
        // curve.
        for u in [1.0_f32, 1.25, 1.5] {
            for count in [0usize, 1, 2, 4, 8] {
                for notice in [false, true] {
                    let y_card = recovery_anchor(notice, u);
                    let (card, _) = recovery_layout(count, y_card, u, 640.);
                    let strip_bound = 640. - 250. * u - 18. * u - 8. * u;
                    if count == 0 {
                        assert_eq!(card, 0., "no offers means no card: u={u} notice={notice}");
                        continue;
                    }
                    assert!(
                        y_card + card <= strip_bound + 0.01,
                        "h640 sweep: card bottom crosses the strip: u={u} count={count} notice={notice} bottom={} bound={strip_bound}",
                        y_card + card
                    );
                }
            }
        }
        // Comfortable sizes keep the natural heights — the cap must not
        // shrink the card where room genuinely exists (W1/W3/W5/W6 no regression).
        for (count, natural) in [(1usize, 56.0_f32), (2, 100.0), (3, 130.0), (4, 160.0)] {
            let (card, _) = recovery_layout(count, recovery_anchor(true, 1.0), 1.0, 800.);
            assert!(
                (card - natural).abs() < 0.01,
                "comfortable height must keep the natural card: count={count} card={card} natural={natural}"
            );
        }
    }

    #[test]
    fn clamped_recovery_card_scrolls_every_row_into_reach() -> anyhow::Result<()> {
        // QA comment-7853267005's third invariant, behaviorally: when the
        // strip cap height-clamps the card, every offer row and its Recover
        // action must stay reachable — proven here by scrolling a clipped
        // row into view and clicking it through the production recovery
        // flow. Geometry is exactly W7: 1024x640 logical at 125% zoom lays
        // out at h=512, clamping the four-row card to about two visible
        // rows, with the silent-audio notice active (automatic under the
        // hermetic test driver) for the simultaneous notice+card worst case.
        let root = iso_root("recovery-scroll");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let mut projects = Vec::new();
        for name in ["Alpha", "Beta", "Gamma", "Delta"] {
            let project = root.join(format!("{name}.rizz"));
            Controller::create(&project)?;
            let _ = genuine_checkpoint(&project, 150.)?;
            projects.push(project);
        }
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        for project in &projects {
            studio.layout.recents.record(project);
        }
        let mut rt = Runtime::new(studio, view, (1024., 512.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        frames(&mut rt, 8);
        let (_, card_center_y) = rt.find("welcome-recovery").expect("recovery card present");
        assert!(
            !rt.state.notice.is_empty(),
            "the silent-audio notice must be active for the worst case"
        );
        // find() reports element centres. Derive the visible band from the
        // same layout functions production uses: at h=512 with the notice
        // active the strip cap leaves 103.5 units, so rows one and two show
        // while row four (index 3) is laid out below the band — present in
        // layout, fully clipped by the card interior.
        let u = 1.0_f32;
        let y_card = recovery_anchor(true, u);
        let (card_h, _) = recovery_layout(4, y_card, u, 512.);
        let visible_bottom = y_card + card_h;
        assert!(
            (card_center_y - (y_card + card_h / 2.)).abs() < 1.,
            "the laid-out card matches the geometry functions: center={card_center_y} expected={}",
            y_card + card_h / 2.
        );
        let row_half = 13.;
        let (_, row3_before) = rt
            .find("welcome-recover-row-3")
            .expect("four offers produce four rows");
        assert!(
            row3_before - row_half >= visible_bottom - 0.01,
            "row four must start clipped below the clamped card: row_top={} band_bottom={visible_bottom}",
            row3_before - row_half
        );
        assert!(
            rt.try_click("welcome-recover-open-3").is_err(),
            "a fully clipped Recover action must not be clickable before scrolling"
        );
        // Wheel over the card interior: rows rise into the visible band
        // until row four is fully inside it.
        let mut row3_after = row3_before;
        for step in 0..30 {
            if row3_after + row_half <= visible_bottom {
                break;
            }
            rt.wheel_event(rune::WheelEvent::new(0., -1.).at(512., y_card + 40.));
            rt.frame(0.016 + step as f64 * 0.016);
            row3_after = rt
                .find("welcome-recover-row-3")
                .expect("row stays mounted")
                .1;
        }
        assert!(
            row3_after < row3_before - 20.,
            "scrolling raises the clipped row toward view: before={row3_before} after={row3_after}"
        );
        assert!(
            row3_after + row_half <= visible_bottom + 1.0,
            "the clipped row reaches the visible band: after_bottom={} band_bottom={visible_bottom}",
            row3_after + row_half
        );
        // And the card itself never drifted while scrolling — content moved
        // inside it.
        let (_, card_center_after) = rt.find("welcome-recovery").expect("card still present");
        assert_eq!(
            card_center_y, card_center_after,
            "the card never drifts — scrolling moves content inside it"
        );
        // The strongest reachability proof: the once-clipped row's Recover
        // action now clicks through the production flow and genuinely
        // restores the autosaved edit — tempo 150 came only from the
        // checkpoint, never the project on disk.
        rt.click("welcome-recover-open-3");
        rt.frame(0.2);
        assert_eq!(
            rt.state.song.doc().tempo().get(),
            150.,
            "the recovered session restores the newest autosave content"
        );
        assert!(
            rt.state.target.is_none(),
            "recovery never adopts the checkpoint as the save target"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn notice_band_and_recovery_card_never_overlap() {
        // QA's primary union defect: the notice band occupies 95.5u..126.5u
        // and the recovery card once anchored independently at 96u, painting
        // the two over each other whenever both were active. The card must
        // anchor strictly below the band at every scale, and keep the
        // verified 96u slot when no notice is showing.
        for u in [0.55, 0.8, 1.0, 1.25, 1.5] {
            let band_bottom = notice_band_top(u) + 31. * u;
            let with_notice = recovery_anchor(true, u);
            assert!(
                with_notice >= band_bottom + 6. * u - 0.01,
                "the card must clear the notice band with its gap: u={u}"
            );
            let without_notice = recovery_anchor(false, u);
            assert!(
                (without_notice - 96. * u).abs() < 0.01,
                "no notice means the verified 96u anchor is unchanged: u={u}"
            );
            // And the band itself never moves: simultaneous notice plus
            // recovery is a pure vertical flow, not a repaint of one slot.
            assert!(
                notice_band_top(u) + 31. * u <= with_notice + 0.01,
                "band bottom above card top: u={u}"
            );
        }
    }

    #[test]
    fn columns_region_never_bleeds_into_the_strip() {
        // QA's compact-viewport defect: a minimum-height floor once pushed
        // the columns region past the strip boundary at 1024x640 / 125%
        // zoom, painting CREATE/RECENT over EXPLORE DEMOS/LEARN. The region
        // bottom is now strictly bounded — shrinking to nothing rather than
        // overlapping — at every height, shift and scale.
        for u in [1.0, 1.25, 1.5] {
            for h in [512., 640., 800., 1080.] {
                for shift in [0., 40., 120., 200.] {
                    let top = 128. * u + shift;
                    let bottom = columns_region_bottom(h, top, u);
                    let strip_bound = h - 250. * u - 18. * u - 8. * u;
                    assert!(
                        bottom <= strip_bound + 0.01 || bottom <= top + 0.01,
                        "region bottom must clear the strip or be empty: h={h} u={u} shift={shift} bottom={bottom} bound={strip_bound}"
                    );
                    assert!(
                        bottom >= top - 0.01,
                        "region height is never negative: h={h} u={u} shift={shift}"
                    );
                }
            }
        }
    }

    #[test]
    fn template_flow_creates_configured_project() -> anyhow::Result<()> {
        let root = iso_root("template");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let target = root.join("My Tune.rizz");
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.frame(0.);
        // Electronic production is index 1 in the template list.
        rt.click("welcome-template-1");
        rt.frame(0.016);
        rt.resolve_file_dialog(Some(target.clone())).unwrap();
        rt.frame(0.016);
        let doc = rt.state.song.doc().clone();
        assert!(
            rt.find("welcome-screen").is_none(),
            "opening a project must leave the welcome screen"
        );
        assert_eq!(doc.tracks().len(), 4, "electronic template track count");
        assert_eq!(doc.tracks()[0].name(), "Drums");
        assert!((doc.tempo().get() - 124.0).abs() < 0.01);
        // The template is saved in place — reopening shows the same content.
        let reopened = Controller::open_preserving(&target, true)?;
        assert_eq!(reopened.project().tracks().len(), 4);
        // And the new project entered recent-project memory.
        assert!(
            rt.state
                .layout
                .recents
                .entries
                .iter()
                .any(|e| e.path.ends_with("My Tune.rizz")),
            "template project must be recorded in recents"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn empty_template_is_one_obvious_action() -> anyhow::Result<()> {
        let root = iso_root("empty");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let target = root.join("Blank.rizz");
        let mut studio = demo_studio();
        studio.welcome = Some(crate::welcome::State::default());
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.frame(0.);
        rt.click("welcome-template-0");
        rt.frame(0.016);
        rt.resolve_file_dialog(Some(target.clone())).unwrap();
        rt.frame(0.016);
        assert_eq!(rt.state.song.doc().tracks().len(), 1);
        assert!((rt.state.song.doc().tempo().get() - 120.0).abs() < 0.01);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn pin_and_remove_update_recents() -> anyhow::Result<()> {
        let mut studio = demo_studio();
        let song_path = PathBuf::from(r"C:\Songs\Test Song.rizz");
        studio.layout.recents.record(&song_path);
        studio.welcome = Some(crate::welcome::State::default());
        let mut rt = Runtime::new(studio, view, (1280., 800.), Env::new(true, 1.));
        rt.frame(0.);
        assert!(rt.find("welcome-pin-0").is_some());
        rt.click("welcome-pin-0");
        rt.frame(0.016);
        assert!(rt.state.layout.recents.entries[0].pinned);
        rt.click("welcome-remove-0");
        rt.frame(0.016);
        assert!(rt.state.layout.recents.entries.is_empty());
        Ok(())
    }

    #[test]
    fn notice_wrap_keeps_reason_and_guidance_visible() {
        // Short notices stay on one line.
        let (line1, line2) = super::wrap_notice("Output unchanged", 80);
        assert_eq!(line1, "Output unchanged");
        assert!(line2.is_none());
        // Long notices split at a word boundary: the reason fills line one
        // and the retry guidance survives on line two rather than being
        // elided off the end of a single line.
        let long = concat!(
            "New project: cannot create the project home ",
            "C:\\Users\\kyle\\Documents\\RizzDAW Projects: ",
            "Cannot create a file when that file already exists. (os error 183) ",
            "- free the path or fix its permissions, then try again"
        );
        let (line1, line2) = super::wrap_notice(long, 90);
        assert!(line1.len() <= 90, "line one respects the budget");
        let line2 = line2.expect("long notice wraps to a second line");
        assert!(
            line2.contains("permissions")
                || line2.contains("try again")
                || line2.contains("free the path"),
            "retry guidance survives on line two: {line1:?} / {line2:?}"
        );
    }
}
