use std::sync::atomic::{AtomicU64, Ordering};

static SUPPRESSED: AtomicU64 = AtomicU64::new(0);

/// Process-wide count of WASAPI discontinuities classified as startup
/// transients. Includes initial packets, restarts and input monitoring.
pub fn wasapi_suppressed_capture_flags() -> u64 {
    SUPPRESSED.load(Ordering::Relaxed)
}

/// A timestamped forward jump is evidence of loss even during startup.
/// A first-packet flag alone is not evidence of missing frames.
pub(crate) fn report_discontinuity(
    delivered: u64,
    rate: u32,
    expected: Option<u64>,
    position: Option<u64>,
) -> bool {
    if delivered >= u64::from(rate) / 10 || expected.zip(position).is_some_and(|(end, at)| at > end)
    {
        return true;
    }
    SUPPRESSED.fetch_add(1, Ordering::Relaxed);
    false
}

#[test]
fn early_loss_and_transient_are_distinct() {
    let before = wasapi_suppressed_capture_flags();
    assert!(!report_discontinuity(0, 48000, None, Some(0)));
    assert!(!report_discontinuity(480, 48000, Some(480), Some(480)));
    assert!(report_discontinuity(480, 48000, Some(480), Some(481)));
    assert!(!report_discontinuity(4409, 44100, Some(4409), None));
    assert!(report_discontinuity(4410, 44100, None, Some(0)));
    assert_eq!(wasapi_suppressed_capture_flags() - before, 3);
}
