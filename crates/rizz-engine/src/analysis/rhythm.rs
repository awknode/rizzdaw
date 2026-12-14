//! Offline events use real source audio outside the measured interval.

#[derive(Debug, serde::Serialize)]
pub struct Onset {
    pub at_sample: u64,
    pub snare: bool,
}
