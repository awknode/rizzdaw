//! Allocation guard for this test binary (R-RT-01): installs the in-house
//! counting allocator from `rizz_engine::alloc_guard`.

#[allow(unused_imports)]
pub use rizz_engine::alloc_guard::{assert_no_alloc, count_allocations, is_installed};

#[global_allocator]
static ALLOC: rizz_engine::alloc_guard::CountingAllocator =
    rizz_engine::alloc_guard::CountingAllocator;
