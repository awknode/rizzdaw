//! Take picks are ordinary later-wins clips; transitions are incoming clip metadata.
use super::{
    ClipId, Context, Document, DocumentController, Result, Samples, Ticks, TimeMap, ensure,
};
use rizz_core::{Clip, ConstantTempoMap, Passthrough, Track};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::Arc,
};

const COMP: &str = "org.rizzdaw.comp.v1";
const XFADE: &str = "org.rizzdaw.crossfade.v1";
type Fields = Map<String, Value>;

/// Left indices of isolated partial overlaps. A long earlier take can span
/// multiple neighbours, so keep the furthest tail, not just the previous one.
fn crossings(clips: &[Arc<Clip>]) -> impl Iterator<Item = usize> + '_ {
    let mut tail = Ticks(0);
    clips.windows(2).enumerate().filter_map(move |(i, pair)| {
        let (a, b) = (&pair[0], &pair[1]);
        let isolated = tail <= b.start() && clips.get(i + 2).is_none_or(|c| c.start() >= a.end());
        tail = tail.max(a.end());
        (isolated && a.start() < b.start() && b.start() < a.end() && a.end() < b.end()).then_some(i)
    })
}

/// The crossfade pair an incoming clip claims, if its passthrough carries
/// well-formed transition metadata. Purely descriptive — no validation of the
/// overlap geometry, which is what `overlaps` adds.
fn xfade_target(clip: &Clip) -> Option<ClipId> {
    let fields: Value = serde_json::from_str(clip.passthrough().as_json()?).ok()?;
    fields.get(XFADE)?.as_str()?.parse().ok()
}

/// One isolated partial overlap between adjacent clips on a lane. The overlap
/// span is derived geometry — nothing about its length is ever stored — and
/// `paired` reflects whether the incoming clip's transition metadata points
/// at the outgoing one.
pub struct Overlap {
    pub left: usize,
    pub start: i64,
    pub end: i64,
    pub paired: bool,
}

/// Every isolated partial overlap on a lane, in clip order. Locked or frozen
/// clips still report here: this is the honest geometry of the arrangement,
/// and the editing guards live in the commands that act on it.
pub fn overlaps(clips: &[Arc<Clip>]) -> Vec<Overlap> {
    crossings(clips)
        .map(|i| {
            let (a, b) = (&clips[i], &clips[i + 1]);
            Overlap {
                left: i,
                start: b.start().get(),
                end: a.end().get(),
                paired: xfade_target(b) == Some(a.id()),
            }
        })
        .collect()
}

struct Crossing {
    track: usize,
    left: usize,
    incoming: Fields,
}

impl Crossing {
    fn enabled(&self) -> bool {
        self.incoming.contains_key(XFADE)
    }

    fn apply(mut self, clips: &mut [Arc<Clip>], enabled: bool) {
        if enabled {
            self.incoming
                .insert(XFADE.into(), json!(clips[self.left].id().to_string()));
        } else {
            self.incoming.remove(XFADE);
        }
        let target = &mut clips[self.left + 1];
        let data = Passthrough::from_json(Value::Object(self.incoming).to_string());
        *target = Arc::new((**target).clone().with_passthrough(data));
    }
}

/// Ordered passes and audible regions (zero-based pass, absolute ticks).
pub struct TakeStack<'a> {
    pub takes: Vec<&'a Clip>,
    pub regions: Vec<(usize, Range<i64>)>,
    track: usize,
    overlays: Range<usize>,
}

fn fields(data: &Passthrough, legacy: Option<&Fields>) -> Result<Fields> {
    let map: Fields = serde_json::from_str(data.as_json().unwrap_or("{}"))?;
    for m in std::iter::once(&map).chain(legacy) {
        ensure!(
            ["locked", "org.rizzdaw.locked"]
                .iter()
                .all(|k| m.get(*k).is_none_or(|v| v.as_bool() == Some(false))),
            "Track or clip is locked"
        );
        ensure!(
            [
                "org.rizzdaw.pattern",
                "org.rizzdaw.rack",
                "org.rizzdaw.link",
                "org.rizzdaw.freeze",
                "org.rizzdaw.flow-freeze"
            ]
            .iter()
            .all(|key| !m.contains_key(*key)),
            "Choose unlinked, unfrozen audio clips"
        );
    }
    ensure!(
        legacy.is_none_or(|m| m.keys().all(|k| map.contains_key(k))),
        "Metadata outside undo snapshot"
    );
    Ok(map)
}

