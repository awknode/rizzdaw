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
use rune::{Cx, El, Key, col, row, text};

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
}

impl ProgressJob {
    pub fn new_cancellable(job_id: String, label: String, fraction: Option<f32>) -> Self {
        Self { job_id, label, fraction, cancellable: true, state: JobState::Running }
    }
    pub fn new_uncancellable(job_id: String, label: String, fraction: Option<f32>) -> Self {
        Self { job_id, label, fraction, cancellable: false, state: JobState::Running }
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
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProgressListAction {
    Cancel { list: String, job: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProgressListIntent {
    Cancel { list: String, job: String, gesture_id: u64 },
}

pub trait ProgressListHost {
    fn progress_list_ui(&self) -> &ProgressListUi;
    fn progress_list_ui_mut(&mut self) -> &mut ProgressListUi;
    fn progress_list_model(&self, key: &str) -> Option<&ProgressListModel>;
    fn emit_progress_list(&mut self, intent: ProgressListIntent);
}

pub fn reduce<S: ProgressListHost>(s: &mut S, action: ProgressListAction) -> Vec<ProgressListIntent> {
    let ProgressListAction::Cancel { list, job, revision } = action;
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

pub fn dispatch_progress_list<S: ProgressListHost>(s: &mut S, action: ProgressListAction) {
    for intent in reduce(s, action) {
        s.emit_progress_list(intent);
    }
}

pub fn view<S: ProgressListHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &ProgressListModel) -> El {
    let key = format!("wui-prog-{}", model.key);
    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Tasks")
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
        let mut rowel = row()
            .key(format!("{key}-job-{}", job.job_id))
            .child(
                text(format!("{} — {state}", job.label))
                    .font(CAPTION)
                    .color(if active { t.text } else { t.secondary })
                    .key(format!("{key}-label-{i}")),
            );
        // Cancel button: present ONLY for cancellable running jobs — a
        // terminal or uncancellable job renders no dead control.
        if cancellable {
            rowel = rowel.child(
                row()
                    .key(format!("{key}-cancel-{}", job.job_id))
                    .focusable(true)
                    .role("button")
                    .label(format!("cancel {}", job.label))
                    .child(text("cancel").font(CAPTION).color(t.danger).key(format!("{key}-cancel-label-{i}")))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        let live = match s.progress_list_model(&lkey) {
                            Some(m) => m.revision,
                            None => return,
                        };
                        dispatch_progress_list(s, ProgressListAction::Cancel {
                            list: lkey.clone(), job: jid.clone(), revision: live,
                        });
                    })
                    .on_key_preview(move |s: &mut S, ev, _tx| {
                        if ev.key != Key::Enter {
                            return false;
                        }
                        let live = match s.progress_list_model(&lkey2) {
                            Some(m) => m.revision,
                            None => return false,
                        };
                        dispatch_progress_list(s, ProgressListAction::Cancel {
                            list: lkey2.clone(), job: jid2.clone(), revision: live,
                        });
                        true
                    }),
            );
        }
        panel = panel.child(rowel);
    }
    panel
}
