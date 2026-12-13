# T-160 · Recording across interruptions (Linux)

## Policy and implementation

This follows up [0.1.1](recording-0.1.1.md) and the punch clock and
count-in/overdub follow-ups in `origin/main:docs/evidence/windows-performance-integration.md`
§§3, 8–9. The recording clock is the input stream, independent of both
monitor playback and the arrangement engine. During Recording/Finalizing
the transport displays the target plus current-pass duration, so it wraps
at each punch pass without issuing transport seeks.

* **Exact loss:** the callback numbers frames even when the writer queue
  cannot accept them. The writer fills holes with whole silent frames on
  all channels, including a trailing hole established only after the stream
  joins. This preserves all following frame offsets across passes and WAVs.
  Count-in and trim precede frame zero. Complete passes can still import.
* **Uncertain loss:** a CPAL input Xrun is latched for the next nonempty
  packet. A forward timestamp jump beyond the existing 5 ms Windows / 50 ms
  other tolerance, or a backward jump beyond tolerance, also breaks the WAV.
  The ordered control event carries the packet timestamp and an approximate
  resume frame (previous packet start plus elapsed time at native rate,
  never earlier than the last delivered frame). No attempt to fabricate an
  exact missing sample count from jitter. A flagged first packet starts
  a marked segment at the initial anchor. A regressing clock or an Xrun
  without a measurable gap still creates a separate segment for review.
  The writer can close an empty pre-opened file; it never offers an empty WAV.
* **Limits:** the ring reserves up to 32 control slots so a full audio
  queue usually still accepts a split. Exhaustion of even those slots stops
  capture rather than losing an anchor. Input timeout, hard device loss,
  a final Xrun without another packet, write and verification errors remain
  faults. Strict **Stop on input loss** (Timing, persisted with Save input
  preferences) keeps the prefix for review. The loopback timing probe is
  always strict. Optional output underruns retain their separate policy.
* **Size:** each float WAV is capped at `floor((2^32-1-128)/(4*channels))`
  frames (536,870,895 stereo; 1,073,741,791 mono), leaving header room.
  Rotate on the next frame, without restarting the input or count-in. The
  panel shows time left to the current WAV ceiling at the actual input
  rate, not free disk space. A pass boundary can rotate sooner.
* **Review:** the panel warns at the first affected take-frame position.
  Session Takes identifies missing ranges and shows segment offsets.
  For repaired or segmented takes the worker writes an ordered
  `Take-<first UUID>.take.json` beside the WAVs at finish: `offset` is the
  zero-based frame in the pass, `capture_ns` the triggering packet stamp
  when applicable, `silence` pairs are `[first WAV frame, count]`.
  Cross-file concatenation at a size split is sample-exact. Split takes
  stay in Session Takes for explicit review, avoiding simultaneous lane
  stacking or automatic multi-GiB decode. Individual clip imports use
  rounded project ticks. The arrangement is not a sample-exact multi-file
  stitcher. Session history still caps at 64; WAVs remain on disk. The
  sidecar is not a crash journal or read by the existing recovery browser.

### Basis

Microsoft's [GetBuffer contract](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer)
distinguishes device frame position, packet timestamp and discontinuity
flags. The app only gets a CPAL timestamp and errors, not a device frame
counter. T-159 separately handles ambiguous startup flags and reports
confirmed early gaps via Xrun. The app cannot count hardware samples from
that error. Exact-count startup injection tests the gate; the live exact
count source is rejected queue frames. Neither path relies on a global
diagnostic counter. Microsoft's [RIFF overview](https://learn.microsoft.com/en-us/windows/win32/xaudio2/resource-interchange-file-format--riff-)
defines independent four-byte container and chunk lengths. Rotation keeps
the existing float-WAV verification and recovery paths. All repair,
serialization, WAV I/O and verification happen off the data callback.

## Linux checks

