# Wobble and riser recipes

Save either example as `design.json` beside a project, then run:

```sh
rizzdaw-cli plan Song.rizz design.json
rizzdaw-cli apply Song.rizz design.json Designed.rizz
rizzdaw-cli inspect Designed.rizz
```

`plan` checks the edits without writing audio. Use a fresh output name for
`apply`. Keep any new `Forge-…` folder with the song. Attached WAVs, riser
sources, rolls and compatibility prints share a 64 MiB recipe limit. A late
rise can cost more than an early one: the Forge print starts at project zero.

## Change the wobble once per beat

Use a track UUID or unique name. Try this on a sustained bass note:

```json
{"version":1,"actions":[
  {"op":"wobble","track":"Bass","pattern":["1/4","1/8","1/8T","1/16"],
   "step":"1/4","depth":0.2,"vowel":false,"bars":[2,4]}
]}
```

Bar 2 starts with one cycle per beat, then two, three and four. The pattern
repeats through bar 4. Bars are positive, one-based and inclusive. Omit
`bars` for continuous modulation from project zero. A window starts step one
at its first rounded transport frame; the first frame of bar 5 receives no
offset. Existing filter memory and parameter smoothing can ring across that
edge. For rate measurements use a complete interior bar: the first spectral
windows also hear audio from before the change.

- Supply 1–32 rates. Use `1/1` through `1/64` (powers of two), optionally
  suffixed `T` for triplet or `D` for dotted. `hold` freezes phase; include
  at least one running rate. `step` is a division, default `1/4`.
- `depth` is a positive fraction of full parameter travel up to 1 (default
  0.7). This adds a sine source in a free track modulation slot. Other
  modulation still adds in, so start low on an already moving patch.
- On an enabled Forge track this moves filter 1 cutoff. Use an active filter.
  `vowel:true` also scans oscillator 1's table. For a first conversion, put
  `forge` before `wobble` on an editable MIDI track. A saved Forge instrument
  is reprinted from its checked score; its patch remains intact.
- Otherwise a new Auto Filter uses low-pass mode, or formant mode with
  `vowel:true`. Its mix switches to dry outside the requested bars. One
  existing enabled Auto Filter is reused with its own settings and mix
  lane. For vowel motion it must already be in formant mode. Multiple
  filters, a disabled filter or a completely dry range are rejected.

## Build into a drop

```json
{"version":1,"actions":[
  {"op":"riser","at_bar":5,"bars":8,"style":"both","to":"drop","snare_roll":true},
  {"op":"tempo","bpm":140}
]}
```

`FX Rise 5` starts on bar 5 and runs up to bar 13. `to:"drop"` describes
that endpoint; it doesn't search for a marker. Choose `noise` for a swept
noise table, `pitch` for ascending notes with glide or `both` for a pitched
voice plus noise. Cutoff, primary oscillator level and table position ramp
from the first tick to the last tick before the drop. The optional
`Snare Build 5` uses four-bar K8 clips with a denser final roll. The rise
allows 1–64 bars; a snare build requires 4 or 8. Choose a different start
if a generated track name already exists. Set the final tempo in the same
recipe so the rendered drum audio matches the grid.

For custom envelopes, [automation generators](agent-modulation.md) accept
`"period":"span"` on `ramp_up` and `ramp_down`. This creates exactly two
linear points at `from_tick` and `to_tick`, both inclusive. For example,
append this action to the recipe above to narrow its sweep:

```json
{"op":"automate","track":"FX Rise 5","target":"forge:filter1.cutoff",
 "generator":{"shape":"ramp_up","period":"span","from_tick":15360,
              "to_tick":46079,"min":300,"max":9000}}
```
