//! Selection and edit dock. Keep the live timeline above the commands.
use super::{Page, Palette, Studio};
use rizz_core::{
    Clip, ConstantTempoMap, FadeShape, PPQ, Samples, Ticks, TimeMap,
    edit::{ClipboardContents, TrimEdge},
};
use rune::{El, Key, KeyEvent, el};
use std::{collections::BTreeSet, sync::Arc};

#[path = "ctxmenu.rs"]
pub(super) mod ctxmenu;

#[derive(Default)]
pub struct State {
    pub group: BTreeSet<rizz_core::ClipId>,
    clipboard: ClipboardContents,
    grid: usize,
    pub ghost: Option<Vec<[f32; 4]>>,
    pub(super) drag: Option<ClipDrag>,
    pub(super) trim_drag: Option<ClipTrim>,
    pub(super) fade_drag: Option<ClipFade>,
    pub(super) slip_drag: Option<ClipSlip>,
    /// Open arrangement/browser context menu, if any.
    pub(super) context: ctxmenu::State,
    /// Exact clip-name entry draft in the inspector, open only while the
    /// field is edited. Nothing writes until the draft validates.
    pub rename_entry: Option<RenameEntry>,
    /// Exact fade-length entry draft in the inspector, keyed by clip and
    /// edge. Nothing writes until the draft validates.
    pub fade_entry: Option<FadeEntry>,
    /// Exact bar-count duplicate draft in the inspector, keyed by clip.
    /// Nothing writes until the draft validates.
    pub dup_entry: Option<DupEntry>,
    /// Arrangement insertion point while a browser file drag is overhead.
    pub file_drop: Option<FileDropTarget>,
}

/// The inspector's clip-name entry draft. Keyed by clip so switching the
/// selection never carries a foreign name into another clip.
pub struct RenameEntry {
    pub clip: rizz_core::ClipId,
    pub edit: rune::TextEdit,
    pub error: bool,
}

/// The inspector's fade-length entry draft. Keyed by clip and edge so
/// switching the selection never carries a foreign length into another clip
/// or the opposite end.
pub struct FadeEntry {
    pub clip: rizz_core::ClipId,
    pub edge: FadeEdge,
    pub edit: rune::TextEdit,
    pub error: bool,
}

/// The inspector's bar-count duplicate draft. Keyed by clip so switching
/// the selection never carries a foreign count into another clip.
pub struct DupEntry {
    pub clip: rizz_core::ClipId,
    pub edit: rune::TextEdit,
    pub error: bool,
}

/// WI-FADEUNIT-85: convert a millisecond count to exact timeline ticks at
/// the song tempo, rounding half away from zero. Negative, non-finite and
/// unrepresentable inputs are invalid - never silently zero.
pub(super) fn fade_ms_to_ticks(ms: f64, bpm: f64) -> Option<i64> {
    if !ms.is_finite() || ms < 0. {
        return None;
    }
    let raw = ms * bpm * PPQ as f64 / 60000.;
    if !raw.is_finite() || raw > i64::MAX as f64 {
        return None;
    }
    Some(raw.round() as i64)
}

/// The honest inverse: what the rounded tick count actually sounds as in
/// milliseconds at the song tempo - the time the entry shows before commit.
pub(super) fn fade_ticks_to_ms(ticks: i64, bpm: f64) -> f64 {
    ticks as f64 * 60000. / (PPQ as f64 * bpm)
}

/// WI-SPLITFADE-92: the fades a split at `cut` (clip-relative offset)
/// leaves behind, exactly the document contract: the left part keeps the
/// fade-in clamped to its own length with no fade-out, the right part
/// keeps the fade-out clamped likewise with no fade-in. Returns
/// (left fade-in, right fade-out).
pub(super) fn split_fades(fade_in: i64, fade_out: i64, length: i64, cut: i64) -> (i64, i64) {
    (fade_in.min(cut), fade_out.min(length - cut))
}

/// WI-DUPRANGE-99: the exact back-to-back placements filling `bars` bars
/// beyond a clip of `len` ticks ending at `end`. The fill is exact or it is
/// nothing: the bar span must hold a whole number of copies, and zero
/// copies is a refusal, not a no-op. Returns every copy's start tick.
pub(super) fn dup_range_placements(len: i64, end: i64, bars: i64, bar: i64) -> Option<Vec<i64>> {
    if len <= 0 || bars <= 0 {
        return None;
    }
    let span = bars.checked_mul(bar)?;
    let copies = span / len;
    if copies == 0 || span % len != 0 {
        return None;
    }
    Some((0..copies).map(|k| end + k * len).collect())
}

/// Whether the hovered browser payload becomes a timed clip or applies to the
/// instrument already on a lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDropKind {
    Audio,
    ForgePreset,
}

