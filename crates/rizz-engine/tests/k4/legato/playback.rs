//! One isolated A→B chain. The hook substitutes cycles *after* V5 glide;
//! this does not implement a voice-manager override or admit v2 in playback.
use super::{
    Chain, ConstantTempoMap, FIXTURE, Gate, Mode, Source, Sources, TempoBpm, assert_no_alloc,
};
use rizz_dsp::forge::{matrix::TrackInput, voice::VoiceId};
use rizz_engine::forge_node::{
    CONTROLS, CompiledNote, ForgeNode, Hooks, Patch, Stereo, VoiceFrame,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Take {
    Slide,
    Bend,
    Both,
}

struct Probe {
    chain: Chain,
    take: Take,
    sample: i64,
    gates: [Gate; 5],
    count: usize,
    owner: Option<VoiceId>,
    pitch: Option<f64>,
    sources: Sources,
}

impl Hooks for Probe {
    fn gate(&mut self, event: Gate) {
        self.gates[self.count] = event;
        self.count += 1;
        if let Gate::Start { id, .. } = event {
            // The hook owns expression, not ForgeNode. Rebind on a real Start,
            // never on Release: the tail still belongs to the old generation.
            self.pitch = None;
            self.sources = Sources::default();
            self.owner = Some(id);
        }
    }

    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        self.sample = inputs[0].sample;
        if let Some(row) = self.chain.at(self.sample) {
            let bent = row.apply(&mut self.sources);
            self.pitch = Some(if self.take == Take::Slide {
                row.base
            } else {
                bent
            });
        } // Hold the last sounding pitch and pressure through B's release.
        // Test-only pressure mapping: the public offset goes through the real
        // matrix and smoother. It is track-wide, not a per-voice Pressure route.
        if self.take == Take::Both {
            inputs[4].offset = 0.5 * f64::from(self.sources.read(Source::Pressure));
        }
    }

    fn oscillators(&mut self, mut frame: VoiceFrame<'_>) -> Stereo {
        assert_eq!(Some(frame.id), self.owner);
        let Some(pitch) = self.pitch else {
            // Only the later, unexpressed A4 uses the node's own pitch.
            assert_eq!(frame.cycles, 440. / 48000.);
            assert_eq!(frame.values[4], 0.25);
            return ().oscillators(frame);
        };
        match self.sample {
            24000 => {
                assert_eq!(pitch, 24.);
                // The real constant-rate glide has already advanced one step.
                assert!(frame.cycles > 32.703_195_662_574_83 / 48000.);
            }
            28800 => assert_eq!(pitch, 27.5),
            31200 => assert_eq!(pitch, 29.25), // A ended at 30000
            33600 => assert_eq!(pitch, 31.),
            36000 if self.take == Take::Both => {
                assert_eq!(self.sources.pressure, 112. / 127.);
                assert!((0.65..0.70).contains(&frame.values[4]));
            }
            54000 if self.take != Take::Slide => {
                assert_eq!(pitch, 30.75);
                assert_eq!(self.sources.bend, -25. / 2400.);
                assert_eq!(self.sources.pressure, 56. / 127.);
            }
            72000 if self.take != Take::Slide => assert_eq!(pitch, 30.5),
            _ => {}
        }
        frame.cycles = 440. * 2f64.powf((pitch - 69.) / 12.) / 48000.;
        ().oscillators(frame)
    }
}

fn probe(bytes: &[u8], take: Take) -> Probe {
    Probe {
        chain: Chain::prepare(bytes, 48000, 0, Mode::Legato).unwrap(),
        take,
        sample: -1,
        gates: [Gate::None; 5],
        count: 0,
        owner: None,
        pitch: None,
        sources: Sources::default(),
    }
}

fn legato_patch() -> Patch {
    let mut patch = Patch::wobble();
    patch.voices.mode = Mode::Legato;
    patch.voices.polyphony = 1;
    patch.voices.glide_s = 0.2;
    patch.voices.constant_rate = true;
    patch.filter_enabled = [false; 2];
    patch.routes.fill(None);
    patch.levels = [0.25, 0.];
    patch.oscillators[0].pos = 1.;
    patch.oscillators[0].detune_cents = 0.;
    patch
}

