# Windows 11 platform verification matrix

Verification checkout: `C:\Users\kyle\projects\rizzdaw-wt\rune-platform`,
branch `task/rune-platform`. Runtime verification covered the Studio source at
`e4c5577` and the release/packaging scripts at `0658f85`; commit `555557e` is
a test-only Windows path canonicalization fix. Evidence images are under
`docs/rune/screenshots/windows/`; original transient captures and logs were in
`C:\tmp\rune-platform-*`.

## Test machine

- Windows 11 Home, version 10.0.26300, build 26300.
- `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)`.
- NVIDIA GeForce RTX 4070 Laptop GPU, driver 32.0.16.1714.
- Intel UHD Graphics, driver 32.0.101.7088. The primary internal display is
  driven by the Intel adapter.
- Mixed-DPI layout used for window tests: 125% primary, 100% secondary.
- Audio devices present included Realtek High Definition Audio(SST), NVIDIA
  High Definition Audio, and Nahimic virtual devices.

## Matrix

| # | Area | Status | Evidence and notes |
| --- | --- | --- | --- |
| 1 | GPU adapter selection | **Verified (runtime + code)** | Repeated native and headless runs logged `GPU "Intel(R) UHD Graphics" (wgpu; Dx12, IntegratedGpu, 0000:00:02.0): the GPU driving the primary display` and surface creation on the same adapter. This is intentional Rune/wgpu behavior on this hybrid machine, not an accidental RTX 4070 selection failure. `RUNE_GPU_LOG=1` exists. `WGPU_ADAPTER_NAME`, `WGPU_POWER_PREF`, and `.gpu_power_preference(...)` are available overrides, but an overridden RTX run was not part of this matrix. |
| 2 | Window creation, resizing, maximize, mixed-DPI movement | **Mostly verified** | Studio created a visible native `Window Class` window titled `RizzDAW  /  Rune`. Programmatic resize and maximize captures were coherent. Moving the same window between the 125% primary and 100% secondary displays produced the expected physical size change and crisp rendering at both scales; see `screenshots/windows/dpi-100.png` and `screenshots/windows/dpi-125.png`. Caveats: minimum-size enforcement during a real user resize and a true mouse drag between monitors were not exercised; programmatic `SetWindowPos` may not hit every WM path. |
| 3 | Keyboard, text input, IME | **Verified with one fixed bug and one remaining platform limitation** | Physical Ctrl+K opened the command palette (`keyboard-command-palette.png`), scripted Ctrl+2 switched to Mixer, Unicode text entry worked, and a Japanese IME preedit/commit sequence completed. Verification exposed a real shortcut bug: focused elements consume Space before `AppSpec::on_key`, so transport Space did not run. Commit `e4c5577` moved Space/Shift+Space transport handling to `on_key_capture` while declining capture when text is focused or a modal/palette is open. After the fix, physical Space started and stopped playback (`wasapi-playing.png`); typing `a b` in the command search still inserted the space (`keyboard-text-space.png`). Japanese input repeatedly logged `ICU4X data error: No segmentation model for complex script: Chinese/Japanese`; the app did not crash, but complex-script caret/grapheme behavior remains a documented limitation. |
| 4 | Clipboard copy/cut/paste | **Verified (runtime)** | In a real native window, typing `mix`, selecting it, cutting/copying it, and pasting it completed. Windows clipboard inspection outside the process after cut/copy returned exactly `mix`. The final visible command-search text was `mix✓仮名` (`keyboard-clipboard-ime.png`), which confirms paste restored `mix` before the later Unicode and IME input. Clipboard reads/writes are asynchronous in Rune; an earlier headless tree that showed only `✓` was therefore not treated as a paste failure. |
| 5 | Native file dialogs | **Dialog creation verified; accept/cancel flows partial** | The `native-file-dialog` Rune feature is enabled in commit `fd84c19`. Native `#32770` dialogs were observed for Open project (`native-open-dialog.png`), Save as a new sibling (`native-save-dialog.png`), and Import audio at playhead (`native-import-dialog.png`). Dialog cancellation, overwriting, filter combinations, and completing an actual open/save/import through the native dialog remain untested. |
| 6 | OS file drag/drop | **Synthetic runtime verified; real Explorer drag untested** | A real-native-window `--window-script` `drop_files` event completed and visibly imported `rune-platform-drop-sample.wav` into the arrangement (`os-drop-import.png`). Studio handles one dropped `.rizz`/`.json` as a project-open request and other single files as media imports at `experimental/rune/src/bin/studio.rs:473`. Rune's Win32 backend uses a custom OLE `IDropTarget` with `RegisterDragDrop`/`CF_HDROP`. A genuine drag from Explorer was not exercised, so shell integration edge cases remain open. |
| 7 | Graceful shutdown during playback | **Verified (release runtime)** | The release build was started with `RIZZ_AUDIO=1`, Space started real playback, the UI showed Pause, advancing position, live meters, and `DEVICE` (`wasapi-playing.png`). Posting `WM_CLOSE` while playback was active terminated the process within five seconds with exit code 0; stderr contained no shutdown error. Dirty-project prompt/cancel/save choices and shutdown during offline export remain untested. |
| 8 | Real WASAPI audio and device-loss path | **Playback verified; device loss untested** | `RIZZ_AUDIO=1` selected the real cpal/WASAPI path. Both debug and release runs showed `DEVICE` rather than `NULL AUDIO`; release playback showed advancing transport position and approximately -22 dB master metering in `wasapi-playing.png`. No audible output was independently measured. Device removal/default-device change was not physically exercised. The `rizz-audio-io` Running/Lost/Null state machine, automatic reconnect, and null-driver continuity are code-verified only for this matrix. |

