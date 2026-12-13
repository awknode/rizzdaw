//! A take stack is a run of equally placed audio clips. The last pass plays
//! through gaps between ordinary, later-wins overlay clips. Only those overlays
//! carry metadata. Older readers and offline renders hear the same comp.
use super::*;
use rizz_core::{Clip, ConstantTempoMap, Passthrough, Samples, TimeMap, Track};
use serde_json::Value;
use std::ops::Range;

const KEY: &str = "org.rizzdaw.comp.v1";

/// Source identity plus a half-open project tick range. None reverts the stack.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    /// One of the original passes, never an overlay.
    pub take: ClipId,
    /// Absolute project ticks to replace.
    pub range: Option<Range<i64>>,
}

/// Visible take stack. Indices are local to the projected track snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct Stack {
    pub(crate) sources: Range<usize>,
    pub(crate) overlays: Range<usize>,
    pub(crate) runs: Vec<Run>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Run {
    pub take: usize,
    pub span: Range<i64>,
}

// Bind to both ids. Copy/paste, splitting or unrelated metadata must never
// cause a normal clip to be deleted by Revert.
struct CompRegion {
    take: ClipId,
    span: Range<i64>,
}

impl CompRegion {
    fn read(c: &Clip) -> Option<Self> {
        let mut data: Value = serde_json::from_str(c.passthrough().as_json()?).ok()?;
        let [overlay, take]: [ClipId; 2] =
            serde_json::from_value(data.get_mut(KEY)?.take()).ok()?;
        (overlay == c.id()).then_some(Self {
            take,
            span: c.start().get()..c.end().get(),
        })
    }
}

fn source(c: &Clip) -> bool {
    crossfade::properties(c) == (true, None) && CompRegion::read(c).is_none()
}

