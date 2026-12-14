# Rune integration ledger

## Studio parity push · `dc35ed0` · task/R3-studio

The [command inventory](desktop-parity.md) has 58 direct and four alternative
routes in Studio. This counts invocation, not equivalence of each underlying
workflow. [Hands-on guide](studio-parity.md) · [Windows checks](windows-handoff.md).

- Added trusted instrument activation and native editor controls with the
  shipping host's floating top level. An initial editor test detected that
  closing alone was committing runtime counters. Closing no longer invents
  changes. Explicit saves, collection and export capture every live instance
  independently from undo history, preserving offline blobs.
- Added MIDI file interchange, checked FLAC and MPEG-1 Layer III import,
  auto-crossfades, multi-pass and loop-punch capture, Touch/Latch/Write,
  compact mixer/device dock, keyboard help, styles and diagnostics. Review
  fixes include retrying failed automation passes, guarding curved punches,
  bounded per-pass preflight and recovery of all returned WAV paths.
- Studio reuses the desktop's loopback worker and pairing writer. V1 is
  status-only or explicitly playback-authorized. The socket test covers
  denied actions, mismatched session, interrupted requests and transport.
  Proposals stay disabled until authenticated v2 is available.

Linux, from the checkout root with the Rune environment, ran the same
formatting, strict Clippy, cleanroom and `cargo test --locked --manifest-path
experimental/rune/Cargo.toml --quiet` gates as R2. **162 passed, three ignored**;
25 Python tests passed. The two optional plugin tests also passed separately:

```sh
cargo build --offline --locked --target-dir /tmp/opencode/r3-instrument-target -p rizz-test-plugin --features instrument
RIZZ_TEST_EDITOR=1 RIZZ_TEST_PLUGIN=/dev/shm/c181/debug/librizz_test_plugin.so \
  RIZZ_TEST_INSTRUMENT=/tmp/opencode/r3-instrument-target/debug/librizz_test_plugin.so \
  xvfb-run -a bash /tmp/opencode/rune-env cargo test --locked --manifest-path experimental/rune/Cargo.toml --lib controller::plugins::tests --quiet -- --ignored --test-threads=1
```

These local paths select a retained project-owned CLAP effect and a separate
instrument build. Xvfb exercised editor open/close. Native Win32 windows,
commercial plugins, recording hardware, listening and GPU timing require
separate runs. The dependency-policy and production migration gates stay open.

## Studio tools · task/R2-studio · `b76e7fb`

