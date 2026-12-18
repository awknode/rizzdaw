# T-275 · Desktop dynamics meters (NL2, Linux)

`audio::bass::Factory` captures the native meter at processor creation by
`DeviceId`. Each nonempty processing call, including a keyed call, publishes
a sequence after the meter writes. Reset publishes zero. A compatible plan
keeps the processor and reader but starts with no UI history. A new processor
has its own counter. Binding after private seek replay consumes the prefix;
`audio::prepared` promotes the readers only on a successful playback receipt.

## Interpretation

`Readings::poll_dynamics` reads every enabled track and master slot in the
current document, regardless of card selection. A cut is negative dB. A
multiband slot reports the minimum finite signed change. The strip shows the
largest reduction across devices, so boosts never cancel cuts. Independent
band atomics are last-value meters, not a synchronized waveform capture.

| Device | Signed change |
| --- | --- |
| Compressor | Negated native reduction, before makeup and parallel mix |
| Gate | Applied gain including range and envelope |
| Limiter | Limiting gain on delayed audio, after input drive |
| De-esser | Selected band attenuation including the listen fade |
| Multiband | Band compression and makeup including bypass fade, before solo |
| Squash | Band change including smoothed mix and activation, excluding solo and global trims; X9 retains its own wet readers and notification |

The UI holds a reading for at most 150 ms after observing a new publication.
Stopped playback, disabled or absent slots, a different kind, or a reset
invalidate the display. A new publication is required to repopulate it.

## Verification scope

The `gainreaders` batch includes the `audio::bass::dynamics::tests::x10_*`
desktop cases. The factory comparison checks audio against native processors
and checks signed dB against measured output/input within 0.1 dB, using DC
or a 6 kHz de-esser tone with neutral trims. External right-channel keys
exercise Gate, Compressor and Squash. The guarded offline cases cover track
and master readings, a half-mixed −6 dB Squash band (−2.49 dB effective),
independent X9 notifications, plan carry, replacement and cancelled/installed
prepared playback. Expiration uses a controlled poll timestamp.

The pinned Linux batch log records the actual run and test counts. Hardware
playback, visual inspection of the live mixer and the Windows gate remain
separate verification steps.
