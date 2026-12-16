//! Linked only into the private test export. A process measures one case.
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

pub const NORMAL: usize = 0;
pub const FALLBACK: usize = 1;
pub const DENIED: usize = 2;
static CASE: AtomicUsize = AtomicUsize::new(NORMAL);
static PROMOTIONS: AtomicUsize = AtomicUsize::new(0);
static FALLBACKS: AtomicUsize = AtomicUsize::new(0);

pub fn select(case: usize) {
    CASE.store(case, SeqCst);
}

pub fn attempts() -> (usize, usize) {
    (PROMOTIONS.load(SeqCst), FALLBACKS.load(SeqCst))
}

pub(crate) fn mmcss<T, E: std::fmt::Display>(
    call: impl FnOnce() -> Result<T, E>,
) -> Result<T, String> {
    PROMOTIONS.fetch_add(1, SeqCst);
    if CASE.load(SeqCst) == NORMAL {
        call().map_err(|error| error.to_string())
    } else {
        Err("injected MMCSS denial".into())
    }
}

pub(crate) fn fallback<E: std::fmt::Display>(
    call: impl FnOnce() -> Result<(), E>,
) -> Result<(), String> {
    FALLBACKS.fetch_add(1, SeqCst);
    if CASE.load(SeqCst) == DENIED {
        Err("injected fallback denial".into())
    } else {
        call().map_err(|error| error.to_string())
    }
}
