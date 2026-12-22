//! One row per accepted tracked export. A chooser, a typed destination and
//! a synchronous plugin render are not background jobs.
use super::{Page, Product, State, Studio, progress_text};
use crate::workspace_ui::progress_list::{
    self as ui, JobState, ProgressJob, ProgressLayout, ProgressListAction, ProgressListHost,
    ProgressListIntent, ProgressListModel, ProgressListUi,
};
use std::path::PathBuf;

const LIST: &str = "export";

#[derive(Default)]
pub(super) struct Tasks {
    ui: ProgressListUi,
    revision: u64,
    pub(super) model: Option<ProgressListModel>,
}

fn label(product: Product) -> &'static str {
    match product {
        Product::Mix => "WAV mix",
        Product::Stems => "Stems",
        Product::Delivery => "Mix + stems",
    }
}

fn running(out: &State, id: String) -> ProgressJob {
    let name = if out.progress.cancelled() {
        "Cancelling"
    } else {
        label(out.product)
    };
    let fraction = matches!(
        out.progress.stage(),
        "Rendering" | "Saving audio" | "Publishing" | "Complete"
    )
    .then(|| f32::from(out.progress.percent()) / 100.);
    if out.cancellable() {
        ProgressJob::new_cancellable(id, name.into(), fraction)
    } else {
        ProgressJob::new_uncancellable(id, name.into(), fraction)
    }
}

pub(super) fn begin(out: &mut State) {
    let Some(worker) = &out.job else { return };
    // Each export owns a fresh worker. Rust thread IDs are process-unique,
    // including after join and across replacement Studio sessions. Never use
    // the mutable document revision or destination as a job identifier.
    let id = format!("{:?}", worker.thread().id());
    out.tasks.revision = out.tasks.revision.wrapping_add(1);
    out.tasks.model = Some(ProgressListModel {
        key: LIST.into(),
        revision: out.tasks.revision,
        jobs: vec![running(out, id)],
    });
}

pub(super) fn refresh(out: &mut State) {
    let Some(model) = &out.tasks.model else {
        return;
    };
    let row = running(out, model.jobs[0].job_id.clone());
    if let Some(model) = &mut out.tasks.model {
        model.jobs[0] = row;
    }
}

pub(super) fn finish(out: &mut State, result: &std::thread::Result<anyhow::Result<PathBuf>>) {
    let Some(model) = &mut out.tasks.model else {
        return;
    };
    let row = &mut model.jobs[0];
    row.label = label(out.product).into();
    row.fraction = None;
    row.state = match result {
        Ok(_) if out.progress.cancelled() => JobState::Cancelled,
        Ok(Ok(path)) => {
            row.output_path = Some(path.display().to_string());
            JobState::Finished
        }
        Ok(Err(error)) => JobState::Failed(format!("{error:#}")),
        Err(_) => JobState::Failed("Export worker failed".into()),
    };
}

impl ProgressListHost for Studio {
    fn progress_list_ui(&self) -> &ProgressListUi {
        &self.output.tasks.ui
    }
    fn progress_list_ui_mut(&mut self) -> &mut ProgressListUi {
        &mut self.output.tasks.ui
    }
    fn progress_list_model(&self, key: &str) -> Option<&ProgressListModel> {
        self.output
            .tasks
            .model
            .as_ref()
            .filter(|model| model.key == key)
    }

    fn emit_progress_list(&mut self, intent: ProgressListIntent) {
        // A worker's destination is immutable. Keep all path edits in the
        // existing pre-flight form with its snapshot and selection checks.
        let ProgressListIntent::Cancel { list, job, .. } = intent else {
            return;
        };
        if self.page != Page::Output || self.prompt.is_some() || !self.output.cancellable() {
            return;
        }
        if self
            .progress_list_model(&list)
            .is_some_and(|m| m.jobs[0].job_id == job && m.jobs[0].state == JobState::Running)
            && self.output.progress.cancel()
        {
            self.output.message = progress_text(&self.output.progress);
            refresh(&mut self.output);
        }
    }
}

pub(super) fn cancel_action(s: &Studio) -> Option<ProgressListAction> {
    let m = s.progress_list_model(LIST)?;
    s.output.cancellable().then(|| ProgressListAction::Cancel {
        list: m.key.clone(),
        job: m.jobs[0].job_id.clone(),
        revision: m.revision,
    })
}

pub(super) fn dispatch(s: &mut Studio, action: ProgressListAction) {
    ui::dispatch_progress_list(s, action);
}

/// Only show the most recent successfully published stem set. In particular,
/// a chooser rejection or cancelled job must not inherit the last clean result.
pub(super) fn stem_report(s: &Studio, width: f32) -> Option<(rune::El, f32)> {
    use crate::workspace_ui::export_issues::{
        self, ExportIssueModel, ExportIssueState, MAX_MOUNTED,
    };
    let out = &s.output;
    let model = out.tasks.model.as_ref()?;
    let job = model.jobs.first()?;
    if out.busy() || !matches!(job.state, JobState::Finished) || out.manual.is_some() {
        return None;
    }
    let names = out.progress.completed_silent_stems()?;
    let count = names.len();
    let report = ExportIssueModel {
        key: format!("stems-{}", job.job_id),
        job: model.revision,
        revision: model.revision,
        master_clipped: width >= 420.
            && out
                .progress
                .completed_master()
                .is_some_and(|m| m.clipped > 0),
        expanded: true,
        state: if names.is_empty() {
            ExportIssueState::CleanZero
        } else {
            ExportIssueState::Silent(names.to_vec())
        },
    };
    let lines = 1 + count.min(MAX_MOUNTED) + usize::from(count > MAX_MOUNTED);
    let mut face = export_issues::view(s.direction().tokens(), &report, width);
    if count != 0 {
        face = face.help(format!(
            "Silent before dither · check mute, solo, notes and range\n{}",
            names.join("\n")
        ));
    }
    Some((face, lines as f32 * 22. + 8.))
}

pub(super) fn view(s: &Studio, cx: &mut rune::Cx<Studio>, width: f32) -> Option<rune::El> {
    let model = s.progress_list_model(LIST)?;
    let job = &model.jobs[0];
    // The panel provides one full-height, keyboard-operable cancel-render
    // button. Suppress the inline duplicate on the presentation copy only;
    // the original capability still gates the shared reducer.
    let display = if job.state == JobState::Running {
        let live = running(&s.output, job.job_id.clone());
        ProgressJob::new_uncancellable(live.job_id, live.label, live.fraction)
    } else {
        job.clone()
    };
    // The full failure is already in export-status. Never let an unbounded
    // error string or long output path push the action outside the pane.
    let layout = if width >= 720. && job.state == JobState::Finished {
        ProgressLayout::Sidecar
    } else {
        ProgressLayout::Dock
    };
    let shown = ProgressListModel {
        key: model.key.clone(),
        revision: model.revision,
        jobs: vec![display],
    };
    Some(ui::view(s, cx, s.direction().tokens(), &shown, layout).w(width))
}
