# RW26 · Forge / Lucas exchange — Studio entry sheet

**D natural minor · 108 BPM · 4/4 · 20 bars.** Use this as a check sheet
beside the Forge production. The native exercise follows the existing **Pad
downbeats** so you can compare attacks, dynamics and release against one
known part. Play one version at a time. Keep the six Forge parts intact.

Source: `0fa3bcd9c8dbb4219921ff2e3eb4535491d7a273`, in
`experimental/forge-visual-model/song-sketch/`. `fw253-264-phrase-map.json`
sets the form; `fw257-evolving-pad-recipe.json` supplies the actual attacks
below. The map is for interface planning. There is no verified Lucas score,
patch or recording behind this sheet. The entry and comparison procedure is
specific to Studio `3e3514e5c` with `workspace-experimental` and
`manifold-experimental` (Manifold `cc42fb663b94811eea403b369a63cc8c53659d03`).

## Set up a working copy

1. **Ctrl+O** opens a prepared project. Keep its media alongside it and use
   **Ctrl+K → Save as…** before experimenting. Verify the tempo and the
   Keys, Pad, Bass, Mallet, Lead and Percussion tracks. The map and recipe
   JSON files are reference data, not Studio projects. A WAV via **Ctrl+I**
   is an audio reference only. Keep it muted while checking individual parts.
2. If only the map is available, **Ctrl+N** starts a native entry exercise.
   Focus **Tempo in BPM**, press Enter, type `108`, confirm with Enter.
   Check `108.0 BPM / 4/4` before printing. **Edit → Add Forge instrument
   track** creates an empty four-bar Gold Finch clip; it does not load these
   voices or extend them to 20 bars. Leave the Forge checks pending until
   the production is available.
3. **Ctrl+1** opens Arrange. Click a numbered ruler label to seek exactly
   to a bar. Start playback before a pickup or tail you want to judge.
   Turn looping off for the ending. At 960 PPQ each bar spans 3,840 ticks;
   bar 21 is the exclusive end, tick 76,800 (44.444… s, frame 2,133,333
   at 48 kHz). Bar numbers below are one-based; ticks start at zero.

## Enter the downbeats

**Ctrl+K → Add Plucked String track** creates a separate editable part.
Select it and open **Ctrl+5 → Notes**. Use **‹ Bar / Bar ›** and **Oct − /
Oct +**. The initial grid spans C4–C5. One octave down covers MIDI 48–60;
go down once more for 45 and 46. B♭2 appears as **A♯2**. Click the first
column (beat 1) of each listed row once; click again to remove it. Commas
mean simultaneous cells. Check off the bar only after verifying the dots.

| Done | Bar | Start tick | Harmony | Pad at step 1 → Strings cells (MIDI) | Forge check |
|---|---:|---:|---|---|---|
| [ ] | 1 | 0 | Dm pedal | D3, F3 (50, 53) | Intro: leave Lead out |
| [ ] | 2 | 3840 | Dm pedal | D3, F3 (50, 53) | Rhythm enters the space |
| [ ] | 3 | 7680 | Dm | D3 (50) | A starts; Lead call |
| [ ] | 4 | 11520 | B♭ | A♯2 (46) | Check Bass pickup from bar 3 |
| [ ] | 5 | 15360 | F | F3 (53) | Compare Keys against Pad |
| [ ] | 6 | 19200 | C | C3 (48) | Listen for short Mallet attack |
| [ ] | 7 | 23040 | Dm | D3 (50) | Second A cycle |
| [ ] | 8 | 26880 | B♭ | A♯2 (46) | Keep the bass anticipation |
| [ ] | 9 | 30720 | F | F3 (53) | Compare Mallet and Lead gates |
| [ ] | 10 | 34560 | C | C3 (48) | Listen through the handoff |
| [ ] | 11 | 38400 | Dm | D3 (50) | B starts; Lead answers |
| [ ] | 12 | 42240 | B♭ | A♯2 (46) | Compare density with bar 4 |
| [ ] | 13 | 46080 | F | F3 (53) | Check response register |
| [ ] | 14 | 49920 | C | C3 (48) | End of the FW260 edit window |
| [ ] | 15 | 53760 | Dm | D3 (50) | Second B cycle |
| [ ] | 16 | 57600 | B♭ | A♯2 (46) | Compare dynamics with bar 8 |
| [ ] | 17 | 61440 | F | F3 (53) | Follow the upper response |
| [ ] | 18 | 65280 | C | C3 (48) | Hear the pickup to A |
| [ ] | 19 | 69120 | A7 | A2 (45) | Preserve the C♯ in the source harmony |
| [ ] | 20 | 72960 | Dm | D3, F3, A3 (50, 53, 57) | Reduced rhythm; let the ending ring |

Expect **24 Strings notes**. This is a timing guide: the native buttons
insert 240-tick notes at velocity 96. They do not reproduce the 59-note
Pad's longer holds, staggered voices or dynamics. For example bar 19's
C♯3, E3 and G3 start at **+40, +80, +120** ticks; leave them in Forge.
The Bass pickup into bar 4 starts at tick **11,280** (bar 3 step 16),
duration 220. FW260's reversible Lead/Keys variation covers `[38400,53760)`
only. Treat these as reference checks, not operations on the Strings grid.

