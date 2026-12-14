# T-179 / P1 — stereo layout policy and native fixture contract

Linux x86_64 6.12.113+deb13-cloud-amd64, 2026-12-14, sparse checkout.
Base `87327959d0398a707e6cd34f948da75589afded9`, red `01809e3`, candidate
`6f0631bf7049c5796205c721f69256024a879b66`. Independent review pending.
Host adapters and cache behavior are still on the original path.

## P2/P3 handoff

`rizz_plugin::layout` is internal to the application, with no core/wire
changes. Main thread only. Call `checked_count(Direction, i64)` before
enumerating **each** native set, including events and negotiation arrays.
`Inventory::capture(inputs: i64, outputs: i64, notes: bool, precision:
Precision, get: FnMut(Direction, u32) -> Result<Port, E>)` checks both audio
counts before the first callback. Return a `Port {id: Option<u32>, role:
Role, channels: i64, default_active: bool}` for each physical slot. Widen
before converting to unsigned sizes. Use `None` for VST3 IDs. Preserve
CLAP flags/IDs and native speaker layouts separately. Check ABI status and
arrangements, including matching channel counts and true stereo. Failed
native query → `CaptureError::Probe(dir, index, E)`; policy failure →
`CaptureError::Unsupported(Unsupported)`. Don't turn creation errors into
unsupported. Notes = verified usable native note input on index zero.

`inventory.ports(dir)` is ordered, index = physical index. Use class/feature
information plus roles and notes for trusted classification. Never infer a
synth solely from count. `inventory.plan(Kind::{Effect,Instrument},
Policy::{Strict,Deactivate,Neutral}, max_frames: usize)` validates budgets,
returns `Plan` borrowing the inventory. `main(dir)`, `note_input()` and
`ports(dir)` (index, port reference, `Disposition`) describe every slot.
Keep the original tables; present only the usable stereo path to the mixer.
No inferred consent. Reprobe after restore, negotiation (including declines)
and rescans. `Strict` refuses extras, also the rollback switch. See
[accepted preview caps and rollback](../changes/CR-007.md).

