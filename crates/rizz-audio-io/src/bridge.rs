//! The renderer bridge: preallocated planar scratch plus format conversion,
//! and the wait-free slot that hands the bridge to whichever driver (device
//! callback or Null timer thread) is active.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::convert::{OutputSample, fill_silence, interleave_stereo};
use crate::renderer::AudioRenderer;

/// Owns the renderer and the preallocated planar scratch buffers.
///
/// [`Bridge::prepare`] allocates (non-real-time). [`Bridge::render_interleaved`]
/// and [`Bridge::render_discard`] never allocate (R-RT-01): they render in
/// chunks of at most `max_block` frames into the scratch buffers and convert
/// into the device buffer.
pub struct Bridge {
    pub(crate) timing: Option<std::sync::Arc<crate::CallbackTiming>>,
    pub(crate) generation: u64,
    renderer: Box<dyn AudioRenderer>,
    left: Vec<f32>,
    right: Vec<f32>,
    max_block: usize,
    sample_rate: u32,
}

impl Bridge {
    /// Wraps a renderer. It is not prepared yet: until [`Bridge::prepare`] is
    /// called, rendering outputs silence.
    #[must_use]
    pub fn new(renderer: Box<dyn AudioRenderer>) -> Self {
        Self {
            timing: None,
            generation: 0,
            renderer,
            left: Vec::new(),
            right: Vec::new(),
            max_block: 0,
            sample_rate: 0,
        }
    }

    /// Sizes the scratch for `max_block` frames and prepares the renderer
    /// (non-real-time; allocates).
    pub fn prepare(&mut self, sample_rate: u32, max_block: usize) {
        let max_block = max_block.max(1);
        self.left = vec![0.0; max_block];
        self.right = vec![0.0; max_block];
        self.max_block = max_block;
        self.sample_rate = sample_rate;
        self.renderer.prepare(sample_rate, max_block);
    }

    /// Control thread only, before the first callback of each new driver.
    pub(crate) fn next_generation(&mut self) {
        self.renderer.driver_changed();
        if let Some(timing) = self.timing.take() {
            timing.interrupt();
        }
        self.generation = self.generation.saturating_add(1);
    }

    /// The prepared block size (0 if not prepared).
    #[must_use]
    pub fn max_block(&self) -> usize {
        self.max_block
    }

    /// The prepared sample rate (0 if not prepared).
    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Renders one block of `frames` frames (≤ `max_block`) into the scratch.
    fn render_chunk(&mut self, frames: usize) {
        let left = &mut self.left[..frames];
        let right = &mut self.right[..frames];
        left.fill(0.0);
        right.fill(0.0);
        let mut bufs: [&mut [f32]; 2] = [left, right];
        self.renderer.process(&mut bufs, frames);
    }

    /// Fills an interleaved device buffer with `channels` samples per frame.
    ///
    /// The buffer may hold more frames than `max_block`; it is rendered in
    /// chunks. Trailing samples that do not form a whole frame are silenced.
    /// Allocation-free (R-RT-01).
    pub fn render_interleaved<T: OutputSample>(&mut self, out: &mut [T], channels: usize) {
        if channels == 0 || self.max_block == 0 {
            fill_silence(out);
            return;
        }
        let total = out.len() / channels;
        let start = self.timing.as_ref().map(|_| std::time::Instant::now());
        let mut done = 0;
        while done < total {
            let n = self.max_block.min(total - done);
            self.render_chunk(n);
            let dst = &mut out[done * channels..(done + n) * channels];
            interleave_stereo(&self.left[..n], &self.right[..n], dst, channels);
            done += n;
        }
        fill_silence(&mut out[total * channels..]);
        if let (Some(start), Some(timing)) = (start, &self.timing) {
            timing.record(total, self.sample_rate, start.elapsed());
        }
    }

    /// Renders `frames` frames and discards them (Null driver). Allocation-free.
    pub fn render_discard(&mut self, frames: usize) {
        let start = self.timing.as_ref().map(|_| std::time::Instant::now());
        if self.max_block == 0 {
            return;
        }
        let mut done = 0;
        while done < frames {
            let n = self.max_block.min(frames - done);
            self.render_chunk(n);
            done += n;
        }
        if let (Some(start), Some(timing)) = (start, &self.timing) {
            timing.record(frames, self.sample_rate, start.elapsed());
        }
    }
}