/// Where dropping the hovered browser file would place its clip. `lane == None`
/// is meaningful for audio: the import completion appends a new track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileDropTarget {
    pub lane: Option<usize>,
    pub tick: i64,
    pub kind: FileDropKind,
}

pub(super) struct ClipDrag {
    doc: Arc<rizz_core::Document>,
    ids: BTreeSet<rizz_core::ClipId>,
    grabbed: rizz_core::ClipId,
    pub spans: Vec<(usize, i64, i64)>,
}

impl ClipDrag {
    pub fn begin(s: &Studio, grabbed: rizz_core::ClipId, row: usize) -> Option<Self> {
        let doc = s.song.doc().clone();
        let anchor = doc.tracks().get(row)?.clip(grabbed)?;
        let mut spans = vec![(row, anchor.start().get(), anchor.end().get())];
        let ids = if s.edit.group.len() > 1 && s.edit.group.contains(&grabbed) {
            for (lane, track) in doc.tracks().iter().enumerate() {
                for c in track.clips() {
                    if c.id() != grabbed && s.edit.group.contains(&c.id()) {
                        spans.push((lane, c.start().get(), c.end().get()));
                    }
                }
            }
            if spans.len() != s.edit.group.len() {
                return None;
            }
            s.edit.group.clone()
        } else {
            BTreeSet::from([grabbed])
        };
        Some(Self {
            doc,
            ids,
            grabbed,
            spans,
        })
    }

    pub fn valid(&self, s: &Studio, id: rizz_core::ClipId) -> bool {
        self.grabbed == id
            && Arc::ptr_eq(&self.doc, s.song.doc())
            && (self.ids.len() == 1 || self.ids == s.edit.group)
    }

    pub fn bounded(&self, mut delta: i64, mut rows: isize) -> (i64, isize) {
        let last = self.doc.tracks().len() - 1;
        for &(row, start, end) in &self.spans {
            delta = delta.clamp(-start, i64::MAX - end);
            rows = rows.clamp(-(row as isize), (last - row) as isize);
        }
        (delta, rows)
    }

    pub fn commit(self, s: &mut Studio, delta: i64, rows: isize) {
        if self.ids.len() == 1 {
            let from = self.spans[0].0;
            s.move_to(self.grabbed, from, from.saturating_add_signed(rows), delta);
        } else {
            s.run(|ctl| ctl.move_selection(&self.ids, delta, rows));
            // Studio::run follows the primary ID but clears the secondary selection.
            s.edit.group = self.ids;
        }
    }
}

/// One edge-trim gesture. Like clip moves, the document is not edited while
/// the pointer travels: the ghost previews the bounded edge and one undoable
/// `TrimClip` command commits on release.
pub(super) struct ClipTrim {
    doc: Arc<rizz_core::Document>,
    clip: rizz_core::ClipId,
    edge: TrimEdge,
    row: usize,
    start: i64,
    end: i64,
    before: i64,
    after: i64,
    max_len: i64,
}

/// Convert a native-frame allowance to whole project ticks without rounding
/// outward past the available media.
fn available_ticks(map: &ConstantTempoMap, frames: i64) -> i64 {
    let ticks = map.samples_to_ticks(Samples(frames));
    if map.ticks_to_samples(ticks).get() <= frames {
        ticks.get()
    } else {
        (ticks.get() - 1).max(0)
    }
}

impl ClipTrim {
    pub fn begin(s: &Studio, clip: rizz_core::ClipId, row: usize, edge: TrimEdge) -> Option<Self> {
        let doc = s.song.doc().clone();
        let clip_ref = doc.tracks().get(row)?.clip(clip)?;
        let start = clip_ref.start().get();
        let end = clip_ref.end().get();
        let length = clip_ref.length().get();
        let (mut before, mut after, mut max_len) = (0, 0, length);
        if let Some(media) = doc.media().get(&clip_ref.media())
            && let Ok(map) = ConstantTempoMap::new(doc.tempo(), media.native_rate())
        {
            let frames = i64::try_from(media.length_frames()).unwrap_or(i64::MAX);
            let offset = clip_ref.source_offset().get();
            before = available_ticks(&map, offset);
            after = available_ticks(&map, (frames - offset - 1).max(0));
            max_len = available_ticks(&map, (frames - offset).max(0)).max(length);
        }
        Some(Self {
            doc,
            clip,
            edge,
            row,
            start,
            end,
            before,
            after,
            max_len,
        })
    }

    pub fn valid(&self, s: &Studio, clip: rizz_core::ClipId) -> bool {
        self.clip == clip && Arc::ptr_eq(&self.doc, s.song.doc())
    }

    pub fn row(&self) -> usize {
        self.row
    }