fn slide_notes() -> [CompiledNote; 2] {
    [(0, 30000, 0, 24, 110), (24000, 72000, 1, 31, 100)].map(|(start, off, lane, key, velocity)| {
        CompiledNote {
            start,
            off,
            lane,
            key,
            velocity,
            note_tick: start / 25,
        }
    })
}

fn render(take: Take, block: usize) -> [Vec<f32>; 2] {
    let mut probe = probe(FIXTURE, take);
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, legato_patch(), &slide_notes()).unwrap();
    let at: Vec<i64> = (0..73000).collect();
    let mut left = vec![0.; at.len()];
    let mut right = vec![0.; at.len()];
    assert_no_alloc(|| {
        for ((times, l), r) in at
            .chunks(block)
            .zip(left.chunks_mut(block))
            .zip(right.chunks_mut(block))
        {
            node.render_with(times, l, r, &mut probe);
        }
    });
    assert_eq!(node.invalid_samples(), 0);
    let [
        Gate::Start { id, .. },
        Gate::Retarget {
            id: next,
            note,
            retrigger: false,
        },
        Gate::Release(end),
        Gate::None,
        Gate::None,
    ] = probe.gates
    else {
        panic!("unexpected legato events: {:?}", probe.gates);
    };
    assert_eq!((next, end, note.lane), (id, id, 1));
    [left, right]
}

#[test]
fn expressive_legato_reaches_stereo_and_is_partition_invariant() {
    let slide = render(Take::Slide, 480);
    let bend = render(Take::Bend, 480);
    let both = render(Take::Both, 1);
    for ch in 0..2 {
        // Isolate the two interventions: pitch stays neutral through the
        // second knot, pressure begins changing just after the retarget.
        assert_eq!(slide[ch][..48001], bend[ch][..48001]);
        assert_eq!(bend[ch][..24001], both[ch][..24001]);
        let energy = |x: &[f32]| x.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
        let reference = energy(&bend[ch][34000..38000]);
        assert!(reference > 0.001);
        assert!(energy(&both[ch][34000..38000]) > 4. * reference);
        // Measure ten periods in the actual PCM after the final pitch knot.
        // MIDI 31 (49.00 Hz) versus 30.5 (47.60 Hz), at 48 kHz.
        for (audio, expected) in [(&slide, 9796_usize), (&bend, 10083), (&both, 10083)] {
            let mut rising = audio[ch][60000..72000]
                .windows(2)
                .enumerate()
                .filter(|(_, w)| w[0] <= 0. && w[1] > 0.)
                .map(|(i, _)| i);
            let first = rising.next().unwrap();
            let span = rising.nth(9).unwrap() - first;
            assert!(span.abs_diff(expected) <= 2, "ten periods: {span} frames");
        }
        assert!(energy(&both[ch][72000..]) > 0.001);
    }
    for block in [64, 480, 4096] {
        let actual = render(Take::Both, block);
        for (expected, output) in both.iter().zip(actual) {
            for (i, (a, b)) in expected.iter().zip(output).enumerate() {
                assert_eq!(a.to_bits(), b.to_bits(), "block {block}, frame {i}");
            }
        }
    }
}