pub(super) fn stacks(track: &Track) -> Vec<Stack> {
    let clips = track.clips();
    let mut result = Vec::new();
    let mut i = 0;
    while i + 1 < clips.len() {
        let first = &clips[i];
        let same = |c: &Clip| c.start() == first.start() && c.length() == first.length();
        if !same(&clips[i + 1]) || !source(first) {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < clips.len() && same(&clips[i]) && source(&clips[i]) {
            i += 1;
        }
        if i - start < 2 {
            continue;
        }
        let end = first.end().get();
        let mut cursor = first.start().get();
        let mut runs = Vec::new();
        let mut j = i;
        // Later, unrelated overlaps would obscure the result. Leave such
        // stacks as ordinary clips rather than claiming or deleting them.
        while let Some(c) = clips.get(j).filter(|c| c.start().get() < end) {
            let Some(region) = CompRegion::read(c) else {
                break;
            };
            let Some(take) = (start..i - 1).find(|&t| clips[t].id() == region.take) else {
                break;
            };
            if c.media() != clips[take].media()
                || region.span.start < cursor
                || region.span.end > end
            {
                break;
            }
            if cursor < c.start().get() {
                runs.push(Run {
                    take: i - 1,
                    span: cursor..c.start().get(),
                });
            }
            cursor = region.span.end;
            runs.push(Run {
                take,
                span: region.span,
            });
            j += 1;
        }
        if clips.get(j).is_some_and(|c| c.start().get() < end) {
            continue;
        }
        if cursor < end {
            runs.push(Run {
                take: i - 1,
                span: cursor..end,
            });
        }
        result.push(Stack {
            sources: start..i,
            overlays: i..j,
            runs,
        });
        i = j;
    }
    result
}

impl Stack {
    fn replace(&self, take: usize, range: Range<i64>) -> Vec<Run> {
        let mut result = Vec::<Run>::new();
        let mut append = |take, span: Range<i64>| {
            if span.is_empty() {
                return;
            }
            if let Some(last) = result.last_mut()
                && last.take == take
            {
                last.span.end = span.end;
            } else {
                result.push(Run { take, span });
            }
        };
        for r in &self.runs {
            let a = r.span.start;
            let b = r.span.end;
            append(r.take, a..b.min(range.start));
            append(take, a.max(range.start)..b.min(range.end));
            append(r.take, a.max(range.end)..b);
        }
        result
    }
}

fn overlay(doc: &Document, c: &Clip, span: Range<i64>) -> Result<Clip, String> {
    let media = doc.media().get(&c.media()).ok_or("Missing take media")?;
    let map = ConstantTempoMap::new(doc.tempo(), media.native_rate()).map_err(|e| e.to_string())?;
    // Always work from the original, not a previously rounded cut.
    let offset = c
        .source_offset()
        .get()
        .checked_add(
            map.ticks_to_samples(Ticks(span.start - c.start().get()))
                .get(),
        )
        .filter(|&n| n >= 0 && (n as u64) < media.length_frames())
        .ok_or("Comp starts outside the source recording")?;
    let id = ClipId::new();
    let length = span.end - span.start;
    let fade_in = if span.start == c.start().get() {
        c.fade_in().get().min(length)
    } else {
        0
    };
    let fade_out = if span.end == c.end().get() {
        c.fade_out().get().min(length - fade_in)
    } else {
        0
    };
    let marker = serde_json::json!({(KEY): [id.to_string(), c.id().to_string()]});
    Clip::new(id, c.media(), Ticks(span.start), Ticks(length))
        .and_then(|c| c.with_source_offset(Samples(offset)))
        .and_then(|part| part.with_gain_db(c.gain_db()))
        .and_then(|part| part.with_fades(Ticks(fade_in), Ticks(fade_out), c.fade_shape()))
        .map(|part| {
            part.with_color(c.color())
                .with_name(format!("Comp · {}", c.name()))
                .with_passthrough(Passthrough::from_json(marker.to_string()))
        })
        .map_err(|e| e.to_string())
}

impl DocumentController {
    pub(super) fn comp(&mut self, edit: Edit) -> ActionResult {
        if self.undo.in_gesture() {
            return Err("Finish the current edit first".into());
        }
        let (track, stack, take) = self
            .view
            .tracks
            .iter()
            .find_map(|t| {
                t.comps.iter().find_map(|s| {
                    s.sources
                        .clone()
                        .find(|&i| t.clips[i].id == edit.take)
                        .map(|i| (t, s, i))
                })
            })
            .ok_or("Take stack has changed")?;
        let c = &track.clips[take];
        let (label, runs) = if let Some(range) = edit.range {
            if range.is_empty() || range.start < c.start || range.end > c.end() {
                return Err("Invalid take region".into());
            }
            ("Comp Region", stack.replace(take, range))
        } else {
            (
                "Revert Comp",
                stack.replace(stack.sources.end - 1, c.start..c.end()),
            )
        };
        if runs == stack.runs {
            return Ok(None);
        }
        let mut next = self.document().clone();
        let clips = self
            .document()
            .track(track.id)
            .ok_or("Missing take track")?
            .clips();
        // Only replace changed cuts. Keep disjoint clips' identity, metadata
        // and source offsets even if tempo changed since they were picked.
        let latest = stack.sources.end - 1;
        let mut old: std::collections::BTreeMap<_, _> = stack
            .runs
            .iter()
            .filter(|run| run.take != latest)
            .zip(stack.overlays.clone())
            .map(|(run, i)| ((run.take, run.span.start, run.span.end), clips[i].id()))
            .collect();
        let mut additions = Vec::new();
        for run in runs {
            if run.take != latest
                && old
                    .remove(&(run.take, run.span.start, run.span.end))
                    .is_none()
            {
                additions.push(overlay(&next, &clips[run.take], run.span)?);
            }
        }
        if !old.is_empty() {
            let ids = old.into_values().collect();
            next = apply(&next, &EditCommand::DeleteClips { clips: ids })
                .map_err(|e| e.to_string())?;
        }
        for clip in additions {
            next = apply(
                &next,
                &EditCommand::AddClip {
                    track: track.id,
                    clip,
                },
            )
            .map_err(|e| e.to_string())?;
        }
        self.undo.push(label, next);
        self.after_document_change();
        Ok(None)
    }
}
