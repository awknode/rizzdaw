//! V12: exercise the stored patch itself, without a preset-aware renderer.
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::presets::{ALL, find};
use rizz_engine::{
    alloc_guard,
    analysis::{spectral, wobble},
    forge_node::ForgeNode,
    forge_patch::RecipeBanks,
    forge_score::CompiledNote,
};
use serde_json::{Value, json};

#[global_allocator]
static ALLOC: alloc_guard::CountingAllocator = alloc_guard::CountingAllocator;
const RATE: u32 = 48000;
const J1: &str = "Wobble 1/8T";

#[test]
fn defaults_and_macro_bindings() {
    let original = rizzdaw_cli::forge_edit::patch(None, &json!({"preset":J1})).unwrap();
    let parse = |s: &str| serde_json::from_str::<Value>(s).unwrap();
    assert_eq!(parse(&original), parse(&find(J1).unwrap().patch_json()));
    let mut banks = RecipeBanks::default();
    for p in ALL {
        banks
            .bind(&p.patch_json())
            .unwrap_or_else(|e| panic!("{}: {e}", p.name));
        if !p.has_macros() {
            continue;
        }
        for (knob, division) in [
            (0., "1/4"),
            (0.249, "1/4"),
            (0.25, "1/8"),
            (0.5, "1/8T"),
            (0.75, "1/16"),
            (1., "1/16"),
        ] {
            let raw = p
                .with_macros([Some(knob), Some(0.75), Some(0.25), Some(0.625)])
                .unwrap();
            assert_eq!(parse(&raw)["set"]["lfo1.sync"], division);
            let patch = banks.bind(&raw).unwrap();
            assert!(patch.patterns[0].is_none());
            assert_eq!(patch.routes[0].as_ref().unwrap().depth, 0.375);
            assert_eq!(patch.filters[0].drive_db, 4.5);
            assert_eq!(patch.oscillators[0].pos, 0.625);
        }
    }
}

fn edge(beat: usize, bpm: f64) -> usize {
    (beat as f64 * 60. * f64::from(RATE) / bpm).round() as usize
}

fn render(
    banks: &mut RecipeBanks,
    raw: &str,
    key: u8,
    bpm: f64,
    bars: usize,
    block: usize,
) -> [Vec<f32>; 2] {
    let n = edge(4 * bars, bpm);
    let map = ConstantTempoMap::new(TempoBpm::new(bpm).unwrap(), RATE).unwrap();
    let note = CompiledNote {
        start: 0,
        off: n as i64,
        lane: 0,
        note_tick: 0,
        key,
        velocity: 100,
    };
    let mut node = ForgeNode::prepare(map, banks.bind(raw).unwrap(), &[note]).unwrap();
    let positions: Vec<_> = (0..n as i64).collect();
    let (mut left, mut right) = (vec![0.; n], vec![0.; n]);
    alloc_guard::assert_no_alloc(|| {
        for ((at, l), r) in positions
            .chunks(block)
            .zip(left.chunks_mut(block))
            .zip(right.chunks_mut(block))
        {
            node.render(at, l, r);
        }
    });
    [left, right]
}

fn peak(pcm: &[Vec<f32>; 2]) -> f32 {
    assert!(pcm.iter().flatten().all(|x| x.is_finite()));
    pcm.iter().flatten().fold(0_f32, |m, x| m.max(x.abs()))
}

#[test]
#[ignore = "384 one-bar live renders; run in release"]
fn factory_range() {
    let mut banks = RecipeBanks::default();
    let mut min = 1_f32;
    let mut max = 0_f32;
    let mut count = 0;
    for p in ALL {
        for key in [24, 48, 72] {
            let pcm = render(&mut banks, &p.patch_json(), key, 140., 1, 480);
            let amplitude = peak(&pcm);
            assert!(
                amplitude < 1.
                    && pcm
                        .iter()
                        .all(|ch| ch.iter().filter(|x| x.abs() > 1e-5).count() > 480),
                "{} key {key}: {amplitude}",
                p.name
            );
            min = min.min(amplitude);
            max = max.max(amplitude);
            count += 1;
        }
    }
    assert_eq!(count, 384);
    println!("C1/C3/C5 140 BPM: {count} stereo bars; peak range {min:.8}..{max:.8}");
}

