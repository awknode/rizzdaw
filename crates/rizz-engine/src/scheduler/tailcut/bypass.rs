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

// Keep the same program across all four controls. A constant chord cannot
// expose a frozen 128-frame program delay during the 97 bypassed frames.
fn marked(following: bool, tap: Tap, late: bool, attack: usize) -> Fixture {
    let mut f = insert_key(following, tap, late);
    let mut left = vec![0.; 48_000];
    let mut right = left.clone();
    left[KEY + attack..CUT].fill(0.25);
    for (i, value) in right[24_000..24_000 + CUT].iter_mut().enumerate() {
        *value = 0.125 + ((i * 43) % 251) as f32 / 4096.;
    }
    if following {
        left[CUT..CUT + 1200].fill(-0.25);
        right[24_000 + CUT..24_000 + CUT + 1200].fill(-0.125);
    }
    f.pcm = Arc::new(VecMediaBuffer::new(vec![left, right]));
    f
}

pub(super) fn exchange(old: &mut Drain<'_>, next: &mut Drain<'_>) {
    alloc_guard::assert_no_alloc(|| {
        render::hand_over(old.plan, &mut old.graph.rt, next.plan, &mut next.graph.rt);
        next.graph.cursor = old.graph.cursor;
    });
}

// Two separate echo programs, one per plane. The same key reaches the
// right compressor after one limiter, the left one after three. A late
// key queues the right program and buffers the left detector concurrently.
fn fan(following: bool, late: bool, key_start: usize) -> Fixture {
    let mut score = insert_key(following, Tap::PreFader, late);
    let mut tracks = score.doc.tracks().to_vec();
    let extra = insert_key(false, Tap::PreFader, false);
    let group = &extra.doc.tracks()[0];
    let mut route = Patch::read(group).unwrap();
    route.device_keys[0].source = tracks[3].id();
    let mut chain = group.devices().to_vec();
    for _ in 0..2 {
        chain.insert(0, super::super::super::device(BuiltinKind::Limiter));
    }
    let media = tracks[2].clips()[0].media();
    // All three source windows share one file. The continuous references
    // render beyond 12,000 frames: stop each clip at 10,000 frames, after
    // the last deliberate following sample but before the next window.
    let window = |offset| {
        Arc::new(
            Clip::new(ClipId::new(), media, Ticks(0), Ticks(400))
                .unwrap()
                .with_source_offset(Samples(offset))
                .unwrap(),
        )
    };
    for (index, offset) in [(3, 0), (2, 24_000)] {
        tracks[index] = Arc::new(
            tracks[index]
                .as_ref()
                .clone()
                .with_clips(vec![window(offset)]),
        );
    }
    tracks.push(Arc::new(route.apply(group).unwrap().with_devices(chain)));
    tracks.push(Arc::new(
        extra.doc.tracks()[2]
            .as_ref()
            .clone()
            .with_clips(vec![window(12_000)]),
    ));
    score.doc = score.doc.with_tracks(tracks);
    let mut left = vec![0.; 48_000];
    let mut right = left.clone();
    left[key_start..CUT].fill(0.25);
    for i in 0..CUT {
        left[12_000 + i] = -0.125 - ((i * 61) % 239) as f32 / 4096.;
        right[24_000 + i] = 0.125 + ((i * 43) % 251) as f32 / 4096.;
    }
    if following {
        left[CUT..CUT + 1200].fill(-0.25);
        left[12_000 + CUT..12_000 + CUT + 1200].fill(0.375);
        right[24_000 + CUT..24_000 + CUT + 1200].fill(-0.375);
    }
    score.pcm = Arc::new(VecMediaBuffer::new(vec![left, right]));
    score
}

fn change_tap(score: &Fixture, group: usize) -> Fixture {
    let mut tracks = score.doc.tracks().to_vec();
    let mut route = Patch::read(&tracks[group]).unwrap();
    route.device_keys[0].tap = Tap::PostFader;
    tracks[group] = Arc::new(route.apply(&tracks[group]).unwrap());
    Fixture {
        doc: score.doc.clone().with_tracks(tracks),
        pcm: score.pcm.clone(),
    }
}