fn origin(id: ClipId, map: &Fields) -> Result<Option<ClipId>> {
    let Some(marker) = map.get(COMP) else {
        return Ok(None);
    };
    let pair = marker.as_array().context("Unknown comp metadata")?;
    ensure!(
        pair.len() == 2 && pair[0].as_str().and_then(|s| s.parse::<ClipId>().ok()) == Some(id),
        "Invalid comp identity"
    );
    Ok(Some(
        pair[1].as_str().context("Invalid comp source")?.parse()?,
    ))
}

fn overlay_offset(doc: &Document, source: &Clip, start: i64) -> Result<Samples> {
    let media = doc.media().get(&source.media()).context("Missing take")?;
    let map = ConstantTempoMap::new(doc.tempo(), media.native_rate())?;
    let delta = map.ticks_to_samples(Ticks(start - source.start().get()));
    let offset = source
        .source_offset()
        .get()
        .checked_add(delta.get())
        .context("Offset overflow")?;
    ensure!(
        offset >= 0 && (offset as u64) < media.length_frames(),
        "Outside take media"
    );
    Ok(Samples(offset))
}

fn overlay_fades(source: &Clip, span: Range<i64>) -> (Ticks, Ticks) {
    let len = span.end - span.start;
    let head = if span.start == source.start().get() {
        source.fade_in().get().min(len)
    } else {
        0
    };
    let tail = if span.end == source.end().get() {
        source.fade_out().get().min(len - head)
    } else {
        0
    };
    (Ticks(head), Ticks(tail))
}

fn overlay(doc: &Document, source: &Clip, span: Range<i64>) -> Result<Clip> {
    let len = span.end - span.start;
    let offset = overlay_offset(doc, source, span.start)?;
    let (head, tail) = overlay_fades(source, span.clone());
    let id = ClipId::new();
    let data = json!({(COMP): [id.to_string(), source.id().to_string()]});
    Ok(
        Clip::new(id, source.media(), Ticks(span.start), Ticks(len))?
            .with_source_offset(offset)?
            .with_gain_db(source.gain_db())?
            .with_fades(head, tail, source.fade_shape())?
            .with_color(source.color())
            .with_name(format!("Comp · {}", source.name()))
            .with_passthrough(Passthrough::from_json(data.to_string())),
    )
}

impl DocumentController {
    pub(super) fn ensure_no_comps(&self) -> Result<()> {
        for clip in self.project().tracks().iter().flat_map(|t| t.clips()) {
            let embedded = clip
                .passthrough()
                .as_json()
                .map(serde_json::from_str::<Value>)
                .transpose()?;
            let legacy = self.extensions.clips.get(&clip.id());
            ensure!(
                legacy.is_none_or(|m| !m.contains_key(COMP))
                    && embedded.is_none_or(|m| m.get(COMP).is_none()),
                "Revert comps before changing tempo"
            );
        }
        Ok(())
    }

    fn comp_track(&self, id: ClipId) -> Result<(usize, &Track, usize)> {
        let (n, track, index) = self
            .project()
            .tracks()
            .iter()
            .enumerate()
            .find_map(|(n, t)| {
                t.clips()
                    .iter()
                    .position(|c| c.id() == id)
                    .map(|i| (n, t, i))
            })
            .context("Clip no longer exists")?;
        rizz_engine::freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
        fields(track.passthrough(), self.extensions.tracks.get(&track.id()))?;
        Ok((n, track, index))
    }

    fn check_coverage(&self, clip: &Clip) -> Result<()> {
        let media = self
            .project()
            .media()
            .get(&clip.media())
            .context("Missing audio")?;
        let map = ConstantTempoMap::new(self.project().tempo(), media.native_rate())?;
        // Allow the last tick to round past EOF, but never advertise silent takes.
        let last = map.ticks_to_samples(Ticks(clip.length().get() - 1));
        ensure!(
            clip.source_offset()
                .get()
                .checked_add(last.get())
                .is_some_and(|n| n >= 0 && (n as u64) < media.length_frames()),
            "Clip extends beyond its recording"
        );
        Ok(())
    }

