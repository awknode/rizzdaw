# Forge warp quality

## What changed

A band-limited table controls the harmonics *inside* a cycle. A fractional
Sync read can end on a different sample than it starts on. Mirror also
changes slope halfway through the cycle. Both effects can introduce
inharmonic components even with a sine source.

`sync-aa` and `mirror-aa` are additional choices on both oscillators. At a
junction, continue each phase segment across the boundary and blend the two
reads with the integral of a cubic B-spline. This is a local crossfade of
two moving signals, not a full band-limited reconstruction. It handles a
slope change even when the step height is zero. The window extends up to
three output samples on each side and stops halfway to the next junction.
The oscillator knows both phases without buffering future samples.

The maximum absolute phase slope is 1 + 7a for Sync and 1 + a for Mirror,
where a is the warp amount. Both reads use this slope for mip selection.
As the fastest local fundamental passes 0.4 cycles/sample, a smoothstep
crossfades to the unwarped master, reaching it at 0.5. At 48 kHz that
transition spans 19.2–24 kHz **of the warped fundamental**. At 8× Sync
the master therefore starts losing its sync character at 2.4 kHz. This is
an audible tradeoff for high leads. The original modes remain available.

The normal AA path takes one table read per unison voice, a second near a
junction and up to a third during the upper transition. It introduces no
new stored voice state, heap work, lookahead or reported latency. The new
choices are appended. Existing choices retain their ordering and math.
The patch's own mode string already participates in the print key.

## Reproduce the spectrum check

```sh
cargo test --release --locked -p rizz-dsp --lib warp_alias_energy -- --nocapture
```

The test compares each AA choice with its original at identical pitch,
gain and phase. It uses an 8,192-point coherent FFT, bins 19, 73, 137 and
293 (about 111, 428, 803 and 1,717 Hz at 48 kHz), a sine, a saw and the
midpoint between them. Sync amount is 0.25 and Mirror amount is 0.75.
The ratio is non-harmonic bin power divided by harmonic bin power, in dB,
excluding DC. The test requires at least 15 dB improvement and no more
than 0.25 dB change in total harmonic power **for each pair**.

| Windows release build | Pairs | Reduction in inharmonic ratio | Largest harmonic power change |
| --- | ---: | ---: | ---: |
| Sync | 12 | 18.72–55.56 dB | 0.19 dB |
| Mirror | 12 | 16.82–55.67 dB | 0.20 dB |

These results describe stationary single voices. The metric misses aliases
that land on harmonics, does not score timbre or phase, and cannot validate
a pitch sweep. The existing unwarped saw test has its own per-bin limit.
For a listening comparison try [Prism Relay](forge.md#try-prism-relay).

## What to verify next

1. **Keep high notes expressive.** Compare the fallback with an oversampled
   reference on fast pitch bends and moving table positions. Include low and
   high notes at 44.1, 48 and 96 kHz. Listen at matched levels and record the
   worst residuals, especially when the warp ratio approaches an integer.
2. **Measure dense patches.** Extend the V13 workload with one and sixteen
   unison voices, both oscillators, sustained chords and moving frames.
   Report callback p99 and worst time against the device period for the
   original and AA paths on the same machine. Check print/live equality.
3. **Give performers more control.** The default Forge node currently
   sends table position and level to each oscillator. Add a continuous,
   smoothed warp-amount destination across the registry, node, automation
   and print inputs. Test held notes across block boundaries before adding
   per-note pressure or pitch gestures. Verify two overlapping notes can
   move independently through save, seek and offline export.
4. **Make comparisons easy.** Offer a level-matched A/B audition of an edit
   on the actual phrase. Let an agent request the same short comparison
   with peak, loudness, spectrum and CPU measurements. Keep the decision
   to prefer a brighter or rougher take with the musician.

## Background

- [Eli Brandt, Hard Sync Without Aliasing](https://www.cs.cmu.edu/~eli/papers/icmc01-hardsync.pdf)
  explains why resets generate aliases and how to treat discontinuities.
- [Välimäki, Pekonen and Nam, JASA 2012](https://doi.org/10.1121/1.3651227)
  compare integrated polynomial approximations for audio-rate edges.
  The oscillator here uses the spline as a mixing weight and has its own
  measured limits.
- [MIDI Association, MIDI Polyphonic Expression](https://midi.org/midi-polyphonic-expression-mpe-specification-adopted)
  explains per-note control for the performance work above.
