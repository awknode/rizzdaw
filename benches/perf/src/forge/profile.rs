//! From the repository root:
//! `cargo run --release --locked --manifest-path benches/perf/Cargo.toml -- forge-profile`
//! Diagnostic only. Keep `forge` as the independent acceptance invocation.
//! Deltas include engine overhead and scheduling noise; negative values are retained.
use super::*;
mod banks;

const WARM: usize = 32;
const CALLS: usize = 600;
const PASSES: usize = 3;

#[derive(Clone, Copy)]
enum Chain {
    Dry,
    Shaper,
    Squash,
    Both,
}

impl Chain {
    fn offsets(self) -> &'static [u128] {
        match self {
            Self::Dry => &[],
            Self::Shaper => &[4],
            Self::Squash => &[5],
            Self::Both => &[4, 5],
        }
    }

    fn check(self, plan: &RenderPlan) -> Result<()> {
        Fixture {
            effects: false,
            ..HEAVY
        }
        .check(plan)?;
        for lane in 0..HEAVY.tracks {
            for offset in [4, 5] {
                let id = DeviceId::from_u128(identity(lane) + offset);
                if self.offsets().contains(&offset) {
                    ensure!(
                        plan.device_available(id) == Some(true)
                            && plan.device_nonfinite_count(id) == Some(0),
                        "insert {offset} on lane {lane}"
                    );
                } else {
                    ensure!(plan.device_available(id).is_none(), "unexpected insert");
                }
            }
        }
        Ok(())
    }

    fn measure(self, warm: usize, calls: usize) -> Result<Cost> {
        if matches!(self, Self::Both) {
            return measure(HEAVY, warm, calls);
        }
        // Remove only the unselected slots. Keep original IDs, order, saved
        // patches, production defaults and the per-track factory lifetime.
        let doc = document(HEAVY)?;
        let tracks = doc
            .tracks()
            .iter()
            .enumerate()
            .map(|(lane, track)| {
                let devices = track
                    .devices()
                    .iter()
                    .filter(|slot| {
                        self.offsets()
                            .iter()
                            .any(|&n| slot.id() == DeviceId::from_u128(identity(lane) + n))
                    })
                    .cloned()
                    .collect();
                Arc::new(track.as_ref().clone().with_devices(devices))
            })
            .collect();
        let doc = doc.with_tracks(tracks);
        measure_with(
            HEAVY,
            warm,
            calls,
            || {
                let plan = compile(&doc, &HEAVY, &HEAVY, &NoPlugins, CONFIG)?;
                ensure!(plan.report().is_clean(), "{:?}", plan.report());
                self.check(&plan)?;
                Ok(Arc::new(plan))
            },
            |plan| self.check(plan),
        )
        .map(|(cost, _)| cost)
    }
}

fn median(mut values: [f64; PASSES]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[PASSES / 2]
}

fn offline_ms(c: &Cost) -> f64 {
    1000. * BLOCK as f64 / f64::from(RATE) / c.offline_x
}

fn engines() -> Result<[f64; PASSES]> {
    let cases = [Chain::Dry, Chain::Shaper, Chain::Squash, Chain::Both];
    let names = ["dry", "shaper", "squash", "chain", "J1"];
    let mut rows: [Vec<Cost>; 5] = std::array::from_fn(|_| Vec::new());
    for pass in 0..PASSES {
        for i in (0..names.len()).cycle().skip(pass).take(names.len()) {
            let c = match cases.get(i) {
                Some(chain) => chain.measure(WARM, CALLS)?,
                None => measure(J1, WARM, CALLS)?,
            };
            println!(
                "engine pass={} case={} offline_x={:.3} mean_ms={:.6} max_ms={:.6} core_pct={:.3}",
                pass + 1,
                names[i],
                c.offline_x,
                c.mean_ms,
                c.max_ms,
                c.core_pct
            );
            rows[i].push(c);
        }
    }
    for (name, row) in names.iter().zip(&rows) {
        println!(
            "summary engine={name} median_offline_x={:.3} median_mean_ms={:.6} worst_ms={:.6}",
            median(std::array::from_fn(|p| row[p].offline_x)),
            median(std::array::from_fn(|p| row[p].mean_ms)),
            row.iter().map(|c| c.max_ms).fold(0., f64::max)
        );
    }
    // Compute paired differences in time, never subtract throughput ratios.
    for (label, a, b) in [
        ("shaper-dry", 1, 0),
        ("squash-dry", 2, 0),
        ("chain-dry", 3, 0),
        ("chain-shaper", 3, 1),
        ("chain-squash", 3, 2),
    ] {
        let delta = |metric: fn(&Cost) -> f64| {
            median(std::array::from_fn(|p| {
                metric(&rows[a][p]) - metric(&rows[b][p])
            }))
        };
        println!(
            "summary heavy_delta={label} median_offline_ms_per_block={:.6} median_callback_ms_per_block={:.6} callback_us_per_track={:.3}",
            delta(offline_ms),
            delta(|c| c.mean_ms),
            delta(|c| c.mean_ms) * 1000. / HEAVY.tracks as f64
        );
    }
    Ok(std::array::from_fn(|p| offline_ms(&rows[4][p])))
}

pub(crate) fn run() -> Result<()> {
    println!(
        "forge-profile diagnostic rate={RATE} block={BLOCK} warm={WARM} calls={CALLS} passes={PASSES} debug={}",
        cfg!(debug_assertions)
    );
    banks::run(engines()?)
}

#[test]
fn isolated_inserts_retain_live_heavy_tracks_and_offline_parity() -> Result<()> {
    for chain in [Chain::Dry, Chain::Shaper, Chain::Squash] {
        chain.measure(8, 8)?;
    }
    Ok(())
}
