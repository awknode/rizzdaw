# Next Level · Linux integration ledger

## NL1 · Wobble — preflight, 2026-12-14

`git fetch origin` and `gh api repos/mojomast/rizzdaw/pulls/2` found
[PR #2](https://github.com/mojomast/rizzdaw/pull/2) open, unmerged.
`preview/next-level-nl1` starts at `origin/plan/next-level` commit
`8894eafd8ac2830c431405e7fe93adfad6eb8871`. Its parent is
`745e4ab7b9a8dacdb54354b0b149d28aeaf4f8f8` (`origin/main`, v0.9.0).
The diff consists of 18 files under `docs/next-level/` only.

The owner approved CR **scope** for V0 (Forge placement), M0 (modulators),
X0 (built-in batch), K4 (pattern v2) and G0 (style packs). Each still needs
its draft, review, checks and integration record. On 2026-12-16 the owner
approved the Q4 experiment only and Q6 hardware probes only. Q8, a change
to reference hashes, driver changes, T1 and T3 require separate approval.
The Windows agent owns Rune.

### Baseline on 8894eaf, before any card

Linux x86_64, rustc 1.100.1 (`20ddd0171`), cargo 1.100.1 (`3acc79c0c`).
Worktree `rizzdaw-wt/nl1`. Cargo used an initially empty target in shared
memory, three jobs on four CPUs, no incremental cache and no dev debuginfo.
Environment for the commands below, from the worktree root:

```sh
export CARGO_TARGET_DIR=/dev/shm/rizz-nl1-target CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=3
```

| Command | Outcome |
|---|---|
| `python3 docs/next-level/validate_dispatch.py --summary` | Exit 0: 85 cards (61 Flash, 22 Astra, 2 integrator); NL1 53, NL2 26, NL3 5, all 1; `dispatch.json OK`. |
| `cargo fmt --check` | Exit 0, no diagnostics. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed; finished dev profile in 1m 43s. |
| `cargo test --workspace` | 1,381 passed, 0 failed, 28 ignored. |
| `cargo build --locked -p rizzdaw-cli` | Exit 0; built the CLI from the plan base. |
| `python3 scripts/check-afterglow.py --cli /dev/shm/rizz-nl1-target/debug/rizzdaw-cli` | Exit 0; 384,000 stereo frames, 48 kHz PCM24. Identical SHA-256 at 64, 512 and 4,096 frames: `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`, matching the required oracle. |
| `python3 tools/check-assets.py` | Exit 0, no unapproved oversized objects in HEAD or the index. |
| `python3 tools/check-assets.py --base origin/main` | Exit 0, including the plan commit. |
| `python3 tools/check-cpal.py` | Exit 0: 74 pristine, 9 locally pinned. |

Clippy, tests and renders use `xvfb-run -a` with `UPDATE_SNAPSHOTS` unset
and `LD_LIBRARY_PATH="$PWD/../../.linux-deps/usr/lib/x86_64-linux-gnu"`.
`/tmp/opencode/rizz-pwsh/pwsh -NoProfile -File scripts/cleanroom-check.ps1`
also passed (1,912 files including the ledger draft). No failures in the
requested baseline. The ignored tests are not passes. Local logs and SHA-256:

```text
/tmp/opencode/nl1-8894eaf/
3b2ff405e7c71c6e2d1c6c051b03df190708c4dc89d88eca67e49accf91ab9f8  clippy.log
e41dfddf783b25c2930007abbba31f655de9e365eba94576b7d5772d3fc9c335  test.log
e205d57c8e96ec23b03d05c0d2a0465cc5f5aeb309fce1b772901c0b9713ed3e  cli.log
d323f1a451de7a1222de2879a02dead258d0288bd60b801694c8a3828fc1b12f  afterglow.log
```

### Dispatch controls

The baseline and both provider checks precede card work. Only the integrator
writes this ledger. Each assignment records card, task, builder tier and
identity, worktree, base, state, reviewer, escalation and evidence. The
[board](dispatch.json) governs prerequisites and path leases. Each worktree
has a separate target; build concurrency is capped across worktrees. The
eight design cards require independent review and accepted interfaces before
their dependents can start. Windows-only outcomes remain open until verified.

### First dispatch · 2026-12-14

The shell credential check failed before sending a request. The owner then
directed use of authenticated subagents. OpenCode `deepseek/deepseek-flash`
answered the connectivity probe `OK`. A separate `#high` Flash subagent in
the detached `nl-flash-check` worktree verified `git rev-parse --short HEAD`
(`8894eaf`), the board summary (85, OK), `cargo --version` (1.100.1) and
`git status --porcelain` (clean). No direct shell API call or model fallback.

All rows start at `bc0699a61b0bbf230f79dacbd715498df39c6751` (base + ledger).
Task `T-N` uses worktree `rizzdaw-wt/T-N`, branch `task/T-N-nl-<lowercase card>`
and an isolated target (initially `/dev/shm/nl-T-N`, now `build_slot.py`). Task IDs started at the plan's
unassigned lower bound. Only its two numbering instructions mentioned T-210.
Builders are one per task: F = DeepSeek Flash high; A = GPT-6.3 Astra;
I = Linux integrator. Reviews are fresh instances. No initial escalations.
Builder checkouts omit bulky media and website assets not used by the card;
full integration checks use the complete preview checkout. Cargo checks are
scheduled separately, at most four jobs across the host.

| Card | Task | Builder | Review | State | Scope / evidence |
|---|---|---|---|---|---|
| Q1 | T-210 | I | A | accepted | [Independent review](../evidence/T-210-review-linux.md) `a94ba05` → `b4f9aca` + locks `f7741f7`; both locked gates check the separate manifests; 6 perf tests and 16 standalone journeys passed |
| Q2 | T-211 | F → A | A | review | [Windows `a2d29feb`](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7755802716): controller and recorder passed. Sequenced raw immediate-stop −3, isolated 0. Worker Initialize rejection still required. |
| Q3 | T-212 | F | A | accepted | Linux: `28743e5`, pins `bf13256`, [approval](../evidence/T-212-review-linux.md) `215cd3a`; 74 pristine, 9 pinned at `fa8e817`. Native WASAPI priority checks remain open |
| Q4 | T-213 | A | A | active | [Isolated capture](../evidence/T-213-linux.md) `bb4a8f88`: both modes exceed the cost target on both hosts. Raw comparison confirmed 6,323,942 differing Paper Lanterns channel samples per portable mode. |
| Q5 | T-214 | F | F | accepted | Instrumentation: `41eb63e`, help `20c6107`, [real report](../evidence/T-214-linux.md) `a507d16`, [re-review](../evidence/T-214-review-linux.md) `88bf824` → `f0fe11f`. Null run correctly rejected. Physical WASAPI gate open |
| Q7 | T-215 | F → A | F + A | accepted | Recorder and saved-take journey `28f3cfb`; [approval](../evidence/T-215-review-linux.md) `1f55cfb`, merged `fad2df8`. Merged GUI journeys passed 18/18 at `fa8e817`, including both Q7 cases |
| V0 | T-216 | A | A | accepted | [Sign-off](../evidence/T-216-review-linux.md) `9092e50`, `4d8ebd5` + `9425809`; [CR-014](../changes/CR-014.md) |
| M0 | T-217 | A | A | accepted | [Review](../evidence/T-217-review-linux.md) `efd1bd4`; integrated `41a8e09`, [CR-013](../changes/CR-013.md) |
| X0 | T-218 | A | A | accepted | [Review](../evidence/T-218-review-linux.md) `fd614d9`, helper modules `f711d6d` → `bb05589`, [CR-016](../changes/CR-016.md); catalog batch `c77487f` pending verification |
| A1 | T-219 | A | A | accepted | `7ec8803` corrected kick gating and shoulders; [re-review](../evidence/T-219-review-linux.md) `91a4730`, merged `022ac44` |
| G0 | T-220 | A | A | accepted | Validation and budget fixes `25491f5`, [re-review](../evidence/T-220-review-linux.md) `e6f1b8d`, staged `a24c68f` + [CR-017](../changes/CR-017.md) |
| U0 | T-221 | A | A | accepted | Hidden Filter gesture `4adba94`, 24 unit and 11 view tests; [25 ranked findings](../evidence/T-221-ux-audit.md) and [re-review](../evidence/T-221-review-linux.md) `fcad558`; `291875b` → `06f889c` |
| K8 | T-222 | F | F | accepted | Corrected split builds, cycles and CLI tests `470cbed`, [approval](../evidence/T-222-review-linux.md) `01a65eb`, merged `5d3248c`; 7 Studio generator tests passed at `fa8e817` |
| T5 | T-223 | F → A | lead | review | NL2 `5a7d556` passed 64 tests plus strict Clippy, one release profile ignored. v2 timeline, paired-clip and late Forge automation cases confirmed; staged for NL2 integration |
| D2 | T-224 | I | A | active | [Windows worksheet](../handoff/next-level-nl1-windows.md) and [sidechain and mixer captures](../evidence/nl1-visuals). Eight J1 projects verified at `9d52486`. All 14 PowerShell blocks parsed at `fc84c9a`. Native execution still required |

### Routing and windows · 2026-12-14

Merged [PR #3](https://github.com/mojomast/rizzdaw/pull/3) head `ae67b07`
into this preview at `69f0fb3`, without changing any in-flight base.
`python3 docs/next-level/validate_dispatch.py --summary` → 98 cards,
`dispatch.json OK` (69 Flash, 27 Astra, 2 integrator; 64 NL1, 28 NL2,
5 NL3 and D2). B0 and B3 CR scope is owner-approved, including a frozen
core key trait if required. B0 and W0 take the next available Astra slots
after the ready wobble critical path. Bases are pinned at assignment.

| Card | Task | Builder | Review | State | Prerequisites / lease |
|---|---|---|---|---|---|
| B0 | T-225 | A | A | accepted | `1420981` → `88e91ec`, [re-review](../evidence/T-225-review-linux.md) `b4f270e`, integrated `c602792` with CR-015 |
| B1 | T-226 | A | A | accepted | `8761ae8` → `064853c`; solo fix `9907231`, [re-review](../evidence/T-226-review-linux.md) `4fa8147`, staged `8992b07`; plan/render lease released |
| B2 | T-227 | F | A | accepted | `227dab1` + [approval](../evidence/T-227-review-linux.md) `07eec8f` → `58182d6`; 10/10 routing v2, 20/20 byte-identical example renders against frozen v1 |
| B3 | T-228 | A | A | accepted | Detectors `843582e`, plan/render `e128b29`, atomic unbinding `8da8e0a`; stale HP fix `b33dc68` [approved](../evidence/T-228-review-linux.md) `bfea3b1` → `276b729`. Guarded replay and session tests passed |
| B4 | T-229 | A | A | blocked | B3; NL2 plugin keys and Windows verification |
| B5 | T-230 | F | A | accepted | [Approved](../evidence/nl1-queue-review.md) `712e143` → `204e18f`; 11 agent + 5 route tests passed, including sibling preservation, exact bounds and v1 send/duck. Full NightDrive v1 recipe applied and reopened at `08087d9` |
| B6 | T-231 | F → A | A | accepted | Shared controls `4367321` → [review](../evidence/nl1-critique-mixer-review.md) → `e7cbb0e` + `57c5658` passed. [Control re-review](../evidence/nl1-editor-preflight-review.md) and [RT tap approval](../evidence/nl1-routing-style-review.md) |
| B7 | T-232 | F → lead | A | accepted | `a349ae2` rerun passed all five CLI renders and both ≥3 dB dips. [Core review](../evidence/nl1-b7-recipe-review.md) → `c299aea` numbered desktop targets, stale revision guard and one-step undo passed. [UI approval](../evidence/nl1-library-review.md) `b7d6971` |
| B8 | T-262 | F → A | A | accepted | Original T-233 reservation fulfilled by `task/T-262-nl-b8`, one assignment only. J7 engine numbers and four-call CLI `0bdb035` passed at `57c5658`; [review](../evidence/nl1-routing-style-review.md) `5c369b1` |
| W0 | T-234 | A | A | accepted | `1420981` → `0c13c46`; [review](../evidence/T-234-review-linux.md) `5df0396`; merged `ff15c9a` |
| W1 | T-235 | F → A | A | accepted | Local Linux: `7b4c632` → `3150398`, [review](../evidence/nl1-queue-review.md), 3 host + 12 mixer journeys passed, 1 ignored; 31 UI cases passed at `74d6e9f`. [Detach and return capture](https://github.com/mojomast/rizzdaw/tree/ef9903522cfcff96b415cf91844af3e212cdfe2f/docs/evidence/nl1-visuals). J8 native Windows still open |
| W2 | T-236 | F → lead | A | accepted | [Interaction and undo](../evidence/nl1-library-review.md) and [footer review](../evidence/nl1-audition-review.md). `a3f241a` passed 85 tests and strict Clippy. [GPU capture](https://github.com/mojomast/rizzdaw/blob/4a70774/docs/evidence/nl1-visuals/mixer-large-a3f241a.png). J8 multi-monitor and DPI checks remain native |
| W3 | T-237 | F | F | blocked | W1; NL2 extra panels |

NL1 gates: J1–J3, J7 (except plugins) and J8. For routing v1 retain
byte-identical renders and v1 writes for representable patches. B2's board
lease on `mix/dsp/tests.rs` was removed to enforce the owner's restriction.
Compare `crates/rizz-engine/{tests/routing.rs,tests/routing_time.rs,src/mix/dsp/tests.rs}`
against `745e4ab` before every routing merge. B cards only add tests.

### Storage and restart policy

The [frontend consumption matrix](frontend-consumption.md) identifies shared
models, controller calls and adapters. Use it for the Linux and Rune handoff.

For the Linux gate install both Windows Rust targets for the pinned compiler
(`rustup target add x86_64-pc-windows-msvc x86_64-pc-windows-gnu`) and a
MinGW-w64 x86-64 C compiler, assembler, headers and archiver. On Debian use
`gcc-mingw-w64-x86-64-posix`, `binutils-mingw-w64-x86-64` and
`mingw-w64-x86-64-dev`. Fetch locked dependencies for the workspace,
`benches/perf` and `tests/journeys` before running offline.
`bash scripts/check-windows-targets.sh` runs the cross-target stage of
`scripts/check-linux.sh`. `msvc` and `gnu` select individual diagnostics.
Keep all four checks for a full pass. `--all-targets` typechecks tests,
including ignored `cfg(windows)` cases. Conflicting externs are errors.

`nl1-win-msvc-cabbce6317` passed the seven-package MSVC metadata subset at
`cabbce63171f446a3b57c97339059ca143aa56dd`. At that same revision,
`nl1-win-gnu-cabbce6317` ran `bash scripts/check-windows-targets.sh gnu`
with rustc 1.100.1 and MinGW-w64. All three `--all-targets` checks passed
(workspace, perf, GUI journeys), including `zstd-sys` and `blake3`. Cargo
reported four unused workspace dependencies; no extern conflict or compiler
crash. This run predates recorder hardening and exact-file plugin discovery.
Native MSVC linking, execution, plugin windows, actual device
lifecycle, driver errors, display scaling and the physical soak still require
the [Windows worksheet](../handoff/next-level-nl1-windows.md).

Use [task_tree.py](task_tree.py) for new checkouts. The first 15 task trees
occupied 478 MiB together; a complete checkout measured 188 MiB. Shared Git
objects and registry downloads are reused. Each working file stays private.
Media, website assets and screenshots can be omitted for code-only work;
use `--app` for Night Market's 38 WAVs or `--full` for all assets. For an existing sparse task tree,
materialize a needed file with `git update-index --no-skip-worktree -- PATH`
and `git checkout-index -- PATH` only if the file is missing. Keep the full
preview for end-to-end verification.

The baseline Cargo target alone used 5.3 GiB. All builders now use the
integration copy of [build_slot.py](build_slot.py) for heavy checks. It
serializes heavy batches under `rizzdaw-target/next-level/`, creates a fresh
private target and cleans that target on success or failure. Heavy admission
requires 11 GiB free. With 16 GiB free and at least two cores, `--quick`
can run one short crate check on a reserved CPU alongside the heavy batch.
Otherwise quick batches join the heavy queue and require 6 GiB free.
During a build it samples free space every two seconds
and stops the batch below 4 GiB. Keep evidence outside the target. After
an abrupt host failure check for orphan targets before the next launch;
preserve logs and active worktrees. Never share writable Cargo artifacts.

**Every builder and reviewer:** use `python3 ../nl1/docs/next-level/build_slot.py
<command>` from the assigned checkout (substitute the current preview name).
Batch commands in one foreground shell; no target overrides or detached
children. Keep evidence outside temporary directories. At handoff stop
your processes, remove only your disposable scratch, and report HEAD and
`git status -sb --ignored`, including any leftover output. Never clean
another worker's files, remove a checkout, or delete a branch.

**Integrator, at every accepted card:** finish review and checks, push the
task branch and the preview containing the merge and accepted ledger row,
then release all worker leases. From the preview, dry-run `python3
docs/next-level/retire_tree.py T-<n>`; after confirming the approved SHA,
repeat with `--retire <full-task-SHA>`. It queries live origin, checks
ancestry, local Git state (including ignored files), and visible process
usage. Keep anything unpushed, in progress or ambiguous. Record the result.
No forced removal, bulk cleanup, or branch deletion. The branch remains
available for `git worktree add` if follow-up is needed.

Recovery audit: retired only completed legacy checkouts `L-PRE` and
`arch-{link-proof,review-cache,timeout,vectors,verified,workshop}` after
live same-branch tip, local state, history and activity checks. Their
checkout sizes totaled 1,068 MiB. All seven local branch tips were verified
again after removal. Standalone storage checks: `python3 -B
docs/next-level/test_storage.py` passed (9 tests, including the hyphenated CLI binary path).

The optional `tools/usr/bin/sccache` under the external build pool is a
local installation of Debian's sccache 0.10.0-4, verified against the
package index. A dedicated Unix socket and 3 GiB cache serve registry
dependencies only. Project code and final binaries stay private. Use
`NL_UNCACHED=1` to skip it. With `--quick cargo test --locked -p rizz-core
--lib` in two fresh private targets, T-210 took 53.96 s and T-215 took
33.14 s (85 passed each; concurrent GUI check). These are observations,
not a forecast for the full gate.

### M0 design acceptance

Re-ran the embedded Python schema and Rust contracts on the merged design:
5 M1 and 12 M2 cases failed as required against inert implementations;
both block and seek tests rejected constant PCM. No runtime code changed.
The 98-card validator, diff checks and asset checks passed. M1 still
requires V4. Runtime, allocation, persistence and milestone gates are open.
After both `task/T-217-nl-m0` (`efd1bd4`) and the preview (`b36bdc7`)
were pushed, the retirement check passed and T-217's checkout was removed.
Both branches retain all design and review commits.

### Forge design acceptance and second wave

V0 is accepted as a design, not as playable DSP. Two schema checks passed.
The standalone `rustc` harness and `cargo test --locked -p rizz-dsp --features
forge-contracts --test forge_contracts` each reported 2 passed, 14 failed,
0 ignored, as required on the unimplemented DSP contracts. `cargo test
--locked -p rizz-dsp --lib motion::division` passed both cases. DSP Clippy
with `--all-targets --features forge-contracts -- -D warnings`, workspace
format check and asset check passed. V1–V5 packets reference the relocated
interfaces. The playback and persistence work in CR-014 is due by V8/V9.

Base `9425809` for all four cards below; same private worktree convention.
V3 gets an additional Astra DSP review per the RT rule.

| Card | Task | Builder | Review | State | Scope |
|---|---|---|---|---|---|
| V1 | T-238 | A | A | accepted | Unison and level fix `f2abfc6`; [re-review](../evidence/T-238-review-linux.md) `dda9d00` → `4d8e135` |
| V2 | T-239 | A | A | accepted | Ladder pitch fix `6f975c9`; [re-review](../evidence/T-239-review-linux.md) `a1a5a40` → `306c60a` |
| V3 | T-240 | F → A | F + A | accepted | Release phase escalation `3cda789` → `4400878`; [approved](../evidence/T-240-review-linux.md) `05e4a3f` → `0ac60da` |
| V4 | T-241 | F → A | A | accepted | Half-frame escalation `483dbf5` → `22525e0`; [approved](../evidence/T-241-review-linux.md) `5822d6d` for constant tempo → `69f48a8` |

### A1, B0 and W0 design acceptance · 2026-12-14

T-216 retired at `9092e50` after both pushes and the retirement checks.
T-219 retained: ignored `target/listen-tests` present. Its `rustc --test`
parser suite passed all three cases. The twelve descriptor cases ran against
the baseline CLI and returned exit 64 (unknown `listen`); CLI dispatch and
measurements remain open. The parser is registered in the CLI library.

B0: `cargo test --locked -p rizz-core --lib` passed 86 including default
key delegation. Engine `--test routing --test routing_time --test rt_safety
--test transport` passed 44; `--lib mix::dsp::tests` passed 7. All three
protected blobs match `745e4ab`. `--test routing_v2` passed three including
the shared missing target and failed seven as specified for B1–B3. Strict
core/engine all-target Clippy and workspace formatting passed. The ordinary
workspace test gate will remain red until those graph contracts are met.

W0: `xvfb-run -a cargo test --locked -p rizz-ui -p rizzdaw --no-fail-fast`
passed 583, failed 0, ignored 23. [Release measurement](detached-windows.md):
32 tracks, docked / immediate / deferred total UI CPU 2.542 / 2.602 / 3.149
ms per tick. Immediate +2.36%, below 35%. One fixed-order run under Linux;
native focus, restore and mixed-DPI verification remain open for J8.

### Parallel assignments · 2026-12-14

T-225 and T-234 retired after live backup and integration checks; both
branches retained. [Owner questions](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7708935107)
remain open for Q4/Q8, Q6, T1, T3 and U9. Analysis assignments use `a30324b`:

| Card | Task | Builder | Review | State | Scope |
|---|---|---|---|---|---|
| A2 | T-242 | F → A | F + A | accepted | Quarter-note fix `72c2a71`, inclusive fractional beats and bounds `8f0a933`; [approved](../evidence/T-242-review-linux.md) `2e90257`, merged `9549c7b`; all four external A2 fixtures passed |
| A3 | T-243 | F | A | accepted | `f1ba61d` → `2156bb0`, [review](../evidence/T-243-review-linux.md) `91981aa`, staged `8a1e0b9`; six detector tests and all four external A3 fixtures passed |

By owner request, group related hard steps into a single Astra assignment.
Keep one private branch per card, logical commits and fresh independent
review. Reserve capacity for the V5 matrix → voice lifecycle → allocation
and steal regressions as soon as V1–V4 are accepted. V3 and V4 escalated
after two corrections; require signed half-frame probes and monotone
normalized phase through changing durations in the dependent briefs.

* G0: six example checks including CLI renders and strict CLI Clippy passed
  after corrections. The 64-bar, six-section plan uses 99/128 actions.
* Q2 and Q7: promoted for thread lifetime and callback work. Q2 additionally
  owns `apps/rizzdaw/src/capture/tests.rs` (Windows-only start/stop).
  Q7 may use a test seam in `capture.rs`, `capture/worker.rs`,
  `capture/worker/tests.rs`, `capture/journey.rs` and `studio.rs`. Its
  `journey-capture` feature is enabled by the standalone GUI test manifest.
  Repeat independent review including RT safety before merging either.
* B1: the guarded reproducer failed before the fix and passed afterward.
  Builder suite: 123 passed, 2 ignored and one remaining B2 ghost-key case.
  B2, B3, V8 and M2 must respect the plan/render lease.

The local `nl1-verify` checkout stages only reviewed commits as descendants
of `a30324b`, allowing [scoped checks](../evidence/next-level-nl1-linux.md)
to run while long renders remain pinned in `nl1`. Fast-forward the preview
after its gate exits. Do not retire worktrees on candidate results alone.

### V1–V4 local acceptance · 2026-12-14

At `5ec7b4a`, `cargo clippy --locked --workspace --all-targets -- -D warnings`
passed. V1–V4 are accepted for dependent development on this candidate after
independent review, production registration, 134 DSP tests and 42 selected
Forge checks. Engine tests include one unresolved B2 failure. Eight V5 cases
remain deliberately excluded from the V1–V4 result. Full milestone, render
and native gates remain separate. This brings local NL1 acceptance to 9/64.

| Card | Task | Builder | Review | State | Scope |
|---|---|---|---|---|---|
| V5 | T-244 | A | A | accepted | `06c134f`; [review](../evidence/T-244-review-linux.md) `2e4957f` → `4f10013` + enabled matrix, voice and guarded nonempty route `19f3a7f` |
| M1 | T-245 | F → A | A | accepted | `e23d504` signed decimal timing, `1a3828f` independent negative fixture; [re-review](../evidence/T-245-review-linux.md) `1deb7c5` → `969b23e`. 35 tests, strict DSP Clippy passed |
| X4 | T-246 | F → A | A | accepted | [DSP approval](../evidence/T-246-review-linux.md) `cbcb6ba`; [clocked host](../evidence/nl1-insert-host-review.md) `79bdfff`. A3 on pink noise and compensated nonintegral wraps passed `608fb6d`. M7 structural assignment remains with M7 |
| X5 | T-247 | F → A | A | accepted | Pump `560ca80` (10 tests), transport and exact v1 budget `d785cbf` (42 tests). [Timing approval](../evidence/T-247-timing-review-linux.md) `3cb5c04` → `8da74d6`; nine clocked and 19 RT tests passed again in the Audio batch |
| V6 | T-248 | F → A | A | review | NL2; sine FM correction `ef4d9d6` [approved](../evidence/T-248-review-linux.md) `1333163` → `b68c4a7`. Inactive |
| V7 | T-249 | F | A | review | NL2; post-voice slots approved `6641594` → `380d76b`; CR-016 migration `c115927`. 11 tests passed at `060d30a` |
| V8 | T-250 | A | A | accepted | [Node](../evidence/T-250-review-linux.md), [local modulation and export](../evidence/nl1-export-review.md), [snapshot/freeze](../evidence/nl1-snapshot-host-review.md) and [explicit admission](../evidence/nl1-admission-review.md). `ba9c276` includes trusted-open cancellation and save conflict checks. Unresolved external sources stay on the backing |
| M2 | T-251 | A | A | accepted | [Prepared engine](../evidence/T-251-prepared-review.md), [bridge](../evidence/nl1-snapshot-review.md) and [native seek review](../evidence/nl1-nativeplay-host-review.md). `aecb222` resident seek parity, stale media, rack/follower controls and 512-route profile passed |
| M7 | T-252 | F → A | A | accepted | Structural binding `7a579a7` and [C1 probe review](../evidence/nl1-shelf-review.md). `69c0714` passed all eight beats at 140/150 BPM on the square patch; the wide saw passed sustained J1 only. [Results](../evidence/next-level-nl1-linux.md). A7 owns the agent operation |
| A4 | T-253 | F | F + A | accepted | [Re-review](../evidence/T-253-review-linux.md) `206c659`; blended-peak rule and flat chroma fix `36ecfe4` → `597dd65`. All nine cases passed in `060d30a`, including exact flat chroma. Listening CLI `9bc24e3` |
| X1 | T-254 | A | A | accepted | [DSP approval](../evidence/T-254-review-linux.md) `6c27a5b`; [host approval](../evidence/nl1-insert-host-review.md) `79bdfff`. Curves, crest and telemetry passed, including production dispatch `8bcbfda` with corrected source span |
| X2 | T-255 | F → A | A | accepted | `9fd27ee` DSP approved. Shaper through `33bfeb7`. [Host review](../evidence/nl1-bass-host-review.md) `c01a0cb`; 120-frame PDC, bypass and partitions passed `c8b90d5` |
| X3 | T-256 | F → A | A | accepted | `ddf63f9` DSP approved. Crush through `a5414ef`. [Host review](../evidence/nl1-bass-host-review.md) `c01a0cb`; owner-specific jitter, transfer and reopen passed `c8b90d5` |
| K1 | T-257 | F | F | accepted | `395bb16` preserves unknown keys and normalizes finite histograms, eight tests and strict Clippy passed; [approval](../evidence/T-257-review-linux.md) `eea60d7` → `21ff222` |
| A5 | T-258 | F → A | F + A | accepted | Review `722b094` → `20bada3`: bass-only wobble and measured route safety. 42 tests, fmt and strict CLI Clippy passed. [Re-review](../evidence/nl1-critique-mixer-review.md) `4c5f3b4` |
| K7 | T-259 | A | A | accepted | Seven seeded styles `86ac9ff`; [reader and pickup approval](../evidence/nl1-bass-host-review.md), [64-bar boundary approval](../evidence/nl1-bank-review.md) `dbf568f`. `cffe964` passed integrated Linux gate `3c0ff06` |
| V11 | T-261 | lead | A | accepted | [Review](../evidence/nl1-bank-review.md) `dbf568f`. `10752b9` → `cc59768`. All 48 recipes under 5.6 ms each in release, with mip levels. T-260 remains unallocated. |
| G6 | T-263 | A | A | accepted | `688b5fb` → `19a5554` style list, new-song and section insertion for minimal pack. CLI + MCP passed `57c5658`. [Review](../evidence/nl1-routing-style-review.md) `5c369b1`. G1 supplies dubstep content |
| G8 | T-264 | A | A | accepted | `900742f` seven procedural sounds. [Review](../evidence/nl1-editor-preflight-review.md) → `372729a` fresh output and exclusive WAVs, three tests and assets passed; [approval](../evidence/nl1-panels-preflight-review.md) `4f5f8a7` |
| X9 | T-265 | A | A | accepted | [Identity finding](../evidence/nl1-clocked-identity-review.md) → `177583e` stable slot observers. [Re-review](../evidence/nl1-continuity-review.md) and fresh/carried reversal regression. Prepared observer handover `3ee7678` and [host approval](../evidence/nl1-playback-host-review.md) |
| U3 | T-266 | A | A | accepted | `71a4fa9` registry help and offline guide packaging. Hover, F1 and registry coverage passed. 16 offline anchors checked; [review](../evidence/nl1-playback-host-review.md) `ea09167` |
| U5 | T-267 | A → lead | A | accepted | [Relative drag review](../evidence/nl1-snapshot-review.md) and [rack controls review](../evidence/nl1-rack-controls-review.md). All 11 targeted results confirmed on `5b3f25d`, including `7b0040c` exact percentage entry and reset. V10 consumes shared controls for the Forge editor |
| U1 | T-268 | F → A | A | accepted | [Factory chooser review](../evidence/nl1-shelf-review.md). Eight startup tests passed at `6409db5`, including Signal Hill full mix, real companion preview, creation and target protection. [First-run guide](../first-run.md) |
| U2 | T-269 | F → A | A | accepted | `159aa785` → `6439973b`. [Browser and bounded decode](../evidence/T-269-review-linux.md) passed: 51 media and 46 desktop tests, plus the integrated UI and [Forge handoff](../evidence/T-284-review-linux.md) |
| M5 | T-270 | A | lead | accepted | [Flow project limit, discovery](../evidence/nl1-boundaries-review.md), [rack automation](../evidence/nl1-rackcurve-review.md) `7304e93` and [Forge integration](../evidence/T-276-review-linux.md) `6bfc35a` passed, including 6 generators and legacy lane bytes |
| M3 | T-271 | A | lead | accepted | [Recording and playback](../evidence/nl1-rack-lanes-host-review.md) `91f8f92`: 139 passed, one ignored. Monitor expiry, 512-frame playback and dormant mappings passed. `546f3aa` passed stale pass rejection, fresh session epoch and final lane deletion after reopen |
| X6 | T-272 | A | lead | review | NL2 `93f9dd7` [image rejection and latency](../evidence/nl2-effects-review-linux.md) passed through 192 kHz. Factory integration pending |
| X7 | T-273 | F → A | lead | review | NL2 `f228bc4` passed 40–1,000 Hz steady tones and drum transients. Factory integration pending |
| X8 | T-274 | F → A | lead | review | NL2 `17c6221` passed shifted vowel and maximal comb feedback checks. Synced morph requires host binding |
| X10 | T-275 | F → A | lead | review | NL2 `5021ff4` verified [live mixer readings](../evidence/nl2-effects-review-linux.md) for six dynamics types, including keyed and prepared playback. 336 passed, one ignored |
| V9 | T-276 | F → A | Effects + Audio | accepted | [Review](../evidence/T-276-review-linux.md): 66 registry tests, 209 combined passes at `2d5d355`, 170 CLI passes and both MCP probes at `6bfc35a`. Saved edits and reprints, all controls, rack mappings and graph guards |
| V13 | T-277 | A | Audio + Studio | active | [Native `7607e14c`](../evidence/T-277-review-linux.md#native-windows--7607e14c--2026-12-16): J1 median 87.020×; Heavy 3/12,000 pooled misses. [Linux `5cb2f0dc`](../evidence/T-277-review-linux.md#pressure-lock-preview--5cb2f0dc): 41.190×; 1,259/12,000. Private Linux trials pending review. |
| K2 | T-278 | F → A | Studio | review | NL2 `8021bdc` scale lock, raw releases, fold, degree transpose and medium-width Generate access |
| K3 | T-279 | F → A | Studio | review | NL2 `90bfdf7` chord stamps, pentatonic triads, progressions and strum |
| K6 | T-280 | F → A | Studio | review | NL2 `167700d` step editing, project-scoped drafts and round trip. Slide waits on K4 |
| K9 | T-281 | F → A | Studio | review | NL2 `9af59bf` variation compare, distinct alternates, F1–F3 and undo |
| V12 | T-282 | F → A | lead | accepted | [Factory bank review](../evidence/T-282-review-linux.md) `0d377bf` → `e64baae2`: 384 renders, 128 named presets, 48 with performance mappings, 84 discovery checks and both MCP probes |
| M4 | T-283 | lead | Studio | accepted | [Desktop automation](../evidence/T-283-review-linux.md) `54e29ea` → `500b861`: 108 tests passed. Selector, interpolation, verified print and undo, reopen, replacement and cache reclamation covered |
| V10 | T-284 | F → A | lead | accepted | `3af998cc` → `26f2a919`. [Four reviewed pages and guarded drafts](../evidence/T-284-review-linux.md) passed; 135 host checks passed on `901a40a5`, two external fixtures ignored |
| A7 | T-285 | lead | Audio | accepted | [Sound design review](../evidence/T-285-review-linux.md) `a9c84a4`: 154 passed, one ignored. All eight interior rates passed. Activation beat diagnostic remains biased. |
| G1 | T-286 | Studio + lead | A | review | `ba57369b` → `58ca3a32`. [Both J2 drops](../evidence/T-286-pressure-linux.md) passed, repeated masters identical. Welcome preview and cancellation passed on `901a40a5`. Owner confirmed the genre for both drops. Desktop edit regression `adcffbc0` → `e4a856d9` passed on Linux. Windows playback and edits pending. |
| A6 | T-287 | Studio → Effects | lead + Audio | active | `d16fb0d8` → `cde7f81d`. Scripted [J3](../evidence/T-286-pressure-linux.md) and [J7](../evidence/T-287-routing-linux.md) passed. `c20431bc` → `03eea8da`: 35 offline tests. [50 comparative attempts](https://github.com/mojomast/rizzdaw/pull/5) rescored; official Flash pending. |
| A9 | T-288 | F → A | lead | accepted | [CR-018](../changes/CR-018.md) `a39a63ca` → `9ce1b459`. [Saved-copy review](../evidence/T-288-review-linux.md): 24 Python tests, 7 release workshop tests, both real stdio probes and stale suggestion checks passed |
| A8 | T-289 | Effects + lead | Audio + Studio | review | NL2 only, `95f6477a` from `068d7811`. Eight dry-run plans matched the fixture; all eight compressed copies reopened as no-ops on `1825da79` |
| G2 | T-290 | Audio + lead | Effects | review | NL2 only, `54944bd5` from `ba57369b`. Glass Viaduct: compiled registration, Roller insertion, repeated seed 7 masters and Reese movement passed on `1825da79` |
| D1 | T-291 | Studio | Audio | review | `0f2b4f39` → `b2767967`. Five guides and the Make it wobble tour. Site build and keyboard checks passed. G7 showcase and Windows captures outstanding |
| G3 | T-292 | Studio + lead | Audio | review | NL2 `3cfc64a9` from `800e9fbf`. House, techno and UK garage. K7 schedules, generation, blank inserts and repeated renders passed at `ac5f9ca7` |
| G4 | T-293 | Effects + lead | Audio | review | NL2 `a65a2d7c` from `800e9fbf`. Trap and future bass, pitch steps before K4. Generation, blank inserts and repeated renders passed at `ac5f9ca7` |
| K5 | T-294 | Audio + lead | Studio + Effects | review | NL2 `e41d94d6` passed the [targeted rerun and linked worker checks](#k5--private-nl2-verification), including stereo replay, incompatible edges and substituted WAV rejection |
| K4 | T-295 | Studio + lead | Audio | review | NL2 `56b5a2d7`. [Historical v1 writers](#k4--historical-v1-writers--2026-12-16), [verified reprints](#k4--verified-reprints--2026-12-16), test-only legato clocks and slide projection. Production admission, ownership, playback and editing pending |
| G5 | T-296 | Effects | Audio | active | NL2 `8c09c4cf`: [six masters and 48 backing files](#g5--master-and-backing-comparison) matched. Shared Keys processing, stochastic noise, K5 Arp and listening pending |

### Effects and styles design, routing graph · local acceptance

12/64 NL1 cards accepted locally. [Integrated checks](../evidence/next-level-nl1-linux.md)
at `9905318` and `282d656`, plus workspace Clippy `-D warnings` at `5ec7b4a`,
cover the following additions to the candidate. The full gate remains open.

* X0: accept the converter, telemetry, template and catalog CR. X4/X5 use
  the template. Integrator owns the eventual eight-kind dispatch change.
* G0: the generator, schema and CLI pass six example checks. G1 still
  requires V12, M7, K7 and K8, including actual Forge and modulator support.
* B1: send, tap, Return, PDC, graph, allocation, solo-swap and protected
  v1 checks pass. B2 owns the remaining `ghost_key_ducks_while_muted`
  failure. The plan/render lease returns to the integrator for B3 before
  M2 or V8 hooks. No existing routing test may be changed.

`nl1-next` continues from `7a58725` while `nl1-verify` is pinned for its
gate. Keep both until all candidate commits are reachable from the pushed
preview and all local evidence has been accounted for.

### Voice engine · local acceptance

13/64 NL1 cards accepted locally, including V5 following [the integrated
DSP checks](../evidence/next-level-nl1-linux.md) at `19f3a7f` and workspace
Clippy at `9549c7b`. The V8 node may now build against the voice API. V8
still needs actual score, engine and document integration, plus continuity
and allocation checks through the renderer. [PR #2 checkpoint at 12 cards](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7710350589).

### Preview fast-forward · 2026-12-14

The `a30324b` gate finished: all render comparisons passed, with the earlier
seven B0 failures still recorded at their original SHA. The unstarted
`7a58725` batch was superseded by a full run on the preview containing B2.
Fast-forwarded the local preview to `58182d6`, including `270d95c` (CR-014
slot/edit) and `a9cc7ee` (file adapter). Keep `nl1-verify` and `nl1-next`
until live backup and evidence checks. No native handoff or J1 sign-off yet.

### Q1 and B3 · local acceptance

15/64 NL1 cards accepted locally. The queued `8769501` job was replaced
before admission after the scoped `58182d6` check found a Clippy issue
in the test-only patch comparison. Current preview candidate `fa8e817`
also includes B3, Q7 and the shared peak estimator. On the next detached
candidate the plan/render lease passed to the lead for post-fader capture
at `93da368`. Preserve serialization with the V8 and M2 host hooks.

### M1 · local acceptance

16/64 NL1 cards accepted locally. The rounded subtraction `758.4 - 960`
is the predecessor of `-201.6`; independently specified signed examples
check both positions. The reviewer checked 15,372 boundary cases. At
`1a3828f`, `cargo test --locked -p rizz-dsp --lib motion::` passed 35 tests
and `cargo clippy --locked -p rizz-dsp --all-targets -- -D warnings` passed.
M2 and M7 may proceed against the reviewed timing contract.

### A2 and A3 · local acceptance

18/64 NL1 cards accepted locally. The executable A1 fixtures passed against
an isolated CLI integration snapshot (`d196ad4` plus A4 sources), including
separate wobble and journey measurements. The CLI adapter and A4 remain
under review. The U0 technical review at `1721b4f` requested a skipped-panel
gesture regression before the Filter boundary can be accepted.

### B2 · local acceptance

19/64 NL1 cards accepted locally. The frozen four-bar CLI oracle passed all
20 example projects on `07eec8f`. The B5 dependency gate is now open.

### Q7 and K8 · local acceptance

21/64 NL1 cards accepted locally. The [partial gate at `fa8e817`](../evidence/next-level-nl1-linux.md)
verified the integrated Recorder/fake-input journeys and Studio drum generators.
The Devices dock snapshot failed: B3 added a row and overlapping captions.
Candidate `6510dd5` restores the three-row layout and adds a geometry test.
Q2/Q3 are still awaiting native verification. W1 `d6ecf0d` fixes the missing
test trait import after the Linux compile failed at `e7b95c6`.

The lead's `1224cae` adds the plan/renderer lease changes for V8. The V8
Astra builder continues on `T-250` from `50d4fae` with the worker-only
print, digest, verified publication and regression series. Its lease extends
to `forge_print.rs`, its submodules and `tests/forge_print.rs`. The lead
registered the module and existing pinned BLAKE3 and WAV dependencies.
X5 real transport dispatch `a147a8a` and its timed/keyed tests await execution.

### Q3 · Linux-side acceptance

22/64 NL1 cards accepted locally. `python3 tools/check-cpal.py` confirmed
the modified WASAPI priority error mapping and register match the reviewed
pins at `fa8e817`. The independent Q3 review found no blocker. Test the
actual MMCSS, fallback and dual-denial paths in both directions on Windows.
The [Linux run](../evidence/next-level-nl1-linux.md) completed with 18 of
19 stages green, including all audio comparisons. The snapshot remains open.
Recheck that image, the timed effects and the live Forge integration at
`c550b5d`. The unpublished `nl1-verify` candidate `da5abc7` also includes the
listening adapter and the master-clock alignment regression.

### Q5 · Linux instrumentation acceptance

23/64 NL1 cards locally accepted. At `060d30a` the integrated checker passed
all seven Python tests, then rejected the real 33 s null run, including its
xrun counts. Windows must collect the physical-device evidence. The Q5, V7
and A4 task tips are on origin. The published preview still ends at `8761ae8`.
`origin/main` remains `745e4ab`. No lease released pending preview verification.

`c550b5d` passed 162 engine tests, two ignored, and strict engine Clippy.
Independent [host](../evidence/T-250-host-review-linux.md) and
[Pump](../evidence/T-247-host-review-linux.md) findings remain open. A new
combined run at `060d30a` covers the corrective work, V7 adaptation and A4.
T-247 has the clocked dispatch portion of `render.rs`, `rt.rs` and
`automation.rs` for Astra's timing and history corrections. The integrator
retains `plan.rs`; serialize M2 host work after these changes.

### A4 · low end and key acceptance

24/64 NL1 cards locally accepted. The CLI ran against all 12 independent
listening fixtures at `da5abc7` plus the reviewed `08fddc8` analysis files.
The nine A4 cases also passed with the final flat-chroma fix at `060d30a`.
Both Linux Devices dock checks passed at `365bc45`. The [corrected
image](https://github.com/mojomast/rizzdaw/tree/7425e4f/docs/evidence/nl1-visuals)
is on the Windows worksheet branch. The print worker was independently
approved at `bbe9fa1` and staged `a8c04e6`. Recheck after raw score changes
`414268d` and plan guard `23a456b`. The `060d30a` Clippy failure was the
plan guard, not the A4 tests. X2 escalated to Astra for numerical fixes
and M2 returned for the 6,857-frame discrete LFO boundary.

### Filter VM and key model · 26/64 accepted locally

U0 and K1 are accepted. Independent review `c0df4f4` closes the three
remaining score persistence findings after `abc369d` and `af24232`; the
integrated batch at `cfa3b9b` includes those new regressions. The earlier
print run at `a8c04e6` passed all 124 checks and scoped strict Clippy.
Production Forge activation still requires verified print content.

* X2 (promoted to Astra) `faccebb` and X3 `4eec639`: 14 and 10 tests,
  independently approved `9fd27ee` and `ddf63f9`, staged `0959a8a` and
  `a2744de`; host factories still pending.
* M2 `232a0e5` passed 13 cases, but `f4a938c` found another tick rounding
  case. M7 `0c0b3e7` and X4 `5360d06` escalated for discrete edges. Pump
  `d785cbf` restores exact v1 admission at 2,796,202 samples of latency;
  42 tests passed in isolation, pending re-review.

### Two Astra queues · owner scheduling change

Supersedes per-card scheduling for this wave. Two Astra builders total, no
additional concurrent reviewers or Flash jobs. Keep each task on its own
branch, checkpoint each local commit, then test and hand off once per queue.
Independent reviews follow in the same two-worker limit before acceptance.

| Queue | Existing task worktrees in order | Combined checks |
|---|---|---|
| Audio | T-254 Squash → T-246 Auto Filter → T-252 M7/A3 rate measurements → T-248 V6 FM (NL2) | DSP, detector, Pump transport, RT, strict Clippy |
| Studio | T-235 W1 modal gesture → T-259 K7 generators → T-258 A5 corrections → T-231 B6 mixer VM and controls | Composition, critique, agent, mixer UI and host, strict Clippy |

Coordinator files: `/tmp/opencode/nl1-8894eaf/two-astra/` (README, queue
checkpoints, original dirty patches and `batch.py`). Both initial overlays
passed `--check-overlay` on `70f8608`. Each batch freezes its four heads and
uses the shared heavy build lock with two compile jobs. No quick lane.
On restart recover the recorded heads and named service logs before resuming.

Pre-cutover: Pump re-review `3cb5c04` → `8da74d6`, M2 `8e7b9bd` → `d43999f`,
M7 `86aa736` → `70f8608`. `cfa3b9b` combined Linux run: 237 passed, seven
failed (six shell images and one modal fader test), one ignored; scoped
strict Clippy and all three new save regressions passed. B5 `6870dae` passed
10 agent and five v2 cases plus strict CLI Clippy. No new card acceptance.

### First combined runs · 27/64 NL1 accepted locally

Accept X5 after independent timing review and the integrated clocked-insert
and RT suites. The first Audio queue ran 66 tests successfully. A shared M2
test used the old infallible DSP factory. The corrected fixture, 15 M2 tests
and strict DSP/engine Clippy passed in the focused follow-up. Studio's W1
modal and mixer tests passed at `7b4c632`; K7, A5 and B6 require rechecks.
The two existing workers now handle cross-reviews and the next batches.
See [Linux evidence](../evidence/next-level-nl1-linux.md).

### W1 Linux acceptance · 28/64 NL1 accepted locally

The reviewed measured-fader fix and shortcut layout address the seven previous
UI failures in scoped reruns. Native J8 remains a Windows requirement. Staged
B5, K7, X2 and X3 together at `08087d9`; shared serial verification includes
the original NightDrive v1 recipe. The first FX retry passed both Crush
journeys and all 15 CLI tests; the Shaper fixture had only 8,192 frames of
media for a 24,000-frame clip. `33bfeb7` supplies a full beat while preserving
the strict warning and latency checks. Remote `main` still at `745e4ab`.

### B5 Linux acceptance · 29/64 NL1 accepted locally

`08087d9`: original NightDrive acceptance JSON applied and reopened through
the CLI, plus 16 recipe tests. The new 17/64-bar edit and reopen test passed.
Checked the fallible test constructor at `a3e1eec` after the engine test build
failed. Keep K7 and Shaper under verification until those suites complete.

### Linux candidate `c8b90d5` · 18/19 stages · 29/64 accepted locally

[Full result](../evidence/next-level-nl1-linux.md): Shaper, Crush, the trimmed
last bar and the previous snapshot failures passed. W1 palette and K7 admission
issues corrected at `2064b51` and `cffe964` → `672d2e3`. Staged [independently
reviewed production Squash and Auto Filter](../evidence/nl1-insert-host-review.md)
at `b2dd719`. Verify the combined candidate before publication. Live `main`
was `745e4ab`; public preview `8761ae8`. The prepared M2 replay, A5 critique,
B6 mixer controls and V8 patch resolver are separate from this candidate.

### Shaper and Crush Linux acceptance · 31/64 NL1 accepted locally

The `c8b90d5` workspace results include 14 Shaper and ten Crush DSP tests and
all three `bass_effects` production tests. [Independent review](../evidence/nl1-bass-host-review.md)
at `c01a0cb` landed in `bbc60eb`. Both task tips verified on origin. The two
workspace failures were unrelated to these effects. Full rerun pinned at
`3c0ff06`. The published preview still ends at `8761ae8`.

### Squash and Auto Filter Linux acceptance · 33/64 NL1 accepted locally

`608fb6d`: all 86 scoped tests passed, including the four guarded X1/X4 host
cases and exact prepared Filter PCM. Task tips `8bcbfda` and `78cc438` are on
origin. See [scope and commands](../evidence/next-level-nl1-linux.md). M2
still needs the follower graph, macro and Forge controls and performance
verification. Audio has exclusive plan/render integration for M2 followers.
Studio has B8 and G6. Preserve the two-worker ceiling and serialize builds.

[PR #2 report](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7717586122)
posted at 33. Scoped reruns of the W1 and K7 gate corrections passed. The
`b1342bf` binder batch passed 103 tests and strict Clippy; a new Forge bypass
fixture had malformed hand-written JSON. `0ef0bc4` constructs it from typed
values and `9f2977b` binds table fingerprints at print and reopen. Verification
pending. T-231's key display and stereo peak accumulator are staged through
`24bc6fe`, awaiting real aligned engine taps after the follower lease. MCP
style discovery `6f8984f` passed a stub-CLI dispatch check in both permission
modes; verify against the integrated G6 CLI before acceptance.

### Expanded Linux preview · 35/64 NL1 accepted locally

Published `3c0ff06201ff59de2964f36276870a854c2d477b` after the [19-stage
rerun](../evidence/next-level-nl1-linux.md). Live main stayed at `745e4ab`.
The published ledger has 29 accepted rows. X1–X4 and K7 are in that build;
their acceptance records and the A5 correction are on the next integration.
Both follow-up review commits are integrated at `8e79c20`. B6 needs an
accurate collapsed send count, a native slider undo regression and key taps.

Release the completed checkout leases for T-210, T-212, T-214, T-215, T-218,
T-220–222, T-226–228, T-230, T-235, T-238–245, T-247, T-253 and T-257.
Each passed the individual retirement dry run against the new live preview.
Keep T-219 with its ignored listening evidence. The current Audio and Studio
leases cover T-251/T-264 and T-262/T-263 respectively.

Each of those 24 released checkouts was retired using its exact approved
SHA after the live-origin, history, ignored-file and process checks. Local
and remote branch tips rechecked afterwards: all 24 matched and were in
`3c0ff06`. Dry-run sizes totaled 999,892 KiB. T-219 retained.

### V11 · 36/64 NL1 accepted locally

The two release recipe tests passed, including all eight families, 48
distinct nine-frame banks and the 50 ms individual budget. [Linux results](../evidence/next-level-nl1-linux.md).
The separate V8 malformed test JSON was still present in the frozen batch;
the corrected `0ef0bc4` is in the follow-up with `9f2977b`.

### Second combined handoffs · integration `57c5658`

[Daily report](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7718118248)
at 36. All 36 checks in the `9f2977b` batch passed, including the corrected
bypass fixture and changed table fingerprint. `de481b2` adds the real worker
bank cache. B6 key meters now observe the actual compensated stereo detector
inputs. Integrated `gesture` tests are pinned to `57c5658`. The next Studio
queue is T-265/266/267. Audio leases T-252 pattern controls followed by
T-251 Forge modulation, from `57c5658`. See [checks](../evidence/next-level-nl1-linux.md).

### J7 automation and style entry points · 38/64 NL1 accepted locally

`57c5658` passed all 155 integrated Rust checks, MCP and style sound
regeneration. [Independent review](../evidence/nl1-routing-style-review.md)
`5c369b1` closes B8 and G6. The scripted four-call J7 covers the supported
ops; Flash 4/5, human checks and the NL2 plugin scenario are separate.
G6 uses the bundled `minimal` pack; inserting a section requires existing
editable synth media. [Follower review](../evidence/nl1-follower-review.md)
`77b6234` covers insert taps and the G8 snare measurement correction.

Audio's next queue is based on `d24a7d1`: T-250 verified-source review and
J1 release probe, T-251 rack bindings and scheduler recheck. Keep the single
plan/render lease with Audio. `7a579a7` M7 structural patterns and `47a8d67`
M2 Forge clock correction are staged; the preceding build passed 121 tests
but engine library compilation and Clippy hit E0063 in the scheduler fixture.

### B6 · 39/64 NL1 accepted locally

The pre-fader send, ghost duck, one-step drag and compressor key flows all
passed in `nl1-gesture-7f6614e6eb.log`. `cdc627a` closes the controls and
meter display findings, `5c369b1` covers render integration. The B7 and W2
dependencies are clear. Studio continues from `2a29db9` with T-267, T-266
and T-265. [Verification notes](../evidence/next-level-nl1-linux.md).

### G8 · 40/64 NL1 accepted locally

`4f5f8a7` closes G8 and approves M7 pattern binding within scope. The J1
release probe and M2 rack branch passed 87 combined tests. `34606ce` accepts
the verified self-contained worker. `99282dd` covers the seven live Forge
destinations. Audio retains the plan/render lease for prepared playback on
T-251, and adds T-250 save regressions. Studio's corrected U3 guide packaging
and U5 controls need a host batch. The `1d97a8c` gate supersedes `8cd0760`.

### Published preview · 2026-12-15

`1d97a8c` passed all 19 [Linux stages](../evidence/next-level-nl1-linux.md)
and the publication audit. Live origin confirmed `preview/next-level-nl1`
at that commit and `main` at `745e4ab`. The published ledger records 38
acceptances; B6 and G8 bring the next integration to 40. See the
[Windows worksheet](https://github.com/mojomast/rizzdaw/blob/ee68b94/docs/handoff/next-level-nl1-windows.md).

After dry runs and individual `retire_tree.py --retire` checks on the
published preview, released T-246, T-254, T-255, T-256, T-259, T-261,
T-262 and T-263 (709,168 KiB of checkouts). Reconfirmed all eight branch
tips locally and on live origin, and ancestry in `1d97a8c`. Retained T-258
and T-219 with ignored files. T-231 and T-264 await pushed acceptance rows.

### X9 and U3 · 42/64 NL1 accepted locally

`ea09167` closes X9 and reviews U3. Live, carried and freshly prepared
plans have slot-bound meters. Help coverage now passes with the packaged
guide. B7's five CLI recipes and the native target preview passed. W2's
first 1920×1080 capture exposed clipped overviews; `a3f241a` reserves the
footer and checks both bounds. Audio is profiling the M2 workload and
verifying local Forge modulation. Studio is wiring the browser and startup
paths. [Batch evidence](../evidence/next-level-nl1-linux.md).

### B7 · 43/64 NL1 accepted locally

`b7d6971` closes the desktop target disclosure finding. `a349ae2` verifies
the Return EQ through the production codec and both rendered dips. The
native preview, stale selection guard and one-step undo tests passed in
`nl1-panorama-87896ce447`. The five recipes are in [routing.md](../routing.md).
At `1ecb9a8` the browser uses the desktop action dispatcher. The correction
to the unnamed selectors and this final hook need a combined recheck.

### W2 · 44/64 NL1 accepted locally

After `b4ac8c1` reviewed the corrected footer and send rows, the detached
mixer's Linux scope is accepted. Keep J8 multi-monitor, DPI, restore and
input checks open. The same review cleared the Q2 test design; its two
handle slopes still need a real Windows recording device. The public preview
at `1d97a8c` predates these changes. See [batch results](../evidence/next-level-nl1-linux.md).

### M7 and U1 · 46/64 NL1 accepted locally

`1df2ca5` approves the factory mix selection and M7 square-patch fixture.
The first-run path created an eight-bar song using the actual CLI and opened
the factory full mix. Per-beat detector results after regeneration and reopen
passed at both tempos; retain the wider saw's single-beat limitation in V12.
U2's desktop rack and kit checks passed but the narrow browser still needs
the corrected layout test. The native hardware worksheet remains open.

### M2 · 47/64 NL1 accepted locally

`7a4baed` integrates the corrected handoff. The verifier drops superseded
results before testing for completion and rechecks the project-relative
base during prepared playback. Both native regressions passed. M3 and M5
may proceed against these interfaces. M4 still needs V9.

### After the 47-card candidate

`5b3f25d` is the pinned candidate for the expanded Linux gate. `e0a33ba`
and `529d3af` stage native project selection and the first two agent motion
commands separately. Their initial [batch](../evidence/next-level-nl1-linux.md)
covered the reader and actions before the final menu and catalog edits.
`2e8d469` updates the worksheet with the respective revision requirements.
T-271 has the single M3 rack automation plan/render lease.

### U5 · 48/64 NL1 accepted locally

The corrected interaction harness verified 37.5% entry and Home reset. The
compiled rack test verified the 25–100% range around an applied 75% base.
The [review](../evidence/nl1-rack-controls-review.md) records the eleven
checks against `5b3f25d`. That candidate contains the implementation; this
acceptance is in the subsequent ledger.

### Third Astra queue and published Linux preview

The owner added a third concurrent Astra queue of four tickets. Audio and
Studio continue NL1; Effects takes X6 → X7 → X8 → X10 from `5b3f25d`.
Each has a private task checkout and branch. Test the four committed tips
together, then hand off for independent review. All three queues share
one heavy build slot with two Cargo jobs. The NL2 effect factories remain
reserved until integration for that milestone.

`5b3f25d` passed [all 21 Linux stages](../evidence/next-level-nl1-linux.md)
and the live publication audit. It carries 47 accepted entries. `147fac3`
records the 48th acceptance, U5. The trusted desktop command, device
automation, retained J1 captures and style Space audition are later changes.

After publication, nine completed checkouts passed individual `retire_tree.py`
dry runs and full-SHA retirement checks. T-231 `57c5658`, T-232 `c299aea`,
T-236 `a3f241a`, T-251 `aecb222`, T-252 `69c0714`, T-264 `372729a`,
T-265 `177583e`, T-266 `71a4fa9` and T-268 `6409db5` accounted for
1,215,640 KiB. Reconfirmed all nine local and remote tips and their ancestry
in `5b3f25d` after retirement. T-219 and T-258 retain ignored artifacts;
T-267 awaits publication of its acceptance row.

### Post-publication checks · `7cf8af5`

Audio's [trusted reader follow-up](../evidence/nl1-admission-review.md)
and the CLI modulation tests are integrated, with `406e2ba` and `46ece8d`
backed up on their task branches. Earlier frozen batches hit two compiler
errors; the [test record](../evidence/next-level-nl1-linux.md) distinguishes
the passing checks from the blocked commands. Studio is checking the
combined corrections and the M3 and U2 edit paths. Audio has T-270 macro
automation from `5749c37` and T-250 latency and old-project comparisons.
The historical comparison uses two release CLIs built independently from
v0.9.0 and the candidate. `3ce308a` adds native recording, browser and
capture checks. No advance in the acceptance count at this checkpoint.

The third Astra queue delivered [four NL2 task tips](../evidence/nl2-effects-review-linux.md)
from `5b3f25d`. All four are backed up on origin. `nl1-effects-7d71d4b1cb`
passed 332 tests with one ignored. Returned the same four tickets for
additional signal checks following the first independent review.

### Studio boundaries and timeline staging

`4364ccc` includes origin-verified `edaabb0` and `0439715`. The combined
[boundary checks](../evidence/next-level-nl1-linux.md) passed 142 tests,
failed two headless UI cases and ignored one release-only profile. The
two harness fixes and the delayed trusted-open save conflict case require
the focused rerun before closing review.

The T5 task tip `352bcc9` is backed up in `9081c5e`, based on `4364ccc`.
The integrator replaced the earlier arbitrary document proposal with a
typed UI transaction restricted to timeline edits. Studio owns the time
edit session files in T-223 for the next combined check.

`76f5535` integrates origin-verified `ba9c276` and `7304e93`. The
[rackcurve comparison](../evidence/next-level-nl1-linux.md) passed 20/20
historical project renders against independent release builds of v0.9.0.
The earlier modal test harness failed on that pin. `3d61fa2` and `c4a2d56`
carry the delayed trusted-open save conflict and texture cleanup checks.

### Third queue · effects review follow-up

All four [revised task tips](../evidence/nl2-effects-review-linux.md) were
verified on origin. The second combined run passed 336 tests, zero failed,
one ignored. X10 continues in T-275 from `14c9aa3` with the shell projection
at `740658b`. The effects remain staged on NL2 task branches.

### V8 · 49/64 NL1 accepted locally

The two trusted-open regressions passed in the [focused run](../evidence/next-level-nl1-linux.md).
Together with verified live MIDI, seek, eight-bar wrap, guarded mid-note
swaps, freeze/thaw, print/export and the 20 historical comparisons, this
closes V8 for the self-contained V1–V5 path. Its intrinsic latency is zero;
the production limiter compensation check passed at four block sizes.
Block 512 is additional gate coverage. External sources require the
compatibility backing, and internal V7 slots remain inactive. V9 and V13
can proceed. This does not close the human J1 preset journey.

`bfef25e` incorporates the M3 test correction from origin-verified `546f3aa`.
On the separate NL2 branch the first timeline run at `3cf9c04` passed 38
tests with one ignored. Desktop tests and Clippy were blocked by four
E0614 errors in test fixtures. `e673e64` fixes the extra dereferences,
verified on origin together with `546f3aa`.

### Forge assignments after V8

Audio and Studio reuse their existing slots from `c857268` in `T-276` and
`T-277` respectively. Audio owns only `forge/params.rs` and its subfiles,
the pure CLI authoring helper and tests. Studio owns only the Forge perf
fixture under `benches/perf/src/`, with an integrator-supplied command hook.
No production hot-path lease until measurements and registry integration.
The existing Effects queue continues X10 on its NL2 task branch.

### Candidate `14c9aa3` held · 49/64 accepted locally

[20/21 passed](../evidence/next-level-nl1-linux.md). Only the pre-correction
M3 generation assertion failed. V8's additional 512-frame limiter case
passed. T5 `56936ae` protects automation points beyond the last Forge clip;
the staged NL2 branch is verified on origin, with that test still to run.

### M3 · 50/64 NL1 accepted locally

`nl1-reentry-3278f0e8e8` passed the [exact rack regression](../evidence/next-level-nl1-linux.md),
formatting and strict desktop Clippy. The change relative to `14c9aa3` is
confined to the test and documentation. The corrected candidate requires
the full preview gate before publication.

### NL2 follow-up checks · 2026-12-15

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py timefix` ran
on `4364ccc` + `e673e64` (`nl1-timefix-bbcbd6e56a`): formatting, 20
desktop arrange/live parameter tests and strict desktop/UI Clippy passed.
The exercised cases include multi-cue undo, invalid final sheet rollback,
transport-relative graphs versus absolute macro points, linked splits and
protection of a second track. The additional guard `56936ae` postdates it.

Effects' live meter run passed. `5021ff4` is backed up on origin and staged
for NL2. Effects is reviewing frozen inputs for the registry, CLI, benchmark
and timeline work. The NL1 verification checkout stays on `b75e376`.

### Forge integration and review · 2026-12-15

The `registry` batch (`nl1-registry-3fb0c277eb`, `3b5ad1d` on `c857268`)
passed 66 tests, formatting and strict Clippy. This covers the typed
registry, patch editing and host binding. The lead incorporated the recipe
dispatcher, seven continuous automation destinations, local modulation,
saved scores and macro mappings on T-276. Audio added pattern removal
and full-dispatch coverage. `nl1-forgeactions-0bc56ef6ee` is pinned to
`56e3a1d`. Independent review found two later fixes: only project validated
macro objects into inspection results (`ca34652`) and prevent rack edits
and write passes from invalidating a desktop backing (`ea6cbca`). Both
need verification beyond that pin. M5 and V9 remain open.

`nl1-forgecost-02cbfce29d` tested `13d6fde` on the same base: 54 tests
passed. Strict Clippy reported two fixed-size iterator diagnostics, addressed
at `a0ffe2e` after the run. The eight-track case averaged 35.757 ms per
10 ms callback. Studio now owns Forge DSP and node hot-path changes on
T-277, excluding the V9 registry. Reconcile overlapping node changes before
integration. The baseline measures elapsed time, not a native audio device.

Effects found that an unrelated v2 bus could block T5 edits. It owns the
NL2 timeline follow-up on T-223. The Windows worksheet at `fc84c9a` now
includes a saved-project macro edit and three native performance runs.
All 14 blocks parsed with `System.Management.Automation.Language.Parser`.
The new sections require descendant builds containing the indicated work.

### Published `b75e376` · 50/64 NL1 · 2026-12-15

[All 21 Linux stages passed](../evidence/next-level-nl1-linux.md), including
the corrected M3 reopen test. Live origin confirmed the exact audited SHA
`b75e376ed65804752c323f2fcde22b476d9104f5` on `preview/next-level-nl1`.
This publication includes accepted U5, V8 and M3. The next PR #2 report
is due at 56 acceptances or the daily update, whichever comes first.

After release of the leases, `retire_tree.py` checked origin, ancestry,
the published acceptance rows, worktree contents and active processes.
Dry runs and SHA-pinned removal succeeded for T-267 `7b0040c`, T-250
`ba9c276` and T-271 `546f3aa` (273,520 KiB total). Rechecked that all three
local branch tips are retained and ancestors of the published preview.

### Timeline and optimized Forge review · 2026-12-15

The `timeline` rerun (`nl1-timeline-d82a1d4451`, `5a7d556` over `4364ccc`)
passed 9 controller/UI, 26 arrange/live-parameter, and 29 engine tests.
One release-only profile was ignored. Formatting and strict UI/desktop
Clippy passed. The lead reviewed the v2 reader/writer and checked the
partner test before clip transformation. A pair must move, copy or be
removed together. Unsupported partial edits abort before any history
entry. The mixed v1/v2 undo case retains sends and detector keys. Rendered
44.1 kHz cuts inside fades and late Forge automation guards passed. Long
ramps use anchor timing rather than inserted boundary samples. Origin holds
`5a7d55678d90ad37c88f8db819c4c38ff8fcd05e` on T-223 for NL2.

The independent V13 review of `fa2ff27` found no static hot-path blocker.
The same optimized arithmetic was used by both arms of one test, and one
matrix test retained only a left-channel reference. The lead queued a
separate release comparison against `b75e376` with an identical probe in
two isolated source archives. The comparison checks both channels including
signed zero. Measurements and acceptance are pending.

### Forge first optimization results · 2026-12-15

`nl1-forgefast-dd47f21b2f` tested `fa2ff27` on `c857268`: 187 passes, zero
failures and one ignored, including debug and release DSP executions. Strict
Clippy and formatting passed. Three release runs gave median J1 throughput
17.708× and mean callback 0.568728 ms (5.687% of 10 ms). The eight-track
case reached 0.632× and 15.986352 ms (159.864%). V13 remains open against
≥40× and ≤0.5 ms for J1. Origin holds `886d48b` including evidence. Studio
has the second pass on the same branch, including scoped ZDF optimization
and the two-channel test correction.

`nl1-forgeactions-0bc56ef6ee` passed formatting and 85 fault tests, but the
new Forge registry shared a name with the insert control buffers (E0255 and
E0603). CLI, engine tests and strict Clippy were blocked. The MCP launcher
had no binary to test. `2d5d355` aliases the registry in the insert module.
`nl1-forgeguard-a505af1ece` covers the correction, rack safeguards, shared
media budget, tempo-triggered reprints and both MCP probes.

### Saved scores, stereo comparison and MIDI dispatch · 2026-12-15

`nl1-forgeguard-a505af1ece` completed with 209 passed, zero failed and one
ignored. Effects found a saved-owner hole after that pin. `c1b654b` guards
the complete insert modulation graph and disabled/opaque backing clips.
The follow-up review found no blocker; `6bfc35a` adds reverse recipe order.
The live task branch is verified at `6bfc35add41eeb4e9f7473901eda164f7a140905`.

For V13 [the independent release oracle](../evidence/T-277-review-linux.md)
matched all 432,416 samples at `fa2ff27`. Audio reviewed the second hot-path
pass at `5912355` for stereo filter, voice reuse, ramp and swap safety.

Effects now leases the four NL2 MIDI tasks sequentially in T-278 through
T-281, from published `b75e376`. K1, K7, U0 and G0 were accepted on that
base. The integrator prewired the module declarations and the two roll
entry points. Lease order: `midi/roll*`, `midi/chords*`, `midi/steps/`,
`midi/variations*` with narrow Studio audition hooks. One `composer` batch
checks the four committed inputs together. The queue is separate from NL1.

### Second V13 profile and V9 staging · 2026-12-15

T-277 `5f0034b` is backed up on origin. Its 201 passing executions covered
`5912355`. Studio continues on the same ticket to address the offline cost.
`c4ef7fc` stages V9 on the detached review tree. `8dcfc2a` adds the new swap
regression. The `forgejoin` batch freezes a clean two-parent tree from that
commit and `5f0034b` to test the combined engine.

T-224 `8db3b86` updates the Windows instructions for the fixture's three
internal repeats and checks the reopened mapping. All 14 PowerShell blocks
parsed. The log verifier recognized all five groups of three measurements
in the first optimized Linux log. Native Windows execution remains open.

### V9 · 51/64 NL1 accepted locally · 2026-12-15

The CLI follow-up `nl1-forgegraph-81f8abddd4` passed at the exact T-276
tip integrated in `c4ef7fc`, including the additional graph regression.
The earlier desktop and engine corrections were unchanged. V10, V12 and
M4 may use this reviewed interface. The integration-only ramp check and
publication gate are separate from the task runs.

### M5 · 52/64 NL1 accepted locally · 2026-12-15

V9 completes the Forge targets for M5. Full CLI and MCP checks confirmed
the assembled action catalog, automation, rack and modulation behavior.
T-270 `7304e93` remains an ancestor of the integration and is backed up on
origin. A7 now has all three prerequisites: M5, V9 and M7.

### 52-card verification and preset dispatch · 2026-12-15

The 23-stage Linux gate was submitted for `cd34ad1` after preflight. It
includes the two release MCP probes. The published baseline is `b75e376`.
V13 is still on its task branch: the [second comparison](../evidence/T-277-review-linux.md)
matched all 432,416 samples. Audio now owns V12 on `cd34ad1`, which
includes accepted V9 and V11. The V12 lease covers `forge/presets/` and
the CLI `forge_presets` listening test.

### Automation, MIDI and sound design · 2026-12-15

M4 uses the existing Flow graph and the seven live registry destinations.
The edit is a generation-bound transaction on a trusted track; the new
wrapper, edited lane bank and WAV enter history together. The host lease
covers `session/lanes*`, media publication, the controller, and worker-side
Forge automation. V10 owns the separate Forge VM and view directories.

The NL2 MIDI branches are backed up at `9725fc8`, `4127123`, `c6e616f` and
`47f54a6`. The first combined run reported three failures in compact layout
and variation activation plus two Clippy findings. The corrected pins are
in `nl1-composer-df46c181f7` for recheck. Studio has the frozen M4 and MIDI
reviews. The third V13 optimization is backed up at `6a24588`; combined
testing with V9 uses a new merged tree, separate from the first 66 passes.

### Published `cd34ad1` · 52/64 NL1 · 2026-12-15

[All 23 Linux stages](../evidence/next-level-nl1-linux.md) passed on the
exact SHA now on origin. The workspace passed 1,932 tests with 32 ignored.
Both release MCP probes and the J1/M7 audio regressions passed. T-270
`7304e93` and T-276 `6bfc35a` cleared the retirement dry runs after live
branch and preview checks. SHA-pinned retirement released 88,860 KiB;
both task branches remain available. The preview's tracked checkout is
clean. The native Windows checks are outstanding.

Studio's M4 review found a displayed/inserted point mismatch, a missing
test import and a stale-file cleanup risk. `7541513` uses the displayed
value and pins both the old and fresh WAVs, with cache eviction on reset
and stale output. A7 `6639b0c` stages bar-bounded patterns, an Auto Filter
mix control and an optional K8 build in the same rollback directory as
the generated Forge score. Both task tips are backed up on origin.

### V12 · 53/64 NL1 accepted locally · 2026-12-15

`b9e405f` integrates the factory banks and CLI/MCP expansion. G1 can use
the V12 library alongside G0, K7, K8 and M7. The published preview remains
`cd34ad1` (52/64). [V13's third comparison](../evidence/T-277-review-linux.md)
matched all 432,416 samples. Its separate V9 integration build passed 84 tests.

For NL2, `nl1-composer-4e2e2039cd` passed 141 tests, zero failures and one
ignored hardware test at the four MIDI tips above. The Generate journey at
920×460 now passes. `cargo fmt --check`, `cargo test --locked -p rizz-engine
--lib -- music:: compose::`, `cargo test --locked -p rizzdaw --lib -- midi::
studio:: --test-threads=1` and `cargo clippy --locked -p rizzdaw --all-targets
-- -D warnings` succeeded. The branches stay staged pending J5 and native checks.

### A7 · 54/64 NL1 accepted locally · 2026-12-15

`d7c3424` integrates bounded wobble and riser generation. Audio reviewed
the original implementation and corrected the reused-effect guards, final
tempo and endpoint calculations. A6 and A9 can now use the recipe surface.
The published preview remains `cd34ad1` (52/64).

### M4 · 55/64 NL1 accepted locally · 2026-12-15

`500b861` integrates the verified automation worker, seven direct controls,
the Flow graph and the last-touch selector. The local count includes V12,
A7 and M4 since `cd34ad1`. The next full preview gate is still required.

### Published `068d7811` · 55/64 NL1 · 2026-12-15

The 23-stage Linux gate `nl1-gate-068d781190` passed on
`068d781190f8289186d45c14f54674f9955ba09b`. The audit checked live
ancestry, the three frozen routing test blobs, the required regressions
and the SHA on each stage log. A fast-forward push and `git ls-remote`
confirmed this exact preview; `main` remained `745e4ab7`.

Workspace: 1,954 passed, 0 failed, 34 ignored. Also passed: 85 fault tests,
six performance tests, 18 desktop journeys, five release Forge checks and
one motion profile. Both MCP probes passed. All 128 presets rendered at
C1/C3/C5 (384 stereo bars). Render parity: 80 renders, 120 comparisons.
Afterglow matched at 64, 512 and 4,096 frames per block with PCM24 SHA-256
`90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.
Windows device and multi-monitor acceptance is pending.

After the preview and task refs were confirmed, individual dry runs and
SHA-pinned `retire_tree.py --retire` checks released T-283 `54e29eaa` and
T-285 `a9c84a48` (109,160 KiB combined). Both branches remain. T-282 was
retained because its checkout still has `AUTO_MERGE` metadata.

### Desktop and style staging · 2026-12-15

The first V10 host run `nl1-forgehost-a1a570737c` at `fd3dc597` passed
formatting and strict Clippy, 137 test executions, zero failures and two
ignored. This includes all four desktop tests for preset round trips,
cancellation and conversion, verified edit and reopen, and stale work.
Independent review of the UI captures identified a one-based filter graph
binding error. `5a449001` fixes the two panel indices. `6ad98a3e` allows
clearing a pending Shaper edit. `cfdbe465` adds contextual registry help.
The combined V10/U2/G1 checks target Git tree
`bba589eba9e019f9a2486929300dfcd7f0cba579`. These are task builds.

### Draft guards and saved-copy review · 2026-12-15

`nl1-studiomix-be8ef11f78`: 206 passed, seven failed, five ignored.
The release-only standalone Drop test created and reopened both 32-bar
scores, and the welcome test played the first drop. Corrected Filter
captures show independent low/high curves at 800/125 Hz. The full seed-7
J2 run on `41e9ef9e` failed: 18/24 snares, 5/24 rate bars, 52/54 matched
kicks, 149 extras and 20 passing dips. The saved project revision stayed
stable. No scoring thresholds were changed for the next mix.

`nl1-draftretry-c6c8dfbe2f` on `5ed8c471` + `f0b82dd5` passed 97, failed
one and ignored two. Both saved-audio fixtures and all UI tests passed;
the deferred Forge browser draft did not open at the expected frame.
The next guard tests include an actual WAV and late style completion.

`nl1-workshop-e392105c4d` on `8f5e889a` passed 36 Rust tests, 19 Python
tests, strict Clippy, `scripts/check-mcp.py` with a release CLI, and
the Forge stdio probe. The subsequent workshop changes require fresh
integrated verification. No live models were used.

### A9 · 56/64 NL1 accepted locally · 2026-12-15

T-288 `a39a63ca` is backed up on origin and merged at `9ce1b459`.
The [review evidence](../evidence/T-288-review-linux.md) covers the opt-in
workshop, both release stdio probes, real same-path replacement, deadline
and 17 passing release checks with one ignored. The 17 documented JSON
examples parse. A8 remains a prerequisite for `rizz_intents`.

This is a card decision. The published preview is still `068d7811` (55).
The expanded private build `0609c773` exceeded the debug arrangement time
limit and exhausted temporary space during audio-writing tests. A separate
host run uses a disk-backed temporary directory. Publication awaits the full
Linux gate. [Windows worksheet](../handoff/next-level-nl1-windows.md):
18 PowerShell blocks parsed; no native result is implied.

### Integrated desktop and scripted journeys · 2026-12-15

`ea5f4e45` matches the private verification commit `901a40a5` outside
`docs/`. History preserves the three task branches and the tested conflict
resolutions. `python3 -B -m unittest discover -s examples/styles/dubstep`
passed nine tests and `python3 -B -m unittest discover -s tools/agent-eval`
passed 33. The [updated starter picker](../handoff/next-level-nl1-windows.md)
and the browser both check for an unsaved Forge draft before replacement.

The preceding `nl1-studioexpand-0609c77301` batch recorded **1,029 passed,
six failed and 28 ignored** Rust executions including nested test processes.
All 46 engine checks passed. Both MCP probes, 24 workshop and seven style
tests also passed. See [the six failures](../evidence/T-284-review-linux.md).
The U2 specialist, Welcome cancellation and browser history changes after
that build are included in the follow-up host check.

### V10 · 57/64 NL1 accepted locally · 2026-12-15

The [editor evidence](../evidence/T-284-review-linux.md) records all eight
successful follow-up stages. The independent filter bindings, registry help,
keyboard navigation, close veto and retry changes passed. All four captures
match the reviewed gallery. `3af998cc` is on origin and in this history.
The desktop checks include all six failed cases from `0609c773`. Repeated
debug arrangement timing varied above and below the limit. Retain the full
gate and compare with the published revision before attributing the cause.
J1 live gestures and native Windows checks remain open. The published
Linux checkpoint is `068d7811` (55 cards).

### U2 · 58/64 NL1 accepted locally · 2026-12-15

`nl1-browserbounds-b0b0121089` passed all four stages, including 97 tests.
The frozen tree matches `2bfe9c07` outside documentation. The separate
[host checks](../evidence/T-284-review-linux.md) cover the UI, gestures and
draft guards. See [U2 evidence](../evidence/T-269-review-linux.md) for the
successful-use rule, decoder limits and reproduction commands.

`b2767967` stages D1. `python3 -B website/build.py` passed on `23a4fcde`.
Local Chromium checks at widths 320, 390, 1024 and 1440 px verified four
equal beat cells, the 1:2:3:4 curve lengths, in-page navigation, keyboard
disclosures and the existing release dialog. All 22 local tour references
resolved. After review, `0f2b4f39` corrected the audition action and clarified
starter excerpts, Dubstep roles and Workshop review. All 23 guide links
resolved. The diagram and Pressure Lock exercise introduce the preview;
the G7 showcase and native screenshots remain open.

### Verification snapshot · `800e9fbf` · 2026-12-15

The 58-card candidate has tree `417bfcb9713519bb0d5b8ef3f99de3bb04e71a67`.
It adds A9, V10 and U2 to the last published checkpoint and includes the
G1 starter, scripted A6 controls and preliminary D1 tour for verification.
The separate V13 candidate and the NL2 task branches are outside this run.

The initial A8 batch at `387a035c` passed four binder tests, three wire
tests and 27 agent tests. Strict Clippy failed on constant-size option
chunks. `e1c0ff57` uses `as_chunks` and checks for leftover arguments.
The follow-up checks target Git tree `1825da793e3d9004f9ded4c69526e69c9ba4da1d`
from the A8 and G2 task tips above, with no changes to the preview.

### Published `800e9fbf` · 58/64 NL1 · 2026-12-15

`nl1-gate-800e9fbf20` passed all 33 Linux stages on
`800e9fbf20a73d8aadee2c6e47810e0ecf88c982`. The final audit checked each
stage's SHA, the three protected routing blobs, the required regressions,
the two J2 WAVs, and live ancestry. A fast-forward push and `git ls-remote`
confirmed `preview/next-level-nl1` at this SHA and `main` at `745e4ab7`.
This adds A9, V10 and U2 to the published count.

Workspace: **2,039 passed, 0 failed, 36 ignored**. Separate invocations
passed 85 fault tests, 6 perf tests, 18 GUI journeys, 5 release Forge
checks, 1 motion profile, 12 saved-copy checks, 11 Welcome checks and
6 style guards. These counts overlap workspace coverage. Both MCP probes,
24 workshop tests, the site tour, packed sessions, 384 preset bars and
render parity (80 renders, 120 comparisons) passed.

Pressure Lock passed all nine J2 checks in both drops (36/36 and 18/18
kicks; 14/16 and 7/8 rate bars). Two full PCM24 masters matched SHA-256
`2912c7679eb3d5efaad7c4b30a65bd4d2930f0299a90b432d4a37568b2749f4e`.
The same CLI (`504829c8537c1909a3077557f1b9dea014fc102f7d444cf57e4ba6064bd1997a`)
passed the scripted J3 and J7 probes, including J7 isolation. Both report
`model_gate: null`. A6 awaits authorized model runs, G1 human listening,
D1 the G7 showcase and Windows captures, Q2 WASAPI slopes, Q4 an owner
decision and V13 the performance target. See the [Windows worksheet](../handoff/next-level-nl1-windows.md).

After live backup and integration checks, `retire_tree.py` dry runs and
SHA-pinned removals released T-269 `159aa785`, T-284 `3af998cc` and
T-288 `a39a63ca`. All three branches and their commit histories remain.

### NL2 · A8 and G2 joint verification · 2026-12-15

`git merge-tree --write-tree 95f6477a 54944bd5` reproduced the isolated
tree `1825da793e3d9004f9ded4c69526e69c9ba4da1d`. The Linux batch
`nl2-musicians-1825da793e` passed formatting, strict CLI Clippy and the
release CLI build (SHA-256 `6e70c1405db4f8861f8c6625b9b8151dbe0a46825c6b1d2f839dbcaee8260541`).
`cargo test --locked --release -p rizzdaw-cli --no-fail-fast` passed 206,
failed 0 and ignored 6. The separate `--test intents -- --ignored
--test-threads=1` run passed the compressed-copy regression. All 32
additional checks passed.

- A8: all eight plans matched the fixture and each applied copy reopened
  with no further actions. Talking bass, mud removal and four- and eight-bar
  builds also passed individual dry-run, stale revision, no-op and file
  preservation probes. The existing bass duck in Glass Viaduct was recognized.
- G2: two native `dnb` seed-7 songs at 174 BPM in D minor matched all 12 WAV
  hashes. Both 20-bar masters matched the directory generator's SHA-256
  `5df5b4d5e3e72813e83a490a70e5fc13f279b7f9370974780339ddc3fc906db8`.
  The full mix measured −10.41 LUFS and the drop −8.86 LUFS. Estimated peaks
  were −1.57 dBTP with zero clipped samples. The onset detector chose 86.96
  BPM (half time). Reese contrast was 8.92–9.87 dB versus less than 0.035 dB
  absolute in the zero-depth control. Existing-folder creation returned
  `File exists`; both project inventories were preserved.

### NL2 · G3 and G4 joint verification · 2026-12-15

`nl2-starters-ac5f9ca775` on isolated `ac5f9ca77581c0cb4ca6d81aec328ff54281cc95`
passed formatting, CLI Clippy, 11 filtered style tests, 7 section tests
(1 ignored), pack checks and 286 additional checks. Release CLI SHA-256
`924f989a2e3f8cf0112ec64bf524f1bea911aa27d316946e3b40a600ffcfa7c8`.
For each style, both native seed-7 masters and both directory masters had the
same SHA-256. The first native and directory trusted renders also matched
their compatibility prints. The checks cover source notes, racks, section
insertion, existing-output refusal, edit and reopen. Listening review and
budget scope for complete songs are still open.

| Style | Full mix LUFS | Peak dBTP | Native WAV bytes | Four-bar section | Section WAV bytes |
|---|---:|---:|---:|---|---:|
| House | −23.43 | −6.69 | 70,523,520 | Courtyard | 37,821,320 |
| Techno | −24.22 | −7.47 | 45,280,388 | Motor | 22,767,732 |
| UK garage | −25.57 | −8.49 | 67,647,048 | Skip | 36,926,776 |
| Trap | −15.27 | −1.59 | 47,992,680 | Drop | 19,832,408 |
| Future bass | −18.56 | −1.70 | 66,694,280 | Drop | 18,374,808 |

Trap Porch also inserted at 2,560,136 bytes. All tested four-bar insertions
were below 64 MiB. House and UK garage exceed that figure across the full
native folder; a passing section test does not certify every placement.

**Budget scope.** [Agent batch preflight](../../apps/rizzdaw-cli/src/agent/batch/forge.rs)
charges inputs, generated sources and compatibility prints together per
recipe, including the per-print allowance. [Directory generation](../../examples/styles/generate.py)
applies each Forge owner and its motion in a separate transaction. Native
[`new-song`](../../apps/rizzdaw-cli/src/new_song.rs) writes the arrangement
and converts each instrument directly. The 64 MiB limit is per agent recipe,
not an aggregate project directory quota. In `nl2-starters-ac5f9ca775`, the
second native and directory outputs agreed on source totals and individual
Forge WAV sizes. House: 23,783,776 source bytes plus 23,337,356 and
23,402,388 print bytes. UK garage: 22,342,368 plus 22,621,156 and 22,683,524.
These are disk sizes. A single agent recipe still needs its own preflight.

### Follow-up checks · 2026-12-15

- At published `800e9fbf`, `rizz-perf render` on the generated R-PERF-01
  fixture returned 9.280×, 9.303× and 8.947× (median 9.280×, target 8×),
  identical BLAKE3 `4baa4602e3357264c1a3e102813f6dbe608ee04a4877cc0739376fd37a8297b8`.
  D1 Orchard and Pressure generated and reopened. The initial Take harness
  put `--out` last (exit 64, `invalid_style`). The documented command
  `rizzdaw-cli style dubstep --out Take --key Em --seed 8` succeeded with the
  same binary in `nl1-guide-take-800e9fbf20`. `rizzdaw-cli inspect Take/Song.rizz`
  reopened 64 bars, eight tracks, 140 BPM without warnings or file changes.
- The [one-hour Linux null soak](../evidence/next-level-nl1-linux.md#release-performance-and-linux-null-soak)
  at `800e9fbf` captured 361 RSS/FD samples. RSS slope −2.8492 MiB/h, FDs
  constant at three. Timing failed: 3,364.581 s of audio, 5,515 callback
  misses. Backend and engine counts may overlap. Physical checks remain open.
- `nl1-motion-720e8c06b9` at `720e8c06` ran `cargo test --locked -p rizz-engine
  --test modulation_inserts --test rt_safety --test transport --test routing_time
  --no-fail-fast -- --test-threads=1`: 51 passed, zero failed, one ignored.
  `cargo clippy --locked -p rizz-engine --lib --test modulation_inserts -- -D warnings`
  passed. [Insert observations](frontend-consumption.md#what-can-be-displayed-today)
  include route identity, paired base and processor target. The independent
  review identified same-plan seek and A→B→A freshness limits. Both are now
  tested. Private integration `ef0f5d65` follows candidate `d6006efb`.
- `nl2-wire-4dbb8d4d2a` on T-295 ran `cargo test --locked -p rizz-score-wire
  -- --test-threads=1` (two library tests and 12 test-only prototype cases)
  and `cargo clippy --locked -p rizz-score-wire --all-targets -- -D warnings`.
  Both passed. Actual catalog resolution, owner and nested score limits,
  opaque persistence, pre-trim transition capacity and hosted event delivery
  still need verification before enabling v2.

### Shared browser and MIDI controls · private integration

- Browser activation and insert planning `64823457` → `27303f5b` integrated
  at `5e79fe08`. The review identified an equal-length reorder that retains
  the adjacent device. Slot drops now also check the pre-paint epoch and
  generation. `nl1-browser-27303f5b63` copied the unchanged VM file into
  a temporary archive as `rizz-dsp/tests/frontend_browser.rs`. `cargo test
  --locked -p rizz-dsp --test frontend_browser -- --test-threads=1` passed
  three cases. `cargo clippy --locked -p rizz-dsp --test frontend_browser
  -- -D warnings` passed.
- V1 draft `434512ec` → `e7cd0014` integrated at `4975ccc0`. K1 parity
  covered 7,680 pitch / root / scale combinations. The independent review
  found desktop admission could interpret a positional note array or
  object-form scale as a supported score. Both now refuse editing, as the
  synth compiler already did. `nl1-pattern-e7cd0014ce`: `cargo test --locked
  -p rizz-engine --lib -- music:: compose:: inspire:: --test-threads=1`
  passed 17 cases and `cargo clippy --locked -p rizz-engine --lib --tests
  -- -D warnings` passed. See [migration notes](frontend-consumption.md#midi-draft-integration).
- Both follow the `d6006efb` verification pin. Integrated app, GUI and
  Windows checks are still required for this work.

### K5 · private NL2 verification

`nl2-midifx-b19b168417` at `b19b168417d16940c082f2e9128674262e33013a`
failed compilation on mixed linked-cache value types and overlapping test
fixture borrows. `3751c994` and `70027cf4` changed only the desktop freeze
worker and `tests/forge_print.rs`. Retain the earlier successful `cargo test
--locked -p rizz-persist --no-fail-fast` (86), `cargo build --locked -p
rizzdaw-cli` and `cargo test --locked -p rizzdaw-cli --test agent
--no-fail-fast` (29), including six raw-wire cases and saved Forge rebind.

`nl2-midifx-70027cf462` at `70027cf4623fadfcee1a851a463f94c9d2c69ea7`
passed all five rerun stages. The test filters overlap.

```sh
cargo fmt --all -- --check
cargo clippy --locked -p rizz-engine -p rizz-persist -p rizzdaw -p rizzdaw-cli --all-targets -- -D warnings
cargo test --locked -p rizz-engine --lib --test synth --test forge_print --test forge_score --test transport --test rt_safety --test routing --test routing_time --test forge_wobble --no-fail-fast
cargo test --locked -p rizzdaw --no-fail-fast -- freeze
cargo test --locked -p rizz-engine --tests --no-fail-fast -- review rack
```

Engine: 235 passed, two diagnostics ignored. This covers the 5,143 vs
5,142 frame linked-ratchet refusal, pre-trim expansion budgets, original
Inspire and Forge scores, deterministic order and baked-audio comparison.
Desktop: eight passed, two plugin journeys ignored. Review/rack: 37 passed.
The engine link test left two desktop cache branches and refusal before
publication to verify on the application worker.

`nl2-linked-8d8bd4ba81` passed eight desktop freeze tests. After independent
review `nl2-linked-e41d94d6a5` passed nine, none ignored, on
`e41d94d6a5bbfd1fca8cffd32db4d6de1b4bb4d0` (task branch verified on origin).
The two commits changed only `apps/rizzdaw/src/studio/tests/freeze.rs`.

```sh
cargo fmt --all -- --check
cargo clippy --locked -p rizzdaw --all-targets -- -D warnings
cargo test --locked -p rizzdaw --lib -- studio::tests::freeze:: --test-threads=1
```

Both stereo windows matched through frame 822,857 exclusive, including the
second placement at 576,000 and silence between. Freeze, thaw and refreeze
preserved playback, and all three Undo and Redo snapshots matched. Replacing
the cached file with a valid dry WAV forced a fresh shared backing at a new
path and left the substitute intact. The 19,200-tick incompatible peer was
refused before writing or changing the initial history. This refusal fixture
starts without a populated Redo branch.

### Pre-PR verification and Forge warp merge · 2026-12-15

`nl1-gate-d6006efb1b` completed all 40 Linux stages on
`d6006efb1b93759949e127154b9ed372f43ab067`. The audit checked revision
pins, protected files, isolated plugin fixtures, release automation, Low
and stereo oracles, J5 and all four Windows metadata checks. Workspace:
2,077 passed, 36 ignored; fault injection 85; performance tests 14, two
ignored; GUI journeys 18; release Forge 5; motion 1; saved-copy 12;
Welcome 11; style guards 6. All reported zero failures. The scripted J3
and J7 exercises are distinct from model trials. [V13 timing](../evidence/T-277-review-linux.md#v13-integrated-linux-measurements--d6006efb--2026-12-15)
missed both the J1 throughput and Heavy deadline targets.

Publication stopped at the live ancestry check: the owner requested
[PR #4](https://github.com/mojomast/rizzdaw/pull/4), merged to the preview
as `09e71a720fa12858677ab83a4be4e24de1e01beb` over `800e9fbf`.
Its tree matches the reviewed head `9167fd1a`. `cargo fmt --all -- --check`,
asset, clean-room and patch schema checks passed there. An independent
numerical check of the design reproduced the 24 stationary pairs. This
is separate from the Rust test suite and any listening or timing claim.

Candidate `a505d58a5874388354e960f6a8b01bfc0d49461a` integrates both
histories. Single and stacked AA voices share the warped table lookup;
the high-frequency dry fade uses a separate mip. Both new mode strings
are opt-in. Existing mode indices and defaults are preserved. A fresh
gate must cover this combined tree, including Prism Relay. Count: 58/64.

### Parallel verification inputs · 2026-12-15

The release DSP run on `9167fd1a` passed 257 tests. In a disposable
archive of `a505d58a`, the oscillator and table differential suite passed
24 tests including the side-by-side published source. It compared 59,046
stereo frames exactly. All 24 stationary sync/mirror pairs had identical
printed metrics for both implementations (16.82–55.67 dB improvement,
at most 0.20 dB harmonic change at log precision). These are DSP checks;
the full candidate gate and performance results are separate.

The [frontend integration](frontend-consumption.md) at `3447e6de` joins
`adf36bc4` (T-297), `de8a3059` (T-298), `35039e23` (T-299) and `87c47c73`
(T-300). It is a separate private test input. Engine observers need the
shared insert telemetry from `720e8c06`. Capture refuses invalid active
frames, stale publication after a plugin checkpoint and a punch that would
change a curved segment outside the recording. Independent review covered
the VM migration, live capture, receipt and keyed device changes.

`cargo tree --locked --offline -p rizz-vm --edges normal,build --prefix none`
resolved 28 package names by default, 81 with `--features engine`, and 81
with `--features engine,rizz-dsp/nl2-effects`. No egui, eframe, wgpu, winit
or rizz-ui dependencies appeared. Both standalone lockfiles resolve with
the GUI and performance UI features. Formatting, diff, asset and clean-room
checks passed (2,283 files scanned); 19 Windows worksheet blocks parsed.
`git merge-tree` joined this input and `a505d58a` cleanly. With Windows
`a7c2bc47`, only `crates/rizz-media/src/decode.rs` conflicted. Use both
contracts in the shared decoder, preserve Rune's selected-packet limit and
rerun native preview, cancellation and full-import checks after integration.

### Startup and performance follow-ups · 2026-12-16

`nl1-launch-f753334c32` at `f753334c32696ca6f13d68498687ff745eeae06b`
passed all five steps. Studio closed the option-order and source preservation
findings. The earlier `2361ffff` ran 86 persistence and two desktop tests;
this run passed 86 and three, including the new dialog guard. Integrated
privately at `1e852b99`. The fixture starts with one UTF-8 marker and CRLF,
has spaces in the path and opens without changing the file. Missing and
malformed inputs fail with a path. The original Windows exit remains
unexplained. See the [native reproduction](../handoff/next-level-nl1-windows.md#reproduce-a-silent-json-launch--builds-containing-f753334c).
PowerShell parsed all 20 blocks; the two temporary fixture files were also
checked on Linux. Windows dialog, stderr capture and native launch pending.

```sh
cargo fmt --all -- --check
cargo clippy --locked -p rizz-persist -p rizzdaw --all-targets -- -D warnings
cargo test --locked -p rizz-persist --features fault-injection --no-fail-fast
cargo test --locked -p rizzdaw --bin rizzdaw -- startup_tests:: --test-threads=1
cargo check --locked --target x86_64-pc-windows-gnu --all-targets -p rizzdaw -p rizz-persist
```

The [Shaper reset trial](../evidence/T-277-review-linux.md#reset-cost-and-stereo-replay--private-383a2add)
confirmed exact stereo replay in both bank orders. At `383a2add` the first
block still took up to 29.293 ms. The mirrored version stays private.

### G5 · master and backing comparison

`nl2-starters-192c3a7e4e` initially failed 7/157 checks. Five inventories
treated the expected Keys group as an extra instrument. The revised check
counts groups separately, verifies their role and resolves feed IDs. Both
Ambient masters were below the −40 LUFS smoke floor at −44.315 LUFS.
The original reports and masters remain available. `36b07652` changed the
mix and added checks against the original targets. `nl2-starters-36b07652f9`
passed 163/163 assertions, including section publication, protected existing
files, seeded notes and repeated renders. The section tests verified that a
recipient's single 440 Hz master filter survived the edit as its only device.

Release CLI SHA-256 `42d2cc673ae479e8854fffea24cae5127b177ed00a5ff9ceb599191709d7608c`.
Formatting, strict CLI Clippy, `cargo build --locked --release -p rizzdaw-cli`,
`cargo test --locked --release -p rizzdaw-cli --no-fail-fast -- style` (9),
`cargo test --locked --release -p rizzdaw-cli --test style --no-fail-fast`
(7 passed, one ignored) and eight pack-specific Python tests passed. Seed 7
matched on both paths including `RIZZ_FORGE_EXPORT=1`. A separate audit of
seeds 7 and 8 confirmed matching schedules and authored-range master bytes.

| Study | Seed 7 / 8 LUFS | Seed 7 / 8 dBTP | Backings per seed |
|---|---|---|---:|
| Tidal Glass | −24.086 / −24.092 | −9.807 / −9.806 | 6 |
| Receipt Drawer | −20.232 / −20.227 | −5.363 / −5.425 | 10 |
| Flyover Lights | −18.795 / −18.792 | −2.189 / −2.545 | 8 |

All six measured masters had zero clips. The initial cross-path inventory
comparison failed: 32 of 48 directory synth prints were exactly the native
samples multiplied by the centered pan gain. `8c09c4cf` adds opt-in
`--unity-backing` to `examples/styles/generate.py`. It renders the two
hard-panned mono voices using the existing CLI. The three original seed-7
inventories were rejected as negative controls. Audio reviewed the scripts.

```sh
python3 -B examples/styles/check_g5.py "$CLI" --compare --seed 7
python3 -B examples/styles/check_g5.py "$CLI" --compare --seed 8
```

`nl2-g5-unity-e3e3af8ee6` used the same release CLI and exactly the two
Python changes at `8c09c4cf`. Both comparisons passed. All 48 backing WAVs
matched by content and multiplicity; all six masters retained their earlier
hashes. Inventory parity does not prove per-clip media assignment. Sidechain
dip estimates remain diagnostic. T-296 is backed up on its own branch;
shared Keys inserts, stochastic crackle, stored Arp and listening remain open.

### Acceptance checks in parallel · 2026-12-16

The [Windows preflight](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7754887926)
uses `a2d29feb`. Its lifecycle tests, capture sources, Win32 wrapper,
toolchain and Cargo manifests and locks match `a505d58a`. The integrated
renderer differs. Record native results under the SHA actually tested.

T-287 `c20431bc` adds `--task nl1` to the [operator protocol](../../tools/agent-eval/README.md#operator-only-live-protocol).
One exclusive Flash archive can hold J3 and J7 with independent five-run
scores, avoiding a second UTC date or an unnecessary run of all prompts.
Astra selects only J3. Audio reviewed the change. On the task tip:

- `python3 -B -m unittest discover -s tools/agent-eval -v`: 35 passed.
- `python3 -B tools/agent-eval/evaluate.py --replay tools/agent-eval/replay.json`:
  one synthetic mastering pass, `gate: null`.
- Offline invocation with configuration and attempts mocked: ten Flash and
  five Astra records in the expected order. Reopening either existing path
  refused the duplicate before any attempt. Replays awarded no gates.

No live requests. T-287 is backed up; A6 still requires owner-authorized trials.

T-297 `066be8ab` had one catalog failure (496 passed, one failed, two
ignored): the test expected a mode name where inspect returns a choice
index. `adf36bc4` fixes the expectations. The original reserved checks (2),
engine (83, one ignored), persistence (85) and UI (4) passed. Clippy found
two constant-chunk lints in the Formant test, addressed by `b10f6848`.

The first private join `521f6c55` passed 21 tests per VM configuration,
both CLI configurations, six engine tests and 72 desktop tests. Clippy and
UI compilation failed: in addition to the Formant lint, the Forge shelf test
referred to `normalize` after extraction. `2f9285eb` → `58258561` compares
both complete orderings of 128 presets independently. Effects reviewed the
test; formatting and `git diff --check` passed. Both registry configurations
need the corrected UI and strict lint results before handoff.

### Owner decisions · 2026-12-16

- G1: the owner confirmed both drops of Pressure Lock, seed 7, PCM24 SHA-256
  `2912c7679eb3d5efaad7c4b30a65bd4d2930f0299a90b432d4a37568b2749f4e`.
  Windows should verify that patterns, Forge patches, modulators and the mix
  remain editable through save and reopen.
- Q4: compare an isolated experiment against the baseline on Linux and
  Windows. Retain all production math and render references. Q6: probe the
  current device path only; a 480-frame result cannot pass the 256-frame gate.
- The Windows host has physical output, a safe test input, two displays and
  a human helper. MIDI hardware is unconfirmed. The owner requested a separate
  host for model testing with its usual models. Paid trials were not authorized.

### Published `a505d58a` · 58/64 NL1 · 2026-12-16

The [Linux gate](../evidence/next-level-nl1-linux.md#published-a505d58a--2026-12-16--5864-nl1)
passed 42/42 stages at `a505d58a5874388354e960f6a8b01bfc0d49461a`.
The live preview advanced from `09e71a72` by fast-forward. `main` remains
`745e4ab7`. Native verification can start on this [exact pin](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7755731599).
V13 remains open against both the J1 offline target and the Heavy deadline.

### Shared frontend verification · private integration

The `3447e6de` check passed 23 default VM tests, 24 each in the engine and
engine + NL2 configurations, both CLI registry checks, eight engine and 72
desktop tests. The debug receipt batch passed 51 (one ignored), including
all four installation cases; the release run passed all four. Clippy and
UI compilation still failed at the previously noted Formant and shelf sites.

`nl1-vmprism-3447e6de7a` used the combined export `22ca17abefa7ef9c1612ef544d2ff3efc6e61364`.
The external `forge_prism.rs` regression
`prism_edits_keep_oscillator_identity_and_signed_matrix_overrides` and strict
Clippy passed. `51553838` brings the published preview into this integration.
Two earlier jobs targeting `f50b1679` and `58258561` were deferred before
compilation at the disk admission check. The combined verification at
`51553838` supersedes those submissions.

### Shared task backups and Windows preflight · 2026-12-16

`nl2-runeaa-51553838f8` passed [15 targeted stages](../evidence/next-level-nl1-linux.md#shared-frontend-integration--51553838).
The corrected Formant lint and both Forge shelf orderings passed in the
combined source. Task branches were pushed together and verified on origin:

| Branch | Revision | Integration scope |
|---|---|---|
| `task/T-297-rune-effects` | `b10f6848d17bba0513ab28fbbf0e4a95dc5a0c59` | `rizz-dsp/nl2-effects` and Squash key capability |
| `task/T-300-plan-receipt` | `87c47c73be5eea38d33d230fbf7e30938fab1a72` | Installed generation at a completed block |
| `task/T-299-macro-capture` | `35039e236283236d3c20170f2fa47f115dba37c2` | Control-thread passes and guarded desktop commit |
| `task/T-298-rizz-vm` | `2f9285eb570eba82f2f35cced67fdd0428be98ac` | Shared decoder, telemetry, headless models and host adapters |
| `task/T-214-nl-q5` | `7da0d8644d081fc23e27399fa26d93c831afaadf` | Null clock diagnostics; integration also keeps the shared Win32 process probe |

The combined source remains separate from the published `a505d58a` gate.
Windows owns [Rune adoption](frontend-consumption.md), its separate lockfile,
and resolution of the decoder overlap. Integrate the engine receipt and
shared models before displaying an observed modulation marker.

[Native preflight](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7755802716)
at `a2d29feb65fa45b22886504823c3a407e79a808e`: output lifecycle 4/4, handles
224 → 224. Recorder after-play 250 → 250 with 145 immediate cancellations
and five nonempty takes; after-input 150/150 nonempty, finalized WAVs.
The earlier cycle-19 failure did not recur. Retain the failed quiet-machine
raw slope (−3) alongside the isolated and warm results (0). All tested
counts 1–32 failed to elicit worker Initialize rejection. MMCSS succeeded;
fallback and dual denial need verification. Both endpoints delivered 480
frames for 256 requested at 48 kHz. Physical 256-frame R-PERF-04 remains open.

### Windows standalone gate and follow-ups · 2026-12-16

[Windows at `a505d58a`](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7756737088)
reported a failed native `check.ps1`: `manual_bits` on the Win32 ABI check
and seven failing snapshot tests. Six tests have targeted authorization;
`snapshot_devices_dock_1280x720` needs [separate image review](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7757074402).
Fault injection passed 85/85. GUI journeys passed 16/18; J3 and J5 showed
different path separators on exact document comparison. T-210 `7bbf4d24`
resolves the private fixture root before import and tests Windows spelling.
Repeat both saves with the original forward-slash target and a native one.

Windows J1 offline 51.4×/50.4×/60.6×, mean core 1.49–1.69%, zero ≥10 ms
in each 600-call window. Heavy reached ≥10 ms on 35/12,000 pooled calls,
p99.9 10.52 ms. V13 remains open. Raw handles were flat when warm but the
required Initialize rejection was still absent. Recorder after-input delivered
150/150 nonzero takes. Neither result cancels the earlier quiet failure.

The first cross-check `winprobe-12503b33-298a9971` failed `manual_bits` on
both Windows targets. The revised [Q2/Q3 tasks](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7757286185)
passed `winprobe-ddb24a7c-9e555638`, five stages, results SHA-256
`81231aff334f5e737ed0853c1ee0c64cd01f409604641ed464ae2c4156e87f85`:

- T-211 `ddb24a7c99205cd2aa4e077915a047d111923f63`: `cargo clippy --locked --target <target> -p rizz-audio-io --all-targets -- -D warnings`;
  `cargo test --locked -p rizz-audio-io --no-fail-fast` on Linux passed 70,
  one ignored. Each raw test now runs in a separate process.
- T-212 `9e5556386e9b0abaf60b6777b48d7a298217d2f1`: `python3 -B tools/wasapi_priority.py <new-dir> --check <target>`;
  disposable worker export, strict Clippy, 74 pristine and nine pinned files.
  Both tasks checked `x86_64-pc-windows-msvc` and `x86_64-pc-windows-gnu`
  with `RUSTFLAGS=-Dclashing_extern_declarations`. Native execution is pending.

### Shared preview published · `7607e14c` · 2026-12-16

After independent review and [42 Linux stages](../evidence/next-level-nl1-linux.md#published-7607e14c--2026-12-16--5864-nl1),
`preview/next-level-nl1` advanced from `a505d58a` to
`7607e14c528c69b017ae8433ca3b172952c82e58` together with `task/T-210-nl-q1`
at `7bbf4d24368c23df73c450f387a33bfbb90f76fe`. Both refs verified on origin.
`main` remains `745e4ab7`. [Native handoff](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7758547168).
58/64 NL1, 58/98 overall. Q2, Q4, V13, G1, A6 and D1 still await evidence.

Windows reports for the **previous preview** `a505d58a`:

- [Interactive J8](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7758356402):
  negative-origin 4K geometry, both preference paths, focused shortcuts,
  monitor power-off rescue and clean quit passed. Both displays were at
  100%. 125%/150% remain untested. Endpoint loss invalidated the first
  hour-long soak at minute 22; the process exited cleanly with status 1.
- [Native status](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7758380386):
  JSON startup succeeded on retest, including BOM and whitespace variants.
  Both endpoints delivered 480 frames. The 600 s physical run had zero
  xruns and 6.2% load at that period. R-PERF-04 still needs actual 256
  frames. Preserve the earlier quiet −3 and the later flat isolated slopes.
- `7ced435a` combines Rune with `a505d58a`; Windows reports 292 tests,
  Clippy and 8/8 acceptance. A read-only merge simulation against `7607e14c`
  found only `crates/rizz-media/src/decode.rs` conflicted. [Requested](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7758556665)
  the missing T-21 PNGs and checksum file; the cited evidence path does
  not exist in the fetched tree. The six W2 authorizations exclude T-21.

### Rune keyboard navigation · owner decision · 2026-12-16

The owner sent approval for [option A](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7758758974).
Windows owns roving focus for the mixer, drums, browser and MIDI editor.
Tab and Shift+Tab enter and leave each composite. Arrow keys move inside it.
Keep the global 24-stop limit and full keyboard access. Verify visible and
accessible focus, with fresh and restored layouts, including each open panel.
The arrangement retains one stop. Give trim grips a separate key prefix so
the 59 clip bodies correspond to 59 accessible options, excluding 118 grips.
Implementation and native regression results are pending.

### A6 · model scope and independent scoring · 2026-12-16

The owner excluded Astra from this campaign's evaluations. The active
official profile is `deepseek-flash` at `api.deepseek.com`: ≥4/5 J3 with
40 calls and ≥4/5 J7 with 15 calls. Its [host report](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7759644958)
records no official credential. Both scores remain unmeasured. No new
capacity or calls were authorized by this scope decision.

Linux rescored the ten `custom` archives in [PR #5](https://github.com/mojomast/rizzdaw/pull/5)
at `0d47be0f2d3776e6caf17d6fa84cb4eb004ac317`. Application `800e9fbf`,
`tools/agent-eval` overlay `c20431bc`. ZIP SHA-256
`48bf744ee4ebe3361e91bf711bebcc5fcfbb2627747f4afc61ae8f22c12a2786`.
For each archive `evaluate.report(records, 'custom')` reproduced the stored
results. Prompts, recorded model IDs and tool-call counts were checked;
50 distinct transcripts, all attempts retained, no live calls or rerenders.

| Reported model | J3 | J7 |
|---|---:|---:|
| `deepseek-v4.1-flash` | 2/5 | 0/5 |
| `iceman-contributor-free` | 3/5 | 3/5 |
| `muse-ember-1.1-free` | 3/5 | 1/5 |
| `glm-5.3-flash` | 0/5 | 0/5 |
| `kimi-for-coding` | 3/5 | 1/5 |
| Total | 11/25 | 5/25 |

Five J3 attempts missed `weakest_kick_dip_db_60ms`. Eight J7 attempts
failed `routing_roles` and four failed `compressor_key`. Checks overlap.
Two failed J7 attempts on `deepseek-v4.1-flash` counted 16 requested calls
against 15 allowed. Entire final groups were rejected (12 + 4 and 11 + 5).

### A6 / A9 · archived feedback and reproductions · 2026-12-16

Published and verified T-287 `1970180e` and T-288 `5a8b9e14`. Integrated
privately at `867ee6e7`. The [testing-host follow-up](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7760031299)
requests offline checks. `2811c9a0` limits official task selection to Flash;
historical profiles still replay. `grading.py`, both scripted controls and
the replay fixture match `c20431bc` byte for byte. The revised harness
reproduced all ten archived summaries and all 50 individual scores.

- All 30 recorded full-range Bass responses lacked kick data after
  compaction. `02ecdf6d` keeps the full list if it fits. On the 20 complete
  **final** Bass observations (separate from the 30 tool responses), all
  1,440 kicks and 20 minimum dips survived; largest response 4,307 encoded
  characters. Flash stand-in J3 #2 had an 8.802 dB master median but only
  2.419 dB on the weakest Bass hit.
- Reproduced J7 #3/#5 import ordering with the Linux `7607e14c` CLI and
  generated stems. Five imports then 140 BPM: end tick 9,874 on all five;
  tempo first: 11,520. `1970180e` reports the specific incomplete-bar
  failure for `listen` and `critique` without forwarding stderr or paths.
- All four failed compressor checks had an enabled device and a connected
  Kick route but no explicit `key` setting. The [guide](../agent-guide.md)
  explains detector selection, return vs group, timing and per-hit dips.
  Parsed 10 fenced JSON blocks. Planned, applied and inspected the new drum
  example with and without `params.key: "external"`: same source and device
  relationships, saved key `1.0` vs absent. No live improvement measured.

`python3 -B -m unittest discover -s tools/agent-eval` passed 38 tests;
`python3 -B tools/agent-eval/evaluate.py --replay tools/agent-eval/replay.json`
exited 0 with a null gate. `python3 -B docs/next-level/validate_dispatch.py
--summary` passed, 98 cards. `pwsh` was absent from PATH; invoking
`/tmp/opencode/rizz-pwsh/pwsh -NoProfile -File scripts/cleanroom-check.ps1`
passed (2,290 files). Next integrated Linux and Windows gates pending.

### Q5 / J8 · hour-long observations · 2026-12-16

**Linux `7607e14c`, null driver: numeric gate failed.** Release R-PERF-01
measured 9.455×, 9.895× and 9.780× (median 9.780×, all three BLAKE3
`4baa4602e3357264c1a3e102813f6dbe608ee04a4877cc0739376fd37a8297b8`).
Orchard, Pressure and Take generated and reopened successfully. The soak
command `rizzdaw --soak perf01/perf.rizz --minutes 60 --rate 48000 --buffer
256 --null-audio --report-to null60.json` wrote the report and exited 0.
`python3 -B tools/check-soak.py null60.json` and the milestone wrapper
exited 1. Raw report SHA-256
`e3cebc9448f7244a4458b5f4a1ff2476660c07915ce68a9d1a1ddf9e59255593`.

- 671,611 × 256 frames: 3,581.925333 s of audio in 3,600.001870 s wall
  time. No skipped slots. The 18.076537 s gap is accounted for by 1,723
  after-sleep resets (14.552109494 s) and 326 immediate resets (3.524416115 s),
  with −223.870 µs period rounding and +234.911 µs residual. This accounts
  for elapsed time; the counters alone cannot identify why a wakeup was late.
- Backend xruns 2,049, engine xruns 1,362, bridge misses 1,372. These
  counters can overlap. No clips or missed plans. Service mean 763.224 µs
  (14.31%); histogram p95/p99/p99.9 floors 1,491/2,872/6,984 µs; measured
  maximum 84,109.428 µs. RSS +0.318 MiB/h, three open FDs throughout.

**Windows `a505d58a`:** [physical soak report](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7759755595)
records 3,600.011 s wall time, 360,005 fixed 480-frame callbacks, zero xruns
or bridge misses, 0.68% load, +0.348 MB/h and handles 254 → 251. Compilation
overlapped minutes 32–60. The actual 480-frame period fails the 256-frame
requirement. [J8 CPU](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7759879322)
was 2.66% docked vs 1.63% detached (reported ratio 0.612 ≤ 1.35) in two
45-second windows with playback requested by simulated keystroke. Mixed DPI
125%/150% remains uncovered. These are host reports, pending raw receipts.

### Linux experiments and Windows review · 2026-12-16

- **V13:** [direct-input trial](../evidence/T-277-review-linux.md#direct-input-trial--eb2b94fc--2026-12-16)
  `eb2b94fc` stays private: 141 passes, 20 exact stereo files and 243 focus
  matches; J1 median 38.266×, Heavy late on 567/1,800 ordinary callbacks.
- **K4:** published `task/T-295-nl-k4` at `7075de11`. Only the new engine
  integration test changed. `cargo test --locked -p rizz-engine --test
  k4_catalog --test synth --no-fail-fast -- --test-threads=1` passed 3 + 14.
  `cargo clippy --locked -p rizz-engine --test k4_catalog -- -D warnings`
  passed (four existing unused workspace dependency warnings). Checked 107
  names and 104 overrides, malformed vs unknown tones, and 31,000 stereo
  frames per partial/empty v1 override against the resolved tone at different
  block sizes. Production v2 remains pending.
- **[Q2/Q3](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7760345877):**
  Windows reports 4/4 isolated raw cases at `ddb24a7c`, output handles
  248/248/248 and input 248/250/250 (baseline/50/150). Await the remaining
  series, actual rejected format and recovery log. At `9e555638`, fallback
  priority 15 on both directions; 5/6 passed. Input/normal faulted under
  load. Preserve the failure beside the isolated retry; cause unresolved.
- **[Q4](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7760460800):**
  Windows reports zero arch–soft sample differences on the three showcases,
  native/arch/soft 5.630×/4.387×/4.401× and elapsed penalties 11.57%/14.23%.
  Both exceed 3%. Verify six raw timings per mode and `median_s` arithmetic
  before drawing cross-host conclusions. Compare both captures at `bb4a8f88`.
  The Windows preview gate hit paging-file error 1455; a rerun is pending.
- **[Devices review](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7760486789):**
  verified four native artifacts from `1155d67c` via `a7eb0e01`. Compared
  the Windows reference to the `a505d58a` render `ddc236b6…`: 9,785 changed
  pixels (5,877 red in the diff), all inside x `[996,1219)`, y `[432,649)`.
  Attack moved up; Release, Makeup, Mix and Detector fill row two. Key,
  Key high-pass and Key cutoff are legible on row three (internal/off/80 Hz).
  Same bounds and layout as the approved Linux change. The owner separately
  [approved one Windows image](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7769724634)
  conditional on matching the reviewed capture at `7607e14c`. Native match,
  single-file commit and clean gate pending. W2 covers the prior six tests.
- **[Q3 follow-up](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7760552278):**
  Windows reports 6/6 on an isolated rerun at `9e555638`: 155 MMCSS attempts
  per case, fallback counts 0/155/155 for each direction. Original input
  fault retained; the clean run did not reproduce it. Raw logs pending.

### Combined NL2 catalog · 2026-12-16

Private `89ffb302859f4819fb6f77e8523869f50af10d83` combines A8, G2–G5 and
`7607e14c`. `nl2-catalog-89ffb30285` passed formatting, strict CLI Clippy,
release build and `cargo test --locked --release -p rizzdaw-cli --no-fail-fast`
(223 passed, six ignored). The separate `--test style --test intents --
--include-ignored --test-threads=1` run passed 11 + 4. The runner then stopped
because it expected ten style tests. Verified every test name against the
source and checked the prior log hashes before continuing at the same pin.

`nl2-catalog-89ffb30285-renders` passed 59 commands including all 11
`style --check` calls. CLI SHA-256 `e1f67b661c5ebadb3de860c4b89c5cf8c2f8226b16e1ff311489db83a346c417`.
For the nine NL2 starters, `new-song --style ID --key KEY --bars BARS --seed 7
--out DIR` followed by `inspect DIR/Song.rizz` preserved each revision, tempo
and track list with zero warnings. `render DIR/Song.rizz OUT.wav --range BARS`
ran once by default and once with `RIZZ_FORGE_EXPORT=1`. Both modes matched
the earlier master SHA-256 for each song and left the input files intact.

| Style | Key | BPM | Bars | WAVs | Frames per mode | Master SHA-256 prefix |
|---|---|---:|---:|---:|---:|---|
| dnb | Dm | 174 | 20 | 12 | 1,324,138 | `5df5b4d5e3e7` |
| house | Am | 124 | 16 | 10 | 1,486,452 | `679e072a6d69` |
| techno | Dm | 131 | 16 | 9 | 1,407,023 | `e717a958ab25` |
| ukg | Dm | 132 | 16 | 10 | 1,396,364 | `4c46fe0e00ba` |
| trap | Fm | 144 | 20 | 10 | 1,600,000 | `b2151dd1f1fa` |
| future-bass | Ab | 160 | 12 | 10 | 864,000 | `044285df47fd` |
| lofi | Dm | 80 | 12 | 10 | 1,728,000 | `96ce19c03795` |
| synthwave | Em | 100 | 8 | 8 | 921,600 | `00d4c668b807` |
| ambient | F | 72 | 10 | 6 | 1,600,000 | `0836012d5b83` |

The independent receipt audit checked 12,327,577 frames per mode against
tempo and length, then matched all 85 original backing hashes against each
of two retained runs. Eight older folders also hold a later `Edited.rizz`.
Each extra WAV matched that edit's published media ID and reopened project.
Audit SHA-256 `e17bf852fa5620a8ce453bbc4851755db3c589a463f59958ba31433ccad65494`.
Listening and the remaining G5 arrangement requirements are open.

### K4 · persistence experiment · 2026-12-16

Published `task/T-295-nl-k4` at `2fa5666d31c17a89f2b5527a82ae0f25237a682c`.
The [test-only guard](https://github.com/mojomast/rizzdaw/blob/2fa5666d/crates/rizz-persist/tests/k4/owners.rs)
binds pattern tokens to project, track, clip and live/frozen status. For an
opaque nested source it retains the entire keyed Forge score. Tests cover
`.rizz` and `.rizz.json` title edits, equal values with distinct wire spelling
across a track reorder, refused owner/key changes and escaped duplicates,
131,072-byte entries, 1,048,576-byte scores, 256 sources and a current v1
writer byte comparison. No catalog lookup occurs in persistence.

`nl2-k4owners-cb1dd59123`: `cargo test --locked -p rizz-persist --test
k4_owners --test native_slot --test passthrough --no-fail-fast --
--test-threads=1` passed 5/6, 9/9 and 5/5. The first expectation counted the
fixture's final LF after the token. `2fa5666d` explicitly supplies that
separator outside the expected bytes. `cargo test --locked -p rizz-persist
--test k4_owners -- --test-threads=1` passed 6/6. `cargo fmt --all -- --check`
and `cargo clippy --locked -p rizz-persist --test k4_owners -- -D warnings`
passed (four existing unused dependency warnings in the workspace manifest).
Final log SHA-256 `66ed1b7d14d350bae1934eff7e6208e2851b986769bbeb8032c8661d889bf750`.
Production needs bounded project and extra-field scanning, exact preservation
or pre-replacement refusal, historical writer goldens and verified reprints.

### Native checkpoint and Linux gate interruption · 2026-12-16

- [Windows interim report at `7607e14c`](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7770977599):
  perf, journeys, Clippy, fault injection, deny and cleanroom passed on
  serialized reruns. The six W2 tests updated seven authorized references.
  Ordinary shell comparison passed 18/19; the remaining Devices mismatch
  was 5,877 pixels. [Confirmed the separate owner approval](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7771717037)
  and sent the exact RGBA8 digest. Await a matching capture, Windows commit,
  full gate and exact J3/J5 results. Windows reports Rune `9c193f13` locally;
  the remote was still `a7eb0e01` at review time.
- Linux `5cb2f0dc` passed the first 25 stages through `saved-copy`. Workspace
  2,118 passed / 37 ignored, fault injection 86 passed, perf 14 passed /
  2 ignored, GUI journeys 18 passed including exact J3 and J5, Workshop
  24 passed, 384 preset bars, 80 parity renders and 120 comparisons.
  The disk guard stopped `site` at the 4 GiB reserve. Retained the original
  command header, logs, parity JSON and prefix receipt SHA-256
  `291424068c436fcc8f8184abab5b269373201d2049c9c2c52de2c88ab90a58df`.
  The 18-stage continuation starts with a fresh release companion at the
  same source tree, including the separately invoked Pressure Lock edit test.

### Published NL1 · `5cb2f0dc` · 2026-12-16

Fast-forwarded `preview/next-level-nl1` from `7607e14c` to
`5cb2f0dc7fa280cbd8cff3dc77cfc32a75288f28`, tree
`1ddf30433dd01c1d170b399f8b4a2892708a21f7`. Verified the preview, main
`745e4ab7` and the three live task heads before and after publication.
The [Windows handoff](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7773042100)
matches the audited body, SHA-256
`1559c477156297e014a3421efcaabf75d4be1777a1b574b4517d46ea82ad17b1`.

- All 43 stages passed, keeping the original 25 receipts. The 18 remaining
  stages ran in a fresh target after rebuilding the companion. Results:
  `749d741cfaf830f293f0d114806d8da94fdef2b03bcc55b652497be18e9563bc`;
  54-file audit manifest including interruption records:
  `cfc33a2a03090e2ad831e38a2213d04822a83b5876f6a6e38b0984cb9208126f`.
- T-286 `adcffbc0` adds the desktop Pressure Lock regression. T-287
  `1970180e` and T-288 `5a8b9e14` improve evaluation feedback and the
  guide. No production DSP, file-format or frontend API change. Verified
  [97 WAVs](../evidence/next-level-nl1-linux.md#audio-comparison--7607e14c--5cb2f0dc--2026-12-16)
  and both scripted grades against the preceding preview.
- V13: J1 met both budgets 3/3 this time. Heavy missed 540/1,800 ordinary
  and 1,259/12,000 pooled callbacks. Keep the original thresholds.
- 58/64 NL1 and 58/98 overall. Q2, Q4, V13, G1, A6 and D1 remain open.
  Await native logs, cross-host math comparison, Pressure Lock edit and
  playback results, approved model access, G7 and Windows captures.
- The released T-286 and T-287 checkouts retain their branches. Reversible
  tracked asset exclusions recorded under `sparse-5cb2f0dc-published/`
  freed 319,975,472 bytes. Zero-only block reclamation on completed WAVs
  freed 252,932,096 bytes, skipping both masters. Verified all 97 files
  against the pre-existing audio inventory after reclamation.

### K4 · historical v1 writers · 2026-12-16

Published `task/T-295-nl-k4` at `7d51f5cba80abe946eefc99024f92588b169327d`
(tree `c7d4f0ae50215597c2112ee385ddd89443fb2e29`). The five commits since
`2fa5666d` change nine test files. The [fixture](https://github.com/mojomast/rizzdaw/blob/7d51f5cb/crates/rizz-persist/tests/k4/legacy.rs)
uses both live and frozen recipes, a partial patch, an empty patch and
vendor metadata. Clearing the last pressure point projects an unkeyed
recipe to v1 by changing only the two validated version tokens. An explicit
zero-valued point still counts as expression. Opaque and keyed records
are ineligible for this projection.

Two disposable exports of `800e9fbf20a73d8aadee2c6e47810e0ecf88c982`
captured the original outputs. `encode` writes DTO order; `save_atomic`
serializes a JSON value. Both paths reopened and wrote identical bytes
on their own second pass. Parsing the two compact documents yields the
same values but the bytes differ. The [six BLAKE3 assertions](https://github.com/mojomast/rizzdaw/blob/7d51f5cb/crates/rizz-persist/tests/k4/writers.rs)
use each historical path's own output. Packed lengths: 1,131 and 1,139
bytes; each compact payload 2,812 bytes and each pretty export 5,315 bytes.
An injected failure after verification preserved both original files and
left no temporary entries. Capture receipt SHA-256s:

- `nl2-k4-before-800e9fbf20`: `5c45d02327e215e476864fa01f5c9fe003338ae4d3f1e0e78b6b319031d7b757`.
- `nl2-k4-atomic-800e9fbf20`: `5d5e69b6131898f62d342a506f718d88ad8427542434aff3cd935d32198196e7`.

At `a905ffe9`, 112 passed, none ignored. This includes flattened metadata
accounting, the 32/64 container depths, mixed-source note budgets and a
second size check after restoring original spelling. Log SHA-256
`cbd06f982a1e5b05784c3281a27fc7912740811ae3ad25e755b9ee7b48aa3688`:

```sh
cargo test --locked -p rizz-score-wire -p rizz-persist --features rizz-persist/fault-injection --no-fail-fast -- --test-threads=1
cargo test --locked -p rizz-engine --test k4_catalog -- --test-threads=1
cargo clippy --locked -p rizz-engine --test k4_catalog -p rizz-persist --test k4_owners -p rizz-score-wire --test k4_prototype -- -D warnings
```

At `7d51f5cb`, 28 focused tests passed, none ignored. Both batches passed
strict Clippy; Cargo emitted four existing unused workspace dependency
warnings. Log SHA-256 `aa5e264a5ee6ee8971567ca167c332ac6b95fffe9417521ce9cdb940cbf9f349`:

```sh
cargo fmt --all -- --check
cargo test --locked -p rizz-persist -p rizz-score-wire -p rizz-engine --features rizz-persist/fault-injection --test k4_owners --test k4_catalog --test k4_prototype --no-fail-fast -- --test-threads=1
cargo clippy --locked -p rizz-engine -p rizz-persist -p rizz-score-wire --features rizz-persist/fault-injection --test k4_catalog --test k4_owners --test k4_prototype -- -D warnings
```

The first local receipt checker excluded digits from filenames and stopped
at `project_v1.rs`. Replacing that pattern with the exact nine paths let
the audit check the original receipts. Production ownership, reprinting
and expression scheduling still need integration and review.

### K4 · verified reprints · 2026-12-16

Fast-forwarded `task/T-295-nl-k4` through `3160216a` to
`23c9ba26cdf3c03f5c4ca89a782614b7f1b55f55` (tree
`47323ee27a71fff8661ed7a2b28a17a0ff885419`). Two engine test files changed.
The [test](https://github.com/mojomast/rizzdaw/blob/23c9ba26/crates/rizz-engine/tests/k4/print.rs)
projects an unkeyed, unexpressed recipe before binding. It matches a
separately written v1 score, key and note span `[0,24000)`. A keyed wrapper
with a substituted future recipe, unexpressed v2 or changed v1 note was
refused before serialization completed. Both saved files retained their
original bytes. The test also rejected a collision at the old WAV path.

For the edit from MIDI 60 to 67 the worker produced a distinct key and WAV.
Removing the new WAV before project save left the prior slot and backing
usable in both containers. Restoring it allowed replacement; ordinary open
found the edited backing, and verified open recovered the native slot,
wrapper ID, source and vendor fields. This exercises worker and persistence
boundaries in a test fixture. It does not enable production v2 or implement
an editor transaction. Key and media verification are separate checks;
the publisher must keep the pair returned by the same `BoundSource` job.

```sh
# 3160216a: 1 passed, 3 filtered
cargo test --locked -p rizz-engine --test k4_catalog -- --exact print::project_before_binding_and_refuse_an_in_place_score_rewrite --test-threads=1
# 23c9ba26: 4 catalog and 8 Forge print tests passed, none ignored
cargo test --locked -p rizz-engine --test k4_catalog --test forge_print --no-fail-fast -- --test-threads=1
# Passed at both pins
cargo fmt --all -- --check
cargo clippy --locked -p rizz-engine --test k4_catalog -- -D warnings
```

Run logs SHA-256 `d853be71ce4f2c485b353648017c0546375f31308089b2044bf7ed307864a56e`
and `e4a8663bda6cd8aecdce76b5035cab7f3ef8af327c5e83f2c3d78f8d6121f842`.
Live branch verification receipt `90376f150917552845af68a19dd71efb0fc270f3feacbf54e0507805053c892e`.

### K4 · isolated legato clock · 2026-12-16

`task/T-295-nl-k4` fast-forwarded to `0ef99903af767492888e589eb13f69e18ceb5dcc`.
The [test-only schedule](https://github.com/mojomast/rizzdaw/blob/0ef99903/crates/rizz-engine/tests/k4/legato.rs)
uses the validated wire fixture and real V5 gate identity. An isolated
24→31 glide starts at frame 24000, reaches 27.5 at 28800, 29.25 at 31200
and 31 at 33600. The left trim retained B's clock after A ended. Tests also
check fractional knots, interruption without bend carryover and refusal of
held-note returns. No live voice override or expressive playback is enabled.

`cargo fmt --all -- --check`, `cargo test --locked -p rizz-engine --test
k4_catalog -- legato:: --test-threads=1` (3 passed, 4 filtered) and `cargo
clippy --locked -p rizz-engine --test k4_catalog -- -D warnings` passed.
Log SHA-256 `77d8c23b452c3122cd7c21a1872d9f0c25ebac66f94a239eb22cee7ad6c2dd52`.

### K4 · test-only slide projection · 2026-12-16

`56b5a2d757d05b97d5190665638eced2f344759f` binds slide endpoints by
original wire ordinal before filtering. The [projection tests](https://github.com/mojomast/rizzdaw/blob/56b5a2d7/crates/rizz-engine/tests/k4/projection.rs)
exercise missing and duplicated destinations, onset ties, reordered and
shortened gates, cross-track/layer/clip substitutions and fan-out pruned
to one survivor. Inputs simulate the final emitted rows. The actual K5
transforms still need to carry tags through each stage.

`cargo fmt --all -- --check`, `cargo test --locked -p rizz-engine --test
k4_catalog -- --test-threads=1` (10 passed) and `cargo clippy --locked
-p rizz-engine --test k4_catalog -- -D warnings` passed. Log SHA-256
`1f0956ce2dcb134742f8e7ea08ed5bcf7c69f99cea43a91f8247902f5777d891`.

### Native verification · `7607e14c` · 2026-12-16

[Windows reported](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7779542130)
all 19 stages following `check.ps1` passed. GUI journeys 19/19, plus exact
`j3_save_guard_and_reopen` and `j5_clap_controls_and_state` passes, confirm
the mixed-path fixes on Windows. The report includes fault injection,
release build, three `rizz-vm` configurations and both Forge measurements.
The Linux audit reconciled all 15 ordinary and three complete pooled
Forge rows. [Results and trial measurements](../evidence/T-277-review-linux.md#native-windows--7607e14c--2026-12-16).

The [one-image approval was reconfirmed](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7779606267).
Verified [Windows' two commits](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7780072007)
on `task/windows-nl1-verification`: `fd411a330c98979194ca2f343ac8690b23d78086`
changed exactly the seven W2 PNGs, `0e26e5e33114a150c0e9836e7fb3bc28c307a238`
only Devices. The new PNG matches the reviewed bytes and decoded RGBA.
Windows [reported](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7780181452)
the exact Devices and compressor layout tests plus 19/19 shell tests passed
with updates disabled. The [standalone `check.ps1` gate](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7780333917)
then passed at `0e26e5e3`, including `test-fault`, deny and cleanroom.

Windows reported a successful workspace check and 121/121 studio tests
after merging `9c193f13` with `0e26e5e3` at `843f89ec` and updating the
Squash key test at `4e333237`. The subsequent published Rune merge
`4e60cbc0e9ec2e6de900942140181670e55d05ab` has parents `4e333237` and
`5cb2f0dc`. Its tree `b5820e0104168331da501b3f47fe623cd9ab5534` matches
`git merge-tree --write-tree 4e333237 5cb2f0dc`. Compared with `5cb2f0dc`,
only the eight verified PNGs differ under `crates`, `apps`, `scripts`,
`tests`, `benches` and the root Cargo files. The shared decoder is intact.
Receipt `281298f5367fddcce93d443cd99fd40a2f63db147121bd46a9000ed378b5af8a`.
This tree still uses Rune's local macro capture and the preview decode and
hash are separate reads. Windows is investigating a main-thread stack
overflow when floating the mixer or browser before the first view render.

The `5cb2f0dc` Pressure Lock regression postdates this gate. Remain at 58/64
NL1, 58/98 overall: the two journey fixes confirm existing work. Heavy
still has deadline misses. Q2, Q4, G1, A6 and D1 need separate evidence.

### Combined Rune `bc4b14cd` · 2026-12-16

Fetched `bc4b14cd70a56758aef27222533d6aebd0ea37e4`, two commits after
`4e60cbc0`. All seven changed paths are in `experimental/rune`. The local
mixer copy is gone. Rune imports the shared VM, calls `routing::strips` and
`routing::plan`, retains host commit guards, enables the three optional
effects and guards insertion. Exercise non-default edits in the recall test:
the initial test sets parameter zero to its existing default. The browser
[single-replacement fix](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7784601217)
still permits a second replacement before the final hash (see frontend
consumption). Static review only. Windows [reported](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7784409449)
the native Pressure Lock regression passed. Its later report describes storage
exhaustion in the full gate and a serialized retry. Interactive playback
evidence and the retry result remain outstanding.

[Serialized retry](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7785369952):
Windows reports the workspace still compares red on the old shell references
at the exact Linux pin. Fresh captures match the approved Windows images.
The library passed 435 tests together, with one failure in isolation for
`docked_files_drag_and_replace_guard`. Rune reports 155 library passes and
strict lint at `bc4b14cd`. The latest update describes the Pressure Lock CLI
build as in flight. [Requested the exact pin and shared two Rune follow-ups](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7785458596).

### Rune macro capture and standalone edit evidence · 2026-12-16

[Windows confirmed](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7785933472)
the matching `5cb2f0dc` release CLI and two passing Pressure Lock regressions.
Report SHA-256 `dc8ffbc14de447c84a6dc34ed5a91adddb3ec7d1193f55a03e2f54003eb37819`.
`e2e869382a37f866cf225667c768d9186c199d82` adds one commit to `bc4b14cd`.
Reviewed three changed Rune files: the host drives shared `capture::Pass`,
clears monitoring on finish, validates the snapshot and rebuilds before
history publication. Windows reported 156 library and 121 Studio passes.
One UI edge remains: Retry calls `finish` even on an unmergeable pass.
If `merged` is absent, this takes the pass and drops it. Offer only Discard
in that case and retain Retry when a merged lane failed to publish.

### K4 and K5 · joint stage probe · 2026-12-16

`git merge-tree --write-tree 56b5a2d7 e41d94d6` produced the private
`97db7a219b2670187db8ecf4fb0eb7cecff688c0` export. Added a test-only
instantiation of the actual K5 stage with a tagged note and one pre-sort
emission stamp at fill time. The ordinary chain in the same executable
served as the independent output and error reference. The decoder, transform
implementation, saved note type and project files in the export are original.

`nl2-k4-stages-b9f1154466` passed `cargo test --locked -p rizz-engine --test
k4_catalog -- --test-threads=1` (14/14) and `cargo clippy --locked -p
rizz-engine --test k4_catalog -- -D warnings`. The four joint tests cover
all six Arp modes with indistinguishable parents, octave copies, Chord,
Scale, Velocity, Humanize, Ratchet, a second-stage restamp, empty chains,
the 128/129 held-note limit and the 4,096-note limit. The audit stripped
the probe stamp and import adjustment and recovered the K5 source exactly.
The first harness `968eaa918e` failed at compile time because a local
`division` parameter shadowed the function; `self::division` fixed that.
The experiment exercises worker-side lineage. Live expression, playback and
the production contract remain open.

Results SHA-256 `459e384ec4612130ad3516a525d9efda1f47b50b22f45b6a3faa54d4d59189e3`;
audit `6ab16472be8335d91fa093b64c79d28a0ebfc4f2f70f4e739bf6fcd95f6b52e4`.

### Rune modulation observations · 2026-12-16

[Windows reports](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7786152881)
157 library and 121 Studio passes, strict Clippy and fmt at
`07a0be446b5f4240e8ad0fd995da6af6c7ce83db`. Static review of the three
changed Rune files confirms the installed-generation comparison. The new
test exercises eventual observation. It does not sample the interval before
acknowledgment or a rolling seek. Studio still checks just `enabled` and
`playing` around the observation. See the [padding case](frontend-consumption.md#rune-integration--07a0be44).
Both engine regression names were verified in the hash-checked `5cb2f0dc`
workspace log; the relevant engine files are identical at both pins.
Report SHA-256 `acfac078f424ebea108a3d650940e46d5956a26faf1974dcf7264397e27919c7`.

### U2 · isolated drag regression · 2026-12-16

Fast-forwarded `task/T-269-nl-u2` from `159aa785` to
`fd3ec98671853052a67cbdab0faa995ec72e9e00` and verified the live ref.
The [test-only follow-up](../evidence/T-269-review-linux.md) passed five
isolated runs and both grouped cases on the Linux preview plus the test.
[Requested Windows confirmation and a rolling seek check](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7786851271).
The published `5cb2f0dc` predates this follow-up. U2 remains one accepted card.

[Windows confirmed](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7787118635)
the same `8c8452d5` tree, five isolated passes and two grouped passes. This
closes the Sampler test follow-up. The same-generation seek issue is separate:
Windows confirmed that transport position advances during compensation padding.

### V13 · sustained voices release · 2026-12-16

The [private release trial](../evidence/T-277-review-linux.md) at `c6595415`
passed 142 tests with one ignored, all stereo and alias comparisons, and the
four Windows-target compilation checks on Linux. J1 reached 40× offline in
two of three runs. Heavy exceeded the 10 ms budget in 163/1,800 ordinary and
709/12,000 pooled callbacks. V13 stays open. The verified preview remains
`5cb2f0dc` at 58/64 NL1 cards.

### T-300 · live insert observations · 2026-12-17

Published and verified `task/T-300-plan-receipt` through `53078985` and
`b1e842e8d0fbd04b7f24640f1fdb2cfc13132a77`. On a disposable Rune `97603270`
export, the three controller tests plus a fake-backend witness reproduced
the backward seek and loop issues. At position 16,896, seeking to zero
left the old 0.46038818 visible before the callback. Seeking to tick 959 in
loop 0..960 left zero markers visible across 160 callbacks and three wraps.
With the [shared adapter](frontend-consumption.md) at `53078985`, no old
reading escaped and all 160 callbacks displayed the updated target. Both
variants ran `cargo test --locked --manifest-path experimental/rune/Cargo.toml
--lib -- controller::fx::tests::modulation_observed_ controller::fx::tests::two_edits_before_one_callback_hide_observed_until_acknowledged --nocapture --test-threads=1`.

At `b1e842e8`, `cargo test --locked -p rizz-engine --test modulation_inserts
--test plan_receipt --test plan_queue --test transport --test rt_safety
--no-fail-fast -- --test-threads=1` passed 61, one profiling test ignored.
`cargo clippy --locked -p rizz-engine --all-targets -- -D warnings` and
`cargo check --locked --target x86_64-pc-windows-gnu --all-targets -p rizz-engine`
passed. Initial `53078985` Windows batch exited 127 before checks: the
standalone branch predates the script. `bash scripts/check-windows-targets.sh all`
passed all four checks on private preview + tip merge `c7a24b7a`, tree
`aaac164f82b01646eafc231fd3405a7c1fdea7c1`. [Windows adoption requested](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7789868078).
Audit SHA-256 `48b6c52417c10c22419553165aeb621b4fda759e4a26c0ac98f4d15cc6b3e20a`.

### T-300 · coherent installation and rolling ticket · 2026-12-17

Independent review found that a reader could combine a prepared generation
with the previous block's rolling ticket. Worker replay can fill observation
mailboxes before installation, even if the installation block has no output.
`92592f3a` covers both fields with one single-writer sequence. Overlapping
reads fail closed in one attempt. `a7a4c77a5c906693c34f220c101fcb2bd2db242d`
adds zero-frame replay, deferred seek and retained-fault/recovery regressions.
Reviewed again, pushed and verified on `task/T-300-plan-receipt`.

`cargo fmt --check -p rizz-engine` passed. The five integration suites above
plus `--lib` passed 191 tests; three profiling tests ignored. The same strict
Clippy and GNU engine checks passed. `bash scripts/check-windows-targets.sh all`
passed all four stages on private merge `7904558047d8f87f36f0765d935bbb72f535f594`
with preview `5cb2f0dc`. Audit SHA-256
`57013105fbc754ccd582a582ab462500e158367046be939cb53a84e5d55d154c`.
[Native adoption requested](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7790266635).

### T-298 · Forge minor keys · 2026-12-17

Published `task/T-298-rizz-vm` at `b461ef6804037c1ee82acb4eb7213fa32b203b55`.
Forge `key:` now uses the shared audition tonic for musical keys; explicit
octaves and exact sample keys retain their own semantics. Independent review
and `nl1-tonic-b461ef6804` passed. Commands at the task pin:

- `cargo fmt --check -p rizz-vm`
- `cargo test --locked -p rizz-vm -- --test-threads=1` (25 passed)
- `cargo test --locked -p rizz-vm --features engine -- --test-threads=1` (26 passed)
- `cargo clippy --locked -p rizz-vm --all-targets --all-features -- -D warnings`
- `cargo check --locked --target x86_64-pc-windows-gnu -p rizz-vm --all-targets --all-features`

On a disposable export, `cargo test --locked -p rizz-vm --test rune_keys
-- --nocapture --test-threads=1` compared the actual `cycle_key_filter`
and `filtered` functions from Rune `be10ba77` with its original `key_accepts`
oracle. With other filters empty, all 128 presets span every pitch class.
The parent `2f9285eb` matched 13/25 menu states; each minor key lost all
128 presets. The new matcher passed all 25 in original order. This isolated
adapter test does not exercise native UI events. [Windows handoff](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7790409472).
Audit SHA-256 `912daaebef9bfc72d81b1d02bbb9e39208858f199a3eb35fd26185df12158e94`.

### Private integration check · 2026-12-17

Merged T-269 `fd3ec986`, T-300 `a7a4c77a` and T-298 `b461ef68` in order,
at `bc8dfd5a`, `5469d711` and `f7ec835c0056a3b2ed370dd21ae98cd1e04e2de9`.
`bash scripts/check-windows-targets.sh all` passed three GNU all-targets
checks and the MSVC subset on Linux, tree `7c2c7706a2dc1366fbd6ea212647bc95b424049c`.
Reproduced each merge tree, verified five live refs, all three protected
test blobs, six changed code/test paths, and exclusion of the private Forge
trials. Log SHA-256 `c3e51b042b8ed2a11a411516230e27e2b9305a0226d3dd098f3cebb183803d7d`;
audit `5adaeaebd06133e89e1a5c65a10c5c966ef44ac9fc0d172fc4376270bbe68eae`.
The published preview is `5cb2f0dc` (58/64 NL1).

### K4 · isolated stereo expression exercise · 2026-12-17

Published test-only [playback regression](https://github.com/mojomast/rizzdaw/blob/23f31895/crates/rizz-engine/tests/k4/legato/playback.rs)
at `23f3189529398a49598de4d5b7f91ec70496c25f` on `task/T-295-nl-k4`.
With one 48 kHz legato voice, the test checks retarget without retrigger,
slide and bend timing, and pressure against a neutral control. Both channels
place ten periods within two frames of 9,796 for MIDI 31 and 10,083 for
MIDI 30.5. Pressure more than quadruples energy over frames 34,000–37,999.
All 73,000 stereo frames match bitwise at partitions 1, 64, 480 and 4,096
under the allocation guard. The release check establishes continued sound,
not the time of eventual silence.

`Hooks` substitutes the oscillator increment after the native glide and
applies a track-wide pressure offset through the matrix smoother. Production
v2 admission, per-voice expression and the native glide override remain open.
`cargo test --locked -p rizz-engine --test k4_catalog -- --test-threads=1`
passed 11/11. `cargo fmt --check -p rizz-engine`, `cargo clippy --locked
-p rizz-engine --test k4_catalog -- -D warnings` and `cargo check --locked
--target x86_64-pc-windows-gnu -p rizz-engine --test k4_catalog` passed.
Log SHA-256 `7e866570ba3b1e1c79ab8f08e5cb9460a15eb3e7f94379a2be582aec26768582`;
audit `f8ebdb957a27ce67bf2d623bd5b7817d82391d7bd5e9a765a50fd1dd4e082e0e`.

### Windows raw receipts · 2026-12-17

Verified the [Windows transfer](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7790641968),
22,690 bytes, SHA-256 `3aa08d5896d01ded5efb705ef16be3adb5dafbda1be5efa3a838d6ad936616c1`.
The initial archive allowlist rejected the included `build.stdout` files and
manifest. Admitted those three exact names and checked all 25 manifest digests
and the staged files before auditing the logs.

Both Q3 captures pin `9e5556386e9b0abaf60b6777b48d7a298217d2f1`. Counts
are process handles at cycles 50 and 150. The first input/normal run failed
with `unexpected stream fault` before the first count. Its log SHA-256 is
`498d6ca68d24fccd358339548476235b2ac2010e7ad22c1e8ed5ca73c1486343`.

| Direction / mode | First | Isolated repeat | Repeat priority |
|---|---:|---:|---:|
| Input / normal | failed | 221→221 | 13 |
| Input / fallback | 222→223 | 219→219 | 15 |
| Input / denied | 219→220 | 219→219 | 0 |
| Output / normal | 224→224 | 224→224 | 13 |
| Output / fallback | 221→221 | 219→219 | 15 |
| Output / denied | 221→222 | 219→219 | 0 |

All 11 successful logs report 1,200 callbacks and 155 MMCSS attempts per
case, with zero fallback calls in normal mode and 155 otherwise. The retry
did not reproduce the first fault. Audit SHA-256s: first
`a4d3243cf660d808830ed23980ccd6eaf5e434524167486d120dbc412139d954`, repeat
`92fc0f4a4fdb605464b668ccd17b7a7b3dfe644a5437ab4dcdf92aca6445129c`.

Q2 includes the earlier 249→246 immediate-stop failure and two flat reruns
(248→248 and 252→252). The old rejected-format case failed in all three.
None have the four isolated child markers or the revised worker rejection.
[Requested the original revised log](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7790745349).
