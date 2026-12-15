# Styles · start with a song

**NL1 development preview.** A style builds a project with named parts and
sections. Choose a [Forge preset](forge.md) instead if you only want to
change the sound on one track.

## From Files

Save your current project. In **Files**, choose **Styles**. Use **Tab** to
focus a row without activating it. Both starters need the matching
`rizzdaw-cli` beside the desktop app.

| Row | Style ID | Desktop starting point |
| --- | --- | --- |
| **Glass Orchard** | `minimal` | 8 bars, D minor, 114 BPM, seed 7 |
| **Dubstep · Pressure Lock** | `dubstep` | 64 bars, F minor, 140 BPM, seed 7 |

Press **Space** to hear up to ten seconds in the starter's own key and
tempo. Glass Orchard starts at bar 1 and Pressure Lock at bar 25. Press
**Space** again to stop. **Click** or **Enter** creates a song in a fresh folder
under **Style songs**. Wait for creation to finish before editing. If the
current project changed, follow the reported path to open the result.
See [Files](inspire-browser.md) for the other browser actions.

## Find the pulse in Pressure Lock

Pressure Lock is the G1 dubstep starter. Try this on the full song:

* **Bars 17–24:** follow the snare roll and rising noise. Count the last
  three sixteenth notes of space in the roll.
* **Bars 25–28:** tap quarter notes. The `bass` part moves once, twice,
  three times and four times per beat, changing speed **each bar**. Listen
  for the separate `sub` entering with the kick.
* **Bars 29–30:** now the speed changes **each beat**. Follow the switch
  between triplets and sixteenths. Inspect **Mod → LFO 1 → Rate pattern**
  on a trusted editable copy. Selecting a fixed **Wobble Rate** replaces it.
* **Bars 57–64:** compare the second drop with the first. The lead returns
  and the six-bar bass pattern starts this section on its third line.

See the [pack notes](../examples/styles/dubstep/README.md) for all six
sections and the [modulation guide](modulation.md) to make your own phrase.

## Create another take from the command line

Use a new output directory each time. `style list` returns `styles[]` with
`id`, `name`, `bpm` and `keys`. Use an ID from that build. A preset's genre
tag doesn't install a style.

```sh
rizzdaw-cli style list
rizzdaw-cli new-song --style minimal --key Dm --bars 8 --seed 7 --out Orchard
rizzdaw-cli new-song --style dubstep --key Fm --bars 64 --seed 7 --out Pressure
rizzdaw-cli inspect Pressure/Song.rizz
```

Keep `Song.rizz` and its media together. For a variation try
`rizzdaw-cli style dubstep --out Take --key Em --seed 8`. To inspect a
pack on disk from this checkout, run `rizzdaw-cli style --check examples/styles/dubstep`
or `rizzdaw-cli style --generate examples/styles/dubstep --seed 7`. The
latter reports a plan. Neither command installs the directory.

For a Dubstep section edit, run `rizzdaw-cli actions`. Find the entry in
`actions[]` with `op` equal to `style` and read `fields.roles`. To include
only certain parts, put `roles` on the action alongside `style`, `section`,
`at_bar` and `bars`. The `minimal` style requires existing synth media and
doesn't accept `roles`. See the
[agent guide](agent-guide.md) for planning and applying edits. Then
[measure the same bars](listen.md) before comparing takes.
