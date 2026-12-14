# T-190 · L2 · Saved range review (Linux)

Assigned `task/T-190-L2`, HEAD `61a7606` including L1 `7d9e218`;
red `e7a4d59`, implementation and fixtures `807eea5`. Re-review pending.
See the follow-up below for the two subsequent independent review fixes.
Baseline `render --range` is a duration from zero and can load external effects;
`analyze` needs a WAV. The new local action is opt-in:

```sh
rizzdaw-cli inspect Song.rizz
rizzdaw-cli review Song.rizz --revision "$revision" --start 961 --end 1920 --track "$id" --cancel-file stop
```

Use the exact revision and track IDs from inspect. Repeat `--track` for
another dry source or omit for master alone. Create `stop` to cancel; the CLI
never creates or removes that file. JSON v1 on stdout with `revision`,
`block_frames`, `output_latency_frames`, dry policy and nested [L1 report](T-183-linux.md).
Errors on stderr only (64 usage, 2 invalid/stale/unsupported/limit, 3 missing
relative media, 4 I/O/cancellation/analysis). No partial analysis on refusal.

## Clock and interpretation

Private linear document; absolute ticks [start,end), 960 PPQ, separately
rounded via ConstantTempoMap as in the compiler. Project rate 8–96 kHz (0
defaults to 48 kHz), 512-frame blocks. Each pass uses a fresh real plan and
OfflineRenderer from frame zero. Trim after processing; never seek or split
a block at the left edge. Master includes mix, inserts, automation, returns,
mute/solo and sidechains. Its clock is the unnormalized Float32 export clock.
Dry passes keep clips, instruments native to clips, gains and fades; fresh
unity centered tracks and master remove mix, FX, mute/solo, automation and
routing. Delay dry audio to the master output by device latency, including
the compensated paths through groups/keys and master chain. `output_latency`
follows `plan::connect` in plan order; revisit if that graph changes. Echo
time is musical, not latency. Symbolic attacks stay on the original schedule.
Dry tracks are independent audition evidence, not mix stems. Buses have no
dry tap. In-context comparisons and reconstruction are explicitly unavailable.

## Security, limits and reuse

- Revision = BLAKE3 of exact saved bytes. Decode that private buffer. Refuse
  external slots anywhere (including first, later, disabled, muted, master,
  CLAP and VST3) before accessing media. No plugin host, restore, scanner,
  export worker or trust options; compile only with `NoPlugins`. Refuse
  layered racks, future read-only files, load and compile warnings rather
  than risk unknown expansion, missing routes or fallback audio.
- Snapshot digest: BLAKE3 derive-key context `org.rizzdaw.review.snapshot.v1`,
  raw revision digest, then sorted referenced media UUID bytes and verified
  raw BLAKE3 digests. Includes synth backings as export does. Ignore unused
  pool items. Read regular project-relative files only; no absolute fallback,
  parent traversal or symlink components in media names. Hash, preflight and
  decode the same bytes; reread all dependencies and saved revision after
  analysis. Never output paths, labels, state or samples. No temporary files,
  writes, audio device or callback changes.
