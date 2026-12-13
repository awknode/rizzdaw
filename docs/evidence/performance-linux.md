# Performance · Linux development verification

This candidate includes Compose `62e2091` plus the [Rhythm and Performance
workflows](../performance.md). It is not a Windows acceptance result or a
release. The public download remains v0.1.0.

## Integrated checks

Run from `rizzdaw-wt/performance`. The local `bash /tmp/opencode/compose-run`
wrapper selected the Linux toolchain and shared build target. After the
specialist worktrees finished, `cargo clean -p rizzdaw -p rizz-ui -p
rizzdaw-cli -p rizz-engine` removed their artifacts before the integrated build.

```sh
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked -- --nocapture
```

- Build passed. The standalone journey run passed all 16 tests with the
  local journey lockfile and `target/debug` pointing to the integrated build.
- Final serialized preflight: formatting, strict workspace Clippy, persistence
  fault injection, dependency policy and clean-room checks passed. The desktop
  library passed 225 tests with four ignored, and the UI library passed 135.
  Only the shell snapshot target failed.
- An early parallel run reported an input timestamp gap on the ALSA null
  device. The serialized run passed the capture tests. The production gap
  check was retained. An initial Clippy diagnostic on a test's fixed-size
  chunks was corrected.
- The Linux preflight exits nonzero. Seven `rizz-ui --test shell` GPU
  comparisons differ from Windows references: demo and gallery at both
  sizes, devices dock, empty main window and palette/shortcuts. The same
  names failed on Compose. Pixels are not presumed equivalent. No reference
  images were replaced.

All seven integration probes passed:

```sh
python3 scripts/check-afterglow.py
python3 scripts/check-link.py
python3 scripts/check-mcp.py
python3 scripts/check-mix-map.py
python3 scripts/check-pulse.py
python3 scripts/check-create.py
python3 scripts/check-live-midi.py
```

Afterglow PCM24 matched at 64, 512 and 4096 frames per block:
`90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.
The create probe planned, applied, reopened and rendered the 17-operation
catalog. The agent rack tests additionally exercise second-page content,
inspection, a single-pad WAV and rejection of an out-of-range pad.

## Native Linux exercises

- In Afterglow Live, changed the pattern to 32 steps and printed four
  independent pad WAVs, each 1,536,068 bytes at 48 kHz stereo float.
- Rendered `examples/glass-ferry.json` at 110 BPM twice and with `--pad 1`
  through `--pad 6`. Each WAV was 418,909 stereo frames. The two full
  renders were byte-identical; all stems had signal. The full mix peaked
  at −1.38 dBFS. This verifies sample values, not a listening test.
- Used Xvfb and a private PulseAudio virtual input to record two one-bar
  passes at 120 BPM. Each WAV was 384,068 bytes. Dragged the first half
  of Take 1 into the comp; both original waveforms remained available.
  See the [native captures](../performance.md#pick-the-best-phrases).
- A separate longer Play along exercise reported **Monitor / click output
  interrupted** during capture. Recording continued. This did not establish
  reliable backing output, timing or drift on a physical interface.

## Deferred native Windows session

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
could not run on Linux (`powershell` missing, exit 127). Before integrating
`preview/performance` into `main`, use a local MSVC checkout. Build the
three packages above, run that gate, investigate the snapshots visually,
and repeat the [Compose acceptance checks](../compose.md).

1. Exercise bank drop, undo, WAV save/reload, edits beyond bar 1 and pad 4,
   linked clip updates and separate stems. Listen for unexpected timing,
   truncated hits or changes to legacy songs. Check scaled and compact views.
2. Verify input selection, arming, meter release, cancellation and recovery
   on WASAPI. Measure wired loopback at two buffer sizes. Check backing
   through pre-roll and eight passes, including output loss and recovery.
3. Compare a comp before and after undo, Collect and Save, reopening and
   export. Check partial takes without altering the originals. Repeat the
   journey and integration probes, persistence fault injection and real-time
   performance checks. Physical MIDI and third-party CLAP acceptance are
   also outstanding.
