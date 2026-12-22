# RW25: Studio callback measurements and Northbound comparison

## Mixed playback

Run in a full checkout with the release slot to yourself. Record the commit,
tree, host, toolchain, test binary hash and complete stderr. **Pending run:**
the counts below describe the workload, not measured timing results.

```sh
cargo test --offline --locked --release -j1 --manifest-path experimental/rune/Cargo.toml --lib --features manifold-experimental controller::audio::mixed_callback::studio_mixed_callback -- --exact --ignored --nocapture --test-threads=1
```

[`mixed_callback.rs`](../../experimental/rune/src/controller/audio/mixed_callback.rs)
is test-only. Each 48 kHz stereo device size (128, 256, 512 frames) reopens
the same project: scheduled Gold Finch chords with curved filter automation,
resident Strings and Grains prints, 120 BPM, 96,000-frame loop. Only Forge
and the scripted monitor synthesize live. Each size has 128 guarded warmups,
4,096 loop callbacks and 4,096 scripted callbacks. The timer wraps the heap
counter and stepped device render, including conversion. Control preparation,
output checks, meter polls, ownership checks and reporting are outside it.

Read the `studio_mixed` rows as follows:

- `loop` and `scripted` are the totals. Wall percentiles use nearest rank;
  `mean_load_pct` and `p99_load_pct` divide by the unrounded device period.
  `overruns` counts strictly longer calls. `max_block` is zero-based within
  the phase (last on ties); take modulo 256 to locate a scripted step.
  `status_xruns` and `master_clips` are per-phase status counter deltas.
  Engine load uses its own narrower timer; the stepped backend cannot measure
  hardware underruns or scheduling jitter of a real driver.
- `*_mixed_windows` times all eight callbacks preceding each fresh meter poll
  where **each** of the three tracks exceeded 1e-6 on at least one channel.
  Check `n = 8 × mixed_meter_windows` and compare with `fresh_windows` and
  512 total polls. Engine peaks span 800 frames and Studio folds readings;
  windows can include tails, silence and transitions. They do not prove the
  three signals coincided on any one sample.
- `scripted_edges` (128) splits into eight `edge_*` rows (16 each): seek
  (step 0), monitor install + attack (32), panic (64), mute/unmute (96/112),
  seek to 25 frames before wrap (144), stop (192), seek + play (196).
  At n=16 both p95 and p99 are the maximum. These subsets overlap the phase
  and potentially mixed windows. Sum heap calls **only** on the two totals.
- `swaps` counts replaced plans. For all 32 mute/unmute changes, the old
  generation must be installed before submission, the replacement pending
  before render and acknowledged immediately afterward with the expected
  submitted gate. `missed_plan_count` must stay zero. `collector_drops` is a
  collector counter delta sampled at phase end; its 5 ms polling can lag.
  `retained_after_shutdown` checks weak references to the replaced plans
  after teardown and must be zero. This tests ownership, not retirement
  latency or pressure. The separate `wet_tests::retire` fixture deliberately
  fills the queue, holds a plan, then verifies skipped-plan reclamation.

## Northbound Static: two hashes, same recipe inputs

The first demonstrated difference between builds is **whole WAV bytes**. The
two local debug WAVs are available; the release WAV is missing. These are
existing receipts, not new renders:

| Evidence | CLI and comparison | Whole WAV SHA-256 |
| --- | --- | --- |
| [Local integration](wsp2-integration.md), `3ddab5a3` runner, then RW23 debug CLI on that saved source | `44d70c05` debug binary `a6e8d4a1fde99bec70785f01e634d5a44beade5e4ffb77f9af53ecfcd35cb550`, blocks 127 and 512 | `e5785021b8e644797f2f459865d68f09b6f06398185bd87cce2496f7ffe462f3` |
| FW167 in `f4354db3`, FW202–203 in `12738655` | `a253de22` release rebuild and `44d70c05` release binary `ccacb537ac14fee950b1460e4a51160356262dc51380f095c8d4a8a93cb5062c`, blocks 127 and 512, grouped and individual applies | `0235dcffa297151fdb61484796f31debf254bb49f5415fb835a93e7fe9a3c46b` |

