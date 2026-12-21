//! Bounded offline tail experiment for resident PCM. Clip reads stop on the
//! exclusive musical edge, while the graph clock, inserts and PDC advance
//! through the requested continuation. No change to normal export length.
use super::{BLOCK, Fixture, Graph, RenderPlan, SR, alloc_guard, exact, fixture, render};
use crate::{
    VecMediaBuffer,
    mix::{
        Point,
        v2::{Duck, Patch, Role, Send, Tap},
    },
};
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, MasterBus, ParamValues, Rgb,
    Samples, TempoBpm, Ticks, Track, TrackId,
};
use std::sync::Arc;
// reserve.rs loads this module by path, so child paths start in scheduler/.
#[path = "tailcut/bypass.rs"]
mod bypass;
#[path = "tailcut/return_clock.rs"]
mod return_clock;

struct Drain<'a> {
    plan: &'a RenderPlan,
    graph: Graph,
    cut: i64,
    stop: i64,
}

impl<'a> Drain<'a> {
    fn new(f: &Fixture, plan: &'a RenderPlan, cut: i64, tail: usize) -> Option<Self> {
        let rate = plan.config.sample_rate;
        if cut <= 0
            || !matches!(rate, 44_100 | SR | 96_000)
            || tail > 30 * rate as usize
            // The resident test provider does not resample. The document,
            // PCM and prepared automation must all describe the same clock.
            || f.doc.media().values().any(|m| m.native_rate() != rate)
            || f.doc.tempo() != plan.time_map().tempo()
            || plan.config.max_block != BLOCK
            || plan
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .any(|c| !matches!(&c.source, crate::plan::ClipSource::Media(_)))
        {
            return None;
        }
        let stop = cut
            .checked_add(i64::try_from(plan.output_latency()).ok()?)?
            .checked_add(tail as i64)?;
        // The fixture runtime rejects score, hosted devices, loops and paged
        // media. Their source-stop policies need separate treatment.
        let graph = Graph {
            rt: crate::scheduler::fixture::drain_runtime(&f.doc, plan).ok()?,
            meters: rtrb::RingBuffer::new(128).0,
            cursor: 0,
        };
        Some(Self {
            plan,
            graph,
            cut,
            stop,
        })
    }

    fn block(&mut self, requested: usize) -> usize {
        let start = self.graph.cursor;
        if requested == 0 || requested > BLOCK || start >= self.stop {
            return 0;
        }
        let n = (self.stop - start).min(requested as i64) as usize;
        let end = start + n as i64;
        let rt = &mut self.graph.rt;
        render::clear_sources(rt, n);
        if start < self.cut {
            render::render_clips(self.plan, rt, 0, start..end.min(self.cut));
        }
        // A stopped (-1) clock would silently bypass return automation.
        // Do not call process_graph twice to fill a straddling block.
        let resume = self.cut.max(start).min(end);
        for (position, frame) in rt.positions[(resume - start) as usize..n]
            .iter_mut()
            .zip(resume..end)
        {
            *position = frame;
        }
        self.graph.finish(self.plan, n, end);
        n
    }
}

// 257 ticks at 120 BPM. The last wanted impulse and the first unwanted
// impulse are adjacent. The second clip references another part of the WAV.
const CUT: usize = 6425;
const LATENCY: usize = 128;
const TAIL: usize = 12_037;

fn echo(division: f32, feedback: f32) -> Arc<DeviceSlot> {
    Arc::new(
        DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Delay)).with_params(
            ParamValues::new()
                .with("sync", 1.)
                .with("division", division)
                .with("feedback", feedback)
                .with("mix", 100.),
        ),
    )
}