    /// Bound a snapped delta by timeline zero, minimum clip length, and the
    /// media available beyond either edge.
    pub fn bounded(&self, raw: i64) -> i64 {
        let length = self.end - self.start;
        match self.edge {
            TrimEdge::Start => raw.clamp(
                (-self.start).max(-self.before),
                (length - 1).min(self.after),
            ),
            TrimEdge::End => (raw + length).clamp(1, self.max_len) - length,
        }
    }

    pub fn span(&self, delta: i64) -> (i64, i64) {
        match self.edge {
            TrimEdge::Start => (self.start + delta, self.end),
            TrimEdge::End => (self.start, self.end + delta),
        }
    }

    pub fn commit(self, s: &mut Studio, delta: i64) {
        if delta != 0 {
            s.run(|ctl| ctl.trim_clip(self.clip, self.edge, delta));
        }
    }
}

/// One source-slip gesture. The clip never moves on the timeline and the
/// document is not written while the pointer travels: the waveform preview
/// slides with the pointer inside the fixed clip window, and one undoable
/// slip commits on release. Bounds come from the material itself — the
/// window can never slip before the first frame or past the last.
pub(super) struct ClipSlip {
    doc: Arc<rizz_core::Document>,
    clip: rizz_core::ClipId,
    map: ConstantTempoMap,
    offset: i64,
    before: i64,
    after: i64,
    preview: i64,
}

impl ClipSlip {
    pub fn begin(s: &Studio, clip: rizz_core::ClipId, row: usize) -> Option<Self> {
        let doc = s.song.doc().clone();
        let clip_ref = doc.tracks().get(row)?.clip(clip)?;
        let media = doc.media().get(&clip_ref.media())?;
        let map = ConstantTempoMap::new(doc.tempo(), media.native_rate()).ok()?;
        let frames = i64::try_from(media.length_frames()).unwrap_or(i64::MAX);
        let offset = clip_ref.source_offset().get();
        let length_frames = map.ticks_to_samples(clip_ref.length()).get();
        Some(Self {
            doc,
            clip,
            map,
            offset,
            // Slip-earlier room is the material before the window; slip-later
            // room is the material beyond the window end. Both floored to
            // whole ticks so the commit conversion can never cross a bound.
            before: available_ticks(&map, offset),
            after: available_ticks(&map, (frames - offset - length_frames).max(0)),
            preview: 0,
        })
    }

    pub fn valid(&self, s: &Studio, clip: rizz_core::ClipId) -> bool {
        self.clip == clip && Arc::ptr_eq(&self.doc, s.song.doc())
    }

    pub fn clip(&self) -> rizz_core::ClipId {
        self.clip
    }

    /// Bound a signed tick delta by the material on either side of the
    /// window: `before` ticks of earlier material, `after` of later.
    pub fn bounded(&self, raw: i64) -> i64 {
        raw.clamp(-self.before, self.after)
    }

    /// Move the preview to a bounded signed tick delta from the committed
    /// offset. Positive hears later material.
    pub fn slide(&mut self, raw: i64) {
        self.preview = self.bounded(raw);
    }

    /// The bounded tick delta a release would commit.
    pub fn delta(&self) -> i64 {
        self.preview
    }

    /// The source offset in native samples the preview currently shows.
    pub fn preview_offset(&self) -> i64 {
        self.offset + self.map.ticks_to_samples(Ticks(self.preview)).get()
    }

    /// The signed shift in native samples the preview applies to the
    /// committed offset.
    pub fn shift_samples(&self) -> i64 {
        self.map.ticks_to_samples(Ticks(self.preview)).get()
    }

    pub fn commit(self, s: &mut Studio) {
        if self.delta() != 0 {
            s.run(|ctl| ctl.slip_clip(self.clip, self.delta()));
        }
    }
}

/// Which end of a clip a fade handle governs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FadeEdge {
    In,
    Out,
}

/// One fade-handle gesture. Like trims and moves, the document is not edited
/// while the pointer travels: the clip overlay previews the bounded fade
/// length live and one undoable `SetFade` command commits on release. The
/// shared fade edit carries both ends atomically, so the end the pointer
/// never touched — and the curve shape — survive every commit intact, and a
/// cancelled gesture restores both ends exactly by never having written.
pub(super) struct ClipFade {
    doc: Arc<rizz_core::Document>,
    clip: rizz_core::ClipId,
    edge: FadeEdge,
    fade_in: i64,
    fade_out: i64,
    shape: FadeShape,
    length: i64,
    preview: i64,
}

