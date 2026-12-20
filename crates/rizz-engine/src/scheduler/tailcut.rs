//! Bounded offline tail experiment for resident PCM. Clip reads stop on the
//! exclusive musical edge, while the graph clock, inserts and PDC advance
//! through the requested continuation. No change to normal export length.
use super::{BLOCK, Fixture, Graph, RenderPlan, SR, alloc_guard, exact, fixture, render};
use crate::{
    VecMediaBuffer,
    mix::{
        Point,
        v2::{Patch, Role, Send, Tap},
    },
};
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceId, DeviceKind, DeviceSlot, MasterBus, ParamValues, Rgb,
    Samples, TempoBpm, Ticks, Track, TrackId,
};
use std::sync::Arc;

struct Drain<'a> {
    plan: &'a RenderPlan,
    graph: Graph,
    cut: i64,
    stop: i64,
}

impl<'a> Drain<'a> {
    fn new(f: &Fixture, plan: &'a RenderPlan, cut: i64, tail: usize) -> Option<Self> {
        if cut <= 0
            || tail > 30 * SR as usize
            || plan.config.sample_rate != SR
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
    let delay = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Delay))
        .with_params(
            ParamValues::new()
                .with("sync", 1.)
                .with("division", 0.)
                .with("feedback", 50.)
                .with("mix", 100.),
        );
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
    .with_devices(vec![Arc::new(delay)]);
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
    let frames = silent.0.len();
    for shapes in [&[BLOCK][..], &[1, 193, 31, 255, 128, 89][..]] {
        let mut drain = Drain::new(score, plan, CUT as i64, TAIL).unwrap();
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
        let delay = DeviceSlot::new(DeviceId::new(), DeviceKind::Builtin(BuiltinKind::Delay))
            .with_params(
                ParamValues::new()
                    .with("sync", 1.)
                    .with("division", division)
                    .with("mix", 100.)
                    .with("feedback", 0.),
            );
        let mut devices = vec![Arc::new(delay)];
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