fn session(following: bool, automated: bool) -> Fixture {
    let mut f = fixture(1, 0);
    let mut left = vec![0.; 48_000];
    let mut right = left.clone();
    left[CUT - 1] = 0.25;
    right[CUT - 1] = -0.125;
    if following {
        left[12_000] = -0.4;
        left[12_000 + BLOCK] = 0.2;
        right[12_013] = 0.3;
    }
    f.pcm = Arc::new(VecMediaBuffer::new(vec![left, right]));
    let ret = Patch {
        role: Role::Return,
        volume: if automated {
            vec![
                Point {
                    tick: 300,
                    value: 0.,
                },
                Point {
                    tick: 301,
                    value: -12.,
                },
            ]
        } else {
            vec![]
        },
        ..Patch::default()
    }
    .apply(&Track::new(TrackId::new(), "Echo", Rgb::new(1, 2, 3)))
    .unwrap()
    .with_devices(vec![echo(0., 50.)]);
    let track = &f.doc.tracks()[0];
    let media = track.clips()[0].media();
    let last = Clip::new(ClipId::new(), media, Ticks(0), Ticks(257)).unwrap();
    let next = Clip::new(ClipId::new(), media, Ticks(257), Ticks(600))
        .unwrap()
        .with_source_offset(Samples(12_000))
        .unwrap();
    let dry = Patch {
        sends: vec![Send {
            target: ret.id(),
            db: 0.,
            tap: Tap::PostFader,
        }],
        ..Patch::default()
    }
    .apply(track)
    .unwrap()
    .with_pan(0.)
    .unwrap()
    .with_clips(vec![Arc::new(last), Arc::new(next)]);
    let limiter = super::super::device(BuiltinKind::Limiter);
    f.doc = f
        .doc
        .with_tracks(vec![Arc::new(dry), Arc::new(ret)])
        .with_tempo(TempoBpm::new(120.).unwrap())
        .with_master(Arc::new(MasterBus::new().with_devices(vec![limiter])));
    f
}

#[test]
fn tailcut_keeps_delayed_last_sample_and_automated_repeats_only() {
    assert!(alloc_guard::is_installed());
    let score = session(true, true);
    let plan = score.plan(BLOCK);
    assert!(plan.report().is_clean(), "{:?}", plan.report());
    assert_eq!(plan.output_latency(), LATENCY);
    assert!(Drain::new(&score, &plan, i64::MAX, TAIL).is_none());
    assert!(Drain::new(&score, &plan, CUT as i64, 30 * SR as usize + 1).is_none());
    let frames = CUT + LATENCY + TAIL;
    let silent = session(false, true).oracle(BLOCK).render(frames);
    let flat = session(false, false).oracle(BLOCK).render(frames);
    let uncut = score.oracle(BLOCK).render(frames);
    let dry = CUT + LATENCY - 1;
    assert!(silent.0[dry] > 0.01 && silent.1[dry] < -0.01);
    assert!(uncut.0[dry + 1] < -0.01 && uncut.1[dry + 14] > 0.01);
    assert!(uncut.0[dry + 1 + BLOCK] > 0.01);
    assert_eq!(silent.0[dry + 1 + BLOCK], 0.);
    assert_eq!(silent.0[dry + 1], 0.);
    assert_eq!(silent.1[dry + 14], 0.);
    for hit in [dry + 6000, dry + 12000] {
        assert!(silent.0[hit] > 1e-4 && silent.1[hit] < -1e-4);
        let db = 20. * (silent.0[hit] / flat.0[hit]).log10();
        assert!((db + 12.).abs() < 0.001, "frame {hit}: {db} dB");
    }
    compare_drain(&score, &plan, &silent);
}

fn compare_drain(score: &Fixture, plan: &RenderPlan, silent: &(Vec<f32>, Vec<f32>)) {
    compare_cut(score, plan, silent, CUT);
}

fn compare_cut(score: &Fixture, plan: &RenderPlan, silent: &(Vec<f32>, Vec<f32>), cut: usize) {
    let frames = silent.0.len();
    let tail = frames - cut - plan.output_latency();
    for shapes in [&[BLOCK][..], &[1, 193, 31, 255, 128, 89][..]] {
        let mut drain = Drain::new(score, plan, cut as i64, tail).unwrap();
        let mut out = [vec![0.; frames], vec![0.; frames]];
        let mut offset = 0;
        for &n in shapes.iter().cycle() {
            let written = alloc_guard::assert_no_alloc(|| drain.block(n));
            if written == 0 {
                break;
            }
            let rt = &drain.graph.rt;
            assert!(
                rt.positions[..written]
                    .iter()
                    .copied()
                    .eq((offset as i64..).take(written))
            );
            out[0][offset..offset + written].copy_from_slice(&rt.master.l[..written]);
            out[1][offset..offset + written].copy_from_slice(&rt.master.r[..written]);
            offset += written;
        }
        assert_eq!(offset, frames);
        exact(&out[0], &out[1], silent);
    }
}

