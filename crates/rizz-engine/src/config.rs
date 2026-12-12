//! Engine configuration (SPEC §3.5).

/// Fixed engine settings shared by the plan compiler and the engine.
///
/// A plan is only installed by an engine with the same `sample_rate`; a plan
/// compiled with a different `max_block` is accepted but device instances are
/// only carried over between plans with equal `sample_rate` and `max_block`
/// (R-RT-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineConfig {
    /// Engine sample rate in Hz.
    pub sample_rate: u32,
    /// Largest number of frames processed in one internal pass. Larger
    /// `process_block` calls are split into passes of at most this size.
    pub max_block: usize,
    /// Capacity of the plan queue (UI → audio).
    pub plan_queue_capacity: usize,
    /// Capacity of the retire queue (audio → collector).
    pub retire_queue_capacity: usize,
    /// Capacity of the transport command queue.
    pub command_queue_capacity: usize,
    /// Capacity of the meter queue (frames).
    pub meter_queue_capacity: usize,
    /// Capacity of the scope queue (samples).
    pub scope_queue_capacity: usize,
}

impl EngineConfig {
    // 3 Hz is the first integer rate with room for the filter's 1 Hz floor
    // below 0.49 * sr. Bound all user-sized scratch, meter and ring lengths
    // before passing them to allocators or narrowing to plugin frame counts.
    pub(crate) const MAX_CAPACITY: usize = 1 << 20;
    pub(crate) const LIMITS: &str =
        "choose a rate of 3..=768000 Hz and block and queue sizes of 1..=1048576";

    /// A configuration with the given rate and maximum block and default
    /// queue capacities.
    #[must_use]
    pub const fn new(sample_rate: u32, max_block: usize) -> Self {
        Self {
            sample_rate,
            max_block,
            plan_queue_capacity: 16,
            retire_queue_capacity: 64,
            command_queue_capacity: 256,
            meter_queue_capacity: 4096,
            scope_queue_capacity: 1 << 16,
        }
    }

    /// Rates of 3..=768000 Hz and block/queue sizes of 1..=1048576 are supported.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        const fn valid_size(n: usize) -> bool {
            n > 0 && n <= EngineConfig::MAX_CAPACITY
        }
        self.sample_rate >= 3
            && self.sample_rate <= 768_000
            && valid_size(self.max_block)
            && valid_size(self.plan_queue_capacity)
            && valid_size(self.retire_queue_capacity)
            && valid_size(self.command_queue_capacity)
            && valid_size(self.meter_queue_capacity)
            && valid_size(self.scope_queue_capacity)
    }
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self::new(48_000, 1024)
    }
}
