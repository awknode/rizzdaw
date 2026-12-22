//! Compact reusable export issue list (UIW175–184): reports measured silent
//! stems after export publication. Passive like `cue_meter::compact` — no
//! Cx, no host owner, no new host state model required: the host supplies
//! the complete model per refresh and the view renders exactly that.
//! Truth is three-valued-plus: pending (job in flight) vs no report
//! (completed without measurement) vs measured zero pre-dither vs measured
//! silent stems — never conflated. No automatic unmute, no assumed reason
//! for silence: the list names files, nothing more.

use crate::design::{CAPTION, Tokens};
use rune::{col, row, text, El};

#[derive(Clone, Debug, PartialEq)]
pub enum ExportIssueState {
    /// Job in flight — no results exist yet, nothing is implied.
    Pending,
    /// Job completed but no silent-stem measurement was reported.
    NoReport,
    /// Measurement completed: zero silent stems pre-dither. Explicitly
    /// distinct from NoReport — the measurement happened and was clean.
    CleanZero,
    /// Measured silent stems pre-dither — exact filenames as reported.
    Silent(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportIssueModel {
    pub key: String,
    /// Job generation — replacement retires prior results. The host
    /// supplies only the current job's state; the view holds nothing.
    pub job: u64,
    pub state: ExportIssueState,
    /// Optional master clip warning rendered side-by-side with the count.
    pub master_clipped: bool,
    /// Host-controlled expansion: when false only the compact count line
    /// renders; when true filenames mount bounded (MAX_MOUNTED + overflow).
    pub expanded: bool,
    pub revision: u64,
}

pub const MAX_MOUNTED: usize = 8;

/// Unicode-safe truncation to `max_chars` with an ellipsis marker.
fn fit(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

pub fn view(t: Tokens, model: &ExportIssueModel, width: f32) -> El {
    let key = format!("wui-exi-{}", model.key);
    let mut root = col()
        .key(key.clone())
        .role("group")
        .w(width)
        .label(format!("export issues, job {}", model.job));

    match &model.state {
        ExportIssueState::Pending => {
            root.child(
                text("measuring…".to_owned())
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-pending")),
            )
        }
        ExportIssueState::NoReport => {
            root.child(
                text("no measurement reported".to_owned())
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-noreport")),
            )
        }
        ExportIssueState::CleanZero => {
            root.child(
                text("no silent stems — measured pre-dither".to_owned())
                    .font(CAPTION)
                    .color(t.secondary)
                    .key(format!("{key}-clean")),
            )
        }
        ExportIssueState::Silent(names) => {
            // Compact count line, side-by-side master clip warning.
            let count = names.len();
            let mut count_row = row()
                .key(format!("{key}-count-row"))
                .w(width)
                .gap(8.0)
                .child(
                    text(format!(
                        "{count} silent stem{} — measured pre-dither",
                        if count == 1 { "" } else { "s" }
                    ))
                    .font(CAPTION)
                    .color(t.text)
                    .key(format!("{key}-count")),
                );
            if model.master_clipped {
                count_row = count_row.child(
                    text("master clipped".to_owned())
                        .font(CAPTION)
                        .color(t.danger)
                        .key(format!("{key}-master-clip")),
                );
            }
            root = root.child(count_row);

            if model.expanded {
                // Width-proportional truncation budget: caption glyphs
                // average ~7px at 12pt — conservative per-width char cap.
                let max_chars = ((width - 16.0) / 7.0).max(8.0) as usize;
                for (i, name) in names.iter().take(MAX_MOUNTED).enumerate() {
                    let shown = fit(name, max_chars);
                    let truncated = shown != *name;
                    root = root.child(
                        text(shown)
                            .font(CAPTION)
                            .color(t.secondary)
                            // Full text ALWAYS in the accessible label —
                            // revealed on focus even when visually truncated.
                            .label(if truncated {
                                format!("silent stem: {name} (truncated — focus reads full name)")
                            } else {
                                format!("silent stem: {name}")
                            })
                            .focusable(true)
                            .key(format!("{key}-name-{i}")),
                    );
                }
                if count > MAX_MOUNTED {
                    // Bounded overflow help: first few hidden names plus the
                    // exact remaining count — never the full unbounded list.
                    let hidden: Vec<&str> = names
                        .iter()
                        .skip(MAX_MOUNTED)
                        .take(4)
                        .map(String::as_str)
                        .collect();
                    let rest = count - MAX_MOUNTED - hidden.len();
                    let help = if rest > 0 {
                        format!("hidden: {} … and {rest} more", hidden.join(", "))
                    } else {
                        format!("hidden: {}", hidden.join(", "))
                    };
                    root = root.child(
                        text(format!("+{} more", count - MAX_MOUNTED))
                            .font(CAPTION)
                            .color(t.secondary)
                            .help(help)
                            .key(format!("{key}-overflow")),
                    );
                }
            }
            root
        }
    }
}