// Two opposite-polarity channels hit a linked compressor. The dry group
// and its post-insert room send both pass through the master limiter. The
// second clip starts on the very sample the stopped graph must exclude.
fn room_session(following: bool, compressed: bool) -> Fixture {
    let mut f = session(false, false);
    let mut left = vec![0.; 48_000];
    let mut right = left.clone();
    left[CUT - 300..CUT].fill(0.25);
    right[CUT - 300..CUT].fill(-0.125);
    if following {
        left[12_000..12_300].fill(-0.375);
        right[12_000..12_300].fill(0.1875);
    }
    f.pcm = Arc::new(VecMediaBuffer::new(vec![left, right]));
    let bus = |name: &str| Track::new(TrackId::new(), name, Rgb::new(3, 2, 1));
    let room = Patch {
        role: Role::Room,
        ..Patch::default()
    }
    .apply(&bus("Room"))
    .unwrap();
    let mut devices = Vec::new();
    if compressed {
        devices.push(Arc::new(
            DeviceSlot::new(
                DeviceId::new(),
                DeviceKind::Builtin(BuiltinKind::Compressor),
            )
            .with_params(
                ParamValues::new()
                    .with("threshold_db", -24.)
                    .with("knee_db", 0.)
                    .with("ratio", 4.)
                    .with("attack_ms", 2.)
                    .with("release_ms", 10.),
            ),
        ));
    }
    devices.push(super::super::device(BuiltinKind::Limiter));
    let group = Patch {
        role: Role::Group,
        sends: vec![Send {
            target: room.id(),
            db: 0.,
            tap: Tap::PostFader,
        }],
        ..Patch::default()
    }
    .apply(&bus("Linked group"))
    .unwrap()
    .with_devices(devices);
    let dry = Patch {
        output: Some(group.id()),
        ..Patch::default()
    }
    .apply(&f.doc.tracks()[0])
    .unwrap();
    f.doc = f
        .doc
        .with_tracks(vec![Arc::new(room), Arc::new(group), Arc::new(dry)]);
    f
}

#[test]
fn tailcut_room_keeps_compressed_reflections_through_irregular_blocks() {
    assert!(alloc_guard::is_installed());
    let score = room_session(true, true);
    let plan = score.plan(BLOCK);
    assert!(plan.report().is_clean(), "{:?}", plan.report());
    assert_eq!(plan.output_latency(), 256);
    let end = CUT + 256;
    let start = end - 300;
    let frames = end + 60_013;
    let silent = room_session(false, true).oracle(BLOCK).render(frames);
    let flat = room_session(false, false).oracle(BLOCK).render(frames);
    let uncut = score.oracle(BLOCK).render(frames);
    assert!(uncut.0[end] < -0.01 && uncut.1[end] > 0.01);
    assert!(silent.0[end - 1] > 0.01 && silent.0[end - 1] < flat.0[end - 1] * 0.6);
    for i in start..end {
        assert!((silent.0[i] + 2. * silent.1[i]).abs() < 1e-6);
    }
    // 17.29 and 23.71 ms rounded at 48 kHz. Each first arrival passes
    // two all-pass direct terms and half the input, before any feedback.
    for (samples, delay) in [(&silent.0, 830), (&silent.1, 1138)] {
        let hit = start + delay;
        assert!(samples[end..hit].iter().all(|&x| x == 0.));
        assert!((samples[hit] / samples[start] - 0.1922).abs() < 1e-5);
        let energy = |s: &[f32]| s.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
        let early = energy(&samples[end..end + 12_000]);
        let middle = energy(&samples[end + 12_000..end + 24_000]);
        let late = energy(&samples[end + 48_000..]);
        assert!(early > 0.001 && middle > early * 1e-5 && middle < early);
        assert!(late > 0. && late < early * 1e-5);
    }
    compare_drain(&score, &plan, &silent);
}