/// A wait-free exclusive-access slot holding the [`Bridge`].
///
/// The device callback and the Null driver call [`RenderSlot::try_with`];
/// if another party holds the slot (the controller re-preparing the
/// renderer, or a driver that is shutting down) they output silence instead
/// of waiting. Only an atomic flag is used, no lock (R-RT-01). The
/// controller uses [`RenderSlot::with_exclusive`], which spins with
/// `yield_now` on its non-real-time thread.
pub struct RenderSlot {
    busy: AtomicBool,
    bridge: UnsafeCell<Bridge>,
}

// SAFETY: the `Bridge` inside is only accessed through `try_with`, which
// grants a `&mut Bridge` solely to the thread that won the `busy` flag
// (compare-exchange false→true with Acquire) and releases it with a Release
// store when done. So at most one thread accesses it at a time, and the
// Acquire/Release pair orders those accesses. `Bridge` is `Send` (it holds a
// `Box<dyn AudioRenderer>` which is `Send`), so moving access across threads
// is sound.
unsafe impl Sync for RenderSlot {}

/// Releases the slot even if the closure panics.
struct Release<'a>(&'a AtomicBool);
impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl RenderSlot {
    /// Creates a slot around an unprepared bridge for `renderer`.
    #[must_use]
    pub fn new(renderer: Box<dyn AudioRenderer>) -> Self {
        Self {
            busy: AtomicBool::new(false),
            bridge: UnsafeCell::new(Bridge::new(renderer)),
        }
    }

    /// Runs `f` with exclusive access if the slot is free; returns `None`
    /// without waiting if it is held elsewhere. Wait-free.
    pub fn try_with<R>(&self, f: impl FnOnce(&mut Bridge) -> R) -> Option<R> {
        if self
            .busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            return None;
        }
        let _release = Release(&self.busy);
        // SAFETY: we won the flag above, so no other thread holds a
        // reference to the bridge until `_release` drops (see `impl Sync`).
        let bridge = unsafe { &mut *self.bridge.get() };
        Some(f(bridge))
    }

    /// Runs `f` with exclusive access, yielding until the slot is free.
    /// Non-real-time threads only.
    pub fn with_exclusive<R>(&self, f: impl FnOnce(&mut Bridge) -> R) -> R {
        let mut f = Some(f);
        loop {
            if let Some(r) = self.try_with(|b| (f.take().expect("called once"))(b)) {
                return r;
            }
            std::thread::yield_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a frame counter so chunking is observable.
    struct Ramp {
        n: f32,
        prepared: Option<(u32, usize)>,
    }
    impl AudioRenderer for Ramp {
        fn prepare(&mut self, sample_rate: u32, max_block: usize) {
            self.prepared = Some((sample_rate, max_block));
        }
        fn process(&mut self, out: &mut [&mut [f32]], frames: usize) {
            assert!(frames <= self.prepared.unwrap().1);
            for i in 0..frames {
                out[0][i] = self.n;
                out[1][i] = -self.n;
                self.n += 1.0;
            }
        }
    }

    #[test]
    fn unprepared_bridge_outputs_silence() {
        let mut b = Bridge::new(Box::new(Ramp {
            n: 1.0,
            prepared: None,
        }));
        let mut out = [5i16; 4];
        b.render_interleaved(&mut out, 2);
        assert_eq!(out, [0; 4]);
    }

    #[test]
    fn renders_in_chunks_larger_than_max_block() {
        let mut b = Bridge::new(Box::new(Ramp {
            n: 0.0,
            prepared: None,
        }));
        b.prepare(48_000, 2);
        let mut out = [9.0f32; 11]; // 5 stereo frames + 1 stray sample
        b.render_interleaved(&mut out, 2);
        assert_eq!(
            out,
            [0.0, -0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0, 4.0, -4.0, 0.0]
        );
    }

    #[test]
    fn slot_is_exclusive() {
        let slot = RenderSlot::new(Box::new(Ramp {
            n: 0.0,
            prepared: None,
        }));
        let inner = slot.try_with(|_| slot.try_with(|_| ()).is_none());
        assert_eq!(inner, Some(true));
        assert!(slot.try_with(|_| ()).is_some());
        slot.with_exclusive(|b| b.prepare(44_100, 64));
        assert_eq!(slot.try_with(|b| b.sample_rate()), Some(44_100));
    }

    #[test]
    fn slot_released_after_panic() {
        let slot = RenderSlot::new(Box::new(Ramp {
            n: 0.0,
            prepared: None,
        }));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            slot.try_with(|_| panic!("boom"));
        }));
        assert!(r.is_err());
        assert!(slot.try_with(|_| ()).is_some());
    }
}
