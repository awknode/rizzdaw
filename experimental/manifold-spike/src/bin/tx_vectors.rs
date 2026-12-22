//! Executes all 12 RizzDAW × Manifold G2 transaction vectors
//! (`tools/renderer_lab/transactions.py`, schema `rizz-transaction-proposal/v1`)
//! against a real `manifold-core::ExecutionPlan` + `ParameterTransactionRing`
//! under RizzDAW's `CountingAllocator` (`assert_no_alloc`), emitting canonical
//! observation JSON verifiable by `python3 -B tools/renderer_lab/transactions.py`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use manifold_core::graph::{Connection, ExecutionPlan, GraphDescription, NodeKind, NodeSpec};
use manifold_native::parameter_transactions::{
    ParameterEdit, ParameterTransactionRing, ScheduledParameterEdit, SubmitError,
    TransactionOutcome,
};
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeRegistry,
};
use serde_json::{Value, json};

thread_local! {
    static AUDIT: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

fn record_heap(alloc: u64, dealloc: u64) {
    let _ = AUDIT.try_with(|c| {
        if let Some((a, d)) = c.get() {
            c.set(Some((a + alloc, d + dealloc)));
        }
    });
}

struct TxAuditAlloc;
#[global_allocator]
static ALLOC: TxAuditAlloc = TxAuditAlloc;

unsafe impl GlobalAlloc for TxAuditAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_heap(1, 0);
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_heap(1, 0);
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record_heap(0, 1);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_heap(1, 1);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn measure_callback<R>(f: impl FnOnce() -> R) -> (R, u64, u64) {
    AUDIT.set(Some((0, 0)));
    let r = f();
    let (allocs, deallocs) = AUDIT.replace(None).unwrap();
    (r, allocs, deallocs)
}

const PROBE_NODE_ID: u64 = 1;
const OUTPUT_NODE_ID: u64 = 2;
const PARAM_X: u32 = 0;
const PARAM_Y: u32 = 1;
const PARAM_AUDIBLE_X_OVERRIDE: u32 = 100;
const PARAM_AUDIBLE_X_ACTIVE: u32 = 101;
const PARAM_UNKNOWN: u32 = 999;

/// Unsmoothed two-parameter test node outputting `[audible_x, y]` per frame.
struct ProbeNode {
    x: f32,
    y: f32,
    refuse_y: bool,
    override_x_active: bool,
    override_x_value: f32,
}

impl CustomNode for ProbeNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let audible_x = if self.override_x_active {
            self.override_x_value
        } else {
            self.x
        };
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            out_l[..frames].fill(audible_x);
            out_r[..frames].fill(self.y);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        match id {
            PARAM_X => {
                self.x = value;
                true
            }
            PARAM_Y => {
                if self.refuse_y {
                    return false;
                }
                self.y = value;
                true
            }
            PARAM_AUDIBLE_X_OVERRIDE => {
                self.override_x_value = value;
                true
            }
            PARAM_AUDIBLE_X_ACTIVE => {
                self.override_x_active = value >= 0.5;
                true
            }
            _ => false,
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_X => Some(self.x),
            PARAM_Y => Some(self.y),
            PARAM_AUDIBLE_X_OVERRIDE => Some(self.override_x_value),
            PARAM_AUDIBLE_X_ACTIVE => Some(if self.override_x_active { 1.0 } else { 0.0 }),
            _ => None,
        }
    }
}

struct ProbeFactory {
    spec: CustomNodeSpec,
    refuse_y: bool,
}

impl CustomNodeFactory for ProbeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ProbeNode {
            x: 0.25,
            y: 0.75,
            refuse_y: self.refuse_y,
            override_x_active: false,
            override_x_value: 0.0,
        }))
    }
}

