# Device lab · R-09

[Device lab](../../experimental/rune/src/bin/device.rs) is a silent, standalone
Rune demo. It renders a short note in memory so you can compare the signal
before and after a native filter. All edits last only for the current window.

After integration of the experimental manifest and `rizzdaw_rune::design`,
run from the repository root:

```sh
cargo run --manifest-path experimental/rune/Cargo.toml --bin device
cargo test --manifest-path experimental/rune/Cargo.toml --bin device
```

## Try it

1. Start with Nova. The low-pass filter should read about −3.01 dB at
   1 kHz. Select 24 dB/oct to cascade two sections: expect about −6.02 dB.
2. Select Glass or Velvet, then change oscillator A or B. Watch the two
   waveforms and sample peaks change. Selecting a factory sound again
   restores its patch while keeping the filter edits.
3. Drag across the graph to change frequency. In peak or shelf mode, drag
   up and down to change gain too. Drag the sliders horizontally; double-click
   a slider for its default. Escape cancels a drag. Tab moves focus; arrows
   select choices or adjust values. Home and End reach slider limits.
4. Toggle **Bypass**. The response becomes flat at 0 dB and both traces
   should match exactly. Adjust Q, then switch the filter back on to apply
   the change. **Reset all** restores the initial sound and filter.

## What the plots show

- `rizz_engine::inspire::Voice` renders the first 960 samples of a held A3
  (MIDI 57, velocity 110, 120 BPM, 48 kHz). Oscillator edits use `Wave::ALL`
  and `Tone::edited`. The source is regenerated only on synth edits or reset.
- `rizz_dsp::filter_params()` supplies choices, units, defaults, ranges and
  tapers. Each edit resets the filter and reprocesses the same note from the
  start using `Processor::process` and a local `ParamBlock`. The two traces
  share a vertical scale based on the larger absolute peak. Readouts are
  sample peaks in dBFS, including any over-range values.
- The response is analytical: `Filter::magnitude_db` uses the coefficients
  of the processor that rendered the note. The graph spans 20 Hz–20 kHz on a
  log axis with a ±48 dB display limit. The readout reports the actual value
  at the selected frequency even outside that display range.

This experiment uses the [Precision tokens](design-system.md) and Rune
`be411453add75cc6c9fae62d627a54d7a4e9a8a3`. It opens no audio stream and
does not exercise transport, real-time parameter smoothing, project edits or
undo. R-09 verification was limited to formatting and source inspection;
the build, tests and interactive checks above remain for integration.
