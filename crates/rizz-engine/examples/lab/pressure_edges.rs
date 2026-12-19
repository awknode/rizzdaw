//! Stage as tests/pressure_edges.rs in the archived Plugin engine alongside
//! breath.patch.json. These are score and real ControlHook probes, not COM.
mod common;

use common::assert_no_alloc;
use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::{matrix::TrackInput, voice::Gate};
use rizz_engine::{
    forge_live::{AutomationBlock, ControlHook, PRESSURE, patch_parameters},
    forge_node::{CompiledNote, ForgeNode, Hooks},
    forge_patch::RecipeBanks,
};

const RAW: &str = include_str!("breath.patch.json");

fn chord(start: i64, off: i64, count: u8) -> Vec<CompiledNote> {
    (0..count)
        .map(|lane| CompiledNote {
            start,
            off,
            note_tick: start / 25,
            lane,
            key: 45 + lane,
            velocity: 84,
        })
        .collect()
}

fn prepare(raw: &str, notes: &[CompiledNote]) -> ForgeNode {
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    ForgeNode::prepare(map, RecipeBanks::default().bind(raw).unwrap(), notes).unwrap()
}

#[derive(Default)]
struct Gates {
    starts: usize,
    steals: usize,
    releases: usize,
    seeks: usize,
}

impl Hooks for Gates {
    fn gate(&mut self, event: Gate) {
        match event {
            Gate::Start { stolen, .. } => {
                self.starts += 1;
                self.steals += usize::from(stolen.is_some());
            }
            Gate::Release(_) => self.releases += 1,
            _ => (),
        }
    }
    fn seek(&mut self, _: i64) {
        self.seeks += 1;
    }
}

fn render(node: &mut ForgeNode, g: &mut Gates, start: i64, frames: usize) -> Vec<f32> {
    let pos: Vec<_> = (start..start + frames as i64).collect();
    let mut left = vec![0.; frames];
    let mut right = left.clone();
    for ((p, l), r) in pos
        .chunks(127)
        .zip(left.chunks_mut(127))
        .zip(right.chunks_mut(127))
    {
        assert_no_alloc(|| node.render_with(p, l, r, g));
    }
    assert_eq!(node.invalid_samples(), 0);
    assert!(left.iter().chain(&right).all(|x| x.is_finite()));
    left.extend(right);
    left
}

#[test]
fn repeated_wrap_chases_only_held_chord() {
    let mut node = prepare(RAW, &chord(0, 24000, 4));
    let mut g = Gates::default();
    render(&mut node, &mut g, 0, 18000);
    let first = render(&mut node, &mut g, 12000, 6000);
    let second = render(&mut node, &mut g, 12000, 6000);
    assert_eq!((g.starts, g.seeks, g.releases), (12, 2, 0));
    // The previous endpoint affects the first 1 ms after chase only.
    for channel in [0, 6000] {
        assert_eq!(
            first[channel + 48..channel + 6000],
            second[channel + 48..channel + 6000]
        );
    }
    let end = render(&mut node, &mut g, 24000, 512);
    assert_eq!((g.starts, g.seeks), (12, 3));
    assert!(end[48..512].iter().chain(&end[560..]).all(|x| *x == 0.));
    assert!(!node.has_pending_tail());
}

#[test]
fn release_pressure_does_not_retain_stolen_chords() {
    let mut notes = chord(0, 12000, 16);
    notes.extend(chord(14400, 26400, 16));
    for limit in [16, 32] {
        for short in [false, true] {
            let mut patch: serde_json::Value = serde_json::from_str(RAW).unwrap();
            patch["set"]["polyphony"] = limit.into();
            if short {
                patch["set"]["env1.release"] = 0.0.into();
            }
            let mut node = prepare(&patch.to_string(), &notes);
            let mut g = Gates::default();
            render(&mut node, &mut g, 0, 26400);
            let tail = render(&mut node, &mut g, 26400, 72000);
            assert_eq!((g.starts, g.releases), (32, 32));
            let last = tail[..72000]
                .iter()
                .zip(&tail[72000..])
                .rposition(|(&l, &r)| l != 0. || r != 0.)
                .unwrap();
            println!(
                "limit={limit} short={short} steals={} last_tail_frame={last}",
                g.steals
            );
            assert_eq!(g.steals, if !short && limit == 16 { 16 } else { 0 });
            assert!(if short { last <= 48 } else { last > 48000 });
            assert!(!node.has_pending_tail());
        }
    }
}

