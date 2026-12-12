# Studio acceptance session

## Clip and workspace check

1. At 1280×720, open Afterglow Live. Start playback and click the fourth
   clip lane. Confirm that the selected row remains visible above Studio
   and the roll shows the melody. Switch to a break and back. Confirm the
   project still reports all changes saved.
2. Drag a clip and Shift-click another. Neither gesture should open a new
   editor. Click a note, then check local edit keys and arrangement undo
   after returning focus to the timeline. Try **Return to draft** before
   making a change. Check that the original notes reappear.
3. Float Studio, move it over the mixer and resize it. Check that gestures
   affect only the visible tool. Switch back to Dock. Repeat with Mix Map,
   then test a high-DPI display and a resize during playback.
4. Print a beat. Change the project draft. Click the print and compare the
   grid to the original beat. An untagged WAV should open Sampler instead.

Use a copy of [Afterglow](../examples/afterglow/README.md). Log the commit,
OS build, device and driver, sample rate, buffer size, MIDI port and plugin
versions. Keep the input take, printed mix and re-opened project together
if a check fails. This list is a test plan; completed runs belong in
[`docs/evidence`](evidence/).

## Build and verify on Windows

Use a clean checkout on Windows x64 MSVC. Stop at any nonzero exit code.
The first command is the mandatory pre-merge gate. The remaining commands
extend coverage beyond the workspace; run them from the repository root.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
py -3 scripts/check-afterglow.py
Copy-Item Cargo.lock tests/journeys/Cargo.lock
cargo test --offline --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
cargo clippy --locked --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --all-targets -- -D warnings
```

If the standalone suite needs a crate that isn't cached, run the first
journey invocation without `--offline`. The song check copies the project
to an unrelated directory, confirms the track and clip counts, compares
PCM24 bytes at three block sizes, and checks each channel of every bar.
Repeat it against a [staged build](packaging.md) with
`py -3 scripts/check-afterglow.py --cli target/package-rizzdaw/rizzdaw-cli.exe`.

## Without a controller

1. Open the song. Play across the end of the fourth bar twice. Test a loop
   around one selected clip, turn looping off, undo the range edit and
   reopen the saved project. Verify the range and enabled state.
2. Import `glass.mid`. Check 19 notes and the gap before the first note.
   Move a note, shorten another, change a velocity and undo that change.
   Export a new MIDI file. Re-import it and compare the notes, not the bytes.
3. Load `break.wav`. Compare eight equal slices with transient detection.
   Drag a boundary across a quiet section, play each side, then reverse one
   region. Verify the source WAV's hash has not changed.
4. Trigger sampler slices from the piano roll. Commit the pattern to the
   arrangement, undo the new clip, redo, then make another pattern edit.
   Verify the first print still sounds the same. Save, quit, reopen and
   compare the draft, the printed clip and a CLI render.
5. Create a new project and check for leftover notes, samples or playback.
   Try opening an older project with unknown extension data. Export JSON
   before and after a Studio edit; the other extension keys must survive.
6. At 1280×720, inspect all Studio tabs and About. Test keyboard focus,
   hiding the mixer, closing a modal, high DPI and Reduce Motion. Verify
   editing notes does not delete selected arrangement clips.

## Hand a song to an agent

1. Build the [Radio Walk example](link.md) and open the output. In Drums,
   clear the steps, undo, and compare the grid against the `rack` in the
   CLI's `inspect` response. The four Kit clips should be untouched.
2. In Ideas, select a track without an existing filter lane. Compare the
   choices for **Open filter**, save a recipe to a fresh name, then apply
   and undo once. Run `rizzdaw-cli plan` against the original song with
   the saved recipe. Check the ticks and cutoff values against the preview.
3. Pair Agent Link with an MCP client. Start with playback stopped and
   status only. Verify the current tempo, track count and position. Enable
   transport in the client only; the desktop must still refuse playback.
4. Enable transport on the desktop. Seek to tick 3,840 and verify bar two,
   play briefly, pause, then stop. Check observed position after the command
   instead of assuming the engine updated by the time the reply arrived.
5. Revoke permission. Check that manual transport still works and that the
   old session cannot start playback. Repeat after changing projects. Keep
   the private pairing file and its contents out of screenshots and reports.

## With hardware

Start with wired headphones, monitoring off and a quiet input. Test a
microphone and a two-channel interface separately. Keep hardware direct
monitoring off when testing software monitoring.

| Exercise | Listen or look for |
|---|---|
| Record two bars at 120 BPM, 48 kHz | 192,000 frames before manual offset adjustments. Inspect both channels, onset and final transient. |
| Repeat at 44.1 kHz | 176,400 source frames. Playback pitch and duration should agree. |
| Record a wired loopback click | Measure onset minus expected frame. Repeat after correction and at two buffer sizes. Record residual error and drift over ten minutes. |
| Unplug during capture and attempt to close | Visible error or stop; no false success, lost earlier file or silent replacement of an existing take. Check any partial WAV for a readable header. |
| Hold a chord across the MIDI pattern boundary | No hanging notes. Check Note On with velocity zero, stop with keys held, port removal, and reconnect. |
| Play a dense take while switching windows | No unexplained dropouts. Note reported overruns, engine CPU, frame rate and input-to-sound delay. |

Record gaps as gaps. An injected signal or a virtual device checks code
paths, not physical latency, microphone quality or driver recovery. Finish
the [base manual suite](../tests/journeys/MANUAL.md) separately.
