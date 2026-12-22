//! Explicit, dry project-crop auditions. The shared monitor has a single
//! owner; a finished worker never implies a note-on or permission to install.
use super::{Origin, Studio, Tokens, button, editor, frames::Span, project};
use crate::design::{CAPTION, NUMBER};
use crate::{browser, typing, workspace};
use anyhow::{Context, Result, ensure};
use rizz_core::Document;
use rizzdaw_rune::controller::{
    manifold::{
        grain_voice::{GrainVoice, print},
        granular::GrainSource,
    },
    monitor::Input,
};
use rune::{El, TextEdit, Tx, col, row, text, text_input};
use std::{
    fs,
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::{Duration, Instant},
};

const GATE: Duration = Duration::from_millis(450);
const VELOCITY: f32 = 0.65;
pub(super) const HEIGHT: f32 = 192.;

#[cfg(test)]
#[path = "instrument_tests.rs"]
mod tests;

#[derive(Default)]
pub(super) struct State {
    phrase: TextEdit,
    job: Option<Job>,
    ready: Option<Stamp>,
    gate: Option<(u8, Instant)>,
    message: String,
}

impl State {
    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }
}

struct Stamp {
    selection: project::Selection,
    revision: u64,
    rate: u32,
}

impl Stamp {
    fn current(&self, s: &Studio) -> bool {
        self.selection.current(s)
            && self.rate == s.song.ctl.render_rate()
            && editor::current(s, self.revision)
            && workspace::mounted(s, workspace::Panel::Grains)
    }
}

struct Job {
    stamp: Stamp,
    handle: JoinHandle<Result<Output>>,
}

enum Output {
    Prepared(Box<GrainVoice>),
    Printed(PathBuf, i64),
}

fn monitor_free(s: &Studio) -> bool {
    !s.lost
        && !typing::ready(s)
        && !typing::warming(s)
        && !crate::forge::keybed::eligible(s)
        && !crate::midiin::monitoring(s)
}

pub(super) fn interrupt(s: &mut Studio) {
    let state = &mut s.grain_panel.instrument;
    state.gate = None;
    state.message.clear();
    // An install from the typing worker may have superseded us since the
    // previous poll. In that case neither panic nor enqueue a late release.
    if state
        .ready
        .take()
        .is_some_and(|v| v.selection.session == s.session_id)
        && !typing::ready(s)
    {
        s.song.ctl.panic_monitor();
    }
    // Keep the handle: the panel revision invalidates publication while the
    // old worker continues to own the single decode slot.
}

fn prepare(
    doc: &Document,
    source: &GrainSource,
    project: &Path,
    rate: u32,
    position: f32,
    spray: f32,
) -> Result<GrainVoice> {
    let stereo = source.read_stereo(doc, project, project::BUDGET)?;
    let mut voice = GrainVoice::prepare(stereo, source.rate(), rate)?;
    ensure!(
        voice.set_parameter(2, position) && voice.set_parameter(4, spray),
        "Invalid grain controls"
    );
    Ok(voice)
}

fn print_dir(path: &Path) -> Result<PathBuf> {
    ensure!(path.is_file(), "Save the project before printing");
    let parent = path.parent().context("Missing project folder")?;
    let dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    }
    .canonicalize()?
    .join("Grain Prints");
    match fs::create_dir(&dir) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            ensure!(
                fs::symlink_metadata(&dir)?.is_dir() && dir.canonicalize()? == dir,
                "Grain Prints must be a local project folder"
            );
        }
        Err(e) => return Err(e.into()),
    }
    Ok(dir)
}

// Each token lasts one beat. Quantize absolute edges so fractional frames per
// beat never accumulate timing error; the writer adds the release tail.
fn notes(phrase: &str, rate: u32, bpm: f64) -> Result<Vec<print::Note>> {
    ensure!(
        (8_000..=192_000).contains(&rate),
        "Invalid grain print rate"
    );
    ensure!(bpm.is_finite() && bpm > 0., "Invalid tempo");
    let edge = |i: usize| (i as f64 * 60. * f64::from(rate) / bpm).round() as u64;
    let mut notes = Vec::new();
    for (i, word) in phrase.split_whitespace().enumerate() {
        ensure!(
            i < 64 && edge(i + 1) <= 30 * u64::from(rate),
            "Use at most 64 beats and 30 seconds"
        );
        if word == "-" {
            continue;
        }
        let pitch = word
            .parse::<u8>()
            .ok()
            .filter(|p| (36..=84).contains(p))
            .context("Use MIDI 36–84 or - for a rest")?;
        notes.push(print::Note {
            start: edge(i),
            end: edge(i + 1),
            pitch,
            velocity: VELOCITY,
        });
    }
    ensure!(!notes.is_empty(), "Enter at least one note");
    Ok(notes)
}

