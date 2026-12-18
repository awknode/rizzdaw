//! Compare the onset of note-synced modulation at the same project beat
//! reached through different tempo histories. No host or file IO needed.
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::{
    forge::lfo::{Origin, Rate, Shape},
    motion::division::{Division, Feel},
};
use rizz_engine::forge_node::{ForgeNode, LiveEvent, LiveGate, Patch};

fn instrument(bpm: f64, anchor: i64) -> (ForgeNode, f32) {
    let mut patch = Patch::wobble();
    let base = patch.filters[0].cutoff_hz;
    patch.global[0] = false;
    let lfo = &mut patch.lfos[0];
    lfo.shape = Shape::Square;
    lfo.rate = Rate::Sync(Division::new(4, Feel::Straight).unwrap());
    lfo.origin = Origin::Note;
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    node.set_live_transport(120., 0, 0.);
    node.set_live_transport(bpm, anchor, 1.);
    (node, base)
}

fn onset(bpm: f64, anchor: i64) -> Option<i64> {
    let (mut node, base) = instrument(bpm, anchor);
    let on = [LiveEvent {
        sample: 0,
        gate: LiveGate::NoteOn {
            lane: 0,
            key: 60,
            velocity: 1.,
        },
    }];
    (0..48000).find(|&i| {
        let events = if i == 0 { &on[..] } else { &[] };
        node.render_live(&[anchor + i], events, &mut [0.], &mut [0.], &mut ());
        (node.cutoff_hz(0) - base).abs() > 0.01
    })
}

// Play a note on each quarter after 120 -> 60 BPM. The same zero-delay
// square should open the filter immediately on every attack.
fn phrase(path: std::ffi::OsString) -> hound::Result<()> {
    let mut wav = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    let (mut node, _) = instrument(60., 24000);
    for (i, key) in [48, 55, 60, 63, 58, 55, 51, 48, 50, 55, 51, 48]
        .into_iter()
        .enumerate()
    {
        let start = 24000 + i as i64 * 48000;
        let events = [
            LiveEvent {
                sample: 0,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key,
                    velocity: 0.85,
                },
            },
            LiveEvent {
                sample: 36000,
                gate: LiveGate::NoteOff { lane: 0 },
            },
        ];
        let (mut left, mut right) = (vec![0.; 48000], vec![0.; 48000]);
        let positions: Vec<_> = (start..start + 48000).collect();
        node.render_live(&positions, &events, &mut left, &mut right, &mut ());
        for (l, r) in left.into_iter().zip(right) {
            wav.write_sample(l)?;
            wav.write_sample(r)?;
        }
    }
    assert_eq!(node.invalid_samples(), 0);
    wav.finalize()
}

fn main() {
    if let Some(path) = std::env::args_os().nth(1) {
        phrase(path).unwrap();
    }
    for bpm in [120., 90., 60.] {
        let constant = onset(bpm, (48000. * 60. / bpm).round() as i64);
        let changed = onset(bpm, 24000);
        println!(
            "{bpm} BPM: first cutoff change (frames) constant={constant:?} after 120={changed:?}"
        );
    }
}