#[test]
fn tailcut_only_admits_matching_pre_fader_planes_outside_exchange() {
    let mut f = session(true, true);
    let stale = f.plan(BLOCK);
    let mut tracks = f.doc.tracks().to_vec();
    let mut patch = Patch::read(&tracks[0]).unwrap();
    patch.sends[0].tap = Tap::PreFader;
    tracks[0] = Arc::new(patch.apply(&tracks[0]).unwrap());
    f.doc = f.doc.with_tracks(tracks);
    let plan = f.plan(BLOCK);
    assert!(plan.report().is_clean(), "{:?}", plan.report());
    assert!(Graph::try_new(&f, &plan).is_err());
    assert!(Drain::new(&f, &stale, CUT as i64, TAIL).is_none());
    let drain = Drain::new(&f, &plan, CUT as i64, TAIL).unwrap();
    for (i, track) in drain.graph.rt.tracks.iter().enumerate() {
        let frames = if i == 0 { 2 * BLOCK } else { BLOCK };
        assert_eq!((track.l.len(), track.r.len()), (frames, frames));
    }
}

// Keep only the last wanted sample. Each return has one echo with its
// own ramp, and the longer path also carries a 128-frame technical delay.
fn parallel(following: bool, shaped: bool) -> Fixture {
    let mut f = session(following, false);
    let mut source = Patch::default();
    let mut buses = Vec::new();
    for (division, pan, db, tick, from, to) in [
        (0., -1., -6., 496, -18., -3.),
        (2., 1., -9., 736, -2., -22.),
    ] {
        let mut devices = vec![echo(division, 0.)];
        if pan > 0. {
            devices.push(super::super::device(BuiltinKind::Limiter));
        }
        let mut patch = Patch {
            role: Role::Return,
            ..Default::default()
        };
        if shaped {
            patch.volume = vec![
                Point { tick, value: from },
                Point {
                    tick: tick + 1,
                    value: to,
                },
            ];
        }
        let bus = patch
            .apply(&Track::new(TrackId::new(), "Echo", Rgb::new(1, 2, 3)))
            .unwrap()
            .with_pan(pan)
            .unwrap()
            .with_devices(devices);
        source.sends.push(Send {
            target: bus.id(),
            db: if shaped { db } else { 0. },
            tap: Tap::PostFader,
        });
        buses.push(Arc::new(bus));
    }
    // Reverse document order so source-edge order cannot stand in for
    // resolved destination indices. Both buses depend on the last track.
    buses.reverse();
    buses.push(Arc::new(source.apply(&f.doc.tracks()[0]).unwrap()));
    f.doc = f.doc.with_tracks(buses);
    f
}

#[test]
fn tailcut_two_post_sends_follow_independent_wet_envelopes() {
    let score = parallel(true, true);
    let plan = score.plan(BLOCK);
    assert!(plan.report().is_clean(), "{:?}", plan.report());
    assert_eq!(plan.output_latency(), 256);
    let frames = CUT + 256 + TAIL;
    let silent = parallel(false, true).oracle(BLOCK).render(frames);
    let unit = parallel(false, false).oracle(BLOCK).render(frames);
    // Last source at 6424. Wet times 12424 and 18424 are both 24/25
    // through a one-tick ramp. Exclude compensation from the fader clock.
    for (actual, flat, hit, db) in [
        (&silent.0, &unit.0, 12680, -9.6),
        (&silent.1, &unit.1, 18680, -30.2),
    ] {
        assert!(flat[hit].abs() > 1e-3);
        let measured = 20. * (actual[hit] / flat[hit]).log10();
        assert!((measured - db).abs() < 0.001, "{hit}: {measured} dB");
    }
    compare_drain(&score, &plan, &silent);
}

