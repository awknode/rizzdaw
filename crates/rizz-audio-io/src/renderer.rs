//! The renderer seam between device I/O and the engine (SPEC §3.5).

/// Number of planar channels the engine renders (stereo master bus).
pub const ENGINE_CHANNELS: usize = 2;

/// Something that fills planar output buffers: implemented by the engine
/// (T-13) in Wave 2 by forwarding to `Engine::process_block` (§3.5).
///
/// # Real-time contract (R-RT-01)
/// [`AudioRenderer::process`] is called on the audio thread (or the Null
/// driver's timer thread) and must not allocate, lock, block, or log.
/// [`AudioRenderer::prepare`] is called from a non-real-time thread while no
/// `process` call can run, and may allocate.
pub trait AudioRenderer: Send + 'static {
    /// The bridge is about to switch drivers, including device↔Null or
    /// reconnects at the same format. Called exclusively, off the callback,
    /// before any new driver can consume commands from the previous one.
    fn driver_changed(&mut self) {}

    /// Prepares for blocks of at most `max_block` frames at `sample_rate` Hz.
    /// Called before the first `process` call and whenever the stream format
    /// changes (R-IO-03).
    fn prepare(&mut self, sample_rate: u32, max_block: usize);

    /// Renders `frames` frames into `out`, which holds [`ENGINE_CHANNELS`]
    /// planar slices of exactly `frames` samples each, pre-zeroed.
    fn process(&mut self, out: &mut [&mut [f32]], frames: usize);
}
