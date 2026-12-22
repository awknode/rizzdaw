//! Use the portability path treatment on the existing Repair draft. A match
//! here is a reference, not a collected media copy. In particular, neither
//! CollectState::Published nor PublishAdopt describes opening a sibling.
use super::{Palette, Repair, State};
use crate::workspace_ui::portability_collect::ellipsize_path;
use rune::{El, ScrollSpec, col};

pub(super) fn short_path(path: &str, budget: usize) -> String {
    // A project can refer to Windows media even on another platform. Only
    // normalize the display copy; keep the stored spelling for help and I/O.
    let display = path.replace('\\', "/");
    let short = ellipsize_path(&display, budget);
    if short.chars().count() <= budget {
        return short;
    }
    // The shared helper keeps the entire basename. A single name can be
    // wider than the row; keep its extension and the start of the path.
    let head = budget / 2;
    let tail = budget.saturating_sub(head + 1);
    let start: String = display.chars().take(head).collect();
    let end: String = display
        .chars()
        .skip(display.chars().count() - tail)
        .collect();
    format!("{start}…{end}")
}

fn path_line(p: &Palette, width: f32, key: &str, name: &str, path: &str) -> El {
    let budget = (width / (7.5 * p.scale)) as usize;
    let short = short_path(path, budget.saturating_sub(name.len() + 2).max(12));
    let full = format!("{name}: {path}");
    p.label(format!("{name}: {short}"), 13., 550., p.ink)
        .key(key.to_owned())
        .w(width)
        .truncate_middle()
        .label(full.clone())
        .help(full)
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub(super) fn details(
    tree: El,
    state: &State,
    draft: &Repair,
    p: &Palette,
    (w, h): (f32, f32),
    x: f32,
    matched: usize,
) -> El {
    let u = p.scale;
    let issues = draft.issues();
    let item = &issues[state.selected];
    let media = &item.media;
    let original = media.path_absolute();
    let relative = media.path_relative();
    let name = basename(relative.unwrap_or(original));
    let same_name = issues
        .iter()
        .filter(|other| {
            let m = &other.media;
            basename(m.path_relative().unwrap_or(m.path_absolute())).eq_ignore_ascii_case(name)
        })
        .count();
    let width = w - x - 24. * u;
    let note = |key: &str, text: &str| {
        p.label(text, 13., 500., p.dim)
            .key(key.to_owned())
            .w(width)
            .wrap()
    };
    let mut body = col()
        .key(format!("relink-details-{}", state.selected))
        .size(width, h - 130. * u)
        .gap(6. * u)
        .scroll(ScrollSpec::default());
    if !state.message.is_empty() {
        body = body.child(
            p.label(&state.message, 13., 600., p.accent)
                .key("relink-message")
                .w(width)
                .wrap(),
        );
    }
    if let Some((copy, _)) = &state.published {
        body = body
            .child(note("relink-saved", "Copy saved, not opened. Open retries this version without saving again. Back keeps the copy on disk."))
            .child(path_line(p, width, "relink-copy", "Saved project", &copy.to_string_lossy()));
    }
    body = body.child(
        p.label(
            format!("Row {} · {} at inspection", state.selected + 1, item.reason),
            14.,
            650.,
            p.ink,
        )
        .key("relink-reason")
        .w(width)
        .wrap(),
    );
    if same_name > 1 && state.published.is_none() {
        body = body.child(note("relink-ambiguous", &format!("{same_name} rows share this filename. Compare folders and BLAKE3 hashes. Locate each row separately.")));
    }
    body = body.child(path_line(p, width, "relink-original", "Original", original));
    if let Some(path) = relative.filter(|path| *path != original) {
        body = body.child(path_line(p, width, "relink-relative", "Project link", path));
    }
    if let Some(path) = &item.replacement {
        body = body.child(path_line(
            p,
            width,
            "relink-match",
            "Matched at selection",
            &path.to_string_lossy(),
        ));
    } else {
        body = body.child(note(
            "relink-locate-help",
            "Choose a byte-for-byte match. A renamed file is fine.",
        ));
    }
    let hash = format!("BLAKE3: {}", media.content_hash().as_str());
    body = body
        .child(note(
            "relink-format",
            &format!(
                "{} Hz · {} channels · {} frames",
                media.native_rate(),
                media.channels(),
                media.length_frames()
            ),
        ))
        .child(
            p.label(&hash, 12., 500., p.dim)
                .key("relink-hash")
                .w(width)
                .wrap()
                .help(hash),
        );
    if state.published.is_none() {
        body = body
            .child(note("relink-recheck", "Save rechecks the project and audio. If audio moved or changed, locate the original bytes again. If the project changed, reopen it."))
            .child(note("relink-save-help", "Save writes a new .rizz beside the original, then requests Open. It links to audio in place. Use Collect to copy media."));
    }
    tree.child(
        path_line(
            p,
            w - 48. * u,
            "relink-source",
            "Repairing",
            &draft.source().to_string_lossy(),
        )
        .absolute(24. * u, 50. * u),
    )
    .child(
        p.label(
            format!("{matched} / {} MATCHED", issues.len()),
            12.,
            700.,
            p.accent,
        )
        .absolute(24. * u, 77. * u),
    )
    .child(body.absolute(x, 77. * u))
}