    fn pass_fields(&self, clip: &Clip) -> Result<Fields> {
        self.check_coverage(clip)?;
        fields(clip.passthrough(), self.extensions.clips.get(&clip.id()))
    }

    fn commit_comp(&mut self, n: usize, clips: Vec<Arc<Clip>>, label: &str) -> Result<()> {
        ensure!(!self.history.in_gesture(), "Finish current gesture first");
        let mut tracks = self.project().tracks().to_vec();
        tracks[n] = Arc::new((*tracks[n]).clone().with_clips(clips));
        let next = Arc::new((**self.project()).clone().with_tracks(tracks));
        self.audio.rebuild(&next)?;
        self.history.push(label, next);
        Ok(())
    }

    fn crossing(&self, track: usize, clips: &[Arc<Clip>], i: usize) -> Result<Crossing> {
        let (a, b) = (&clips[i], &clips[i + 1]);
        let first = self.pass_fields(a)?;
        let second = self.pass_fields(b)?;
        ensure!(
            !first.contains_key(COMP) && !second.contains_key(COMP),
            "Resolve take stack first"
        );
        if let Some(value) = first.get(XFADE) {
            ensure!(
                value
                    .as_str()
                    .and_then(|s| s.parse::<ClipId>().ok())
                    .is_some(),
                "Unknown transition metadata"
            );
        }
        if let Some(value) = second.get(XFADE) {
            ensure!(
                value.as_str().and_then(|s| s.parse::<ClipId>().ok()) == Some(a.id()),
                "Incoming clip already paired elsewhere"
            );
        }
        Ok(Crossing {
            track,
            left: i,
            incoming: second,
        })
    }

    fn pair(&self, left: ClipId, right: ClipId) -> Result<Crossing> {
        let (n, track, i) = self.comp_track(left)?;
        let clips = track.clips();
        ensure!(
            clips.get(i + 1).is_some_and(|b| b.id() == right)
                && crossings(clips).any(|index| index == i),
            "Need an isolated partial overlap"
        );
        self.crossing(n, clips, i)
    }

    pub fn crossfade_state(&self, left: ClipId, right: ClipId) -> Result<bool> {
        Ok(self.pair(left, right)?.enabled())
    }

    /// Placement edits only change clip geometry and lanes. Media and tempo
    /// (used for coverage) are unchanged. Inspect the *final* sorted lanes.
    fn selected_crossings(&self, doc: &Document, ids: &BTreeSet<ClipId>) -> Vec<Crossing> {
        let mut pairs = Vec::new();
        for (n, track) in doc.tracks().iter().enumerate() {
            let clips = track.clips();
            if !clips.iter().any(|c| ids.contains(&c.id()))
                || rizz_engine::freeze::ensure_editable(track).is_err()
                || fields(track.passthrough(), self.extensions.tracks.get(&track.id())).is_err()
            {
                continue;
            }
            for i in crossings(clips) {
                if (ids.contains(&clips[i].id()) || ids.contains(&clips[i + 1].id()))
                    && let Ok(pair) = self.crossing(n, clips, i)
                {
                    pairs.push(pair);
                }
            }
        }
        pairs
    }

    /// Pairs are in track order. Copy each affected lane at most once.
    fn stage_crossings(doc: Arc<Document>, pairs: Vec<Crossing>, enabled: bool) -> Arc<Document> {
        let mut edits = pairs
            .into_iter()
            .filter(|p| p.enabled() != enabled)
            .peekable();
        if edits.peek().is_none() {
            return doc;
        }
        let mut tracks = doc.tracks().to_vec();
        while let Some(n) = edits.peek().map(|p| p.track) {
            let mut clips = tracks[n].clips().to_vec();
            while let Some(pair) = edits.next_if(|p| p.track == n) {
                pair.apply(&mut clips, enabled);
            }
            tracks[n] = Arc::new((*tracks[n]).clone().with_clips(clips));
        }
        Arc::new((*doc).clone().with_tracks(tracks))
    }