#[test]
fn expressive_release_ends_and_reused_slot_matches_fresh_a4() {
    // End B on a conspicuous pressure plateau instead of fading to zero.
    // The pitch curve already holds -50 cents. C is outside the K4 chain.
    let mut fixture: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
    fixture["midi"]["notes"][1]["pressure"][2] = serde_json::json!({"tick":1200,"value":56});
    let mut probe = probe(&serde_json::to_vec(&fixture).unwrap(), Take::Both);
    let [a, b] = slide_notes();
    let c = CompiledNote {
        start: 78100,
        off: 84100,
        note_tick: 3124,
        lane: 1,
        key: 69,
        velocity: 100,
    };
    let make = |notes: &[CompiledNote]| {
        let mut patch = legato_patch();
        patch.envelopes[0].release_s = 0.125;
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
        ForgeNode::prepare(map, patch, notes).unwrap()
    };
    let mut reused = make(&[a, b, c]);
    let mut fresh = make(&[c]);
    let at: Vec<i64> = (0..90200).collect();
    let mut l = vec![0.; at.len()];
    let mut r = vec![0.; at.len()];
    let mut clean_l = vec![0.; at.len()];
    let mut clean_r = vec![0.; at.len()];
    assert_no_alloc(|| {
        // 125 ms at 48 kHz: release ticks 1..=6000 occupy 72000..=77999.
        reused.render_with(&at[..77999], &mut l[..77999], &mut r[..77999], &mut probe);
        assert!(reused.has_pending_tail());
        assert_eq!(probe.pitch, Some(30.5));
        assert_eq!(probe.sources.bend, -50. / 2400.);
        assert_eq!(probe.sources.pressure, 56. / 127.);
        reused.render_with(
            &at[77999..78000],
            &mut l[77999..78000],
            &mut r[77999..78000],
            &mut probe,
        );
        assert!(!reused.has_pending_tail());
        // No chase, new hook or manual clearing between B and C.
        reused.render_with(&at[78000..], &mut l[78000..], &mut r[78000..], &mut probe);
        // Same absolute clock and oscillator seed, no slide or test injection.
        fresh.render_with(&at, &mut clean_l, &mut clean_r, &mut ());
    });
    let [
        Gate::Start { id, .. },
        Gate::Retarget {
            id: legato,
            retrigger: false,
            ..
        },
        Gate::Release(old),
        Gate::Start {
            id: new,
            note,
            stolen: None,
        },
        Gate::Release(end),
    ] = probe.gates
    else {
        panic!("unexpected lifecycle: {:?}", probe.gates);
    };
    assert_eq!((legato, old), (id, id));
    assert_eq!((new.slot, note.seed.key, end), (id.slot, 69, new));
    assert_ne!(id.generation, new.generation);
    assert_eq!(probe.pitch, None);
    assert_eq!((probe.sources.bend, probe.sources.pressure), (0., 0.));
    for node in [&reused, &fresh] {
        assert!(!node.has_pending_tail());
        assert_eq!(node.invalid_samples(), 0);
    }
    for (audio, reference) in [(&l, &clean_l), (&r, &clean_r)] {
        assert!(audio[76000..77999].iter().any(|x| x.abs() > 0.001));
        assert!(audio[77999..78100].iter().all(|&x| x == 0.));
        assert!(audio[78100..84100].iter().any(|x| x.abs() > 0.001));
        assert!(audio[90099..].iter().all(|&x| x == 0.));
        for i in 78100..at.len() {
            assert_eq!(audio[i].to_bits(), reference[i].to_bits(), "frame {i}");
        }
    }
}

#[test]
fn expressive_chase_respects_half_open_release_across_callback_splits() {
    // Seeking into B one sample before its end must reconstruct its last
    // expression and release exactly once. Starting at or after its off must
    // not reconstruct a tail, even when the previous transport held B.
    for start in [71999, 72000, 72001] {
        for block in [1, 2, 63, 128] {
            let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
            let mut node = ForgeNode::prepare(map, legato_patch(), &slide_notes()).unwrap();
            let mut hook = probe(FIXTURE, Take::Both);
            let times: Vec<i64> = std::iter::once(54000)
                .chain([-1])
                .chain(start..start + 127)
                .collect();
            let mut left = [f32::NAN; 129];
            let mut right = [f32::NAN; 129];
            assert_no_alloc(|| {
                for ((at, l), r) in times
                    .chunks(block)
                    .zip(left.chunks_mut(block))
                    .zip(right.chunks_mut(block))
                {
                    node.render_with(at, l, r, &mut hook);
                }
            });
            assert_eq!(node.invalid_samples(), 0);
            assert!(matches!(hook.gates[0], Gate::Start { note, .. } if note.lane == 1));
            for channel in [&left, &right] {
                assert!(channel.iter().all(|v| v.is_finite()));
                assert_eq!(channel[1], 0.);
            }
            if start == 71999 {
                assert_eq!(hook.count, 3);
                let Gate::Start { id, note, .. } = hook.gates[1] else {
                    panic!("missing chased B");
                };
                assert_eq!((note.lane, note.seed.key), (1, 31));
                assert_eq!(hook.gates[2], Gate::Release(id));
                assert_eq!(hook.pitch, Some(30.5));
                assert_eq!(hook.sources.bend, -50. / 2400.);
                assert!(hook.sources.pressure > 0. && hook.sources.pressure < 0.001);
            } else {
                assert_eq!(hook.count, 1);
                assert!(!node.has_pending_tail());
                assert!(left[2..].iter().chain(&right[2..]).all(|&x| x == 0.));
            }
        }
    }
}