impl ClipFade {
    pub fn begin(s: &Studio, clip: rizz_core::ClipId, row: usize, edge: FadeEdge) -> Option<Self> {
        let doc = s.song.doc().clone();
        let clip_ref = doc.tracks().get(row)?.clip(clip)?;
        let fade_in = clip_ref.fade_in().get();
        let fade_out = clip_ref.fade_out().get();
        let shape = clip_ref.fade_shape();
        let length = clip_ref.length().get();
        Some(Self {
            doc,
            clip,
            edge,
            fade_in,
            fade_out,
            shape,
            length,
            preview: match edge {
                FadeEdge::In => fade_in,
                FadeEdge::Out => fade_out,
            },
        })
    }

    pub fn valid(&self, s: &Studio, clip: rizz_core::ClipId) -> bool {
        self.clip == clip && Arc::ptr_eq(&self.doc, s.song.doc())
    }

    pub fn clip(&self) -> rizz_core::ClipId {
        self.clip
    }

    /// The effective fade lengths shown while the gesture travels: the
    /// dragged end follows the preview, the other end never moves.
    pub fn lengths(&self) -> (i64, i64) {
        match self.edge {
            FadeEdge::In => (self.preview, self.fade_out),
            FadeEdge::Out => (self.fade_in, self.preview),
        }
    }

    /// Bound a requested fade length by silence and the shared contract:
    /// both ends together never exceed the clip length.
    pub fn bounded(&self, raw: i64) -> i64 {
        let other = match self.edge {
            FadeEdge::In => self.fade_out,
            FadeEdge::Out => self.fade_in,
        };
        raw.clamp(0, (self.length - other).max(0))
    }

    /// Move the preview by a signed delta from the length the dragged end
    /// had when the gesture began, bounded by silence and the other end.
    pub fn slide(&mut self, delta: i64) {
        let base = match self.edge {
            FadeEdge::In => self.fade_in,
            FadeEdge::Out => self.fade_out,
        };
        self.preview = self.bounded(base + delta);
    }

    pub fn commit(self, s: &mut Studio) {
        let (fade_in, fade_out) = self.lengths();
        if (fade_in, fade_out) != (self.fade_in, self.fade_out) {
            s.run(|ctl| ctl.set_fade(self.clip, fade_in, fade_out, self.shape));
        }
    }
}

impl Studio {
    /// WI-FADEUNIT-85: commit the inspector's fade entry. The typed
    /// milliseconds convert to exact ticks at the song tempo; invalid text,
    /// fades beyond the clip length and fades overlapping the opposite end
    /// all refuse with nothing written - critically, the opposite end is
    /// never shortened to make room. A valid draft commits through the
    /// shared atomic fade edit as one undo entry, both ends carried.
    /// WI-DUPRANGE-99: the exact placements a bar-count draft would write,
    /// or the refusal reason. Shared by the live preview caption and the
    /// submit path so what the musician reads is exactly what commits.
    /// Protected tracks and ranges already occupied on the lane refuse
    /// before anything writes.
    pub(super) fn dup_range_plan(
        &self,
        clip: &Clip,
        bars: i64,
    ) -> std::result::Result<Vec<i64>, String> {
        let track = self
            .song
            .doc()
            .tracks()
            .iter()
            .find(|t| t.clips().iter().any(|c| c.id() == clip.id()))
            .ok_or("the clip is gone")?;
        if self.song.ctl.track_locked(track.id()).unwrap_or(true)
            || rizz_engine::freeze::is_frozen(track)
        {
            return Err("the track is protected".to_owned());
        }
        let len = clip.length().get();
        let end = clip.end().get();
        let placements = dup_range_placements(len, end, bars, rizz_core::time::TICKS_PER_BAR)
            .ok_or_else(|| format!("{bars} bars never fill exactly in whole copies"))?;
        for &start in &placements {
            let range = start..start + len;
            if let Some(blocker) = track.clips().iter().find(|c| {
                c.id() != clip.id() && c.start().get() < range.end && range.start < c.end().get()
            }) {
                return Err(format!(
                    "occupied at {} by {}",
                    blocker.start().get(),
                    blocker.name()
                ));
            }
        }
        Ok(placements)
    }

