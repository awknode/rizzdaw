//! Run the release test `j1_focus` with --ignored --nocapture --test-threads=1.
//! Same direct timer as forge-profile, excluded from ordinary binaries.
use super::*;

#[derive(Clone, Copy)]
enum Motion {
    Sweep,
    Fixed,
    ZeroDepth,
}

#[test]
#[ignore = "manual J1 direct synthesis attribution; release only"]
fn j1_focus() -> Result<()> {
    use Motion::*;
    ensure!(!cfg!(debug_assertions), "use --release");
    let doc = document(J1)?;
    let track = &doc.tracks()[0];
    let slot = track.native_instrument().ok_or_else(|| anyhow!("no J1"))?;
    let map = ConstantTempoMap::new(doc.tempo(), RATE)?;
    let score = forge_score::read(&doc, track, slot.id, &map, &mut BTreeSet::new())
        .map_err(|e| anyhow!(e))?;
    ensure!(score.notes.len() == 4 && score.notes.iter().all(|n| n.start == 0 && n.off == FRAMES));
    let mut banks = RecipeBanks::default();
    // Label, held notes, cutoff route, ZDF enabled, second Basic carrier audible.
    const CASES: [(&str, usize, Motion, bool, bool); 9] = [
        ("J1", 4, Sweep, true, false),
        ("sweep", 4, Sweep, false, false),
        ("fixed_zdf", 4, Fixed, true, false),
        ("fixed", 4, Fixed, false, false),
        ("zero", 4, ZeroDepth, false, false),
        ("twin", 4, Fixed, false, true),
        ("one_fixed", 1, Fixed, false, false),
        ("one_sweep", 1, Sweep, false, false),
        ("one_J1", 1, Sweep, true, false),
    ];
    let mut hashes = [None; CASES.len()];
    let mut rows = [[0.; CASES.len()]; CASES.len()];
    for (pass, row) in rows.iter_mut().enumerate() {
        let mut cutoff = [0.; CASES.len()];
        // Each case occupies each order position once. Prepare outside timing.
        for i in (0..CASES.len()).cycle().skip(pass).take(CASES.len()) {
            let (name, voices, motion, filter, twin) = CASES[i];
            let mut patch = banks.bind(&slot.patch_json).map_err(anyhow::Error::msg)?;
            ensure!(patch.filter_enabled == [true, false] && patch.levels == [0.45, 0.]);
            ensure!(patch.routes.iter().flatten().count() == 1 && patch.global[0]);
            match motion {
                Sweep => (),
                Fixed => patch.routes.fill(None),
                ZeroDepth => patch.routes.iter_mut().flatten().for_each(|r| r.depth = 0.),
            }
            patch.filter_enabled[0] = filter;
            if twin {
                patch.oscillators[1] = patch.oscillators[0];
                patch.levels[1] = patch.levels[0];
            }
            let mut node = ForgeNode::prepare(map, patch, &score.notes[..voices])
                .map_err(|e| anyhow!("{e:?}"))?;
            let (ms, audio) = render(std::slice::from_mut(&mut node), WARM, CALLS)?;
            row[i] = ms * 1000.;
            ensure!(*hashes[i].get_or_insert(audio) == audio, "unstable {name}");
            // Check that bypass did not also eliminate cutoff processing.
            let hz = node.cutoff_hz(0);
            ensure!((20.0..=20000.0).contains(&hz));
            ensure!((1..voices).all(|v| node.cutoff_hz(v) == hz));
            cutoff[i] = hz;
            println!(
                "focus pass={pass} case={name} us_per_block={:.4} final_hz={hz} stereo={audio}",
                row[i]
            );
        }
        ensure!(cutoff[0] == cutoff[1] && cutoff[1] != cutoff[3]);
        ensure!(cutoff[2] == cutoff[3] && cutoff[3] == cutoff[4]);
    }
    // Moving a bypassed filter must be inaudible, but not a live one.
    ensure!(hashes[1] == hashes[3] && hashes[3] == hashes[4] && hashes[6] == hashes[7]);
    ensure!(hashes[0] != hashes[2] && hashes[0] != hashes[1] && hashes[3] != hashes[5]);
    let report = |label: &str, metric: fn(&[f64; CASES.len()]) -> f64| {
        let mut values = rows.map(|row| metric(&row));
        values.sort_by(f64::total_cmp);
        println!(
            "focus {label} median_us={:.4} min_us={:.4} max_us={:.4}",
            values[values.len() / 2],
            values[0],
            values[values.len() - 1]
        );
    };
    // Paired marginal costs, not additive CPU shares. Keep negative deltas.
    report("J1", |r| r[0]);
    report("moving_zdf", |r| r[0] - r[1]);
    report("fixed_zdf", |r| r[2] - r[3]);
    report("zdf_motion_interaction", |r| (r[0] - r[1]) - (r[2] - r[3]));
    report("modulation", |r| r[1] - r[3]);
    report("lfo_route", |r| r[4] - r[3]);
    report("target_ramps", |r| r[1] - r[4]);
    report("four_extra_carriers", |r| r[5] - r[3]);
    report("per_added_fixed_voice", |r| (r[3] - r[6]) / 3.);
    report("per_added_sweep_control", |r| {
        ((r[1] - r[3]) - (r[7] - r[6])) / 3.
    });
    report("per_added_J1_voice", |r| (r[0] - r[8]) / 3.);
    Ok(())
}
