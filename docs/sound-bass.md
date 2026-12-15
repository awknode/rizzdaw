# Bass motion

**NL1 development preview.** Loop two bars with drums and a sustained
[Forge](forge.md) note. Save headroom first. Compare
the chain on and off at matched loudness; use the track fader for the final
balance. The factory settings below are starting points.

For a quick comparison, search **Files** for **Canal Teeth**. Focus the
chain with **Tab** and press **Space** to hear it on a generated Prism note
at the project tempo. Repeat with **Cross Hatch**. Count two sweeps per
beat, then three. **Click** or **Enter** inserts the chain on the selected
track. If your instrument already has a
[rate pattern](modulation.md), try the filter on a steady note first so
you can tell which rhythm comes from the insert.

## Squash

On **Global**, start at zero **Depth**, then raise it until the tail stays
audible between hits. Use **Low**, **Mid** and **High** to check each band.
Positive meter values mean lift, negative values mean attenuation. Solo each
band to locate harshness and bypass it to compare. Time scales the response of
all bands. **Riverbed** trims the lows before limiting; **Quartz Steps** tames
the top of a five-bit signal; **Cinder Halo** blends two kinds of grain before
a slower dynamics stage.

## Shaper

The transfer preview plots input against the driven nonlinear stage before DC
filtering and the dry blend. Increase Drive to reach the bend sooner. Bias
changes the asymmetric curve. **Slate Punch** clips peaks before a gentle
quarter-note dip. **Slipstream** folds the signal before a moving notch.

## Crush

Bits changes the height of the staircase; Rate controls how often samples are
held. Reduce Jitter to make repeated edges steadier. **Paper Rotor** filters
the reduced-rate signal and adds a long dip. **Latch Gate** cuts eighth-note
holes before adding grit.

## Auto Filter

Set the base cutoff on **Filter**. Compare **LFO** for a repeating sweep
with **Follower** for a response to the incoming sound.
**Split Reed** puts a vowel before asymmetric shaping. **Ink Bloom** switches
off the cyclic sweep so the input envelope opens the filter. The trace uses
logarithmic frequency; the reference line shows the base cutoff.

## Pump

**Under Current** delays the quarter-note dip by eight percent of a beat and
widens the recovery. Offset moves the dip later; Depth zero restores unity.
Start on **Motion**. The graph shows the target before smoothing. On
**Custom**, open **Points 1–8** and **Tension 1–8**. Each point starts one
sixteenth of a beat; its tension bends the segment into the next point.

Live traces, band levels and playheads require a reading from the audio host.
An unavailable reading is not a measurement of silence. To check a saved
mix, compare [Listen](listen.md) readings on the same bars. A timed Pump
curve can dip between kicks too. Check the kick positions before assuming
the sound is following the drums.