    /// WI-DUPRANGE-99: commit the inspector's bar-count duplicate. Every
    /// placement validates against the live document first - protected
    /// lanes, occupied ranges and inexact spans refuse atomically with the
    /// draft kept for correction. A valid fill chains the shared duplicate
    /// command inside one gesture: exactly one undo entry for the whole fill.
    pub(super) fn submit_dup_entry(&mut self) {
        let Some(entry) = self.edit.dup_entry.take() else {
            return;
        };
        let Some(clip) = self
            .song
            .doc()
            .tracks()
            .iter()
            .flat_map(|t| t.clips())
            .find(|c| c.id() == entry.clip)
            .map(AsRef::as_ref)
        else {
            return;
        };
        let reject = |s: &mut Studio, reason: &str, entry: DupEntry| {
            s.notice = format!("{reason} - nothing was written");
            s.edit.dup_entry = Some(DupEntry {
                edit: entry.edit,
                error: true,
                ..entry
            });
        };
        let parsed = entry.edit.text.trim().parse::<i64>();
        let bars = match parsed {
            Ok(bars) if bars > 0 => bars,
            _ => {
                reject(self, "not a bar count", entry);
                return;
            }
        };
        let placements = match self.dup_range_plan(clip, bars) {
            Ok(placements) => placements,
            Err(reason) => {
                reject(self, &reason, entry);
                return;
            }
        };
        let clip_id = clip.id();
        self.run(|ctl| {
            ctl.begin_gesture("duplicate for bars");
            let result = (|| -> anyhow::Result<()> {
                let mut previous = clip_id;
                for _ in &placements {
                    previous = ctl.duplicate_clip(previous)?;
                }
                Ok(())
            })();
            ctl.end_gesture();
            result
        });
        if self.notice.is_empty() {
            self.edit.dup_entry = None;
        } else {
            self.edit.dup_entry = Some(DupEntry {
                edit: entry.edit,
                error: true,
                ..entry
            });
        }
    }

    pub(super) fn submit_fade_entry(&mut self) {
        let Some(entry) = self.edit.fade_entry.take() else {
            return;
        };
        let Some(clip) = self
            .song
            .doc()
            .tracks()
            .iter()
            .flat_map(|t| t.clips())
            .find(|c| c.id() == entry.clip)
            .map(AsRef::as_ref)
        else {
            return;
        };
        let bpm = self.song.doc().tempo().get();
        let length = clip.length().get();
        let (fade_in, fade_out) = (clip.fade_in().get(), clip.fade_out().get());
        let shape = clip.fade_shape();
        let other = match entry.edge {
            FadeEdge::In => fade_out,
            FadeEdge::Out => fade_in,
        };
        let reject = |s: &mut Studio, reason: &str, entry: FadeEntry| {
            s.notice = format!("{reason} - nothing was written");
            s.edit.fade_entry = Some(FadeEntry {
                edit: entry.edit,
                error: true,
                ..entry
            });
        };
        let parsed = entry.edit.text.trim().parse::<f64>();
        let ticks = parsed.ok().and_then(|ms| fade_ms_to_ticks(ms, bpm));
        let Some(ticks) = ticks else {
            reject(
                self,
                "A fade is a non-negative millisecond count, like 120 or 47.5",
                entry,
            );
            return;
        };
        if ticks > length {
            reject(self, "That fade is longer than the whole clip", entry);
            return;
        }
        if ticks + other > length {
            reject(
                self,
                "That fade overlaps the opposite end - shorten the other fade first",
                entry,
            );
            return;
        }
        let (next_in, next_out) = match entry.edge {
            FadeEdge::In => (ticks, fade_out),
            FadeEdge::Out => (fade_in, ticks),
        };
        let id = entry.clip;
        let edge_name = match entry.edge {
            FadeEdge::In => "in",
            FadeEdge::Out => "out",
        };
        self.run(|ctl| ctl.set_fade(id, next_in, next_out, shape));
        if self.notice.is_empty() {
            self.notice = format!(
                "Fade {edge_name} set to {} ticks · {:.1} ms exactly",
                ticks,
                fade_ticks_to_ms(ticks, bpm)
            );
        } else {
            // The write itself refused: keep the draft open for correction.
            self.edit.fade_entry = Some(FadeEntry {
                edit: entry.edit,
                error: true,
                ..entry
            });
        }
    }
}

const STEPS: [(&str, i64); 5] = [
    ("1/16", PPQ / 4),
    ("1/8", PPQ / 2),
    ("Beat", PPQ),
    ("Bar", 4 * PPQ),
    ("Tick", 1),
];

