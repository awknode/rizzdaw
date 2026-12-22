//! UIW349–360: stereo export report adapter for the downstream offline
//! controller's delivered measurements. Additive module — no existing public
//! struct gains fields, so every current literal compiles unchanged. Passive
//! per refresh: the host owns measurement truth, snapshot identity and every
//! mutation; the adapter renders supplied truth and emits typed intents
//! carrying stable track ID + snapshot + session + revision for retirement.
//!
//! Consumer note: stereo export data arrives from the offline controller
//! post-render — this adapter consumes exactly that delivered shape, never
//! measuring anything itself.

use crate::design::{Tokens, CAPTION};
use rune::{col, row, text, Cx, El, Key};

/// 349/350/351/353/355: one stereo measurement, exact per channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StereoMeasure {
    /// 349/352: peak dBFS per channel [L, R].
    pub peak: [f32; 2],
    /// 350/352: RMS dBFS per channel [L, R].
    pub rms: [f32; 2],
    /// 353: exact clipped sample counts per channel [L, R].
    pub clipped: [u64; 2],
    /// 351: pre-clamp overload peak dBFS per channel — SEPARATE from the
    /// post-clamp measurement; present only when the pre-clamp signal
    /// exceeded 0 dBFS. Never merged into the delivered peak.
    pub pre_clamp_overload: Option<[f32; 2]>,
    /// 355: pre-dither exact zero — the channel was exactly digital zero
    /// before dither. Distinct from measured-quiet and from no-report.
    pub pre_dither_zero: [bool; 2],
}

/// 354: measurement availability is explicit — no report is not silence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StemMeasure {
    /// No measurement exists — distinct from silence and from zero.
    NoReport,
    Measured(StereoMeasure),
}

#[derive(Clone, Debug)]
pub struct StereoStem {
    /// 358: stable track identity — carried in intents; index validated
    /// host-side against this id, never trusted alone.
    pub track_id: String,
    pub track_index: u32,
    pub label: String,
    pub measure: StemMeasure,
}