Recheck from the repository root:

```sh
git show 12738655:experimental/forge-visual-model/song-sketch/fw193-204-evidence.json
git show f4354db3:experimental/forge-visual-model/song-sketch/fw157-168-evidence.json
git diff --exit-code 3ddab5a3 44d70c05 -- examples/agent-northbound apps/rizzdaw-cli/src crates/rizz-{core,dsp,engine}/src
for f in $(git ls-tree --name-only 9bb29827b:examples/agent-northbound/recipes | grep '^fw'); do
  git diff --exit-code "f4354db3:experimental/forge-visual-model/song-sketch/$f" "9bb29827b:examples/agent-northbound/recipes/$f" || exit 1
done
```

All eleven FW files matched byte for byte; the source diff above was empty.
[`run.py`](../../examples/agent-northbound/run.py) groups the same ordered
edits: Foundation (FW157 + Lead/Pad clips), Sections (Bass/Drums clips +
notes), Reprise (FW161 Lead Chorus B only), Northbound Static (FW162–163
patches, signed depth automation, FW150 physical automation, FW151 mix/FX).
FW202 reports semantic equality after normalizing generated metadata and IDs.
Use the 945-note, 24-clip, 124 BPM original, **not** the 977-note Answer,
static-depth control, dry mix or FW165 route rebind. The runner defaults to
block 512; use `--block` for RW23. The 11-bar arrangement in FW193 is separate.

### Independent generation vs replay

Using the RW23 debug binary above, I inspected the saved `3ddab5a3` master
(project file SHA-256 `3b5edc669b7533dc0be43421df2285070ad0c8add1e92859c2ec4f83e17b68c3`)
and generated another master with the current runner **without rendering**.
None of 61 IDs matched across projects (project, six tracks, four Forge
instances, two effects, 24 clips and 24 media). The two revisions differed.
All 945 attacks matched in order, timeline SHA-256
`46dcd560dd023b54fa5f9b492690db67cd822fb14d606a002097f13cd781a13b`;
`changed_controls` was empty. Repeat with `$D` the debug executable, `$P`
the saved master and `$NEW` a nonexistent directory:

```sh
RIZZDAW_CLI="$D" python3 examples/agent-northbound/run.py "$NEW"
"$D" inspect "$P" > saved.json
"$D" inspect "$NEW/Northbound Static.rizz" > fresh.json
python3 examples/agent-northbound/compare.py --sources saved.json fresh.json
```

`--sources` accepts two clean CLI `inspect` outputs up to 512 KiB each for
untrimmed direct synth patterns. It compares absolute tick, document track
index, key, duration and velocity, preserving simultaneous note order. It
also compares clock, master, track mix, sends by target index, return effects,
Forge patches and lanes after checking Matrix ownership. Exit 0 means these
inputs match, 1 reports the first changed event and differing control groups,
2 indicates invalid input. This projection does not compare media bytes,
clip identities, hidden extensions, or rendered sound.

Source trace at `769cfea01` (the engine and DSP sources also match `44d70c05`):

- `apps/rizzdaw-cli/src/agent/batch.rs` and `agent/batch/forge.rs` generate
  project and backing-directory IDs. `crates/rizz-engine/src/plan.rs` chooses
  `BoundSource::live_midi` for this score. `forge_score.rs` reads patterns
  in clip order, consulting media for timing and bounds; the silent backing
  samples are not the synth source. Clip UUIDs do not enter `CompiledNote`.
- `synth.rs` computes `note_tick = clip.start − samples_to_ticks(rescaled
  source offset) + local start`. Here offsets are zero. `instrument.rs`
  places notes and allocates the first available lane after a stable start
  sort. `forge_node.rs::edge` uses **note_tick and key** for `Seed`; velocity
  is separate. `crates/rizz-dsp/src/forge/{osc,matrix}.rs` derive phase scatter
  and note-random from that pair. A move or transpose can reseed a note;
  simply regenerating an otherwise identical clip cannot.
