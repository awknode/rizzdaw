# T-216 · Forge V0 independent Astra review (Linux)

Reviewed `bc0699a..89152e9` on 2026-12-14. **Request changes before V0 sign-off.**
The standalone red gate behaves as intended. The reasons to hold are contracts
that downstream builders would otherwise have to invent or implement differently.
Paths below are relative to `docs/` or `crates/rizz-dsp/src/` unless qualified.

## Resolve before freezing the interfaces

1. **One modulation order.** `forge-design.md:109–111,177–182` smooths normalized
   controls before the matrix. `next-level/m-modulation.md:26–31` requires
   automation → summed normalized modulation → taper → smoothing. With a log
   cutoff these differ even for an unmodulated parameter ramp. Specify what
   crosses the engine/Forge boundary (unclamped sums vs finished values), where
   external and voice contributions combine, and who owns smoothing and previous
   sample state. Avoid double taper/smoothing. Test a simultaneous external and
   voice route of opposite signs crossing a bound, and a cutoff step across
   different host blocks. Define whether per-voice routes can change global
   LFO controls without breaking shared phase.
2. **Make the V5 voice lifecycle implementable.** `forge/voice.rs:19–25` has
   no assigned slot or gate transition result from `on/off`; `advance` emits
   only slot, pitch and gain. A renderer cannot tell which oscillator to seed,
   which ENV1 to release on lane reuse, or when to retain an outgoing fade.
   Nor can the manager learn external envelope completion/quietness or accept
   changes to `glide.time` after prepare. This matters even for two equal-key
   notes with different release ages. Specify ownership and bounded slot/gate
   events, level/completion feedback and live controls, or explicitly put that
   DSP inside the manager with the corresponding inputs. Add a red lane-reuse
   and repeat-steal case covering `forge-design.md:94–99` and V5.
3. **Close the rate-pattern handoff.** J1 requires rate recording and identical
   reopen. M7 (`next-level/m-modulation.md:133–152`) explicitly names
   `lfo<n>.pattern`, yet the closed `schema/forge-patch.schema.json:10–34`,
   registry (`forge-design.md:133–139,158–170`) and `forge/lfo.rs:27–49` have
   no pattern seam. Waveform steps are not rate steps. As for V7, name an
   owner for the coordinated schema/registry extension before enabling M7,
   define a bounded reference or payload, and specify how phase is supplied
   for reset/continuous/hold. Multiplying absolute tick by the *current* rate
   alone cannot recover continuous phase after a change. Require a seek into
   step 3 and save/reopen test. No M7 implementation required on V0.
4. **Make the compatibility representation unambiguous before CR approval.**
   `forge-design.md:11–16,189–196` says both same v1 pattern payload per clip
   and consolidated track print retaining original clip placement in the score.
   A single note list cannot reconstruct multiple clip identities, trims and
   placements. Specify where original clips live, which media are audible to
   old/new readers, bounds for consolidation, and how to invalidate the print
   on automation, macro or external modulator edits. Test overlapping clips,
   a shared release tail and an automation-only edit through old-reader resave.
   Preserve the CR's opaque unsupported-version rule. This is a design gap,
   separate from actually implementing persistence and printing in later cards.

## Other findings and cross-packet decisions

- **Unknown key edge case:** Python Draft 2020-12 accepts the literal field
  `"filter1.cutoff\n"` because `$` can match before a final newline. Also check
  sync/source/destination strings (`schema/forge-patch.schema.json:13–23,44,51`).
  Require exact registry membership, use portable strict end checks or exclude
  line terminators, and add negative fixtures. Raw byte/duplicate-key limits
  and semantic checks at `forge-design.md:184–187` still need a real decoder.
- **A1 vs acceptance, not a V0 DSP defect:** `next-level/a-agent.md:28–43`
  uses 150–2,000 Hz and P90−P10 depth; `next-level/acceptance.md:8–11,28–36`
  uses 200–2,000 Hz and peak-to-trough. Keep separate named J1 measurements
  unless reconciled by the integrator. Don't substitute the preset ±3% test
  for J1 ±2% at 140/150 BPM. A1 true-origin review agrees with the offline
  plan; use full export/crop beyond 600 s if no checkpoint. J2/J3 require
  per-beat rate detection and mix/agent evidence beyond this card.
- **Timing:** division periods are exact at 960 PPQ; never accumulate rounded
  frames. At 140 BPM/48 kHz tick 320 rounds to frame 6857, whose continuous
  tick is just below 320. Define the edge convention and test the rendered
  square transition against the time map; `forge/lfo.rs:73–91` tests exact
  tick inputs only. V8 chase differences are described as a future fixture
  (`forge-design.md:63–70`), not demonstrated by the V4 red test.

## RT checklist and pending integration