The [hands-on route](studio-parity.md#tools-bank) now spans two banks of ten
workspaces. See [changes since the 62-command audit](desktop-parity.md#r2-additions).
Use disposable projects. Studio shares the production plugin host and scanner;
the recorder adapter imports the desktop's headless capture modules by path.
Plugin grants are session-local. Replacing a saved state submits a temporary
plan without that processor, waits for retirement and restores the new snapshot.
The intermediate plan never enters history. Restart requests follow that same
retirement path. External effects use blocking, isolated owner-thread export.

Linux checks from the checkout root with the local Rune environment:

```
cargo fmt --manifest-path experimental/rune/Cargo.toml --check
cargo clippy --locked --manifest-path experimental/rune/Cargo.toml --all-targets --quiet -- -D warnings
cargo test --locked --manifest-path experimental/rune/Cargo.toml --quiet
RIZZ_TEST_PLUGIN=/dev/shm/c181/debug/librizz_test_plugin.so cargo test --locked --manifest-path experimental/rune/Cargo.toml --lib approved_effect --quiet -- --ignored
pwsh -NoProfile -File scripts/cleanroom-check.ps1
```

141 passed, two ignored in the standard run. The separately enabled CLAP
fixture passed activation, render, immediate removal/undo/redo, live gain edit,
undo/redo and save/reopen. Studio's child scanner also found the fixture.
Formatting, strict Clippy and cleanroom passed. In `experimental/rune/tools`,
`python3 -B -m unittest bench_test stress_test test_gallery tests.test_tree_check`
passed 25 tests. Rune interaction tests include switching banks at minimum size,
previewing Ideas without editing, applying and undoing in Arrange. Input and
device loss tests use fake backends. Real hardware, native Windows, commercial
plugins, listening, GPU timings and the production Windows gate remain open.

Review changes protect comp overlays and tempo, verify all media before save,
stage stretch and bounce files privately, keep failed take paths recoverable,
and allow retry after incomplete collection. File and module operations assume
trusted local inputs without concurrent writers. Prior dependency review
findings remain open. This build is for evaluation.

The [10k replay](stress.md) kept 369 visible clips, offscreen selection
(`tree_check.py --selected none`), 24 tab stops and two animating frames.
Linux software rendering exceeded 16.67 ms on 19/87 post-startup frames.
This is still above the target; native submission timing remains a separate gate.

## Integrated Studio · task/R-parity

The [test route](studio-parity.md) supersedes the earlier separate-process
notes below. [Desktop parity baseline](desktop-parity.md) compares the original
`1ffd283` preview against main `745e4ab` (0.9.0). The base recorded below is
historical. `git diff 745e4ab HEAD -- crates/rizz-core crates/rizz-engine crates/rizz-persist`
was empty at `5c8986d`; no main merge or production packaging is required to
try this preview. Status remains partial, with native and hardware gates open.

- New / Open / Import / Save as and guarded close use Rune dialogs. Immutable
  history, selection, transport, mixer, FX, editing, native synth and rack
  recipes, routing, prints, export and recovery now share one owner.
- Independent review identified Windows sibling paths, reduced snapshot space,
  lock and pair guards, stale dialog completion, FX cancel under queue pressure
  and empty-track creation. Follow-ups compare canonical parent directories,
  check the reduced admission limit, bind callbacks to a per-open ID, update
  builtin scalar slots directly (also on cancellation) and expose Add track.
- Linux null-driver tests cover New → import → Undo/Redo → cancel discard →
  Save as → reopen → move/copy/paste → tempo/loop → mixer → filter → 24-bit
  loop render → reopen. All five demo songs have save/reopen coverage on copies.
- At 1280×720 the zoomed 10,000-clip replay initially failed keyboard admission
  (25 stops). A single keyboard tempo slider with two pointer targets restored
  24 stops. The 88-frame settled run at `5c8986d` ended with 369 visible clips,
  no visible selection, 5.421:1 minimum sampled contrast and 19/87 over-budget
  post-startup frames on software Vulkan. This is not a hardware FPS result.
- PowerShell Core on Linux exercised `studio.ps1 -BuildOnly`. A stub Cargo
  command verified all five staging paths and silent default; each staged file
  was then opened by the real headless binary. Native MSVC, PowerShell on
  Windows, file dialogs, device playback and GPU timing remain outstanding.
- The experimental dependency policy still rejects 23 Git sources and two
  BSL-1.0 licenses (`error-code`, `clipboard-win`). Reproduced with
  `cargo deny --offline --manifest-path experimental/rune/Cargo.toml check licenses sources`.
  No changes to the production dependency allowlist. The production Windows
  gate and fault-injection suite are not part of these nested checks.

### R-parity handoff · partial

Artifacts: `experimental/rune/src/{bin/studio.rs,controller,studio}`,
`experimental/rune/tools`, and `docs/rune`. No new dependencies or shared
contract changes. Commands run from the task root with the Linux environment
wrapper `bash /tmp/opencode/rune-env`:

```sh
cargo fmt --manifest-path experimental/rune/Cargo.toml --check
cargo clippy --locked --manifest-path experimental/rune/Cargo.toml --all-targets --quiet -- -D warnings
cargo test --locked --manifest-path experimental/rune/Cargo.toml --quiet
python3 -B -m unittest discover -s experimental/rune/tools -q
python3 -B -m unittest discover -s experimental/rune/tools -p '*_test.py' -q
python3 -B -m unittest discover -s experimental/rune/tools/tests -q
python3 -B experimental/rune/tools/capture.py
pwsh -NoProfile -File scripts/cleanroom-check.ps1
```

Passed: formatting, strict Clippy, 90 Rust tests (1 ignored), 25 Python tests,
32 captures including the ten interactive panel/command views, 18 arrangement
tree checks, clean-room scan. The gallery's first routing assertion expected
a Next button despite every lane fitting on screen; it now checks the always
available group-bus action. The earlier 12 pt toolbar overflow was fixed in
layout. The dependency policy failure above remains open. Next: native desktop
testing and remaining workflow gaps in [Studio parity](studio-parity.md).

Clean-room attestation: I did not access forbidden sources (§0.2).

## Initial intake

Base: **de48e149162f165d366db4d80a88c6b44888ab43**, `preview/core-architecture`.
`git fetch origin '+refs/heads/*:refs/remotes/origin/*' --no-tags` followed by
`git merge-base --is-ancestor origin/main HEAD` succeeded on 2026-12-14.
This includes main `eb6a40796838db60928282801b1ee78ce0cf40ab` and the published
[0.8.3](https://github.com/mojomast/rizzdaw/releases/tag/v0.8.3) (`f89ea81`)
plus the verified architecture code. See the [final Linux ledger](https://github.com/mojomast/rizzdaw/blob/1c3d3800a4417e20d6ba3a049f809d3a5f22c043/docs/architecture/core-upgrade-status.md).
Its test totals describe the base only. No Windows verification of this branch.

Ownership audit: 148 remote task refs at intake, no Rune branch. T-202 owns
core and desktop integration; `task/T-202-link-proof` (5f2159f) is proof
work only. T-164 (5cc775c) stays separate. T-203/T-204 (e639d1b/a144320)
own website and production captures. Windows owns release and packaging.
All Rune work is confined to `experimental/rune` and `docs/rune`.

| Branch | Assignment | State |
|---|---|---|
| task/R-01 | Platform, pin and Linux smoke | c4a9863 · Linux built, policy review open |
| task/R-02 | Tokens and components | ecad65f · interactive limited gallery |
| task/R-03 | Parameter gestures | 6a13c1d · logic tested, binding coverage open |
| task/R-04 | Timeline and peaks | 28944ca · indexed culling used, CPU timings only |
| task/R-05 | Framework-neutral controller | 8be78f1 · timed null verified |
| task/R-06 | Visual verification | ff8ef3a · offline HTML, 8 Python tests |
| task/R-07 | Studio integration and three directions | 1ad92d6 · first integrated Linux build |
| task/R-08 | Channel mixer | 610c743 · separate process, master inspection |
| task/R-09 | Device lab | 4320bc6 · offline DSP sample |
| task/R-10 | Editor feasibility | 3695dbb · ownership model only |
| task/R-11 | Human review | 710207f · disconnected fixture only |

R0 requires a locked build, native startup, headless output and production
isolation. Each milestone records unresolved findings separately from passes.

## Integrated Linux pass · 1ad92d6

`cargo build --manifest-path experimental/rune/Cargo.toml --locked --bins`
passed. `cargo test --manifest-path experimental/rune/Cargo.toml --locked`
passed 32 tests; one separately invoked timing diagnostic ignored.
`cargo clippy --locked --manifest-path experimental/rune/Cargo.toml --no-deps --all-targets --quiet -- -D warnings`
passed after removing an unnecessary cast. `python3 -B -m unittest discover
-s experimental/rune/tools -v` passed 8. `python3 -B experimental/rune/tools/capture.py`
validated 13 PNGs including the nine comparison shots. These are Linux software
Vulkan views, not hardware measurements. Root release gate not run on this branch.

Independent controller review found stale rate-change handles, media replacement
between hashing and decoding, frozen clip edits and redo loss. Integrated
`VerifiedSnapshot`, reopen-on-device-failure and no-op/freeze guards. No new
audio callback work beyond engine delegation. Resident budget, hardware recovery
and smooth gesture recompilation still need work. Independent dependency review
confirmed the 13 root members and separate lock, but Windows BSL-1.0 packages,
Git allowlist, pin age and notices require review before distribution.

Independent visual review selected **Precision Studio** provisionally. Accessibility
review found repeated labels, weak contrast and 86 keyboard stops. Added position
and duration, white selection borders, brighter text and one focusable arrangement
with arrow navigation. Verify AT behavior on each OS. See [polish](polish.md).

## Third pass · 9fd9ad7 · partial R2/R3

Merged `976db70` mixer gesture safety, `1b8bc94` device lab, `7ccd91e` tree
checks, `b97d4fc` media admission, `692fdb6` Windows harness and `375811f`
stress tools. Studio `bc50397`, `7dc2244` and `9fd9ad7` add telemetry,
keyboard editing, timeline navigation and signed source envelopes. The 512 MiB
media admission estimate covers PCM and serial conversion, not process RSS.

Linux checks from the worktree root with the local environment wrapper
`bash /tmp/opencode/rune-env` for Cargo and capture commands:

```sh
cargo build --locked --manifest-path experimental/rune/Cargo.toml --bins
cargo fmt --manifest-path experimental/rune/Cargo.toml --check
cargo clippy --locked --manifest-path experimental/rune/Cargo.toml --all-targets --no-deps --quiet -- -D warnings
cargo test --locked --manifest-path experimental/rune/Cargo.toml --all-targets --quiet
python3 -B -m unittest discover -s experimental/rune/tools -q
python3 -B -m unittest discover -s experimental/rune/tools/tests -q
python3 -B experimental/rune/tools/bench_test.py -q
python3 -B experimental/rune/tools/stress_test.py -q
python3 -B experimental/rune/tools/capture.py
```

Passed: build, format, strict Clippy, 42 Rust tests (one ignored diagnostic),
8 gallery + 8 tree + 6 benchmark + 3 fixture tests. The click/key journey used
the real controller, timed null driver and a disposable Night Market copy.
All five demo projects and five generated stress projects loaded and rendered.
The one-command gallery validated 22 PNGs and 18 studio trees; tailnet HTTP
responses matched all images and the index byte for byte.
The [navigation replay](stress.md) reached the expected viewport and passed
tree validation, but missed the frame budget. Next: profile dense navigation,
make loading cancellable and use the [native handoff](windows-handoff.md).

No production workspace gate, PowerShell (unavailable), Windows, hardware
GPU/audio or screen reader verification in this pass. Dependency distribution
review remains open. Contract changes and new dependencies: none.
Clean-room attestation: I did not access forbidden sources (§0.2).

## R-dense · 09035d3 · navigation and paint

The [paired trace and pan comparison](performance.md#dense-arrangement-navigation--4e7bc8d--09035d3)
cover the fixed 10,000-clip fixture. Per-input direct updates and immediate
hover reduced the animation tail. The settled viewport and tree match; the
software Vulkan frame budget still fails. Windows release comparison pending.

In the same Linux environment as above: `cargo build --locked --manifest-path
experimental/rune/Cargo.toml --bin studio`, formatting and strict Clippy passed.
The same `cargo test` command passed 43 tests, one ignored diagnostic. This
includes a real wheel gesture regression for sub-row accumulation, zoom anchor
and clamped panning. `python3 -B experimental/rune/tools/tree_check.py --selected
none /tmp/opencode/dense-cache.json` passed. The initial combined comparison
failed on an in-motion frame; corrected replay, profiler commands and findings
are in the performance report. Root PowerShell checks unavailable on this host.
No contract or dependency requests. I did not access forbidden sources (§0.2).

## R-paint · overview and profiling

The overview follows [WAI slider keyboard guidance](https://www.w3.org/WAI/ARIA/apg/patterns/slider/).
It projects clip occupancy into 96 bins once on load, with one slider per
zoomed view. Runtime tests exercise keyboard and pointer panning without
changing selection, playhead, zoom or history. Structural edits will require
updating this projection alongside the existing clip index.

Linux: same format, strict Clippy and all-target commands above passed with
44 tests and one ignored diagnostic. The [paint benchmark](performance.md)
completed all six pairs. Replayed `--script experimental/rune/tools/overview.json`
at `--scale 1 --size 1280x720 --settle` with `--snap` and `--tree`; PNG and
tree matched under both profiles. `tree_check.py` passed for Night Market
and with `--selected none` for the offscreen 10k selection. Both new PNGs
matched over tailnet HTTP. Windows, physical audio and root PowerShell gate
not run. No dependencies or contract requests. I did not access forbidden
sources (§0.2).
