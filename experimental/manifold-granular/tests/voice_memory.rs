use rizz_manifold_granular::{GranularEvent, PrepareConfig, PreparedGranular, TimedEvent};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static DEALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);

struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn counters() -> (usize, usize, usize) {
    (
        ALLOCATIONS.load(Ordering::Relaxed),
        DEALLOCATIONS.load(Ordering::Relaxed),
        LIVE_BYTES.load(Ordering::Relaxed),
    )
}

fn prepare_voices(count: usize, max_frames: usize) -> Vec<PreparedGranular> {
    let first =
        PreparedGranular::prepare(PrepareConfig::new(48_000.0, max_frames)).expect("valid prepare");
    let mut voices = Vec::with_capacity(count);
    voices.push(first);
    for _ in 1..count {
        voices.push(
            voices[0]
                .prepare_independent_shared_voice()
                .expect("shared voice prepare"),
        );
    }
    voices
}

#[test]
fn shared_voice_prepare_memory_and_process_are_bounded() {
    for max_frames in [512usize, 8192] {
        for voice_count in [1usize, 4, 8] {
            let before_prepare = counters();
            let mut voices = prepare_voices(voice_count, max_frames);
            let after_prepare = counters();
            let first_memory = voices[0].memory_report();
            let logical_input_bytes = first_memory.input_silence_bytes * voice_count;
            let logical_resident_bytes = first_memory.source_bytes + logical_input_bytes;
            let actual_live_bytes = after_prepare.2 - before_prepare.2;
            assert_eq!(first_memory.ring_bytes, 0);
            assert_eq!(first_memory.stamp_bytes, 0);
            assert!(
                actual_live_bytes >= logical_resident_bytes,
                "allocator live bytes {actual_live_bytes} below logical estimate {logical_resident_bytes}"
            );

            let mut outputs: Vec<(Vec<f32>, Vec<f32>)> = (0..voice_count)
                .map(|_| (vec![0.0; max_frames], vec![0.0; max_frames]))
                .collect();
            let note_events: Vec<Vec<TimedEvent>> = (0..voice_count)
                .map(|index| {
                    vec![TimedEvent::new(
                        0,
                        GranularEvent::NoteOn {
                            occurrence_id: index as u64 + 1,
                            pitch_midi: 60.0 + index as f32 * 2.0,
                            velocity: 0.8,
                        },
                    )]
                })
                .collect();
            let before_process = counters();
            for block in 0..16 {
                for (voice_index, (voice, (left, right))) in
                    voices.iter_mut().zip(outputs.iter_mut()).enumerate()
                {
                    let block_events: &[TimedEvent] = if block == 0 {
                        &note_events[voice_index]
                    } else {
                        &[]
                    };
                    voice
                        .process_planar(block_events, [left, right])
                        .expect("valid render");
                }
            }
            let after_process = counters();
            assert_eq!(
                before_process, after_process,
                "process allocator counters changed for {voice_count} voices"
            );
            println!(
                "shared_voice_memory max_frames={max_frames} voices={voice_count} prepare_allocations={} prepare_deallocations={} prepare_live_bytes={actual_live_bytes} voice_struct_bytes={} logical_source_once_bytes={} logical_input_bytes={logical_input_bytes} logical_resident_bytes={logical_resident_bytes} process_allocations={} process_deallocations={} process_live_delta={}",
                after_prepare.0 - before_prepare.0,
                after_prepare.1 - before_prepare.1,
                std::mem::size_of::<PreparedGranular>(),
                first_memory.source_bytes,
                after_process.0 - before_process.0,
                after_process.1 - before_process.1,
                after_process.2 as isize - before_process.2 as isize,
            );
            drop(voices);
        }
    }
}
