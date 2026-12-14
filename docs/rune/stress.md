# Rune timeline and mixer stress projects

For a scripted studio trace, generate the fixtures below, then run:

```sh
export RIZZ_PROJECT="$tmp/projects/stress-128-10000.rizz.json"
RIZZ_AUDIO=0 cargo run --locked --manifest-path experimental/rune/Cargo.toml --bin studio -- \
  --scale 1 --size 1280x720 --script experimental/rune/tools/navigate.json --settle \
  --tree "$tmp/navigation.json" --snap "$tmp/navigation.png"
python3 -B experimental/rune/tools/tree_check.py --selected none "$tmp/navigation.json"
```

Expected: scroll to the end, try another Down, then Up; rows 119–127 of 128
must be visible. Pointer zoom and pan leave the display at 2× with bar 29
the first label. The original selection is offscreen. Linux software Vulkan,
debug, one run alongside gallery generation: 88 frames, first frame 764.10 ms,
CPU p50 194.309 ms, p95 990.054 ms, p99 1138.267 ms; **75/87** post-first
frames exceeded 16.67 ms. Final tree: 369 visible clips, 15 focus stops,
minimum text contrast 5.421:1. This fails the frame target in this environment.
Repeat without contention and on matched native release builds. Profile
per-lane paint reuse, shape count and composition before selecting a new path.

## Generation

From the repository root, use Python 3 and a fresh temporary directory:

```sh
tmp=$(mktemp -d)
python3 -B experimental/rune/tools/stress.py "$tmp/projects"
```

On Windows (PowerShell):

```powershell
$out = Join-Path $env:TEMP ("rune-stress-" + [guid]::NewGuid())
py -3 -B experimental/rune/tools/stress.py $out
```

The argument is required. Its parent must exist and the output directory must
be new. The generator creates files exclusively and never clears a directory.
Use a fresh path after an interrupted run. Keep the four copied WAVs beside
the projects when moving them. No package installation or build is required.

| Project | Tracks | Clips | Bars |
|---|---:|---:|---:|
| `stress-8-64.rizz.json` | 8 | 64 | 8 |
| `stress-32-256.rizz.json` | 32 | 256 | 8 |
| `stress-64-512.rizz.json` | 64 | 512 | 8 |
| `stress-128-1024.rizz.json` | 128 | 1,024 | 8 |
| `stress-128-10000.rizz.json` | 128 | 10,000 | 79 |

Compare the first four for track scaling and the last two for timeline
scroll and zoom at the same track count. The last layout has 79 clips on
the first 16 tracks and 78 on the remaining 112. Follow the
[measurement protocol](performance.md) with the same project in both frontends.

Each file uses the normal `.rizz.json` schema for loading an immutable document.
The generator repeats the four dry tracks from [Afterglow](../../examples/afterglow/),
splitting each phrase into one-bar clips (3,840 ticks, 96,000 frames). The
break restarts after two bars. Track gain compensates for duplicated layers.
Media IDs, hashes, relative filenames and timestamps come from the source;
project, track and clip IDs are deterministic UUIDs. Identical inputs yield
byte-identical projects across output paths. This workload shares four mono
WAVs; use a separate workload for unique-media or effects-chain measurements.

## Checks

Run the standard-library tests, then use an existing CLI on the generated
projects to check persistence and render the first bar with the copied media:

```sh
python3 -B experimental/rune/tools/stress_test.py
for f in "$tmp"/projects/*.rizz.json; do
    rizzdaw-cli validate "$f" || exit 1
done
rizzdaw-cli render "$tmp/projects/stress-128-10000.rizz.json" "$tmp/first.wav" --range 1
```
