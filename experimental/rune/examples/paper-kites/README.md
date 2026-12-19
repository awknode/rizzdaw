# Paper Kites

An original quartet in **D major · 4/4 · 120 BPM · 16 bars (32 seconds)**.
Count **1 & 2 & 3 & 4 &**. The kite takes off on the first **&**: F♯4, A4,
E5, then D5 on the **& of 3**. Let the leap to E5 ring across beat 3.

## Make the parts and import into Rune Studio

From this folder, with Python 3.8+ and the standard library:

```sh
python -B score.py paper-kites-take-1
```

Substitute a **new** folder under an existing parent. The generator refuses
existing paths. Each file is a single-track format 0 MIDI score at 960 PPQ,
channel 1, with end-of-track at tick 61,440. All four parts are pitched.

1. Set the project to **120 BPM**. Select an empty track and choose **File →
   Import MIDI file…**. Repeat on a different empty track for each file.
   Rune appends notes at project tempo, so all four clips should start at bar 1.
2. Save a copy with the editable patterns. Try the Notes exercises below
   before converting the tracks to Forge prints.
3. Select each populated track, find its preset in **Browser → Forge**, and
   choose **Apply to track**. Wait for each print to finish before the next.

| File | Forge bank → factory preset | Part |
| --- | --- | --- |
| `01-kite.mid` | Lead → **Gold Finch** | Flute hook, 53 notes |
| `02-keys.mid` | Pluck/Keys → **Balsa Hammer** | Short wooden chord strokes, 97 notes |
| `03-bass.mid` | Bass → **Ballast** | Sub pulse and offbeat replies, 33 notes |
| `04-wind.mid` | Pad → **Soft Focus** | Warm inner line, 19 notes; rests through bar 1 |

Names and ranges come from the [Forge factory library](../../../../crates/rizz-dsp/src/forge/presets/library.rs).

## Score and listening cues

| Bars | One cell per bar | Arrangement |
| --- | --- | --- |
| 1–4 | Dadd9 · A/C♯ · Bm7 · Gmaj7 | Descending bass under the hook. The second leap lands a step lower. |
| 5–8 | Dadd9/F♯ · Em7 · G6 · A7 | Extend the hook to F♯5, then let all four voices fall away before bar 9. |
| 9–12 | Bm9 · F♯m7 · Gmaj7 · A7 | Keys roll up; Wind takes the tune F♯3–A3–B3–C♯4. Kite sits out six beats. Leave space before the two-note pickup. |
| 13–16 | Dadd9 · G6 · Em7 → A7 · D | Shorten D5 to climb to A5. Change to A7 on beat 3 of bar 15; resolve C♯5 to D5 and leave the final beat free. |

## Try in Notes

- **Kite, bars 1 and 4:** compare the A4 pickups at ticks 3,308 and 3,416
  within their bars. One pushes the **& of 4** (3,360); the other hangs back.
  Select the first pickup at **1/16**. **Snap 50%** moves it to 3,334;
  **Snap 100%** takes it to 3,360. Undo twice for the original push. The
  C♯5–E5 pickup in bar 12 should stay at 3,296 and 3,560 throughout.
- **Keys, bar 9:** the four attacks D4–F♯4–A4–C♯5 arrive at ticks
  0/32/70/112, with velocities 58/66/74/82. Quantize at **1/16** to hear a
  block chord instead, then undo to recover the 58 ms roll. All four notes
  release together at tick 2,640.
- **Rehearse the handoff:** start at bar 1, use **Ctrl+K → Loop 4 bars**,
  then **Move loop forward by one length** twice. **Jump to loop start**
  puts the playhead on bar 9. Play to hear the rolled chord give way to
  Wind. Move the loop back one length to compare bars 5–8.
