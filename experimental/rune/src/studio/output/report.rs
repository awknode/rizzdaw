//! Completed tracked exports only. The controller reports one master maximum
//! and a list of exact-zero stem filenames, not a manifest or per-channel data.
use super::{Page, Palette, Product, Studio};
use crate::workspace_ui::{
    export_issues::{
        self as ui, ExportReportAction, ExportReportHost, ExportReportModel, MAX_MOUNTED,
        ReportCompletion, StemContext, StemMeasurement, StemResult,
    },
    progress_list::JobState,
};
use rune::{Cx, El};

// controller/export/stems.rs preserves the one-based document index in
// "NN - label.wav", even when empty tracks and buses are skipped. Never use
// the position in the silent subset or match sanitized, non-unique labels.
fn track_index(name: &str, tracks: usize) -> Option<usize> {
    let (number, _) = name.strip_suffix(".wav")?.split_once(" - ")?;
    if number.len() != 2 || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let index = number.parse::<usize>().ok()?.checked_sub(1)?;
    (index < tracks).then_some(index)
}

fn model(s: &Studio) -> Option<ExportReportModel> {
    let out = &s.output;
    let tasks = out.tasks.model.as_ref()?;
    let job = tasks.jobs.first()?;
    let stamp = out.stamp.as_ref()?;
    if !matches!(job.state, JobState::Finished)
        || out.busy()
        || out.manual.is_some()
        || out.choosing
    {
        return None;
    }
    let current = stamp.matches(s);
    let page = out.tasks.report_page;
    let stems = out
        .progress
        .completed_silent_stems()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .skip(page * MAX_MOUNTED)
        .take(MAX_MOUNTED)
        .map(|(i, name)| StemResult {
            key: i.to_string(),
            label: name.clone(),
            measurement: StemMeasurement::SilentPreDither,
            // Neutral presentation: no reported cause, clipping or invalid count.
            context: StemContext::Normal,
            clipped: false,
            invalid_samples: None,
            track_index: if current {
                track_index(name, s.song.doc().tracks().len())
            } else {
                None
            },
            is_return: false,
        })
        .collect();
    Some(ExportReportModel {
        key: format!("{}-{page}", job.job_id),
        job: tasks.revision,
        revision: stamp.revision,
        completion: ReportCompletion::Complete,
        output_path: job.output_path.clone(),
        master_peak_dbfs: None, // A scalar maximum cannot stand in for L/R.
        master_clipped: out
            .progress
            .completed_master()
            .is_some_and(|m| m.clipped > 0),
        stems,
        // The shared stale flag says a *newer export* exists. Those reports
        // retire at choose(). A changed mix instead gets a host warning below
        // and no navigation targets, even if it changed during rendering.
        stale: false,
    })
}

impl ExportReportHost for Studio {
    fn export_report_intent(&mut self, action: ExportReportAction) {
        let ExportReportAction::NavigateToTrack {
            report,
            stem,
            track_index,
            job,
            revision,
        } = action;
        if self.page != Page::Output || self.prompt.is_some() {
            return;
        }
        // Re-resolve at activation: a retained pointer or key event may arrive
        // after undo, selection changes, paging or even a new Studio session.
        let Some(current) = model(self) else { return };
        if current.key != report
            || current.job != job
            || current.revision != revision
            || !current
                .stems
                .iter()
                .any(|row| row.key == stem && row.track_index == Some(track_index))
            || !super::ready(self)
        {
            return;
        }
        let Some((start, _)) = super::range(self).and_then(|r| r.bounds(self.song.doc()).ok())
        else {
            return;
        };
        // Reveal the start of the rendered range without seeking playback,
        // changing the loop or modifying any mixer state.
        self.anchor = start.get();
        self.select_track(track_index);
        self.switch(Page::Arrange);
        self.reveal_track();
        let span = self.song.end / self.zoom as f32;
        self.left = (self.anchor as f32 - 0.1 * span).clamp(0., (self.song.end - span).max(0.));
    }
}