#[test]
fn tailcut_key_fan_replaces_only_one_of_two_independently_delayed_detectors() {
    assert!(alloc_guard::is_installed());
    let latency = 640;
    let frames = CUT + latency + TAIL;
    for late in [false, true] {
        let reference = fan(false, late, KEY);
        let hot = reference.oracle(BLOCK).render(frames);
        let score = fan(true, late, KEY);
        let before = score.plan(BLOCK);
        assert!(before.report().is_clean(), "{:?}", before.report());
        assert_eq!(before.output_latency(), latency);
        for (group, arrival) in [(4, 384), (0, if late { 256 } else { 128 })] {
            let flat = change_tap(&reference, group).oracle(BLOCK).render(frames);
            let switched = change_tap(&score, group);
            assert!(Drain::new(&switched, &before, CUT as i64, TAIL).is_none());
            let after = switched.plan(BLOCK);
            assert!(after.report().is_clean(), "{:?}", after.report());
            assert_eq!(after.output_latency(), latency);
            if group == 4 {
                assert_eq!(hot.1, flat.1);
            } else {
                assert_eq!(hot.0, flat.0);
            }
            for swap in [KEY + 384 + 64, KEY + 384 + 191] {
                let heard = swap + latency - arrival;
                let mut expected = hot.clone();
                let (wet, dry) = if group == 4 {
                    (&mut expected.0, &flat.0)
                } else {
                    (&mut expected.1, &flat.1)
                };
                assert!(dry[heard].abs() > 0.01 && wet[heard].abs() < 0.8 * dry[heard].abs());
                wet[heard..].copy_from_slice(&dry[heard..]);
                let mut a = Drain::new(&score, &before, CUT as i64, TAIL).unwrap();
                let mut b = Drain::new(&switched, &after, CUT as i64, TAIL).unwrap();
                let mut out = [vec![0.; frames], vec![0.; frames]];
                append(&mut a, swap, &mut out, &[1, 193, 127]);
                exchange(&mut a, &mut b);
                append(&mut b, frames, &mut out, &[31, 255, 7]);
                exact(&out[0], &out[1], &expected);
            }
        }
    }
}

#[test]
fn tailcut_key_fan_promotes_only_samples_still_upstream_of_the_new_tap() {
    assert!(alloc_guard::is_installed());
    let frames = CUT + 640 + TAIL;
    for late in [false, true] {
        let running = fan(true, late, KEY);
        let after = running.plan(BLOCK);
        assert!(after.report().is_clean(), "{:?}", after.report());
        assert_eq!(after.output_latency(), 640);
        let key_latency = if late { 256 } else { 0 };
        let reference = fan(false, late, KEY);
        let hot = reference.oracle(BLOCK).render(frames);
        for group in [0, 4] {
            let muted = change_tap(&running, group);
            let before = muted.plan(BLOCK);
            assert!(before.report().is_clean(), "{:?}", before.report());
            assert_eq!(before.output_latency(), 640);
            let flat = change_tap(&reference, group).oracle(BLOCK).render(frames);
            // Once cut, a direct key cannot feed either new detector. A
            // two-limiter key still owns 255, one or zero unobserved frames.
            for swap in [CUT + 1, CUT + 255, CUT + 256] {
                let start = (swap - key_latency).min(CUT);
                let fresh = fan(false, late, start).oracle(BLOCK).render(frames);
                let mut expected = hot.clone();
                let (replace, cold, dry) = if group == 4 {
                    (&mut expected.0, &fresh.0, &flat.0)
                } else {
                    (&mut expected.1, &fresh.1, &flat.1)
                };
                let onset = cold.iter().zip(dry).position(|(a, b)| a != b);
                assert_eq!(onset, (start < CUT).then_some(start + 640));
                assert!(replace[CUT + 639].abs() < dry[CUT + 639].abs() * 0.6);
                replace.copy_from_slice(cold);
                let mut a = Drain::new(&muted, &before, CUT as i64, TAIL).unwrap();
                let mut b = Drain::new(&running, &after, CUT as i64, TAIL).unwrap();
                let mut out = [vec![0.; frames], vec![0.; frames]];
                append(&mut a, swap, &mut out, &[193, 1, 127]);
                exchange(&mut a, &mut b);
                append(&mut b, frames, &mut out, &[1, 127, 255]);
                exact(&out[0], &out[1], &expected);
            }
        }
    }
}

