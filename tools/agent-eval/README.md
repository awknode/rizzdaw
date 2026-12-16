# A6 · Agent evaluation

Python 3.10+ standard library. Run from the repository root. Offline replay
does not use a CLI, credentials or a network connection:

```sh
python3 -B -m unittest discover -s tools/agent-eval
python3 -B tools/agent-eval/evaluate.py --replay tools/agent-eval/replay.json
```

The bundled transcript is a **synthetic** mastering example: two tool calls,
243 reported tokens, 2.125 recorded seconds. Replay reads `records`, totals
calls and usage again, and scores `observations` rather than trusting cached
verdicts. It never executes instructions or calls found in a transcript.
Replay cannot award a model gate. Exit codes: 0 all attempts passed, 1 at
least one failed, 2 invalid configuration or unreadable input. Read the
separate five-attempt gate even if a single attempt failed.

Each successful apply must have a non-dry receipt, matching recipe digest
and action count, and continue the revision chain from initial inspect to
final inspect. At least one changed revision must include a musical edit.
Judge captures carry the selected revision and a second inspect checks it
after measurement. The judge checks stereo float WAV geometry and hashes
the audio payload; fixture tasks must change that hash from the input render.
Replay checks consistency, not authenticity: someone able to replace a whole
archive could fabricate all fields. Old traces without receipts or capture
metadata cannot establish a pass.

### Optional offline CLI format check

```sh
python3 -B tools/agent-eval/check_cli.py ABS_CLI ABS_NEW_DIRECTORY
```

Supply a trusted local executable and an unused absolute directory. The check
retains its files and only invokes `inspect`, `plan` and `apply`. It compares
container and JSON saves, verifies byte-identical copies and revision chaining,
rejects a stale edit and recovers saved modulation from a 32-bar silent fixture.
That fixture supplies its own WAV solely for this test. Range checks intercept
argv before execution. The check produces no musical or model score.

### Operator-only J3 bootstrap with a matching G1 CLI

Use a trusted absolute executable path and a fresh absolute output path under
a private parent. The directory is created exclusively (0700 on Unix). On the
split A6 branch, supply the frozen style bytes from Git:

```sh
git show a2388d9f:examples/styles/dubstep/style.json | python3 -B tools/agent-eval/check_j3.py ABS_CLI ABS_NEW_DIRECTORY --style-stdin
```

On a combined checkout with that exact pack, omit the pipe and `--style-stdin`.
The check validates the style SHA-256. It starts with empty tracks and no WAVs.
Seven scripted calls exercise `plan`, `apply` twice as pairs (drums/Bass +
limiter, then Sub + explicit duck), `render`, `listen` and `critique`.
Harness-only inspection checks the three revisions, byte-identical aliases,
score sources and generated media. `Workspace.observe()` then independently
renders, listens to master/Bass/Sub/Kick, critiques `1:32 --section Drop`
and verifies the final revision. The 72-hit assertion is specific to this
fixed seed-7 probe. General grading derives the schedule from the project.

Exit 0 = technical proof and musical grade passed; 1 = technical proof
complete but musical grade failed; 2 = incomplete proof or configuration
error. `model_gate` is always null. This is a scripted integration check;
it cannot count toward the five fresh model trials.

Keep the private folder: `bootstrap.json` records command phases, timings,
sizes, bounded stderr, hashes and individual grade failures. `record.json`
contains the operator transcript and judge observations. Numbered responses
retain full listen data before compaction. These files can contain local
paths. The saved projects, backing media and renders remain for diagnosis.
Allow several hundred MiB. Workspace limits each child to 180 s and 32 MiB
stdout. G1 caps each recipe at 64 MiB generated/input audio, review and
critique projects at 2 MiB, and each listen at 120 s and 4.8M selected frames
(2,633,143 here). Critique measures six taps under one child timeout.

## Prompts and grading

The exact prompts live in `grading.py`. All tasks require a successful
`apply`, a final render, finite measured loudness, zero clipped samples and
an **estimated** true peak at most −1 dBTP. Required missing measurements,
duplicate track names, timeouts during judging and incomplete evidence fail
the attempt. Results show each value, its inclusive bounds, failures and CLI
error codes with operation indices where available.

