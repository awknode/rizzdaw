# Workspace integration · Linux · 2026-12-12

`preview/workspace` starts from `95c3420`. [Design references](../workspace-design.md)
and [walkthrough](../workspace.md). T-106–T-116 were integrated in a separate
worktree. The final click action supersedes T-108's initial double-click
gesture. No frozen contract or dependency changes.

## What was exercised

- Native null-audio sessions under Xvfb at 1440×900 and 1280×720 using
  Afterglow Live, with real pointer clicks into the piano roll and sampler.
  The initial short layout covered the selected row. The final drawer reveals
  the selected row on shrink; the 720p capture showed the selected fourth
  row, notes and velocity lane together. Float exposed the mixer again.
- `apps/rizzdaw/tests/workspace.rs` exercises pointer dispatch, closing and
  reopening, a floating Mix Map, click versus drag and Shift, grip clicks,
  and two clips sharing one WAV but opening different panes. The sampler
  test waits for the actual worker result with a deadline. Follow tests
  check draft recovery, stale bindings, unsupported recipes, verified paths
  and native source trim. Switching away from an edited MIDI clip to view
  another and back restores the unapplied edits.
- T-114: Studio snapshots a drum recipe when printing, forwards it through
  `Session::import_beat` and stores `org.rizzdaw.rack` on the clip. The CLI
  can attach an explicit recipe with `audio.rack`. Radio Walk checks all four
  bars through inspect, native editing, and unchanged PCM after draft edits.
  T-116: native-frame ranges follow each decode request, including rapidly
  queued ranges on one file. The sampler retains its source size limits.

## Verification

Pinned Rust, debug info and incremental compilation disabled, two build jobs,
offline Cargo, Vulkan. The standalone journey manifest used a local copy of
the root lock resolved offline. Commands run from this worktree:

| Command | Result |
|---|---|
| `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` | Passed. |
| `xvfb-run -a bash scripts/check-linux.sh` | Exit 1. Seven reference image failures. 806 passed excluding two nested child test summaries. Formatting, strict Clippy, 75 persistence checks, dependency policy and clean-room scan passed. |
| `cargo test --locked -p rizzdaw --lib --test workspace --no-fail-fast` | After final editor changes, 121 library tests and four pointer journeys passed; four ignored. |
| `cargo fmt --all -- --check` and `cargo clippy --locked --workspace --all-targets -- -D warnings` | Passed after final changes. |
| `cargo test --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture` | 16 passed. |
| `cargo clippy --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --locked --all-targets -- -D warnings` and `cargo fmt --manifest-path tests/journeys/Cargo.toml --check` | Passed. |
| `python3 scripts/check-link.py` | Passed, including per-clip provenance, −2.52 dBFS and 600-frame lag. |
| `python3 scripts/check-mcp.py`, `check-create.py`, `check-pulse.py`, `check-mix-map.py`, `check-live-midi.py`, `check-afterglow.py` in `scripts/` | All passed. |
| `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` | Exit 127: Windows PowerShell unavailable. |

The failing comparisons are both demo and gallery sizes, empty main window,
devices dock and palette/shortcuts. Same names as Link; reference images and
thresholds were not changed. Review on native Windows before merging. Also
pending: physical audio and MIDI, device loss, [WASAPI ownership](T-102.md),
native pickers, high-DPI input, screen readers, packaging and performance.
See [handoff](../HANDOFF.md). I did not access forbidden sources (§0.2).