#[test]
fn tailcut_key_fan_exchanges_opposite_taps_in_one_handover() {
    assert!(alloc_guard::is_installed());
    const LATENCY: usize = 640;
    let frames = CUT + LATENCY + TAIL;
    for late in [false, true] {
        let score = fan(true, late, KEY);
        let reference = fan(false, late, KEY);
        let hot = reference.oracle(BLOCK).render(frames);
        let flat = change_tap(&change_tap(&reference, 0), 4)
            .oracle(BLOCK)
            .render(frames);
        // Both detectors have heard the key by CUT+96. The direct right
        // program still has 32 dry frames upstream at that boundary.
        let offsets: &[usize] = if late { &[96, 255, 256] } else { &[96] };
        for (demote, arrival) in [(0, if late { 256 } else { 128 }), (4, 384)] {
            let old = change_tap(&score, 4 - demote);
            let new = change_tap(&score, demote);
            let before = old.plan(BLOCK);
            let after = new.plan(BLOCK);
            for plan in [&before, &after] {
                assert!(plan.report().is_clean(), "{:?}", plan.report());
                assert_eq!(plan.output_latency(), LATENCY);
            }
            assert!(Drain::new(&new, &before, CUT as i64, TAIL).is_none());
            for &offset in offsets {
                let swap = CUT + offset;
                let heard = swap + LATENCY - arrival;
                let start = if late { swap - 256 } else { CUT };
                // A cold compressor can only receive key samples that have
                // not left the key track yet. Its sibling must stop reacting
                // exactly when the new tap reaches that program's output.
                let mut expected = fan(false, late, start).oracle(BLOCK).render(frames);
                let (changed, prior, dry, fresh, silent_key) = if demote == 4 {
                    (&mut expected.0, &hot.0, &flat.0, &expected.1, &flat.1)
                } else {
                    (&mut expected.1, &hot.1, &flat.1, &expected.0, &flat.0)
                };
                assert_eq!(
                    fresh.iter().zip(silent_key).position(|(a, b)| a != b),
                    (start < CUT).then_some(start + LATENCY)
                );
                assert_ne!(prior[heard - 1], dry[heard - 1]);
                changed[..heard].copy_from_slice(&prior[..heard]);
                changed[heard..].copy_from_slice(&dry[heard..]);
                let mut a = Drain::new(&old, &before, CUT as i64, TAIL).unwrap();
                let mut b = Drain::new(&new, &after, CUT as i64, TAIL).unwrap();
                let mut out = [vec![0.; frames], vec![0.; frames]];
                append(&mut a, swap, &mut out, &[127, 1, 193]);
                exchange(&mut a, &mut b);
                append(&mut b, frames, &mut out, &[1, 31, 255]);
                exact(&out[0], &out[1], &expected);
            }
        }
    }
}

#[test]
fn tailcut_key_fan_return_to_original_tap_cannot_revive_its_old_envelope() {
    assert!(alloc_guard::is_installed());
    let frames = CUT + 640 + TAIL;
    for late in [false, true] {
        let running = fan(true, late, KEY);
        let reference = fan(false, late, KEY);
        let hot = reference.oracle(BLOCK).render(frames);
        let active = running.plan(BLOCK);
        let away = CUT + 96;
        for (group, arrival) in [(0, if late { 256 } else { 128 }), (4, 384)] {
            let muted = change_tap(&running, group);
            let inactive = muted.plan(BLOCK);
            let flat = change_tap(&reference, group).oracle(BLOCK).render(frames);
            // Even one intervening frame invalidates the old detector. The
            // main delay and the untouched plane must survive both changes.
            for back in [away + 1, CUT + 255, CUT + 256] {
                let start = if late { back - 256 } else { CUT };
                let fresh = fan(false, late, start).oracle(BLOCK).render(frames);
                let mut expected = hot.clone();
                let (wet, dry, cold) = if group == 4 {
                    (&mut expected.0, &flat.0, &fresh.0)
                } else {
                    (&mut expected.1, &flat.1, &fresh.1)
                };
                let off = away + 640 - arrival;
                let on = back + 640 - arrival;
                assert_ne!(wet[off], dry[off]);
                assert_ne!(wet[CUT + 639], cold[CUT + 639]);
                assert_eq!(
                    cold.iter().zip(dry).position(|(a, b)| a != b),
                    (start < CUT).then_some(start + 640)
                );
                wet[off..on].copy_from_slice(&dry[off..on]);
                wet[on..].copy_from_slice(&cold[on..]);

                let mut a = Drain::new(&running, &active, CUT as i64, TAIL).unwrap();
                let mut b = Drain::new(&muted, &inactive, CUT as i64, TAIL).unwrap();
                let mut c = Drain::new(&running, &active, CUT as i64, TAIL).unwrap();
                let mut out = [vec![0.; frames], vec![0.; frames]];
                append(&mut a, away, &mut out, &[193, 127]);
                exchange(&mut a, &mut b);
                append(&mut b, back, &mut out, &[1, 61]);
                exchange(&mut b, &mut c);
                append(&mut c, frames, &mut out, &[127, 193, 1]);
                exact(&out[0], &out[1], &expected);
            }
        }
    }
}

