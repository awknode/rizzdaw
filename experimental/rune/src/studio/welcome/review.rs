//! Explicit audio preflight of one Welcome offer. No controller, audio device
//! or plug-in is opened by inspection. Opening still uses the session guards.
use super::{Palette, RecentOffer, Studio, Transition, recovery_activation_key, request_open};
#[path = "review/guard.rs"]
mod guard;
use crate::workspace_ui::recovery_review::{self as ui, RecoveryReviewHost};
use anyhow::{Context, Result, ensure};
pub(super) use guard::Pin;
use rizz_core::ProjectId;
use rune::{Cx, El, ScrollSpec, Tx, el};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
    thread::JoinHandle,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct State {
    ui: ui::RecoveryReviewUi,
    active: Option<Ticket>,
    worker: Option<JoinHandle<Result<Outcome>>>,
    lifetime: Option<Arc<()>>,
    outcome: Option<Outcome>,
    page: usize,
}

#[derive(Clone, PartialEq, Eq)]
struct Ticket {
    session: ProjectId,
    revision: u64,
    token: ProjectId,
    offer: RecentOffer,
    pin: Option<Pin>,
    index: usize,
}

impl Ticket {
    fn current(&self, s: &Studio) -> bool {
        s.session_id == self.session
            && s.song.ctl.document_revision() == self.revision
            && s.prompt.is_none()
            && !s.project_path.active()
            && s.welcome.as_ref().is_some_and(|w| {
                w.review.active.as_ref() == Some(self)
                    && w.offers().get(self.index) == Some(&self.offer)
                    && w.pins.get(self.index) == Some(&self.pin)
            })
    }
}

struct Report {
    model: ui::RecoveryReviewModel,
    unchecked: usize,
    comparison: String,
    links: String,
    times: String,
}

enum Outcome {
    Report(Box<Report>),
    Open { original: bool, checked_at: Instant },
    Failed(String),
}

pub(super) fn interrupt_stale(s: &mut Studio) -> bool {
    let Some(ticket) = s.welcome.as_ref().and_then(|w| w.review.active.as_ref()) else {
        return false;
    };
    if ticket.current(s) {
        return false;
    }
    let state = &mut s.welcome.as_mut().unwrap().review;
    state.clear();
    true
}

fn inspect(ticket: Ticket, alive: Weak<()>) -> Result<Outcome> {
    let offer = &ticket.offer;
    let pin = ticket
        .pin
        .context("Cannot review changed, linked or oversized projects (16 MiB limit).")?;
    let (id, _) =
        guard::generation(&offer.source, &offer.checkpoint).context("Invalid checkpoint owner")?;
    pin.checked(offer, &alive)?;
    let saved = pin.decode(&offer.source, 0)?;
    ensure!(saved.meta().id == id, "Original project identity changed");
    let saved_summary = format!(
        "Saved: {:.1} BPM, {} tracks",
        saved.tempo().get(),
        saved.tracks().len()
    );
    drop(saved);
    ensure!(alive.strong_count() != 0, "Review closed");
    let doc = pin.decode(&offer.checkpoint, 1)?;
    ensure!(doc.meta().id == id, "Checkpoint project identity changed");
    ensure!(
        doc.media().len() <= 4096,
        "Too many audio references for preview"
    );
    let mut owners = BTreeMap::new();
    for track in doc.tracks() {
        for clip in track.clips() {
            if doc.media().contains_key(&clip.media()) {
                owners.entry(clip.media()).or_insert((track.name(), clip));
            }
        }
    }
    let mut issues = Vec::new();
    let mut unchecked = 0;
    let mut budget = 512 << 20;
    let mut unavailable = 0;
    const LIMIT: usize = 128;
    for media in doc.media().values() {
        ensure!(alive.strong_count() != 0, "Review closed");
        let reason = match guard::audio(
            &pin.folder,
            media.path_relative(),
            media.content_hash().as_str(),
            &mut budget,
            &alive,
        ) {
            Ok(guard::Link::Verified) => continue,
            Ok(guard::Link::Missing) => "Missing in folder",
            Ok(guard::Link::Changed) => "Folder copy changed",
            Ok(guard::Link::Unchecked) | Err(_) => {
                unchecked += 1;
                continue;
            }
        };
        unavailable += 1;
        if issues.len() == LIMIT {
            continue;
        }
        let owner = owners.get(&media.id());
        let generated = owner.is_some_and(|(_, clip)| rizz_engine::freeze::has_pattern(clip));
        let name = owner.map_or("Media pool", |(name, _)| *name);
        issues.push(ui::RecoveryIssue {
            row_id: media.id().to_string(),
            kind: if generated {
                ui::IssueKind::GeneratedBacking
            } else {
                ui::IssueKind::MissingRecording
            },
            label: format!("{reason} · {}", super::elide_middle(name, 30)),
            path: Some(
                media
                    .path_relative()
                    .unwrap_or(media.path_absolute())
                    .to_owned(),
            ),
            size_bytes: None,
            modified: None,
            source: "project link".into(),
            candidate: None,
            // These are unavailable files. Repair operates on the entire
            // checkpoint through Media Recovery, never on a guessed row.
            available: false,
        });
    }
    let mut links = format!(
        "Folder audio: {unavailable} unavailable · {unchecked} unchecked · {} total",
        doc.media().len()
    );
    if unavailable > LIMIT {
        links.push_str(&format!(" · first {LIMIT} shown"));
    }
    let comparison = format!(
        "{saved_summary}   →   Checkpoint: {:.1} BPM, {} tracks",
        doc.tempo().get(),
        doc.tracks().len()
    );
    let times = format!(
        "Saved file modified {} · Checkpoint {} · Generation IDs from file contents",
        super::age_label(pin.modified),
        super::age_label(offer.modified)
    );
    let model = ui::RecoveryReviewModel {
        key: ticket.token.to_string(),
        project_path: offer.source.display().to_string(),
        saved_generation: u64::from_str_radix(&pin.hashes[0].to_hex()[..8], 16)?,
        recovery_generation: u64::from_str_radix(&pin.hashes[1].to_hex()[..8], 16)?,
        unsaved_secs: None,
        issues,
        revision: ticket.revision,
    };
    pin.checked(offer, &alive)?;
    Ok(Outcome::Report(Box::new(Report {
        model,
        unchecked,
        comparison,
        links,
        times,
    })))
}

