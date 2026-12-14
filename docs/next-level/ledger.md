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
its draft, review, checks and integration record. Q4/Q8, Q6, T1, T3 and U9
require separate owner decisions on PR #2. Q4 is draft only. U9 remains
parked; the Windows agent owns Rune.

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
and `CARGO_TARGET_DIR=/dev/shm/nl-T-N`. Task IDs started at the plan's
unassigned lower bound. Only its two numbering instructions mentioned T-210.
Builders are one per task: F = DeepSeek Flash high; A = GPT-6.3 Astra;
I = Linux integrator. Reviews are fresh instances. No initial escalations.
Builder checkouts omit bulky media and website assets not used by the card;
full integration checks use the complete preview checkout. Cargo checks are
scheduled separately, at most four jobs across the host.

| Card | Task | Builder | Review | State | Scope / evidence |
|---|---|---|---|---|---|
| Q1 | T-210 | I | A | active | Standalone gates, fixture, standalone locks |
| Q2 | T-211 | F | A | active | WASAPI cycles; Windows pending |
| Q3 | T-212 | F | A | review | `28743e5`; integrator owns checker pins |
| Q4 | T-213 | A | A | ready | Next Astra slot; policy draft only |
| Q5 | T-214 | F | F | active | Soak reporting; Windows pending |
| Q7 | T-215 | F | F | blocked | `f9bd323` partial. Needs fake capture seam; excludes standalone lock |
| V0 | T-216 | A | A | active | Forge design |
| M0 | T-217 | A | A | active | Modulation design |
| X0 | T-218 | A | A | active | Effects platform |
| A1 | T-219 | A | A | active | Listening design; report both packet and acceptance bands separately |
| G0 | T-220 | A | A | ready | Style-pack design; waiting for Astra slot |
| U0 | T-221 | A | A | ready | UX boundary; waiting for Astra slot |
| K8 | T-222 | F | F | active | Drum generators |
| T5 | T-223 | F | F | active | Time edits |
| D2 | T-224 | I | A | active | Milestone gates and handoff coordination |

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
| B0 | T-225 | A | A | ready | Routing v2 CR and red tests |
| B1 | T-226 | A | A | blocked | B0; exclusive plan.rs/render.rs, sequence V8/M2 hooks |
| B2 | T-227 | F | A | blocked | B1; add new compatibility tests only |
| B3 | T-228 | A | A | blocked | B1 + X0; device key interface |
| B4 | T-229 | A | A | blocked | B3; NL2 plugin keys and Windows verification |
| B5 | T-230 | F | F | blocked | B2 + B3 |
| B6 | T-231 | F | F | blocked | B2 + B3 + U0; coordinate U1 and W1 |
| B7 | T-232 | F | F | blocked | B5 + B6 |
| B8 | T-233 | F | A | blocked | B2 + B3 + B5; J7 |
| W0 | T-234 | A | A | ready | Release-build viewport comparison |
| W1 | T-235 | F | A | blocked | W0; integrator wires shared app paths |
| W2 | T-236 | F | F | blocked | W1 + B6; serialize shared mixer view-model |
| W3 | T-237 | F | F | blocked | W1; NL2 extra panels |

NL1 gates: J1–J3, J7 (except plugins) and J8. For routing v1 retain
byte-identical renders and v1 writes for representable patches. B2's board
lease on `mix/dsp/tests.rs` was removed to enforce the owner's restriction.
Compare `crates/rizz-engine/{tests/routing.rs,tests/routing_time.rs,src/mix/dsp/tests.rs}`
against `745e4ab` before every routing merge. B cards only add tests.
