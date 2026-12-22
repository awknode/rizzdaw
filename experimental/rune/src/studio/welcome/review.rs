//! Explicit audio preflight of one Welcome offer. No controller, audio device
//! or plug-in is opened by inspection. Opening still uses the session guards.
use super::{Palette, RecentOffer, Studio, open_project, recent_offers, recovery_activation_key};
use crate::workspace_ui::recovery_review::{self as ui, RecoveryReviewHost};
use anyhow::{Context, Result, ensure};
use rizz_core::ProjectId;
use rizz_persist::paths::{MediaLocation, canonical_path, hash_file, resolve_verified_media};
use rune::{Cx, El, ScrollSpec, Tx, el};
use std::{
    collections::BTreeMap,
    fs,
    sync::{Arc, Weak},
    thread::JoinHandle,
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
            })
    }
}

struct Report {
    model: ui::RecoveryReviewModel,
    hashes: [String; 2],
    comparison: String,
    links: String,
    times: String,
}

enum Outcome {
    Report(Box<Report>),
    Open(bool),
    Failed(String),
}

fn fingerprints(offer: &RecentOffer) -> Result<[String; 2]> {
    Ok([hash_file(&offer.source)?, hash_file(&offer.checkpoint)?])
}

fn checked(offer: &RecentOffer, hashes: &[String; 2]) -> Result<()> {
    ensure!(
        recent_offers(std::slice::from_ref(&offer.source)).first() == Some(offer)
            && fingerprints(offer)? == *hashes,
        "Project or checkpoint changed. Go back, dismiss offers, then use Find recovery."
    );
    Ok(())
}

fn inspect(ticket: Ticket, alive: Weak<()>) -> Result<Outcome> {
    let offer = &ticket.offer;
    // Display short content IDs, but validate the entire decoded buffers.
    // Filesystem time alone doesn't identify a take (even on local disks).
    let read = |path: &std::path::Path| -> Result<_> {
        let bytes = fs::read(path)?;
        let doc = rizz_persist::project::decode_any(&bytes, &rizz_persist::NoCodec)?.document;
        Ok((doc, blake3::hash(&bytes).to_string()))
    };
    let (saved, original) = read(&offer.source).context("Cannot read saved project")?;
    let (doc, checkpoint) = read(&offer.checkpoint).context("Cannot read recovery checkpoint")?;
    let hashes = [original, checkpoint];
    checked(offer, &hashes)?;
    let folder = canonical_path(offer.checkpoint.parent().context("No project folder")?)?;
    let mut owners = BTreeMap::new();
    for track in doc.tracks() {
        for clip in track.clips() {
            owners.entry(clip.media()).or_insert((track.name(), clip));
        }
    }
    let mut issues = Vec::new();
    let mut external = 0;
    let mut unavailable = 0;
    const LIMIT: usize = 128;
    for media in doc.media().values() {
        ensure!(alive.strong_count() != 0, "Review closed");
        let reason = match resolve_verified_media(media, Some(&offer.checkpoint)) {
            Ok(MediaLocation::Relative(path)) => {
                // Even a relative path can point outside through a symlink.
                if !canonical_path(&path)?.starts_with(&folder) {
                    external += 1;
                }
                continue;
            }
            Ok(MediaLocation::Absolute(_)) => {
                external += 1;
                continue;
            }
            Ok(MediaLocation::Missing) => "Missing",
            Err(_) => "Changed or unreadable",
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
        "Checkpoint audio: {unavailable} unavailable · {external} external or absolute · {} total",
        doc.media().len()
    );
    if unavailable > LIMIT {
        links.push_str(&format!(" · first {LIMIT} shown"));
    }
    let comparison = format!(
        "Saved: {:.1} BPM, {} tracks   →   Checkpoint: {:.1} BPM, {} tracks",
        saved.tempo().get(),
        saved.tracks().len(),
        doc.tempo().get(),
        doc.tracks().len()
    );
    let times = format!(
        "Saved file modified {} · Checkpoint {} · Generation IDs from file contents",
        super::age_label(fs::metadata(&offer.source)?.modified()?),
        super::age_label(offer.modified)
    );
    let model = ui::RecoveryReviewModel {
        key: ticket.token.to_string(),
        project_path: offer.source.display().to_string(),
        saved_generation: u64::from_str_radix(&hashes[0][..8], 16)?,
        recovery_generation: u64::from_str_radix(&hashes[1][..8], 16)?,
        unsaved_secs: None,
        issues,
        revision: ticket.revision,
    };
    checked(offer, &hashes)?;
    Ok(Outcome::Report(Box::new(Report {
        model,
        hashes,
        comparison,
        links,
        times,
    })))
}

impl State {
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
            {
                return;
            }
            let ticket = Ticket {
                session,
                revision,
                token: ProjectId::new(),
                offer: offer.clone(),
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
    // Keep the worker slot occupied until the abandoned read has finished.
    w.review.lifetime = None;
    w.review.outcome = None;
    w.review.page = 0;
    w.review.ui.cursor = None;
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
    let Some(Outcome::Report(report)) = &state.outcome else {
        return;
    };
    let hashes = report.hashes.clone();
    let offer = ticket.offer.clone();
    state.run(move || {
        checked(&offer, &hashes)?;
        Ok(Outcome::Open(original))
    });
    tx.wake_after(std::time::Duration::from_millis(50));
    tx.instant();
}

fn finish(s: &mut Studio, tx: &mut Tx, ticket: &Ticket) {
    if !ticket.current(s) {
        return;
    }
    let state = &mut s.welcome.as_mut().unwrap().review;
    let Some(Outcome::Open(original)) = state.outcome else {
        return;
    };
    let path = if original {
        &ticket.offer.source
    } else {
        &ticket.offer.checkpoint
    };
    // Cancelling the subsequent dirty prompt returns to the offer list.
    *state = State::default();
    open_project(s, tx, path.clone());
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
                )
                .child(
                    ui::view(s, cx, s.direction().tokens(), &model, inner).absolute(0., 66. * u),
                );
            let guidance = if total > 0 {
                "Open the checkpoint to locate exact audio and save a repaired copy."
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
        Some(Outcome::Open(_)) => {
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
