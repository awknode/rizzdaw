//! Offline rendering through the same `process_block` (SPEC §2.3, R-ENG-06).

use std::sync::Arc;

use rizz_core::engine_api::EngineCommandSink;

use crate::StreamWorker;
use crate::engine::{Engine, EngineError};
use crate::handle::{EngineHandle, RetireQueue};
use crate::plan::RenderPlan;
use rizz_media::stream::Error;

/// Drives an [`Engine`] as fast as possible into buffers.
///
/// Playback starts at sample 0 (or [`OfflineRenderer::start_at`]) without
/// the live start fade. The plan is installed by the first `process_block`.
/// Retired plans stay in [`OfflineRenderer::retired`] until drained.
pub struct OfflineRenderer {
    engine: Engine,
    handle: EngineHandle,
    retired: RetireQueue,
    block: usize,
    buf_l: Box<[f32]>,
    buf_r: Box<[f32]>,
}

impl std::fmt::Debug for OfflineRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OfflineRenderer")
            .field("block", &self.block)
            .field("engine", &self.engine)
            .finish_non_exhaustive()
    }
}

/// Linear stereo sample peak and count of over-range channel samples after
/// all master inserts and the master fader, before the final device clamp.
/// This is a sample measurement, not an intersample or encoded true peak.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MasterLevels {
    pub peak: f32,
    pub clipped: u64,
}

pub(crate) struct MasterWindow {
    skip: usize,
    levels: MasterLevels,
}

impl MasterWindow {
    pub(crate) fn observe(&mut self, offset: usize, left: &[f32], right: &[f32]) {
        let skip = self.skip.saturating_sub(offset);
        for channel in [left, right] {
            for &sample in channel.iter().skip(skip) {
                let level = sample.abs();
                if level.is_finite() {
                    self.levels.peak = self.levels.peak.max(level);
                    self.levels.clipped += u64::from(level > 1.);
                }
            }
        }
    }
}

#[test]
fn master_trim_counts_channel_overs_across_internal_chunks() {
    let mut window = MasterWindow {
        skip: 3,
        levels: MasterLevels::default(),
    };
    window.observe(0, &[8., -4.], &[3., 2.]);
    window.observe(2, &[9., 1., -1.125], &[-8., -1., 1.25]);
    window.observe(5, &[0., -1.5], &[0., 1.]);
    assert_eq!(
        window.levels,
        MasterLevels {
            peak: 1.5,
            clipped: 3
        }
    );
}

impl OfflineRenderer {
    /// Creates a renderer for `plan` that calls `process_block` with
    /// `block` frames per call (`block` may exceed the plan's `max_block`).
    ///
    /// # Errors
    /// [`EngineError::InvalidConfig`] if the plan's configuration or `block`
    /// is invalid, or [`EngineError::PagedMedia`] for paged plans.
    pub fn new(plan: Arc<RenderPlan>, block: usize) -> Result<Self, EngineError> {
        if plan.has_paged_media() {
            return Err(EngineError::PagedMedia);
        }
        Self::create(plan, block)
    }

    fn create(plan: Arc<RenderPlan>, block: usize) -> Result<Self, EngineError> {
        if block == 0 {
            return Err(EngineError::InvalidConfig);
        }
        let parts = Engine::create(plan.config())?;
        let (mut engine, mut handle) = (parts.engine, parts.handle);
        handle
            .submit_plan(plan)
            .map_err(|_| EngineError::InvalidConfig)?;
        engine.start_without_fade();
        Ok(Self {
            engine,
            handle,
            retired: parts.retired,
            block,
            buf_l: vec![0.0; block].into_boxed_slice(),
            buf_r: vec![0.0; block].into_boxed_slice(),
        })
    }

    /// Restarts playback at `sample` (no fade).
    pub fn start_at(&mut self, sample: i64) {
        self.engine.set_position_samples(sample);
        self.engine.start_without_fade();
    }

