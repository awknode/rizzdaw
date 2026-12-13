# T-162 · Section 7 review and Linux verification

Reviewed the RT, application and file-integrity findings in [T-32](T-32.md)
and its [RT follow-up](T-32-rt-followup.md) against this worktree. The earlier
[Windows](windows-integration.md), [Clip View](windows-clip-view-integration.md)
and [Signal](windows-signal-integration.md) runs cover older revisions.

## Findings

- `6c96968` already defers Seek/Play under retire pressure and lets Stop
  reach the audible graph. A loop override could still survive the next
  install if both arrived before the callback or during retirement pressure.
  `fb1d2bd` stamps the bounded command queue with successful submissions;
  only an installed successor expires an override. The new test checks both
  submission orders, with and without pressure. No new callback ownership,
  allocations, locks, I/O or unbounded drains.
- `055766d` already routes destructive edits through CLAP capture and retry,
  retaining dirty revisions until acknowledged. `7ea0eb3` adds a null-driver
  regression with 1,025 bypassed updates, immediate Remove, another update
  during retirement, Undo, save and reopen. Checks actual fixture gain.
- T-42 `19c98a5`, `2446ac0`, `2c41bdd` and `62dd7b9` already combine engine
  and backend fault indications, release stale owners, prepare a fresh graph,
  bound retries and defer transport while a checkout remains busy. No reset
  change needed. The fake-device tests inject faults separately from normal
  allocation checks; catching a panic does not make unwinding RT-safe.
- `1297b46` resolves project and audio links, including the parent of a new
  save, before rebasing paths. Strips ordinary Windows verbatim disk and UNC
  prefixes from canonical results. The worker rechecks destination and
  generation. Tests cover `..`, Collect, opening/saving via Unix symlinks,
  JSON alias rejection and external modification. Path normalization is not
  hard-link identity or protection against concurrent filesystem races.
- `cf0cd8a` reserves CPU meter space, wraps the input selector in narrow
  panels, shows 12/24 dB/oct while preserving persisted choice keys, promotes
  trailing clip numbers on truncation and keeps generated paths behind
  hover/Copy path. Normal save notices use the basename.

## Focused checks

Linux, offline dependencies, one build job. Each line below is the command
run from this worktree, with this exact prefix:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/f162target CARGO_BUILD_JOBS=1 cargo
```

| Cargo arguments | Observed result |
| --- | --- |
| `test --locked -p rizzdaw --lib audio::tests` | 1 passed, 3 fixture tests ignored initially |
| `test --locked -p rizz-engine --test plan_queue --test transport` | 8 + 10 passed |
| `build --locked -p rizz-test-plugin -p rizzdaw-cli` | passed |
| `test --locked -p rizzdaw --lib audio::tests -- --include-ignored` | 4 passed, including injected backend and engine faults |
| `test --locked -p rizzdaw --test plugin_state -- --ignored` | 7 passed; invalid-blob messages from rejected state test |
| `test --locked -p rizzdaw --test recovery_safety` | 12 passed |
| `test --locked -p rizz-persist --lib paths::tests` | 2 passed, including Windows string conversion on Linux |
| `test --locked -p rizz-ui --lib discrete_format_uses_choice_names` | 1 passed |
| `test --locked -p rizzdaw --lib recording_controls_clear_the_take_footer` | first invocation timed out waiting for Cargo's build directory lock; retry 1 passed |
| `fmt --check -p rizz-engine -p rizzdaw -p rizz-persist -p rizz-ui` | initial formatting differences, then passed after `fmt -p rizz-engine -p rizzdaw -p rizz-persist -p rizz-ui` |

Cargo warned about existing unused workspace dependencies. The focused
checks do not include workspace Clippy, the Windows gate or GPU tests.

## Follow-ups in the integrated preview

`05f79de` explicitly chooses horizontal or vertical input layout. The original
wrapping layout pushed the headphone warning below the short drawer. The
combined preview's `wide_drawer_paints_settings_and_history_above_footer`
then passed. `b647348` reuses complete clip titles across zoom steps; the
previous width-dependent layout took 120.55 ms p95 in a lower-contention
debug run vs 51.76 ms for the T-158 fixture. Reuse brought it to 57.41 ms,
but the 2560×1440 demo comparison failed by 220 pixels. Inspection showed
two `Drums 12` labels shortened even though the complete titles fit. At
the one-point rounding boundary `a558e95` delegates to egui's actual wrap
decision. No test threshold or reference was changed to fix this.

From `preview/foundation` at `36353f2`:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/foundation RUST_TEST_THREADS=1 xvfb-run -a cargo test --locked -p rizz-ui --test shell snapshot_demo_main_window_2560x1440
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/foundation cargo test --locked -p rizz-ui --test arrange_perf -- --nocapture
```

