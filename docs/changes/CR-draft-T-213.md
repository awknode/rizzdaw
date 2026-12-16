# T-213 · Portable render math and reference hashes

## Status

Draft, 2026-12-16. The owner approved the **isolated Q4 experiment only**
following the [PR #2 request](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7708935107).
Q8 activation and a one-time reference change require a second decision
after measurements.

## Reason

[Q4 and Q8](../next-level/q-foundation.md#q4--portable-deterministic-math-astra)
target byte-identical float32 showcase renders on Linux and Windows.
Replacing a math function can change audio even when the displayed values
agree. The decision needs both exact rendering evidence and a cost estimate
for [R-PERF-01](../SPEC.md).

## Old behaviour

Render-path transcendental functions use the platform implementation.
The foundation audit reports differences of up to 13 LSB across platforms.
Existing Linux render hashes, Inspire tables, routing v1 and project
round-trips are regression checks. They remain the default during Q4.

## New behaviour

1. **Q4 experiment.** On an isolated branch, prototype `rizz_dsp::math`
   with pinned `libm` 0.2.16 for `sin`, `cos`, `tan`, `exp`, `exp2`, `ln`,
   `log10`, `powf` and `tanh`. Preserve call-site precision and operation
   order. Check independent input/output bit vectors, including signed zero,
   boundary cases and finite extremes, before comparing full renders.
2. **Check the resolved implementation.** The workspace graphs at `a505d58a`
   include `libm/default` and `libm/arch` on both targets below. Disabling
   defaults on one new direct dependency alone cannot ensure identical
   code paths. Audit feature unification in CLI, desktop, bench and combined
   builds. Evaluate `force-soft-floats` separately for its workspace-wide
   impact before choosing the backend.
3. **Prove the proposed result.** Inventory render-affecting sites including
   table generation and offline preparation. Use a disposable comparison
   build for the complete proposed substitution. Match frame count, rate,
   channels and every float32 sample bit across Linux and native Windows.
   Record each old and proposed hash, first mismatch and maximum absolute
   error. A discrepancy blocks promotion, even below one PCM24 step.
4. **Measure cost.** Alternate baseline and candidate order on each host
   with matched release settings and inputs. Keep individual R-PERF-01
   timings and hashes. Report median added render time as
   `100 × (candidate time / baseline time − 1)` and verify ≥8× real time.
   Require <3% overhead for blanket callback use. Record Forge p95, p99,
   p99.9, maximum and missed deadlines independently. Otherwise review
   particular sites or preparable calculations and repeat parity checks.
5. **Q8, only by subsequent approval.** One module per commit. Verify each
   against the proposed reference with the remaining sites supplied by
   the same comparison build. Before switching defaults, require that the
   final tree alone reproduces it. Keep the old manifest and authorize a
   single reviewed replacement, including Inspire. No incremental refresh
   of expected output from the implementation under test.

## Affected crates and tasks

Q4 (T-213), Q8, `rizz-dsp`, `rizz-engine`, the integrator-owned dependency
resolution and render checks, the Windows verification owner and V13.
Verify the audio callback invariants in [the RT checklist](../next-level/verification.md).

## Compatibility impact

No core trait, persisted field, project migration or procedural seed change
is proposed. Existing printed media stays intact. Re-rendering an old
project under Q8 could produce different samples. If either decision is
declined, retain the existing production math and reference hashes.

## Checks to rerun

Read-only feature discovery performed on the integration candidate:

```sh
cargo tree --offline --locked -e features -i libm --prefix none --depth 2
cargo tree --locked --offline --target x86_64-pc-windows-msvc -e features -i libm --prefix none --depth 2
```

After authorization, run `bash scripts/check-linux.sh`, native
`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`,
`cargo test --locked -p rizz-persist --features fault-injection`, and the
[milestone gate](../next-level/verification.md) on the documented inputs.
Include the scalar and stereo oracles, allocation guard, routing v1,
block/seek parity, factory, showcase, J1, J2 and the R-PERF-01 and Forge
measurements. Record exact pins, flags, compilers, feature graphs and
per-host artifacts.

## Reproducing the isolated comparison

Use Python 3.11+, a fresh evidence directory, Git and the pinned native
toolchain. On Windows use a short local path. From the T-213 checkout:

```sh
python -B tools/q4_probe.py ../q4-preflight --preflight
python -B tools/q4_probe.py ../q4-capture
python -B tools/q4_probe.py ../q4-linux --compare ../q4-windows
```

Linux runs the second command inside the serialized build slot. Copy each
complete capture to the comparison host and run the last command from the
exact same commit. The probe builds the control CLI and benchmark before
changing 137 calls in 45 source files in a disposable Git export. Four calls
are in core: clip gain and the logarithmic parameter mappings. One is the
media pitch ratio. Both temporary dependencies resolve the same library
as DSP. Neither feature by itself substitutes audio calls in a normal checkout.

The first release run at `c66ecd2e` stopped on the binary64 power vector.
Both library modes rounded `0.5^1.5` (binary64) and `tanh(0.5)` (binary32)
one step low. The experiment now computes octave ratios with `exp2` and
rounds binary32 saturation from binary64. Additional independent vectors
cover small magnitudes, sign changes and argument reduction. See the bounded
small-signal series and double-angle branch in [math.rs](../../crates/rizz-dsp/src/math.rs).
The vectors check specific inputs; they do not prove universal correct rounding.

The first variant uses the library's default architecture features, the
second requests forced software math. The archive retains vector logs,
compiler and build options, resolved CLI graphs, substitution sites, Float32 WAVs, hashes and
six R-PERF-01 timings per variant. Listen for artifacts separately. Each
variant must return the same sample bits at blocks 512, 64 and 4096. The
comparison reports platform drift in the control, and fails if either
experimental sample payload differs across hosts. Check the 8× throughput
and added-time figures independently; the comparison exit code covers
audio parity, not performance or callback safety.
