//! Take picks are ordinary later-wins clips; transitions are incoming clip metadata.
use super::{
    ClipId, Context, Document, DocumentController, Result, Samples, Ticks, TimeMap, ensure,
};
use rizz_core::{Clip, ConstantTempoMap, Passthrough, Track};
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, ops::Range, sync::Arc};

const COMP: &str = "org.rizzdaw.comp.v1";
const XFADE: &str = "org.rizzdaw.crossfade.v1";
type Fields = Map<String, Value>;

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

    /// Check both neighbors and all earlier tails; never silently retarget a stale pair.
    pub fn crossfade_state(&self, left: ClipId, right: ClipId) -> Result<bool> {
        let (_, track, i) = self.comp_track(left)?;
        let clips = track.clips();
        let a = &clips[i];
        let b = clips
            .get(i + 1)
            .filter(|b| b.id() == right)
            .context("Choose adjacent clips")?;
        ensure!(
            a.start() < b.start()
                && b.start() < a.end()
                && a.end() < b.end()
                && clips[..i].iter().all(|c| c.end() <= b.start())
                && clips.get(i + 2).is_none_or(|c| c.start() >= a.end()),
            "Need an isolated partial overlap"
        );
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
        let Some(value) = second.get(XFADE) else {
            return Ok(false);
        };
        ensure!(
            value.as_str().and_then(|s| s.parse::<ClipId>().ok()) == Some(left),
            "Incoming clip already paired elsewhere"
        );
        Ok(true)
    }

    pub fn set_crossfade(&mut self, left: ClipId, right: ClipId, enabled: bool) -> Result<()> {
        if self.crossfade_state(left, right)? == enabled {
            return self.audio.ensure_ready();
        }
        let (n, track, i) = self.comp_track(right)?;
        let mut clips = track.clips().to_vec();
        let mut map = self.pass_fields(&clips[i])?;
        if enabled {
            map.insert(XFADE.into(), json!(left.to_string()));
        } else {
            map.remove(XFADE);
        }
        let data = Passthrough::from_json(Value::Object(map).to_string());
        clips[i] = Arc::new((*clips[i]).clone().with_passthrough(data));
        self.commit_comp(
            n,
            clips,
            if enabled {
                "Crossfade"
            } else {
                "Remove crossfade"
            },
        )?;
        // CR-002 fills missing embedded keys on save. Undo owns the original
        // marker in the restored snapshot; never resurrect it via the side map.
        if !enabled && let Some(extra) = self.extensions.clips.get_mut(&right) {
            extra.remove(XFADE);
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
