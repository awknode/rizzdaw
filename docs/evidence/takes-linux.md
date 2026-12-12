# Timeline Takes — Linux preview verification

**Task:** T-145–151 and desktop integration. **Status:** Linux implementation
complete, native Windows acceptance pending. `preview/takes` replays Studio
Flow and Timeline Takes on Windows-verified Clip View `231d716`. The workspace
manifest, lockfile, reference images, vendored CPAL and core contracts match
that baseline. The three WASAPI diagnostic examples now report Windows as a
requirement on other systems, where `cpal::HostId::Wasapi` is unavailable.

## What changed

- [Drums](../pulse.md): responsive pad controls and four beat groups with
  velocity numbers and gauges, selection outline, play rail, row rotation and
  repeat-half edits. Geometry and menu checks: [T-145](T-145.md), [T-151](T-151.md).
- [Timeline recording](../studio.md#record-a-take): capture the clicked
  time and stable track ID, including from empty lanes. Opening a destination
  does not open the microphone or add a track. A new take is the default;
  an explicit overdub adds a clip on the chosen track. Both are single undo
  operations. **Open layer…** reaches a covered clip. See [T-146](T-146.md),
  [T-147](T-147.md), [T-148](T-148.md) and [T-150](T-150.md).
- `apps/rizzdaw/src/capture/progress.rs` reads frame counts and existing meter
  atomics from the UI thread. The live trace is a bounded estimate, not the
  decoded waveform. See [T-149](T-149.md). No new callback work. The completed
  WAV is imported via the existing session guard and transactional media path.
  Only a full pass is auto-imported from a multi-pass run. Session review can
  recover shorter recordings separately.

Design references: [non-color cues](https://www.w3.org/WAI/WCAG22/Understanding/use-of-color.html),
[target sizes](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html),
[keyboard grid navigation](https://www.w3.org/WAI/ARIA/apg/patterns/grid/) and
[Microsoft capture buffers](https://learn.microsoft.com/en-us/windows/win32/coreaudio/capturing-a-stream).

## Running the app

Native Linux, Vulkan/Xvfb, disposable profiles. Checked four rows and the
velocity strip at 1280×720, including expanding the drawer, plus 1440×900
docked and floating. Built a beat from Empty, softened snare step 8 to 48
and printed a one-bar tagged clip. The updated guides use native screenshots.

CPAL through the ALSA Pulse plugin, isolated PulseAudio sinks, Afterglow
fed into the input monitor at 48 kHz; no physical microphone. Rechecked
recording after rebasing on `231d716`:

1. Alt+4, 120 BPM, two passes of two bars, one bar of visual count-in.
   The timeline showed a temporary new lane. Both mono float WAVs contained
   192,000 finite samples each, with nonzero peaks (0.795 and 0.953). The
   second appeared at bar 1 as **Take 1**, with the first available for review.
2. Right-click Carbon break at bar 3 → Overdub here → Record → Space.
   The [live trace](../screenshots/timeline-overdub.png) grew over the source.
   **Overdub 1** appeared at bar 3 on the same track; the project stayed at four
   tracks. The WAV contained 211,968 finite samples, peak 0.538. Checked access
   to covered clips in the menu and selection routing in the harness.
3. **Unresolved:** audible count-in with continuing click on virtual output
   stopped before capture (ALSA I/O error on the earlier build, buffer
   underrun/overrun after rebase). No false take appeared. Use 0% click volume
   for a visual count. Play along is approximate; no clock synchronization claim.

## Checks

Linux environment: pinned Rust, dev debug info and incremental compilation
disabled. GUI checks under `xvfb-run -a`. The standalone journeys lockfile is
local; refreshed with `cargo metadata --manifest-path tests/journeys/Cargo.toml
--offline --format-version 1 --filter-platform x86_64-unknown-linux-gnu` after
the upstream CPAL feature change.

- `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` passed.
- `bash scripts/check-linux.sh` under Xvfb: formatting, strict workspace Clippy,
  persistence fault tests and dependency policy passed. The workspace test run
  failed only in `rizz-ui --test shell`: seven GPU snapshots differed from
  the Windows references (demo and gallery at both sizes, devices dock, empty
  main window, palette/shortcuts). Review on Windows, including the intentional
  Flow shortcut sheet redesign. No thresholds or baselines changed here.
  `pwsh -NoProfile -File scripts/cleanroom-check.ps1` passed (917 files).
- `cargo test --locked -p rizz-ui -p rizzdaw --lib --test workspace --no-fail-fast`
  passed: 114 UI, 163 desktop, nine workspace; four ignored.
- `cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --locked -- --nocapture` passed all 16.
- `python3 scripts/check-NAME.py` passed for `link`, `mcp`, `create`, `pulse`,
  `mix-map`, `live-midi` and `afterglow`.
- `python3 website/build.py` and `python3 /tmp/opencode/clip-web-qa.py` passed:
  71 files on local HTTP; Chromium covered ten tutorials, 33 illustrations,
  four demos, listening cues, navigation, image viewer and responsive widths.
  `python3 /tmp/opencode/clip-web-qa.py --publish` also passed against
  `http://daw.rizz.click/rizzdaw/` with the same 71 files and browser checks.
- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
  unavailable (Linux, exit 127). Native Windows integration remains required.

**Next:** Run the Windows gate and [acceptance session](../studio-acceptance.md),
including physical input, click, monitoring, wired alignment, high-DPI and
screen-reader checks. No dependency or contract requests. **Clean room:**
I did not access forbidden sources (§0.2).
