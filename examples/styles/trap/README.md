# Latchkey Rain · trap

**144 BPM · F minor · 20 bars.** Count at 72. The clap and snare land
together on beat three. In the first bar of each two-bar hat loop, listen
for three strokes in the sixteenth just before that beat. The hats tumble
down in pitch at the end of the second bar.

- **1–4 Porch:** hats and Silk keys. Open the 880 Hz low-pass on `chords`
  to bring the top of the triad forward.
- **5–12 Drop:** seed 7 starts the `bass` on F1, then C2, F1 and F2.
  These are separate 808 pitch steps: Long Chute in mono with glide at zero.
  Keep the two progressions together if you edit the harmony.
- **13–16 Blackout:** only the kick, snare and bass tracks play. The kick
  rack still carries a quiet hat. Adjust the 4 dB kick duck here.
  **17–20 Answer:** the keys and hat rolls come back.

From the repository root, point `CLI` at the executable and use a new
output directory. Keep the song beside its WAVs.

```sh
python3 -B examples/styles/trap/test_trap.py -v
"$CLI" style --check examples/styles/trap
python3 -B examples/styles/generate.py "$CLI" examples/styles/trap Rain --seed 7
"$CLI" render Rain/Song.rizz.json Rain/mix.wav
```
