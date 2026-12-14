use std::sync::Arc;

pub const CYCLE: usize = 2048;
pub const MAX_FRAMES: usize = 256;

pub trait TableBank: Send + Sync + Sized {
    /// Worker only. Reject empty, oversized or non-finite input.
    fn build(frames: &[[f32; CYCLE]]) -> Option<Arc<Self>>;
    fn sample(&self, phase: f64, pos: f32, cycles_per_sample: f64) -> f32;
}

pub struct Tables;
impl TableBank for Tables {
    fn build(_: &[[f32; CYCLE]]) -> Option<Arc<Self>> {
        None
    }
    fn sample(&self, _: f64, _: f32, _: f64) -> f32 {
        0.
    }
}
