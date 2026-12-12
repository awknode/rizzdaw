//! In-house real-time allocation guard (R-RT-01; integrator decision in the
//! builder preamble). A `#[global_allocator]` wrapper around `System` that
//! counts `alloc`, `realloc`, and `dealloc` calls made on the current thread
//! while the guard is active.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

/// Counting allocator; install with `#[global_allocator]`.
pub struct GuardAlloc;

fn note() {
    // `try_with`: thread-locals may be gone during thread teardown.
    let _ = ACTIVE.try_with(|a| {
        if a.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

// SAFETY: every method forwards to `System` unchanged; the counting only
// touches const-initialised thread-locals and never allocates.
unsafe impl GlobalAlloc for GuardAlloc {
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

/// Runs `f` and panics if it allocated, reallocated, or deallocated on this thread.
pub fn assert_no_alloc<R>(f: impl FnOnce() -> R) -> R {
    let before = COUNT.with(Cell::get);
    ACTIVE.with(|a| a.set(true));
    let r = f();
    ACTIVE.with(|a| a.set(false));
    let n = COUNT.with(Cell::get) - before;
    assert!(n == 0, "{n} heap operation(s) inside the allocation guard");
    r
}