impl State {
    fn clear(&mut self) {
        // Retain the worker slot until the abandoned read has actually stopped.
        self.active = None;
        self.lifetime = None;
        self.outcome = None;
        self.page = 0;
        self.ui.cursor = None;
    }

    pub(super) fn active(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn busy(&self) -> bool {
        self.worker.is_some()
    }

    fn run(&mut self, job: impl FnOnce() -> Result<Outcome> + Send + 'static) {
        self.outcome = None;
        match std::thread::Builder::new()
            .name("rune-review".into())
            .spawn(job)
        {
            Ok(worker) => self.worker = Some(worker),
            Err(_) => {
                self.outcome = Some(Outcome::Failed(
                    "Review could not start. Go back and retry.".into(),
                ))
            }
        }
    }

    pub(super) fn poll(&mut self) -> bool {
        let Some(worker) = self.worker.take_if(|w| w.is_finished()) else {
            return false;
        };
        let result = worker.join();
        if self.active.is_some() {
            self.outcome = Some(match result {
                Ok(Ok(result)) => result,
                Ok(Err(error)) => Outcome::Failed(error.to_string()),
                Err(_) => Outcome::Failed("Review interrupted. Go back and retry.".into()),
            });
        }
        true
    }
}

impl RecoveryReviewHost for Studio {
    fn recovery_review_ui(&self) -> &ui::RecoveryReviewUi {
        &self
            .welcome
            .as_ref()
            .expect("mounted Welcome review")
            .review
            .ui
    }

