# Studio Flow · Linux verification · 2026-12-12

Base: Clip View `da45e90` plus the Windows corrections and evidence through
`c7e1712`. Use `preview/flow` as one candidate. See [Windows handoff](../HANDOFF.md).

Design: [Microsoft command bars](https://learn.microsoft.com/en-us/windows/apps/design/controls/command-bar)
and [menus](https://learn.microsoft.com/en-us/windows/apps/design/controls/menus-and-context-menus),
[WAI toolbar grouping](https://www.w3.org/WAI/ARIA/apg/patterns/toolbar/),
[menu dismissal](https://www.w3.org/WAI/ARIA/apg/patterns/menubar/) and
[alternatives to dragging](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html).
Keep loading, audition and committing separate. Menu actions and clicks reuse
the same operations. Drop feedback specifies where the WAV goes. These are
design references, not an accessibility certification.

- [T-136](T-136.md), [T-137](T-137.md), [T-138](T-138.md): drawer, command
  strip, keyboard focus and tool switching.
- [T-139](T-139.md), [T-140](T-140.md), [T-141](T-141.md): arrangement and
  browser context actions, launcher and editor drops.
- [T-142](T-142.md), [T-143](T-143.md), [T-144](T-144.md): drums, notes and
  keyboard help. Migrated the legacy erase journey to Alt+click.

## Checks run

- `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` passed.
- `xvfb-run -a bash scripts/check-linux.sh` on the combined work: all targets
  except `rizz-ui --test shell` passed. Same seven Linux vs Windows GPU
  comparisons as Clip View: demo and gallery at both sizes, devices dock,
  empty window, palette/shortcuts. Exit 1. No snapshot or threshold updates.
  Format, strict Clippy, persistence fault suite, dependency and clean-room
  checks passed.
- Xvfb/Vulkan null audio at 1024×720, 1280×720 and 1440×900. Inspected native
  menus, editor switching, playback feedback and the Files → Sampler drop
  highlight and replacement dialog. Found Escape could close the editor
  along with the step menu. Checked retained popup state before routing keys,
  verified the correction in the running app and added a regression test.
- After that fix: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`
  and `xvfb-run -a cargo test --locked -p rizzdaw -p rizz-ui --lib --test workspace`
  passed (105 UI, 149 desktop, 8 workflow tests; four ignored).
- `xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --locked -- --nocapture` passed.
  Also ran `python3 scripts/check-NAME.py` for link, mcp, create, pulse,
  mix-map, live-midi and afterglow: seven passed.
- `python3 website/build.py` and local Chromium checks passed: 70 files,
  10 tutorials, 32 screenshot placements, four demos and five listening cues.
- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`:
  unavailable on this Linux host (exit 127). Native Windows verification,
  Explorer input, physical audio, hardware MIDI, screen readers and scaled
  displays still require the Windows run.
