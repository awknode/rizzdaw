# RW26 F · stepped mixed callback — RE1 run sheet

Current [assignment](wsp2-qualification-5f112d239.md): RE1 owns this lane, superseding earlier RE2 labels below. Use the assigned successor triple on that host. Save unique streams per execution. `fixture_drop_ns` brackets only callback/backend/controller destruction; `retained_before_drop` is a single snapshot, not a maximum or drain latency.

Pending measurement. RE2 reported **1 baseline / 5 fixed** overruns at 256 frames in earlier trials. Retain those receipts separately; the counts do not identify a cause or establish a regression. This test drives a fake device as fast as possible. It measures service time, not hardware underruns or wake-up jitter.

## Serialized release slot

On RE2, start in the full checkout. Export `PIN`, `TREE` and `PARENT` from the [assigned integration receipt](wsp2-qualification-0c8c38715.md) and `CARGO_TARGET_DIR` as the absolute independent RE2 target. Use the same VM, CPU affinity, toolchain and feature set for comparisons. Record other load, kernel, VM size and any CPU quota. Keep other builds and tests idle. Run this Bash block once per pin. The build command is for the RE2 release slot only. Preserve previously admitted single-feature results as separate controls.

```bash
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
: "${PIN:?}" "${TREE:?}" "${PARENT:?}" "${CARGO_TARGET_DIR:?}"
[[ $CARGO_TARGET_DIR = /* ]]
log=$(mktemp -d /tmp/rw26-callback.XXXXXXXX)
echo "$log"
guard() {
    pwd
    git log -1 --format='%H %T %P'
    git status --short -uno
    [[ $(git rev-parse HEAD) = "$PIN" ]]
    [[ $(git rev-parse 'HEAD^{tree}') = "$TREE" ]]
    [[ $(git rev-parse 'HEAD^') = "$PARENT" ]]
    [[ -z $(git status --porcelain -uno) ]]
}
guard
uname -a
rustc -Vv
echo "$CARGO_TARGET_DIR"
build_rc=0
cargo test --offline --locked --release -j1 --manifest-path experimental/rune/Cargo.toml --lib --features workspace-experimental,manifold-experimental --no-run --message-format=json >"$log/build.jsonl" || build_rc=$?
guard
echo "build exit=$build_rc"
[[ $build_rc = 0 ]]
bin=$(python3 - "$log/build.jsonl" <<'PY'
import json, sys
rows = map(json.loads, open(sys.argv[1]))
paths = {r['executable'] for r in rows if r.get('reason') == 'compiler-artifact'
         and r['target']['name'] == 'rizzdaw_rune' and r['profile']['test'] and r.get('executable')
         and {'workspace-experimental', 'manifold-experimental'} <= set(r['features'])}
if len(paths) != 1: sys.exit(f'expected exactly one Rune lib test binary: {paths}')
print(paths.pop())
PY
)
guard
sha256sum "$bin" | tee "$log/binary.sha256"
prefix=controller::audio::mixed_callback
list_rc=0
"$bin" --list | grep "^$prefix::" | tee "$log/list" || list_rc=$?
guard
sha256sum -c "$log/binary.sha256"
[[ $list_rc = 0 ]]
run() {
    local name=$1 rc=0
    shift
    guard
    sha256sum -c "$log/binary.sha256"
    grep -Fx "$prefix::$name: test" "$log/list"
    "$bin" "$prefix::$name" --exact "$@" --nocapture --test-threads=1 >"$log/$name.log" 2>&1 || rc=$?
    echo "$name exit=$rc"
    guard
    sha256sum -c "$log/binary.sha256"
    cat "$log/$name.log"
    [[ $rc = 0 ]]
    grep -Fq 'test result: ok. 1 passed;' "$log/$name.log"
}
run deadline_and_scheduler_counter_boundaries
run studio_mixed_callback --ignored
run studio_mixed_callback_256_repeat --ignored
run studio_mixed_callback_256_sched --ignored
```

Retain the transcript and logs on the existing VM. Report only sanitized counts, timings, identifiers and blockers. Do not pool `probe=true` and `probe=false`. For a matched A/B comparison both pins must contain the same harness; record the actual SHA/tree of each measured build. Rebuilding or changing host conditions starts a new series.

## Coverage and interpretation

- The sweep runs 64/128/256/512 frames at 48 kHz stereo. Each 256-only test reopens the same fixture **five** times, each time preserving 128 guarded warmups, 4,096 loop and 4,096 scripted calls. Compare each repeat's `scripted` row (20,480 calls total per series), not a best run. Keep the sweep distinct.
- Check 256 fresh polls per phase at 64 frames, 512 otherwise. At 64 the poll spans 16 blocks (1,024 frames); eight blocks would not cover the 800-frame meter interval. `*_mixed_windows` is an overlapping subset of the preceding poll blocks, not sample-level proof of simultaneous output. Every scripted cycle needs a mixed window. The 240-frame stop fade requires four 64-frame calls before restart.
- Per scripted phase: 16 cycles, 32 acknowledged swaps, 128 edges (16 each: seek, monitor attack, monitor panic, mute, unmute, seek-wrap, stop, restart), 3,968 non-edges. Sum only `loop` and `scripted` for allocator totals; require zero calls and zero retained plans after shutdown. Keep engine `status_xruns` separate from wall misses.
- `studio_mixed_miss` is emitted once per strict wall deadline miss, after the phase. Reconcile scripted totals with `scripted_non_edges` plus the eight `edge_*` counts. `block` and `step` are zero-based. `edge=none` is not a command callback; `last_edge` and distance are context only. The period at 256 is 5,333,333⅓ ns. p95/p99 for 16 observations both select the maximum.
- Only the separate scheduler series reads Linux `/proc/thread-self/schedstat` before and after the guarded timer. `cpu_delta_ns` is accounted thread execution, `runqueue_delta_ns` is reported runnable wait, `slices_delta` counts timeslices. The enclosing interval includes probe overhead. Counters can lag, advance in batches or be disabled. Missing/regressing reads are unavailable; check `sched_pairs` against `n`. A positive wait delta gives scheduling context; zero does not rule out descheduling, VM pauses or accounting gaps. Never subtract these counters from wall time to infer exact DSP work. The probes perturb cadence even outside the timer.