    /// The engine (e.g. to inspect transport state).
    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }

    /// The UI-side handle (submit resident plans, transport, meters).
    pub fn handle_mut(&mut self) -> &mut EngineHandle {
        &mut self.handle
    }

    /// Retired plans.
    pub fn retired(&mut self) -> &mut RetireQueue {
        &mut self.retired
    }

    /// Renders `left.len().min(right.len())` frames. Allocation-free, so it
    /// can be wrapped in an allocation guard as a whole (R-RT-01).
    ///
    /// # Panics
    /// If the caller used `handle_mut` to install a paged replacement plan.
    /// This driver cannot return a read error. Use [`PagedRenderer`] instead.
    pub fn render_into(&mut self, left: &mut [f32], right: &mut [f32]) {
        let total = left.len().min(right.len());
        let mut off = 0;
        while off < total {
            let n = self.block.min(total - off);
            {
                let mut out: [&mut [f32]; 2] = [&mut self.buf_l[..n], &mut self.buf_r[..n]];
                self.engine.process_block(&mut out, n);
            }
            assert!(
                !self
                    .engine
                    .active_plan()
                    .is_some_and(|p| p.has_paged_media()),
                "paged replacement requires PagedRenderer"
            );
            left[off..off + n].copy_from_slice(&self.buf_l[..n]);
            right[off..off + n].copy_from_slice(&self.buf_r[..n]);
            off += n;
        }
    }

    /// Render simultaneous master and post-fader track audio into equal length
    /// slices. Keeps all sends, sidechains, mute and solo decisions live. The
    /// track is tapped before parent summation and final-mix compensation.
    ///
    /// # Errors
    /// Discard both outputs on empty buffers, a length mismatch, missing track, fault, or a
    /// paged replacement plan, which requires the paged driver.
    pub fn render_with_track_into(
        &mut self,
        track: rizz_core::TrackId,
        left: &mut [f32],
        right: &mut [f32],
        post: &mut [[f32; 2]],
    ) -> Result<(), &'static str> {
        if left.is_empty() {
            return Err("Empty track capture");
        }
        if left.len() != right.len() || left.len() != post.len() {
            return Err("Mismatched capture lengths");
        }
        for ((l, r), dst) in left
            .chunks_mut(self.block)
            .zip(right.chunks_mut(self.block))
            .zip(post.chunks_mut(self.block))
        {
            let n = dst.len();
            self.engine
                .process_with_tap(&mut [l, r], n, Some((track, dst)));
            if self.engine.is_faulted()
                || self
                    .engine
                    .active_plan()
                    .is_none_or(|p| p.has_paged_media() || p.find_track(track).is_none())
            {
                return Err("Post-fader capture unavailable");
            }
        }
        Ok(())
    }

    /// Render one offline block to the master and any number of post-fader
    /// taps. Each tap must hold at least the requested number of frames;
    /// unused suffixes of reusable buffers are never written. No allocations.
    ///
    /// # Errors
    /// Discard the block if the size, active plan or any target is invalid.
    pub fn render_taps_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        taps: &mut [(rizz_core::TrackId, &mut [[f32; 2]])],
    ) -> Result<(), &'static str> {
        self.capture(left, right, taps, None)
    }

    /// As [`Self::render_taps_block`], measuring only the master suffix
    /// after `skip` frames of pre-roll in this call. DSP still runs from
    /// the first frame of the block. Skipping the whole block returns zero.
    ///
    /// # Errors
    /// Discard the block if its size, active plan or a track is invalid.
    pub fn render_measured_block(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        taps: &mut [(rizz_core::TrackId, &mut [[f32; 2]])],
        skip: usize,
    ) -> Result<MasterLevels, &'static str> {
        let mut window = MasterWindow {
            skip,
            levels: MasterLevels::default(),
        };
        self.capture(left, right, taps, Some(&mut window))?;
        Ok(window.levels)
    }

    fn capture(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        taps: &mut [(rizz_core::TrackId, &mut [[f32; 2]])],
        measurement: Option<&mut MasterWindow>,
    ) -> Result<(), &'static str> {
        let n = left.len();
        if n == 0 || n > self.block || right.len() != n || taps.iter().any(|(_, buf)| buf.len() < n)
        {
            return Err("Invalid capture block size");
        }
        self.engine
            .process_with_taps(&mut [left, right], n, taps, measurement);
        if self.engine.is_faulted()
            || self.engine.active_plan().is_none_or(|p| {
                p.has_paged_media() || taps.iter().any(|(id, _)| p.find_track(*id).is_none())
            })
        {
            return Err("Post-fader capture unavailable");
        }
        Ok(())
    }

    /// Renders `frames` frames into new buffers `(left, right)`.
    #[must_use]
    pub fn render(&mut self, frames: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        self.render_into(&mut l, &mut r);
        (l, r)
    }
}