impl Studio {
    pub fn selected(&self) -> Option<&Clip> {
        self.song
            .doc()
            .tracks()
            .get(self.track)?
            .clips()
            .get(self.clip)
            .map(AsRef::as_ref)
    }
    pub(super) fn move_to(&mut self, id: rizz_core::ClipId, from: usize, to: usize, dx: i64) {
        let Some(track) = self.song.doc().tracks().get(to) else {
            return;
        };
        let dest = (from != to).then_some(track.id());
        self.run(|c| c.move_clip_to(id, dx, dest));
        if let Some(index) = self.song.doc().tracks()[to]
            .clips()
            .iter()
            .position(|c| c.id() == id)
        {
            self.select_clip(to, index);
        }
    }
    pub(super) fn drag_step(&self) -> i64 {
        STEPS[self.edit.grid].1
    }
    pub(super) fn drag_step_name(&self) -> &'static str {
        STEPS[self.edit.grid].0
    }
    pub(super) fn clipboard_is_empty(&self) -> bool {
        self.edit.clipboard.is_empty()
    }
    /// Paste the existing arrangement clipboard at an explicit arrangement
    /// position. This is the same controller paste operation the Edit page and
    /// Ctrl+V use; only the insertion tick comes from the clicked timeline
    /// location rather than the playhead.
    pub(super) fn paste_clip_at(&mut self, lane: usize, tick: i64) {
        let Some(track) = self.song.doc().tracks().get(lane).map(|track| track.id()) else {
            self.notice = "Choose a track for paste".into();
            return;
        };
        let contents = self.edit.clipboard.clone();
        let mut pasted = None;
        self.run(|ctl| {
            pasted = Some(ctl.paste_clip(&contents, track, tick)?);
            Ok(())
        });
        if let Some(id) = pasted
            && let Some(index) = self
                .song
                .doc()
                .tracks()
                .get(lane)
                .and_then(|track| track.clips().iter().position(|clip| clip.id() == id))
        {
            self.select_clip(lane, index);
        }
    }
    pub(super) fn apply_action(&mut self, cmd: &str) {
        let step = STEPS[self.edit.grid].1;
        let pos = self.position;
        let bpm = self.song.doc().tempo().get();
        let count = self.song.doc().tracks().len();
        match cmd {
            "select-all" => {
                self.edit.group = self
                    .song
                    .doc()
                    .tracks()
                    .iter()
                    .flat_map(|t| t.clips())
                    .map(|c| c.id())
                    .collect();
                if self.selected().is_none()
                    && let Some(i) = self
                        .song
                        .doc()
                        .tracks()
                        .iter()
                        .position(|t| !t.clips().is_empty())
                {
                    self.track = i;
                    self.clip = 0;
                }
                return;
            }
            "step" => {
                self.edit.grid = (self.edit.grid + 1) % STEPS.len();
                return;
            }
            "tempo-up" | "tempo-down" => {
                return self.run(|c| c.set_tempo(bpm + if cmd == "tempo-up" { 1. } else { -1. }));
            }
            "loop" => {
                let enabled = !self.song.doc().loop_enabled();
                let range = self
                    .song
                    .doc()
                    .loop_range()
                    .map(|(a, b)| (a.get(), b.get()))
                    .unwrap_or((0, self.song.end as i64));
                return self.run(|c| c.set_loop(Some(range), enabled));
            }
            "loop-1" | "loop-2" | "loop-4" | "loop-8" => {
                let bars = match cmd {
                    "loop-1" => 1,
                    "loop-2" => 2,
                    "loop-4" => 4,
                    _ => 8,
                };
                let start = pos / (4 * PPQ) * (4 * PPQ);
                return self.run(|c| {
                    c.set_loop(Some((start, start.saturating_add(bars * 4 * PPQ))), true)
                });
            }
            "track-add" => {
                self.run(|c| c.add_track(&format!("Audio {}", count + 1)).map(drop));
                if self.song.doc().tracks().len() > count {
                    self.select_track(count);
                    self.first = (count + 1).saturating_sub(self.visible_rows.get());
                }
                return;
            }
            _ => {}
        }
        let Some(track) = self.song.doc().tracks().get(self.track).map(|t| t.id()) else {
            self.notice = "Add a track first".into();
            return;
        };
        let mut select = None;
        if cmd == "paste" {
            let contents = self.edit.clipboard.clone();
            self.run(|c| {
                select = Some(c.paste_clip(&contents, track, pos)?);
                Ok(())
            });
        } else if matches!(cmd, "track-up" | "track-down") {
            let target = if cmd == "track-up" {
                self.track.saturating_sub(1)
            } else {
                (self.track + 1).min(count - 1)
            };
            self.run(|c| c.reorder_track(track, target));
            self.first = self
                .first
                .min(self.track)
                .max((self.track + 1).saturating_sub(self.visible_rows.get()));
        } else {
            let Some(clip) = self.selected() else {
                self.notice = "Select a clip first".into();
                return;
            };
            let id = clip.id();
            let mut range = (clip.start().get(), clip.end().get());
            let mut ids = vec![id];
            if self.edit.group.len() > 1 {
                if !matches!(cmd, "copy" | "cut" | "duplicate" | "delete" | "loop-clip") {
                    self.notice = "Select one clip for this edit".into();
                    return;
                }
                for other in self
                    .song
                    .doc()
                    .tracks()
                    .iter()
                    .flat_map(|t| t.clips())
                    .filter(|c| self.edit.group.contains(&c.id()) && c.id() != id)
                {
                    ids.push(other.id());
                    range.0 = range.0.min(other.start().get());
                    range.1 = range.1.max(other.end().get());
                }
            }
            let (a, b, curve) = (
                clip.fade_in().get(),
                clip.fade_out().get(),
                clip.fade_shape(),
            );
            let mut copied = None;
            self.run(|c| match cmd {
                "cut" | "copy" => {
                    let data = c.copy_selection(&ids)?;
                    if cmd == "cut" {
                        c.delete_selection(&ids)?;
                    }
                    copied = Some(data);
                    Ok(())
                }
                "duplicate" => {
                    select = Some(c.duplicate_selection(&ids)?);
                    Ok(())
                }
                "split" => {
                    select = Some(c.split_clip(id, pos)?);
                    Ok(())
                }
                "delete" => c.delete_selection(&ids),
                "left" => c.move_clip(id, -step),
                "right" => c.move_clip(id, step),
                "start-earlier" => c.trim_clip(id, TrimEdge::Start, -step),
                "start-later" => c.trim_clip(id, TrimEdge::Start, step),
                "end-earlier" => c.trim_clip(id, TrimEdge::End, -step),
                "end-later" => c.trim_clip(id, TrimEdge::End, step),
                "fade-in" => c.set_fade(id, a.saturating_add(step), b, curve),
                "fade-out" => c.set_fade(id, a, b.saturating_add(step), curve),
                "reset-fades" => c.set_fade(id, 0, 0, curve),
                "curve" => c.set_fade(
                    id,
                    a,
                    b,
                    if curve == FadeShape::Linear {
                        FadeShape::EqualPower
                    } else {
                        FadeShape::Linear
                    },
                ),
                "loop-clip" => c.set_loop(Some(range), true),
                _ => anyhow::bail!("Unknown edit"),
            });
            if let Some(data) = copied {
                self.edit.clipboard = data;
                self.notice = "Clip on clipboard  /  Paste at playhead".into();
            }
        }
        if let Some(id) = select
            && let Some(index) = self.song.doc().tracks()[self.track]
                .clips()
                .iter()
                .position(|c| c.id() == id)
        {
            self.select_clip(self.track, index);
        }
    }
}

