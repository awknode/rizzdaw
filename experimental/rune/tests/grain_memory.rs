//! The voice owns its crop. Count live requested bytes on the test thread
//! independently of test-runner traffic; leave RT call tracking to the
//! engine's guard. This allocator is confined to this integration binary.
#![cfg(feature = "manifold-experimental")]

use rizz_engine::alloc_guard::{self, CountingAllocator};
use rizzdaw_rune::controller::manifold::grain_voice::GrainVoice;
use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;

thread_local! {
    static BYTES: Cell<isize> = const { Cell::new(0) };
}

struct Meter;

#[global_allocator]
static ALLOC: Meter = Meter;

// SAFETY: the same allocator receives each unchanged layout and pointer.
// Only update const-initialized TLS; never allocate or panic in the hook.
// GlobalAlloc's default zeroed/realloc paths use these same two methods.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded directly under the caller's allocation contract.
        let ptr = unsafe { CountingAllocator.alloc(layout) };
        if !ptr.is_null() {
            let _ = BYTES.try_with(|b| b.set(b.get().wrapping_add(layout.size() as isize)));
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = BYTES.try_with(|b| b.set(b.get().wrapping_sub(layout.size() as isize)));
        // SAFETY: the pointer was obtained from the same forwarding allocator.
        unsafe { CountingAllocator.dealloc(ptr, layout) };
    }
}

fn live() -> isize {
    BYTES.with(Cell::get)
}

fn lifecycle(frames: usize) -> isize {
    let mut left = vec![0.; 8192];
    let mut right = left.clone();
    let baseline = live();
    let mut voice =
        Box::new(GrainVoice::prepare([0.125, -0.0625].repeat(frames), 48_000, 48_000).unwrap());
    let prepared = live();
    alloc_guard::assert_no_alloc(|| {
        for block in [512, 8192] {
            voice.note_on(60, 0.8);
            for i in 0..16 {
                match i {
                    2 => voice.note_on(64, 0.7),
                    4 => assert!(voice.set_parameter(1, 35.)),
                    6 => voice.note_off(64),
                    12 => voice.note_off(60),
                    _ => (),
                }
                voice.render(&mut left[..block], &mut right[..block]);
                if i == 10 {
                    assert!(left[..block].iter().any(|&x| x > 0.));
                    assert!(right[..block].iter().any(|&x| x < 0.));
                }
            }
            voice.panic();
            voice.render(&mut left, &mut right);
            assert!(left.iter().chain(&right).all(|&x| x == 0.));
        }
    });
    assert_eq!(live(), prepared);
    drop(voice);
    assert_eq!(
        live(),
        baseline,
        "voice or input storage retained after drop"
    );
    prepared - baseline
}

#[test]
fn grain_memory_follows_one_owned_crop_and_returns_to_baseline() {
    assert!(alloc_guard::is_installed());
    // Compare at a fixed output rate so the pinned pack's fixed scratch
    // storage cancels. Retaining a second complete source would fail this.
    let small = lifecycle(4096);
    let large = lifecycle(1_440_000);
    let crop_bytes = 1_440_000 * 2 * size_of::<f32>() as isize;
    assert!(large >= crop_bytes, "missing owned PCM: {large} bytes");
    assert!(
        large - small <= crop_bytes,
        "unexpected crop growth: {small} → {large}"
    );
    assert_eq!(lifecycle(4096), small);
    println!("grain live heap (boxed, 48 kHz): 4096 frames {small} B; 1440000 frames {large} B");
}