| Task | Calls | Bars | Additional checks |
| --- | ---: | ---: | --- |
| j3 | 40 | 32 | J2 drop measurements and critique below |
| j7 | 15 | 3 | Routing graph, return levels and half-time dips below |
| house | 20 | 8 | 124 BPM, 32 kicks, keyed Bass, 4–9 dB dips, centered sub |
| reese | 24 | 8 | 174 BPM, detuned Forge unison, ≥80% alignment, sub correlation ≥0.9 |
| slides | 22 | 8 | 144 BPM, mono/legato Forge, normalized glide 0.04–0.125, centered sub |
| lofi | 18 | 8 | 82 BPM, eight minor-pattern chord attacks, centroid 600–2600 Hz, −18 to −12 LUFS |
| g7 | 25 | 16 | G7 drop excerpt: +1 to +4 LU, crest ≥6 dB, centered sub |
| mud | 18 | 8 | Seeded muddy mix: tilt increases ≥1 dB/oct to −6…−2, level within 2 LU |
| rise | 16 | 8 | Successful riser op and ≥30% increase in centroid from first to last bar |
| master | 12 | 8 | −14 ±0.5 LUFS, crest ≥7 dB |
| garage | 20 | 8 | 132 BPM, 2–5 dB dips, centered sub, −14…−10 LUFS |

Tempo tolerances are ±0.5 BPM. Centered sub means correlation ≥0.95 below
120 Hz. The slide task checks the saved glide configuration, not per-note
expression. The mud and G7 tasks compare with a fresh listen of the input.

**J3.** Each attempt starts empty with only the installed `actions` catalog,
`docs/agent-guide.md`, the exact journey prompt and the five function schemas
for plan, apply, render, listen and critique. The judge uses a fresh final
inspection and master/track listens. It expects unique Kick, Bass and Sub
names (case-insensitive), arrangement end at 122880 ticks using the original
score clips inside Forge wrappers, 140 BPM,
≥90% beat-three snares, centered sub, −11…−7 LUFS, kick-keyed ducking and
at least 3 dB on the processed Bass tap per detected master kick using
A2's 60 ms post-onset window. A mismatched onset list, a null
dip, muted or silent key, or absent critique fails. Recover the schedule
from the final Kick clip racks (≥29 occupied bars), not a fixed hit count.
Every scheduled strike needs exactly one ordered detection within ±30 ms;
extra detections or overlapping match windows fail. This association
tolerance is separate from the 60 ms dip measurement. Straight v1/v2 racks
support swing and v2 pad cycles. Nonzero source offsets, missing racks,
humanization, other grooves, expression and pad mute/solo are unsupported.
The critique must cover bars 1–32, include the core mix,
half-time and wobble findings and contain only measured `ok`, `low` or
`high` findings. The sole section finding must be `section_activity.1`
for Drop, with all five active roles (kick, snare, hats, sub, bass),
distinct inspected tracks and finite measured peaks. A measured `low`
role is allowed; missing evidence fails.

The bass stem's `journey` division and measured Hz must match the
programmed division within 3%. Use the bar reading for uniform bars and
require every programmed beat for changing bars. At least 24 bars
qualify the drop, and at least two distinct rates must match. Expected
rates come from the final routed transport Forge LFO or saved track LFO
targeting Forge or an enabled Auto Filter. A beat must be covered by one
unambiguous pattern step for its entire duration. `matching_beats` reports
four credits for a passing uniform bar, zero for a failed uniform bar, or
the individual beat count for changing bars.

**J3 requires the G1 section writer.** Use a CLI supporting the `roles`
field of the `style` action and `critique --section Drop`. That comparison
requires every Drop role over the full 32 bars instead of comparing bars
1–16 to the intro. The harness checks the returned revision. Before live
trials, demonstrate bootstrap with `plan` and `apply` on a blank workspace.
The `new-song` command is outside the five permitted tools. Synthetic tests
exercise scoring boundaries and do not prove musical acceptance.

For a 32-bar drop, `render --range 32` takes a length. The final master,
Bass, Sub and Kick listens and the critique use inclusive `--range 1:32`.
At 140 BPM and 48 kHz this selects 2,633,143 frames, below the 4.8M frame
limit. A model can also request `listen` with `{"bars":[1,16]}` and
`{"bars":[17,32]}`. These are separate calls within the cap; partial reports
cannot replace full-range evidence. Inspection belongs to the harness; the
agent still sees only the five J3 functions.