No new callback path in this diff. Division uses validated private fields,
bounded arithmetic and no heap, locks, I/O or lazy initialization. Table build
returns an Arc on the worker side; playback borrows. Test panics are test-only.
Fixed capacities, worker prep, logical delay invalidation, bounded live chase,
prelinked compatible state transfer, retirement, nonfinite counting and denormal
handling are design commitments (`forge-design.md:21–70`), not measured facts.
Verify small-loop repeated wraps, maximum event density, state/seed continuity,
smooth modulation, allocation guard, old Inspire goldens, repeat and range
parity at 64/256/480/512/4096 in V8. V13 must measure both ≥40× offline and
≤5% core. No production DSP safety or performance sign-off from silent stubs.

Pending integrator work, not blockers on its own: accept/number the draft CR,
wire module roots and existing rustfft for V1, coordinate V2/V4 moves and
re-exports (including the `super::Seed` import), then plan/render, catalog
and persistence changes. Keep expected-red tests out of a required green
workspace gate until implemented. V1–V5 still owe their full numeric and stress
suites; the six probes below establish entry contracts only.

## Reproduction

`git diff --check bc0699a..89152e9` exited 0. Standalone check with installed
toolchain (output filtered to test results and panic sites; scratch removed):

```bash
d=$(mktemp -d /tmp/opencode/t216-review.XXXXXXXX) || exit
trap 'rm -rf -- "$d"' EXIT
export TMPDIR="$d" PATH="$HOME/.rustup/toolchains/1.100.1-x86_64-unknown-linux-gnu/bin:$PATH"
rustc --edition 2024 -D warnings --test crates/rizz-dsp/src/forge/harness.rs -o "$d/test" || exit
"$d/test" --test-threads=1 | grep -E 'test |panicked'
exit ${PIPESTATUS[0]}
```

Compile 0; test process **101 as expected**, 2 division tests passed, 6 failed,
0 ignored. Failures in `forge/`: V1 `osc.rs:43` missing bank, V2 `filter.rs:63`
cutoff, V3 `env.rs:48` half attack, V4 `lfo.rs:90` square, V5 `matrix.rs:57`
via sum and `voice.rs:76` glide. V1 oscillator and V3 legato assertions are
behind earlier failures; they did not execute.

```bash
python3 -B - <<'PY'
import json,jsonschema
s=json.load(open('docs/schema/forge-patch.schema.json'))
v=jsonschema.Draft202012Validator(s)
v.check_schema(s)
for k in ['filter1.cutoff','bogus','lfo1.pattern','filter1.cutoff\n']:
 print(repr(k),v.is_valid({'version':1,'set':{k:0.35}}))
PY
```

Exit 0; metaschema accepted, results True, False, False, True respectively.
Review only: no Cargo, workspace gates, production renders, J1–J3, Windows or
network checks. I did not access forbidden sources (§0.2).

## Follow-up verification and verdict · a16992f · 2026-12-14

**Astra sign-off for V0 design and executable red contracts.** This supersedes
the earlier hold. All four design objections are resolved:

- Compared `git show 88a79e7:docs/modulation-design.md` (per-sample order and
  clock/state) with `forge-design.md:190–218,242–249`. Both pass exact plain
  base and unclamped ordered f64 offsets, preserve base bits on cancellation,
  and give Forge sole ownership of final clamp, taper and smoothing. Shared
  LFO scope and rounded frame 6857 agree. M2 must supply the consumer's delayed
  timeline position; keep prepared exact seeks distinct from live chase.
- `forge-design.md:220–240` and `forge/voice.rs` give the renderer synchronous
  gates, generation IDs, completion/level feedback, live glide and bounded
  repeat-steal residuals. Lane reuse no longer depends on matching pitch.
- `forge-design.md:251–271` reserves the closed M7 payload and assigns coordinated
  enablement; V4 accepts resolved phase. A1 and J1 measurements stay distinct.
- `forge-design.md:273–end` and the revised draft CR specify one backing clip,
  bounded editable originals, print invalidation and legacy fallback. V8/V9
  still need the actual old-reader, automation-only edit and tail-limit tests.

Checks at clean HEAD `a16992f`:

- `git diff --check bc0699a..a16992f` → 0.
- `python3 -B crates/rizz-dsp/src/forge/schema_contract.py` → 0, two tests
  passed, including strict token endings (previous newline finding closed).
- With `d` from Python `tempfile.TemporaryDirectory(dir='/tmp/opencode')`,
  `TMPDIR` set to it and installed rustc 1.100.1:
  `rustc --edition 2024 -D warnings --test crates/rizz-dsp/src/forge/harness.rs -o "$d/test"`
  → 0; `"$d/test" --test-threads=1` → 101 as intended. Both division tests
  passed; V1/V2/V3 one each, V4 three and V5 eight failed against placeholders
  (14 red, zero ignored). Temporary directory removed on context exit.

No new callback path. Integrator CR approval and wiring remain pending. No Cargo,
RT instrumentation, renders, journeys or performance checks run in this review;
the original downstream verification obligations stand. No new CR or dependency
requested. I did not access forbidden sources (§0.2).
