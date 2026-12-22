# Forge: identical local cutoff sums on overlapping chords

Research on `0baab77e`, **not measured or adopted**. All candidate code and
the paired workload are `cfg(test)` in `rizz-engine`. No production setting.

## Source findings

- `forge_node.rs::sample_at` sets bend once per sample. `forge/voice.rs::advance`
  applies it after glide, including to releases. A slot converts the resulting
  f32 pitch to cycles with `powf` only on a change. A moving bend can therefore
  trigger one conversion per voice per sample. In `forge/osc.rs`, `Stack::update`
  already keys detune/pan gains by parameter bits; `forge/tables.rs` caches
  morph geometry and each lane's exact effective rate. Changing rate can still
  trigger a `log2` per detuned lane. Equal pitch doesn't imply equal phase,
  stereo energy history, filter history or envelope.
- Prior experiments include exact pitch memoization (`78cba09b`), moving mip
  approximation (`39e3cedc`), flat-stack/tuning and three-lane frequency reuse
  (`620765c0`, `00962dae`, `8d148995`), and shared expression (`c158d2ab`).
  The latter keeps an entire destination local if any source or via is local.
  `git show 51573d65:docs/evidence/forge-dsp-lab-01.md` instead measures
  trimming retired slot suffixes after a chord. Its follow-up `6915eebe`
  reports inconsistent musical CPU gains despite cheaper drained tails.
- A different repeated frequency conversion remains: `Dependencies::compile`
  marks a cutoff driven by ENV1 or velocity local. For **every** occupied
  slot, `Slot::modulate` then calls `Matrix::evaluate`, scanning 16 routes
  and resolving the log taper, even for simultaneous equal-velocity notes.
  The shared `LogBase` path is bypassed. `PreparedLow` shares prewarp **after**
  smoothing, too late to avoid that work. Eight four-note chords at 48 kHz
  request 1,536,000 such evaluations per second of simultaneous hold before
  counting earlier releases. Four consecutive identical sums could reduce
  four taper evaluations to one. This is a work estimate, not a speedup.

## Candidate and boundary

`forge_node/local_cutoff.rs` uses the existing destination mask to visit
matching routes in ascending order, starting with the exact input offset.
It retains just the previous complete f64 sum bits and unsmoothed result per
cutoff in the current `ControlFrame`. On a miss, use `Matrix::resolve`.
The frame fixes both base and destination; there is no cross-frame reuse.
Voice sources, expression, ramps, pitch, oscillator and filter states, fades
and feedback still advance independently. The scratch is bounded (two inline
entries), serial and allocation-free by construction. Keep the source and via
arithmetic synchronized with `Matrix::target_value` if that code changes.

## Reproduce later in an authorized, quiet build slot

From this worktree with the pinned cached toolchain/dependencies, record the
base and complete experimental diff, CPU, affinity, power mode and build flags.
Run the following with no other benchmarks or builds active:

```bash
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_NET_OFFLINE=true
cargo test --release --locked -p rizz-engine --lib local_cutoff -- --test-threads=1
cargo test --release --locked -p rizz-engine --lib forge_live::control_probe::local_cutoff_service_time -- --ignored --exact --nocapture --test-threads=1
```

Require three passing regressions and one ignored timing test in the first
command; require one selected timing test in the second. The regressions
exercise cancellation, nonfinite via, sub-f32 key differences, base changes,
both cutoff stages, different release/attack ramp histories and two live
instruments across 560 irregular blocks with edits. Run the second command
**eight times total**, each in a fresh process. Keep the exit status and full
test summary for every command. Expect 12 timing rows per run (96 total);
match `trial=LocalCutoff(` anywhere on the line because libtest can prefix
the first row with the test name.

`forge_live/control_probe.rs` alternates A/B and B/A every block. A is normal
voice-local evaluation, B enables the memo; both call `render_live_block`.
Each side processes eight independent alternating Pine Resin / Soft Focus
instruments, 48 kHz, 256 frames, 120 BPM, four rotating chords with 18,000
frames held per 24,000-frame beat and overlapping releases. Each of three
cases runs both with static controls and with eight-frame automation points
for cutoff, morph, level, wheel, pressure and bend:

| Case | Purpose |
|---|---|
| Stock | Unedited pad pair; shared global LFO only. Detect overhead. |
| Cohort | Add ENV1 × velocity, pressure × velocity, bend × wheel on cutoff 1. Expect equal sums within chords. |
| Keyed | Also add key tracking to disrupt consecutive hits. Exposes miss cost and the effect of sparse route traversal. |

Require **bit-identical f32 samples in both planes of every instrument**, including
warmup, non-silent finite musical PCM, no dropped events or invalid samples,
and zero guarded allocations/reallocations/deallocations on both sides. The
harness asserts these, checks the allocator is installed, and times all eight
serial renders together. Preparation, event conversion, parameter writeback,
PCM comparison, graph mixing, inserts and device I/O are outside the timer.

After 188 warmup blocks expect `n=1125` per side per case. Record mean, p50,
nearest-rank p95/p99, max µs, strict misses above 256/48000 s (5,333.33 µs)
and longest consecutive miss run. For each case/density report the median
and range of the eight paired B/A ratios for mean, p95 and p99, and all
miss counts/bursts. Reject any PCM/guard failure. Investigate inconsistent
pair direction, worse tails or misses, especially on Stock and Keyed; separate
wall-time noise from thread CPU before inferring real-time headroom. This
paired test build cannot establish device xruns, production speed or benefit
on presets without local cutoff routes.

## Validate and summarize the eight timing logs

From the repository root, pass the eight complete, plain UTF-8 timing logs
in run order (one invocation per file, no color or line prefixes). Keep the
regression log separate. Example with Bash and Python 3, standard library only:

```bash
python3 -B tools/forge_perf/test_cutoff_report.py -v
python3 -B tools/forge_perf/cutoff_report.py run-{1..8}.log
```

The CLI checks the selected test and passing libtest summary, all 12 unique
rows per file, service-time consistency and duplicate runs. On error it exits
nonzero without a partial report. The Markdown table pairs B with A **within
each file** before taking the median and range; each `misses/longest` pair is
listed as A→B in argument order. Ratios use the printed two-decimal timings.
Check process exit statuses, build provenance and regression results separately.
