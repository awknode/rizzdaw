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
use super::recents::Recents;
use super::templates::{self, TemplateSpec};
use super::{Palette, Studio};
use crate::session::Transition;
use rizzdaw_rune::design::tooltip_keys;
use rune::{Cx, El, Tx, el};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct State {
    /// Lazily peeked metadata per project path; `None` means unreadable.
    peeks: BTreeMap<PathBuf, Option<Peek>>,
    queue: VecDeque<PathBuf>,
    /// Recovery checkpoints discovered beside recent projects at scan time.
    pub recovery: Vec<PathBuf>,
    scanned: bool,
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

    /// Scan the directories of existing recent entries for recovery
    /// checkpoints — the only cheap cross-project recovery signal at startup,
    /// since checkpoint discovery inside the app is per-open-project.
    pub fn scan_recovery(&mut self, recents: &Recents) {
        if self.scanned {
            return;
        }
        self.scanned = true;
        let mut dirs = Vec::new();
        for entry in &recents.entries {
            if let Some(dir) = entry.path.parent()
                && dir.is_dir()
                && !dirs.contains(&dir.to_path_buf())
            {
                dirs.push(dir.to_path_buf());
            }
        }
        for dir in dirs {
            if let Ok(read) = std::fs::read_dir(&dir) {
                for entry in read.flatten() {
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else { continue };
                    if name.contains(".rune_") && name.ends_with(".rizz") {
                        self.recovery.push(entry.path());
                    }
                }
            }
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

    // CREATE column.
    let create_x = margin;
    let top = 128. * u;
    root = root.child(p.label("CREATE", 12., 700., p.dim).absolute(create_x, top));
    let mut y = top + 22. * u;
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
        root = root.child(card.absolute(create_x, y));
        y += 60. * u;
    }
    root = root.child(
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
            .absolute(create_x, y),
    );

    // RECENT column.
    let recent_x = margin * 2. + col_w;
    root = root.child(
        p.label("RECENT PROJECTS", 12., 700., p.dim)
            .absolute(recent_x, top),
    );
    if s.layout.recents.entries.is_empty() {
        root = root.child(
            p.label(
                "Projects you open will appear here.\nStart with a template or explore the demo below.",
                13.,
                500.,
                p.dim,
            )
            .absolute(recent_x, top + 26. * u),
        );
    } else {
        for row in recent_rows(s, p, recent_x, top + 22. * u, col_w, 62. * u, 6) {
            root = root.child(row);
        }
        root = root.child(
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
                .absolute(recent_x, top + 22. * u + 62. * u * 6. + 4. * u),
        );
    }

    // Recovery: attention card when the engine has a candidate.
    if let Some(candidate) = s.recovery.candidate() {
        let card_w = (w - 64. * u).min(720. * u);
        let rx = (w - card_w) / 2.;
        // Recovery checkpoint names carry the internal `.rune_<id>` infix;
        // strip it so the musician sees their project's name, not plumbing.
        let raw = candidate
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let cleaned = raw
            .split(".rune_")
            .next()
            .unwrap_or(&raw)
            .trim_end_matches(".rizz")
            .to_string();
        root = root.child(
            el().key("welcome-recovery")
                .size(card_w, 56. * u)
                .fill(p.panel)
                .radius(6. * u)
                .border(1., p.accent)
                .child(
                    p.label(
                        format!("Unsaved work found in {cleaned} — your changes are safe"),
                        13.5,
                        650.,
                        p.accent,
                    )
                    .absolute(16. * u, 8. * u),
                )
                .child(
                    p.label(
                        "RizzDAW protects your work automatically. Recover to pick up where you left off.",
                        11.5,
                        500.,
                        p.dim,
                    )
                    .absolute(16. * u, 30. * u),
                )
                .absolute(rx, 108. * u),
        );
        let path = candidate.to_path_buf();
        root = root.child(
            el().key("welcome-recover-open")
                .role("button")
                .label("Recover the unsaved project")
                .focusable(true)
                .focus_ring(2., 1., p.accent)
                .size(104. * u, 26. * u)
                .center()
                .radius(4. * u)
                .fill(p.accent)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.request(Transition::Open(path.clone()), tx);
                })
                .child(p.label("Recover", 12.5, 650., p.bg))
                .absolute(rx + card_w - 116. * u, 108. * u + 15. * u),
        );
    }

    // Bottom strip: demos, learn, setup.
    let strip_y = h - 250. * u;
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
        root = root.child(band.absolute(margin, 95.5 * u));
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

/// Poll hook: incrementally fill metadata and scan recovery once.
pub fn poll(s: &mut Studio) -> bool {
    let Some(welcome) = &mut s.welcome else {
        return false;
    };
    let mut dirty = welcome.tick();
    if !welcome.scanned {
        let recents = s.layout.recents.clone();
        welcome.scan_recovery(&recents);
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