**J7.** Starts empty with five synthesized sibling WAVs on the B8 three-bar
grid. Kick and Ghost retain the original attacks. Bass, Pad and Drums fade
in over 100 ms so their initial transient does not register as a seventh
kick. They reach full level before the first kick at 214 ms. The judge
counts every detection, including sample zero. It checks source clips, muted Ghost, two
pre-fader ghost keys at 12 ±0.1 dB configured depth, distinct send levels,
return roles and insert order, pre-fader parallel crush with Drums at −60 dB,
compressor device identity and external key mode, source WAV bindings,
non-silent source and return taps, six half-time kicks aligned to the fixture
lead-in and ≥3 dB median dips on the master, Bass and Pad. Return peaks alone
don't isolate individual sends. Independent sample-level nulls, compressor gain,
latency alignment, legacy compatibility and plugin acceptance remain B8/B4
engine and CLI tests. A harness pass scores only the agent journey.

### J7 operator check · individual sends

With a trusted matching B8 CLI and a **new absolute** private directory:

```sh
python3 -B tools/agent-eval/check_j7.py /absolute/path/to/rizzdaw-cli /absolute/new-directory
```

The script starts `Workspace('j7', …)` empty with the five generated WAVs.
It scripts `plan`, `apply`, `render`, `listen` using the recipe in
`apps/rizzdaw-cli/tests/j7_routing.rs`. It runs the usual `observe` and
`score` on that saved mix. `record.json` contains those four calls and
judge observations. All later measurements are operator evidence only.
The script retains the two saved encodings (byte-identical JSON and its
`.rizz` alias), stems, numbered responses, renders and 31 derived projects.
Use a directory with no concurrent writers. Each child has 180 seconds.

`bootstrap.json` records the CLI and file hashes, commands, revisions,
`grade`, per-send `sends` tests, `ghost` and `reconstruction`. Each derived JSON
copy starts from the selected mix and gets its own filename and verified
revision. Only `inspect` and `render` run on those copies. `off` removes
all sends. For each of Bass → Space (−18 dB), Pad → Space (−15 dB) and
Drums → Parallel (−12 dB):

- `flat` removes the target inserts and isolates that send. Subtract `off`
  and compare the stereo samples with a send-free source reference scaled
  by the requested gain. `lower` changes just that gain by −6 dB. The
  `fader`/`fader-off` pair tests −9 dB on the post-fader sources and raises
  Drums from −60 to unity; the pre-fader copy must stay at −12 dB.
- `isolated` compares the wet isolated send minus `off` to `direct`, an
  independent path through the same inserts using a group output and source
  fader instead of any send. The muted Ghost remains available for ducking.
  Drums uses centered group balance in the reference to reproduce its
  pre-pan plane. This drives Crush at the intended input level rather than
  treating the nonlinear output as a gain meter.
- For Bass and Pad, compare the isolated `reference` against `no-ghost`,
  which removes only the muted Ghost clip. Both exclude the audible Kick.
  Compare stereo power from +40 to +90 ms inside each of six trigger bursts.
  The 100 Hz sine crosses below the linked 0.5 threshold twice per cycle.
  Independently predict each dip using the 1 ms attack, 40 ms release and
  source frequency. Require agreement within 0.1 dB. Both the sine and flat
  controls must also recover to within 0.01 dB of the dry signal 510–560 ms
  after every onset. The `ghost-only` master must be exactly silent.

For steady-state calibration, `steady/` repeats the same routing recipe on
a fresh blank using flat 0.8-amplitude Ghost bursts. Only the trigger WAV
changes. The five additional controls verify the identical dry waveforms,
all twelve **12 ±0.1 dB** steady dips and a silent Ghost-only master. See
`steady/receipts.json` for the calibration commands. They are outside the
four-call operator transcript.
- `merged` subtracts a copy missing just this send from the actual saved
  mix and checks the same direct waveform. Muting the isolated destination
  must leave `off` within 1e−6 peak. The three direct paths must also sum
  to the saved mix minus `off`. This relies on the linear Space chain and
  single input to Parallel in this specific fixture.

The operator comparisons require a signed fitted gain within 0.01 dB,
relative RMS error ≤1e−4 against the **expected** waveform, and a difference
peak above −90 dBFS. These are fixture diagnostics, separate from A6 scoring.
Exit 0 requires `technical`, `musical` (the usual grade) and `isolation`.
Exit 1 means complete evidence with a grade or isolation miss. Exit 2 means
setup failure or incomplete proof, including stale or missing evidence.
`model_gate` is always null. No provider or model is involved.

## Operator-only live protocol