    pub fn auto_crossfade(&self) -> bool {
        self.auto_crossfade
    }

    pub fn toggle_auto_crossfade(&mut self) {
        self.auto_crossfade = !self.auto_crossfade;
    }

    pub(super) fn commit_placement(
        &mut self,
        next: Arc<Document>,
        ids: &BTreeSet<ClipId>,
        label: &str,
    ) -> Result<()> {
        let next = if self.auto_crossfade {
            let pairs = self.selected_crossings(&next, ids);
            Self::stage_crossings(next, pairs, true)
        } else {
            next
        };
        self.audio.rebuild(&next)?;
        self.history.push(label, next);
        Ok(())
    }

    pub fn toggle_crossfade(&mut self, ids: &BTreeSet<ClipId>) -> Result<()> {
        let pairs = self.selected_crossings(self.project(), ids);
        ensure!(
            !pairs.is_empty(),
            "Select either clip in an isolated partial audio overlap"
        );
        let enabled = pairs.iter().any(|p| !p.enabled());
        self.commit_crossings(pairs, enabled)
    }

    pub fn set_crossfade(&mut self, left: ClipId, right: ClipId, enabled: bool) -> Result<()> {
        let pair = self.pair(left, right)?;
        if pair.enabled() == enabled {
            return self.audio.ensure_ready();
        }
        self.commit_crossings(vec![pair], enabled)
    }

    fn commit_crossings(&mut self, pairs: Vec<Crossing>, enabled: bool) -> Result<()> {
        ensure!(!self.history.in_gesture(), "Finish current gesture first");
        let removed: Vec<_> = pairs
            .iter()
            .filter(|_| !enabled)
            .map(|p| self.project().tracks()[p.track].clips()[p.left + 1].id())
            .collect();
        let next = Self::stage_crossings(self.project().clone(), pairs, enabled);
        self.audio.rebuild(&next)?;
        self.history.push(
            if enabled {
                "Crossfade"
            } else {
                "Remove crossfade"
            },
            next,
        );
        // CR-002 fills missing embedded keys on save. Undo owns the original
        // marker in the restored snapshot; never resurrect it via the side map.
        for right in removed {
            if let Some(extra) = self.extensions.clips.get_mut(&right) {
                extra.remove(XFADE);
            }
        }
        Ok(())
    }

