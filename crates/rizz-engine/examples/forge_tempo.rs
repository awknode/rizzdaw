//! Compare the onset of note-synced modulation at the same project beat
//! reached through different tempo histories. No host or file IO needed.
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::{
    forge::lfo::{Origin, Rate, Shape},
    motion::division::{Division, Feel},
};
use rizz_engine::forge_node::{ForgeNode, LiveEvent, LiveGate, Patch};

fn onset(bpm: f64, anchor: i64) -> Option<i64> {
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

fn main() {
    for bpm in [120., 90., 60.] {
        let constant = onset(bpm, (48000. * 60. / bpm).round() as i64);
        let changed = onset(bpm, 24000);
        println!(
            "{bpm} BPM: first cutoff change (frames) constant={constant:?} after 120={changed:?}"
        );
    }
}
