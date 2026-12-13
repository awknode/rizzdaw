# Sound · dynamics

Each device links the two channels: a loud event on either side controls the
gain of both. Thresholds are peak levels in dBFS. For a vocal, start with
the gate, follow it with the de-esser and use multiband compression only
where the balance still changes too much. Put the limiter after any gain
or tone changes you want it to catch.

## Multiband compressor

Solo a band, move the crossovers until the sound you want to control is
isolated, then lower that band's threshold. Turn solo off and compare with
the band's bypass switch. Match loudness with makeup while comparing.

- Low crossover: **40–800 Hz** (160); high: **1,000–12,000 Hz** (3,200).
- Each band: threshold **−60–0 dB** (−18), ratio **1:1–20:1** (2:1),
  attack **0.1–200 ms** (10), release **5–2,000 ms** (120), makeup
  **−12–12 dB** (0). The soft knee is 6 dB wide. Ratio 1:1 disables
  compression but keeps makeup.
- Solo switches add together. Band bypass skips both compression and
  makeup. Both switches start off. Detectors stay active in either mode.
- The fourth-order Linkwitz–Riley crossovers use a matching all-pass
  section on the low band. With all bands bypassed the summed **magnitude**
  stays flat, including at the splits. The phase still rotates: use whole
  device bypass for the original waveform, especially in parallel chains.

## Gate

Set the threshold just above the noise between phrases. If words get cut
short, increase hold or release. If the gate chatters, increase hysteresis.
For a quieter but still natural room sound, reduce the range.

The gate starts closed. When either channel reaches threshold (**−90–0 dB**,
default −42), it opens with attack **0.1–100 ms** (2). To close, both must
stay below threshold minus hysteresis (**0–24 dB**, 6) for the hold time
(**0–1,000 ms**, 50). Rising back above that lower threshold restarts the
hold. Release **5–2,000 ms** (120) fades toward the closed level. Range
**0–100 dB** (80) is the amount removed when closed; zero passes audio.

## De-esser

Turn **Listen** on to hear the detector. Tune frequency **2–14 kHz**
(6.5) until sibilants stand out. Turn Listen back off before rendering.
Adjust threshold **−60–0 dB** (−24) to catch those sounds, then cap the cut
with range **0–24 dB** (6). Attack is **0.1–20 ms** (1), release **5–500 ms**
(80). A pair of Q=2 band-pass sections feeds the detector; only the first
section's output is subtracted from the original, preserving the voice
outside the target band. Listen defaults off.

## Limiter

Start with ceiling **−24–0 dB** (−1) and increase drive **−12–24 dB** (0)
until peaks are controlled. Lengthen release **10–1,000 ms** (100) if bass
starts to distort; shorten it if a hit keeps the rest of the mix too quiet.

The audio delay is **128 samples** at every rate (2.67 ms at 48 kHz). The
engine uses that reported latency for compensation and bypass. Allow those
samples at the end when processing a finite stream. The detector examines
the original samples and three intermediate phases with 32-tap windowed
sinc interpolation. A 128-frame sliding peak maximum and a 96-frame gain
ramp anticipate transients. Audio itself stays at the original sample rate.
The 4× estimate can miss peaks between phases or near Nyquist. Leave headroom
for conversion and verify the final export when a delivery limit matters.

## Implementation notes

The other three devices report zero latency. Continuous controls ramp over
20 ms, frequencies over 30 ms in log space (limited internally to 48% of
sample rate); audio switches crossfade over 5 ms. On reset the next block's
settings apply immediately. Each module exposes `params()` in persisted slot
order and `create()` for non-audio-thread construction. The `rizz-dsp` unit
tests cover allocation-free process/reset, partition independence, crossover
response, gate timing, selective attenuation and inter-sample limiting.