pub fn shortcut(s: &mut Studio, event: &KeyEvent) -> bool {
    if !matches!(s.page, Page::Arrange | Page::Edit) {
        return false;
    }
    let action = match &event.key {
        Key::Command('a') => "select-all",
        Key::Command('c') => "copy",
        Key::Command('x') => "cut",
        Key::Command('v') => "paste",
        Key::Command('d') => "duplicate",
        Key::Delete => "delete",
        Key::Text(k) if k == "s" => "split",
        Key::Text(k) if k == "l" => "loop",
        Key::Text(k) if k == "i" => {
            super::bottom::select_keep_editor(s);
            return true;
        }
        Key::Command('+' | '=') => {
            s.zoom_at(true, None);
            return true;
        }
        Key::Command('-') => {
            s.zoom_at(false, None);
            return true;
        }
        Key::Command('0') => {
            s.zoom = 1;
            s.left = 0.;
            return true;
        }
        _ => return false,
    };
    s.apply_action(action);
    true
}

pub fn dock(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let mut panel = el().key("edit-dock").size(w, h).fill(p.panel);
    let clip = s.selected();
    let desc = clip.map_or_else(
        || "No clip selected".to_string(),
        |c| {
            format!(
                "{}    /    {} ticks    /    fades  {} : {}    /    at sample {}",
                c.name().chars().take(28).collect::<String>(),
                c.length().get(),
                c.fade_in().get(),
                c.fade_out().get(),
                c.source_offset().get()
            )
        },
    );
    let grid = format!("Step  {}", STEPS[s.edit.grid].0);
    let curve = if clip.is_some_and(|c| c.fade_shape() == FadeShape::Linear) {
        "Linear"
    } else {
        "Equal power"
    };
    let groups: [(&str, &[(&str, &str)]); 4] = [
        (
            "CLIP",
            &[
                ("copy", "Copy"),
                ("cut", "Cut"),
                ("paste", "Paste"),
                ("duplicate", "Duplicate"),
                ("split", "Split here"),
                ("delete", "Delete"),
            ],
        ),
        (
            "POSITION",
            &[
                ("step", &grid),
                ("left", "Move −"),
                ("right", "Move +"),
                ("start-earlier", "Start −"),
                ("start-later", "Start +"),
                ("end-earlier", "End −"),
                ("end-later", "End +"),
            ],
        ),
        (
            "FADES",
            &[
                ("fade-in", "Fade in +"),
                ("fade-out", "Fade out +"),
                ("curve", curve),
                ("reset-fades", "Clear fades"),
            ],
        ),
        (
            "SESSION",
            &[
                ("track-add", "Add track"),
                ("track-up", "Track up"),
                ("track-down", "Track down"),
                ("loop-clip", "Loop clip"),
                ("loop-1", "1 bar"),
                ("loop-2", "2 bars"),
                ("loop-4", "4 bars"),
                ("loop-8", "8 bars"),
            ],
        ),
    ];
    for (row, (name, commands)) in groups.into_iter().enumerate() {
        let y = 12. + row as f32 * 36.;
        panel = panel.child(
            p.label(name, 11., 700., p.dim)
                .absolute(18. * u, (y + 7.) * u),
        );
        for (i, &(key, label)) in commands.iter().enumerate() {
            panel = panel.child(
                p.control(key, label, 104., key == "step", move |s| {
                    s.apply_action(key)
                })
                .absolute((126. + 110. * i as f32) * u, y * u),
            );
        }
    }
    panel
        .child(
            p.label(desc, 12., 600., p.accent)
                .absolute(806. * u, 19. * u),
        )
        .child(
            p.label("Split and paste use the playhead", 12., 500., p.dim)
                .absolute(592. * u, 91. * u),
        )
}