fn compile_probe_plan(refuse_y: bool, max_frames: usize) -> ExecutionPlan {
    let spec = Arc::new(CustomNodeSpec {
        type_id: "test/tx-probe".into(),
        display_name: "Tx Probe".into(),
        version: "1.0.0".into(),
        inputs: vec![],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            CustomParamSpec::float(PARAM_X, "x", "X", 0.0, 1.0, 0.25, ""),
            CustomParamSpec::float(PARAM_Y, "y", "Y", 0.0, 1.0, 0.75, ""),
        ],
    });
    let mut reg = NodeRegistry::new();
    reg.register(ProbeFactory {
        spec: (*spec).clone(),
        refuse_y,
    })
    .unwrap();
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: PROBE_NODE_ID,
                kind: NodeKind::Custom {
                    spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: OUTPUT_NODE_ID,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![Connection {
            from: PROBE_NODE_ID,
            output_port: 0,
            to: OUTPUT_NODE_ID,
            input_port: 0,
        }],
    };
    graph
        .compile_with_registry(48_000.0, max_frames, false, None, &reg)
        .unwrap()
}

fn map_param(name: &str) -> u32 {
    match name {
        "x" => PARAM_X,
        "y" => PARAM_Y,
        _ => PARAM_UNKNOWN,
    }
}

struct ReadLane {
    start: usize,
    end: usize,
    value: f32,
}

