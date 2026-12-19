//! Offline expressive and high-resonance derivatives. Factory recipes stay immutable.
#[path = "lab/performance.rs"]
mod performance;
#[path = "lab/portable.rs"]
mod portable;
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::{
    matrix::{Route, Source},
    params::V1,
    presets,
    voice::Mode,
};
use rizz_engine::{alloc_guard, forge_node::ForgeNode, forge_patch::RecipeBanks};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;
#[derive(Default)]
struct Trace(usize);
impl Trace {
    fn measure(&mut self, _: usize, f: impl FnOnce()) {
        alloc_guard::assert_no_alloc(f);
        self.0 += 1;
    }
}

fn run(
    banks: &mut RecipeBanks,
    index: usize,
    fixture: &str,
    variant: &str,
    block: usize,
) -> blake3::Hash {
    let hz = 48000;
    let preset = &presets::ALL[index];
    let mut patch = banks.bind(&preset.patch_json()).unwrap();
    if variant != "factory" {
        patch.oscillators[0].unison = 4;
        patch.oscillators[0].detune_cents = 15.;
        patch.oscillators[0].spread = 0.75;
        *patch.routes.iter_mut().find(|r| r.is_none()).unwrap() = Some(Route {
            source: Source::Velocity,
            via: None,
            dest: V1::destination("osc1.pos").unwrap(),
            depth: 0.45,
        });
        if variant == "steal" {
            patch.voices.mode = Mode::Poly;
            patch.voices.polyphony = 4;
        }
        if matches!(variant, "q85" | "q100") {
            let f = &mut patch.filters[0];
            f.resonance = if variant == "q85" { 0.85 } else { 1. };
            f.cascade = true;
            f.cutoff_hz = 440.;
        }
    }
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, hz).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let mut trace = Trace::default();
    let (l, r) = performance::performance(&mut node, hz, block, fixture, &mut trace);
    let mut digest = blake3::Hasher::new();
    let mut peak = 0_f32;
    let mut step = 0_f32;
    let mut overs = 0;
    let mut sum = 0.;
    let mut previous = [0.; 2];
    for (&x, &y) in l.iter().zip(&r) {
        for (ch, v) in [x, y].into_iter().enumerate() {
            assert!(v.is_finite());
            peak = peak.max(v.abs());
            step = step.max((v - previous[ch]).abs());
            previous[ch] = v;
            overs += usize::from(v.abs() > 1.);
            sum += f64::from(v).powi(2);
            digest.update(&v.to_le_bytes());
        }
    }
    let hash = digest.finalize();
    let pending = node.has_pending_tail();
    let mut extra = 0;
    let mut left = [0.; 512];
    let mut right = left;
    let mut positions = [0; 512];
    // Follow the actual instrument beyond the scored rest. Never cut a slow
    // release just to make the metric look better.
    while node.has_pending_tail() && extra < 12 * hz as usize {
        for (i, t) in positions.iter_mut().enumerate() {
            *t = (l.len() + extra + i) as i64;
        }
        trace.measure(512, || {
            node.render_live(&positions, &[], &mut left, &mut right, &mut ())
        });
        assert!(left.iter().chain(&right).all(|v| v.is_finite()));
        extra += 512;
    }
    assert_eq!(node.invalid_samples(), 0);
    assert!(
        !node.has_pending_tail(),
        "{index} {fixture} {variant} tail pending"
    );
    let rms = (sum / (2 * l.len()) as f64).sqrt();
    println!(
        "{index},{fixture},{variant},{block},{peak},{rms},{step},{overs},{pending},{extra},{},{hash}",
        trace.0
    );
    hash
}

fn main() {
    assert!(alloc_guard::is_installed());
    assert_eq!(presets::ALL.len(), 128);
    let mut banks = RecipeBanks::default();
    println!(
        "program,fixture,variant,block,peak,rms,step,overs,pending,extra_frames,callbacks,pcm"
    );
    for i in 0..128 {
        run(&mut banks, i, "arrangement", "factory", 127);
    }
    for i in [0, 17, 32, 56, 66, 87, 97, 126] {
        for (fixture, variant) in [
            ("dense", "factory"),
            ("dense", "steal"),
            ("arrangement", "velocity"),
            ("arrangement", "q85"),
            ("arrangement", "q100"),
            ("pedal", "steal"),
            ("legato", "velocity"),
        ] {
            let a = run(&mut banks, i, fixture, variant, 127);
            let b = run(&mut banks, i, fixture, variant, 511);
            assert_eq!(a, b, "{i} {fixture} {variant}");
        }
    }
}
