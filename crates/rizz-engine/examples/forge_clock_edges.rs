//! Exact-sample live clock comparison. No patch or project writes.
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::{
    forge::lfo::{Origin, Rate, Shape},
    motion::division::{Division, Feel},
};
use rizz_engine::forge_node::{ForgeNode, LiveEvent, LiveGate, Patch};

fn main() {
    println!("case,start,onset,hash,cutoff_hash");
    for (name, hz, at, tempo, beat) in [
        ("tie_zero", 44100, 367, 120., 16. / 960.),
        ("tie_95", 44100, 367, 120., 16. / 960.),
        ("tie_106", 44100, 367, 120., 16. / 960.),
        ("steady", 48000, 24000, 120., 1.),
        ("slow", 48000, 24000, 60., 1.),
        ("seek", 48000, 24000, 120., 4.),
        ("explicit", 48000, 48000, 60., 2.),
        ("tempo_only", 48000, 48000, 60., 2.),
        ("reacquired", 48000, 48000, 60., 2.),
        ("invalid_ppq", 48000, 48000, 60., 2.),
    ] {
        let mut patch = Patch::wobble();
        let base = patch.filters[0].cutoff_hz;
        patch.global[0] = false;
        let lfo = &mut patch.lfos[0];
        lfo.shape = Shape::Square;
        lfo.origin = Origin::Note;
        lfo.rate = Rate::Sync(Division::new(4, Feel::Straight).unwrap());
        let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), hz).unwrap();
        let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
        match name {
            "tie_zero" => node.set_live_transport(120., 0, 0.),
            "tie_95" => node.set_live_transport(120., 95, 95. * 120. / (60. * 44100.)),
            "tie_106" => node.set_live_transport(120., 106, 106. * (120. / (60. * 44100.))),
            _ => {
                node.set_live_transport(120., 24000, 1.);
                match name {
                    "tempo_only" => node.set_live_tempo(tempo),
                    "reacquired" => {
                        node.set_live_tempo(tempo);
                        node.set_live_transport(tempo, at, beat);
                    }
                    "invalid_ppq" => node.set_live_transport(tempo, at, f64::NAN),
                    _ => node.set_live_transport(tempo, at, beat),
                }
            }
        }
        let note = [LiveEvent {
            sample: 0,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 0.8,
            },
        }];
        let mut first = None;
        let mut audio = blake3::Hasher::new();
        let mut values = blake3::Hasher::new();
        let mut peak = 0f32;
        for i in 0..26000 {
            let mut left = [0.];
            let mut right = [0.];
            node.render_live(
                &[at + i],
                if i == 0 { &note } else { &[] },
                &mut left,
                &mut right,
                &mut (),
            );
            let cutoff = node.cutoff_hz(0);
            if (cutoff - base).abs() > 0.01 {
                first.get_or_insert(at + i);
            }
            values.update(&cutoff.to_le_bytes());
            for x in [left[0], right[0]] {
                assert!(x.is_finite());
                peak = peak.max(x.abs());
                audio.update(&x.to_le_bytes());
            }
        }
        assert_eq!(node.invalid_samples(), 0);
        assert!(peak > 0.);
        println!(
            "{name},{at},{},{},{}",
            first.unwrap_or(-1),
            audio.finalize(),
            values.finalize()
        );
    }
}
