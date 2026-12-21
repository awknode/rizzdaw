# Device lab · R-09

[Device lab](../../experimental/rune/src/bin/device.rs) is a silent, standalone
Rune demo. It renders a short note in memory so you can compare the signal
before and after a native filter. All edits last only for the current window.

Run from the repository root:

```sh
cargo run --manifest-path experimental/rune/Cargo.toml --bin device
cargo test --manifest-path experimental/rune/Cargo.toml --bin device
```

## Try it

1. Start with Nova. The low-pass filter should read about −3.01 dB at
   1 kHz. Select 24 dB/oct to cascade two sections: expect about −6.02 dB.
2. Change oscillator A or B. An asterisk marks the edited sound. In the
   preset row, arrows move focus; click, Enter or Space loads the sound.
   Nova, Velvet and Glass each remember their own edits. **Reset patch**
   restores only the selected sound. Filter settings are shared across sounds.
3. Switch between **Attack** and **Sustain** with a click, Enter or Space.
   Compare the same 20 ms of the input and output in the Signal panel.
   The envelope times and sustain level describe the current synth patch.
4. Drag across the graph to change frequency. In peak or shelf mode, drag
   vertically to change gain too. Escape cancels a drag. Tab moves focus;
   arrows change oscillator and filter choices. On a slider, use arrows for
   0.5% of its travel or Shift+Arrow for 0.05%, Home and End for limits,
   and Backspace or double-click to reset that parameter alone.
5. Toggle **Bypass**. The response becomes flat at 0 dB and both traces
   should match exactly. Adjust Q, then switch the filter back on to apply
   the change. **Reset all** clears all three patches' edits and returns
   to Nova, Attack and the default filter.

## What the plots show

- `rizz_engine::inspire::Voice` renders a held A3 (MIDI 57, velocity 110,
  120 BPM, 48 kHz). Oscillator edits use `Wave::ALL` and `Tone::edited`.
  Attack shows 0–20 ms. Sustain shows 1500–1520 ms, past the longest
  attack and decay of these three patches. The source is cached between
  filter edits.
- `rizz_dsp::filter_params()` supplies choices, units, defaults, ranges and
  tapers. Each edit resets the filter and reprocesses the same note from the
  start using `Processor::process` and a local `ParamBlock`. For Sustain,
  72,000 preceding samples pass through the filter before the displayed
  960 samples. Both traces use the larger absolute peak in the visible
  window as their shared scale. Readouts show sample peaks in dBFS and
  the output minus input peak in dB. A polite status region summarizes
  the sound, note window, filter response and both peaks for screen readers.
- The response is analytical: `Filter::magnitude_db` uses the coefficients
  of the processor that rendered the note. The graph spans 20 Hz–20 kHz on a
  log axis with a ±48 dB display limit. The readout reports the actual value
  at the selected frequency even outside that display range.

This experiment uses the [Precision tokens](design-system.md) and Rune
`be411453add75cc6c9fae62d627a54d7a4e9a8a3`. It opens no audio stream and
does not exercise transport, real-time parameter smoothing, project edits or
undo. The polish pass adds keyboard tests and a comparison against a
continuous render from note-on. Build, test execution, visual review and
native screen reader checks remain for integration.