## Additional observations

- Debug builds emit first-frame/setup performance warnings around 1.6-1.7 s.
  These are debug diagnostics and were not treated as release regressions.
- Opening the command palette can emit an unkeyed-sibling identity warning for
  children below `studio/#1`; dynamic siblings should eventually receive stable
  `.key(...)` values. This is a diagnostics/UI hygiene issue, not an observed
  functional failure.
- The workspace-version mismatch is historical, not a local edit: this branch
  still has workspace package version `0.8.3`, while main has `0.9.0` from
  integrator commit `1f7fd35` (`Adopt version 0.9.0 across the workspace`).
  No merge or integrator-owned root-file change was made for this task.
- Narrator, high-contrast mode, actual user resizing/dragging, dialog answer
  completion, device unplug/default-device change, and audible-output analysis
  remain appropriate follow-up validation items.

## Verification commands run

From `C:\Users\kyle\projects\rizzdaw-wt\rune-platform` on 2026-12-14:

```bash
cargo fmt --manifest-path experimental/rune/Cargo.toml -- --check
cargo clippy --locked --manifest-path experimental/rune/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --locked --manifest-path experimental/rune/Cargo.toml --workspace
```

All three exited 0. The final test run passed 159 tests, failed 0, and left 3
ignored. Before that final run, the Windows-only freeze-cache test failed
because one side of a path comparison had a `\\?\` canonical prefix; commit
`555557e` canonicalizes both sides in the test, and the focused test plus full
suite then passed.

Build and launcher checks run:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File experimental/rune/tools/studio.ps1 -BuildOnly -Release
powershell -NoProfile -ExecutionPolicy Bypass -File experimental/rune/tools/studio.ps1 -Release
```

The build-only check exited 0. The launch check rebuilt incrementally, opened
the release Studio window from a disposable Night Market session, and exited 0
after the window was closed. The root `scripts/check.ps1` gate was not run;
this matrix reports only the exact commands above.

## Portable preview verification

`experimental/rune/tools/studio.ps1` now accepts `-Release`.
`experimental/rune/tools/package-preview.ps1` builds or reuses the release
binary, stages `studio.exe`, a writable Night Market demo and its WAV siblings,
a `Rune Studio Preview.cmd` launcher, README, and build metadata, then writes a
zip unless `-NoZip` is passed.

A package generated with

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File experimental/rune/tools/package-preview.ps1 -SkipBuild -Output C:/tmp/rune-preview-package
```

was copied unchanged to `C:\tmp\preview-test`. Launching
`C:\tmp\preview-test\Rune Studio Preview.cmd` started
`C:\tmp\preview-test\studio.exe`, opened the bundled Night Market project with
the hardware audio path (`DEVICE`), and rendered correctly
(`portable-preview.png`). The window then closed cleanly. The produced folder
was about 35 MiB compressed as `C:\tmp\rune-preview-package.zip`.