// A triangle aligned to exact binary fractions so that block-end targets
// should produce the identical f32 lane regardless of callback geometry.
fn gesture(t: usize) -> f64 {
    match t {
        4096..=12288 => (t - 4096) as f64 / 8192.,
        12289..=20480 => (20480 - t) as f64 / 8192.,
        _ => 0.,
    }
}

struct Observe<'a> {
    hook: ControlHook<'a>,
    lane: &'a mut [f32],
    next: usize,
}
impl Hooks for Observe<'_> {
    fn controls(&mut self, v: &mut [TrackInput; 7]) {
        self.hook.controls(v);
    }
    fn performance(&mut self) -> [f32; 3] {
        let x = self.hook.performance();
        if let Some(point) = self.lane.get_mut(self.next) {
            *point = x[2];
        }
        self.next += 1;
        x
    }
}

fn trajectory(block: usize, endpoints: bool) -> (Vec<f32>, Vec<f32>) {
    let mut node = prepare(RAW, &chord(0, 24000, 3));
    let mut queue = AutomationBlock::new();
    queue.initial = patch_parameters(RAW);
    let mut lane = vec![0.; 24000];
    let pos: Vec<i64> = (0..24000).collect();
    let mut left = lane.clone();
    let mut right = lane.clone();
    for (i, p) in pos.chunks(block).enumerate() {
        let start = i * block;
        let end = start + p.len();
        let n = p.len() as i32;
        queue.count.fill(0);
        for t in [4096, 12288, 20480] {
            if (start..end).contains(&t) {
                queue.push(PRESSURE, (t - start) as i32, gesture(t), n);
            }
        }
        if endpoints && ![4096, 12288, 20480].contains(&(end - 1)) {
            queue.push(PRESSURE, n - 1, gesture(end - 1), n);
        }
        let mut observed = Observe {
            hook: ControlHook::new(&queue),
            lane: &mut lane[start..end],
            next: 0,
        };
        assert_no_alloc(|| {
            node.render_with(
                p,
                &mut left[start..end],
                &mut right[start..end],
                &mut observed,
            )
        });
        assert_eq!(observed.next, p.len());
        queue.initial[PRESSURE] = queue.final_value(PRESSURE, n);
    }
    assert_eq!(node.invalid_samples(), 0);
    left.extend(right);
    (lane, left)
}

#[test]
fn block_endpoints_restore_continuous_pressure() {
    let expected: Vec<_> = (0..24000).map(|i| gesture(i) as f32).collect();
    let mut reference = None;
    for block in [32, 64, 127, 256, 511, 1024, 2048] {
        let (lane, pcm) = trajectory(block, true);
        assert_eq!(lane, expected);
        assert_eq!(&pcm, reference.get_or_insert_with(|| pcm.clone()));
        let (sparse, other) = trajectory(block, false);
        let first = sparse.iter().zip(&lane).position(|(x, y)| x != y).unwrap();
        let delta = pcm
            .iter()
            .zip(&other)
            .map(|(x, y)| f64::from(x - y).powi(2))
            .sum::<f64>();
        let energy = pcm.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>();
        println!(
            "block={block} sparse_first={first} relative_rms={:.6}",
            (delta / energy).sqrt()
        );
        assert_eq!(first, 4097);
        assert!(delta > 0. && energy > 0.);
    }
}
