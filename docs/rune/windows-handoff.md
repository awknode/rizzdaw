# Native validation queue

Use `powershell -NoProfile -ExecutionPolicy Bypass -File experimental/rune/tools/studio.ps1 -Audio`
from the Rune checkout to stage a fresh Night Market copy with its audio.
Follow the [integrated Studio route](studio-parity.md), including the native
New / Open / Save as dialogs and reopening the saved sibling. On Windows
Ctrl+S should route through Save as. Record failures with the session path,
build SHA and current driver. Validate the automatic recovery offer after
leaving a modified project idle for more than two minutes, then closing and
reopening the original. Recovery must not replace that original.

In **Tools ›** test Setup first, before editing or enabling inserts. Check the
negotiated output/rate, input selection, count-in and mono/stereo capture with
headphones. Interrupt a take and confirm that the saved file is recoverable.
Try device loss, retry and silent fallback with unsaved edits. Use a trusted
test-effect folder in Plugins. Check child discovery, explicit activation,
parameter edit, immediate remove → undo, state after reopen and WAV export.
Verify that a fresh open keeps inserts offline until consent. Record CLAP and
VST3 results separately. See [all ten tools](studio-parity.md#tools-bank).

For R3, also try a trusted MIDI instrument on a pattern track. Open and close
its native editor twice, edit a parameter there, then export and compare the
reopened state. Test punch and two-pass comp alignment with a real input. In
Automation compare Touch, Latch and Write during playback; confirm outside
points survive, then undo the pass once. Verify Tab with timeline focus,
Ctrl+E on both pattern types, F12 telemetry and import/export of a local MIDI
file. In Agent Link try status-only before authorizing playback separately;
confirm disconnect and that no proposal can edit the document.

Use an isolated checkout and MSVC target directory on the RTX 4070 laptop.
Record Windows build, toolchain, GPU driver and adapter, power mode, DPI,
refresh and audio configuration. Check the [measurement protocol](performance.md).
Test focus, IME, high contrast, Narrator, per-monitor DPI, resize and device
loss. Verify editor parenting, removal while playing and close/reopen on the
UI thread with original fixtures before trusted commercial tests. Keep this
checkout outside the production release and packaging jobs.

Run the [studio and gallery](README.md) on a disposable Night Market copy.
Compare bar 5 across Lanterns, Night bus and Glass canopy using arrows; revisit
the first track across empty returns. Check fine gain, cancel mixer drag with
Escape, switch device presets and return to the edited sound. Verify foreground
and background window behavior at rest, while playing and after device removal.
Run [paired startup and idle sampling](windows-bench.md) and use the
[deterministic stress projects](stress.md) for navigation. The paired harness
is Linux unit-tested only; validate window ownership and sample export on
Windows before using its numbers.

### 10,000-clip navigation

Generate the fixtures with the PowerShell instructions in [stress](stress.md).
For the historical pan comparison use separate targets for `4e7bc8d` and
`09035d3`. For subsequent pairs use matching UI layouts: the new overview
intentionally changes zoomed screenshots. Build both with `cargo build --release --locked --bin studio
--manifest-path experimental/rune/Cargo.toml`. Keep `$before` and `$after`
as absolute paths to the corresponding trusted executables. In the newer tree:

```powershell
$song = Join-Path $out 'stress-128-10000.rizz.json'
py -3 -B experimental/rune/tools/navigation_bench.py $before $after $song (Join-Path $out 'settled')
py -3 -B experimental/rune/tools/navigation_bench.py $before $after $song (Join-Path $out 'submission') --submit
```

Use Python 3.11 or newer. Keep logs on failure, including the first differing
frame. Verify row 119, bar 29 and the 2× viewport. Record adapter, DPI and
driver separately. See [performance](performance.md) for the Linux trace and
the distinction between input timings and a settled screenshot. Native display
cadence and latency still require a windowed test.

## Release launcher and portable preview

For a release-mode disposable Studio session use:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File experimental/rune/tools/studio.ps1 -Audio -Release
```

Add `-BuildOnly` when only the release binary is needed. The script still
stages the chosen example project and sibling WAV files in a fresh temporary
folder before launching, so the source examples stay unchanged.

To build and stage a portable preview folder plus zip, run:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File experimental/rune/tools/package-preview.ps1
```

Useful options are `-Output <folder>`, `-SkipBuild`, and `-NoZip`. The output
contains `studio.exe`, `Rune Studio Preview.cmd`, a writable bundled Night
Market demo, README and build metadata. Copy the folder elsewhere and launch
the `.cmd` file to verify portability. The launcher enables hardware audio by
default; `set RIZZ_AUDIO=0` before launching selects the silent null driver.
See [windows-platform-matrix.md](windows-platform-matrix.md) for the Windows
11 verification matrix, evidence captures, fixed issues, and remaining manual
validation gaps.