- `forge_node/lanes.rs` binds Matrix slots to the instrument ID and route.
  `mix/graph.rs` resolves track IDs but breaks topological ties by document
  order. Reordering tracks may change floating-point summation. A new UUID
  alone does not reorder the sources. The float writer in `apps/rizzdaw-cli/src/wav.rs`
  skips the PCM24 dither path.
- **Exception:** `modulators.rs` XORs the two halves of the owner track UUID
  with the slot for M2 random sources and LFO seeds. This can distinguish
  independent generations. I checked the saved project's decompressed JSON:
  24 `org.rizzdaw.pattern` entries, zero `org.rizzdaw.modulators` entries.
  The recipe uses Forge Matrix and ordinary LFOs, not this M2 graph.

### What the existing audio narrows down

The debug 127/512 comparisons match in all 5,945,806 samples; data SHA-256
`1a55f318728c1aa10fe01bb44d6434e5c2dacbd8e503e69bac0e25156f632bcb`.
On `rw23-512.wav` all six interleaved stereo peaks and RMS values match
FW203 at its published six decimals. Taking `(L + R) / 2` in binary64 over
the same section boundaries instead matches FW164's automated figures to
within `3.73e-9` peak and `3.22e-11` RMS. For example Chorus A stereo peak
is `0.097563446`, mid peak `0.09634841233492`, FW167 peak `0.09634840860962868`.
This supports different measurement conventions; it does not prove the
release analyzer's formula. If FW164 used the same mid calculation, examine
the Intro first: debug mid peaks at frame 92,902, `0.02630642894655466`,
`1.86e-9` above the reported Intro maximum. This is a probe, not a located
first differing sample.

No production `debug_assertions` branch surfaced in CLI, engine or DSP;
`forge/recipes.rs` uses it in a timing test. For a repeatable same-project
difference compare the generated Sand Tray and Basic tables first (f64
trigonometry and RustFFT planning in `forge/{recipes,tables}.rs`, rounded to
f32), then filter coefficients (`zdf/mod.rs` uses `tan`), dry track output
and return. Record CPU features, compiler, flags and math library. None of
these numerical paths is established as the cause by the receipts.

### Minimal controlled comparison

Use the same machine, checkout `44d70c0514092133c04913683cf70446d73d1bab`,
locked dependencies, compiler and flags except build profile. Set `D` and
`R` to absolute debug and release CLI paths, `P` to the **same** original
saved `Northbound Static.rizz` with relative media intact. If unavailable,
run `RIZZDAW_CLI="$R" python3 examples/agent-northbound/run.py NEW_DIR` once
and record the new source provenance. Use fresh output names.

```sh
python3 examples/agent-northbound/compare.py --render "$P" \
  --cli-a "$D" --cli-b "$R" --block 512 --out paired-512
```

If only the file hashes differ, compare RIFF chunks first. If stereo bytes
differ, repeat within profile, then render the earliest differing prefix
from zero (preserve tails and project-tick modulation). At 48 kHz the first
scheduled attack is Drums key 42, velocity 55, tick 1920, duration 120,
frame 46,452. Before Lead key 69 at tick 2404 (frame 58,161), only Drums
and its Verb send can explain musical signal. Pad starts at frame 116,177;
Bass has no Intro notes. A one-bar render covers the Drums-only interval.

For an early mismatch compare `Sections.rizz`, `Reprise.rizz` and the master
on both CLIs. To split the last batch, apply the four finish recipes one at
a time **once** and compare each shared saved stage across profiles. Drums
uses Sand Tray + Basic, band filter, velocity → osc1.level and key →
filter1.cutoff; it has no FW162–163 depth or FW150 physical lane. If only
FW151 differs there, isolate the Drums fader (−3.5 dB, center), then its
−24 dB post send to Verb (−8 dB return); master is already −3 dB at FW157.
If both profiles agree locally, retain both binary hashes and compare hosts
or saved inputs one variable at a time. Build profile alone is unproven.
