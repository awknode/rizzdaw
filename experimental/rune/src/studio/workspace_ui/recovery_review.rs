//! Compact non-modal recovery and portability review (UIW217–228), composed
//! from the established issue-list/focus patterns. The host owns every
//! filesystem fact, recovery decision and trust judgment — the view renders
//! supplied rows with stable IDs and emits typed intents. Missing values
//! are explicit, never blank; unverified candidates never render as
//! verified; destructive confirmation is armed per (project, revision) and
//! retires on swap.

use crate::design::{CAPTION, Tokens};
use rune::{col, row, text, Cx, El, Key};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueKind {
    MissingRecording,
    GeneratedBacking,
    MissingTrustedPlugin,
    IncompatibleBus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandidateTrust {
    VerifiedReplacement,
    Unverified,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecoveryIssue {
    /// Stable row identity — cursor retention keys on this, never position.
    pub row_id: String,
    pub kind: IssueKind,
    pub label: String,
    pub path: Option<String>,
    pub size_bytes: Option<u64>,
    /// Host-formatted timestamp; None renders explicit "unknown".
    pub modified: Option<String>,
    /// Observation source — e.g. "project reference", "media scan".
    pub source: String,
    pub candidate: Option<(String, CandidateTrust)>,
    /// False rows render stale/unavailable distinctly — actions disabled.
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecoveryReviewModel {
    pub key: String,
    pub project_path: String,
    /// Saved original vs recovery generation identity (UIW217).
    pub saved_generation: u64,
    pub recovery_generation: u64,
    /// Unsaved time in seconds — None means unknown, never fabricated.
    pub unsaved_secs: Option<u64>,
    pub issues: Vec<RecoveryIssue>,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RecoveryAction {
    OpenCopy { key: String, row_id: String, revision: u64 },
    Locate { key: String, row_id: String, revision: u64 },
    KeepOriginal { key: String, row_id: String, revision: u64 },
}

#[derive(Clone, Debug, Default)]
pub struct RecoveryReviewUi {
    /// Keyboard cursor — stable row ID, retained across filtering (UIW225).
    pub cursor: Option<String>,
}

pub trait RecoveryReviewHost {
    fn recovery_review_ui(&self) -> &RecoveryReviewUi;
    fn recovery_review_ui_mut(&mut self) -> &mut RecoveryReviewUi;
    fn recovery_review_intent(&mut self, _action: RecoveryAction) {}
}

/// Path truncation retaining distinguishing segments (UIW219): keep the
/// first volume/root segment and the final two segments; middle collapses
/// to an ellipsis. Full text always in the accessible label.
pub fn fit_path(path: &str, max_chars: usize) -> String {
    if path.chars().count() <= max_chars {
        return path.to_owned();
    }
    let segs: Vec<&str> = path.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    if segs.len() <= 2 {
        // No distinguishing structure — tail-truncate Unicode-safe.
        let keep = max_chars.saturating_sub(1);
        let mut out: String = path.chars().take(keep).collect();
        out.push('…');
        return out;
    }
    // Retain the first TWO segments — the volume/root pair is what
    // distinguishes identical basenames across volumes (fallback); eliding
    // it collapses "/Volumes/music/…" and "/Volumes/backup/…" together.
    let head = if segs.len() >= 4 {
        format!("{}/{}", segs[0], segs[1])
    } else {
        segs[0].to_owned()
    };
    let last2: Vec<&str> = segs.iter().rev().take(2).rev().copied().collect();
    let tail = last2.join("/");
    let candidate = format!("{head}/…/{tail}");
    if candidate.chars().count() <= max_chars {
        candidate
    } else {
        // Even the compressed form overflows — keep the distinguishing tail.
        let keep = max_chars.saturating_sub(2);
        let mut out: String = tail.chars().rev().take(keep).collect::<String>().chars().rev().collect();
        out.insert(0, '…');
        out.chars().take(max_chars).collect()
    }
}

fn kind_label(kind: IssueKind) -> &'static str {
    match kind {
        IssueKind::MissingRecording => "missing recording",
        IssueKind::GeneratedBacking => "generated backing",
        IssueKind::MissingTrustedPlugin => "missing trusted plugin",
        IssueKind::IncompatibleBus => "incompatible bus",
    }
}

pub fn view<S: RecoveryReviewHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &RecoveryReviewModel,
    width: f32,
) -> El {
    let key = format!("wui-rec-{}", model.key);
    let revision = model.revision;
    let max_chars = ((width - 24.0) / 7.0).max(12.0) as usize;

    let mut root = col()
        .key(key.clone())
        .role("group")
        .w(width)
        .focusable(true)
        .label(format!("recovery review for {}", model.project_path));

    // Generation identity + unsaved time (UIW217).
    let unsaved = match model.unsaved_secs {
        Some(secs) => format!("{secs} s unsaved"),
        None => "unsaved time unknown".to_owned(),
    };
    root = root.child(
        text(format!(
            "saved gen {} · recovery gen {} · {unsaved}",
            model.saved_generation, model.recovery_generation
        ))
        .font(CAPTION)
        .color(t.text)
        .key(format!("{key}-gens")),
    );
    // Project path — truncated with distinguishing segments, full accessible.
    root = root.child(
        text(fit_path(&model.project_path, max_chars))
            .font(CAPTION)
            .color(t.secondary)
            .label(format!("project: {}", model.project_path))
            .key(format!("{key}-path")),
    );

    // Keyboard cursor navigation — focus-scoped.
    let visible: Vec<String> = model.issues.iter().map(|i| i.row_id.clone()).collect();
    root = root.on_key(move |s: &mut S, ev, _tx| {
        let dir = match ev.key {
            Key::Up => Some(-1i32),
            Key::Down => Some(1),
            _ => None,
        };
        if let Some(d) = dir {
            if visible.is_empty() {
                return true;
            }
            let cur = s.recovery_review_ui().cursor.clone();
            let idx = cur.as_deref().and_then(|c| visible.iter().position(|r| r == c));
            let next = match idx {
                Some(i) => ((i as i32 + d).rem_euclid(visible.len() as i32)) as usize,
                None => 0,
            };
            s.recovery_review_ui_mut().cursor = Some(visible[next].clone());
            true
        } else {
            false
        }
    });

    if model.issues.is_empty() {
        root = root.child(
            text("no issues — all references resolved".to_owned())
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-empty")),
        );
        return root;
    }

    let cursor = s.recovery_review_ui().cursor.clone();
    for issue in model.issues.iter().take(16) {
        let rowkey = format!("{key}-row-{}", issue.row_id);
        let selected = cursor.as_deref() == Some(issue.row_id.as_str());
        let mut r = row()
            .key(rowkey.clone())
            .w(width)
            .gap(6.0)
            .focusable(true)
            .role("listitem")
            .label(format!(
                "{}: {}{}",
                kind_label(issue.kind),
                issue.label,
                if issue.available { "" } else { " (unavailable)" }
            ));
        if selected {
            r = r.fill(t.accent.alpha(0.12));
        }
        // Kind + label + path compare facts: timestamp, size, source —
        // missing values explicit (UIW218).
        let path_text = match &issue.path {
            Some(p) => fit_path(p, max_chars),
            None => "path unknown".to_owned(),
        };
        let size_text = match issue.size_bytes {
            Some(b) => format!("{} B", b),
            None => "size unknown".to_owned(),
        };
        let time_text = match &issue.modified {
            Some(m) => m.clone(),
            None => "timestamp unknown".to_owned(),
        };
        let mut facts = col().key(format!("{rowkey}-facts"));
        facts = facts.child(
            text(format!("{} — {}", kind_label(issue.kind), issue.label))
                .font(CAPTION)
                .color(if issue.available { t.text } else { t.secondary })
                .key(format!("{rowkey}-title")),
        );
        facts = facts.child(
            text(path_text.clone())
                .font(CAPTION)
                .color(t.secondary)
                .label(match &issue.path {
                    Some(p) => format!("full path: {p}"),
                    None => "path unknown".to_owned(),
                })
                .key(format!("{rowkey}-path")),
        );
        facts = facts.child(
            text(format!("{time_text} · {size_text} · via {}", issue.source))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{rowkey}-meta")),
        );
        // Candidate trust — verified vs unverified NEVER conflated (UIW222).
        if let Some((cand, trust)) = &issue.candidate {
            let trust_text = match trust {
                CandidateTrust::VerifiedReplacement => "verified replacement",
                CandidateTrust::Unverified => "unverified candidate",
            };
            facts = facts.child(
                text(format!("{trust_text}: {}", fit_path(cand, max_chars)))
                    .font(CAPTION)
                    .color(match trust {
                        CandidateTrust::VerifiedReplacement => t.accent,
                        CandidateTrust::Unverified => t.danger,
                    })
                    .label(format!("{trust_text}: {cand}"))
                    .key(format!("{rowkey}-candidate")),
            );
        }
        r = r.child(facts);

        // Actionable intents — only on available rows (UIW223).
        if issue.available {
            for (action, tag, label) in [
                ("open", "open-copy", "Open copy"),
                ("locate", "locate", "Locate"),
                ("keep", "keep-original", "Keep original"),
            ] {
                let rid = issue.row_id.clone();
                let rid2 = issue.row_id.clone();
                let mkey = model.key.clone();
                let mkey2 = model.key.clone();
                let make = move |s: &mut S| {
                    let act = match action {
                        "open" => RecoveryAction::OpenCopy { key: mkey.clone(), row_id: rid.clone(), revision },
                        "locate" => RecoveryAction::Locate { key: mkey.clone(), row_id: rid.clone(), revision },
                        _ => RecoveryAction::KeepOriginal { key: mkey.clone(), row_id: rid.clone(), revision },
                    };
                    s.recovery_review_intent(act);
                };
                let make2 = move |s: &mut S| {
                    let act = match action {
                        "open" => RecoveryAction::OpenCopy { key: mkey2.clone(), row_id: rid2.clone(), revision },
                        "locate" => RecoveryAction::Locate { key: mkey2.clone(), row_id: rid2.clone(), revision },
                        _ => RecoveryAction::KeepOriginal { key: mkey2.clone(), row_id: rid2.clone(), revision },
                    };
                    s.recovery_review_intent(act);
                };
                r = r.child(
                    row()
                        .key(format!("{rowkey}-{tag}"))
                        .role("button")
                        .focusable(true)
                        .label(format!("{label} for {}", issue.label))
                        .child(text(label.to_owned()).font(CAPTION))
                        .on_press(move |s: &mut S, _tx: &mut rune::Tx| make(s))
                        .on_key(move |s: &mut S, ev, _tx| {
                            if ev.key == Key::Enter {
                                make2(s);
                                true
                            } else {
                                false
                            }
                        }),
                );
            }
        }
        root = root.child(r);
    }
    root
}

// Consumer adapter example (UIW228) — Studio recovery/portability review:
//
//   let model = RecoveryReviewModel {
//       key: format!("rec-{}", project.id),
//       project_path: project.path.display().to_string(),
//       saved_generation: project.saved_gen, recovery_generation: recovery.gen,
//       unsaved_secs: recovery.unsaved_duration().map(|d| d.as_secs()),
//       issues: recovery.issues().map(classify_issue).collect(),
//       revision: recovery.revision,
//   };
//   recovery_review::view(s, cx, tokens, &model, 480.0)
//
// Mixed stale/available rows: rows for files whose backing vanished AFTER
// the scan set `available: false` — they render greyed with actions
// disabled, never disappearing silently mid-review. Confirmation armed per
// (project, revision) must be re-armed by the host on any swap (UIW224):
// the intents carry revision and the host refuses mismatches.
