//! Time the public node directly with precomputed positions. Independent Basic
//! vs shared Basic isolates table locality with identical audio. Distinct also
//! changes waveform contents. None of these timings measure hardware misses.
use super::*;
use rizz_core::ConstantTempoMap;
use rizz_engine::forge_node::ForgeNode;
use std::collections::BTreeSet;

#[cfg(test)]
mod focus;

// Pass-five layout estimate: recipe frames × mip levels × cells × cubic row.
// Excludes Arc, allocator overhead and transient FFT buffers. Only a subset of
// cells is touched during playback at the fixture's fixed morph position.
const PAYLOAD: usize = 9 * 11 * 2048 * size_of::<[f32; 4]>();
const RECIPES: [&str; HEAVY.tracks] = [
    "Basic",
    "Felt Tooth",
    "Side Lit",
    "Glass Pennant",
    "Square Sail",
    "Needle Flag",
    "Underpass Choir",
    "Paper Tenor",
];

#[derive(Clone, Copy, Debug)]
enum Layout {
    J1,
    Shared,
    Independent,
    Distinct,
}

struct Reading {
    cold_ms: f64,
    hit_ns: f64,
    render_ms: f64,
    audio: blake3::Hash,
}

impl Layout {
    fn banks(self) -> usize {
        match self {
            Self::J1 | Self::Shared => 1,
            Self::Independent | Self::Distinct => HEAVY.tracks,
        }
    }

    fn measure(self, warm: usize, calls: usize) -> Result<Reading> {
        let case = if matches!(self, Self::J1) { J1 } else { HEAVY };
        let doc = document(case)?;
        let map = ConstantTempoMap::new(doc.tempo(), RATE)?;
        let mut occupied = BTreeSet::new();
        let mut nodes = Vec::new();
        let mut catalog = RecipeBanks::default();
        let mut identities = BTreeSet::new();
        let mut cold = Duration::ZERO;
        let mut hits = Duration::ZERO;
        const LOOKUPS: usize = 1024;
        for (lane, track) in doc.tracks().iter().enumerate() {
            let slot = track
                .native_instrument()
                .ok_or_else(|| anyhow!("missing slot"))?;
            let score = forge_score::read(&doc, track, slot.id, &map, &mut occupied)
                .map_err(|e| anyhow!(e))?;
            ensure!(
                score.notes.len() == case.voices(lane)
                    && score.notes.iter().all(|n| n.start == 0 && n.off == FRAMES)
            );
            let name = if matches!(self, Self::Distinct) {
                RECIPES[lane]
            } else {
                "Basic"
            };
            if matches!(self, Self::Independent) {
                catalog = RecipeBanks::default();
            }
            if lane == 0 || !matches!(self, Self::Shared) {
                let start = Instant::now();
                let bank = catalog.resolve(name);
                cold += start.elapsed();
                let bank = bank.ok_or_else(|| anyhow!("unknown recipe {name}"))?;
                identities.insert(*bank.fingerprint().as_bytes());
                let start = Instant::now();
                for _ in 0..LOOKUPS {
                    let _ = std::hint::black_box(catalog.resolve(std::hint::black_box(name)));
                }
                hits += start.elapsed();
            }
            let mut saved = slot.patch_json.clone();
            if matches!(self, Self::Distinct) {
                let mut raw: serde_json::Value = serde_json::from_str(&saved)?;
                raw["set"]["osc1.table"] = json!(name);
                saved = raw.to_string();
            }
            let patch = catalog.bind(&saved).map_err(anyhow::Error::msg)?;
            nodes.push(ForgeNode::prepare(map, patch, &score.notes).map_err(|e| anyhow!("{e:?}"))?);
        }
        let unique = if matches!(self, Self::Distinct) {
            HEAVY.tracks
        } else {
            1
        };
        ensure!(identities.len() == unique && nodes.len() == case.tracks);
        let (render_ms, audio) = render(&mut nodes, warm, calls)?;
        Ok(Reading {
            cold_ms: cold.as_secs_f64() * 1000.,
            hit_ns: hits.as_secs_f64() * 1e9 / (LOOKUPS * self.banks()) as f64,
            render_ms,
            audio,
        })
    }
}

