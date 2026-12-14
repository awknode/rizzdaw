# Rune mixer · R-08

Run from the repository root after integrating the experimental package,
`rizzdaw_rune::controller` and `rizzdaw_rune::design`:

```sh
cargo run --manifest-path experimental/rune/Cargo.toml --bin mixer
```

The mixer opens [Night Market](../../examples/night-market/README.md) stopped.
Set `RIZZ_PROJECT` to another `.rizz` or `.rizz.json` path before launch to open
that project instead. Relative paths use the process working directory.
Only `RIZZ_AUDIO=1` requests the default hardware output. Otherwise **Null
audio device** runs the engine on the timed 48 kHz driver: real playback,
edits and meters, no sound. A hardware open failure exits with an error.

## Try it

1. Press **Play**. Watch bar.beat.tick, the stereo levels and the pinned
   master output. **Stop** returns to the play start. Space toggles playback
   when a focused control hasn't consumed it.
2. Scroll through the project tracks. Click or drag a volume rail (silence to
   +6 dB) or pan rail (left 100 to right 100). A drag previews the thumb and
   readout locally. Release to apply one edit to the project and audio engine.
   Escape or loss of pointer capture discards the preview and preserves redo.
   Tab to a rail and use arrows for immediate 0.5 dB or one percentage point
   changes. Ctrl+click or double-click resets a rail to 0 dB or centre.
   **Undo** reverses one drag; Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z also operate history.
3. The upper meter is left, lower is right. Bright fill is RMS, dim fill is
   peak with 20 dB/s release. Bars span −60 to 0 dBFS. The number holds the
   higher observed peak across both channels; red means at least 0 dBFS.
   Click it to clear the hold. The master clipped-sample count is a separate
   cumulative engine counter and does not reset on click.
4. **Save copy** writes a new `Rune Copy <id>.rizz` alongside the source.
   It keeps the current source and dirty state. Closing discards edits from
   memory without prompting. There is no autosave or in-place save here.

## Boundaries and checks

- Rows show the document's names, colours, mute/solo flags and mix values.
  Master gain and track mute/solo are read-only. No device, routing or
  automation editor. Existing automation can affect playback independently
  of the base values displayed.
- The first tenth of the volume rail covers the engine floor through −60 dB.
  The remaining travel covers −60 to +6 dB. The numeric accessibility range
  is −150 to +6 dB, with the minimum representing silence (−∞ dB). Stepping
  down at silence leaves the project unchanged; stepping up gives −149.5 dB.
- [Controller](controller.md) handles validated mix edits, engine parameter
  writes and telemetry. Its snapshots keep only the latest meter frame per
  bus, so a short peak between polls can escape the displayed hold. This is
  not a sample-exact clip detector. Stopped meters decay toward silence. Idle
  polls continue to check device status without redrawing for CPU load changes
  alone. Device loss or engine fault clears the bars and peak holds.
- The whole channel list is built on the UI thread. Large sessions and
  synchronous load, history rebuild and copy operations can stall the UI.
  External plugin projects are refused. Restart after device loss or fault.
- Integration check: `cargo test --manifest-path experimental/rune/Cargo.toml
  --bin mixer` covers release and Escape with Afterglow on timed null, quiet
  volume steps, idle redraw decisions, meter decay and loss snapshots.
  For visual inspection, resize vertically until the last
  track requires scrolling and check that master stays visible. Verify pan
  response on an active track and reopen a saved copy to check persistence.
