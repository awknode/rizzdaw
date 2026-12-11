//! In-house real-time allocation guard (R-RT-01; integrator decision: no
//! `assert_no_alloc`).
//!
//! A `#[global_allocator]` wrapper around `System` counts `alloc`, `realloc`,
//! and `dealloc` calls made on the current thread while the guard is active.
//! It covers host-side code only: the plugin DLL has its own allocator, and
//! the plugin's behaviour is outside our control (R-PLUG-02).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// Counting allocator; install with `#[global_allocator]` in each test crate.
pub struct CountingAlloc;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

fn note() {
    // `try_with`: never panic inside the allocator (e.g. during TLS teardown).
    let _ = ACTIVE.try_with(|a| {
        if a.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

// SAFETY: every call is forwarded unchanged to `System`; the counters are
// plain thread-local `Cell`s with const initialisers (no allocation).
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: forwarded with the caller's guarantees.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: forwarded with the caller's guarantees.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note();
        // SAFETY: forwarded with the caller's guarantees.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        // SAFETY: forwarded with the caller's guarantees.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// Runs `f` and panics if it allocated, reallocated, or freed memory on this
/// thread (host side).
pub fn assert_no_alloc<R>(f: impl FnOnce() -> R) -> R {
    let before = COUNT.with(Cell::get);
    ACTIVE.with(|a| a.set(true));
    let r = f();
    ACTIVE.with(|a| a.set(false));
    let after = COUNT.with(Cell::get);
    assert_eq!(
        after - before,
        0,
        "{} heap operation(s) inside an allocation-guarded section",
        after - before
    );
    r
}

/// Number of guarded heap operations so far on this thread (self-test).
pub fn guarded_count() -> u64 {
    COUNT.with(Cell::get)
}

/// Runs `f` with the guard active and returns how many heap operations it did.
pub fn count_allocs(f: impl FnOnce()) -> u64 {
    let before = COUNT.with(Cell::get);
    ACTIVE.with(|a| a.set(true));
    f();
    ACTIVE.with(|a| a.set(false));
    COUNT.with(Cell::get) - before
}
