use rizz_manifold_instrument::{InstrumentEvent, PrepareConfig, PreparedInstrument, TimedEvent};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static DEALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);

struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn counters() -> (usize, usize, usize) {
    (
        ALLOCATIONS.load(Ordering::Relaxed),
        DEALLOCATIONS.load(Ordering::Relaxed),
        ALLOCATED_BYTES.load(Ordering::Relaxed),
    )
}

#[test]
fn process_planar_is_heap_neutral_after_prepare() {
    let mut instrument =
        PreparedInstrument::prepare(PrepareConfig::new(48_000.0, 512)).expect("valid prepare");
    let events = [
        TimedEvent::new(
            0,
            InstrumentEvent::NoteOn {
                occurrence_id: 1,
                pitch_midi: 57.0,
                velocity: 0.8,
            },
        ),
        TimedEvent::new(
            32,
            InstrumentEvent::NoteOn {
                occurrence_id: 2,
                pitch_midi: 64.0,
                velocity: 0.7,
            },
        ),
        TimedEvent::new(
            128,
            InstrumentEvent::SetControl {
                key: "brightness",
                value: 0.9,
            },
        ),
        TimedEvent::new(256, InstrumentEvent::NoteOff { occurrence_id: 1 }),
        TimedEvent::new(384, InstrumentEvent::NoteOff { occurrence_id: 2 }),
    ];
    let mut left = vec![0.0f32; 512];
    let mut right = vec![0.0f32; 512];
    let before = counters();
    for block in 0..16 {
        let block_events = if block == 0 { &events[..] } else { &[][..] };
        instrument
            .process_planar(block_events, [&mut left, &mut right])
            .expect("valid render");
    }
    let after = counters();
    assert_eq!(
        before, after,
        "process_planar allocator counters changed: before={before:?} after={after:?}"
    );
    println!(
        "rt_heap_neutral allocations={} deallocations={} allocated_bytes={} blocks=16",
        after.0 - before.0,
        after.1 - before.1,
        after.2 - before.2
    );
}
