# Sound Space: reverb, delay and modulation

Start with **Mix** around 20–35% on a track. On a dedicated effects return,
set Mix to 100% and control the balance with the send. At 0% you hear the
original stereo input, but the effect still runs. Leave headroom when raising
feedback, and leave space after the last note for echoes and tails.

## Reverb

Choose a space before adjusting the length:

| Mode | Character | Starting point |
| --- | --- | --- |
| Room | Distinct walls, balanced reflections and tail | Drums: 600 ms decay, 6 ms pre-delay, 18% mix |
| Hall | Widely spaced reflections and a slowly moving wash | Pads: 3200 ms decay, 30 ms pre-delay, 65% size |
| Plate | Dense, bright sustain with few prominent early reflections | Voice: 1800 ms decay, 40 ms pre-delay, 30% damping |
| Ambience | Close reflections with a quieter tail | Percussion: 350 ms decay, 0 ms pre-delay, 12% mix |

**Pre-delay** (0–250 ms) leaves room for the attack before the first
reflections. **Size** changes the distances between reflections. **Decay**
(150–12,000 ms) sets the nominal low-frequency time to fall by 60 dB.
Raise **Damping** to shorten the treble tail. **Width** ranges from a mono
return to full stereo; it doesn't narrow the dry sound.

The algorithm uses different left and right early taps, four all-pass input
diffusers per side, and eight modulated delay lines with orthogonal feedback
mixing. Each line has its own loss based on its travel time; the damping
filter removes more highs on each trip. This is an algorithmic effect with
no impulse-response files.

## Delay

With **Sync** on, **Division** follows project tempo. At 120 BPM, the default
dotted eighth places the first echo 375 ms after the note. Switch Sync off
to set **Time** directly (1–2000 ms). The two time settings are independent.

| Division | Quarter-note beats | At 120 BPM |
| --- | ---: | ---: |
| Sixteenth | 1/4 | 125 ms |
| Eighth triplet | 1/3 | 166.67 ms |
| Eighth | 1/2 | 250 ms |
| Quarter triplet | 2/3 | 333.33 ms |
| Dotted eighth | 3/4 | 375 ms |
| Quarter | 1 | 500 ms |
| Dotted quarter | 1½ | 750 ms |
| Half | 2 | 1000 ms |

**Feedback** (0–95%) controls repeat level. At zero you get one echo.
**Low pass** (200–20,000 Hz) filters the first echo and every repeat. Try
3500 Hz and 45% feedback to keep echoes behind the original. **Ping pong**
sends the stereo average to the left first and swaps sides on each repeat;
opposite-polarity inputs can cancel. Leave it off for independent channels.

## Chorus, flanger and phaser

**Rate** sets sweep speed and **Depth** sets excursion. **Stereo** offsets
the right sweep by up to half a cycle; at 0% both sides move together.
Negative **Feedback** reverses the returning signal's polarity.

| Effect | Controls | Try |
| --- | --- | --- |
| Chorus | 0.05–8 Hz, 8–35 ms delay, ±80% feedback | Two slightly different moving voices per side. Try 0.4 Hz and 25% depth on sustained chords. |
| Flanger | 0.02–10 Hz, 0.2–10 ms delay, ±95% feedback | For a slow moving comb, use 2 ms delay, 0.1 Hz rate and 50% mix. Change feedback sign to shift the resonances. |
| Phaser | 0.02–10 Hz, 80–4000 Hz center, ±90% feedback | Six all-pass stages sweep around the center frequency. Start at 50% mix: cancellation with the original makes the notches audible. |

## Host notes

Each `rizz_dsp` module exposes `params()` and `create()`. The engine supplies
Delay's `bpm` slot (index 7, 20–999, default 120). Sync rounds to the nearest
sample and supports a half note at 20 BPM (6 seconds). Delay and reverb
retime by crossfading read heads for 30 ms. Edits during a crossfade are
coalesced; the latest target takes effect after the current fade.

All five processors report zero compensation latency. Their musical delays
are part of the effect. Call `set_sample_rate` off the audio thread before
rendering. `reset` invalidates the histories, clears filter state and returns
modulation to its deterministic starting phase. Processing and reset reuse
the prepared storage.
