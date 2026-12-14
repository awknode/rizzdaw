# Rune timeline and mixer stress projects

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
