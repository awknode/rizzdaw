//! Completed tracked exports only. Keep delivered stereo levels distinct from
//! the engine's pre-clamp master warning and the currently edited mix.
use super::{Page, Palette, Product, Studio, WavDepth};
use crate::workspace_ui::{
    export_issues::{
        self as ui, ExportReportAction, ExportReportHost, ExportReportModel, MAX_MOUNTED,
        ReportCompletion, StemContext, StemMeasurement, StemResult,
    },
    progress_list::JobState,
    stereo_report::StereoMeasure,
};
use rizzdaw_rune::controller::export::StereoLevels;
use rune::{Cx, El};

// A zero channel is -inf dBFS, never an arbitrary meter floor. Convert before
// narrowing so even a sparse, very quiet nonzero RMS remains distinguishable.
fn dbfs(level: f64) -> f32 {
    (20. * level.log10()) as f32
}

fn stereo(levels: StereoLevels) -> StereoMeasure {
    StereoMeasure {
        peak: levels.peak.map(|v| dbfs(v.into())),
        rms: levels.rms.map(dbfs),
        clipped: levels.clipped,
        // The engine supplies one aggregate pre-clamp warning, never L/R.
        pre_clamp_overload: None,
        pre_dither_zero: levels.peak.map(|v| v == 0.),
    }
}

// Keep one focusable row per stem. Its label is also the accessible name.
// Encoder-input overs survive in float WAVs, so only flag clipping for PCM.
fn channel_detail(m: StereoMeasure) -> String {
    let [left, right] = m.clipped;
    let zero = match m.pre_dither_zero {
        [true, false] => " · left zero pre-dither",
        [false, true] => " · right zero pre-dither",
        _ => "", // The existing measurement already names stereo silence.
    };
    format!("samples over 0 dBFS L{left} R{right}{zero}")
}

fn pcm_clipped(m: StereoMeasure, depth: WavDepth) -> bool {
    depth != WavDepth::Float32 && m.clipped != [0; 2]
}

