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
six design cards require independent review and accepted interfaces before
their dependents can start. Windows-only outcomes remain open until verified.