- Primary sources: Microsoft [RIFF](https://learn.microsoft.com/en-us/windows/win32/xaudio2/resource-interchange-file-format--riff-)
  defines chunk lengths excluding headers and word padding; [WAVEFORMATEX](https://learn.microsoft.com/en-us/windows/win32/api/mmeapi/ns-mmeapi-waveformatex)
  defines PCM block alignment as channels × bits/8. Restrict this first
  decoder to canonical contiguous fmt + data WAV, mono/stereo PCM16/24/32
  or Float32, 8–192 kHz. Check actual bytes, geometry and declared metadata
  before allocating sample planes. Hound reads memory; existing rizz-media
  sinc resampler handles rate conversion. Reject nonfinite inputs. Other
  formats, extra chunks, ambiguous layouts and missing files fail closed.
- 2 MiB project stored and expanded, 64 tracks, 128 devices, 256 media,
  1,024 clips; 8 selected IDs plus master, 300 s from origin, 32M total
  rendered frames including pre-roll. L1 limits: 4.8M selected frames per
  signal, 24M total. Before decoding: 96 MiB total source bytes, 16M native
  and 16M converted frames (ceil per file); 256 MiB buffer budget charges
  source bytes, native and converted planes, stereo selections and six
  stereo seconds/device at ≥48 kHz. This is not an RSS bound: project
  parsing, compiler, graph delays, meter and resampler scratch are separate.
  Cooperative 120 s deadline and optional cancellation checked across file
  reads, decode, resample, passes, blocks, L1 and final validation. Synchronous
  filesystem calls, hashing, project parsing and compilation can delay exit.
- A3 can extract `render::Selection` and `Audio` with an approved private
  boundary, using the actual private document and verified resident media.
  L3 must supply its own confinement and timeout. Local CLI assumes trusted
  directories: no atomic multi-file read, hostile writer protection, hard
  link or platform redirect confinement. A change restored between reads
  or after a final check can escape detection; analyzed PCM still comes from
  the verified bytes. No bridge or cache enabled. On failure, shorten the
  range, use master-only, restore original WAVs or inspect again. Never
  automatically retry through ordinary render. Rollback: omit `review` or
  revert `807eea5` then `e7a4d59` together.

## Targeted results

Linux `6.12.113+deb13-cloud-amd64`, AMD EPYC 7742, shared host. Exact Cargo prefix:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/c190 CARGO_BUILD_JOBS=1 cargo
```

| Arguments / separate command | Result |
|---|---|
| `test --locked -p rizzdaw-cli --test review` | Red twice: exit 101, 1 failed, unknown subcommand, CLI exit 64. Initial green exit 0, 1 passed. |
| `test --locked -p rizzdaw-cli --bin rizzdaw-cli review` | Exit 0, 1 passed, 9 filtered. |
| `test --locked -p rizzdaw-cli --bin rizzdaw-cli --test review` | Exit 0, intermediate 12+4 then 13+4; final 13+4 passed, 0 failed/ignored/filtered. |
| `test --locked -p rizz-engine --lib analysis` | Exit 0, 13 passed, 0 failed/ignored, 41 filtered. |
| `fmt -p rizzdaw-cli` and `fmt --check -p rizzdaw-cli` | Exit 0. |
| `clippy --locked -p rizzdaw-cli --bin rizzdaw-cli --test review -- -D warnings` | Exit 0. |
| `clippy --locked -p rizzdaw-cli --tests -- -D warnings` | Exit 101, chunks_exact_to_as_chunks in test; switched to as_chunks. Rerun exit 0. |
| `build --locked -p rizzdaw-cli` | Exit 0. Cargo separately warns about four existing unused workspace dependencies. |
| `git diff --check 61a7606` | Exit 0. |

Generated fixture: 120 BPM/48 kHz, sustained synth through an automated
fader and Echo send, boundary onsets at 961 and 1920, muted PCM16 pulse and
128-frame master limiter. Against ordinary full Float32 worker export,
all 23,975 selected stereo frames [24025,48000) equal, max delta 0. Exactly
one selected onset (velocity 100), pulse at relative frame 128. Tests also
exercise saved loop removal on copy only, stale revision, disabled/first/
later/master plugins before missing media, budgets, malformed headers,
same-size replacement during work, cancellation in pre-roll and via sentinel.
Fixture sources SHA-256 (`sha256sum`):

- `apps/rizzdaw-cli/src/review/tests.rs` `2ec9900e6c169faccc0a6c9da733ad33152cc6b3e3c7518527382523c1166469`
- `apps/rizzdaw-cli/tests/review.rs` `739fb2d51f6d386a1f03b378800596a77749c644f2f2f2fe1f5a2d0e35af7b1d`

### Local cost probe

Read-only Night Market JSON SHA-256 `37ca8816bb0d8f980e212ce43ce771388ad50b0a4d2639e900714841d165b996`.
`inspect` and short master smoke `[961,1000)` exited 0 (frames 24025..25000).
Then `python3 -` with this body exited 0; debug elapsed seconds including
subprocess, verification, decode, pre-roll and serialization. Raw stdout
summarized below, no retained project copies, WAV or build target.

```python
from subprocess import check_output
from time import perf_counter
from hashlib import sha256
import json
b='/tmp/opencode/c190/debug/rizzdaw-cli'
p='../core/examples/night-market/Night Market.rizz.json'
s=json.loads(check_output([b,'inspect',p]))
args=[b,'review',p,'--revision',s['revision'],'--start','961','--end','1920']
ids=sum((['--track',t['id']] for t in s['tracks'][:2]),[])
for extra in [[],ids,ids,[]]:
    start=perf_counter()
    data=check_output(args+extra)
    duration=perf_counter()-start
    report=json.loads(data)['report']
    print(len(extra),round(duration,4),len(data),sha256(data).hexdigest(),report['snapshot_id'],report['frames'],[v['sample_peak'] for v in report['audio']])
```

Master baseline 3.5604 s, +2 dry 3.9369 s, +2 dry 4.5967 s, master 4.0402 s.
Each repeat identical: master 1,288 bytes SHA-256 `51b25069de3ced4781fad716440cb8676c1c38765390560cba21674710715a0c`;
three taps 3,055 bytes `9e270ad12765cd4a6be13b7e6f850ef3e77d951fd4b222bb9c1c342182c5497d`.
Snapshot `51122310e4cee231c410321bc6b2f98de92230ddc50e2b736ba10d28e38e3f2d`,
master sample peak 0.22934257984161377, dry peaks 0.0944088026881218 and 0.
Diagnostic only. No release speed, Windows, hardware, listening, live plugins,
cross-rate parity, complete CLI/workspace or OS gates, persistence injection,
UI, MCP or integrated journey checks in this targeted sparse assignment.

## Independent review follow-up

Base `311e2e6`, red `a5a337e`, fix `6719deb`. An injected media fault in
pre-roll exercised the real engine's caught panic and silence substitution.
The CLI now checks fault state, active plan and exact playhead advance after
each block before trimming any tap. A failure discards the review with
`render_fault` (exit 4). A future-version or null live recipe on an unselected
track sharing a WAV with a regular clip now returns `unsupported_pattern`
(exit 2). A single extra compile of only pattern-tagged clips with no cached
audio exposes backing fallback via the actual synth parser. No additional
render pass or engine changes. Earlier timings predate this extra compile.

Same Cargo prefix as above:

- `test --locked -q -p rizzdaw-cli --bin rizzdaw-cli review::tests::rejects_` → red exit 101, 2 failed, 13 filtered.
- `test --locked -p rizzdaw-cli --bin rizzdaw-cli --test review` → exit 0, 15 unit + 4 integration passed, 0 failed/ignored/filtered.
- `clippy --locked -q -p rizzdaw-cli --tests -- -D warnings`, `fmt -p rizzdaw-cli` and `fmt --check -p rizzdaw-cli` → exit 0; same workspace dependency warnings.
- `git diff --check 311e2e6` → exit 0. Updated unit fixture SHA-256 `6864b06bf217fe39813d5f4ac98db39f32bb3c4b252f8b1f10d0c4070f7070dd`.

No new Windows, release, performance or workspace gate runs. For rollback
remove the follow-up and original L2 commits together; do not enable the
earlier review implementation with these two known fallback paths.