fn split_taps(following: bool, pre: usize, db: f32) -> Fixture {
    let mut f = parallel(following, true);
    let mut tracks = f.doc.tracks().to_vec();
    let source = tracks.last_mut().unwrap();
    let mut patch = Patch::read(source).unwrap();
    patch.sends[pre].tap = Tap::PreFader;
    *source = Arc::new(
        patch
            .apply(source)
            .unwrap()
            .with_volume_db(rizz_core::Db::new(db).unwrap())
            .unwrap(),
    );
    f.doc = f.doc.with_tracks(tracks);
    f
}

#[test]
fn tailcut_pre_survives_silent_fader_while_post_follows_gain() {
    let frames = CUT + 256 + TAIL;
    for pre in [0, 1] {
        let unity = split_taps(false, pre, 0.).oracle(BLOCK).render(frames);
        for db in [-12., crate::plan::VOLUME_FLOOR_DB] {
            let score = split_taps(true, pre, db);
            let plan = score.plan(BLOCK);
            assert!(plan.report().is_clean(), "{:?}", plan.report());
            assert_eq!(plan.output_latency(), 256);
            assert!(Graph::try_new(&score, &plan).is_err());
            let silent = split_taps(false, pre, db).oracle(BLOCK).render(frames);
            // Dry and both fully wet deliveries are temporally isolated.
            // Test both orders: the return carrying the extra limiter can
            // be either the one that survives or the one that goes silent.
            for (actual, reference, hit, bypass) in [
                (&silent.0, &unity.0, 6680, false),
                (&silent.0, &unity.0, 12680, pre == 0),
                (&silent.1, &unity.1, 18680, pre == 1),
            ] {
                assert!(reference[hit].abs() > 1e-5);
                if bypass {
                    assert_eq!(actual[hit], reference[hit]);
                } else if db == crate::plan::VOLUME_FLOOR_DB {
                    assert_eq!(actual[hit], 0.);
                } else {
                    let ratio = actual[hit] / reference[hit];
                    assert!((ratio - 0.25118864).abs() < 1e-5, "{hit}: {ratio}");
                }
            }
            compare_drain(&score, &plan, &silent);
        }
    }
}

// Left: a 300-frame key plus its post-fader send. Right: the first echo
// of a separate sustained source. It starts at 6000, before the key, and
// continues long enough to measure detector release after the source cut.
fn keyed(following: bool, tap: Tap, db: f32, late_key: bool) -> Fixture {
    let mut f = session(false, false);
    let mut left = vec![0.; 48_000];
    let mut right = left.clone();
    left[CUT - 300..CUT].fill(0.25);
    right[24_000..24_000 + CUT].fill(0.125);
    if following {
        // Continuing the key would hold down the echo. Neither this nor
        // the polarity reversal may be read once the cut is reached.
        left[CUT..CUT + 1200].fill(-0.25);
        right[24_000 + CUT..24_000 + CUT + 1200].fill(-0.125);
    }
    f.pcm = Arc::new(VecMediaBuffer::new(vec![left, right]));
    let source = &f.doc.tracks()[0];
    let media = source.clips()[0].media();
    let clip = |offset| {
        Arc::new(
            Clip::new(ClipId::new(), media, Ticks(0), Ticks(800))
                .unwrap()
                .with_source_offset(Samples(offset))
                .unwrap(),
        )
    };
    let limiter = || super::super::device(BuiltinKind::Limiter);
    let key = source
        .as_ref()
        .clone()
        .with_clips(vec![clip(0)])
        .with_volume_db(rizz_core::Db::new(db).unwrap())
        .unwrap()
        .with_devices(if late_key {
            vec![limiter(), limiter()]
        } else {
            vec![]
        });
    let track = |name: &str| Track::new(TrackId::new(), name, Rgb::new(1, 2, 3));
    let group = Patch {
        role: Role::Group,
        duck_from: Some(key.id()),
        duck: Duck {
            amount_db: 12.,
            attack_ms: 2.,
            release_ms: 20.,
            full_depth_dbfs: -18.,
            key_tap: tap,
        },
        ..Patch::default()
    }
    .apply(&track("Keyed group"))
    .unwrap()
    .with_devices(vec![limiter()]);
    let program = Patch {
        output: Some(group.id()),
        ..Patch::default()
    }
    .apply(&track("Held chord"))
    .unwrap()
    .with_clips(vec![clip(24_000)])
    .with_devices(vec![echo(0., 0.)]);
    let ret = f.doc.tracks()[1].clone();
    f.doc = f
        .doc
        .with_tracks(vec![Arc::new(group), ret, Arc::new(program), Arc::new(key)]);
    f
}

