//! Offline rendering through the same `process_block` (SPEC §2.3, R-ENG-06).

use std::sync::Arc;

use rizz_core::engine_api::EngineCommandSink;

use crate::engine::{Engine, EngineError};
use crate::handle::{EngineHandle, RetireQueue};
use crate::plan::RenderPlan;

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

impl OfflineRenderer {
    /// Creates a renderer for `plan` that calls `process_block` with
    /// `block` frames per call (`block` may exceed the plan's `max_block`).
    ///
    /// # Errors
    /// [`EngineError::InvalidConfig`] if the plan's configuration or `block`
    /// is invalid.
    pub fn new(plan: Arc<RenderPlan>, block: usize) -> Result<Self, EngineError> {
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

    /// The UI-side handle (submit plans, transport, meters).
    pub fn handle_mut(&mut self) -> &mut EngineHandle {
        &mut self.handle
    }

    /// Retired plans.
    pub fn retired(&mut self) -> &mut RetireQueue {
        &mut self.retired
    }

    /// Renders `left.len().min(right.len())` frames. Allocation-free, so it
    /// can be wrapped in an allocation guard as a whole (R-RT-01).
    pub fn render_into(&mut self, left: &mut [f32], right: &mut [f32]) {
        let total = left.len().min(right.len());
        let mut off = 0;
        while off < total {
            let n = self.block.min(total - off);
            {
                let mut out: [&mut [f32]; 2] = [&mut self.buf_l[..n], &mut self.buf_r[..n]];
                self.engine.process_block(&mut out, n);
            }
            left[off..off + n].copy_from_slice(&self.buf_l[..n]);
            right[off..off + n].copy_from_slice(&self.buf_r[..n]);
            off += n;
        }
    }

    /// Renders `frames` frames into new buffers `(left, right)`.
    #[must_use]
    pub fn render(&mut self, frames: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        self.render_into(&mut l, &mut r);
        (l, r)
    }
}