fn measurement(m: StereoMeasure) -> StemMeasurement {
    if m.pre_dither_zero == [true; 2] {
        StemMeasurement::SilentPreDither
    } else {
        StemMeasurement::Measured {
            peak_dbfs: m.peak,
            rms_dbfs: m.rms,
        }
    }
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
        .completed_stems()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .skip(page * MAX_MOUNTED)
        .take(MAX_MOUNTED)
        .map(|(i, stem)| (i, stem, stereo(stem.levels)))
        .map(|(i, stem, m)| StemResult {
            key: i.to_string(),
            label: format!("{} · {}", stem.name, channel_detail(m)),
            measurement: measurement(m),
            // No inference about causes of silence from current mixer state.
            context: StemContext::Normal,
            clipped: pcm_clipped(m, stamp.depth),
            invalid_samples: None,
            track_index: if current {
                s.song
                    .doc()
                    .tracks()
                    .iter()
                    .position(|track| track.id() == stem.track)
            } else {
                None
            },
            is_return: false,
        })
        .collect();
    let master = out.progress.completed_master_stereo().map(stereo);
    Some(ExportReportModel {
        key: format!("{}-{page}", job.job_id),
        job: tasks.revision,
        revision: stamp.revision,
        completion: ReportCompletion::Complete,
        output_path: job.output_path.clone(),
        master_peak_dbfs: master.map(|m| m.peak),
        master_clipped: master.is_some_and(|m| pcm_clipped(m, stamp.depth)),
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
    let delivered = out.progress.completed_master_stereo().map(stereo);
    let master = match (out.product, delivered) {
        (Product::Stems, _) => "Stems only · no master".to_owned(),
        (_, None) => "Master L/R peak and RMS unavailable".to_owned(),
        (_, Some(m)) => {
            let rms = if m.pre_dither_zero == [true; 2] {
                "silent pre-dither".to_owned()
            } else {
                let [l, r] = m.rms;
                format!("RMS L{l:+.1} R{r:+.1} dBFS")
            };
            let overs = out.progress.completed_master().map_or_else(
                || "Pre-clamp clipping unavailable".to_owned(),
                |engine| {
                    format!(
                        "{} clipped channel samples before output clamp",
                        engine.clipped
                    )
                },
            );
            let channels = channel_detail(m);
            format!("Master {rms} · {overs} · after clamp: {channels}")
        }
    };
    let files = out.progress.completed_stems();
    let stems = match (out.product, files) {
        (Product::Mix, _) => "Mix only · no stems".to_owned(),
        (_, None) => "Stem measurements unavailable".to_owned(),
        (_, Some(files)) => {
            let silent = files.iter().filter(|f| f.levels.silent()).count();
            let over = files.iter().filter(|f| f.levels.clipped != [0; 2]).count();
            format!(
                "{} stems · {silent} silent · {over} over 0 dBFS before encoding",
                files.len()
            )
        }
    };
    let status = if !current {
        "Stale report · mix or export settings changed · export again to refresh"
    } else if report.stems.iter().any(|row| row.track_index.is_some()) {
        "Export complete · click a stem or press Enter to inspect its track in Arrange"
    } else {
        "Export complete"
    };
    let missing =
        "Delivered levels before dither · invalid sample counts and silence causes unavailable";
    // Announce totals for the full set, not just the current page.
    let summary = format!("{status}. {master}. {stems}. {missing}.");
    let line_width = width.max(960.);
    let face = ui::report_view(s, cx, s.direction().tokens(), &report, line_width).label(summary);
    let u = p.scale;
    let mut body = rune::col().gap(3.).w(width);
    for (key, text, warn) in [
        ("export-report-status", status, !current),
        (
            "export-report-master",
            master.as_str(),
            out.progress
                .completed_master()
                .is_some_and(|m| m.clipped > 0),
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
    let pages = files.unwrap_or_default().len().div_ceil(MAX_MOUNTED);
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
    let rows = (report.stems.len() + 1 + usize::from(report.master_peak_dbfs.is_some())) as f32
        * 22.
        + 16.;
    Some((
        body.child(rune::row().size(width, rows).scroll_x().child(face)),
        height + rows,
    ))
}

#[test]
fn a_zero_channel_and_a_quiet_tail_do_not_make_a_silent_stem() {
    let levels = StereoLevels {
        frames: 4,
        peak: [0., 1e-7],
        rms: [0., 5e-8],
        clipped: [0; 2],
    };
    let StemMeasurement::Measured {
        peak_dbfs,
        rms_dbfs,
    } = measurement(stereo(levels))
    else {
        panic!("missing stereo levels")
    };
    assert_eq!(peak_dbfs[0], f32::NEG_INFINITY);
    assert_eq!(rms_dbfs[0], f32::NEG_INFINITY);
    assert!((peak_dbfs[1] + 140.).abs() < 0.001);
    assert!((rms_dbfs[1] + 146.0206).abs() < 0.001);
    let detail = channel_detail(stereo(levels));
    assert!(detail.contains("left zero pre-dither"));
    assert!(!detail.contains("right zero"));
}

#[test]
fn encoder_overs_are_channel_counts_not_a_pre_clamp_peak_or_float_clipping() {
    let m = stereo(StereoLevels {
        frames: 4,
        peak: [2., 0.],
        rms: [1.5, 0.],
        clipped: [3, 0],
    });
    assert_eq!(m.pre_clamp_overload, None);
    assert!((m.peak[0] - 6.0206).abs() < 0.001);
    assert!(channel_detail(m).contains("samples over 0 dBFS L3 R0 · right zero pre-dither"));
    assert!(!pcm_clipped(m, WavDepth::Float32));
    assert!(pcm_clipped(m, WavDepth::Pcm24));
    assert!(pcm_clipped(m, WavDepth::Pcm16));
}
