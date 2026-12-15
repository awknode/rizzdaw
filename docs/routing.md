# Routing recipes

Select a source track and open **Mixer → + Return → Recipes · selected
track**. Pick a setup. One undo removes the entire change, including a new
bus, its devices and the connections. Adjust the result with the same
send, duck and device controls as a hand-built mix.

For the two duck recipes, select the kick. The mixer looks for whole words
in source track names, ignoring case: **Bass** or **Sub** for either recipe,
plus **Pad** or **Pads** for Ghost kick pump. For other names, or to target
only some tracks, list them explicitly in a CLI recipe. The mixer previews
the trigger and each matching target before applying either duck. Check
the numbered list, especially for repeated track names. **Mute trigger and
apply** also silences the trigger's post-fader sends. Use a separate kick
track for that recipe.

## Drum bus · `drum_bus`

```text
Kick ─┐
Snare ┴─→ Drum bus [Compressor] → master
```

Route the selection through a Group with a gentle 2:1 compressor. Its
15 ms attack lets the initial hit through. If a track already feeds a
group, disconnect that output before changing its destination.

## Parallel crush · `parallel_crush`

```text
Kit ┬─→ fader ───────────────────────────────────→ master
    └─→ Pre −12 dB → Return [Saturation → Squash] → master
```

Bring up the Return to add grit under the original. The send taps the
signal **before** the source fader, so pulling that fader down leaves the
crushed layer audible. Lower the send or the Return to change that layer.

## Filtered reverb · `reverb_return`

```text
Pad → fader ┬────────────────────────────────────────────────→ master
            └─→ Post −15 dB → Return [Reverb → EQ high-pass] → master
```

The reverb is fully wet. Its Equalizer removes low end below 250 Hz from
the tail. The send follows the source fader. This recipe and Parallel
crush append a send and preserve existing slots. Free a slot first if
the strip already has eight sends.

## Ghost kick pump · `ghost_kick_pump`

```text
Ghost kick ┬─→ mute → silence
           └─→ Pre key ┬··→ Bass duck → master
                       └··→ Pad duck  → master
```

Arrange a dedicated kick on all four beats, or on beats 1 and 3 for a
half-time pulse. Select that track. This recipe **mutes the selected
trigger** and takes a pre-fader key for 12 dB of ducking. Its pulse follows
the clips, so moving a kick changes the pocket. Remove any pre-fader
sends on the trigger first to keep it out of the Returns.

## Kick / bass duck · `kick_bass_duck`

```text
Kick → fader ┬─────────→ master
             └─ Post key ··→ Bass duck → master
```

Use an audible kick for 9 dB of ducking. The key follows the kick fader
and mute. Both duck recipes start with 1 ms attack and 40 ms release.
If a target already has a duck source, clear it first.

## CLI

Save this as `routing.json`. Use the names in your project or UUIDs from
`inspect`. The first item in a duck recipe is the trigger. All other items
are targets. Bus and Return recipes connect every listed track to one new
destination.

```json
{"version":1,"actions":[
  {"op":"routing_recipe","name":"drum_bus","tracks":["Kick","Snare"]},
  {"op":"routing_recipe","name":"reverb_return","tracks":["Pad"]},
  {"op":"routing_recipe","name":"ghost_kick_pump","tracks":["Ghost","Bass","Pad"]}
]}
```

```sh
rizzdaw-cli plan Song.rizz routing.json
rizzdaw-cli apply Song.rizz routing.json Mixed.rizz
rizzdaw-cli listen Mixed.rizz
```

Each setup takes up to 32 distinct source tracks. Expanded edits count
toward the 128-action budget. If a selector is ambiguous, a route would
cycle, or a slot limit is exceeded, the operation fails before publishing
any output. Use a new filename for each successful `apply`.