#[test]
#[ignore = "A3 on sustained C1, M7 beat slices and J1 partition check"]
fn listen() {
    let mut banks = RecipeBanks::default();
    let mut failures = Vec::new();
    for p in ALL.iter().filter(|p| p.bank == "Wobble") {
        let raw = p.patch_json();
        let pattern = p.rates.len() > 1;
        if pattern {
            assert_eq!(p.rates, ["1/4", "1/8", "1/8T", "1/16"]);
        }
        for bpm in [140., 150.] {
            if bpm == 150. && p.name != J1 && !pattern {
                continue;
            }
            let pcm = render(&mut banks, &raw, 24, bpm, 8, 512);
            let db = 20. * peak(&pcm).log10();
            let mono: Vec<_> = pcm[0]
                .iter()
                .zip(&pcm[1])
                .map(|(&l, &r)| (f64::from(l) + f64::from(r)) * 0.5)
                .collect();
            let report = spectral::analyze(&mono, RATE, 0..mono.len(), Some(bpm)).unwrap();
            // J1 has its own prescribed A3 band (listen-design, A3) and
            // stricter rate tolerance. Report the other stream independently:
            // on the wide sweep it can legitimately return low confidence.
            if p.name == J1 {
                assert_eq!(p.rates, ["1/8T"]);
                let general: Vec<_> = report.frames.iter().map(|f| f.wobble_dbfs).collect();
                println!(
                    "J1 {bpm} BPM 150–2000 Hz diagnostic {:?}",
                    wobble::detect(&general, bpm)
                );
            }
            for (i, &division) in p.rates.iter().enumerate() {
                // Second cycle, sustained C1, absolute rounded beat boundaries.
                let window = if pattern {
                    edge(4 + i, bpm)..edge(5 + i, bpm)
                } else {
                    0..mono.len()
                };
                let envelope: Vec<_> = report
                    .frames
                    .iter()
                    .filter(|f| window.contains(&(f.at_sample as usize)))
                    .map(|f| {
                        if p.name == J1 {
                            f.journey_dbfs
                        } else {
                            f.wobble_dbfs
                        }
                    })
                    .collect();
                let m = wobble::detect(&envelope, bpm);
                let expected = bpm / 60.
                    * match division {
                        "1/4" => 1.,
                        "1/8" => 2.,
                        "1/8T" => 3.,
                        "1/16" => 4.,
                        _ => panic!("unknown division"),
                    };
                let line = format!(
                    "A3 {} {bpm} BPM #{} {division} expected {expected:.6} Hz: {m:?}",
                    p.name,
                    i + 1
                );
                println!("{line}");
                if p.name == J1 {
                    println!("J1 {bpm} BPM peak {db:.5} dBFS");
                    assert!(m.rate_hz.is_some_and(|x| (x / expected - 1.).abs() <= 0.02));
                    assert!(m.peak_to_trough_db >= 12. && db <= -0.3);
                }
                if m.division != division
                    || !m.rate_hz.is_some_and(|x| (x / expected - 1.).abs() <= 0.03)
                {
                    failures.push(line);
                }
            }
            if p.name == J1 {
                for block in [64, 256, 480, 4096] {
                    let other = render(&mut banks, &raw, 24, bpm, 8, block);
                    assert!(
                        pcm.iter()
                            .flatten()
                            .zip(other.iter().flatten())
                            .all(|(a, b)| a.to_bits() == b.to_bits()),
                        "{bpm} block {block}"
                    );
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
