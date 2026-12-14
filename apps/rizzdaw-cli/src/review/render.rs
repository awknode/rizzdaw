//! Offline only. Inputs are a private document and already verified, resident media.
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use rizz_core::{
    ConstantTempoMap, DeviceKind, Document, MasterBus, Ticks, TimeMap, Track, TrackId,
};
use rizz_engine::analysis::review::{MAX_FRAMES, MAX_TOTAL_FRAMES, MAX_TRACKS, Signal, Tap};
use rizz_engine::mix::{MusicRack, Patch, Role};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, RenderPlan,
    compile,
};

use super::{Cancel, Error, INVALID, Result, check, limit};

pub(super) const BLOCK: usize = 512;

pub(super) struct Selection<'a> {
    pub rate: u32,
    pub reserved_bytes: u64,
    pub(super) frames: Range<usize>,
    tracks: &'a [TrackId],
}

impl<'a> Selection<'a> {
    pub fn new(doc: &Document, ticks: &Range<Ticks>, tracks: &'a [TrackId]) -> Result<Self> {
        let mut devices = 0;
        for slot in doc
            .tracks()
            .iter()
            .flat_map(|t| t.devices())
            .chain(doc.master().devices())
        {
            // The first slot may be an instrument. Neither bypass nor mute is permission.
            if !matches!(slot.kind(), DeviceKind::Builtin(_)) {
                return Err(Error(
                    "external_plugin",
                    "Remove all external plugins, including disabled slots and instruments",
                ));
            }
            devices += 1u64;
        }
        if doc.loop_enabled()
            || doc.tracks().len() > 64
            || devices > 128
            || doc.media().len() > 256
            || doc.tracks().iter().map(|t| t.clips().len()).sum::<usize>() > 1024
        {
            return Err(limit(
                "Expected a linear project with <=64 tracks, 128 devices, 256 media and 1024 clips",
            ));
        }
        for t in doc.tracks() {
            if !matches!(MusicRack::read(t), Ok(None)) {
                return Err(Error(
                    "unsupported_rack",
                    "Layered track racks are unavailable for review",
                ));
            }
        }
        for (i, &id) in tracks.iter().enumerate() {
            let t = doc
                .track(id)
                .ok_or(Error("unknown_track", "Select an existing track ID"))?;
            if tracks[..i].contains(&id) || Patch::read(t).map_err(|_| INVALID)?.role != Role::Track
            {
                return Err(Error(
                    "unsupported_track",
                    "Choose unique regular tracks; buses have no independent dry tap",
                ));
            }
        }
        let rate = match doc.sample_rate_hint() {
            0 => 48000,
            n @ 8000..=96000 => n,
            _ => return Err(limit("Review requires 8000..96000 Hz")),
        };
        let map = ConstantTempoMap::new(doc.tempo(), rate).map_err(|_| INVALID)?;
        let start = map.ticks_to_samples(ticks.start).get();
        let end = map.ticks_to_samples(ticks.end).get();
        let passes = tracks.len() as u64 + 1;
        if start < 0
            || start >= end
            || end > i64::from(rate) * 300
            || passes > MAX_TRACKS as u64 + 1
            || end as u64 * passes > 32_000_000
        {
            return Err(limit(
                "Empty or excessive range: 300 s including pre-roll, 9 passes and 32M rendered frames total",
            ));
        }
        let length = (end - start) as u64;
        if length > MAX_FRAMES as u64 || length * passes > MAX_TOTAL_FRAMES as u64 {
            return Err(limit(
                "Selection exceeds 4.8M frames per tap or 24M across taps",
            ));
        }
        // Reserve stereo PCM and a conservative six-second stereo delay per device.
        let reserved_bytes = 8 * (length * passes + devices * 6 * u64::from(rate.max(48000)));
        Ok(Self {
            rate,
            reserved_bytes,
            frames: start as usize..end as usize,
            tracks,
        })
    }

    pub(super) fn prepare(
        &self,
        doc: &Document,
        media: &MediaCacheProvider,
        cancel: &mut Cancel<'_>,
    ) -> Result<Arc<RenderPlan>> {
        check(cancel)?;
        self.check_patterns(doc, cancel)?;
        check(cancel)?;
        build(doc, media, self.rate)
    }

    pub fn render(
        &self,
        doc: &Document,
        media: &MediaCacheProvider,
        cancel: &mut Cancel<'_>,
    ) -> Result<Audio> {
        let plan = self.prepare(doc, media, cancel)?;
        let latency = output_latency(doc, &plan)?;
        let mut taps = vec![self.pass(&plan, Tap::Master, 0, cancel)?];
        check_devices(doc, &plan)?;
        for &id in self.tracks {
            check(cancel)?;
            let t = doc.track(id).ok_or(INVALID)?;
            // Construct defaults instead of guessing which routing/automation keys to erase.
            let dry = Track::new(id, "", t.color()).with_clips(t.clips().to_vec());
            let copy = doc
                .clone()
                .with_tracks(vec![Arc::new(dry)])
                .with_master(Arc::new(MasterBus::new()));
            taps.push(self.pass(
                &build(&copy, media, self.rate)?,
                Tap::IndependentDry(id),
                latency,
                cancel,
            )?);
        }
        Ok(Audio {
            plan,
            taps,
            latency,
        })
    }

