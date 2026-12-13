# Mastering a stereo mix

Open **Export WAV**, choose the sample rate and block size, then select
**Mastering…**. You can start without choosing a destination.

1. **Render preview** takes a private Float32 snapshot from the start through
   the last clip. This includes unsaved edits. As in direct export, keep MIDI
   backing WAVs available and enable any trusted instruments first. The
   existing render child owns offline plug-ins; review any warnings it returns.
2. **Load reference…** selects a mono or stereo WAV for B. Mono is heard and
   measured as dual mono. Move **Position** to a useful section. Stop project
   playback, then choose **Play 15 s** and switch between **A · Master** and
   **B · Reference**. The sources share a clock with a 5 ms crossfade. Seeking
   stops playback. The shared range ends with the shorter source; remove B
   to inspect the rest of A. There is no automatic beat alignment.
3. **Match loudness** trims both previews to the quieter integrated level,
   accounting for the proposed gain on A. It needs a gated reading on both
   files. Even with matching off, common monitor attenuation leaves at least
   1 dB of estimated true-peak headroom before device resampling. Check the
   displayed monitor gains. Listening uses the system default output; null
   audio allows visual comparison only.
4. Choose a normalization mode, a new `.wav` path and Float32 or PCM24.
   **Export master** writes the exact rendered A with the selected constant
   gain, even if B is selected. B and monitor trims never enter the file.
   PCM24 receives deterministic TPDF dither once, at delivery. Check the
   reported final integrated level and samples at the limit. Publication
   requires a filesystem with hard links and never replaces an existing file.

**Back to export** discards the preview and reference. Direct **Start export**
does a separate render without normalization. Neither workflow edits the mix.

## Reading the meters

The source panel shows A or B **before gain**. Integrated LUFS uses the
engine's gated BS.1770 meter. Short-term (3 s) and momentary (400 ms) use
the same continuous K-weighting, without gating, at 100 ms intervals ending
at or before the cursor. A dash means silence, insufficient duration or no
valid reading. True peak is a whole-file estimate in dBTP using the recorded
samples and three additional phases of a 24-tap windowed sinc (4×). This is
not a certified meter or a guarantee about subsequent lossy encoding.

The spectrum shows the stronger channel in each bin of a 4096-point Hann FFT
on a logarithmic frequency axis. The auto-scaled vectorscope plots L/R as
side and mid: vertical is mono, horizontal is opposing polarity. Both use the
window at the cursor (the first window near the start). Whole-file L/R
correlation near +1 indicates alignment; negative values suggest checking
mono compatibility.

## Normalization

- **Off** keeps unity gain. Hot signals can clip in PCM24.
- **Loudness** targets integrated LUFS (default −14) while respecting the
  true-peak ceiling (default −1 dBTP). If peaks prevent reaching the target,
  the ceiling wins. The predicted LUFS can shift slightly when quiet passages
  cross the absolute gate.
- **True peak** sets the highest estimated peak to the selected ceiling.

These modes apply gain only. They cannot undo clipping or change dynamics.
Silent files and boosts above 36 dB cannot be normalized. For mixes without
a gated reading use Off or True peak. Each source is limited to 32 million
frames in memory (about 11 minutes at 48 kHz); use direct export for longer
mixes. Keep free space in the profile for a temporary stereo Float32 WAV.