fn render(nodes: &mut [ForgeNode], warm: usize, calls: usize) -> Result<(f64, blake3::Hash)> {
    ensure!(calls > 0 && (warm + calls) * BLOCK < FRAMES as usize);
    let positions: Vec<_> = (0..((warm + calls) * BLOCK) as i64).collect();
    let mut output = vec![([0.; BLOCK], [0.; BLOCK]); nodes.len() * (warm + calls)];
    let lanes = nodes.len();
    let (prefix, timed) = output.split_at_mut(warm * lanes);
    let (before, during) = positions.split_at(warm * BLOCK);
    let mut play = |clock: &[i64], blocks: &mut [([f32; BLOCK], [f32; BLOCK])]| {
        let (times, remainder) = clock.as_chunks::<BLOCK>();
        debug_assert!(remainder.is_empty());
        for (at, group) in times.iter().zip(blocks.chunks_exact_mut(lanes)) {
            for (node, (left, right)) in nodes.iter_mut().zip(group) {
                node.render(at, left, right);
            }
        }
    };
    play(before, prefix);
    let start = Instant::now();
    play(during, timed);
    let elapsed = start.elapsed();
    ensure!(nodes.iter().all(|n| n.invalid_samples() == 0));
    let mut digest = blake3::Hasher::new();
    for (left, right) in timed {
        ensure!(active(left, right), "inactive direct node");
        for channel in [left, right] {
            let bytes = channel.map(f32::to_le_bytes);
            digest.update(bytes.as_flattened());
        }
    }
    Ok((
        elapsed.as_secs_f64() * 1000. / calls as f64,
        digest.finalize(),
    ))
}

pub(super) fn run(engine_ms: [f64; PASSES]) -> Result<()> {
    let layouts = [
        Layout::J1,
        Layout::Shared,
        Layout::Independent,
        Layout::Distinct,
    ];
    let mut rows: [Vec<Reading>; 4] = std::array::from_fn(|_| Vec::new());
    for pass in 0..PASSES {
        for i in (0..layouts.len()).cycle().skip(pass).take(layouts.len()) {
            let layout = layouts[i];
            let r = layout.measure(WARM, CALLS)?;
            println!(
                "nodes pass={} layout={layout:?} cold_total_ms={:.6} hit_ns={:.3} render_ms_per_block={:.6} stereo={}",
                pass + 1,
                r.cold_ms,
                r.hit_ns,
                r.render_ms,
                r.audio
            );
            rows[i].push(r);
        }
        ensure!(
            rows[1][pass].audio == rows[2][pass].audio,
            "Basic sharing changed samples"
        );
        ensure!(
            rows[1][pass].audio != rows[3][pass].audio,
            "distinct banks had no effect"
        );
    }
    for (layout, row) in layouts.iter().zip(&rows) {
        ensure!(
            row.iter().all(|r| r.audio == row[0].audio),
            "unstable {layout:?}"
        );
        println!(
            "summary nodes={layout:?} banks={} estimated_payload_bytes={} median_cold_total_ms={:.6} median_hit_ns={:.3} median_render_ms_per_block={:.6}",
            layout.banks(),
            layout.banks() * PAYLOAD,
            median(std::array::from_fn(|p| row[p].cold_ms)),
            median(std::array::from_fn(|p| row[p].hit_ns)),
            median(std::array::from_fn(|p| row[p].render_ms))
        );
    }
    println!(
        "summary median_independent_minus_shared_ms_per_block={:.6} median_J1_node_over_offline_pct={:.3} median_J1_offline_minus_node_ms_per_block={:.6}",
        median(std::array::from_fn(
            |p| rows[2][p].render_ms - rows[1][p].render_ms
        )),
        median(std::array::from_fn(
            |p| 100. * rows[0][p].render_ms / engine_ms[p]
        )),
        median(std::array::from_fn(|p| engine_ms[p] - rows[0][p].render_ms))
    );
    Ok(())
}

#[test]
fn sharing_preserves_audio_and_distinct_recipes_change_it() -> Result<()> {
    assert_eq!(PAYLOAD, 3_244_032);
    let shared = Layout::Shared.measure(8, 8)?;
    assert_eq!(shared.audio, Layout::Independent.measure(8, 8)?.audio);
    assert_ne!(shared.audio, Layout::Distinct.measure(8, 8)?.audio);
    Layout::J1.measure(8, 8)?;
    Ok(())
}