Direct public references consulted: VST3 [component](https://raw.githubusercontent.com/steinbergmedia/vst3_pluginterfaces/master/vst/ivstcomponent.h)
and [processor](https://raw.githubusercontent.com/steinbergmedia/vst3_pluginterfaces/master/vst/ivstaudioprocessor.h);
CLAP [ports](https://raw.githubusercontent.com/free-audio/clap/main/include/clap/ext/audio-ports.h),
[activation](https://raw.githubusercontent.com/free-audio/clap/main/include/clap/ext/audio-ports-activation.h)
and [process](https://raw.githubusercontent.com/free-audio/clap/main/include/clap/process.h).
VST3 defaults are wishes; buses initially inactive. Deactivate unused buses
explicitly; keep valid channel-pointer arrays even when samples may be null.
CLAP starts active. For disabled ports supply all samples neutral and all
corresponding constant bits set; if activation unavailable use `Neutral`
only with valid cleared samples and discard buffers. Active samples cannot
be null in either format. Refusal is not a successful deactivation.

## Independent expectations, physical order

Compile-time selectors (set on the **fixture build only**). For VST3 set
`RIZZ_VST3_LAYOUTS=1` when building `--manifest-path test-support/rizz-vst3-fixture/Cargo.toml`.
Gain and Synth stay at 0/1; new CIDs use `uid(0x52495A5A, 0x46585452,
0x42555353, index+1)`. For CLAP build `-p rizz-test-plugin` with
`RIZZ_CLAP_LAYOUT=<case>` and add `--features instrument` for aux/multi
only. One class per build `org.rizzdaw.layout.<case>`; copy the artifact
before the next build. With selectors absent, discovery remains the original
two VST3 classes or one original CLAP class. M = stereo main, A = mono aux,
B = stereo aux. Event/notes bus 0 on the two instrument cases only.

| VST3 index/name | CLAP case | Audio in → out | Expected |
| --- | --- | --- | --- |
| 2 Key | key | M,A → M | Effect; disable key. VST3 gain 0.5, latency changes 0→1 on activation; CLAP gain 1, 7 samples. Real delay. |
| 3 Aux | aux | A → M | Instrument; no main input, VST3 deactivate A, CLAP supply silent A. |
| 4 Multi | multi | none → M,A,B | Instrument; discard extras. When active A=+0.125, B=(+0.25,−0.25); never sum into M. |
| 5 Change | change | M → M then M,A → M | Load own saved state while inactive; enumerate again and disable new key. CLAP requests LIST rescan if supported. |
| 6 Mandatory | mandatory | M,second main → M | Reject ambiguous duplicate mains (CLAP deliberately malformed second main is mono). Separate policy test rejects `RequiredExtra`. |
| 7 Invalid | invalid | invalid → M | Reject before iteration: −1 VST3, `u32::MAX` CLAP. |
| 8 Fail | fail | M,A → M | First output activation fails VST3; undo input before retry. CLAP first plugin activate fails after key disable; restore port state before retry. |
| 9 Decline | pass | M → M | VST3 arrangement declined, actual stereo unchanged, gain 0.5. CLAP unchanged stereo, gain 1. |
| 10 Pass | pass | M → M | Strict fallback passes unity. |
| — | neutral / refuse | M,A → M | No activation extension / refuses disable. Keep A active and silent if safe, otherwise explicit failure. |

VST3 parameters and notes follow legacy Gain/Synth (`1`/`2`). CLAP effects
keep gain/latency/state/counter/transport behavior. Main ID 0 each way,
key ID 90. Activation v2 and draft-2 on key/change/fail/refuse, inactive
only. Synth retains Pulse state, level 73, notes ID 42, timing checks,
7-sample delay, 5-sample release, opposite polarities. Main output ID 23;
aux input ID 91 or extra outputs IDs 90,89. No activation extension on these
synth cases. Multi probes require cleared output scratch on every call.

## Linux checks and observations

Run from worktree root. Prefix for each Cargo invocation:
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/c179 CARGO_BUILD_JOBS=1`
then any indicated selector then `cargo ...`. `F` below denotes
`--manifest-path test-support/rizz-vst3-fixture/Cargo.toml`, `T` denotes
`--target-dir /tmp/opencode/c179/red` (isolated within the assigned target
while desktop compiled). Debug/test profile, no incremental or debug symbols.
Counts exclude nested self-spawned tests. Exit 0 and no failures or ignored
tests unless noted. Four pre-existing unused workspace dependency warnings.

* Base: `cargo test --locked F` 4 passed; `cargo test --locked -p rizz-plugin -p rizz-plugin-clap`
  72 passed (22+21+9+9+3+5+3), 1 X11 editor ignored.
* Red: `RIZZ_VST3_LAYOUTS=1 cargo test --locked F T` exit 101, 3 passed,
  2 failed: expected 11 classes got 2; optional class lookup refused.
  Candidate same command: 8 passed. `cargo test --locked F T` also 8
  passed (4 opt-in tests return early without selector). Exercised live COM
  factory/vtables, failed activation then incomplete/complete rollback and
  two activation cycles, state requery, unchanged fallback, missing bus and
  null pointer-array rejection, null inactive samples, actual delayed impulse,
  mismatched extra width, distinct outputs and main silence flags.
* `RIZZ_CLAP_LAYOUT=<case> cargo test --locked -p rizz-test-plugin T`
  for key/refuse/neutral/invalid/change/fail/mandatory/pass: 5 passed each;
  aux/multi with `--features instrument`: 6 each (extra-output assertion
  only runs for multi). Includes rollback/retry at fixture-logic level,
  CLAP raw buffers with stale sample and missing mask, short prefix, second
  call poisoned output scratch. These counts do not imply host support.
* `RIZZ_CLAP_LAYOUT=key cargo build --locked -p rizz-test-plugin T` and
  `RIZZ_VST3_LAYOUTS=1 cargo build --locked F T` produced debug .so files
  SHA-256 `59a24c39e94a96c006189e012c1bcb1e5439562fd8a16087d0e3e2c32a33a93e`
  and `216c3572023284f72a6ac9d6f6e5fb33be1faa6e96bbd740bf474d4b64df2325`.
  `python3 -` inline ctypes smoke loaded CLAP `clap_entry`, factory count 1,
  audio input count 2, v2 activation refused index 2, disabled index 1,
  plugin activated 48 kHz min 1 max 64, rejected port change while active,
  processed 9 frames with mono zero key mask 1 and stereo impulse (1,−0.5)
  exactly at frame 7; stopped/deactivated/re-enabled key; two cycles passed.
  Raw artifacts under assigned disposable target removed after checks.
* `cargo test --locked -p rizz-plugin layout:: T` 4 policy tests passed
  before adding timing diagnostic. Independent negative boundaries include
  −1/33/i64::MAX counts, widths −1/0/65/i64::MAX, F64-only, invalid and
  duplicate IDs, failed query, missing or misplaced mains/notes, mandatory
  extra, zero and overflowing block. Accept 32 ports, width 64, 128 channels
  and 786432 total samples; reject 129, 4097×128 and 4096×193. Strict
  stereo accepted, strict extra rejected, neutral/disabled plans retain order.
* `cargo test --locked -p rizz-plugin T capture_and_plan_cost -- --ignored --nocapture`
  1 passed. Concurrent builds, unoptimized, 100 warm-ups then 10,000 capture
  + plan operations, unique descending IDs, 4096 frames: 56.31044 ms for
  one stereo pair each way, 1.263618416 s for 32 each way. Inventory size
  1576 bytes. Diagnostic only; no callback/device performance claim.
* `cargo fmt -p rizz-plugin -p rizz-test-plugin --check`, `cargo fmt F --check`,
  `cargo clippy --locked -p rizz-plugin -p rizz-test-plugin --features instrument --all-targets T -- -D warnings`
  (before timing test), `RIZZ_VST3_LAYOUTS=1 cargo clippy --locked F --all-targets T -- -D warnings`,
  `git diff --check`, `git diff --cached --check` passed. During development
  `cargo check --locked -p rizz-test-plugin --features instrument T` initially
  returned 101 (two unborrowed descriptor strings); corrected before tests.
  `cargo check --locked -p rizz-test-plugin --features instrument` passed;
  final `cargo clippy --locked -p rizz-plugin -p rizz-test-plugin --all-targets T -- -D warnings` passed.
* Final `cargo test --locked F` and `RIZZ_VST3_LAYOUTS=1 cargo test --locked F`
  each 8 passed (selector qualification above); `cargo test --locked -p rizz-plugin layout::`
  4 passed / 1 timing ignored. `cargo test --locked -p rizz-plugin -p rizz-plugin-clap`
  76 passed / 2 ignored (timing and X11). Original discovery, print and
  live plugin tests still work.
* `cargo test --locked -p rizz-engine --test live_instrument --test transport --test rt_safety`
  34 passed (5+10+19); `cargo test --locked -p rizzdaw --test instrument_print`
  2 passed; `cargo test --locked -p rizzdaw-cli --test cli` 11 passed.
* Preview `cargo test --locked -p rizz-engine --test effect_lanes --test live_instrument --test routing_time --test rt_safety`
  32 passed (4+5+4+19, overlapping suites). `cargo build --locked -p rizzdaw-cli -p rizz-test-plugin -p rizzdaw`
  timed out at 240 s then succeeded on retry. With `RIZZ_FLOW_BIN=/tmp/opencode/c179/debug`
  and `RIZZ_LIBRARY_FIXTURE=/tmp/opencode/c179/debug/librizz_test_plugin.so`,
  `cargo test --locked -p rizzdaw --lib session::lanes -- --include-ignored`
  and `cargo test --locked -p rizzdaw --lib session::library -- --include-ignored`
  each exited 101 before running tests: `include_bytes!` in
  `apps/rizzdaw/src/app/previews/tests.rs:10` needs the intentionally
  excluded `examples/night-market/Night Market.rizz.json`. Repeat both in
  a full integration checkout.

## RT review and remaining gates

No new callback path in the application. Policy uses fixed arrays; checks
counts before querying, limits width before summing, checks multiply before
allocation, bounded ID scan, no native handles. Fixture success paths use
preallocated lines, stack, raw native buffer checks, atomics and existing
event iterators. State, extension discovery and descriptor work remain off
RT. CLAP wrapper errors may emit diagnostics; invalid fixture calls belong
outside guarded live playback. P2/P3 still need real checkout, guarded host
calls, printing and reactivation with these optional layouts. Fixture-side
checks cannot prove pointer provenance or buffer lengths across a broken ABI.
P4 must re-evaluate derived cache successes before enabling main-only.
Windows, hardware, licensed plugins, full integration gates and GUI journeys
are outside this focused Linux assignment.