fn run_vector(vector: &Value, default_epoch: u64, mailbox_capacity: usize) -> Value {
    let max_entries = vector
        .get("max_entries")
        .and_then(Value::as_u64)
        .map_or(16, |v| v as usize);
    let refuse_y = vector.get("fault").is_some();

    let mut plan = compile_probe_plan(refuse_y, 256);
    let mut active_epoch = default_epoch;
    let mut ring = ParameterTransactionRing::with_limits(mailbox_capacity, max_entries);

    let mut tx_scratch: Vec<ScheduledParameterEdit> = Vec::with_capacity(64);
    let mut rollback: Vec<(u64, u32, f32)> = Vec::with_capacity(32);
    let mut batch_buf: Vec<ParameterEdit> = Vec::with_capacity(32);
    let silence = [0.0f32; 256];
    let mut out_l = [0.0f32; 256];
    let mut out_r = [0.0f32; 256];

    // Submission-ordered outcome slots: (seq, Option<outcome_str>)
    let mut submissions: Vec<(u64, Option<&'static str>)> = Vec::new();
    // Map sequence -> latest submission slot index still awaiting outcome
    let mut read_lanes: Vec<ReadLane> = Vec::new();
    let mut timeline: Vec<[f64; 4]> = Vec::new();
    let mut abs_frame = 0usize;
    let mut partial_commits = 0usize;
    let mut callback_heap_ops = 0u64;
    let mut callback_drops = 0u64;

    let set_outcome =
        |submissions: &mut Vec<(u64, Option<&'static str>)>, seq: u64, outcome: &'static str| {
            if let Some(slot) = submissions
                .iter_mut()
                .find(|(s, o)| *s == seq && o.is_none())
            {
                slot.1 = Some(outcome);
            }
        };

    for action in vector["actions"].as_array().unwrap() {
        let arr = action.as_array().unwrap();
        let kind = arr[0].as_str().unwrap();
        match kind {
            "submit" => {
                let epoch = arr[1].as_u64().unwrap();
                let seq = arr[2].as_u64().unwrap();
                let offset = arr[3].as_u64().unwrap() as u32;
                let edits_json = arr[4].as_array().unwrap();
                let mut edits = Vec::with_capacity(edits_json.len());
                for pair in edits_json {
                    let p = pair.as_array().unwrap();
                    edits.push(ParameterEdit {
                        node: PROBE_NODE_ID,
                        param_id: map_param(p[0].as_str().unwrap()),
                        value: p[1].as_f64().unwrap() as f32,
                    });
                }
                submissions.push((seq, None));
                match ring.submit_with_sequence(epoch, seq, offset, &edits) {
                    Ok(()) => {}
                    Err(SubmitError::QueueFull) => {
                        let _ = ring.pop_receipt();
                        set_outcome(&mut submissions, seq, "busy");
                    }
                    Err(SubmitError::ExceedsMaxEntries) => {
                        let _ = ring.pop_receipt();
                        set_outcome(&mut submissions, seq, "capacity");
                    }
                    Err(SubmitError::EmptyBatch)
                    | Err(SubmitError::InvalidSequence)
                    | Err(SubmitError::SequenceExhausted) => {
                        set_outcome(&mut submissions, seq, "invalid");
                    }
                }
            }
            "install" => {
                active_epoch = arr[1].as_u64().unwrap();
            }
            "cancel" => {
                let seq = arr[1].as_u64().unwrap();
                ring.cancel(seq);
            }
            "stall-retire" => {
                ring.set_retirement_stalled(true);
            }
            "resume-retire" => {
                ring.set_retirement_stalled(false);
            }
            "read-lane" => {
                let start = arr[2].as_u64().unwrap() as usize;
                let end = arr[3].as_u64().unwrap() as usize;
                let value = arr[4].as_f64().unwrap() as f32;
                read_lanes.push(ReadLane { start, end, value });
            }
            "process" => {
                let frames = arr[1].as_u64().unwrap() as usize;
                // Strictly zero-allocation & zero-deallocation RT callback under TxAuditAlloc.
                // Receipts come verbatim from `ring.pop_receipt()` with zero rewriting.
                let mut per_frame_base_x = [0.0f32; 256];
                let mut per_frame_base_y = [0.0f32; 256];

                let (_, allocs, deallocs) = measure_callback(|| {
                    tx_scratch.clear();
                    let _ = ring.drain_for_block(active_epoch, frames, &mut tx_scratch);
                    ParameterTransactionRing::sort_scheduled(&mut tx_scratch);

                    let mut pos = 0usize;
                    let mut idx = 0usize;
                    while pos < frames {
                        // Apply every transaction scheduled at sample `pos` atomically by sequence.
                        while idx < tx_scratch.len()
                            && tx_scratch[idx].sample_offset as usize == pos
                        {
                            let seq = tx_scratch[idx].sequence;
                            batch_buf.clear();
                            while idx < tx_scratch.len()
                                && tx_scratch[idx].sample_offset as usize == pos
                                && tx_scratch[idx].sequence == seq
                            {
                                batch_buf.push(tx_scratch[idx].edit);
                                idx += 1;
                            }
                            let before_x = plan.parameter_target(PROBE_NODE_ID, PARAM_X).unwrap();
                            let before_y = plan.parameter_target(PROBE_NODE_ID, PARAM_Y).unwrap();
                            let outcome = ring.apply_atomic_batch_with_receipt(
                                &mut plan,
                                seq,
                                &batch_buf,
                                &mut rollback,
                            );
                            if outcome != TransactionOutcome::Applied {
                                // Verify rollback restored both base values (zero partial commits).
                                let after_x =
                                    plan.parameter_target(PROBE_NODE_ID, PARAM_X).unwrap();
                                let after_y =
                                    plan.parameter_target(PROBE_NODE_ID, PARAM_Y).unwrap();
                                if after_x != before_x || after_y != before_y {
                                    partial_commits += 1;
                                }
                            }
                        }

                        // Determine next split point (next transaction or read-lane edge).
                        let mut next = tx_scratch
                            .get(idx)
                            .map_or(frames, |e| (e.sample_offset as usize).min(frames));
                        let cur_abs = abs_frame + pos;
                        let mut lane_override: Option<f32> = None;
                        for lane in &read_lanes {
                            if cur_abs < lane.start {
                                next = next.min(lane.start - abs_frame);
                            } else if cur_abs < lane.end {
                                lane_override = Some(lane.value);
                                next = next.min(lane.end - abs_frame);
                            }
                        }
                        if let Some(v) = lane_override {
                            plan.set_parameter(PROBE_NODE_ID, PARAM_AUDIBLE_X_OVERRIDE, v);
                            plan.set_parameter(PROBE_NODE_ID, PARAM_AUDIBLE_X_ACTIVE, 1.0);
                        } else {
                            plan.set_parameter(PROBE_NODE_ID, PARAM_AUDIBLE_X_ACTIVE, 0.0);
                        }

                        let span = next - pos;
                        if span > 0 {
                            let bx = plan.parameter_target(PROBE_NODE_ID, PARAM_X).unwrap();
                            let by = plan.parameter_target(PROBE_NODE_ID, PARAM_Y).unwrap();
                            per_frame_base_x[pos..next].fill(bx);
                            per_frame_base_y[pos..next].fill(by);
                            plan.process(
                                [&silence[..span], &silence[..span]],
                                [&mut out_l[pos..next], &mut out_r[pos..next]],
                            );
                            pos = next;
                        }
                    }
                });
                callback_heap_ops += allocs + deallocs;
                callback_drops += deallocs;

                // Drain raw control-side receipts verbatim after callback completes.
                while let Some(r) = ring.pop_receipt() {
                    let label = match r.outcome {
                        TransactionOutcome::Applied => "applied",
                        TransactionOutcome::Busy => "busy",
                        TransactionOutcome::Invalid => "invalid",
                        TransactionOutcome::Rejected => "rejected",
                        TransactionOutcome::Stale => "stale",
                        TransactionOutcome::Cancelled => "cancelled",
                        TransactionOutcome::Capacity => "capacity",
                    };
                    set_outcome(&mut submissions, r.sequence, label);
                }

                for i in 0..frames {
                    timeline.push([
                        (abs_frame + i) as f64,
                        f64::from(per_frame_base_x[i]),
                        f64::from(per_frame_base_y[i]),
                        f64::from(out_l[i]),
                    ]);
                }
                abs_frame += frames;
            }
            other => panic!("unexpected action {other}"),
        }
    }

    // Collect observed samples at the exact frame indices queried by the vector.
    let expected_samples = vector["expected"]["samples"].as_array().unwrap();
    let mut samples_out = Vec::with_capacity(expected_samples.len());
    for row in expected_samples {
        let f = row.as_array().unwrap()[0].as_u64().unwrap() as usize;
        let obs = timeline[f];
        samples_out.push(json!([f, obs[1], obs[2], obs[3]]));
    }

    let outcomes_out: Vec<Value> = submissions
        .into_iter()
        .map(|(seq, outcome)| json!([seq, outcome.unwrap_or("pending")]))
        .collect();

    json!({
        "callback_drops": callback_drops,
        "callback_heap_ops": callback_heap_ops,
        "outcomes": outcomes_out,
        "partial_commits": partial_commits,
        "samples": samples_out,
    })
}

fn main() {
    let spec_path = std::env::args()
        .nth(1)
        .expect("usage: tx_vectors <spec.json> <plan_sha256>");
    let plan_sha256 = std::env::args()
        .nth(2)
        .expect("usage: tx_vectors <spec.json> <plan_sha256>");
    let raw = std::fs::read_to_string(&spec_path).expect("read spec");
    let spec: Value = serde_json::from_str(&raw).expect("parse spec");

    let epoch = spec["epoch"].as_u64().unwrap();
    let cap = spec["mailbox_capacity"].as_u64().unwrap() as usize;
    let mut observations = serde_json::Map::new();

    for vector in spec["vectors"].as_array().unwrap() {
        let id = vector["id"].as_str().unwrap().to_string();
        let obs = run_vector(vector, epoch, cap);
        observations.insert(id, obs);
    }

    let report = json!({
        "plan_sha256": plan_sha256,
        "observations": observations,
    });
    println!("{}", serde_json::to_string(&report).unwrap());
}
