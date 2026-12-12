//! In-house real-time allocation guard (R-RT-01; integrator decision in the
//! builder preamble). A counting `#[global_allocator]` wraps
//! `std::alloc::System`. While a thread-local "guard active" flag is set,
//! `alloc`, `realloc`, and `dealloc` calls on that thread are counted.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

fn record() {
    // `try_with` so allocation during thread teardown never panics.
    let _ = ACTIVE.try_with(|a| {
        if a.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

/// Counting wrapper around the system allocator.
pub struct CountingAlloc;

// SAFETY: every method forwards to `System` with the caller's arguments
// unchanged, so `System`'s guarantees carry over. The bookkeeping touches
// only const-initialised thread-locals that have no destructor, and it never
// allocates.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record();
        // SAFETY: forwarded from the caller's contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record();
        // SAFETY: forwarded from the caller's contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record();
        // SAFETY: forwarded from the caller's contract.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record();
        // SAFETY: forwarded from the caller's contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

/// Runs `f` and panics if it allocated, reallocated, or deallocated on
/// this thread.
#[allow(dead_code)]
pub fn assert_no_alloc<R>(f: impl FnOnce() -> R) -> R {
    let before = COUNT.with(Cell::get);
    let was = ACTIVE.with(|a| a.replace(true));
    let r = f();
    ACTIVE.with(|a| a.set(was));
    let after = COUNT.with(Cell::get);
    assert_eq!(
        after,
        before,
        "allocator called {} time(s) inside guard",
        after - before
    );
    r
}