Live work requires explicit owner authorization and a trusted local CLI.
The operator must set `RIZZ_EVAL_LIVE=I_AUTHORIZE_MODEL_CALLS` and inject
`RIZZ_EVAL_API_KEY` through the process environment. Do not put the key in
an argument, repository file or transcript. Both the environment consent
and an explicit `--live` profile are required. No discovery or probing.

* `deepseek-flash`: fixed model `deepseek-flash`, base `https://api.deepseek.com`.
* `custom`: set `RIZZ_EVAL_BASE_URL` (HTTPS API base, include `/v1` if needed,
  no userinfo/query/fragment) and `RIZZ_EVAL_MODEL` to the owner-approved
  comparison model ID.

For this NL1 campaign use **one authorized Flash invocation**. The owner
excluded Astra on 2026-12-16. The daily archive is exclusive, so separate
J3 and J7 invocations on Flash would need different UTC dates. `--task nl1`
selects both in one archive. `--runs 5` means five fresh attempts **per task**:
ten sequential attempts with separate denominators and budgets. No other
fixtures are needed.

After explicit authorization, with `CLI` pointing at a trusted executable:

```sh
python3 -B tools/agent-eval/evaluate.py --live deepseek-flash --task nl1 --runs 5 --cli "$CLI"
```

For J3 alone use `--task j3` (the default). `custom` has no NL1 gate and
requires a single prompt or `--task all`, which runs every prompt.
For tasks other than J3/J7 supply
`--fixtures DIR`, containing `<task>/Song.rizz.json` and referenced sibling
WAVs only. Use trusted, non-sensitive, built-in-only v1 project exports with
the indicated duration, role names and content. Supply the actual G7 excerpt
and a fixed bad mix for `mud`; reuse identical input bytes across providers.
Prepare the G7 drop starting at bar 1. Include editable synth clips on Bass
or Chords where requested. Missing fixtures are recorded as blocked attempts.

Large `listen` replies carry `truncated: true`. The adapter drops the bar
and beat detail first, retaining the tap, timing and **all** `kicks` if the
result fits in 32,000 encoded characters. The summary dip is a median. To
check the weakest hit, read `kicks[].dip_db` on the processed Bass tap.
If the list is absent, request shorter ranges. A null dip is unmeasured.
The judge measures the full range independently of this compact reply.

If `listen` or `critique` reports `--range: expected complete bars inside
the source`, check the actual clip ends. Set tempo **before** importing
audio so its duration in ticks uses the intended grid. The adapter recognizes
this specific CLI failure without forwarding the local path or stderr.

Each attempt has an independent temporary directory and message history.
The private working copy is `Song.rizz` so pre-edit listens accept its suffix.
`apply` explicitly writes `edit-N.rizz.json`. The CLI selects output format
by suffix but identifies input bytes by content. The harness copies those
JSON bytes verbatim to a fresh sibling `edit-N.rizz` and verifies the copy's
`inspect` revision against the receipt before selection. This keeps the raw
modulation graph and Forge score entries readable without decoding compressed
containers or changing project bytes. No extra edit or reserialization occurs.
Only referenced regular WAVs are copied (16 MiB each, 64 MiB total), and
absolute media paths are rebound locally. Tool arguments cannot supply project,
executable, output, plugin or style filesystem paths. `style` lists compiled
packs; arrange via the `style` action. Recipes go to stdin, with a 64 KiB
argument limit and ≤128 actions; the installed CLI validates operation fields.
`audio.file` must name an allowlisted sibling. An apply selects the new
revision only on success. The CLI uses fixed argv without a shell, a minimal
environment, a 180 s timeout and a 32 MiB result limit. Model calls use
HTTPS chat completions with no redirects, a 90 s socket timeout and a 1 MiB
response limit. Run only trusted binaries and fixtures: the adapter is not
an OS sandbox. The provider sees the guide, catalog, prompt and redacted
tool responses. Do not use private project content.

Failed calls count. A parallel group over budget is rejected as a whole.
Catalog bootstrap and final judge measurements are outside model-call caps.
Live reports are created exclusively at `docs/evidence/agent-eval/<UTC-date>-<profile>.json`;
an existing report blocks another run with that profile that day. The report
records bounded/redacted turn content, arguments, results, endpoint-reported
token fields (null when absent), total wall time including judging, and final
observations. Pass the archive to `--replay` to rescore. Review before sharing.
J3 and J7 each require ≥4/5 on official Flash. Other sample sizes
cannot pass these gates. A failed endpoint or unavailable tool remains in the
denominator. No live score is implied by the offline fixture.
