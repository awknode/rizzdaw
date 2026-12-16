# Listen · read a saved mix

**NL1 development preview.** `listen` measures audio offline. `critique`
compares a saved project with a style. Neither command changes the song.
Start with the [Pressure Lock starter](styles.md) in `Pressure/`.

```sh
rizzdaw-cli listen Pressure/Song.rizz --range 25:30
rizzdaw-cli listen Pressure/Song.rizz --track bass --range 25:30
```

Read the first report for the mix and the second for the filter rhythm.
`--track` needs an exact unique name. The tap is after inserts, pan and
fader, before summing into the parent. Kick detection still uses the master.
Project analysis starts from the song origin. It can use compatibility
audio; a good reading doesn't verify live synthesis.

Bars are one-based and inclusive. Use complete bars inside the source.
The selection limit is 4.8 million frames. Pre-roll and analysis context
also count toward 300 seconds and 32 million frames. Split long selections.
For external plug-ins, use a trusted mono or stereo WAV export instead:

```sh
rizzdaw-cli listen Take.wav --bpm 140 --range 1:4
```

Use the export's tempo. WAV bar 1 starts at sample zero of **that file**.
Without `--bpm`, omit `--range` too. You'll still get a tempo estimate when
possible, but no beat or bar grid. Projects supply their own tempo.

## Read the JSON

`version` identifies the report format. `tap` is `master`, `track_post_fader`
or `wav`. `track` identifies a selected track. `sample_rate_hz` converts
positions to seconds. `start_sample` is inclusive, `end_sample` exclusive.
`at_sample` is an absolute frame position per channel. `grid_bpm` is the
reference tempo. **`null` means unavailable**, never a measured zero.

### Summary

| `summary` field | What to listen for |
| --- | --- |
| `centroid_hz` | Power-weighted centre of the spectrum. Higher often sounds brighter. |
| `rolloff85_hz` | Frequency below which 85% of spectral power falls. |
| `flux_ratio` | Share of spectral magnitude that rose since the preceding frame. Attacks often raise it. |
| `tilt_db_per_octave` | Spectral slope from 100 Hz to 10 kHz. More negative means less high-frequency power relative to lows. |
| `tempo_bpm` | Pulse estimated from onsets. Compare with `grid_bpm`; half or double time can be plausible. |
| `grid_alignment_ratio` | Fraction of onsets within 30 ms of quarter-note beats. Offbeats count against it. |
| `half_time_ratio` | Fraction of detected snares within 30 ms of beat three. One snare can score 1 even if most bars lack one. |
| `sub_correlation_ratio` | Left/right agreement below 120 Hz, from −1 to +1. Check negative values in mono. |
| `sub_side_mid_ratio` | Side RMS divided by mid RMS below 120 Hz. Smaller means less low-end width. |
| `sidechain_dip_db` | Median of measurable kick dips. Check individual kicks too. |
| `crest_db` | Sample peak minus RMS, in dB. A smaller gap can indicate less transient contrast. |
| `sample_peak_dbfs` | Highest absolute sample level relative to full scale. |
| `clipped_samples` | Individual channel samples at the clipping rails, not the number of clipped passages. |
| `integrated_lufs` | Gated loudness over the selection. Match listening levels before comparing tone. |
| `true_peak_estimate_dbtp` | Estimated peak including interpolated positions between samples. Leave headroom. |
| `key` | Best major/minor profile match to pitch-class energy. Check it against the notes. |

### Time, spectrum and kicks

`frames[]` gives a reading every 5 ms. The summary averages the defined
frame values of `centroid_hz`, `rolloff85_hz` and `flux_ratio`. Band levels
are in dBFS: `sub_dbfs` 20–120 Hz, `low_mid_dbfs` 120–500, `mid_dbfs`
500–2,000, `presence_dbfs` 2,000–6,000 and `air_dbfs` 6,000–20,000.
`wobble_dbfs` (150–2,000) and `journey_dbfs` (200–2,000) overlap these bands.

`onsets[]` marks attacks. `snare` flags a snare-like event. In `kicks[]`,
`dip_db` compares the selected signal's 120–500 Hz power over the preceding
50 ms with its minimum through 60 ms after the kick. Positive means a drop.
It doesn't prove a sidechain caused it. `[]` means no kicks detected;
`null` means no kick analysis. At rates ≥245,760 Hz the analysis has no
positive bin below 120 Hz. Sub and kick readings are unavailable.

### Check a changing rate

`per_bar[]` carries `bar` and `snare_on_three`. Count true bars for coverage.
`per_beat[]` carries `bar` and `beat` (1–4). Both arrays give independent
`wobble` and `journey` readings from the matching bands above.

* `division` is the fitted rhythmic subdivision. `rate_hz` is the measured
  speed. `confidence_ratio` scores the fit from 0 to 1. Below 0.3 expect
  `division:"none"` and a null rate. Check adjacent beats before editing.
* `depth_db` is the 90th minus the 10th percentile of the envelope.
  `peak_to_trough_db` is the full maximum minus minimum. A single transient
  can widen the second without producing a steady pulse.

On `bass`, compare bar 27's `journey.rate_hz` with 7 Hz (`1/8T` at 140 BPM).
For bars 29–30 use individual beats instead of one fit across changing rates.
Listen again if the meter follows note attacks rather than the filter.

## Critique a take

```sh
rizzdaw-cli critique Pressure/Song.rizz --style examples/styles/dubstep --range 25:40
```

Run from the matching checkout or give the absolute pack directory. CLI
`critique` resolves a pack on disk; `style list` describes compiled packs.
Use `--section Drop` only for a standalone section starting at bar 1,
with a range such as `1:16`. Keep absolute bars for a full song.
In `findings[]`, compare `measured` with `target` at `where`. Read `severity`;
`missing` can indicate an unmatched role. A null `fix` leaves the decision
to you. For a proposed recipe, check the source revision, plan one change,
apply to a fresh path and measure the same tap and range again.

See the [report schema](schema/listen.schema.json), [measurement details](listen-design.md),
[agent workflow](agent-guide.md) and [Workshop tools](mcp.md). Start the
Workshop bridge with `--allow-review` to enable saved-song review.
`rizz_listen` takes a saved `song`, optional `range` and optional `track`.
`rizz_critique` takes `song`, a built-in `style` ID and optional `range`.
Keep the range within the style's first arrangement. For `minimal`, use
bars `1:4` even when the desktop starter repeats them over eight bars.
The CLI's `--section` selector is not a Workshop argument.