    // A failed live recipe parse normally schedules the backing WAV without
    // warning. Compile just tagged clips against an empty cache: any request
    // for media now exposes fallback, even if ordinary clips share its ID.
    fn check_patterns(&self, doc: &Document, cancel: &mut Cancel<'_>) -> Result<()> {
        let mut tracks = Vec::new();
        for track in doc.tracks() {
            check(cancel)?;
            let clips: Vec<_> = track
                .clips()
                .iter()
                .filter(|clip| rizz_engine::freeze::has_pattern(clip))
                .cloned()
                .collect();
            if !clips.is_empty() {
                tracks.push(Arc::new(
                    Track::new(track.id(), "", track.color()).with_clips(clips),
                ));
            }
        }
        if tracks.is_empty() {
            return Ok(());
        }
        let probe = doc
            .clone()
            .with_tracks(tracks)
            .with_master(Arc::new(MasterBus::new()));
        let plan = compile(
            &probe,
            &MediaCacheProvider::from(rizz_media::MediaCache::new()),
            &DspProcessorFactory,
            &NoPlugins,
            EngineConfig::new(self.rate, BLOCK),
        )
        .map_err(|_| INVALID)?;
        if plan.report().warnings.iter().any(|warning| {
            matches!(
                warning.kind,
                rizz_engine::CompileIssueKind::MediaUnavailable
                    | rizz_engine::CompileIssueKind::SynthBudgetExceeded
            )
        }) {
            return Err(Error(
                "unsupported_pattern",
                "A live synth recipe requires backing audio fallback; review refused",
            ));
        }
        Ok(())
    }

    pub(super) fn pass(
        &self,
        plan: &Arc<RenderPlan>,
        tap: Tap,
        delay: usize,
        cancel: &mut Cancel<'_>,
    ) -> Result<Stereo> {
        let mut renderer = OfflineRenderer::new(plan.clone(), BLOCK).map_err(|_| INVALID)?;
        let mut result = Stereo {
            tap,
            left: vec![0.; self.frames.len()],
            right: vec![0.; self.frames.len()],
        };
        let (mut left, mut right) = ([0.; BLOCK], [0.; BLOCK]);
        // Follow export's block boundaries even when the selection starts mid-block.
        // Zero padding before a dry source's first delayed sample is intentional.
        for pos in (delay..self.frames.end).step_by(BLOCK) {
            check(cancel)?;
            let n = BLOCK.min(self.frames.end - pos);
            renderer.render_into(&mut left[..n], &mut right[..n]);
            let engine = renderer.engine_mut();
            if engine.is_faulted()
                || engine.active_plan().is_none()
                || engine.position_samples() != (pos - delay + n) as i64
            {
                return Err(Error(
                    "render_fault",
                    "Offline engine failed to render a complete block; review discarded",
                ));
            }
            let skip = self.frames.start.saturating_sub(pos).min(n);
            if skip < n {
                let to = pos + skip - self.frames.start..pos + n - self.frames.start;
                result.left[to.clone()].copy_from_slice(&left[skip..n]);
                result.right[to].copy_from_slice(&right[skip..n]);
            }
        }
        Ok(result)
    }
}

fn build(doc: &Document, media: &MediaCacheProvider, rate: u32) -> Result<Arc<RenderPlan>> {
    let plan = compile(
        doc,
        media,
        &DspProcessorFactory,
        &NoPlugins,
        EngineConfig::new(rate, BLOCK),
    )
    .map_err(|_| INVALID)?;
    if !plan.report().warnings.is_empty() {
        return Err(Error(
            "compile_warning",
            "Review requires a complete render without warnings or fallback",
        ));
    }
    Ok(Arc::new(plan))
}

pub(super) fn check_devices(doc: &Document, plan: &RenderPlan) -> Result<()> {
    if doc
        .tracks()
        .iter()
        .flat_map(|t| t.devices())
        .chain(doc.master().devices())
        .any(|slot| plan.device_nonfinite_count(slot.id()) != Some(0))
    {
        return Err(Error("nonfinite", "Device produced non-finite audio"));
    }
    Ok(())
}

// Align dry sources on the Float32 export clock. In plan order, audio inputs
// arrive before inserts and a duck key joins after them (plan::connect).
// Musical echo/reverb are effects, never additional device latency.
fn output_latency(doc: &Document, plan: &RenderPlan) -> Result<usize> {
    let mut arrivals = BTreeMap::new();
    let mut departures = BTreeMap::new();
    let mut master = 0;
    for id in plan.track_ids() {
        let patch = Patch::read(doc.track(id).ok_or(INVALID)?).map_err(|_| INVALID)?;
        let audio = arrivals.get(&id).copied().unwrap_or(0)
            + plan.track_latency(id).ok_or(INVALID)? as usize;
        let key = match patch.duck_from {
            Some(key) => *departures.get(&key).ok_or(INVALID)?,
            None => 0,
        };
        let out = audio.max(key);
        departures.insert(id, out);
        for dest in patch.output.into_iter().chain(patch.send) {
            let value = arrivals.entry(dest).or_insert(0);
            *value = out.max(*value);
        }
        if patch.output.is_none() {
            master = master.max(out);
        }
    }
    Ok(master + plan.master_latency() as usize)
}

pub(super) struct Stereo {
    tap: Tap,
    left: Vec<f32>,
    right: Vec<f32>,
}

pub(super) struct Audio {
    pub plan: Arc<RenderPlan>,
    pub latency: usize,
    taps: Vec<Stereo>,
}

impl Audio {
    pub fn signals(&self) -> Vec<Signal<'_>> {
        self.taps
            .iter()
            .map(|s| Signal {
                tap: s.tap,
                left: &s.left,
                right: Some(&s.right),
            })
            .collect()
    }
}
