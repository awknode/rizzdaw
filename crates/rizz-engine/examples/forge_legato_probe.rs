//! Offline gain isolation: equal pitch, unity envelope, no filter, no oscillator phase.
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::voice::Mode;
use rizz_engine::forge_node::{ForgeNode, Hooks, LiveEvent, LiveGate, Patch, Stereo, VoiceFrame};

struct Constant;
impl Hooks for Constant {
    fn oscillators(&mut self, _: VoiceFrame<'_>) -> Stereo {
        [1.; 2]
    }
}

fn probe(block: usize, velocity: f32) -> Vec<f32> {
    let mut patch = Patch::wobble();
    patch.voices.mode = Mode::Legato;
    patch.filter_enabled.fill(false);
    patch.routes.fill(None);
    patch.envelopes[0].attack_s = 0.;
    patch.envelopes[0].sustain = 1.;
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let notes = [
        (
            0,
            LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 1.,
            },
        ),
        (
            512,
            LiveGate::NoteOn {
                lane: 1,
                key: 60,
                velocity,
            },
        ),
        (1024, LiveGate::NoteOff { lane: 1 }),
        (1536, LiveGate::NoteOff { lane: 0 }),
    ];
    let positions: Vec<i64> = (0..2048).collect();
    let mut left = vec![0.; positions.len()];
    let mut right = left.clone();
    for (i, times) in positions.chunks(block).enumerate() {
        let start = i * block;
        let range = start..start + times.len();
        let events: Vec<_> = notes
            .iter()
            .filter(|(frame, _)| range.contains(frame))
            .map(|&(frame, gate)| LiveEvent {
                sample: (frame - start) as u32,
                gate,
            })
            .collect();
        node.render_live(
            times,
            &events,
            &mut left[range.clone()],
            &mut right[range],
            &mut Constant,
        );
    }
    assert_eq!(node.invalid_samples(), 0);
    assert_eq!(left, right);
    left
}

fn main() {
    println!("velocity,frame,prior,current,step");
    for velocity in [1., 0.125] {
        let samples = probe(64, velocity);
        assert_eq!(probe(257, velocity), samples);
        assert!(samples[511] > 0.);
        for at in [512, 1024] {
            let before = samples[at - 1];
            let now = samples[at];
            println!("{velocity},{at},{before},{now},{}", now - before);
            if velocity == 1. {
                assert_eq!(before, now);
            }
        }
    }
}
