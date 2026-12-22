use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::matrix::TrackInput;
use rizz_dsp::forge::voice::Gate;
use rizz_engine::alloc_guard::{self, CountingAllocator};
use rizz_engine::forge_node::{CompiledNote, ForgeNode, Hooks};
use rizz_engine::forge_patch::RecipeBanks;
use serde_json::{Value, json};
use std::hint::black_box;

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator;

const FRAMES: usize = 320;
const TRACE_CAPACITY: usize = 32;

#[derive(Clone, Copy, Debug)]
struct Record {
    frame: usize,
    gate: Gate,
}

struct Trace {
    records: [Option<Record>; TRACE_CAPACITY],
    count: usize,
    first_missed: Option<Record>,
}

impl Trace {
    fn new() -> Self {
        Self {
            records: [None; TRACE_CAPACITY],
            count: 0,
            first_missed: None,
        }
    }
}

struct Witness<'a> {
    frame: usize,
    trace: &'a mut Trace,
}

impl Hooks for Witness<'_> {
    fn controls(&mut self, _inputs: &mut [TrackInput; 7]) {
        self.frame += 1;
    }
    fn gate(&mut self, gate: Gate) {
        let row = Record {
            frame: self.frame,
            gate,
        };
        if let Some(dest) = self.trace.records.get_mut(self.trace.count) {
            *dest = Some(row);
        } else if self.trace.first_missed.is_none() {
            self.trace.first_missed = Some(row);
        }
        self.trace.count = self.trace.count.saturating_add(1);
    }
}

fn patch(polyphony: u8) -> String {
    format!(
        r#"{{"version":1,"set":{{"polyphony":{polyphony},"env1.release":0.5,"osc1.level":0.45}}}}"#
    )
}

fn notes() -> [CompiledNote; 4] {
    [
        CompiledNote {
            start: 0,
            off: 100,
            note_tick: 960,
            lane: 0,
            key: 60,
            velocity: 100,
        },
        CompiledNote {
            start: 20,
            off: 120,
            note_tick: 960,
            lane: 1,
            key: 64,
            velocity: 90,
        },
        CompiledNote {
            start: 40,
            off: 140,
            note_tick: 960,
            lane: 2,
            key: 67,
            velocity: 80,
        },
        CompiledNote {
            start: 60,
            off: 160,
            note_tick: 960,
            lane: 3,
            key: 72,
            velocity: 70,
        },
    ]
}

fn gate_json(gate: Gate) -> Value {
    match gate {
        Gate::Start { id, note, stolen } => json!({
            "kind":"start",
            "slot":id.slot,
            "generation":id.generation,
            "lane":note.lane,
            "key":note.seed.key,
            "noteTick":note.seed.note_tick,
            "velocity":note.velocity,
            "stolen":stolen.map(|victim| json!({"slot":victim.slot,"generation":victim.generation})),
        }),
        Gate::Retarget {
            id,
            note,
            retrigger,
        } => json!({
            "kind":"retarget",
            "slot":id.slot,
            "generation":id.generation,
            "lane":note.lane,
            "key":note.seed.key,
            "noteTick":note.seed.note_tick,
            "velocity":note.velocity,
            "retrigger":retrigger,
        }),
        Gate::Release(id) => json!({
            "kind":"release",
            "slot":id.slot,
            "generation":id.generation,
        }),
        Gate::None => json!({"kind":"none"}),
    }
}