Both passed. Final 120-frame debug sweep p50/95/99/max: 27.03 / 60.84 /
90.91 / 102.63 ms. The assertion is p95 <100 ms. This is not release-mode
performance evidence. This task branch alone lacks the integrated Linux
references; the targeted snapshot used the preview's reference and target.

## Export collision fixture

The 16 tests ignored by default were run separately with the built plugin,
CLI, Xvfb and `xwininfo`. In the combined preview 15 passed; the export
dialog collision test timed out. A focused retry also failed. Temporary
tracing showed a successful first export but no change from `EXPORTED`
on the second click. The button's top edge moved from y=669 to 676 as
the summary re-centered. kittest queues the pointer coordinates at click
time and delivers the events across frames. `ed57e33` requires two matching
button rectangles before clicking, inside the original 15 s deadline. The
exact collision text, PCM24 format, frame count, byte-equality, dirty-state
and cleanup assertions remain in force. Tracing was removed.

From the preview with `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/foundation CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1`:

```sh
xvfb-run -a cargo test --locked --workspace --no-fail-fast -- --ignored
xvfb-run -a cargo test --locked -p rizzdaw --test export -- --ignored --nocapture
xvfb-run -a cargo test --locked -p rizzdaw --test export dialog_exports -- --ignored --nocapture
```

The third command reproduced the failure with tracing and passed after
the test correction. Repeating the first command at `7e2a342` passed all
16 opt-in tests, including all three export tests. On Windows, repeat the export with the same output
name, check the warning and compare the original file hash.

## Native Windows handoff (not run here)

1. Build `cargo build --locked -p rizz-test-plugin -p rizzdaw-cli`, run the
   focused Cargo tests above with MSVC and run the owner gate
   `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`.
   Test actual playback, Stop/Seek around tempo changes, bypass/Remove/Undo,
   wet output after reopen, device loss and reconnect. No physical audio,
   third-party plugin, full gate, release or performance claim here.
2. Open a project through a junction and a file symlink, import through a
   directory alias, Save As/Collect on disk and a writable UNC share, reopen
   from the physical path, export JSON and check forward-slash relative links
   and no `\\?\` prefix. Check that a changed original is refused through
   the alias and a dangling link is not replaced. Unix-only symlink tests do
   not cover NTFS. Test ordinary drive/UNC paths, not device namespaces.
3. Inspect at 1024 px, 1280×720 and 2560×1440 at 100/150% scale. Check
   tempo/CPU/scope separation, narrow Record panel with long input names,
   filter slope, adjacent numbered clips and print/save notices. Review
   potential shell GPU diffs: `t15_empty_main_1280x720`,
   `t15_empty_main_2560x1440`, `t15_demo_main_1280x720`,
   `t15_demo_main_2560x1440`, `t15_palette_1280x720`,
   `t15_shortcuts_1280x720`, `t15_unsaved_dialog_1280x720`,
   `t21_devices_dock_1280x720`. These are affected candidates, not measured
   diffs. No snapshots captured or references changed.

No dependency or core contract changes. I did not access forbidden sources (§0.2).

## Isolated integration run at `c7842a0`

In the `rd-env` environment, with `CARGO_TARGET_DIR=$PWD/target`, three
build jobs, `RUST_TEST_THREADS=1` and the standalone Inspire journeys lock:

```sh
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
xvfb-run -a bash scripts/check-linux.sh
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked -- --nocapture
cargo build --locked --release -p rizzdaw-cli
cli="$CARGO_TARGET_DIR/release/rizzdaw-cli"
for p in link mcp create pulse mix-map live-midi afterglow sound; do python3 -B scripts/check-$p.py --cli "$cli"; done
python3 -B examples/factory/generate.py "$cli" --check --render
python3 /tmp/opencode/foundation-showcase.py "$cli"
```

Gate exit 1: all nine shell comparisons and three spike snapshots failed
against Windows images. This branch exposes the changed CPU and label
layout without the preview's integrated Linux references. Formatting,
strict Clippy, other tests, persistence faults, dependency policy,
cleanroom, builds, 16 journeys, eight probes and factory byte/render
checks passed. The local driver equivalent to T-163's `tools/check-renders.py`
verified all six 48 kHz PCM24 showcase hashes (512/4096), unchanged levels
and zero clipping.
