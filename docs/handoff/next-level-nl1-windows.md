# NL1 · native verification worksheet (T-224, draft)

The integrated SHA, final task list, [Linux evidence](../evidence/next-level-nl1-linux.md)
and completed acceptance runs must accompany the eventual handoff. This
worksheet collects native checks while the preview is still being built.

## Reproduce the gate

Record the exact preview SHA, MSVC toolchain, OS build, active endpoints,
driver versions, buffer periods, sample rates and display scales. Use the
same SHA for the app, scanner, CLI, test plugin and fixture generator.

```powershell
git rev-parse HEAD
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
cargo test --locked -p rizz-persist --features fault-injection
cargo test --locked --manifest-path benches/perf/Cargo.toml
cargo test --locked --manifest-path tests/journeys/Cargo.toml --features gui
cargo build --release --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
python -B examples/styles/check.py target/release/rizzdaw-cli.exe
python tools/check-cpal.py
```

Stop on any failed command and retain its logs. The standalone regression
suite does not substitute for [NL1 journeys](../next-level/acceptance.md)
J1, J2, J3, J7 (built-ins) and J8. Listen to J1/J2 on real speakers. Measure
Forge CPU at the actual device period; record callback time, overruns and
dropouts. Exercise available MIDI hardware and hosted plugins alongside the
new effects. Include the 60-minute soak report and the two perf fixtures
separately. Identify every intentional reference change before updating a
snapshot.

## Q2 / Q3 · WASAPI stream ownership

Use a non-sensitive test input. These ignored tests open real hardware and
the Recorder writes temporary WAVs. Run the binaries separately, one test
thread per process, so stream work cannot contaminate other handle counts.

```powershell
cargo test --locked -p rizz-audio-io --test wasapi_cycles -- --ignored --nocapture --test-threads=1
cargo test --locked -p rizz-audio-io --test wasapi_cpal_raw -- --ignored --nocapture --test-threads=1
cargo test --locked -p rizzdaw --lib capture::tests::wasapi_recorder_cycles -- --exact --ignored --nocapture --test-threads=1
```

Check that each filter actually runs the expected tests. Retain raw handle
counts at cycles 50 and 150 (absolute difference ≤2), callback evidence,
worker-side Initialize rejection and subsequent successful open, immediate
stop after input acknowledgment and verified WAV delivery. Include normal
close and rapid drop cases.

For input and output independently, test MMCSS success, fallback success
and forced denial of both. Only the last should report one `RealtimeDenied`
per worker with both errors. Check sustained streaming, normal stop, restart
and stable handles in each case. Record any condition the host could not
exercise. The IAudioClient3 decision remains separate.

## J8 · window placement and input

Run at 1280×720, compact width 1024 and 125%/150% scaling. With one project,
move the mixer from a 100% primary display to a 150% second monitor, including
a negative origin. Verify sharp text, smooth meters, maximize, restore, close,
re-dock, relaunch and recovery after unplugging the monitor. Check launch
preference off and on. Exercise Alt+Tab, Space and the mixer shortcut from
both windows. Text fields, menus, recovery and unsaved-work dialogs must own
input. Interrupt a fader gesture by re-docking; undo that drag and a separate
edit independently. Check dirty-root cancellation and confirmed exit.

Compare docked/detached UI CPU at identical positions in the 32-track
fixture, rotating order across runs. Record the per-frame results, playback
load and relative increase against W0's 35% ceiling. A Linux viewport spike
does not establish Windows focus or DPI behavior.

## Routing

Retain the v1 bit comparisons and add J7's muted key, timing, solo, Return
and built-in sidechain cases. In NL2, repeat with a real sidechain-capable
CLAP and a real VST3, verifying bus activation, keyed detection, main output,
latency and reopen. Record plugin versions and results; do not commit binaries.