#[test]
fn expressive_backward_seek_rebinds_same_voice_and_matches_fresh_chase() {
    // Observe the existing hook without clearing it. Check the Start itself:
    // controls would otherwise overwrite stale expression on the same sample.
    struct Watch {
        inner: Probe,
        sought: bool,
    }
    impl Hooks for Watch {
        fn seek(&mut self, at: i64) {
            assert!(!self.sought);
            assert_eq!((self.inner.sample, at), (54000, 24000));
            assert_eq!(self.inner.pitch, Some(30.75));
            assert_eq!(self.inner.sources.bend, -25. / 2400.);
            assert_eq!(self.inner.sources.pressure, 56. / 127.);
            self.sought = true;
            self.inner.seek(at);
        }

        fn gate(&mut self, event: Gate) {
            self.inner.gate(event);
            if self.sought
                && let Gate::Start { id, .. } = event
            {
                assert_eq!(self.inner.owner, Some(id));
                assert_eq!(self.inner.pitch, None);
                assert_eq!(self.inner.sources.bend, 0.);
                assert_eq!(self.inner.sources.pressure, 0.);
            }
        }

        fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
            self.inner.controls(inputs);
        }

        fn oscillators(&mut self, frame: VoiceFrame<'_>) -> Stereo {
            if self.sought && self.inner.sample == 24000 {
                assert_eq!(self.inner.pitch, Some(24.));
                assert_eq!(self.inner.sources.bend, 0.);
                assert_eq!(self.inner.sources.pressure, 0.);
                assert_eq!(frame.values[4], 0.25);
            }
            self.inner.oscillators(frame)
        }
    }

    let make = || {
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
        ForgeNode::prepare(map, legato_patch(), &slide_notes()).unwrap()
    };
    let mut reused = make();
    let mut fresh = make();
    let mut watch = Watch {
        inner: probe(FIXTURE, Take::Both),
        sought: false,
    };
    let mut clean = probe(FIXTURE, Take::Both);
    let prefix: Vec<i64> = (0..=54000).collect();
    // A rolling jump fades from the previous output. Stop both transports
    // first so both chases fade from silence, without replacing either hook.
    let replay: Vec<i64> = std::iter::once(-1).chain(24000..=54000).collect();
    let mut l = vec![0.; prefix.len()];
    let mut r = vec![0.; prefix.len()];
    let mut clean_l = vec![0.; replay.len()];
    let mut clean_r = vec![0.; replay.len()];
    assert_no_alloc(|| {
        reused.render_with(&prefix, &mut l, &mut r, &mut watch);
        reused.render_with(
            &replay,
            &mut l[..replay.len()],
            &mut r[..replay.len()],
            &mut watch,
        );
        fresh.render_with(&replay, &mut clean_l, &mut clean_r, &mut clean);
    });
    assert!(watch.sought);
    let [
        Gate::Start {
            id,
            note: a,
            stolen: None,
        },
        Gate::Retarget {
            id: next,
            note: b,
            retrigger: false,
        },
        Gate::None,
        Gate::None,
        Gate::None,
    ] = clean.gates
    else {
        panic!("unexpected chase: {:?}", clean.gates);
    };
    assert_eq!((a.lane, a.seed.key, b.lane, b.seed.key), (0, 24, 1, 31));
    assert_eq!(id, next);
    // Chase rebuilds Voices, so even the generation can repeat. The held A
    // and the real B edge must each be delivered exactly once on replay.
    assert_eq!(watch.inner.count, 4);
    assert_eq!(&watch.inner.gates[..2], &clean.gates[..2]);
    assert_eq!(&watch.inner.gates[2..4], &clean.gates[..2]);
    for hook in [&watch.inner, &clean] {
        assert_eq!(hook.owner, Some(id));
        assert_eq!(hook.pitch, Some(30.75));
        assert_eq!(hook.sources.pressure, 56. / 127.);
    }
    assert_eq!((reused.invalid_samples(), fresh.invalid_samples()), (0, 0));
    for (audio, reference) in [(&l, &clean_l), (&r, &clean_r)] {
        assert_eq!(reference[0], 0.);
        assert!(reference[1..].iter().any(|x| x.abs() > 0.001));
        for (i, expected) in reference.iter().enumerate() {
            assert_eq!(
                audio[i].to_bits(),
                expected.to_bits(),
                "position {}",
                replay[i]
            );
        }
    }
}