pub(super) fn view(s: &Studio, cx: &mut Cx<Studio>, p: &Palette, width: f32) -> Option<(El, f32)> {
    let report = model(s)?;
    let out = &s.output;
    let current = out.stamp.as_ref()?.matches(s);
    let master = match (out.product, out.progress.completed_master()) {
        (Product::Stems, _) => "Stems only · no master".to_owned(),
        (_, None) => "Master peak and clipping not reported".to_owned(),
        (_, Some(m)) => {
            let peak = if m.peak > 0. {
                format!("peak {:+.2} dBFS", 20. * m.peak.log10())
            } else {
                "silent".to_owned()
            };
            format!("Master {peak} · {} clipped channel samples", m.clipped)
        }
    };
    let names = out.progress.completed_silent_stems();
    let stems = match (out.product, names) {
        (Product::Mix, _) => "Mix only · no stems".to_owned(),
        (_, None) => "Stem silence measurement not reported".to_owned(),
        (_, Some([])) => "No silent stems · measured pre-dither".to_owned(),
        (_, Some([_])) => "1 silent stem pre-dither · silent files only".to_owned(),
        (_, Some(names)) => format!(
            "{} silent stems pre-dither · silent files only",
            names.len()
        ),
    };
    let status = if !current {
        "Stale report · mix or export settings changed · export again to refresh"
    } else if report.stems.iter().any(|row| row.track_index.is_some()) {
        "Export complete · click a silent file or press Enter to inspect its track in Arrange"
    } else {
        "Export complete"
    };
    let missing = if out.product == Product::Mix {
        "Separate L/R peaks, RMS and invalid sample counts unavailable"
    } else {
        "L/R and stem peaks, RMS, stem clipping, invalid counts and silence causes unavailable"
    };
    // The default accessible summary counts model rows as all stems and
    // absent clipping flags as clean. Say exactly what the controller measured.
    let summary = format!("{status}. {master}. {stems}. {missing}.");
    let face = ui::report_view(s, cx, s.direction().tokens(), &report, width).label(summary);
    let u = p.scale;
    let mut body = rune::col().gap(3.).w(width);
    for (key, text, warn) in [
        ("export-report-status", status, !current),
        (
            "export-report-master",
            master.as_str(),
            report.master_clipped,
        ),
        ("export-report-stems", stems.as_str(), false),
        ("export-report-missing", missing, false),
    ] {
        body = body.child(
            p.label(text, 12., 600., if warn { p.accent } else { p.dim })
                .key(key)
                .w(width)
                .truncate()
                .help(text.to_owned()),
        );
    }
    let mut height = 4. * (18. * u + 3.);
    let pages = names.unwrap_or_default().len().div_ceil(MAX_MOUNTED);
    if pages > 1 {
        let page = out.tasks.report_page;
        let mut pager = rune::row().gap(6. * u);
        for (key, label, target) in [
            ("report-prev", "Previous", page.saturating_sub(1)),
            ("report-next", "Next", (page + 1).min(pages - 1)),
        ] {
            let id = report.key.clone();
            pager = pager.child(
                p.control(key, label, 90., false, move |s| {
                    if s.page == Page::Output && model(s).is_some_and(|r| r.key == id) {
                        s.output.tasks.report_page = target;
                    }
                })
                .press_on_return()
                .disabled(target == page),
            );
        }
        body =
            body.child(pager.child(p.label(format!("{} / {pages}", page + 1), 12., 600., p.dim)));
        height += 32. * u + 3.;
    }
    let rows = (report.stems.len() + 1) as f32 * 22. + 16.;
    Some((
        body.child(rune::row().size(width, rows).scroll_x().child(face)),
        height + rows,
    ))
}

#[test]
fn silent_file_targets_use_document_numbers_and_reject_unrecognized_names() {
    assert_eq!(track_index("03 - Bus - 01.wav", 3), Some(2));
    for name in [
        "00 - Lead.wav",
        "04 - Lead.wav",
        "Lead.wav",
        "01 - Lead.mp3",
    ] {
        assert_eq!(track_index(name, 3), None);
    }
}
