//! Compare a real hand-over at the keyed insert with three independent
//! continuous renders. All switches occur on the insert clock. Two more
//! limiters delay what we hear by 256 frames after either switch.
use super::*;

const KEY: usize = CUT - 300;
const DISABLE: usize = 96;
const RESUME: usize = 193;

fn bypassed(score: &Fixture) -> Fixture {
    let mut tracks = score.doc.tracks().to_vec();
    let owner = tracks[0].as_ref().clone();
    let mut chain = owner.devices().to_vec();
    chain[1] = Arc::new(chain[1].as_ref().clone().with_enabled(false));
    tracks[0] = Arc::new(owner.with_devices(chain));
    Fixture {
        doc: score.doc.clone().with_tracks(tracks),
        pcm: score.pcm.clone(),
    }
}

// Replace only the source, not the detector: suppress the initial burst so
// the first sample after re-enable sees a truly cold key envelope.
fn cold_key(late: bool) -> Fixture {
    let mut f = insert_key(false, Tap::PreFader, late);
    let mut left = vec![0.; 48_000];
    let mut right = left.clone();
    left[KEY + RESUME..CUT].fill(0.25);
    right[24_000..24_000 + CUT].fill(0.125);
    f.pcm = Arc::new(VecMediaBuffer::new(vec![left, right]));
    f
}

fn exchange(old: &mut Drain<'_>, next: &mut Drain<'_>) {
    alloc_guard::assert_no_alloc(|| {
        render::hand_over(old.plan, &mut old.graph.rt, next.plan, &mut next.graph.rt);
        next.graph.cursor = old.graph.cursor;
    });
}

fn append(drain: &mut Drain<'_>, end: usize, out: &mut [Vec<f32>; 2], sizes: &[usize]) {
    let mut at = drain.graph.cursor as usize;
    for &size in sizes.iter().cycle() {
        if at == end {
            break;
        }
        let count = size.min(end - at);
        assert_eq!(alloc_guard::assert_no_alloc(|| drain.block(count)), count);
        let bus = &drain.graph.rt.master;
        out[0][at..at + count].copy_from_slice(&bus.l[..count]);
        out[1][at..at + count].copy_from_slice(&bus.r[..count]);
        at += count;
    }
}

#[test]
fn tailcut_bypass_keeps_waiting_audio_and_cold_starts_detector() {
    assert!(alloc_guard::is_installed());
    for (late, arrival) in [(false, 128usize), (true, 256)] {
        let score = insert_key(true, Tap::PreFader, late);
        let off = bypassed(&score);
        let on = score.plan(BLOCK);
        let bypass = off.plan(BLOCK);
        let resumed = score.plan(BLOCK);
        let latency = arrival + 256;
        for plan in [&on, &bypass, &resumed] {
            assert!(plan.report().is_clean(), "{:?}", plan.report());
            assert_eq!(plan.output_latency(), latency);
        }
        let frames = CUT + latency + TAIL;
        let mut expected = insert_key(false, Tap::PreFader, late)
            .oracle(BLOCK)
            .render(frames);
        let dry = insert_key(false, Tap::PostFader, late)
            .oracle(BLOCK)
            .render(frames);
        let cold = cold_key(late).oracle(BLOCK).render(frames);
        let first = KEY + latency;
        let a = first + DISABLE;
        let b = first + RESUME;
        assert!(expected.1[a - 1] < dry.1[a - 1] * 0.6);
        assert!(dry.1[a..b].iter().all(|&v| v > 0.01));
        assert!(cold.1[b] > expected.1[b] * 2. && cold.1[b] < dry.1[b]);
        assert!(cold.1[first + 299] < dry.1[first + 299] * 0.6);
        expected.1[a..b].copy_from_slice(&dry.1[a..b]);
        expected.1[b..].copy_from_slice(&cold.1[b..]);
        assert!(expected.0.iter().all(|&v| v == 0.));

        // The last 107 key samples are already in flight at the second
        // swap. The earlier source must not be read again past CUT.
        for sizes in [&[BLOCK][..], &[1, 127, 3, 193, 41][..]] {
            let mut pre = Drain::new(&score, &on, CUT as i64, TAIL).unwrap();
            let mut mid = Drain::new(&off, &bypass, CUT as i64, TAIL).unwrap();
            let mut post = Drain::new(&score, &resumed, CUT as i64, TAIL).unwrap();
            let mut out = [vec![0.; frames], vec![0.; frames]];
            append(&mut pre, KEY + arrival + DISABLE, &mut out, sizes);
            exchange(&mut pre, &mut mid);
            append(&mut mid, KEY + arrival + RESUME, &mut out, sizes);
            exchange(&mut mid, &mut post);
            append(&mut post, frames, &mut out, sizes);
            exact(&out[0], &out[1], &expected);
        }
    }
}