/// Checked worker-side export. Pass a freshly compiled paged plan, without
/// live preparation. Write only to temporary output until all calls succeed.
pub struct PagedRenderer {
    inner: OfflineRenderer,
    worker: StreamWorker,
    seek: bool,
    range: Option<(i64, i64)>,
}

impl PagedRenderer {
    /// `pages` is shared by all sources, 1..=256. A larger working set
    /// fails before processing that block; reduce block or increase pages.
    pub fn new(mut plan: RenderPlan, block: usize, pages: usize) -> Result<Self, Error> {
        if block == 0 || block > crate::EngineConfig::MAX_CAPACITY {
            return Err(Error::Range);
        }
        if plan
            .report()
            .warnings
            .iter()
            .any(|w| w.kind == crate::CompileIssueKind::MediaUnavailable)
        {
            return Err(Error::Invalid("missing media in paged export"));
        }
        let (range, enabled) = plan.loop_samples();
        let worker = StreamWorker::attach(&mut plan, pages, true)?;
        let inner = OfflineRenderer::create(Arc::new(plan), block)
            .map_err(|_| Error::Invalid("invalid renderer"))?;
        Ok(Self {
            inner,
            worker,
            seek: false,
            range: range.filter(|_| enabled),
        })
    }

    /// Seek in engine samples, without a live start fade.
    pub fn start_at(&mut self, sample: i64) {
        self.inner.start_at(sample);
        self.seek = true;
    }

    /// Worker-only. On any error discard the output and this renderer.
    pub fn render_into(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), Error> {
        self.render(left, right, None)
    }

    /// Worker-only simultaneous master and post-fader stem, including all
    /// routed detector inputs. Requires nonempty buffers: a fresh plan is
    /// installed by the first block. Discard both outputs on any error.
    pub fn render_with_track_into(
        &mut self,
        track: rizz_core::TrackId,
        left: &mut [f32],
        right: &mut [f32],
        post: &mut [[f32; 2]],
    ) -> Result<(), Error> {
        if left.is_empty() || left.len() != post.len() {
            return Err(Error::Range);
        }
        self.render(left, right, Some((track, post)))
    }

    /// Inspect device health after processing without exposing transport or
    /// plan swaps that could bypass the verified page worker.
    pub fn active_plan(&self) -> Option<&RenderPlan> {
        self.inner.engine.active_plan().map(Arc::as_ref)
    }

    fn render(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        mut tap: Option<(rizz_core::TrackId, &mut [[f32; 2]])>,
    ) -> Result<(), Error> {
        if left.len() != right.len() {
            return Err(Error::Range);
        }
        let r = &mut self.inner;
        let mut offset = 0;
        for (lout, rout) in left.chunks_mut(r.block).zip(right.chunks_mut(r.block)) {
            let n = lout.len();
            let before = r.engine.position_samples();
            self.worker
                .offline(before, self.range, n, std::mem::take(&mut self.seek))?;
            let stem = tap
                .as_mut()
                .map(|(id, out)| (*id, &mut out[offset..offset + n]));
            r.engine
                .process_with_tap(&mut [&mut r.buf_l[..n], &mut r.buf_r[..n]], n, stem);
            // Don't let the next page demand silently follow a stalled or
            // misadvanced linear clock. A loop can legitimately wrap here.
            if r.engine.is_faulted()
                || (self.range.is_none()
                    && before.checked_add(n as i64) != Some(r.engine.position_samples()))
                || r.engine.active_plan().is_none_or(|p| {
                    p.stream_stats().missing_frames != 0
                        || tap
                            .as_ref()
                            .is_some_and(|(id, _)| p.find_track(*id).is_none())
                })
            {
                return Err(Error::Invalid("incomplete paged render"));
            }
            lout.copy_from_slice(&r.buf_l[..n]);
            rout.copy_from_slice(&r.buf_r[..n]);
            offset += n;
        }
        Ok(())
    }
}