fn start(s: &mut Studio, revision: u64, printing: bool) -> Result<()> {
    let state = &s.grain_panel;
    if state.instrument.busy()
        || state.loader.waiting()
        || state.entry.is_some()
        || state.ui.drag.is_some()
    {
        return Ok(());
    }
    let Some(capture) = state.capture.as_ref() else {
        return Ok(());
    };
    let Origin::Clip {
        selection, crop, ..
    } = &capture.origin
    else {
        return Ok(());
    };
    let rate = s.song.ctl.render_rate();
    let stamp = Stamp {
        selection: selection.clone(),
        revision,
        rate,
    };
    if !stamp.current(s) {
        return Ok(());
    }
    ensure!(
        printing || monitor_free(s),
        "Monitor busy · close the live keyboard"
    );
    let doc = s.song.doc().clone();
    let media = doc
        .media()
        .get(&selection.media)
        .context("Missing clip source")?;
    let Span { start, end } = crop.current;
    ensure!(
        start >= crop.bounds.start && end <= crop.bounds.end,
        "Crop outside verified clip"
    );
    let source = GrainSource::new(media, start..end)?;
    let path = selection.path.clone();
    let position = capture.preview.position;
    let spray = capture.preview.spray;
    let phrase = if printing {
        Some((
            notes(&state.instrument.phrase.text, rate, doc.tempo().get())?,
            s.position,
        ))
    } else {
        None
    };
    let handle = std::thread::Builder::new()
        .name("grain-instrument".into())
        .spawn(move || {
            let voice = prepare(&doc, &source, &path, rate, position, spray)?;
            if let Some((notes, tick)) = phrase {
                // write publishes a unique, no-replace name via an exclusive link.
                let file = print::write(voice, rate, &notes, &print_dir(&path)?)?;
                Ok(Output::Printed(file, tick))
            } else {
                Ok(Output::Prepared(Box::new(voice)))
            }
        })?;
    let state = &mut s.grain_panel.instrument;
    state.job = Some(Job { stamp, handle });
    state.message = if printing {
        "Printing phrase…"
    } else {
        "Preparing keys…"
    }
    .into();
    Ok(())
}

fn finish(s: &mut Studio, job: Job) -> Result<()> {
    let Job { stamp, handle } = job;
    let output = handle
        .join()
        .map_err(|_| anyhow::anyhow!("Grain worker stopped"))?;
    if !stamp.current(s) {
        if matches!(output, Ok(Output::Printed(..))) && stamp.selection.session == s.session_id {
            s.notice = "Grain WAV kept in Grain Prints · target changed, import skipped".into();
        }
        return Ok(());
    }
    match output? {
        Output::Prepared(voice) => {
            ensure!(monitor_free(s), "Monitor busy · prepare again");
            typing::cancel(s);
            s.song.ctl.install_grain_preview(voice, stamp.rate)?;
            s.grain_panel.instrument.ready = Some(stamp);
        }
        Output::Printed(path, tick) => {
            browser::start_file_import(s, &path, None, tick, browser::ImportDestination::Arrange);
            s.grain_panel.instrument.message =
                "WAV saved in Grain Prints · see import status".into();
        }
    }
    Ok(())
}

fn release(s: &mut Studio) -> Result<()> {
    if let Some((pitch, _)) = s.grain_panel.instrument.gate.take() {
        s.song.ctl.monitor_input(Input::NoteOff {
            sample: 0,
            channel: 0,
            pitch,
            note_id: i32::from(pitch),
        })?;
    }
    Ok(())
}

fn ready(s: &Studio) -> bool {
    s.grain_panel
        .instrument
        .ready
        .as_ref()
        .is_some_and(|v| v.current(s))
        && monitor_free(s)
}

fn play(s: &mut Studio, revision: u64, pitch: u8) -> Result<()> {
    if !ready(s) || !editor::current(s, revision) || s.grain_panel.ui.drag.is_some() {
        return Ok(());
    }
    release(s)?;
    s.song.ctl.monitor_input(Input::NoteOn {
        sample: 0,
        channel: 0,
        pitch,
        note_id: i32::from(pitch),
        velocity: VELOCITY,
    })?;
    s.grain_panel.instrument.gate = Some((pitch, Instant::now() + GATE));
    Ok(())
}

fn report(s: &mut Studio, err: anyhow::Error) {
    s.notice = format!("Grain · {err:#}");
    s.grain_panel.instrument.message = err.to_string();
}

