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

The first demonstrated difference is **whole WAV bytes**. Neither a differing
section nor a processing stage follows from those hashes. There were no paired
masters available here. These are existing receipts, not new renders:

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

Even the two matching release receipts list different Chorus A peaks:
FW167 `0.09634840860962868`, FW203 `0.097563`. The former is not exactly a
float32 sample (nearest `0.09634840488433838`); the runner takes the maximum
over interleaved raw channels. Do not infer audio differences from those
summaries. Profile, host, toolchain and saved project still need controlling.

### Minimal controlled comparison

Use the same machine, checkout `44d70c0514092133c04913683cf70446d73d1bab`,
locked dependencies, compiler and flags except build profile. Set `D` and
`R` to absolute debug and release CLI paths, `P` to the **same** original
saved `Northbound Static.rizz` with relative media intact. If unavailable,
run `RIZZDAW_CLI="$R" python3 examples/agent-northbound/run.py NEW_DIR` once
and record the new source provenance. Use fresh output names.

```sh
sha256sum "$D" "$R" "$P"
"$D" render "$P" debug.wav --rate 48000 --range 32 --block 512
"$R" render "$P" release.wav --rate 48000 --range 32 --block 512
sha256sum debug.wav release.wav
python3 - debug.wav release.wav <<'PY'
import hashlib, pathlib, struct, sys
def pcm(name):
    b = pathlib.Path(name).read_bytes()
    assert b[:4] == b'RIFF' and b[8:12] == b'WAVE'
    pos, chunks = 12, {}
    while pos < len(b):
        tag, n = struct.unpack_from('<4sI', b, pos)
        pos += 8
        assert pos + n <= len(b)
        chunks[tag] = b[pos:pos+n]
        pos += n + n % 2
    fmt, data = chunks[b'fmt '], chunks[b'data']
    code, ch, rate, _, stride, bits = struct.unpack_from('<HHIIHH', fmt)
    if code == 65534:
        code, = struct.unpack_from('<I', fmt, 24)
    assert (code, ch, rate, stride, bits) == (3, 2, 48000, 8, 32)
    assert len(data) == 2972903 * stride
    print(name, 'data', hashlib.sha256(data).hexdigest())
    return data
a, b = map(pcm, sys.argv[1:])
if a == b:
    print('identical stereo data')
else:
    i = next(i for i, (x, y) in enumerate(zip(a, b)) if x != y)
    print('frame', i // 8, 'channel', 'LR'[i // 4 % 2], 'f32 LE bytes',
          *(s[i//4*4:i//4*4+4].hex() for s in (a, b)))
PY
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