## Compare Pluck, Bow and silence

- [ ] In the native note editor choose **Pluck**. Use **Instrument** to
  check Bow pressure is zero for a pluck alone. The typing keyboard is dry
  preview. Release held keys before changing the attack.
- [ ] Choose **Bow**. Switching from zero pressure starts at `0.52`. Use
  **Ctrl+K → Open Strings editor** for the large **Bow pressure** slider.
  Focus it, press Delete, and check **On Apply** reports silence while
  **Current attack** still shows the saved state. **Apply** to test silent
  Bow with a fresh key press. Zero pressure does not silence a Pluck.
- [ ] Raise pressure with arrows (`0.01`) or Shift+arrow (`0.001`), or
  drag. **Apply** and press the same key again. Confirm Bow stays selected.
  Record pressure `_____` and attack `_____`. For a separate tone check,
  **Brightness** and **Decay · s** cells cycle values and then clear;
  pressure is a patch setting, not a third grid lane.
- [ ] Finish the draft, then **Print to track** on the clear, unlocked
  Strings track. Check its track and master during Arrange playback. For
  this entry the last release is tick 73,200; the print adds 960 ticks,
  ending at **74,160**, before bar 21. A print is not a guarantee that a
  long decay completed. **Restore notes** on the intact print before
  editing again. Never trim the only restorable backing to make a crop.

## Grains: audition and print the same landmarks

Use a separate, short, audible **C4** sample you control for pitched checks.
The full song and the Strings check print above exceed the 1,440,000-native-
frame selection limit at 48 kHz. Select the short audio clip in Arrange,
then **Ctrl+K → Open Compose workspace → Grain preview → Selected clip**.
Check the source name and bounds; MIDI, rack patterns and **F19 reference**
are unsuitable for this print. The verified mono/stereo source must be at
most 12M frames with a selected region of 16–1,440,000 frames. Set **Pitch
trim** to `0` and **Density** to `20` grains/s. MIDI 60 is unity playback;
pitch shift is `MIDI − 60 + trim`, limited to ±24 semitones. No automatic
root detection is assumed.

1. **Prepare keys** should be quiet. Press the C4 pad down and hold it for
   720 ms. Repeat by focusing a pad and pressing Enter. Record first audio
   `____ ms`, first meter `____ ms`, L/R `____ / ____ dBFS`. A fresh cloud
   at this density waits about 50 ms for a first grain; that is not measured
   device latency. Inspect at 120 and 370 ms while the 450 ms gate is open.
2. Check automatic release without pointer-up. The voice has an 80 ms
   release after note-off. At 720 ms expect the gate closed; lifting the
   pointer must not start another note. The last measurement goes stale
   at age 120 ms and disappears at age 500 ms. These ages run from the
   **last reading**, not the press. `unavailable` means no reading;
   `silence` requires measured zero on both channels. A rapid retrigger
   shares the cloud meter; the gate label identifies the key, not a
   per-note peak. **Stop keys** clears the cue. Prepare again after edits.
3. For a monophonic check use the **lowest** listed Pad downbeat and its
   original velocity in each bar. Stop transport, seek to the indicated
   ruler bar, verify the selected source again, paste **one line** into
   the print phrase field and choose **Print WAV**. Wait for import on a
   new track at the captured playhead before starting the next line.

| Seek bar | Paste only the contents of the cell | Covers |
|---:|---|---|
| 1 | `50:38 - - - 50:41 - - -` | Intro |
| 3 | `50:42 - - - 46:42 - - - 53:42 - - - 48:42 - - - 50:42 - - - 46:42 - - - 53:42 - - - 48:42 - - -` | A |
| 11 | `50:48 - - - 46:48 - - - 53:48 - - - 48:48 - - - 50:48 - - - 46:48 - - - 53:48 - - - 48:48 - - -` | B |
| 19 | `45:52 - - - 50:46 - - -` | A7 → Dm |

One token = one quarter note. `pitch:velocity` accepts MIDI 36–84 and
velocity 1–127; a bare pitch keeps the pad gain `0.65`; `-` is a rest.
Limit: 64 tokens **and** 30 seconds (54 beats at 108 BPM). The four lines
contain 8, 32, 32 and 8 beats. The WAV ends 80 ms after the **last note**;
trailing rests do not pad to a bar. Seek by bar, never butt the WAVs together.
Keep these text lines for edits; changing a line requires a fresh print.

## Handoff

Save and reopen the working copy. Check each entry against the source with
the reference muted, then reverse the mute states. Record project/build
`_____`, sample rate `_____`, crop frames `_____`, missing controls or
timing differences `_____`. Check the bar 20 release separately from the
dry cue. The map's pickup lane, per-voice tail meter and linked macro lane
are proposals. Studio ingestion, listening and release timing still need
an operator run.
