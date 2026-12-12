# T-30 Windows walkthrough — requires T-22

Use a disposable Windows test account, a low monitoring level, a removable
stereo output and an owner-approved free stereo CLAP effect with a native
editor. Record `git rev-parse HEAD`, OS, display scale, output device,
actual sample rate/block, plugin name/version and the outcome of **each**
step. Save screenshots or a short recording of the interactions, CLI output
and any failure logs. Mark unobserved steps **not run**.

## Preparation (PowerShell, checkout root)

```powershell
cargo build --locked --target-dir target -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
Copy-Item Cargo.lock tests/journeys/Cargo.lock
$env:RIZZ_JOURNEYS_KEEP = '1'
cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
Remove-Item Env:RIZZ_JOURNEYS_KEEP
$app = (Resolve-Path target/debug/rizzdaw.exe).Path
$cli = (Resolve-Path target/debug/rizzdaw-cli.exe).Path
```

Use the printed **J-1** directory (without a `GUI-` prefix) for `Low tone.wav` (220 Hz) and
`High tone.wav` (660 Hz); both are mono, 48 kHz, 1 second. Keep the
**J-6** folder for the reference WAV and the **J-5** `plugins` folder for
the in-tree test CLAP. Save manual projects in a new scratch folder. Use
`Start-Process $app -ArgumentList '--null-audio'` first and confirm that
**Null audio device** is visible. Quit. For listening, use `Start-Process
$app` and select 48 kHz / 256 frames where supported.

1. **J-1 — Arrange/play.** Ctrl+N; keep 120 BPM, enable a 1/16 grid (240
   ticks). Drop both WAVs at tick zero in empty space. Verify two tracks at
   the same start, finished imports and visible peaks. Move Low to tick 960
   and shorten its right edge by 480 ticks. Move High to 1920 and drag its
   left edge right by 240. Enter, Space: expect silence to 0.500 s, Low to
   1.250 s, High from 1.125 to 2.000 s (overlap 125 ms). Check moving
   playhead, Space stop/return, then loop the bar. The source files contain
   small timing markers; compare transitions against `arrangement.wav`.
2. **J-2 — Mix.** Set Low to −6 dB, pan −0.5. Add Filter then Compressor.
   Set low-pass 1500 Hz, threshold −24 dB, ratio 6:1. While looping, sweep
   frequency toward 90 Hz and threshold toward −36 dB; move the fader to
   −3 dB and pan to +0.5. Check the attenuated sound moves right without
   extra clicks, meters and gain reduction respond, the filter curve moves
   and both master visualizer modes respond. Unplug the selected device:
   expect stopped playback, a device-loss banner and working edits. Replug,
   reconnect and confirm audible playback. Record any xruns.
3. **J-3 — Save/reopen.** Disable looping. Ctrl+Shift+S to `MySong.rizz`.
   Wait for the saving indicator to clear. Run `& $cli validate $song` and
   `& $cli info $song` where `$song` is its full path. Quit, relaunch and
   Ctrl+O it. Check positions, lengths (1440/1680 ticks), High offset (6000
   frames), fader, pan, device order, params and playback. Save As a copy;
   compare `info` output including IDs. Repeat after J-5 for plugin state.
4. **J-4 — Undo.** From the reopened clean project, count ten completed
   edits: one continuous pan drag to centre, fader to −6 dB, filter to 800
   Hz, compressor threshold to −24 dB, mute High (record this checkpoint),
   unmute High, move Low by one grid step, change its gain, set a fade, then
   duplicate it. Check Ctrl+Z ×10 restores the original and clean state;
   Ctrl+Y ×5 restores the checkpoint. A new edit clears redo. Also Shift-
   select both clips, copy, seek to bar 2 and paste onto High: starts should
   be 3840/5040 ticks. Discard these changes.
5. **J-5 — Plugin.** Add the J-5 `plugins` folder in Settings. Scan, insert
   the test effect after Low's compressor, set gain 0.5, play, open/close
   the editor twice and check `Low — <Plugin>` and no leftover windows.
   Save, quit, reopen: confirm the same gain, sound and non-empty CLAP
   state in `info`. Repeat with the owner-approved effect: change a control
   in its native editor, check the generic panel follows, pause over 500 ms
   and verify one undo/redo step. Reopen and compare the native control.
6. **J-6 — Render.** Open the generated **J-6** `MySong.rizz` (built-ins
   only). Listen to real output and compare to `512.wav`. Render again
   with `& $cli render $project $out --rate 48000 --block 512` (use full
   paths and a fresh output). Check equal `Get-FileHash` hashes for this
   render and `512.wav` from the same build. The automated test performs
   the sample tolerance comparison across block sizes.
7. **J-7 — App recovery.** Use a **disposable copy** only. Start a dedicated
   instance with `$p = Start-Process $app -ArgumentList '--null-audio'
   -PassThru`. Save the copy and record `Get-FileHash`. Make a distinct edit
   and leave dirty through the 120 s autosave interval. Verify the newest
   completed `autosave-*.rizz` under `%LOCALAPPDATA%\RizzDAW\recovery\<id>`
   using `info`. Make a different edit. Force-close only this test instance
   (`Stop-Process -Id $p.Id -Force`) while saving. Record whether an actual
   `.tmp-*` was observed; **do not count a timing guess as mid-save proof**.
   The deterministic child kill in `recovery.rs` and observed app worker
   kill in `gui/crash.rs` cover the narrow window.
   Validate the project: it must be a complete previous or completed new
   save. If the autosave is newer, relaunch and verify the dialog identifies
   that exact snapshot and offers Restore/Discard/Open Folder. Restore,
   check the distinct edit, save and exit cleanly. No prompt should recur.
   If save completed first, repeat without a manual save, terminating the
   dirty instance after a completed autosave to check the prompt separately.
