# Glass Orchard · a four-bar style study

From the repository root, with `CLI` pointing at a CLI with `style::run(&argv[1..])` wired:

```sh
"$CLI" style --check examples/styles/minimal
"$CLI" style --generate examples/styles/minimal --seed 7
python3 -B examples/styles/generate.py "$CLI" examples/styles/minimal Garden --seed 7
"$CLI" render Garden/Song.rizz.json Garden/mix.wav
python3 -B examples/styles/check.py "$CLI"
```

The last command needs Python `jsonschema`. Omit the CLI argument for offline schema and ID checks only. The generator uses the standard library. Give it a **new** directory; on failure discard that directory before retrying. Keep the song beside its WAVs.

For [Tidal Glass](ambient/README.md), [Receipt Drawer](lofi/README.md) and
[Flyover Lights](synthwave/README.md), run the full-song checks with a release
CLI built from the same checkout. Seed 8 exercises the alternate phrases.

```sh
python3 -B examples/styles/check_g5.py "$CLI" --compare --seed 7
python3 -B examples/styles/check_g5.py "$CLI" --compare --seed 8
```

`--compare` builds each song twice: once with `new-song` and once from
`style.json` using `generate.py`'s `--unity-backing` option. It checks the
complete set of backing WAVs by content, then compares the master bytes over
the authored bars. To build just the directory version with matching dry
levels, use `python3 -B examples/styles/generate.py "$CLI" examples/styles/lofi Drawer --seed 7 --unity-backing`.
The original directory generator prints mono synth parts through a centered
track. That lowers the fallback WAV by 3.01 dB per channel. Unity mode prints
each side at full level so the song applies its own pan law once.

Without `--compare`, the checker uses the embedded packs by default;
`--directory` checks the original directory rendering. All modes check
the master span, integrated loudness, peak ceiling, clipping,
spectral tilt and sub correlation. The last uses the same 20–120 Hz band as
`critique`, an approximation for the 90/100 Hz targets. The printed dip
estimate needs separate review: Tidal Glass has no drums, Receipt Drawer has
no duck route and Flyover Lights keys the bass from the entire kick kit.

`--generate` returns JSON containing the validated pack, ordered clip placements in ticks and a v1 recipe. `compose` edits existing clips, so `generate.py` scaffolds live MIDI clips and renders their backing files before applying that recipe. It uses `audio` for media probing, stabilizes transient IDs and relative paths like the factory studies, then uses `apply` again to verify and publish. The 128-action recipe limit includes repeats, inserts and routing. Split MIDI sections longer than 2 million frames at 48 kHz to keep individual imports small.

## Authoring

Budget long arrangements with four-bar racks. Set `length` to 64 and each pad's `cycle` to 16 for a repeating one-bar grid (or write all four bars with `extra`). Each print needs one clip action per placement, restarting at section boundaries. In the 16/8/16/8/8/8-bar test, three such tracks take 48 clip actions instead of 192. Three compose tracks add 36 actions across those sections, leaving room for the rack drafts, routing and mix within one 128-action recipe.

Copy `minimal/style.json` and edit against `docs/schema/style.schema.json`. Each role names one track. Section bars are 4/4. Try seed 8: the second section starts on a different degree. The generator chooses `(seed + section index) mod variations.length` (wrapping u64), rotating all active progressions left by that many **selected** steps. Energy scales clip gain from −6 to 0 dB. Swing 56 places the second eighth at 56% of the beat; half/double-time are descriptive, not tempo multipliers. Keys describe the palette; compose roots and scales specify actual pitches.

* Replace a source with `{"sample":"Tap.wav"}` for a sibling one-shot each bar, or `{"rack": ...}` with a complete v2 drum rack for a repeating 16/32/64-step print. `beat` prints racks and the rack op sets the Studio draft (last rack wins). Embedded rack data remains per clip. Rack swing comes from the rack itself.
* Set a track chain to `"Close up"` or use an ordered device list like the master. Add `{"name":"Space","role":"room"}` to buses and `{"track":"lead","send":"Space","send_db":-15}` to sends. Output groups and sends must differ. Agent volume suggestions are inert until requested.
* To process several instruments together, give a group an optional chain, for example `{"name":"Keys","role":"group","chain":"Close up"}`. Set each feed's `mix.bus` to `Keys`. The group processes the sum once, after the feed faders. See [Receipt Drawer](lofi/style.json) for a two-stage chain. Older validators reject this group field.
* Mix targets use listen summary units. `true_peak_estimate_dbtp` is a ceiling; `sub_mono_below_hz` is the requested crossover. Ranges are inclusive, low first.
* On a `compose` source, add `"forge":{"version":1,"preset":"Crosswalk"}` beside `compose` to play its notes with a factory rate pattern. Optional `set` and `route` use the Forge action fields. A track with a Forge source can add `"modulators":[{"source":{"type":"lfo","sync":"1/8T"},"targets":[{"param":"forge:osc1.pos","depth":0.125}]}]`. Both `--check` and `--generate` validate the patch, sync divisions, local LFO/step sources and continuous targets. The recipe emits these edits after all clip edits. The 64 MiB agent recipe limit includes compatibility prints.
* Rack pads use synthesized `kick`, `snare`, `hat`, `clap` or `perc` sounds only; the printer has no slice sample. Run `--check` for engine-specific controls, source files and cross-field validation.