From `task/T-160-recording` (base `907ba41`):

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/f160 CARGO_BUILD_JOBS=1 cargo test --locked -p rizzdaw --lib capture:: -- studio::takes:: --test-threads=1
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/f160 CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-ui --lib punch_clock_follows -- clip_overdub_anchors_at_right_click --test-threads=1
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/f160 CARGO_BUILD_JOBS=1 cargo test --locked -p rizzdaw --lib capture:: -- studio::takes:: overdub_here_latches recording_controls_clear_the_take_footer --test-threads=1
bash /tmp/opencode/rd-env rustfmt --edition 2024 --config skip_children=true --check apps/rizzdaw/src/capture.rs apps/rizzdaw/src/capture/{input,worker,device,review,panel,tests,worker/tests,panel/tests,review/recovery,timing/probe}.rs apps/rizzdaw/src/app/workspace/shortcuts.rs crates/rizz-ui/src/app_shell/{mod,transport}.rs
git diff --check 907ba41
du -sh /dev/shm/f160
```

First app run 57 passed; UI 2 passed; expanded app run **62 passed**, 0
failed after corrections. Formatting and diff checks clean; target 1.9G.
Four existing unused workspace dependency warnings. The input-only ALSA
fixture intentionally lacks playback. One expanded invocation timed out
waiting on Cargo's build lock. Two intermediate runs each had one failure
(59/60 and 60/61): the unpaced ALSA null fixtures reported host scheduling
gaps. A gap wholly inside count-in now warns without assigning a false WAV
anchor. The virtual tests check either a complete clean file or explicit
timestamped, non-overlapping segment offsets ending on the exact punch
frame. A deterministic separate test requires a clean WAV after a count-only
gap. Full workspace gates are left to integration.

Fixtures include allocation-guarded input, startup Xrun and exact loss,
strict prefix, known overflow across two 25-frame passes, stereo rollover
at three frames including trailing loss, readback of marked ranges, and
off/one/two counts with all 96,000 post-count samples checked at 120 BPM.
The app harness clicks **Overdub here** and checks the armed track, beat,
idle input and undo history; Studio tests cover actual WAV import/undo.

## Windows acceptance still needed

1. Integrate T-159. Use a real input at 48 kHz; opening Record or choosing
   **Overdub here** must not activate it. Right-click a nonzero beat on an
   existing clip, record there, verify one new clip on that track, original
   intact, undo/redo and next destination reset.
2. At 120 BPM punch bars 1–5, four passes, Play along. Repeat with count-in
   off, one and two bars (0, 96,000, 192,000 frames). Verify the displayed
   position advances and wraps, count-in is excluded, and each clean WAV
   contains 384,000 frames. Listen with headphones. Cancel during count-in.
3. Repeat with controlled disk stalls, flagged packets early and mid-take,
   strict off/on, and unplug. Compare a known impulse train with the WAVs,
   warning positions, silence ranges and anchor metadata. Do not equate an
   ambiguous startup flag with proven loss. Verify partial-file review and
   reconnect. Check wired loopback separately at two buffers.
4. With adequate free space record past the stereo cap; check remaining-time
   reset and verify the last frame of part 1 and first frame of part 2 are
   consecutive on the input grid. Repeat stopping exactly on the boundary.
   The Linux fixtures lower the file cap; they do not exercise a real 4 GiB
   write, long-duration throughput, hardware drift or native UI rendering.

## Isolated integration run at `08cc9ab`

In the `rd-env` environment, with `CARGO_TARGET_DIR=$PWD/target`, three
build jobs, `RUST_TEST_THREADS=1` and the standalone Inspire journeys lock:

```sh
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
xvfb-run -a bash scripts/check-linux.sh
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked -- --nocapture
cargo build --locked --release -p rizzdaw-cli
cli="$CARGO_TARGET_DIR/release/rizzdaw-cli"
for p in link mcp create pulse mix-map live-midi afterglow sound; do python3 -B scripts/check-$p.py --cli "$cli"; done
python3 -B examples/factory/generate.py "$cli" --check --render
python3 /tmp/opencode/foundation-showcase.py "$cli"
```

Gate exit 1: nine shell tests compared Linux output to Windows images
before T-163. No other failures: formatting, strict Clippy, persistence
faults, dependency policy, cleanroom, builds, 16 journeys, eight probes
and factory byte/render checks passed. The local driver equivalent to
T-163's `tools/check-renders.py` verified all six 48 kHz PCM24 showcase
hashes (512/4096), unchanged levels and zero clipping.
