# Comparative measurement protocol

Run matched release builds on the same host, project copy, audio device,
sample rate, buffer, monitor and DPI. Alternate order across six or more
pairs. Preserve raw samples and failures. Compare first usable frame, idle
CPU/GPU and RSS growth, p50/p95/p99 input-to-display, layout, paint and GPU
submission, telemetry updates, scroll and zoom at 10k clips, callback load
and xruns. Split cold and warm runs. Targets: 8.33 ms at 120 Hz, 16.67 ms
at 60 Hz, idle CPU below 2%, no added dropouts. Check wakeups when stopped.
Software and headless timing cannot establish hardware GPU performance.

## Dense arrangement navigation · `4e7bc8d` → `09035d3`

The [Windows motion principles](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/motion)
call for direct feedback and connected movement. In a DAW an onset, its ruler
and its hit target must move together. The pinned [Rune transaction API](https://github.com/anomalyco/rune/blob/be411453add75cc6c9fae62d627a54d7a4e9a8a3/crates/rune/src/el/tx.rs)
defaults to animated commits for presses and keys. Use `instant()` for
navigation, immediate hover feedback, and `live_only()` when wheel input
changes only a sub-row remainder or hits an edge. The latter must never skip
a change the view reads. The runtime test checks commit counts and zoom anchoring.

Repeated narrow audio clips share just their unkeyed canvas leaf within one
view build. The map keys source ID, offset, length, exact projection and colour.
Screen scale, theme, tempo and the verified snapshot are constant within the
build. The map is discarded on return. Each clip keeps its own option, handler,
selection, position and focus semantics. Pattern clips bypass this path.

### Reproduce

Generate the [fixture](stress.md). Supply two trusted executables built with
the same profile in separate checkouts. Use Python 3.11+ and fresh output
directories; the default is six alternating pairs. Run with a quiet host.

```sh
python3 -B experimental/rune/tools/navigation_bench.py "$before" "$after" "$tmp/projects/stress-128-10000.rizz.json" "$tmp/ui"
python3 -B experimental/rune/tools/navigation_bench.py "$before" "$after" "$tmp/projects/stress-128-10000.rizz.json" "$tmp/submit" --submit
```

The [recording](https://github.com/anomalyco/rune/blob/be411453add75cc6c9fae62d627a54d7a4e9a8a3/crates/rune/src/motion_gate/gate.rs)
provides zero-based input indices. Count each once: scroll 3, Down press and
release 9/14, Up 15/20, zoom 21, pan 27. Exclude startup and idle samples from
the input statistic. The default compares settled PNG and JSON digests and may
skip intermediate rasterization. `--submit` forces rendering every tick. CPU
time through submission excludes display latency and GPU completion. Preserve
the per-run `sample.json`, `run.log` and `meta.json`; the full motion recording
can exceed 130 MiB per process and is removed after extracting timings.

### Linux debug, software Vulkan, timed null audio, 1280 × 720

The original 88-frame [replay](stress.md) includes a trailing second. It is a
useful check for extra animation after input, not a measure of interactive FPS:

| Run | Animating frames | CPU over 16.67 ms after startup |
|---|---:|---:|
| Baseline | 73 | 75 / 87 |
| Immediate viewport commits | 26 | 29 / 87 |
| Plus immediate hover | 2 | 19 / 87 |
| Plus shared compact canvases | 2 | 19 / 87 |

Each produced identical final PNG and tree bytes. SHA-256:
`251176198615357bafc9022147b19077683dbcb7926a607427d9cfca47cbac8e`
and `10146c0b91a090df6f98aa202bf7e2759ba95d79f99e8a175c44fe472d242980`.
No isolated frame-budget win established for canvas reuse.

One exploratory 28-frame [forced-submission pair](navigation-submission.json) (before first) recorded these
input CPU times in ms, in the order above:

| Build | Scroll | Down | Release | Up | Release | Zoom | Pan | Median |
|---|---:|---:|---:|---:|---:|---:|---:|
| Before | 1742.45 | 769.47 | 911.72 | 778.87 | 609.56 | 907.69 | 959.59 | 907.69 |
| After | 385.36 | 241.24 | 270.08 | 248.53 | 378.19 | 202.66 | 175.79 | 248.53 |

Both missed **27/27** post-startup frame deadlines under forced submission.
The target remains open. Repeat with release builds on the RTX laptop before
making a hardware claim. Next isolate view, layout and paint versus submission.

**Keep correctness and submission endpoints distinct.** The initial combined
benchmark rejected the first pair's PNGs. Both trees reported `animating=true`
at t=0.45 s (frame 27), the pan itself. The old view still had 3,304 elements,
including exiting clips, versus 1,270 for the direct viewport. `--settle` does
not advance an explicit 28-frame script past its last input. The default now
uses the original 88 frames and requires the expected viewport, no remaining
animation, exactly 369 visible clips, and equal PNG and tree SHA-256s. The
submission-only replay still ends on frame 27. Neither timing comparison drops
that input.

![Pan input on frame 27: previous above, revised below](screenshots/navigation-pan.png)

The two crops show the same virtual timestamp, 0.45 s. The earlier version
leaves old bar numbers and rows visible over the new content. After the change,
bar 29 is already aligned with the first visible waveform.

One corrected 88-frame pair passed (`navigation_bench.py` above with `--pairs 1`).
Both final SHA-256s matched the original replay. Median input frame time was
764.11 → 257.45 ms; both exceeded budget on 7/7 inputs. This and the 28-frame
trace are exploratory single pairs, not six-pair acceptance results.

### Paint attribution

```sh
cargo build -j 2 --locked --manifest-path experimental/rune/Cargo.toml --bin studio --features rune/frame-profile
RIZZ_PROJECT="$tmp/projects/stress-128-10000.rizz.json" RIZZ_AUDIO=0 RUNE_FRAME_LOG="$tmp/phase.jsonl" \
  "$profiled_studio" --scale 1 --size 1280x720 --fps 60 --frames 28 --script experimental/rune/tools/navigate.json
```

Using the resulting executable as `profiled_studio`, without motion-gate
recording, the 27 post-startup frames averaged 134.37 ms in paint versus
4.51 ms building the view, 2.20 ms inclusive layout and 26.74 ms encoding and
submitting. Phase durations overlap. During frames 10–13 CPU paint time was
209–219 ms despite zero commits, with the pointer down on a track navigation
button. A trial forcing immediate press motion did not help (146.12 ms average
paint) and was discarded. Next isolate paint invalidation and instance reuse
while holding controls, including the cost of independently clipped canvases.

## R-paint · six alternating pairs

The pinned [paint reuse implementation](https://github.com/anomalyco/rune/blob/be411453add75cc6c9fae62d627a54d7a4e9a8a3/crates/rune/src/runtime/paint/keep/copy.rs)
verifies reusable spans by painting again in debug. We retained the assertions
and tested `opt-level=2` for the Rune crate alone on `0e9ba73`, before adding
the song overview. Same Linux software Vulkan, timed null driver, 10k fixture,
28 forced submission frames, 1280×720, frame profiler on, motion gate off.
The [per-frame data](paint-six.json) includes hashes, inputs and run summaries.

| Median across six runs per build | Stock dev | Optimized Rune dev |
|---|---:|---:|
| Mean paint CPU, excluding first frame | 132.28 ms | 13.14 ms |
| Median paint CPU while held, frames 10–13 | 228.73 ms | 22.09 ms |
| Median input frame time | 287.82 ms | 88.34 ms |
| Mean encode/submit, excluding first frame | 28.92 ms | 39.91 ms |
| Missed 60 Hz deadlines | 27/27 | 27/27 |

The paired median input change was −202.21 ms. Encoding became more expensive;
the hardware target is still open. The first experimental build took 5m25s,
so the override is opt-in. Both builds produced the same settled 10k PNG and
tree hashes documented above. With the overview included, the default and
optimized 4× Night Market replays also matched each other byte for byte.

Build and retain the first binary as `$before` before building `$after`:

```sh
cargo build --locked --manifest-path experimental/rune/Cargo.toml --features rune/frame-profile --bin studio
cargo --config experimental/rune/paint.toml build --locked --manifest-path experimental/rune/Cargo.toml --features rune/frame-profile --bin studio
python3 -B experimental/rune/tools/paint_bench.py "$before" "$after" "$tmp/projects/stress-128-10000.rizz.json" "$tmp/paint"
```

Use matching UI revisions for pixel comparisons. The overview intentionally
changes zoomed screenshots and accessibility trees compared with `0e9ba73`.

## Linux development build: mixed-rate project loading

Stock dev exceeded a 120 s capture timeout on both Paper Lanterns and Neon
Cathedral. A longer run completed. The common expense is preparing a 48 kHz
resident cache from lower-rate media. A test on `4d04ef1` used the same
engine, input files, default null audio and software Vulkan with only
`--config 'profile.dev.package.rizz-media.opt-level=2' --config 'profile.dev.package.rubato.opt-level=2'`.
One sequential process-to-exit pass (`--snap --tree --scale 1 --size 1280x720
--settle`, with output paths) took Night Market 4.34 s, Afterglow Mix 2.23 s,
Gravity 6.63 s, Paper Lanterns 17.43 s, Neon Cathedral 15.18 s. These include
PNG encoding and teardown; they are **not** first-frame or release results.

An independent harness compared stock and optimized dev PCM after decoding and
resampling six whole WAVs (8, 12, 16.2, 18, 19.2 and 22.05 kHz → 48 kHz).
`cmp` matched all 29,367,388 bytes, SHA-256
`5fd29f8ca8a3dc6dc40af8e4f0d2753e13027e9274f0e351cf7e30e64d6187fb`.
Resample-only aggregate in that single run: 71.181 s → 2.197 s. Six inputs
cover the mismatched rates, not all 92 files. The two package overrides are
now nested dev profile settings. Loading remains synchronous. See the
[Windows harness](windows-bench.md) for the next independent comparison.