fn fnv1a64(samples: &[f32]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for sample in samples {
        for byte in sample.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

fn render_case(polyphony: u8) -> Result<Value, String> {
    let mut banks = RecipeBanks::default();
    let raw = patch(polyphony);
    let patch = banks.bind(&raw).map_err(|e| format!("bind: {e}"))?;
    let tempo = TempoBpm::new(120.0).map_err(|e| e.to_string())?;
    let map = ConstantTempoMap::new(tempo, 48_000).map_err(|e| e.to_string())?;
    let notes = notes();
    let mut node = ForgeNode::prepare(map, patch, &notes).map_err(|e| format!("prepare: {e:?}"))?;
    let positions: Vec<i64> = (0..FRAMES as i64).collect();
    let mut left = vec![0.0f32; FRAMES];
    let mut right = vec![0.0f32; FRAMES];
    let mut trace = Trace::new();
    let ((), allocation_calls) = alloc_guard::count_allocations(|| {
        let mut witness = Witness {
            frame: 0,
            trace: &mut trace,
        };
        node.render_with(&positions, &mut left, &mut right, &mut witness);
        black_box((&left, &right));
    });
    let rows = trace
        .records
        .iter()
        .flatten()
        .map(|row| {
            let mut gate = gate_json(row.gate);
            gate["frame"] = json!(row.frame);
            gate
        })
        .collect::<Vec<_>>();
    let starts = rows.iter().filter(|row| row["kind"] == "start").count();
    let releases = rows.iter().filter(|row| row["kind"] == "release").count();
    let retargets = rows.iter().filter(|row| row["kind"] == "retarget").count();
    let steals = rows
        .iter()
        .filter(|row| row["kind"] == "start" && !row["stolen"].is_null())
        .count();
    let interleaved: Vec<f32> = left
        .iter()
        .zip(&right)
        .flat_map(|(l, r)| [*l, *r])
        .collect();
    let max_abs = interleaved
        .iter()
        .copied()
        .fold(0.0f32, |a, b| a.max(b.abs()));
    let first_nonzero = interleaved.iter().position(|sample| *sample != 0.0);
    Ok(json!({
        "polyphony":polyphony,
        "patchJson":raw,
        "sampleRate":48000,
        "frames":FRAMES,
        "allocatorInstalled":alloc_guard::is_installed(),
        "renderAllocationCalls":allocation_calls,
        "traceCapacity":TRACE_CAPACITY,
        "traceCount":trace.count,
        "traceRetained":rows.len(),
        "traceOverflowed":trace.count>rows.len(),
        "firstMissed":trace.first_missed.map(|row| {
            let mut gate=gate_json(row.gate);
            gate["frame"]=json!(row.frame);
            gate
        }),
        "voiceCounts":{"starts":starts,"releases":releases,"retargets":retargets,"steals":steals},
        "trace":rows,
        "audio":{"allFinite":interleaved.iter().all(|x|x.is_finite()),"maxAbs":max_abs,"firstNonzeroInterleavedIndex":first_nonzero,"fnv1a64Bits":fnv1a64(&interleaved)},
    }))
}

fn main() -> Result<(), String> {
    if !alloc_guard::is_installed() {
        return Err("counting allocator is not installed".into());
    }
    let cases = [2u8, 3, 4]
        .into_iter()
        .map(render_case)
        .collect::<Result<Vec<_>, _>>()?;
    let output = json!({
        "fixture":"fw22-mixed-polyphony-trace",
        "schema":1,
        "source":"canonical rizz-engine ForgeNode/CompiledNote render oracle with Hooks gate trace and rizz-engine alloc_guard counting allocator; dev-only extraction, no DSP/UI/host changes",
        "measurementSetup":{
            "tempoBpm":120.0,
            "sampleRate":48000,
            "frames":FRAMES,
            "noteTick":960,
            "notes":notes().iter().map(|note| json!({"start":note.start,"off":note.off,"lane":note.lane,"key":note.key,"velocity":note.velocity})).collect::<Vec<_>>(),
            "traceRule":"Hooks::gate rows are stamped with the sample frame before that sample's control hook, matching the canonical node dispatch order",
            "allocatorRule":"render only is guarded; patch binding, table construction, node preparation, positions and output buffers are worker-side preparation outside the guarded callback",
        },
        "cases":cases,
        "boundaries":[
            "this is a canonical score-note voice allocation/reference trace, not a MIDI adapter inputownership proof; FW5 owns host MIDI lane semantics",
            "gate traces expose voice manager causality and exact generations but are not audible loudness, envelope completion or tuning quality measurements",
            "allocation counters count alloc/realloc/dealloc calls on this thread during render only; zero does not prove every host adapter is allocation-free",
            "audio fingerprints are machine-local oracle evidence for this exact revision, not cross-platform bitstream promises because floating-point/FFT backend rounding may vary",
            "the trace capacity is bounded; overflow keeps the first missed row and never allocates or logs inside the audio callback"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