pub(super) fn append(drain: &mut Drain<'_>, end: usize, out: &mut [Vec<f32>; 2], sizes: &[usize]) {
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
        let score = marked(true, Tap::PreFader, late, 0);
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
        let mut expected = marked(false, Tap::PreFader, late, 0)
            .oracle(BLOCK)
            .render(frames);
        let dry = marked(false, Tap::PostFader, late, 0)
            .oracle(BLOCK)
            .render(frames);
        let cold = marked(false, Tap::PreFader, late, RESUME)
            .oracle(BLOCK)
            .render(frames);
        let first = KEY + latency;
        let a = first + DISABLE;
        let b = first + RESUME;
        assert!(expected.1[a - 1] < dry.1[a - 1] * 0.6);
        assert!(dry.1[a..b].iter().all(|&v| v > 0.01));
        assert!(dry.1[a..b].iter().zip(&dry.1[b..]).all(|(x, y)| x != y));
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

#[test]
fn tailcut_key_delay_moves_between_source_and_insert_at_fixed_latency() {
    assert!(alloc_guard::is_installed());
    // The program arrives after 128 frames. Moving those 128 frames of key
    // compensation into a new source limiter keeps the insert clock fixed,
    // but neither the source limiter nor the old key FIFO is interchangeable.
    let padded = marked(true, Tap::PreFader, false, 0);
    let mut tracks = padded.doc.tracks().to_vec();
    tracks[3] = Arc::new(
        tracks[3]
            .as_ref()
            .clone()
            .with_devices(vec![super::super::super::device(BuiltinKind::Limiter)]),
    );
    let limited = Fixture {
        doc: padded.doc.clone().with_tracks(tracks),
        pcm: padded.pcm.clone(),
    };
    let latency = 384;
    let frames = CUT + latency + TAIL;
    let control = |start| {
        marked(false, Tap::PreFader, false, start)
            .oracle(BLOCK)
            .render(frames)
    };
    let hot = control(0);
    let dry = control(300);
    for switch in [KEY + 128 + 96, CUT, CUT + 1] {
        let heard = switch + 256;
        let fresh = switch + latency;
        let cold = control((switch - KEY).min(300));
        assert!(hot.1[heard] < dry.1[heard] * 0.6);
        assert_eq!(cold.1[heard..fresh], dry.1[heard..fresh]);
        if switch < CUT {
            assert!(cold.1[fresh] < dry.1[fresh]);
        } else {
            assert_eq!(cold.1, dry.1);
        }
        let mut expected = hot.clone();
        expected.1[heard..].copy_from_slice(&cold.1[heard..]);
        for (from, to) in [(&padded, &limited), (&limited, &padded)] {
            let old = from.plan(BLOCK);
            let next = to.plan(BLOCK);
            for plan in [&old, &next] {
                assert!(plan.report().is_clean(), "{:?}", plan.report());
                assert_eq!(plan.output_latency(), latency);
            }
            for sizes in [&[BLOCK][..], &[193, 1, 127, 3][..]] {
                let mut pre = Drain::new(from, &old, CUT as i64, TAIL).unwrap();
                let mut post = Drain::new(to, &next, CUT as i64, TAIL).unwrap();
                let mut out = [vec![0.; frames], vec![0.; frames]];
                append(&mut pre, switch, &mut out, sizes);
                exchange(&mut pre, &mut post);
                append(&mut post, frames, &mut out, sizes);
                exact(&out[0], &out[1], &expected);
            }
        }
    }
}

fn replace_key(old: &mut Fixture, running: bool, late: bool) -> Fixture {
    let mut tracks = old.doc.tracks().to_vec();
    let media = tracks[3].clips()[0].media();
    let limiter = || super::super::super::device(BuiltinKind::Limiter);
    let source = Track::new(TrackId::new(), "Next key", Rgb::new(1, 2, 3))
        .with_clips(vec![Arc::new(
            Clip::new(ClipId::new(), media, Ticks(0), Ticks(800)).unwrap(),
        )])
        .with_volume_db(rizz_core::Db::new(crate::plan::VOLUME_FLOOR_DB).unwrap())
        .unwrap()
        .with_devices(if late {
            vec![limiter(), limiter()]
        } else {
            vec![]
        });
    let mut route = Patch::read(&tracks[0]).unwrap();
    route.device_keys[0].source = source.id();
    tracks.push(Arc::new(source));
    if running {
        old.doc = old.doc.clone().with_tracks(tracks.clone());
    }
    tracks[0] = Arc::new(route.apply(&tracks[0]).unwrap());
    Fixture {
        doc: old.doc.clone().with_tracks(tracks),
        pcm: old.pcm.clone(),
    }
}

#[test]
fn tailcut_key_reorder_tracks_identity_across_equal_and_changed_render_ranks() {
    assert!(alloc_guard::is_installed());
    for (late, arrival) in [(false, 128), (true, 256)] {
        let mut original = marked(true, Tap::PreFader, late, 0);
        let replacement = replace_key(&mut original, true, late);
        let old_key = original.doc.tracks()[3].id();
        let twin = original.doc.tracks()[4].id();
        let before = original.plan(BLOCK);
        assert!(before.report().is_clean(), "{:?}", before.report());
        let old_rank = before.find_track(old_key).unwrap();
        let frames = CUT + arrival + 256 + TAIL;
        let swap = KEY + arrival + DISABLE;
        let heard = swap + 256;
        let oracle = |start| {
            marked(false, Tap::PreFader, late, start)
                .oracle(BLOCK)
                .render(frames)
        };
        let hot = oracle(0);
        let dry = oracle(300);
        // The early key has 128 queued frames owned by the insert; they
        // cannot follow a different ID. The late twin already owns the
        // complete history in its two independent upstream limiters.
        let wait = if late { 0 } else { 128 };
        let cold = oracle(DISABLE + wait);
        assert_eq!(cold.1[heard..heard + wait], dry.1[heard..heard + wait]);
        assert!(cold.1[heard + wait] < dry.1[heard + wait]);
        assert!(hot.1[heard] < cold.1[heard] * 0.6);
        for (score, key) in [(&original, old_key), (&replacement, twin)] {
            let mut tracks = score.doc.tracks().to_vec();
            tracks.swap(3, 4);
            let reordered = Fixture {
                doc: score.doc.clone().with_tracks(tracks),
                pcm: score.pcm.clone(),
            };
            let after = reordered.plan(BLOCK);
            assert!(after.report().is_clean(), "{:?}", after.report());
            assert_eq!(after.output_latency(), arrival + 256);
            // Prove the two adversaries really exist in compiled order:
            // the same ID moved, or a new ID inherited the old index.
            assert_eq!(after.find_track(key).unwrap() == old_rank, key == twin);
            let mut expected = hot.clone();
            if key == twin {
                expected.1[heard..].copy_from_slice(&cold.1[heard..]);
            }
            for sizes in [&[BLOCK][..], &[1, 193, 7, 127][..]] {
                let mut a = Drain::new(&original, &before, CUT as i64, TAIL).unwrap();
                let mut b = Drain::new(&reordered, &after, CUT as i64, TAIL).unwrap();
                let mut out = [vec![0.; frames], vec![0.; frames]];
                append(&mut a, swap, &mut out, sizes);
                exchange(&mut a, &mut b);
                append(&mut b, frames, &mut out, sizes);
                exact(&out[0], &out[1], &expected);
            }
        }
    }
}

#[test]
fn tailcut_key_source_preserves_program_while_replacing_late_detector() {
    assert!(alloc_guard::is_installed());
    let latency = 512;
    let frames = CUT + latency + TAIL;
    let control = |start| {
        marked(false, Tap::PreFader, true, start)
            .oracle(BLOCK)
            .render(frames)
    };
    let hot = control(0);
    let dry = control(300);
    // The source has already stopped. The first 128 program frames at
    // this switch exist only in the keyed insert's compensation buffer.
    let switch = KEY + 256 + DISABLE;
    let heard = switch + 256;
    assert!(switch > CUT);
    assert!(dry.1[heard..heard + 128].iter().all(|&v| v > 0.01));
    for running in [false, true] {
        let mut old = marked(true, Tap::PreFader, true, 0);
        let next = replace_key(&mut old, running, true);
        let before = old.plan(BLOCK);
        let after = next.plan(BLOCK);
        for plan in [&before, &after] {
            assert!(plan.report().is_clean(), "{:?}", plan.report());
            assert_eq!(plan.output_latency(), latency);
        }
        // A running replacement owns an independent 256-frame history.
        // A newly added one cannot recover keys before the source cutoff.
        let cold = control(if running { DISABLE } else { 300 });
        assert!(hot.1[heard] < cold.1[heard] * 0.6);
        assert_eq!(cold.1[heard] < dry.1[heard], running);
        let mut expected = hot.clone();
        expected.1[heard..].copy_from_slice(&cold.1[heard..]);
        for sizes in [&[BLOCK][..], &[7, 193, 1, 127][..]] {
            let mut a = Drain::new(&old, &before, CUT as i64, TAIL).unwrap();
            let mut b = Drain::new(&next, &after, CUT as i64, TAIL).unwrap();
            let mut out = [vec![0.; frames], vec![0.; frames]];
            append(&mut a, switch, &mut out, sizes);
            exchange(&mut a, &mut b);
            append(&mut b, frames, &mut out, sizes);
            exact(&out[0], &out[1], &expected);
        }
    }
}

#[test]
fn tailcut_key_source_exchange_during_bypass_preserves_both_program_planes() {
    assert!(alloc_guard::is_installed());
    let stereo = |following, attack| {
        let mut score = insert_key(following, Tap::PreFader, true);
        let mut left = vec![0.; 48_000];
        let mut right = left.clone();
        left[KEY + attack..CUT].fill(0.25);
        for i in 0..CUT {
            left[24_000 + i] = -0.125 - ((i * 61) % 239) as f32 / 4096.;
            right[24_000 + i] = 0.125 + ((i * 43) % 251) as f32 / 4096.;
        }
        if following {
            left[CUT..CUT + 1200].fill(-0.35);
            right[24_000 + CUT..24_000 + CUT + 1200].fill(-0.25);
        }
        score.pcm = Arc::new(VecMediaBuffer::new(vec![left, right]));
        score
    };
    let frames = CUT + 512 + TAIL;
    let control = |start| stereo(false, start).oracle(BLOCK).render(frames);
    let hot = control(0);
    let dry = control(300);
    let attack = KEY + 256;
    let a = attack + DISABLE + 256;
    let b = attack + RESUME + 256;
    for running in [false, true] {
        let mut first = stereo(true, 0);
        let last = replace_key(&mut first, running, true);
        let off = bypassed(&first);
        let switched = bypassed(&last);
        let plans = [&first, &off, &switched, &last].map(|score| score.plan(BLOCK));
        for plan in &plans {
            assert!(plan.report().is_clean(), "{:?}", plan.report());
            assert_eq!(plan.output_latency(), 512);
        }
        let cold = control(if running { RESUME } else { 300 });
        let mut expected = hot.clone();
        for (plane, flat, reset) in [
            (&mut expected.0, &dry.0, &cold.0),
            (&mut expected.1, &dry.1, &cold.1),
        ] {
            assert!(flat[a..b + 128].iter().all(|v| v.abs() > 0.01));
            assert!(plane[b].abs() < reset[b].abs() * 0.6);
            assert_eq!(reset[b].abs() < flat[b].abs(), running);
            plane[a..b].copy_from_slice(&flat[a..b]);
            plane[b..].copy_from_slice(&reset[b..]);
        }
        // Exchange one frame into bypass, then one frame before re-enable.
        // In both cases the entire 128-frame program FIFO crosses the swap.
        for change in [DISABLE + 1, RESUME - 1] {
            let mut out = [vec![0.; frames], vec![0.; frames]];
            let sizes = &[1, 193, 7, 127];
            let mut prev = Drain::new(&first, &plans[0], CUT as i64, TAIL).unwrap();
            for (score, plan, stop) in [
                (&off, &plans[1], DISABLE),
                (&switched, &plans[2], change),
                (&last, &plans[3], RESUME),
            ] {
                append(&mut prev, attack + stop, &mut out, sizes);
                let mut next = Drain::new(score, plan, CUT as i64, TAIL).unwrap();
                exchange(&mut prev, &mut next);
                prev = next;
            }
            append(&mut prev, frames, &mut out, sizes);
            exact(&out[0], &out[1], &expected);
        }
    }
}

// At 120 BPM the key starts exactly on tick 245. The channel envelope
// reaches unity on 253, then the track fader applies a separate -6 dB.
// Bake the expected *detector* signal in f64 for a second, unautomated
// render. Only the right channel contains program; the dry key and its
// send on the left intentionally differ between these two graphs.
fn ramp_key(following: bool, tap: Tap, late: bool, pan: f32, baked_from: Option<usize>) -> Fixture {
    let mut f = marked(following, tap, late, 0);
    let mut tracks = f.doc.tracks().to_vec();
    let mut patch = Patch::read(&tracks[3]).unwrap();
    if let Some(start) = baked_from {
        let mut key = vec![0.; 48_000];
        let mut program = key.clone();
        for (i, value) in key[KEY..CUT].iter_mut().enumerate().skip(start) {
            let db = -24. + 0.12 * i.min(200) as f64;
            let fader = if tap == Tap::PostFader { -6. } else { 0. };
            *value = (0.25 * 10_f64.powf((db + fader) / 20.)) as f32;
        }
        for (i, value) in program[24_000..24_000 + CUT].iter_mut().enumerate() {
            *value = 0.125 + ((i * 43) % 251) as f32 / 4096.;
        }
        f.pcm = Arc::new(VecMediaBuffer::new(vec![key, program]));
    } else {
        patch.volume = vec![
            Point {
                tick: 245,
                value: -24.,
            },
            Point {
                tick: 253,
                value: 0.,
            },
        ];
    }
    let db = if baked_from.is_some() { 0. } else { -6. };
    tracks[3] = Arc::new(
        patch
            .apply(&tracks[3])
            .unwrap()
            // Both controls pass through the track pan once. Only the
            // post-fader detector sees its constant-power attenuation.
            .with_pan(pan)
            .unwrap()
            .with_volume_db(rizz_core::Db::new(db).unwrap())
            .unwrap(),
    );
    f.doc = f.doc.with_tracks(tracks);
    f
}

#[test]
fn tailcut_key_ramp_keeps_automation_on_source_clock_across_insert_exchange() {
    assert!(alloc_guard::is_installed());
    for (late, arrival) in [(false, 128usize), (true, 256)] {
        let latency = arrival + 256;
        let frames = CUT + latency + TAIL;
        let dry = marked(false, Tap::PostFader, late, 0)
            .oracle(BLOCK)
            .render(frames);
        // Left-only key. At centre the post-fader level loses another
        // 3.0103 dB, or just over 25 frames of the 0.12 dB/frame ramp.
        for (tap, pan, crossing) in [
            (Tap::PreFader, -1., 101usize),
            (Tap::PostFader, -1., 151),
            (Tap::PreFader, 0., 101),
            (Tap::PostFader, 0., 176),
        ] {
            let score = ramp_key(true, tap, late, pan, None);
            let before = score.plan(BLOCK);
            let after = score.plan(BLOCK);
            assert!(before.report().is_clean(), "{:?}", before.report());
            assert_eq!(before.output_latency(), latency);
            let expected = ramp_key(false, tap, late, pan, None)
                .oracle(BLOCK)
                .render(frames);
            let baked = ramp_key(false, tap, late, pan, Some(0))
                .oracle(BLOCK)
                .render(frames);
            // -12.0412 dBFS source, -24 dB threshold, 0.12 dB/frame.
            let first = KEY + latency + crossing;
            let onset = expected
                .1
                .iter()
                .zip(&dry.1)
                .position(|(wet, flat)| wet != flat);
            assert_eq!(onset, Some(first), "{tap:?} late={late} pan={pan}");
            assert!(
                expected.1[first] < dry.1[first],
                "{tap:?} late={late} pan={pan} frame={first}"
            );
            assert!(expected.1[CUT + latency - 1] < dry.1[CUT + latency - 1] * 0.85);
            for (i, (a, b)) in expected.1.iter().zip(&baked.1).enumerate() {
                assert!(
                    (a - b).abs() < 2e-6,
                    "key ramp {tap:?} late={late} frame {i}: {a} vs {b}"
                );
            }
            // Rebuild in the middle of gain reduction with both upstream
            // and downstream samples still in flight. Preserve phase and
            // detector state for the same route, reject a stale key tap.
            let mut mismatch = Fixture {
                doc: score.doc.clone(),
                pcm: score.pcm.clone(),
            };
            let mut tracks = mismatch.doc.tracks().to_vec();
            let mut route = Patch::read(&tracks[0]).unwrap();
            route.device_keys[0].tap = if tap == Tap::PreFader {
                Tap::PostFader
            } else {
                Tap::PreFader
            };
            tracks[0] = Arc::new(route.apply(&tracks[0]).unwrap());
            mismatch.doc = mismatch.doc.with_tracks(tracks);
            assert!(Drain::new(&mismatch, &before, CUT as i64, TAIL).is_none());
            let mut a = Drain::new(&score, &before, CUT as i64, TAIL).unwrap();
            let mut b = Drain::new(&score, &after, CUT as i64, TAIL).unwrap();
            let mut out = [vec![0.; frames], vec![0.; frames]];
            append(&mut a, KEY + arrival + 179, &mut out, &[1, 127, 193]);
            exchange(&mut a, &mut b);
            append(&mut b, frames, &mut out, &[31, 255, 7]);
            exact(&out[0], &out[1], &expected);

            // Switch only the tap. An early key has 128 frames waiting
            // at the compressor: the old tap cannot feed the new detector.
            // A late key has no such queue, but 128 frames of the program
            // are waiting instead and must survive intact.
            let next = mismatch.plan(BLOCK);
            assert_eq!(next.output_latency(), latency);
            let new_tap = route.device_keys[0].tap;
            let switch = KEY + arrival + 179;
            let heard = switch + 256;
            let fresh_from = 179 + if late { 0 } else { 128 };
            let cold = ramp_key(false, new_tap, late, pan, Some(fresh_from))
                .oracle(BLOCK)
                .render(frames);
            assert!(expected.1[heard] < dry.1[heard]);
            // At frame 179 the centred post detector has seen only four
            // above-threshold samples. The first fresh pre sample already
            // compresses more. In all other cases the old detector wins.
            if late && tap == Tap::PostFader && pan == 0. {
                assert!(cold.1[heard] < expected.1[heard]);
            } else {
                assert!(cold.1[heard] > expected.1[heard]);
            }
            if late {
                assert!(cold.1[heard] < dry.1[heard]);
            } else {
                assert_eq!(cold.1[heard..], dry.1[heard..]);
            }
            for sizes in [&[BLOCK][..], &[3, 193, 1, 127][..]] {
                let mut old = Drain::new(&score, &before, CUT as i64, TAIL).unwrap();
                let mut new = Drain::new(&mismatch, &next, CUT as i64, TAIL).unwrap();
                let mut switched = [vec![0.; frames], vec![0.; frames]];
                append(&mut old, switch, &mut switched, sizes);
                exchange(&mut old, &mut new);
                append(&mut new, frames, &mut switched, sizes);
                assert_eq!(switched[0], expected.0);
                assert_eq!(switched[1][..heard], expected.1[..heard]);
                for (i, (&actual, &reference)) in
                    switched[1].iter().zip(&cold.1).enumerate().skip(heard)
                {
                    assert!(
                        (actual - reference).abs() < 2e-6,
                        "tap switch {tap:?} late={late} frame {i}: {actual} vs {reference}"
                    );
                }
            }
        }
    }
}
