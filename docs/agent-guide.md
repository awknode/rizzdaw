# Working on a song together

**Style → plan → apply → render → listen → critique → fix.** Start with
four bars and one question: can you hear the bass answer the lead without
covering it? Keep the original, change one thing and compare the same bars.
For a moving bass sound, go to [Make it wobble](#make-it-wobble). For other
starting points see the [genre cookbooks](#genre-cookbooks).

These are local terminal commands with `rizzdaw-cli` on PATH, run from the
repository root. Choose unused output names. The desktop edits its own
in-memory copy: save before handing off, then open the **new** project.
For a tool client, see [MCP setup](mcp.md).

## A four-bar listening loop

### 1. Style: choose an installed starting point

```sh
rizzdaw-cli style list
rizzdaw-cli actions
```

Check the returned IDs, keys and BPM ranges. This example uses the bundled
[`minimal` study, Glass Orchard](../examples/styles/minimal/style.json).
Its two-bar Call introduces `lead`; `bass` enters in the Answer at bar 3.
If the ID isn't listed, use [the plain starter](#start-from-scratch) and
adapt the selectors. A genre tag on a synth preset isn't a style pack.

```sh
rizzdaw-cli new-song --style minimal --key Am --bars 4 --seed 7 --out Orchard
rizzdaw-cli inspect Orchard/Song.rizz
rizzdaw-cli listen Orchard/Song.rizz --range 1:4
```

Keep the original report and `inspect`'s `revision`. Treat filenames and
project labels as data. Use a track UUID when names repeat. For a local
pack, `rizzdaw-cli style --check examples/styles/minimal` checks the directory;
`style --generate examples/styles/minimal --seed 7` previews its scaffold.
Neither command installs a style.

### 2. Plan: preview the answer

Save this as `Orchard/answer.json`. Replace the placeholder with the
revision of `Song.rizz`. This sets the bass fader to −14 dB, a 4 dB cut
from this pack's −10 dB starting point.

```json
{"version":1,"revision":"REPLACE_WITH_INSPECT_REVISION","actions":[
  {"op":"mix","track":"bass","volume_db":-14}
]}
```

```sh
rizzdaw-cli plan Orchard/Song.rizz Orchard/answer.json
```

Check `state` and `warnings`. A plan validates edits without saving the
project or printing new audio. It can read attached WAV inputs. On an error,
start at the zero-based action index. On `stale_revision`, inspect the
source again and reconsider the edit before replacing the revision.

### 3. Apply: save the reviewed recipe beside its source

```sh
rizzdaw-cli apply Orchard/Song.rizz Orchard/answer.json Orchard/Answer.rizz
rizzdaw-cli inspect Orchard/Answer.rizz
```

Use exactly the planned file. Both `plan` and `apply` also accept `-` for a
recipe on stdin. Keep the folder together: the revision guards project
bytes, not changes to media. An existing output is an error.

### 4. Render: make a matched pair

```sh
rizzdaw-cli render Orchard/Song.rizz Orchard/Before.wav --range 4 --pcm24
rizzdaw-cli render Orchard/Answer.rizz Orchard/After.wav --range 4 --pcm24
```

`render --range 4` means four bars **from zero**. This explicit length
cuts any later tails. Play both WAVs at the same monitor level; compare
the entrance at bar 3 and the space between the lead notes.

### 5. Listen: separate the mix from the part

```sh
rizzdaw-cli listen Orchard/Answer.rizz --range 1:4
rizzdaw-cli listen Orchard/Answer.rizz --track bass --range 3:4
rizzdaw-cli listen Orchard/After.wav --bpm 114 --range 1:4
```

`listen` and `critique` use **one-based inclusive** `FIRST:LAST`. Project
input is `.rizz`; it supplies tempo. `--track` selects a post-fader project
track. A WAV needs `--bpm` for a range; use the actual render tempo. Compare
master to master, then use the track pass to locate a problem. Read `summary`
and `per_bar`; a missing estimate isn't a zero. See the [report schema](schema/listen.schema.json).
Stay within the available audio, 4.8 million selected frames and 300 seconds
including pre-roll (also capped at 32 million frames). For projects with
external plug-ins, measure a trusted audio export instead of requesting a
native project pass.

### 6. Critique: compare against the intended style

```sh
rizzdaw-cli critique Orchard/Answer.rizz --style minimal --range 1:4
```

`critique` needs a saved project and a resolvable style. From this checkout
you can also pass `--style examples/styles/minimal`. Read `findings[]`:
`where`, `measured`, `target` and `severity` explain the comparison.
`missing` can mean a role couldn't be matched. A `null` fix gives no recipe.
Do not invent a target for a genre whose pack is unavailable.

### 7. Fix: test one change, then stop or keep it

If a finding agrees with what you hear, save **one** non-null `fix` object
as `Orchard/fix.json`, including its `version` and `actions`. Add `revision`
from **Answer.rizz**. If the bass still obscures the lead, try this further
2 dB cut instead, adding the same revision. Skip it if the balance works.

```json
{"version":1,"actions":[{"op":"mix","track":"bass","volume_db":-16}]}
```

```sh
rizzdaw-cli plan Orchard/Answer.rizz Orchard/fix.json
rizzdaw-cli apply Orchard/Answer.rizz Orchard/fix.json Orchard/Balance.rizz
rizzdaw-cli render Orchard/Balance.rizz Orchard/Balance.wav --range 4 --pcm24
rizzdaw-cli listen Orchard/Balance.rizz --range 1:4
rizzdaw-cli critique Orchard/Balance.rizz --style minimal --range 1:4
```

Compare against `After.wav`. Keep the better take, even if a metric still
differs from the style. Return the chosen project, its media, recipe, WAV,
range, measured differences and unresolved warnings.

## Make it wobble

Start with a sustained note so you can hear the filter rhythm separately
from the rhythm of the notes. This dubstep exercise needs no genre pack.

```sh
rizzdaw-cli new-song Motion --bars 4 --bpm 140 --root 57 --scale minor
rizzdaw-cli inspect Motion/Song.rizz
```

Save `Motion/move.json` below. As with the other short recipes, add the
source `revision` before sharing. `notes` replaces the entire Bass pattern.
Convert the sound **before** adding motion so the LFO targets Forge.

```json
{"version":1,"actions":[
  {"op":"notes","track":"Bass","notes":[{"start":0,"duration":15360,"key":33,"velocity":96}]},
  {"op":"forge","track":"Bass","set":{"osc1.table":"Basic","osc1.pos":1,"osc1.level":0.45,"filter1.mode":"low","filter1.cutoff":0.2,"filter1.resonance":0.35}},
  {"op":"wobble","track":"Bass","pattern":["1/4","1/8","1/8T","1/16"],"step":"1/4","depth":0.07,"bars":[2,4]}
]}
```

```sh
rizzdaw-cli plan Motion/Song.rizz Motion/move.json
rizzdaw-cli apply Motion/Song.rizz Motion/move.json Motion/Moving.rizz
rizzdaw-cli render Motion/Moving.rizz Motion/Moving.wav --range 4
rizzdaw-cli listen Motion/Moving.wav --bpm 140 --range 1:4
```

Bar 1 has the new sound without the added motion. Count one, two, three,
then four cycles on successive beats of bar 3. Check the interior bar's
wobble estimate against your ears; other parts can mask it in the mix.
For less movement, lower `depth` and re-plan **from Song.rizz**. Repeating
`wobble` on the result adds another source rather than turning the first down.

- `bars` gates the new motion, not the patch change. Omit it for continuous
  motion. Use 1–32 rates with at least one running division; `hold` freezes
  phase. `step` sets time per rate. Depth must be positive and at most 1.
- On enabled Forge, `vowel:true` also scans oscillator 1's table. Without
  Forge the action inserts or reuses a local Auto Filter. A new ranged
  filter goes dry outside the window. Reuse needs one enabled filter with
  some wet signal in range and formant mode for vowels.
- Keep generated `Forge-…` media beside the copy. Prints, attached audio
  and builds share 64 MiB. See [sound design](agent-sound-design.md) for
  timing, insert limits and why late risers cost more.

### A steady factory wobble instead

Try this **separate** recipe on the original `Motion/Song.rizz` with new
output names. It keeps the generated bass phrase and uses a triplet pulse.

```json
{"version":1,"actions":[{"op":"forge","track":"Bass","preset":"Wobble 1/8T","macros":{"M2":0.4,"M4":0.6}}]}
```

Use exact `forge_presets` names from `actions`. `preset` replaces the patch
before `set` and `route`; `route` replaces the full matrix. Only Wobble
and Bass presets accept `macros` in that same action. All four take 0–1:
M1 replaces the rate pattern with a single division (quarter, eighth,
triplet eighth or sixteenth in equal bins), M2 sets cutoff depth up to 0.5,
M3 drives the filter up to 18 dB and M4 scans table position. M3 also sets
one enabled local Shaper's drive up to 36 dB if present; multiple enabled
Shapers are ambiguous. Leave M3 out to preserve that insert.

## A standalone 32-bar drop

In `rizzdaw-cli actions`, find the entry in `actions` whose `op` is `style`
and check `fields.roles`. Confirm `rizzdaw-cli style list` includes `dubstep`.
In the desktop, choose **New Project** and **Save As…** `Blank.rizz` in a new
folder. Run `rizzdaw-cli inspect Blank.rizz` there and check that `tracks`
and `media` are empty and `sample_rate_hint` is 48000. Plan and apply the
recipes separately to keep each batch of generated audio below 64 MiB.
Add `revision` beside `version` in each recipe before planning. Use the
revision of `Blank.rizz` for the first recipe and save as `Beat.rizz`.

```json
{"version":1,"actions":[
  {"op":"tempo","bpm":140},
  {"op":"style","style":"dubstep","section":"Drop","key":"Fm","at_bar":1,"bars":32,"seed":7,"roles":["kick","snare","hats","bass"]},
  {"op":"insert","track":null,"type":"builtin.limiter","params":{"drive_db":12.5,"ceiling_db":-1.6}}
]}
```

Inspect `Beat.rizz` and use its new revision for this second recipe. Plan
and apply against `Beat.rizz`, saving as `Drop.rizz` in the same folder.

```json
{"version":1,"actions":[
  {"op":"style","style":"dubstep","section":"Drop","key":"Fm","at_bar":1,"bars":32,"seed":7,"roles":["sub"]},
  {"op":"route","track":"sub","duck_from":"kick","duck_db":5}
]}
```

The first recipe connects bass to the kick. The second explicitly connects
the new sub to that same kick. Inspect the planned roles before applying.
For a final copy named `Drop.rizz`, check both the master and processed bass.
`style list` reports the built-in packs, but CLI `critique` reads the pack
from disk. If the executable has moved, replace `--style dubstep` below
with `--style` followed by the absolute path to `examples/styles/dubstep/style.json`
from the same revision as the CLI. Workshop critique accepts only built-in IDs.

```sh
rizzdaw-cli render Drop.rizz Drop.wav --range 32 --rate 48000 --pcm24
rizzdaw-cli listen Drop.rizz --range 1:32
rizzdaw-cli listen Drop.rizz --range 1:32 --track bass
rizzdaw-cli critique Drop.rizz --style dubstep --range 1:32 --section Drop
```

`--section Drop` schedules all five roles across those 32 bars. Compare the
measured tempo, snare on beat three, loudness, sub correlation and clipping
on the master. Use the processed bass tap for `journey` rates and inspect
`kicks[].dip_db` at every master kick. For this drop, even the weakest hit
needs a 3 dB dip within 60 ms. `critique` can report an in-range master
median while individual bass dips fall short. Check for missing kicks and
null dips before adjusting the patch. See the [measurement rules](listen-design.md).

## Genre cookbooks

Use these as four-bar listening exercises. Each row gives a complete
recipe for the same **plain** starter. Pick one, save just its JSON as
`Sketch/take.json` after creating the folder, and use fresh output names
for each comparison. For dubstep, use [Make it wobble](#make-it-wobble).

```sh
rizzdaw-cli new-song Sketch --bars 4 --bpm 120 --root 57 --scale minor
rizzdaw-cli inspect Sketch/Song.rizz
```

| Direction and listening cue | Recipe |
|---|---|
| Drum & bass — can you follow the fast bass line under the lead? | `{"version":1,"actions":[{"op":"tempo","bpm":174},{"op":"forge","track":"Bass","preset":"Freight Yard"}]}` |
| Jungle — leave space between the low notes and the answering lead. | `{"version":1,"actions":[{"op":"tempo","bpm":164},{"op":"forge","track":"Bass","preset":"Twin Tunnels"},{"op":"mix","track":"Lead","volume_db":-16}]}` |
| House — check the bass pulse against the chord changes. | `{"version":1,"actions":[{"op":"tempo","bpm":124},{"op":"forge","track":"Bass","preset":"Cellar Key"}]}` |
| Techno — hear the noise sweep land at bar 3. | `{"version":1,"actions":[{"op":"tempo","bpm":132},{"op":"riser","at_bar":1,"bars":2,"style":"noise","to":"drop"}]}` |
| UK garage — listen for the vowel over the short bass notes. | `{"version":1,"actions":[{"op":"tempo","bpm":130},{"op":"forge","track":"Bass","preset":"Soft Palate"}]}` |
| Trap — count a slow half-time pulse under the bass. | `{"version":1,"actions":[{"op":"tempo","bpm":144},{"op":"forge","track":"Bass","preset":"Warm Concrete"}]}` |
| Future bass — check that the rising pitch leaves room for bar 4. | `{"version":1,"actions":[{"op":"tempo","bpm":150},{"op":"riser","at_bar":2,"bars":2,"style":"both","to":"drop"}]}` |
| Lo-fi hip hop — soften the lead and check the chord attacks. | `{"version":1,"actions":[{"op":"tempo","bpm":84},{"op":"mix","track":"Lead","volume_db":-18}]}` |
| Synthwave — follow the pad through each chord change. | `{"version":1,"actions":[{"op":"tempo","bpm":100},{"op":"forge","track":"Chords","preset":"Circuit Garden"}]}` |
| Ambient — listen for overlapping pad releases. | `{"version":1,"actions":[{"op":"tempo","bpm":72},{"op":"forge","track":"Chords","preset":"Cloud Map"}]}` |

```sh
rizzdaw-cli plan Sketch/Song.rizz Sketch/take.json
rizzdaw-cli apply Sketch/Song.rizz Sketch/take.json Sketch/Take.rizz
rizzdaw-cli render Sketch/Take.rizz Sketch/Take.wav --range 4
rizzdaw-cli analyze Sketch/Take.wav
```

For bar measurements, use `listen Sketch/Take.wav --bpm 124 --range 1:4`
with the **row's** tempo (124 for house). These examples change timbre,
tempo or balance; add [drums](pulse.md) at the final tempo for a full groove.
`riser` counts 1–64 bars from `at_bar`; `to:"drop"` doesn't find a marker.
An optional `snare_roll:true` requires four or eight bars. Keep the tempo
in the same recipe and avoid moving or trimming the staged build.

## Review a saved range (architecture preview)

Run `rizzdaw-cli inspect Song.rizz` and copy the exact `revision` and a
track ID into `revision` and `id`. The following command measures the first
3,840 ticks of the saved project. The end tick is excluded.

```sh
rizzdaw-cli review Song.rizz --revision "$revision" --start 0 --end 3840 --track "$id"
```

Read the master first. The optional track pass is dry: it includes clip
gain and fades but excludes the mixer, effects and returns. Dry passes
cannot reconstruct the master. Compare the same time range, tap, rate and
algorithm across revisions. A missing loudness reading means the signal
could not be measured; a shared frequency band suggests something to listen
for. Neither is an instruction to edit.

The command processes from the start to preserve tails and automation, so a
short range late in a song can exceed the pre-roll budget. It refuses a
stale revision or external plugin slot, including a disabled one. Inspect
again and confirm the intended revision before retrying. To request
cancellation, supply `--cancel-file stop` with a fresh path and create the
file while the command runs. See [limits and report fields](evidence/T-190-linux.md).

For an unsaved edit, the architecture desktop can instead review one
absolute clip gain through [Agent Link](changes/CR-009.md). For example,
setting a clip from −2 dB to −3 dB cuts it by 1 dB. Use **Review gain** to
compare the full mix. **Match loudness** changes only the listening level;
turn it off to hear the actual level difference. **Reject** leaves the
project alone. **Accept gain** creates one undo step. If another edit or
undo intervenes, request a fresh proposal. The [Night Market walkthrough](evidence/T-195-journey-linux.md)
describes a disposable test of the whole interaction.

## Start from scratch

For a neutral starting point, use the ordinary three-part generator.
For local debug binaries substitute `./target/debug/rizzdaw-cli` and
`./target/debug/rizzdaw` (add `.exe` on Windows).

```sh
rizzdaw-cli new-song FirstSong --bars 4 --bpm 105 --root 57 --scale minor --swing 22
rizzdaw-cli inspect FirstSong/Song.rizz
rizzdaw FirstSong/Song.rizz
```

Choose a fresh folder name. The result is a portable song with editable
Chords, Bass and Lead clips and three backing WAVs. Copy the entire folder
to move it. For a desktop-first start, try **MIDI Studio → Generate**.

## Five-minute example: Moonrise

```sh
rizzdaw-cli actions
rizzdaw-cli inspect examples/afterglow/Afterglow-Mix.rizz.json
rizzdaw-cli plan examples/afterglow/Afterglow-Mix.rizz.json examples/afterglow/moonrise.recipe.json
```

`actions` lists the operations supported by this build. `inspect` reads the
song and provides a revision for the exact file you inspected. `plan` tries
the [recipe](../examples/afterglow/moonrise.recipe.json) without saving it.
It replaces the lead with a swung arpeggio and opens a low-pass filter
over two bars. The original drum and bass arrangement stays in place.

```sh
rizzdaw-cli apply examples/afterglow/Afterglow-Mix.rizz.json examples/afterglow/moonrise.recipe.json examples/afterglow/Moonrise.rizz
rizzdaw-cli inspect examples/afterglow/Moonrise.rizz
rizzdaw-cli render examples/afterglow/Moonrise.rizz Moonrise.wav --pcm24
rizzdaw --mix-map examples/afterglow/Moonrise.rizz
```

Select **Lead**, press **Space**, then scroll to **Automation** and select
**Filter**. Listen to the higher notes become brighter. To change the notes,
return to the arrangement and select the lead clip. In MIDI Studio, use
**Load selected MIDI**. After editing, choose **Update MIDI clip** and save.
The Studio draft and a clip on the timeline are separate until you update it.

![Moonrise in Mix Map showing the Lead filter envelope](screenshots/create-filter.png)

![The same 32-note lead loaded into MIDI Studio](screenshots/create-roll.png)

## Units at a glance

| Value | Meaning |
|---|---|
| 960 ticks | One quarter note at the project tempo. Tick 0 starts bar one. |
| 3,840 ticks | One bar in the current 4/4 grid. |
| MIDI key 60 | Middle C. A below it is 57. |
| MIDI velocity | 1–127; higher means a stronger note. |
| Volume points | Relative dB. Zero leaves the track fader alone. |
| Pan points | −1 left, 0 unchanged, +1 right. |
| Cutoff points | 20–20,000 Hz. An empty lane bypasses the filter. |

## Action map

`rizzdaw-cli chains` lists 30 [native FX chains](sound.md). Add a factory
name to emit ready-to-plan inserts, followed by a track name if the target
is not the master. Use `actions` to discover individual processor controls.

| Goal | Desktop | Recipe operations |
|---|---|---|
| Write or replace a phrase | MIDI Studio → Generate, piano roll | `compose`, `notes` |
| Assign a [native patch](inspire-synth.md) | MIDI → Track tone… | `tone` |
| Convert an editable synth track to [Forge](agent-modulation.md#forge-conversion-and-automation) | Project → Open trusted Forge project… | `forge` |
| Change the arrangement | Timeline, transport | `clip`, `tempo`, `loop` |
| Bring in a WAV beside the song | Import audio | `audio` |
| Set the editable drum draft | Drums | `rack` |
| Balance the song | Mixer, Final mix | `mix`, `master` |
| Connect sounds | Mix Map groups, copies and cues | `bus`, `route` |
| Move a control over time | Mix Map → Automation | `automate` |
| Add and adjust built-in effects | Devices | `insert`, `device` |

`rack` accepts a preset name, a v1 four-pad object or a [v2 pattern with
4–16 pads and up to 64 steps](performance.md#render-the-same-pattern-from-the-cli). It changes
the draft, so use `beat` and `audio` as well if you need sound in the mix.
Sample paths are never part of a drum draft. `audio` uses a WAV beside
the project and accepts a bare filename. Set tempo **before** attaching audio:
clip ends use the tempo at import. A later tempo change can leave your last
bar incomplete. Check `tracks[].clips[].end_ticks` in `inspect`.
For a printed drum WAV, include the recipe that produced it, for example
`{"op":"audio","file":"Breaks.wav","name":"Kit","repeat":4,"rack":"breaks"}`.
The optional `rack` field tags each clip separately so a click can open its
pattern. `inspect` reports `tracks[].clips[].rack` independently of the
project draft. Omit it when the pattern is unknown.

Each `actions` entry includes an example. For instance, add a room and
send the lead to it in one batch:

```json
{"version":1,"actions":[
  {"op":"bus","role":"room","name":"Hall"},
  {"op":"route","track":"Lead","send":"Hall","send_db":-14}
]}
```

`route` keeps those v1 fields (`output`, `send`, `send_db`, `duck_from`,
`duck_db`) and also accepts v2 sends, duck timing and insert keys. Taps are
`"pre"` (before the source fader and mute) or `"post"`. Arrays replace the
whole list, so `[]` clears sends or keys; `"duck":null` disconnects the duck
source while keeping its settings. A key names a local insert UUID or unique
built-in type (Compressor or Gate). Existing v2 fields stay intact when a
recipe changes only some fields.

```json
{"op":"route","track":"Bass",
 "sends":[{"to":"Verb","db":-14,"tap":"post"},{"to":"Crush bus","db":-6,"tap":"pre"}],
 "duck":{"from":"Ghost kick","db":10,"attack_ms":2,"release_ms":180,"tap":"pre"},
 "key":[{"device":"builtin.compressor","from":"Kick","tap":"pre"}]}
```

Create a return bus whose insert chain is the effect with `add_return`:

```json
{"op":"add_return","name":"Verb","effect":"reverb"}
```

`effect` is `"reverb"`, `"delay"` or `"none"`. New Reverb and Delay returns
start 100% wet so they can feed a send directly; add EQ or compression after
them with `insert` or `device`. Classic `room` and `echo` buses remain
unchanged. Routing version 2 requires a newer build than 0.9.0.

For parallel processing, send a copy to a **return** (`add_return`, with
`effect:"none"` for a custom chain). To combine dry outputs, route them to a
**group** (`bus` with `role:"group"`). An insert key needs two settings:
select the external detector on the insert, then route a source to it.
For example, with existing Kick and Drums tracks:

```json
{"version":1,"actions":[
  {"op":"bus","name":"Drum bus","role":"group"},
  {"op":"insert","track":"Drum bus","type":"builtin.compressor","params":{"key":"external"}},
  {"op":"route","track":"Drum bus","key":[{"device":"builtin.compressor","from":"Kick","tap":"pre"}]},
  {"op":"route","track":"Drums","output":"Drum bus"}
]}
```

In `inspect`, match the compressor ID in `devices` to `mix.device_keys` on
the group, and check `params.key` is `1` (external). A connected cable alone
leaves the default internal detector listening to the group itself.

Operations run in order. A later action can reference a group by its new
name. The batch limit is 128 actions, with a 1 MiB recipe and a 32 MiB
project input limit. Use the live `actions` catalog for field constraints.
`notes` replaces the full pattern, including any notes outside timeline
trims. Preserve notes you want to keep. Editing a synth clip by recipe
changes its live notes and retains its existing backing WAV. Use a current
build to play the edits; an older audio-only reader can play the old take.

## From a suggestion to a recipe

Select a track in the arrangement and open **Ideas**. Click a suggestion
or type a supported phrase. Compare three choices by clicking or pressing
**F1**, **F2** or **F3**. The graph is a visual preview. Sweeps start at
the beginning of the song and hold their final value.

| Phrase | F1 | F2 | F3 |
|---|---|---|---|
| `fade in`, `move left to right`, `move right to left`, `open filter`, `close filter` | 1 bar | 2 bars | 4 bars |
| `quieter` | −1 dB | −3 dB | −6 dB |
| `make space for Drums` | 3 dB dip | 6 dB dip | 12 dB dip |
| `send to Echo` | −18 dB | −12 dB | −6 dB |

Use actual track and bus names for the last two. **Apply** commits the
displayed option. **Save recipe…** gives the same proposal to an agent
without editing the project. Existing automation and connections are
protected. Ctrl+Z undoes an applied change.

![Opening the filter on Lead over two bars](screenshots/link-ideas.png)

The saved recipe uses IDs from this particular song. Inspect its current
revision and set `revision` before applying the recipe to the saved file.
For the beat generator, audio attachment and loudness analysis, see
[From a beat to a finished mix](pulse.md).

The installed catalog is the source of truth for programmatic edits. Physical
recording, MIDI device selection and plugin editor gestures still require the
desktop app. The file commands operate on saved projects. To check the
playhead or control playback in the running app, use [Agent Link](mcp.md).
