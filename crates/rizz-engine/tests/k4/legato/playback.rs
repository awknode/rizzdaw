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
    gates: [Gate; 3],
    count: usize,
    owner: Option<VoiceId>,
    pitch: f64,
    sources: Sources,
}

impl Hooks for Probe {
    fn gate(&mut self, event: Gate) {
        self.gates[self.count] = event;
        self.count += 1;
        if let Gate::Start { id, .. } = event {
            self.owner = Some(id);
        }
    }

    fn controls(&mut self, inputs: &mut [TrackInput; CONTROLS]) {
        self.sample = inputs[0].sample;
        if let Some(row) = self.chain.at(self.sample) {
            let bent = row.apply(&mut self.sources);
            self.pitch = if self.take == Take::Slide {
                row.base
            } else {
                bent
            };
        } // Hold the last sounding pitch and pressure through B's release.
        // Test-only pressure mapping: the public offset goes through the real
        // matrix and smoother. It is track-wide, not a per-voice Pressure route.
        if self.take == Take::Both {
            inputs[4].offset = 0.5 * f64::from(self.sources.read(Source::Pressure));
        }
    }

    fn oscillators(&mut self, mut frame: VoiceFrame<'_>) -> Stereo {
        assert_eq!(Some(frame.id), self.owner);
        match self.sample {
            24000 => {
                assert_eq!(self.pitch, 24.);
                // The real constant-rate glide has already advanced one step.
                assert!(frame.cycles > 32.703_195_662_574_83 / 48000.);
            }
            28800 => assert_eq!(self.pitch, 27.5),
            31200 => assert_eq!(self.pitch, 29.25), // A ended at 30000
            33600 => assert_eq!(self.pitch, 31.),
            36000 if self.take == Take::Both => {
                assert_eq!(self.sources.pressure, 112. / 127.);
                assert!((0.65..0.70).contains(&frame.values[4]));
            }
            54000 if self.take != Take::Slide => {
                assert_eq!(self.pitch, 30.75);
                assert_eq!(self.sources.bend, -25. / 2400.);
                assert_eq!(self.sources.pressure, 56. / 127.);
            }
            72000 if self.take != Take::Slide => assert_eq!(self.pitch, 30.5),
            _ => {}
        }
        frame.cycles = 440. * 2f64.powf((self.pitch - 69.) / 12.) / 48000.;
        ().oscillators(frame)
    }
}

fn render(take: Take, block: usize) -> [Vec<f32>; 2] {
    let mut probe = Probe {
        chain: Chain::prepare(FIXTURE, 48000, 0, Mode::Legato).unwrap(),
        take,
        sample: -1,
        gates: [Gate::None; 3],
        count: 0,
        owner: None,
        pitch: 0.,
        sources: Sources::default(),
    };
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
    let notes = [(0, 30000, 0, 24, 110), (24000, 72000, 1, 31, 100)].map(
        |(start, off, lane, key, velocity)| CompiledNote {
            start,
            off,
            lane,
            key,
            velocity,
            note_tick: start / 25,
        },
    );
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &notes).unwrap();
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