pub(super) fn wake(s: &Studio, tx: &mut Tx) {
    let state = &s.grain_panel.instrument;
    if state.busy() || state.gate.is_some() {
        tx.wake_after(Duration::from_millis(12));
    }
}

pub(super) fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    let mut changed = false;
    if s.grain_panel.instrument.ready.is_some() && !ready(s) {
        interrupt(s);
        changed = true;
    }
    if s.grain_panel
        .instrument
        .gate
        .is_some_and(|(_, end)| Instant::now() >= end)
    {
        if let Err(err) = release(s) {
            interrupt(s);
            report(s, err);
        }
        changed = true;
    }
    if s.grain_panel
        .instrument
        .job
        .as_ref()
        .is_some_and(|job| job.handle.is_finished())
        && let Some(job) = s.grain_panel.instrument.job.take()
    {
        s.grain_panel.instrument.message.clear();
        if let Err(err) = finish(s, job) {
            report(s, err);
        }
        changed = true;
    }
    wake(s, tx);
    changed
}

pub(super) fn view(s: &Studio, t: Tokens, width: f32, revision: u64) -> El {
    let state = &s.grain_panel.instrument;
    let armed = ready(s);
    let editing = s.grain_panel.entry.is_some() || s.grain_panel.ui.drag.is_some();
    let status = if !state.message.is_empty() {
        state.message.as_str()
    } else if state.busy() {
        "Finishing old job…"
    } else if armed {
        "Ready · 450 ms taps"
    } else {
        "Dry · bypasses mixer"
    };
    let prepare = button(
        t,
        "grain-prepare",
        if armed { "Stop keys" } else { "Prepare keys" },
        "Prepare this crop for dry audition or stop its keys",
        112.,
        move |s| {
            if !editor::current(s, revision) {
                return;
            }
            if armed {
                interrupt(s);
            } else if let Err(err) = start(s, revision, false) {
                report(s, err);
            }
        },
    )
    .press_on_return()
    .disabled(!armed && (state.busy() || editing));
    let mut piano = row().gap(3.);
    for (pitch, name) in [
        (60, "C4"),
        (62, "D"),
        (64, "E"),
        (65, "F"),
        (67, "G"),
        (69, "A"),
        (71, "B"),
        (72, "C5"),
    ] {
        let mut key = button(
            t,
            &format!("grain-note-{pitch}"),
            name,
            &format!("Play MIDI {pitch} for 450 milliseconds"),
            (width - 21.) / 8.,
            move |s| {
                if let Err(err) = play(s, revision, pitch) {
                    interrupt(s);
                    report(s, err);
                }
            },
        )
        .press_on_return()
        .disabled(!armed || editing);
        if state.gate.is_some_and(|(p, _)| p == pitch) {
            key = key.fill(t.accent.alpha(0.4));
        }
        piano = piano.child(key);
    }
    let phrase = text_input(&state.phrase, NUMBER)
        .key("grain-phrase")
        .label("Grain print phrase: MIDI pitches 36–84 separated by spaces, dash for rest")
        .single_line()
        .max_len(240)
        .placeholder("60 64 - 67", t.secondary)
        .size(width - 108., 28.)
        .padding(4.)
        .fill(t.background)
        .color(t.text)
        .border(1., t.stroke)
        .on_edit_opt(move |s: &mut Studio| {
            editor::current(s, revision).then_some(&mut s.grain_panel.instrument.phrase)
        });
    let print = button(t, "grain-print", "Print WAV", "Save WAV and import at the playhead on a new track", 102., move |s| {
        if let Err(err) = start(s, revision, true) { report(s, err); }
    }).press_on_return().disabled(state.busy() || editing || state.phrase.text.trim().is_empty())
        .help("Prints a fresh dry cloud in Grain Prints beside the saved project. Up to 64 beats or 30 s; stops after the last note's release. The WAV remains if import is cancelled.");
    let hint = |v: &'static str| text(v).font(CAPTION).color(t.secondary);
    col()
        .key("grain-instrument")
        .size(width, HEIGHT)
        .gap(6.)
        .child(
            row().gap(6.).center_y().child(prepare).child(
                text(status.to_owned())
                    .key("grain-play-status")
                    .font(CAPTION)
                    .color(t.accent)
                    .w(width - 118.)
                    .truncate()
                    .help(status.to_owned()),
            ),
        )
        .child(piano)
        .child(hint("MIDI 36–84 · one beat each · - rests"))
        .child(row().gap(6.).child(phrase).child(print))
        .child(hint("Dry crop · no clip gain or effects"))
        .child(hint("Print → WAV + new track at playhead"))
}