    /// Resolve a selected source OR a cut. Only verified overlays may be replaced.
    pub fn take_stack(&self, selected: ClipId) -> Result<TakeStack<'_>> {
        let (n, track, i) = self.comp_track(selected)?;
        let clips = track.clips();
        let metadata = |c: &Clip| fields(c.passthrough(), self.extensions.clips.get(&c.id()));
        let id = origin(selected, &metadata(&clips[i])?)?.unwrap_or(selected);
        let source = track.clip(id).context("Missing comp source")?;
        let start = source.start().get();
        let end = source.end().get();
        let first = clips.partition_point(|c| c.start().get() < start);
        let stop = clips.partition_point(|c| c.start().get() < end);
        ensure!(
            (first..stop).contains(&i) && clips[..first].iter().all(|c| c.end().get() <= start),
            "Unrelated overlap in take stack"
        );
        let mut takes: Vec<&Clip> = Vec::new();
        let mut cursor = start;
        let mut regions = Vec::new();
        let mut index = BTreeMap::new();
        for c in &clips[first..stop] {
            let map = metadata(c)?;
            ensure!(!map.contains_key(XFADE), "Resolve crossfade first");
            if let Some(from) = origin(c.id(), &map)? {
                let take: usize = *index.get(&from).context("Unknown comp source")?;
                ensure!(
                    take + 1 < takes.len()
                        && takes[take].media() == c.media()
                        && c.start().get() >= cursor
                        && c.end().get() <= end,
                    "Invalid comp overlay"
                );
                if cursor < c.start().get() {
                    regions.push((takes.len() - 1, cursor..c.start().get()));
                }
                cursor = c.end().get();
                regions.push((take, c.start().get()..cursor));
            } else {
                ensure!(
                    regions.is_empty() && c.start().get() == start && c.end().get() == end,
                    "Align takes to the same start and length"
                );
                index.insert(c.id(), takes.len());
                takes.push(c);
            }
        }
        ensure!(
            takes.len() >= 2 && index.contains_key(&id),
            "Stack two audio takes of equal length at the same start"
        );
        if cursor < end {
            regions.push((takes.len() - 1, cursor..end));
        }
        // Keep Revert reachable for older projects retimed after comping.
        // Without cuts there is nothing to recover; require playable takes.
        if first + takes.len() == stop {
            for take in &takes {
                self.check_coverage(take)?;
            }
        }
        Ok(TakeStack {
            track: n,
            overlays: first + takes.len()..stop,
            takes,
            regions,
        })
    }

    /// None reverts the stack to the latest pass; ranges are half-open project ticks.
    pub fn comp_take(&mut self, source: ClipId, range: Option<Range<i64>>) -> Result<()> {
        let stack = self.take_stack(source)?;
        let selected = stack
            .takes
            .iter()
            .position(|c| c.id() == source)
            .context("Pick an original take")?;
        let latest = stack.takes.len() - 1;
        let base = stack.takes[latest];
        let full = base.start().get()..base.end().get();
        let (take, span, label) = match range {
            Some(span) => {
                if !stack.overlays.is_empty() {
                    for pass in &stack.takes {
                        self.check_coverage(pass)?;
                    }
                    let cuts =
                        &self.project().tracks()[stack.track].clips()[stack.overlays.clone()];
                    let picks = stack.regions.iter().filter(|(p, _)| *p != latest);
                    for ((pass, region), cut) in picks.zip(cuts) {
                        self.check_coverage(cut)?;
                        let offset =
                            overlay_offset(self.project(), stack.takes[*pass], region.start)?;
                        ensure!(
                            cut.source_offset() == offset,
                            "Comp timing changed; revert comp first"
                        );
                    }
                }
                ensure!(
                    !span.is_empty() && span.start >= full.start && span.end <= full.end,
                    "Region outside take"
                );
                (selected, span, "Comp region")
            }
            None => (latest, full, "Revert comp"),
        };
        let mut regions: Vec<(usize, Range<i64>)> = Vec::new();
        let mut append = |pass, part: Range<i64>| {
            if part.is_empty() {
                return;
            }
            if let Some((last, r)) = regions.last_mut()
                && *last == pass
            {
                r.end = part.end;
            } else {
                regions.push((pass, part));
            }
        };
        for (pass, r) in &stack.regions {
            append(*pass, r.start..r.end.min(span.start));
            append(take, r.start.max(span.start)..r.end.min(span.end));
            append(*pass, r.start.max(span.end)..r.end);
        }
        if regions == stack.regions {
            return self.audio.ensure_ready();
        }
        let mut clips = self.project().tracks()[stack.track].clips().to_vec();
        let mut old: BTreeMap<_, _> = stack
            .regions
            .iter()
            .filter(|(p, _)| *p != latest)
            .zip(clips.drain(stack.overlays))
            .map(|((p, r), c)| ((*p, r.start, r.end), c))
            .collect();
        for (pass, r) in regions {
            if pass == latest {
                continue;
            }
            if let Some(c) = old.remove(&(pass, r.start, r.end)) {
                clips.push(c);
            } else {
                clips.push(Arc::new(overlay(self.project(), stack.takes[pass], r)?));
            }
        }
        for (&(pass, start, end), c) in &old {
            let take = stack.takes[pass];
            ensure!(
                c.gain_db() == take.gain_db()
                    && c.fade_shape() == take.fade_shape()
                    && (c.fade_in(), c.fade_out()) == overlay_fades(take, start..end),
                "Restore the cut's original gain and fades before replacing it"
            );
            ensure!(
                fields(c.passthrough(), self.extensions.clips.get(&c.id()))?.len() == 1,
                "Cut has additional metadata; cannot replace safely"
            );
        }
        self.commit_comp(stack.track, clips, label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(
        start: i64,
        configure: impl FnOnce(&mut Value),
    ) -> Result<(Temp, DocumentController, ClipId, ClipId)> {
        let dir = Temp(std::env::temp_dir().join(format!("comp-{}", ClipId::new())));
        fs::create_dir(&dir.0)?;
        let mut file: Value = serde_json::from_str(include_str!(
            "../../../../examples/afterglow/Afterglow.rizz.json"
        ))?;
        let project = &mut file["project"];
        project["media"] = json!([project["media"][0]]);
        project["tracks"] = json!([project["tracks"][0]]);
        let clips = &mut project["tracks"][0]["clips"];
        clips[0]["gain_db"] = json!(-3.);
        clips[1]["future"] = json!({"nested":[1,false]});
        clips[1]["start_ticks"] = json!(start);
        configure(clips);
        let path = dir.0.join("test.rizz.json");
        fs::write(&path, serde_json::to_vec(&file)?)?;
        fs::write(
            dir.0.join("break.wav"),
            include_bytes!("../../../../examples/afterglow/break.wav"),
        )?;
        let ctl = DocumentController::open(path, true)?;
        let clips = ctl.project().tracks()[0].clips();
        let ids = (clips[0].id(), clips[1].id());
        Ok((dir, ctl, ids.0, ids.1))
    }

    #[test]
    fn split_pick_uses_native_offsets_and_reverts_in_one_step() -> Result<()> {
        let (_dir, mut ctl, a, b) = fixture(0, |_| {})?;
        assert!(ctl.comp_take(a, Some(-1..10)).is_err());
        assert!(ctl.set_crossfade(a, b, true).is_err());
        ctl.comp_take(a, Some(960..3840))?;
        let before = ctl.project().clone();
        ctl.comp_take(b, Some(1920..2880))?;
        let clips = ctl.project().tracks()[0].clips();
        assert_eq!(clips.len(), 4);
        assert_eq!(clips[2].source_offset(), Samples(24000));
        assert_eq!(clips[3].source_offset(), Samples(72000));
        assert_eq!(clips[3].gain_db().get(), -3.);
        let cut = clips[2].id();
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(ctl.project(), &before));
        assert!(ctl.redo()?);
        let mut copy = DocumentController::open(ctl.save_copy()?, true)?;
        assert_eq!(copy.take_stack(cut)?.regions.len(), 5);
        copy.comp_take(a, None)?;
        assert_eq!(copy.project().tracks()[0].clips().len(), 2);
        assert!(copy.undo()?);
        assert_eq!(copy.take_stack(a)?.regions.len(), 5);
        Ok(())
    }

    #[test]
    fn customized_cuts_survive_unrelated_picks_and_block_replacement() -> Result<()> {
        let (_dir, mut ctl, a, b) = fixture(0, |_| {})?;
        ctl.comp_take(a, Some(960..3840))?;
        let cut = ctl.project().tracks()[0].clips()[2].id();
        ctl.set_clip_gain(cut, -9.)?;
        ctl.comp_take(a, Some(4800..5760))?;
        assert_eq!(
            ctl.project().tracks()[0].clip(cut).unwrap().gain_db().get(),
            -9.
        );
        let before = ctl.project().clone();
        assert!(ctl.comp_take(b, Some(1920..2880)).is_err());
        assert!(Arc::ptr_eq(ctl.project(), &before));
        ctl.set_clip_gain(cut, -3.)?;
        ctl.set_fade(cut, 120, 240, rizz_core::FadeShape::Linear)?;
        let before = ctl.project().clone();
        assert!(ctl.comp_take(b, Some(1920..2880)).is_err());
        assert!(ctl.comp_take(a, None).is_err());
        assert!(Arc::ptr_eq(ctl.project(), &before));
        Ok(())
    }

    #[test]
    fn tempo_guard_tracks_live_markers_and_allows_recovery() -> Result<()> {
        for bpm in [60., 180.] {
            let (_dir, mut ctl, a, b) = fixture(0, |_| {})?;
            ctl.comp_take(a, Some(960..6720))?;
            let before = ctl.project().clone();
            ctl.set_tempo(120.)?;
            assert!(ctl.set_tempo(bpm).is_err());
            assert!(Arc::ptr_eq(ctl.project(), &before));

            // Simulate a legacy tempo edit: either past EOF or still within
            // the recording but at the wrong native offset.
            ctl.edit(rizz_core::edit::EditCommand::SetTempo { bpm })?;
            let mut loaded = DocumentController::open(ctl.save_copy()?, true)?;
            let cut = loaded.project().tracks()[0].clips()[2].id();
            assert_eq!(loaded.take_stack(cut)?.takes.len(), 2);
            assert!(loaded.comp_take(b, Some(1920..2880)).is_err());
            assert!(loaded.set_tempo(120.).is_err());
            assert!(!loaded.undo_stack().can_undo());
            loaded.comp_take(a, None)?;
            assert_eq!(loaded.project().tracks()[0].clips().len(), 2);
            loaded.set_tempo(120.)?;
            assert_eq!(loaded.project().tempo().get(), 120.);
        }
        Ok(())
    }

    #[test]
    fn removing_loaded_transition_survives_save_without_losing_extras() -> Result<()> {
        let (_dir, mut ctl, a, b) = fixture(6720, |_| {})?;
        ctl.set_crossfade(a, b, true)?;
        let mut loaded = DocumentController::open(ctl.save_copy()?, true)?;
        assert!(loaded.crossfade_state(a, b)?);
        loaded.set_crossfade(a, b, false)?;
        let copy = DocumentController::open(loaded.save_copy()?, true)?;
        assert!(!copy.crossfade_state(a, b)?);
        assert_eq!(
            copy.extensions().clips[&b]["future"],
            json!({"nested":[1,false]})
        );
        assert!(loaded.undo()?);
        assert!(loaded.crossfade_state(a, b)?);
        Ok(())
    }

    #[test]
    fn rename_clip_never_stages_automatic_transitions() -> Result<()> {
        let (_dir, mut ctl, a, b) = fixture(6720, |_| {})?;
        let before = ctl.project().clone();
        ctl.toggle_auto_crossfade();
        for bad in ["  ", "bad\nline", "split\u{2028}line"] {
            assert!(ctl.rename_clip(a, bad).is_err());
        }
        ctl.rename_clip(a, before.tracks()[0].clip(a).unwrap().name())?;
        assert!(Arc::ptr_eq(&before, ctl.project()));
        ctl.rename_clip(a, "Bleed · A")?;
        let reopened = DocumentController::open(ctl.save_copy()?, true)?;
        assert!(!reopened.crossfade_state(a, b)?);
        let named = reopened.project().tracks()[0].clip(a).unwrap();
        assert_eq!(named.name(), "Bleed · A");
        assert_eq!(named.media(), before.tracks()[0].clip(a).unwrap().media());
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        ctl.set_crossfade(a, b, true)?;
        ctl.rename_clip(b, "Bleed · B")?;
        let copy = DocumentController::open(ctl.save_copy()?, true)?;
        assert!(copy.crossfade_state(a, b)?);
        assert_eq!(
            copy.extensions().clips[&b]["future"],
            json!({"nested":[1,false]})
        );
        Ok(())
    }

    #[test]
    fn automatic_lane_move_is_opt_in_and_single_undo() -> Result<()> {
        let (_dir, mut ctl, a, b) = fixture(7680, |_| {})?;
        assert!(!ctl.auto_crossfade());
        ctl.move_clip(b, -960)?;
        assert!(!ctl.crossfade_state(a, b)?);
        let first = ctl.project().tracks()[0].id();
        let second = ctl.add_track("Other")?;
        ctl.move_clip_to(b, 0, Some(second))?;
        let before = ctl.project().clone();
        ctl.toggle_auto_crossfade();
        ctl.move_clip_to(b, 0, Some(first))?;
        assert!(ctl.crossfade_state(a, b)?);
        assert!(ctl.move_clip(a, 120).is_err());
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(ctl.auto_crossfade());
        assert!(ctl.redo()?);
        assert!(ctl.crossfade_state(a, b)?);
        Ok(())
    }

    #[test]
    fn automatic_trim_preserves_metadata_and_custom_fades() -> Result<()> {
        let (_dir, mut ctl, a, b) = fixture(6720, |clips| {
            clips[0]["length_ticks"] = json!(6720);
            clips[1]["fade_out_ticks"] = json!(120);
        })?;
        let before = ctl.project().clone();
        ctl.toggle_auto_crossfade();
        ctl.trim_clip(a, rizz_core::edit::TrimEdge::End, 960)?;
        let copy = DocumentController::open(ctl.save_copy()?, true)?;
        assert!(copy.crossfade_state(a, b)?);
        assert_eq!(
            copy.project().tracks()[0].clip(b).unwrap().fade_out(),
            Ticks(120)
        );
        assert_eq!(
            copy.extensions().clips[&b]["future"],
            json!({"nested":[1,false]})
        );
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(!ctl.undo_stack().can_undo());
        Ok(())
    }

    #[test]
    fn group_move_and_selection_toggle_cover_both_edges_atomically() -> Result<()> {
        let (_dir, mut ctl, a, b) = fixture(6720, |clips| {
            let mut third = clips[1].clone();
            third["id"] = json!(ClipId::new().to_string());
            third["start_ticks"] = json!(14400);
            clips.as_array_mut().unwrap().push(third);
        })?;
        let c = ctl.project().tracks()[0].clips()[2].id();
        let before = ctl.project().clone();
        ctl.toggle_auto_crossfade();
        ctl.move_selection(&[a, b].into(), 960, 0)?;
        assert!(ctl.crossfade_state(a, b)? && ctl.crossfade_state(b, c)?);
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(ctl.redo()?);
        ctl.toggle_crossfade(&[b].into())?;
        assert!(!ctl.crossfade_state(a, b)? && !ctl.crossfade_state(b, c)?);
        ctl.toggle_crossfade(&[a].into())?;
        assert!(ctl.crossfade_state(a, b)? && !ctl.crossfade_state(b, c)?);
        ctl.toggle_crossfade(&[b].into())?;
        assert!(ctl.crossfade_state(a, b)? && ctl.crossfade_state(b, c)?);
        assert!(ctl.undo()?);
        assert!(ctl.crossfade_state(a, b)? && !ctl.crossfade_state(b, c)?);
        Ok(())
    }

    #[test]
    fn protected_neighbor_is_not_rewritten_by_automatic_or_manual_action() -> Result<()> {
        let (_dir, mut ctl, a, b) = fixture(7680, |clips| clips[1]["locked"] = json!(true))?;
        let original = ctl.project().tracks()[0]
            .clip(b)
            .unwrap()
            .passthrough()
            .clone();
        ctl.toggle_auto_crossfade();
        ctl.move_clip(a, 960)?;
        assert!(ctl.toggle_crossfade(&[a].into()).is_err());
        assert_eq!(
            ctl.project().tracks()[0].clip(b).unwrap().passthrough(),
            &original
        );
        assert!(ctl.undo()?);
        assert!(!ctl.undo_stack().can_undo());
        Ok(())
    }

    #[test]
    fn three_way_intersection_is_not_a_crossing() -> Result<()> {
        let (_dir, mut ctl, a, b) = fixture(6720, |clips| {
            let mut third = clips[1].clone();
            third["id"] = json!(ClipId::new().to_string());
            third["start_ticks"] = json!(7200);
            clips.as_array_mut().unwrap().push(third);
        })?;
        assert!(ctl.set_crossfade(a, b, true).is_err());
        assert!(!ctl.undo_stack().can_undo());
        Ok(())
    }

    #[test]
    fn stale_pair_and_locked_sources_are_not_claimed() -> Result<()> {
        let (_dir, mut ctl, a, b) =
            fixture(6720, |c| c[1][XFADE] = json!(ClipId::new().to_string()))?;
        assert!(ctl.set_crossfade(a, b, true).is_err());
        assert!(!ctl.undo_stack().can_undo());
        let (_dir, mut ctl, a, _) = fixture(0, |c| c[1]["locked"] = json!(true))?;
        assert!(ctl.comp_take(a, Some(0..960)).is_err());
        assert!(!ctl.undo_stack().can_undo());
        Ok(())
    }
}