    fn recovery_review_ui_mut(&mut self) -> &mut ui::RecoveryReviewUi {
        &mut self
            .welcome
            .as_mut()
            .expect("mounted Welcome review")
            .review
            .ui
    }
}

fn action(
    p: &Palette,
    key: &str,
    label: &str,
    width: f32,
    primary: bool,
    press: impl Fn(&mut Studio, &mut Tx) + Clone + 'static,
) -> El {
    p.control(key, label, width, primary, |_| {})
        .on_press(press.clone())
        .on_key(move |s: &mut Studio, event, tx| {
            if !recovery_activation_key(event, tx) {
                return false;
            }
            press(s, tx);
            true
        })
}

pub(super) fn button(s: &Studio, p: &Palette, index: usize) -> El {
    let welcome = s.welcome.as_ref().expect("mounted recovery offers");
    let offer = welcome.offers()[index].clone();
    let pin = welcome.pins.get(index).cloned().flatten();
    let session = s.session_id;
    let revision = s.song.ctl.document_revision();
    let label = format!("Review audio for {}", offer.source.display());
    action(
        p,
        &format!("welcome-review-{index}"),
        "Review audio",
        98.,
        false,
        move |s, tx| {
            let Some(w) = &mut s.welcome else { return };
            if s.session_id != session
                || s.song.ctl.document_revision() != revision
                || s.prompt.is_some()
                || s.project_path.active()
                || w.review.busy()
                || w.review.active.is_some()
                || w.offers().get(index) != Some(&offer)
                || w.pins.get(index) != Some(&pin)
            {
                return;
            }
            let ticket = Ticket {
                session,
                revision,
                token: ProjectId::new(),
                offer: offer.clone(),
                pin: pin.clone(),
                index,
            };
            w.review.active = Some(ticket.clone());
            let alive = Arc::downgrade(w.review.lifetime.insert(Arc::new(())));
            w.review.run(move || inspect(ticket, alive));
            tx.wake_after(std::time::Duration::from_millis(50));
            tx.instant();
        },
    )
    .label(label)
    .disabled(welcome.review.busy())
}

fn back(s: &mut Studio, tx: &mut Tx, token: ProjectId) {
    let Some(w) = &mut s.welcome else { return };
    let Some(ticket) = w.review.active.take_if(|ticket| ticket.token == token) else {
        return;
    };
    w.review.clear();
    if !w.review.busy() {
        tx.focus_when_shown(format!("welcome-review-{}", ticket.index), true);
    }
    tx.instant();
}

fn request(s: &mut Studio, tx: &mut Tx, ticket: &Ticket, original: bool) {
    if !ticket.current(s) {
        return;
    }
    let state = &mut s.welcome.as_mut().unwrap().review;
    let (Some(Outcome::Report(_)), Some(pin), Some(alive)) =
        (&state.outcome, ticket.pin.clone(), &state.lifetime)
    else {
        return;
    };
    let alive = Arc::downgrade(alive);
    let offer = ticket.offer.clone();
    state.run(move || {
        pin.checked(&offer, &alive)?;
        Ok(Outcome::Open {
            original,
            checked_at: Instant::now(),
        })
    });
    tx.wake_after(std::time::Duration::from_millis(50));
    tx.instant();
}

fn finish(s: &mut Studio, tx: &mut Tx, ticket: &Ticket) {
    if !ticket.current(s) {
        interrupt_stale(s);
        return;
    }
    let state = &mut s.welcome.as_mut().unwrap().review;
    let Some(Outcome::Open {
        original,
        checked_at,
    }) = state.outcome
    else {
        return;
    };
    // A suspended window can resume long after the worker checked the files.
    if checked_at.elapsed() > Duration::from_secs(2) {
        state.outcome = Some(Outcome::Failed(
            "Open timed out. Go back and review again.".into(),
        ));
        tx.instant();
        return;
    }
    let path = if original {
        &ticket.offer.source
    } else {
        &ticket.offer.checkpoint
    };
    let Some(pin) = &ticket.pin else { return };
    let generation = pin.hashes[usize::from(!original)];
    // Keep the reviewed generation across a dirty prompt. Cancel returns to
    // the offer list; accepting must not substitute a later save at this path.
    *state = State::default();
    request_open(s, tx, Transition::Reviewed(path.clone(), generation));
}

const PAGE: usize = 2;

pub(super) fn view(s: &Studio, p: &Palette, w: f32, h: f32, cx: &mut Cx<Studio>) -> Option<El> {
    let state = &s.welcome.as_ref()?.review;
    let ticket = state.active.as_ref()?;
    let token = ticket.token;
    let u = p.scale;
    let width = (w - 28. * u).min(760. * u);
    let height = (h - 24. * u).min(428. * u);
    let pad = 16. * u;
    let inner = width - 2. * pad;
    let footer = height - 44. * u;
    let mut panel = el()
        .key("welcome-audio-review")
        .role("dialog")
        .label("Review recovery audio")
        .modal_tx(false, move |s: &mut Studio, tx| back(s, tx, token))
        .size(width, height)
        .radius(8. * u)
        .fill(p.panel)
        .border(1., p.accent)
        .child(
            p.label("Recovery · audio check", 16., 680., p.ink)
                .absolute(pad, pad),
        )
        .child(
            action(p, "review-back", "Back", 76., false, move |s, tx| {
                back(s, tx, token)
            })
            .autofocus()
            .absolute(width - pad - 76. * u, 10. * u),
        );
    let mut body = el()
        .key("review-scroll")
        .size(inner, (footer - 54. * u).max(1.))
        .scroll(ScrollSpec::default());
    let current = ticket.current(s);
    let outcome = current.then_some(state.outcome.as_ref()).flatten();
    match outcome {
        Some(Outcome::Report(report)) => {
            let total = report.model.issues.len();
            let start = state.page * PAGE;
            let model = ui::RecoveryReviewModel {
                key: report.model.key.clone(),
                project_path: report.model.project_path.clone(),
                saved_generation: report.model.saved_generation,
                recovery_generation: report.model.recovery_generation,
                unsaved_secs: report.model.unsaved_secs,
                revision: report.model.revision,
                issues: report
                    .model
                    .issues
                    .iter()
                    .skip(start)
                    .take(PAGE)
                    .cloned()
                    .collect(),
            };
            body = body
                .child(
                    p.label(report.comparison.clone(), 13., 600., p.ink)
                        .key("review-comparison")
                        .absolute(0., 0.),
                )
                .child(
                    p.label(report.links.clone(), 12., 600., p.accent)
                        .key("review-links")
                        .absolute(0., 23. * u),
                )
                .child(
                    p.label(&report.times, 11., 500., p.dim)
                        .absolute(0., 45. * u),
                );
            // The shared empty state says all references resolved. Never
            // display it when an external, linked or oversized file was skipped.
            if total == 0 && report.unchecked != 0 {
                body = body.child(
                    p.label(ui::fit_path(&model.project_path, 64), 12., 500., p.dim)
                        .label(model.project_path.clone())
                        .absolute(0., 66. * u),
                );
            } else {
                body = body.child(
                    ui::view(s, cx, s.direction().tokens(), &model, inner).absolute(0., 66. * u),
                );
            }
            let guidance = if report.unchecked != 0 {
                "External, linked or unreadable files skipped. Open may access external audio."
            } else if total > 0 {
                "Open checks external paths and can locate audio for a repaired copy."
            } else {
                "Use Save As for edits. Collect before moving the song and its audio."
            };
            body = body.child(p.label(guidance, 12., 550., p.ink).absolute(
                0.,
                (66. * u + 50. + 57. * model.issues.len() as f32).max(142. * u),
            ));
            let chosen = ticket.clone();
            panel = panel.child(
                action(
                    p,
                    "review-checkpoint",
                    "Open checkpoint",
                    144.,
                    true,
                    move |s, tx| request(s, tx, &chosen, false),
                )
                .absolute(pad, footer),
            );
            let chosen = ticket.clone();
            panel = panel.child(
                action(
                    p,
                    "review-original",
                    "Open original",
                    124.,
                    false,
                    move |s, tx| request(s, tx, &chosen, true),
                )
                .absolute(pad + 152. * u, footer),
            );
            if total > PAGE {
                let pages = total.div_ceil(PAGE);
                let page = state.page;
                let chosen = ticket.clone();
                panel = panel.child(
                    action(
                        p,
                        "review-next",
                        &format!("Next · {}/{}", page + 1, pages),
                        112.,
                        false,
                        move |s, tx| {
                            if !chosen.current(s) {
                                return;
                            }
                            let review = &mut s.welcome.as_mut().unwrap().review;
                            if review.page == page
                                && matches!(review.outcome, Some(Outcome::Report(_)))
                            {
                                review.page = (page + 1) % pages;
                                review.ui.cursor = None;
                                tx.instant();
                            }
                        },
                    )
                    .absolute(width - pad - 112. * u, footer),
                );
            }
        }
        Some(Outcome::Open { .. }) => {
            // Poll never owns a Tx. Dispatch the validated transition once,
            // from a mounted callback, never while building the view.
            let chosen = ticket.clone();
            body = body.child(
                el().key("review-open-ready")
                    .size(1., 1.)
                    .on_mount(move |s: &mut Studio, tx| finish(s, tx, &chosen)),
            );
        }
        _ => {
            let message = match outcome {
                Some(Outcome::Failed(reason)) => reason.as_str(),
                _ if !current => "Selection changed. Go back and review the project again.",
                _ => "Checking the saved project, checkpoint and audio links…",
            };
            body = body.child(
                p.label(message, 13., 550., p.ink)
                    .key("review-status")
                    .label(message.to_owned())
                    .w(inner),
            );
        }
    }
    Some(
        el().key("welcome-screen").size(w, h).fill(p.bg).child(
            panel
                .child(body.absolute(pad, 48. * u))
                .absolute((w - width) / 2., (h - height) / 2.),
        ),
    )
}