#[derive(Clone, Debug)]
pub struct StereoReportModel {
    pub key: String,
    pub job: String,
    /// 359: snapshot identity — a changed snapshot retires every in-flight
    /// inspection.
    pub snapshot: u64,
    /// Master bus measurement — same contract as stems.
    pub master: StemMeasure,
    pub stems: Vec<StereoStem>,
    /// 356: compact page state — host-owned paging over stems.
    pub page: u32,
    pub page_size: u32,
    pub session: u64,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub enum StereoReportAction {
    /// 357/358: inspect one stem — stable id + index + snapshot carried so
    /// the host validates and retires stale inspections.
    Inspect {
        key: String,
        track_id: String,
        track_index: u32,
        snapshot: u64,
        session: u64,
        revision: u64,
    },
    /// 356: page navigation.
    Page { key: String, page: u32, session: u64, revision: u64 },
}

pub trait StereoReportHost {
    fn stereo_report_intent(&mut self, _action: StereoReportAction) {}
}

/// Long track name fallback: ellipsize the middle, preserve both ends.
pub fn ellipsize_name(name: &str, max_chars: usize) -> String {
    let len = name.chars().count();
    if len <= max_chars {
        return name.into();
    }
    let keep = max_chars.saturating_sub(1) / 2;
    let front: String = name.chars().take(keep).collect();
    let back: String = {
        let skip = len.saturating_sub(keep);
        name.chars().skip(skip).collect()
    };
    format!("{front}…{back}")
}

fn dbfs(v: f32) -> String {
    if v.is_finite() { format!("{v:+.1} dBFS") } else { "—".into() }
}

/// Per-channel measurement text: exact peak/RMS/clips, pre-clamp overload
/// separate, pre-dither exact zero distinct from quiet. Silent single
/// channel fallback: one channel exactly zero while the other is measured —
/// stated per channel, never averaged away.
pub fn measure_text(m: &StereoMeasure) -> String {
    let mut parts = vec![format!(
        "peak L {} R {} · RMS L {} R {}",
        dbfs(m.peak[0]), dbfs(m.peak[1]), dbfs(m.rms[0]), dbfs(m.rms[1])
    )];
    if m.clipped != [0, 0] {
        parts.push(format!("clipped samples L {} R {}", m.clipped[0], m.clipped[1]));
    }
    if let Some(pre) = m.pre_clamp_overload {
        parts.push(format!(
            "pre-clamp overload L {} R {} — before clamping, not the delivered peak",
            dbfs(pre[0]), dbfs(pre[1])
        ));
    }
    for (ch, name) in [(0usize, "left"), (1usize, "right")] {
        if m.pre_dither_zero[ch] {
            let other = 1 - ch;
            if m.pre_dither_zero[other] {
                parts.push("both channels exactly zero pre-dither — true digital silence".into());
                break;
            }
            parts.push(format!(
                "{name} channel exactly zero pre-dither — distinct from measured quiet or missing data"
            ));
        }
    }
    parts.join(" · ")
}

pub fn view<S: StereoReportHost + 'static>(
    s: &S,
    _cx: &mut Cx<S>,
    t: Tokens,
    model: &StereoReportModel,
    width: f32,
) -> El {
    let _ = s;
    let key = format!("wui-srp-{}", model.key);
    let (session, revision) = (model.session, model.revision);
    let mkey = model.key.clone();

    let measured = model.stems.iter().filter(|st| matches!(st.measure, StemMeasure::Measured(_))).count();
    let mut root = col()
        .key(key.clone())
        .w(width)
        .role("group")
        .focusable(true)
        .label(format!(
            "stereo export report job {} — {} of {} stems measured, page {} of {}",
            model.job,
            measured,
            model.stems.len(),
            model.page + 1,
            (model.stems.len() as u32).max(1).div_ceil(model.page_size.max(1)),
        ))
        .gap(2.0);

    // 349/350/351/353/355 master line — distinct from stems.
    root = root.child(
        text("master".to_owned()).font(CAPTION).color(t.text).key(format!("{key}-master-label")),
    );
    match &model.master {
        StemMeasure::NoReport => {
            root = root.child(
                text("master: no report — measurement never delivered, NOT silence".to_owned())
                    .font(CAPTION)
                    .color(t.warning)
                    .key(format!("{key}-master-noreport")),
            );
        }
        StemMeasure::Measured(m) => {
            root = root.child(
                text(format!("master · {}", measure_text(m)))
                    .font(CAPTION)
                    .color(t.text)
                    .key(format!("{key}-master-measure")),
            );
        }
    }

    // 356: compact paging — bounded slice, exact overflow count.
    let page_size = model.page_size.max(1) as usize;
    let start = (model.page as usize) * page_size;
    let end = (start + page_size).min(model.stems.len());
    let visible = if start < model.stems.len() { &model.stems[start..end] } else { &[][..] };
    let overflow = model.stems.len().saturating_sub(end);

    for stem in visible {
        let sk = format!("{key}-stem-{}", stem.track_id);
        let shown = ellipsize_name(&stem.label, 26);
        let line = match &stem.measure {
            StemMeasure::NoReport => format!("{shown} — no report"),
            StemMeasure::Measured(m) => format!("{shown} · {}", measure_text(m)),
        };
        root = root.child(
            text(line)
                .font(CAPTION)
                .color(if matches!(stem.measure, StemMeasure::NoReport) { t.warning } else { t.text })
                .key(format!("{sk}-text")),
        );
        // 357: keyboard inspect — named action per stem, stable id carried.
        let tid = stem.track_id.clone();
        let tid2 = stem.track_id.clone();
        let tix = stem.track_index;
        let snap = model.snapshot;
        let mk2 = mkey.clone();
        let mk3 = mkey.clone();
        root = root.child(
            row()
                .key(format!("{sk}-inspect"))
                .role("button")
                .focusable(true)
                .label(format!("inspect {} — track index {}", stem.label, stem.track_index))
                .child(text("inspect".to_owned()).font(CAPTION).color(t.accent))
                .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                    s.stereo_report_intent(StereoReportAction::Inspect {
                        key: mk2.clone(), track_id: tid.clone(), track_index: tix,
                        snapshot: snap, session, revision,
                    });
                })
                .on_key(move |s: &mut S, ev, _tx| {
                    if ev.key == Key::Enter {
                        s.stereo_report_intent(StereoReportAction::Inspect {
                            key: mk3.clone(), track_id: tid2.clone(), track_index: tix,
                            snapshot: snap, session, revision,
                        });
                        true
                    } else {
                        false
                    }
                }),
        );
    }
    if overflow > 0 {
        root = root.child(
            text(format!("+{overflow} more stems on later pages"))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-overflow")),
        );
    }

    // 356: paging controls — named, keyboard accessible.
    let total_pages = (model.stems.len() as u32).max(1).div_ceil(model.page_size.max(1));
    if total_pages > 1 {
        for (tag, lbl, target, enabled) in [
            ("prev", "previous report page", model.page.wrapping_sub(1), model.page > 0),
            ("next", "next report page", model.page + 1, model.page + 1 < total_pages),
        ] {
            if !enabled {
                continue;
            }
            let mk4 = mkey.clone();
            let mk5 = mkey.clone();
            root = root.child(
                row()
                    .key(format!("{key}-page-{tag}"))
                    .role("button")
                    .focusable(true)
                    .label(lbl)
                    .child(text(lbl.to_owned()).font(CAPTION).color(t.accent))
                    .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                        s.stereo_report_intent(StereoReportAction::Page {
                            key: mk4.clone(), page: target, session, revision,
                        });
                    })
                    .on_key(move |s: &mut S, ev, _tx| {
                        if ev.key == Key::Enter {
                            s.stereo_report_intent(StereoReportAction::Page {
                                key: mk5.clone(), page: target, session, revision,
                            });
                            true
                        } else {
                            false
                        }
                    }),
            );
        }
    }

    root
}
