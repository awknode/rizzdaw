//! In-house real-time allocation guard (R-RT-01; integrator decision, see
//! `docs/environment.md`).
//!
//! Reusable by any crate's **test binaries**:
//!
//! ```rust,standalone_crate
//! use rizz_engine::{Engine, EngineConfig, alloc_guard};
//!
//! #[global_allocator]
//! static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;
//!
//! fn main() {
//!     assert!(alloc_guard::is_installed());
//!     let mut parts = Engine::create(EngineConfig::default()).unwrap();
//!     let mut mono = [1.0; 64];
//!     let frames = mono.len();
//!     alloc_guard::assert_no_alloc(|| parts.engine.process_block(&mut [&mut mono], frames));
//!     assert_eq!(mono, [0.0; 64]); // No plan installed: the engine writes silence.
//! }
//! ```
//!
//! The allocator wraps [`std::alloc::System`] and counts `alloc`, `realloc`
//! and `dealloc` calls made on the current thread while a guard is active.
//! Guards on different threads do not interfere.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

#[inline]
fn note() {
    let _ = ACTIVE.try_with(|a| {
        if a.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

/// Counting global allocator; install it with `#[global_allocator]` in a
/// test binary.
#[derive(Debug, Clone, Copy, Default)]
pub struct CountingAllocator;

// SAFETY: every method forwards to `System` with the caller's arguments
// unchanged; counting touches only const-initialised thread-locals and never
// allocates.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note();
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        // SAFETY: same contract as the caller's.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// Runs `f` and returns its result plus the number of allocator calls it
/// made on this thread. Nested calls are supported.
pub fn count_allocations<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let was_active = ACTIVE.with(|a| a.replace(true));
    let before = COUNT.with(Cell::get);
    let r = f();
    let after = COUNT.with(Cell::get);
    ACTIVE.with(|a| a.set(was_active));
    (r, after - before)
}

/// Runs `f`; panics if it allocated, reallocated or deallocated.
///
/// # Panics
/// If `f` made any allocator call on this thread.
pub fn assert_no_alloc<R>(f: impl FnOnce() -> R) -> R {
    let (r, n) = count_allocations(f);
    assert!(
        n == 0,
        "real-time violation: {n} allocator call(s) inside guarded section"
    );
    r
}

/// Whether [`CountingAllocator`] is the global allocator of this binary
/// (a guarded `Box::new` is counted). Call at the start of guard tests so a
/// missing `#[global_allocator]` cannot make them pass vacuously.
#[must_use]
pub fn is_installed() -> bool {
    let ((), n) = count_allocations(|| {
        let b = std::hint::black_box(Box::new(1u64));
        drop(b);
    });
    n >= 2
}
