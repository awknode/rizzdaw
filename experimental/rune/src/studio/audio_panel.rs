//! Read-only Compose audio inspector. Coordinates are native source frame
//! boundaries; the cursor and range never seek or trim the arrangement.
#![cfg(feature = "workspace-experimental")]

use crate::Studio;
use rizz_core::{ClipId, ConstantTempoMap, MediaId, ProjectId, Samples, Ticks, TimeMap, TrackId};
use rizz_media::{DecodedBuffer, PeakPyramid};
use rizzdaw_rune::design::{CAPTION, LABEL, NUMBER};
use rune::{Cx, El, Key, Phase, canvas, el, text};
use std::sync::{Arc, Weak};

#[path = "audio_panel/crossing.rs"]
mod crossing;
#[path = "audio_panel/wave.rs"]
mod wave;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    project: ProjectId,
    track: TrackId,
    clip: ClipId,
    media: MediaId,
    revision: u64,
}

fn stamp(s: &Studio) -> Option<Stamp> {
    let track = s.song.doc().tracks().get(s.track)?;
    let clip = track.clips().get(s.clip)?;
    Some(Stamp {
        project: s.session_id,
        track: track.id(),
        clip: clip.id(),
        media: clip.media(),
        revision: s.song.ctl.document_revision(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    start: usize,
    end: usize,
}

impl Span {
    fn len(self) -> usize {
        self.end - self.start
    }

    fn at(self, fraction: f64) -> usize {
        self.start + ((self.len() as f64 * fraction.clamp(0., 1.)).round() as usize).min(self.len())
    }

    fn fraction(self, frame: usize) -> f64 {
        (frame.clamp(self.start, self.end) - self.start) as f64 / self.len() as f64
    }

    fn window(self, start: usize, len: usize) -> Self {
        let start = start.clamp(self.start, self.end - len);
        Self {
            start,
            end: start + len,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Mapping {
    map: ConstantTempoMap,
    project_start: i64,
    source: Span,
}

impl Mapping {
    fn new(
        map: ConstantTempoMap,
        start: Ticks,
        end: Ticks,
        offset: usize,
        frames: usize,
    ) -> Option<Self> {
        // Use the scheduler's endpoint rule on the native clock. The
        // controller's audio_window is in render-rate frames, not these
        // source coordinates. Clip tails past EOF have no samples.
        let project_start = map.ticks_to_samples(start).get();
        let duration = map.ticks_to_samples(end).get().checked_sub(project_start)?;
        let end = offset
            .saturating_add(usize::try_from(duration).ok()?)
            .min(frames);
        (offset < end).then_some(Self {
            map,
            project_start,
            source: Span { start: offset, end },
        })
    }

    fn tick(self, frame: usize) -> i64 {
        let delta = frame.clamp(self.source.start, self.source.end) - self.source.start;
        self.map
            .samples_to_ticks(Samples(self.project_start + delta as i64))
            .get()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Selection {
    anchor: usize,
    head: usize,
}

impl Selection {
    fn span(self) -> Span {
        Span {
            start: self.anchor.min(self.head),
            end: self.anchor.max(self.head),
        }
    }
}

#[derive(Clone)]
struct Assistance {
    original: Selection,
    message: String,
}

struct Drag {
    ticket: u32,
    accepted: Selection,
}

struct Source {
    stamp: Stamp,
    mapping: Mapping,
    pcm: Weak<DecodedBuffer>,
    peaks: Weak<PeakPyramid>,
    visible: Span,
    selection: Selection,
    drag: Option<Drag>,
    assistance: Option<Assistance>,
}

impl Source {
    // Explicit button action only. Neither view nor pointer motion searches PCM.
    fn toggle_crossings(&mut self) {
        if self.drag.is_some() {
            return;
        }
        if let Some(previous) = self.assistance.take() {
            self.selection = previous.original;
            return;
        }
        let Some(pcm) = self.pcm.upgrade() else {
            return;
        };
        let original = self.selection;
        let range = original.span();
        let clip = self.mapping.source;
        let find = |frame| crossing::find(pcm.channels(), clip.start..clip.end, frame);
        let distance = |from: usize, to: Option<usize>| match to {
            None => "no crossing".to_owned(),
            Some(to) if to < from => format!("−{} samples", from - to),
            Some(to) => format!("+{} samples", to - from),
        };
        let left = find(range.start);
        let start = left.unwrap_or(range.start);
        let message = if range.len() == 0 {
            self.selection = Selection {
                anchor: start,
                head: start,
            };
            format!("Cursor  {}", distance(range.start, left))
        } else {
            let right = find(range.end);
            let end = right.unwrap_or(range.end);
            if start >= end {
                "No distinct crossings · range unchanged".to_owned()
            } else {
                self.selection = if original.anchor < original.head {
                    Selection {
                        anchor: start,
                        head: end,
                    }
                } else {
                    Selection {
                        anchor: end,
                        head: start,
                    }
                };
                format!(
                    "Start  {}   ·   End  {}",
                    distance(range.start, left),
                    distance(range.end, right)
                )
            }
        };
        self.assistance = Some(Assistance {
            original,
            message: format!("{message}   ·   Search ±{} samples", crossing::RADIUS),
        });
    }

    fn cancel_drag(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.selection = drag.accepted;
        }
    }

    fn begin_drag(&mut self, ticket: u32, frame: usize, extend: bool) {
        self.cancel_drag();
        self.drag = Some(Drag {
            ticket,
            accepted: self.selection,
        });
        self.move_head(frame, extend);
    }

    fn continue_drag(&mut self, ticket: u32, frame: usize, phase: Phase, cancelled: bool) -> bool {
        if self.drag.as_ref().is_none_or(|drag| drag.ticket != ticket) {
            return false;
        }
        if cancelled {
            self.cancel_drag();
        } else {
            if phase == Phase::Up {
                self.drag = None;
            }
            self.move_head(frame, true);
        }
        true
    }

    fn zoom(&mut self, fraction: f64, factor: f64) {
        if !factor.is_finite() || !fraction.is_finite() || self.drag.is_some() {
            return;
        }
        let full = self.mapping.source;
        // Even a small wheel notch must be able to leave one-frame zoom.
        let scaled = self.visible.len() as f64 * factor;
        let len = if factor > 1. {
            scaled.ceil()
        } else {
            scaled.floor()
        };
        let len = (len as usize).clamp(1, full.len());
        let anchor = self.visible.at(fraction);
        let before = Span { start: 0, end: len }.at(fraction);
        self.visible = full.window(anchor.saturating_sub(before), len);
    }

    fn move_head(&mut self, frame: usize, extend: bool) {
        if self.drag.is_none() {
            self.assistance = None;
        }
        let full = self.mapping.source;
        let head = frame.clamp(full.start, full.end);
        self.selection.head = head;
        if !extend {
            self.selection.anchor = head;
        }
        if head < self.visible.start || head > self.visible.end {
            let len = self.visible.len();
            self.visible = full.window(head.saturating_sub(len / 2), len);
        }
    }

    fn key(&mut self, key: &Key, shift: bool) -> bool {
        let head = self.selection.head;
        if self.drag.is_some() && !matches!(key, Key::Escape) {
            return false;
        }
        match key {
            Key::Left => self.move_head(head.saturating_sub(1), shift),
            Key::Right => self.move_head(head.saturating_add(1), shift),
            Key::Home => self.move_head(self.mapping.source.start, shift),
            Key::End => self.move_head(self.mapping.source.end, shift),
            Key::Up | Key::Down => {
                let at = self.visible.fraction(head);
                self.zoom(at, if matches!(key, Key::Up) { 0.5 } else { 2. });
            }
            Key::Enter => self.fit(),
            Key::Escape => {
                if self.drag.is_some() {
                    self.cancel_drag();
                } else {
                    self.assistance = None;
                    self.selection.anchor = head;
                }
            }
            _ => return false,
        }
        true
    }

    fn fit(&mut self) {
        let span = self.selection.span();
        self.visible = if span.len() == 0 || self.visible == span {
            self.mapping.source
        } else {
            span
        };
    }
}

#[derive(Default)]
pub(crate) struct State {
    source: Option<Source>,
    unavailable: Option<&'static str>,
    ticket: u32,
}

/// Call before hiding or reparenting the panel. Keep accepted inspection state.
pub(crate) fn interrupt(s: &mut Studio) {
    if let Some(source) = &mut s.audio_panel.source {
        source.cancel_drag();
    }
}

const PATTERN: &str = "This clip contains a pattern. Select an audio clip to inspect its source.";

fn resolve(s: &Studio) -> Result<Source, &'static str> {
    let stamp = stamp(s).ok_or("Select an audio clip in Arrange.")?;
    let clip = &s.song.doc().tracks()[s.track].clips()[s.clip];
    // Empty patterns and racks can still carry a fallback WAV. Score's
    // event index alone cannot distinguish them from ordinary audio.
    if !s.song.events(clip).is_empty()
        || rizz_engine::freeze::has_pattern(clip)
        || clip.passthrough().as_json().is_some_and(|json| {
            json.contains("org.rizzdaw.rack") && s.song.ctl.drum_rack(clip.id()).is_ok()
        })
    {
        return Err(PATTERN);
    }
    let media = s
        .song
        .doc()
        .media()
        .get(&stamp.media)
        .ok_or("No source media for this clip.")?;
    let pcm = s
        .song
        .ctl
        .native_audio(stamp.media)
        .ok_or("Source audio offline · relink the media to inspect it.")?;
    let peaks = s
        .song
        .peaks
        .get(&stamp.media)
        .ok_or("Waveform unavailable · no cached peaks for this source.")?;
    if pcm.frames() as u64 != media.length_frames()
        || pcm.sample_rate() != media.native_rate()
        || !(1..=2).contains(&pcm.num_channels())
        || pcm.num_channels() != usize::from(peaks.channels())
        || peaks.frames() != pcm.frames() as u64
    {
        return Err("Source and waveform cache do not match.");
    }
    let map = ConstantTempoMap::new(s.song.doc().tempo(), pcm.sample_rate())
        .map_err(|_| "Invalid source rate.")?;
    let offset =
        usize::try_from(clip.source_offset().get()).map_err(|_| "Invalid source offset.")?;
    let mapping = Mapping::new(map, clip.start(), clip.end(), offset, pcm.frames())
        .ok_or("The clip lies outside the available source audio.")?;
    Ok(Source {
        stamp,
        mapping,
        pcm: Arc::downgrade(&pcm),
        peaks: Arc::downgrade(peaks),
        visible: mapping.source,
        selection: Selection {
            anchor: offset,
            head: offset,
        },
        drag: None,
        assistance: None,
    })
}

/// Visible-panel poll only. Weak handles don't keep old projects resident.
pub(crate) fn sync(s: &mut Studio) -> bool {
    // Most polls are transport frames. A still-resident binding needs no
    // cache lock or new time-map calculations until its inputs change.
    if let Some(source) = &s.audio_panel.source
        && Some(source.stamp) == stamp(s)
        && source.pcm.strong_count() > 0
        && s.song
            .peaks
            .get(&source.stamp.media)
            .is_some_and(|p| Arc::as_ptr(p) == source.peaks.as_ptr())
    {
        return false;
    }
    let result = resolve(s);
    let state = &mut s.audio_panel;
    match result {
        Err(message) => {
            state.source = None;
            state.unavailable.replace(message) != Some(message)
        }
        Ok(mut next) => {
            if let Some(old) = &state.source
                && old.stamp.project == next.stamp.project
                && old.stamp.clip == next.stamp.clip
                && old.mapping == next.mapping
                && Weak::ptr_eq(&old.pcm, &next.pcm)
                && Weak::ptr_eq(&old.peaks, &next.peaks)
            {
                if old.stamp == next.stamp {
                    return false;
                }
                next.visible = old.visible;
                next.selection = old
                    .drag
                    .as_ref()
                    .map_or(old.selection, |drag| drag.accepted);
                next.assistance = old.assistance.clone();
            }
            state.source = Some(next);
            state.unavailable = None;
            true
        }
    }
}

fn active(s: &mut Studio, expected: Stamp) -> Option<&mut Source> {
    if stamp(s)? != expected {
        return None;
    }
    s.audio_panel
        .source
        .as_mut()
        .filter(|source| source.stamp == expected)
}

fn controls(face: El, expected: Stamp, width: f32) -> El {
    face.focusable(true)
        .on_drag(move |s: &mut Studio, d: &mut rune::Drag, tx| {
            if d.phase == Phase::Down {
                // Gesture scratch survives reparenting. Use exactly representable
                // integers so a late Up cannot finish a newer drag on this clip.
                s.audio_panel.ticket = s.audio_panel.ticket % (1 << 24) + 1;
                d.data = s.audio_panel.ticket as f32;
            }
            let Some(source) = active(s, expected) else {
                return;
            };
            let frame = source.visible.at(f64::from(d.x / width));
            if d.phase == Phase::Down {
                source.begin_drag(d.data as u32, frame, d.press_mods().shift);
                tx.focus("audio-wave", false);
            } else if !source.continue_drag(d.data as u32, frame, d.phase, d.cancelled()) {
                return;
            }
            tx.instant();
        })
        .on_wheel(move |s: &mut Studio, ev, tx| {
            if ev.cancelled || ev.mods.alt {
                return false;
            }
            let Some(source) = active(s, expected) else {
                return false;
            };
            if source.drag.is_some() {
                return true;
            }
            if ev.mods.shift || ev.dx.abs() > ev.dy.abs() {
                let delta = if ev.dx != 0. { ev.dx } else { ev.dy };
                let span = source.visible;
                let offset = (f64::from(-delta / width) * span.len() as f64).round() as isize;
                source.visible = source
                    .mapping
                    .source
                    .window(span.start.saturating_add_signed(offset), span.len());
            } else if ev.dy != 0. {
                source.zoom(
                    f64::from(ev.x / width),
                    2f64.powf(f64::from((-ev.dy / 100.).clamp(-2., 2.))),
                );
            } else {
                return false;
            }
            tx.instant();
            true
        })
        .on_key_preview(move |s: &mut Studio, ev, tx| {
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.logo || ev.mods.alt {
                return false;
            }
            let Some(source) = active(s, expected) else {
                return false;
            };
            if !source.key(&ev.key, ev.mods.shift) {
                return false;
            }
            tx.instant();
            true
        })
}

fn musical(tick: i64) -> String {
    let beat = tick.div_euclid(rizz_core::PPQ);
    format!(
        "{}:{}:{:03}",
        beat.div_euclid(4) + 1,
        beat.rem_euclid(4) + 1,
        tick.rem_euclid(rizz_core::PPQ)
    )
}

/// Compose minimum 680 × 260 pt. Render exclusively from the cache snapshot;
/// retaining a hidden panel never pins PCM or requests a decode.
pub(crate) fn view(s: &Studio, _cx: &mut Cx<Studio>, w: f32, h: f32) -> El {
    let t = s.direction().tokens();
    let mut panel = el()
        .key("audio-panel")
        .role("group")
        .label("Audio clip inspector")
        .size(w, h)
        .fill(t.panel);
    let state = &s.audio_panel;
    let loaded = state
        .source
        .as_ref()
        .filter(|source| Some(source.stamp) == stamp(s))
        .and_then(|source| Some((source, source.pcm.upgrade()?, source.peaks.upgrade()?)));
    let Some((source, pcm, peaks)) = loaded else {
        return panel
            .child(
                text("Audio clip")
                    .font(LABEL)
                    .color(t.text)
                    .absolute(14., 12.),
            )
            .child(
                text(
                    state
                        .unavailable
                        .unwrap_or("Select a resident audio clip to inspect its source."),
                )
                .key("audio-unavailable")
                .font(CAPTION)
                .color(t.secondary)
                .w((w - 28.).max(1.))
                .truncate_fade()
                .absolute(14., 42.),
            );
    };
    let clip = &s.song.doc().tracks()[s.track].clips()[s.clip];
    let width = (w - 56.).max(8.);
    let height = (h - 132.).max(24.);
    let expected = source.stamp;
    let mapping = source.mapping;
    let rate = mapping.map.sample_rate();
    let selection = source.selection.span();
    let range = if selection.len() == 0 {
        format!(
            "Source frame  {}   ·   {:.3} ms",
            selection.start,
            selection.start as f64 * 1000. / f64::from(rate)
        )
    } else {
        format!(
            "[{}, {})   ·   {} frames   ·   {:.3} ms",
            selection.start,
            selection.end,
            selection.len(),
            selection.len() as f64 * 1000. / f64::from(rate)
        )
    };
    let start = musical(mapping.tick(selection.start));
    let location = if selection.len() == 0 {
        format!("Project  {start}")
    } else {
        format!("{start} → {}", musical(mapping.tick(selection.end)))
    };
    let assistance = source.assistance.as_ref().filter(|_| source.drag.is_none());
    let hint = assistance.map_or("Drag selects · Wheel zooms · Shift+wheel pans · ←/→ one frame · Shift extends · ↑/↓ zoom · Enter fits", |a| a.message.as_str());
    let action = if assistance.is_some() {
        "Restore"
    } else {
        "Zero cross"
    };
    let wave = canvas(wave::paint(source, &pcm, &peaks, width, height, t))
        .key("audio-wave").role("group").label(format!("{} waveform. {range}. {location}. {hint}", clip.name()))
        .help("Source audio before gain and fades. Ranges exclude the ending frame. Escape cancels a drag or clears the range.")
        .size(width, height).focus_ring(2., 1., t.accent);
    panel = panel
        .child(
            text(format!("Audio   /   {}", clip.name()))
                .font(LABEL)
                .color(t.text)
                .w((w - 480.).max(1.))
                .truncate_fade()
                .absolute(14., 12.),
        )
        .child(
            text(format!(
                "{rate} Hz  ·  {} ch  ·  Pre-gain",
                pcm.num_channels()
            ))
            .font(CAPTION)
            .color(t.secondary)
            .absolute(w - 448., 12.),
        )
        .child(el().key("audio-zero").role("button").label(if assistance.is_some() {"Restore original endpoints"} else {"Find nearest zero crossings"})
            .help(format!("Search ±{} native samples once. Both stereo channels must cross at the same boundary. Restore before changing the selection.", crossing::RADIUS))
            .size(90., 26.).center().radius(4.).fill(t.raised).hover_border(t.accent)
            .focusable(true).focus_ring(2., 1., t.accent)
            .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                if let Some(source) = active(s, expected) {
                    source.toggle_crossings();
                    tx.instant();
                }
            })
            .child(text(action).font(LABEL).color(if assistance.is_some() { t.accent } else { t.text }))
            .absolute(w - 240., 7.))
        .child(controls(wave, expected, width).absolute(38., 62.));
    for (i, (caption, key)) in [("Fit", "audio-fit"), ("−", "audio-out"), ("+", "audio-in")]
        .into_iter()
        .enumerate()
    {
        panel = panel.child(
            el().key(key)
                .role("button")
                .label(["Fit selection or full clip", "Zoom out", "Zoom in"][i])
                .size(40., 26.)
                .center()
                .radius(4.)
                .fill(t.raised)
                .hover_border(t.accent)
                .focusable(true)
                .focus_ring(2., 1., t.accent)
                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                    let Some(source) = active(s, expected) else {
                        return;
                    };
                    if source.drag.is_some() {
                        return;
                    }
                    if i == 0 {
                        source.fit();
                    } else {
                        source.zoom(0.5, if i == 1 { 2. } else { 0.5 });
                    }
                    tx.instant();
                })
                .child(text(caption).font(LABEL).color(t.text))
                .absolute(w - 146. + 44. * i as f32, 7.),
        );
    }
    let lanes = pcm.num_channels().min(2);
    for i in 0..lanes {
        let label = if lanes == 1 { "M" } else { ["L", "R"][i] };
        panel = panel.child(
            text(label)
                .font(CAPTION)
                .color(t.secondary)
                .absolute(14., 54. + height * (i as f32 + 0.5) / lanes as f32),
        );
    }
    // The frame ruler and musical time use identical sample boundaries.
    let divisions = wave::divisions(source.visible, width);
    for i in 0..=divisions {
        let f = i as f64 / divisions as f64;
        let frame = source.visible.at(f);
        let caption = format!("{frame}  ·  {}", musical(mapping.tick(frame)));
        let cell = (width / (divisions + 1) as f32 - 5.).clamp(1., 170.);
        panel = panel.child(
            text(caption)
                .font(CAPTION)
                .color(t.secondary)
                .w(cell)
                .truncate_fade()
                .absolute(38. + (width - cell) * f as f32, 39.),
        );
    }
    panel
        .child(
            text(range)
                .key("audio-selection")
                .font(NUMBER)
                .color(t.accent)
                .w((w - 258.).max(1.))
                .truncate_fade()
                .absolute(14., h - 58.),
        )
        .child(
            text(location)
                .font(CAPTION)
                .color(t.text)
                .w(226.)
                .truncate_fade()
                .absolute(w - 240., h - 58.),
        )
        .child(
            text(hint)
                .font(CAPTION)
                .color(t.secondary)
                .w((w - 28.).max(1.))
                .truncate_fade()
                .absolute(14., h - 29.),
        )
}

#[cfg(test)]
#[path = "audio_panel/tests.rs"]
mod tests;
