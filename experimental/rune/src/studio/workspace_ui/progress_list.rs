//! Dockable task/export progress list (fallback A): every job is host
//! truth — fraction exact when measurable, honestly indeterminate when
//! not, terminal states (finished/failed/cancelled) distinct and final.
//! Cancellation is a typed intent only for jobs the host marks
//! cancellable AND still running; stale jobs — vanished or already
//! terminal — refuse through every path. No fake progress: a job without
//! measurements never shows invented percentages. Self-contained behind
//! `ProgressListHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, col, row, text, text_input};

#[derive(Clone, Debug, PartialEq)]
pub enum JobState {
    Running,
    Finished,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProgressJob {
    /// Host-supplied stable job identifier.
    pub job_id: String,
    pub label: String,
    /// Exact fraction 0..=1 when measurable — `None` is the honest
    /// indeterminate state, never rendered as a percentage.
    pub fraction: Option<f32>,
    /// Host capability truth.
    cancellable: bool,
    pub state: JobState,
    /// Output path for export/output jobs (UIW39) — host truth, `None`
    /// when the job has no output path or the host doesn't track it.
    pub output_path: Option<String>,
    /// Host capability: the output path may be edited before completion.
    pub path_editable: bool,
}

impl ProgressJob {
    pub fn new_cancellable(job_id: String, label: String, fraction: Option<f32>) -> Self {
        Self { job_id, label, fraction, cancellable: true, state: JobState::Running, output_path: None, path_editable: false }
    }
    pub fn new_uncancellable(job_id: String, label: String, fraction: Option<f32>) -> Self {
        Self { job_id, label, fraction, cancellable: false, state: JobState::Running, output_path: None, path_editable: false }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProgressListModel {
    pub key: String,
    pub jobs: Vec<ProgressJob>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgressListUi {
    pub gesture_seq: u64,
    /// Path entry buffer — permanent like all edit buffers (framework
    /// writes through even on focus-off transitions).
    pub path_edit: rune::TextEdit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProgressListAction {
    Cancel { list: String, job: String, revision: u64 },
    /// Typed output-path edit commit (UIW39): real path entry — the host
    /// validates, never the module.
    EditPath { list: String, job: String, path: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProgressListIntent {
    Cancel { list: String, job: String, gesture_id: u64 },
    PathSet { list: String, job: String, path: String, gesture_id: u64 },
}

pub trait ProgressListHost {
    fn progress_list_ui(&self) -> &ProgressListUi;
    fn progress_list_ui_mut(&mut self) -> &mut ProgressListUi;
    fn progress_list_model(&self, key: &str) -> Option<&ProgressListModel>;
    fn emit_progress_list(&mut self, intent: ProgressListIntent);
}

pub fn reduce<S: ProgressListHost>(s: &mut S, action: ProgressListAction) -> Vec<ProgressListIntent> {
    match action {
        ProgressListAction::Cancel { list, job, revision } => {
            let Some(model) = s.progress_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![]; // stale revision
            }
            let Some(j) = model.jobs.iter().find(|j| j.job_id == job) else {
                return vec![]; // stale job: vanished
            };
            // Stale job: already terminal — cancelling finished/failed/cancelled
            // work is meaningless and dispatches nothing.
            if j.state != JobState::Running || !j.cancellable {
                return vec![];
            }
            let ui = s.progress_list_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![ProgressListIntent::Cancel { list, job, gesture_id: id }]
        }
        ProgressListAction::EditPath { list, job, path, revision } => {
            let Some(model) = s.progress_list_model(&list) else { return vec![] };
            if model.revision != revision {
                return vec![];
            }
            let Some(j) = model.jobs.iter().find(|j| j.job_id == job) else { return vec![] };
            // Path editing requires host capability AND a live job — a
            // terminal job's output is fixed history.
            if !j.path_editable || j.state != JobState::Running {
                return vec![];
            }
            let ui = s.progress_list_ui_mut();
            ui.gesture_seq += 1;
            let id = ui.gesture_seq;
            vec![ProgressListIntent::PathSet { list, job, path, gesture_id: id }]
        }
    }
}

pub fn dispatch_progress_list<S: ProgressListHost>(s: &mut S, action: ProgressListAction) {
    for intent in reduce(s, action) {
        s.emit_progress_list(intent);
    }
}

/// Layout variants (UIW39): narrow bottom dock renders one compact line
/// per job; expanded sidecar adds output-path entry and full error text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressLayout {
    Dock,
    Sidecar,
}

pub fn view<S: ProgressListHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &ProgressListModel, layout: ProgressLayout) -> El {
    let key = format!("wui-prog-{}", model.key);
    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Tasks")
        .focusable(true)
        .gap(S1);

    if model.jobs.is_empty() {
        panel = panel.child(
            text("No active tasks.")
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-empty")),
        );
    }

    for (i, job) in model.jobs.iter().enumerate() {
        let progress = match job.fraction {
            Some(f) => format!("{:.0}%", f * 100.0),
            None => "in progress".to_owned(),
        };
        let state = match &job.state {
            JobState::Running => progress,
            JobState::Finished => "finished".to_owned(),
            JobState::Failed(reason) => format!("failed: {reason}"),
            JobState::Cancelled => "cancelled".to_owned(),
        };
        let active = job.state == JobState::Running;
        let cancellable = active && job.cancellable;
        let lkey = model.key.clone();
        let lkey2 = model.key.clone();
        let jid = job.job_id.clone();
        let jid2 = job.job_id.clone();
        // Narrow dock: bounded single-line labels. Sidecar has room for
        // the full text.
        let label_text = match layout {
            ProgressLayout::Dock => super::label_fit::fit(&format!("{} — {state}", job.label), 34),
            ProgressLayout::Sidecar => format!("{} — {state}", job.label),
        };
        let mut rowel = row()
            .key(format!("{key}-job-{}", job.job_id))
            .child(
                text(label_text)
                    .font(CAPTION)
                    .color(if active { t.text } else { t.secondary })
                    .key(format!("{key}-label-{i}")),
            );
        // UIW50: the generation this row was rendered with — cancellation
        // dispatches against it, never the latest token at event time.
        let rendered_revision = model.revision;
        // Cancel button: present ONLY for cancellable running jobs — a
        // terminal or uncancellable job renders no dead control.
        if cancellable && matches!(job.state, JobState::Running) {
            rowel = rowel.child(
                row()
                    .key(format!("{key}-cancel-{}", job.job_id))
                    .focusable(true)
                    .role("button")
                    .label(format!("cancel {}", job.label))
                    .child(text("cancel").font(CAPTION).color(t.danger).key(format!("{key}-cancel-label-{i}")))
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                        if s.progress_list_model(&lkey).is_none() {
                            return;
                        }
                        let gkey = format!("wui-prog-{}", lkey);
                        // UIW50: dispatch against the RENDERED generation,
                        // never the latest token at click time — a click
                        // landing after job replacement cancels exactly
                        // what the user saw or nothing at all.
                        dispatch_progress_list(s, ProgressListAction::Cancel {
                            list: lkey.clone(), job: jid.clone(), revision: rendered_revision,
                        });
                        // Cancellation focus recovery: the clicked button
                        // ceases to exist — focus returns to the list root
                        // rather than dropping to the void.
                        tx.focus(&gkey, true);
                    })
                    .on_key_preview(move |s: &mut S, ev, tx| {
                        if ev.key != Key::Enter {
                            return false;
                        }
                        if s.progress_list_model(&lkey2).is_none() {
                            return false;
                        }
                        let gkey = format!("wui-prog-{}", lkey2);
                        dispatch_progress_list(s, ProgressListAction::Cancel {
                            list: lkey2.clone(), job: jid2.clone(), revision: rendered_revision,
                        });
                        tx.focus(&gkey, true);
                        true
                    }),
            );
        }
        // Sidecar detail: real output-path slot and full error text.
        if layout == ProgressLayout::Sidecar {
            let mut detail = col().key(format!("{key}-detail-{}", job.job_id)).gap(S1);
            if let Some(path) = &job.output_path {
                if job.path_editable && job.state == JobState::Running {
                    let lkey3 = model.key.clone();
                    let jid3 = job.job_id.clone();
                    // Real path entry: typed commit on submit, host validates.
                    detail = detail.child(
                        text_input(&_s.progress_list_ui().path_edit, CAPTION)
                            .key(format!("{key}-path-{}", job.job_id))
                            .label(format!("output path for {}", job.label))
                            .single_line()
                            .h(24.0)
                            .on_edit(|s: &mut S| &mut s.progress_list_ui_mut().path_edit)
                            .on_submit(move |s: &mut S, _tx| {
                                let live = match s.progress_list_model(&lkey3) {
                                    Some(m) => m.revision,
                                    None => return,
                                };
                                let path = s.progress_list_ui().path_edit.text.clone();
                                dispatch_progress_list(s, ProgressListAction::EditPath {
                                    list: lkey3.clone(), job: jid3.clone(), path, revision: live,
                                });
                            }),
                    );
                } else {
                    detail = detail.child(
                        text(format!("out: {}", super::label_fit::fit(path, 48)))
                            .font(CAPTION)
                            .color(t.secondary)
                            .key(format!("{key}-path-label-{i}")),
                    );
                }
            }
            if let JobState::Failed(reason) = &job.state {
                detail = detail.child(
                    text(format!("error: {reason}"))
                        .font(CAPTION)
                        .color(t.danger)
                        .key(format!("{key}-error-{i}")),
                );
            }
            rowel = rowel.child(detail);
        }
        panel = panel.child(rowel);
    }
    panel
}