#[test]
fn tailcut_rejects_stale_channel_detector_even_when_timing_matches() {
    let mut f = keyed(true, Tap::PostFader, 0., false);
    let plan = f.plan(BLOCK);
    let original = f.doc.tracks().to_vec();
    let route = Patch::read(&original[0]).unwrap();
    let duck = route.duck;
    for candidate in [
        Duck {
            amount_db: 6.,
            ..duck
        },
        Duck {
            attack_ms: 12.,
            ..duck
        },
        Duck {
            release_ms: 75.,
            ..duck
        },
        Duck {
            full_depth_dbfs: -24.,
            ..duck
        },
    ] {
        let mut tracks = original.clone();
        let mut changed = route.clone();
        changed.duck = candidate;
        tracks[0] = Arc::new(changed.apply(&original[0]).unwrap());
        f.doc = f.doc.with_tracks(tracks);
        assert_eq!(Patch::read(&f.doc.tracks()[0]).unwrap().duck, candidate);
        assert!(matches!(
            crate::scheduler::fixture::drain_runtime(&f.doc, &plan),
            Err("compiled channel detector mismatch")
        ));
    }
    // The program is already a direct input to the group and its
    // departure matches the dry key. A source change must still fail.
    let mut tracks = original.clone();
    let mut redirected = route;
    redirected.duck_from = Some(original[2].id());
    tracks[0] = Arc::new(redirected.apply(&original[0]).unwrap());
    f.doc = f.doc.with_tracks(tracks);
    assert!(Drain::new(&f, &plan, CUT as i64, TAIL).is_none());
    f.doc = f.doc.with_tracks(original);
    assert!(Drain::new(&f, &plan, CUT as i64, TAIL).is_some());
}

#[test]
fn tailcut_pre_key_times_attack_and_release_without_leaking_into_the_return() {
    assert!(alloc_guard::is_installed());
    let floor = crate::plan::VOLUME_FLOOR_DB;
    for (late_key, latency) in [(false, 256), (true, 384)] {
        // Invert which leg needs 128 frames of compensation, preserving
        // the 6000-frame musical delay on the program in both cases.
        let score = keyed(true, Tap::PreFader, floor, late_key);
        let plan = score.plan(BLOCK);
        assert!(plan.report().is_clean(), "{:?}", plan.report());
        assert_eq!(plan.output_latency(), latency);
        let frames = CUT + latency + TAIL;
        let reference = |tap, db| keyed(false, tap, db, late_key).oracle(BLOCK).render(frames);
        let silent = reference(Tap::PreFader, floor);
        let flat = reference(Tap::PostFader, floor);
        let open = reference(Tap::PreFader, 0.);
        let uncut = score.oracle(BLOCK).render(frames);
        assert!(silent.0.iter().all(|&v| v == 0.));
        assert_eq!(silent.1, open.1);
        let start = CUT - 300 + latency;
        let end = CUT + latency;
        assert!(open.0[start] > 0.01 && open.0[start + 6000] > 0.01);
        assert!(uncut.1[end + 960] < silent.1[end + 960] * 0.75);
        // Closed-form linked detector, independently of the runtime's
        // recurrence. At 48 kHz the two time constants are 96 and 960.
        let peak = 1. - (-300_f64 / 96.).exp();
        for frame in [
            start - 1,
            start,
            start + 95,
            end - 1,
            end,
            end + 959,
            end + 4799,
        ] {
            let envelope = if frame < end {
                1. - (-((frame + 1 - start) as f64) / 96.).exp()
            } else {
                peak * (-((frame + 1 - end) as f64) / 960.).exp()
            };
            assert!(flat.1[frame] > 0.01);
            let db = 20. * f64::from(silent.1[frame] / flat.1[frame]).log10();
            assert!((db + 12. * envelope).abs() < 0.001, "{frame}: {db} dB");
        }
        compare_drain(&score, &plan, &silent);
    }
}

