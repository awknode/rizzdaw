# Kite Relay · future bass

**160 BPM · A♭ major · 12 bars.** The short notes pass their harmony to
the wide chords. Try seed 7: the last four build bars and the drop both
trace D♭, F minor, A♭ and E♭.

- **Build, bars 1–8:** `lead` plays eighths. A quarter-note sine moves
  between two sides of Velvet Mouth on alternate attacks. Reduce slot 1
  depth for a less pronounced vowel change. `fx` retriggers White Rapids
  each bar under one rising 160 Hz to 14 kHz low-pass sweep.
- **Drop, bars 9–12:** `chords` takes over with seven detuned saws per
  note. Turn Pump depth down from 84% to hear the held triads. The pulse
  runs on every quarter, even where the kick skips a beat. The separate
  kick duck belongs to `bass`.

From the repository root, set `CLI` to the executable path. Use a new
directory and keep the WAVs with the song.

```sh
python3 -B examples/styles/future-bass/test_future_bass.py -v
"$CLI" style --check examples/styles/future-bass
python3 -B examples/styles/generate.py "$CLI" examples/styles/future-bass Relay --seed 7
"$CLI" render Relay/Song.rizz.json Relay/mix.wav
```