pub fn transport(s: &Studio, p: &Palette) -> El {
    let u = p.scale;
    let bpm = s.song.doc().tempo().get();
    let mut tempo = el()
        .key("tempo")
        .role("slider")
        .label("Tempo in BPM")
        .focusable(true)
        .focus_ring(2., 1., p.accent)
        .size(73. * u, 28. * u)
        .a11y_value(format!("{bpm:.1} BPM"))
        .range_value(bpm, 20., 999.)
        .on_step(|s: &mut Studio, step, _| {
            let next = (s.song.doc().tempo().get() + step as f64).clamp(20., 999.);
            s.run(|c| c.set_tempo(next));
        })
        .on_set_value(|s: &mut Studio, value, _| s.run(|c| c.set_tempo(value)));
    for (i, (cmd, text)) in [("tempo-down", "−"), ("tempo-up", "+")]
        .into_iter()
        .enumerate()
    {
        tempo = tempo.child(
            p.control(cmd, text, 34., false, move |s| s.apply_action(cmd))
                .role("presentation")
                .focusable(false)
                .absolute(i as f32 * 39. * u, 0.),
        );
    }
    el().size(146. * u, 28. * u)
        .child(tempo.absolute(0., 0.))
        .child(
            p.control("loop", "Loop", 68., s.song.doc().loop_enabled(), |s| {
                s.apply_action("loop")
            })
            .label("Toggle loop")
            .absolute(78. * u, 0.),
        )
}

#[test]
fn shift_selected_drag_previews_cancels_and_moves_together() -> anyhow::Result<()> {
    use rune::{Env, Mods, PhysicalInput, Runtime};
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/night-market/Night Market.rizz.json");
    let score = super::score::Score::load(&path, true)?;
    let original = score.doc().clone();
    let a = original.tracks()[0].clips()[0].id();
    let b = original.tracks()[1].clips()[0].id();
    let mut rt = Runtime::new(
        Studio::new(score),
        super::view,
        (1280., 720.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    rt.settle_all();
    rt.click(&format!("clip-{a}"));
    let (x, y) = rt.find(&format!("clip-{b}")).unwrap();
    rt.physical_input(PhysicalInput::Modifiers(Mods::SHIFT));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    rt.frame(0.016);
    assert_eq!(rt.state.edit.group, BTreeSet::from([a, b]));
    rt.pointer_down(x, y);
    rt.pointer_move(x - 20., y - 45.);
    rt.frame(0.016);
    assert_eq!(rt.state.edit.ghost.as_ref().unwrap().len(), 2);
    assert_eq!(
        rt.state.edit.drag.as_ref().unwrap().bounded(-240, -1),
        (0, 0)
    );
    rt.cancel_pointer();
    rt.frame(0.016);
    assert!(rt.state.edit.ghost.is_none());
    assert!(Arc::ptr_eq(&original, rt.state.song.doc()));
    rt.pointer_down(x, y);
    rt.pointer_move(x + 40., y);
    rt.pointer_up(x + 40., y);
    rt.frame(0.016);
    let tracks = rt.state.song.doc().tracks();
    let delta = tracks[0].clip(a).unwrap().start().get();
    assert!(delta > 0, "{}", rt.state.notice);
    assert_eq!(tracks[1].clip(b).unwrap().start().get(), 3840 + delta);
    assert_eq!(rt.state.edit.group, BTreeSet::from([a, b]));
    assert_eq!(rt.state.selected().unwrap().id(), a);
    rt.click("Undo");
    assert!(Arc::ptr_eq(&original, rt.state.song.doc()));
    Ok(())
}