// Keep a limiter on either side of the compressor. The detector needs
// alignment at the middle insert, not at either end of the chain.
fn insert_key(following: bool, tap: Tap, late_key: bool) -> Fixture {
    use crate::mix::v2::DeviceKey;
    let mut f = keyed(following, tap, crate::plan::VOLUME_FLOOR_DB, late_key);
    let mut tracks = f.doc.tracks().to_vec();
    let mut patch = Patch::read(&tracks[0]).unwrap();
    let key = patch.duck_from.take().unwrap();
    patch.duck = Duck::default();
    let id = DeviceId::new();
    patch.device_keys.push(DeviceKey {
        device: id,
        source: key,
        tap,
    });
    let compressor = DeviceSlot::new(id, DeviceKind::Builtin(BuiltinKind::Compressor)).with_params(
        ParamValues::new()
            .with("key", 1.)
            .with("threshold_db", -24.)
            .with("knee_db", 0.)
            .with("ratio", 4.)
            .with("attack_ms", 2.)
            .with("release_ms", 10.),
    );
    let mut group = tracks[0].as_ref().clone();
    let mut chain = group.devices().to_vec();
    chain.push(Arc::new(compressor));
    chain.push(super::super::device(BuiltinKind::Limiter));
    group = group.with_devices(chain);
    tracks[0] = Arc::new(patch.apply(&group).unwrap());
    f.doc = f.doc.with_tracks(tracks);
    f
}

#[test]
fn tailcut_insert_key_aligns_at_compressor_and_recovers_after_the_cut() {
    assert!(alloc_guard::is_installed());
    for (late_key, latency) in [(false, 384), (true, 512)] {
        let score = insert_key(true, Tap::PreFader, late_key);
        let plan = score.plan(BLOCK);
        assert!(plan.report().is_clean(), "{:?}", plan.report());
        assert_eq!(plan.output_latency(), latency);
        let frames = CUT + latency + TAIL;
        let oracle = |tap| {
            insert_key(false, tap, late_key)
                .oracle(BLOCK)
                .render(frames)
        };
        let audible = oracle(Tap::PreFader);
        let flat = oracle(Tap::PostFader);
        let first = CUT - 300 + latency;
        let cut = CUT + latency;
        assert!(audible.0.iter().all(|&x| x == 0.));
        assert_eq!(audible.1[..first], flat.1[..first]);
        assert!(flat.1[first] > 0.01 && audible.1[first] < flat.1[first]);
        // External peak 0.25, hard knee, 4:1 ratio, attack 96 samples.
        let target = (20. * 0.25_f64.log10() + 24.) * -0.75;
        let gain = |at: usize| 20. * f64::from(audible.1[at] / flat.1[at]).log10();
        for n in [1, 96, 300] {
            let db = target * (1. - (-(n as f64) / 96.).exp());
            assert!((gain(first + n - 1) - db).abs() < 0.001);
        }
        assert!(gain(cut + 480) < -3.);
        assert!(gain(cut + 4800).abs() < 0.01);
        compare_drain(&score, &plan, &audible);

        // A post-fader route must remain ineligible for speculative
        // exchange even though it no longer requires a second plane.
        let mut changed = score;
        let mut tracks = changed.doc.tracks().to_vec();
        let mut patch = Patch::read(&tracks[0]).unwrap();
        patch.device_keys[0].tap = Tap::PostFader;
        tracks[0] = Arc::new(patch.apply(&tracks[0]).unwrap());
        changed.doc = changed.doc.with_tracks(tracks);
        assert!(Drain::new(&changed, &plan, CUT as i64, TAIL).is_none());
        let post = changed.plan(BLOCK);
        assert!(Graph::try_new(&changed, &post).is_err());
        compare_drain(&changed, &post, &flat);
    }
}
