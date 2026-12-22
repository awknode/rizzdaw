# Forge deadline review (experimental, offline)

Recovered from `244a89770e404f882e1360a39e1319b868609369`. This tool needs
**every callback** in order, including those under budget. Do not feed it
RW26's `studio_mixed_miss` rows alone. The historical analyzer counts equality
as a miss; Studio's primary wall-time metric uses strict `>`. Keep the
historical results separate from [Studio measurements](../../docs/rune/rw26-callback.md).

Review **one ordered pass of one case** at a time. The Rust tool uses only
`std`, reads stdin and writes a report to stdout. It buffers and sorts copies
of the measurements; run it after capture, never in the audio path.

## RE invocation

From the repository root, in Bash:

```bash
export TMPDIR="${TMPDIR:-$HOME}"
out=$(mktemp -d "$TMPDIR/forge-review.XXXXXXXX")
src=experimental/forge-deadline-review/main.rs
rustc --edition 2024 -D warnings --test "$src" -o "$out/tests"
"$out/tests"
rustc --edition 2024 -D warnings "$src" -o "$out/deadline-review"
```

For an existing normalized capture: `"$out/deadline-review" < "$TRACE"`.
Exit 2 means invalid data; 0 means analysis completed, including runs with
misses. Keep the capture, revision, binary hash, case, guard evidence,
machine/load and trial order with the output. No reference timings are bundled.

### Existing renderer-contracts evidence

RE can use the **retained** `tools/renderer_lab/forge_cost.py` trial files
from `task/renderer-contracts` at `04388b10`. Use the original producer's
validated capture, including its binary/plan provenance. Set `CAPTURE` to the
directory containing `report.json` and numbered trial directories. Use one
case per invocation. The following optional Python standard-library projection
reads the existing JSON format; the analyzer itself requires only Rust.

```bash
set -o pipefail
trial=0
case_id=music-cost-8-7-pressure
python3 -I - "$CAPTURE/$trial" "$case_id" <<'PY' | "$out/deadline-review"
import hashlib, json, pathlib, sys
folder, name = pathlib.Path(sys.argv[1]), sys.argv[2]
row = json.loads((folder / (name + '.json')).read_bytes())
raw = (folder / (name + '.evidence.json')).read_bytes()
if hashlib.sha256(raw).hexdigest() != row['evidence_sha256'] or row['gaps']:
    raise ValueError('unverified sidecar or coverage gap')
e, t = json.loads(raw), row['timing']
spans, times = e['spans'], t['callback_ns']
if spans != [[128*i, 128] for i in range(320)] or len(times) != 320:
    raise ValueError('expected the pinned Forge cost partition')
heap = {}
for frame, a, d in e['heap_events']:
    if frame in heap or frame not in range(0, 40960, 128):
        raise ValueError('invalid heap event')
    heap[frame] = a, d
if [sum(x[i] for x in heap.values()) for i in (0, 1)] != [t['allocations'], t['deallocations']]:
    raise ValueError('heap totals disagree')
print('forge-deadline-v1', 48000, 320)
for i, ((frame, n), ns) in enumerate(zip(spans, times)):
    phase = ('initial' if i < 48 else 'held' if i < 112 else 'note-off' if i == 112
             else 'pedal' if i < 192 else 'pedal-up' if i == 192 else 'release')
    print(frame, n, ns, *heap.get(frame, (0, 0)), '-', '-', phase)
PY
```

The pinned `live.py::record` writes every measured call's duration, and
`heap_events` is the sparse list of **all** nonzero allocation/free pairs.
Only this contract with confirmed instrumentation justifies filling absent
events with zeros. `forge_cost.py` rejects gaps and heap traffic before its
completed report. The projection retains its held `[48,112)`, pedal
`[113,192)` and release `[193,320)` block cohorts and separately attributes
the initial and transition blocks. These are lab cases, not device callbacks.
`report.json` alone loses order. For the separate `live.py` capture the
timing source is `receipt.json` → `cases[id].timing.callback_ns` paired with
`<id>.evidence.json` → `spans`, `heap_events`; use the matching plan's rate
and actual spans (e.g. `forge-expression` cycles 127/512/31/1 with a short
tail). Do not apply the fixed cost matrix projection to that plan.

### Typed sources for a separate offline harness

`review.rs` exposes `analyze(rate_hz, &[Block])` and two adapters. Use only
chronological input, before any sorting. Both leave heap and schedule unknown
unless the caller attaches actual per-call evidence.

* `68f10756:benches/perf/src/forge.rs` — use `forge_window(warm, BLOCK,
  &times)` on `window`'s returned `Vec<Duration>` **before**
  `tail::summarize`. Release: 48 kHz, 480 frames, 32 warmups, 600 calls per
  pass, first measured frame 15360. `J1`, `heavy`, `dry`, `single-unison`,
  `four-per-track` exercise production `Engine::process_block` with a private
  synthetic score. The offline timer covers a whole render. Neither the
  printed `forge` / `forge-tail` summaries nor separate allocation tests
  establish per-call evidence for a particular pass.
* `50250b8e:crates/rizz-engine/examples/forge_lab.rs` — `forge_lab(0,
  &trace.0)` takes the original `[(usize, u64)]` frame-count/elapsed-ns pairs
  from `Trace`, using the fixture's `hz` in `analyze`. Its printed summary
  uses strict `>` for late calls; equality differs here. The oscillator
  survey's aggregate CPU/wall percentiles cannot recover callback order.

## Input and interpretation

ASCII whitespace-separated unsigned decimal fields, no blank rows:

```text
forge-deadline-v1 RATE_HZ CALLS
START_FRAME FRAMES SERVICE_NS ALLOCS FREES DUE_NS ENTRY_NS SEGMENT
```

The second line describes each data row; omit column names. Positive rate,
count, frames and service duration; contiguous starts, arbitrary first frame.
Segment labels use letters, digits, dot, underscore or hyphen. Use `measured`
if unsegmented. Supply `- -` independently for each unavailable pair. Never
substitute aggregate heap totals, CPU time, process wall time or inferred
callback start timestamps. A new capture/pass needs a separate invocation.

* `all`, `frames:*` and `segment:*` report service wall ns by nearest rank,
  `ceil(N*p/100)`. `overruns` counts `service_ns * rate >= frames * 10^9`
  using wide integers, including short tails. `longest` counts consecutive
  misses in **original call order**, with the first tied `burst_frame` (`-`
  if none). Filtering never joins disjoint runs.
* `heap_calls` and `scheduled_calls` are coverage out of `calls`. Totals are
  observed-only; zero coverage yields `NA`. Missing schedule breaks a
  completion burst. Partial results cannot establish a clean run.
* For an instrumented host, supply scheduled release and actual callback entry
  on the same monotonic ns clock, with service measured from entry to return.
  `late_entries` counts positive entry delay. `completion_misses` compares
  entry + service against release + the exact frame period. `late_only` counts
  completion misses whose service alone fitted. Early entry can buy slack.
  Service measures elapsed work in the timed region, possibly including
  preemption. These observations cannot isolate DSP CPU cost, prove an OS
  scheduling cause, establish an xrun, or qualify a renderer.
