# T-181 / Q1 — independent Float32 comparison (Linux)

## Integrated candidate · `0030401`

Compared the dev CLI (SHA-256 `6fa700af8847a96fd65dcdc16f4382310620a1c113f5dd0fb34d605896d6d303`)
with the preserved serial resident `8732795` reference on the same Linux VM.
The candidate was copied from `/dev/shm/core/debug/rizzdaw-cli` before
retiring that build directory. Used the same fixture plugin as the reference.

```sh
bash /tmp/opencode/rd-env python3 -B tools/render-parity.py /tmp/opencode/q1-0030401/rizzdaw-cli /tmp/opencode/q1-0030401/full --revision 003040155ba5e344ffdc6ad8214106cd6914db31 --profile dev-debug0 --plugin /dev/shm/c181/debug/librizz_test_plugin.so --baseline /dev/shm/c181/base
```

Exit 0. All **80 renders and 160 comparisons** passed, including Gravity.
40 whole-file repeats, 80 block pairs and 40 same-host baseline comparisons
were identical. Maximum error 0, RMS null 0, zero changed words. Report
`full/report.json` SHA-256 `cae7e68f0f80c20ef05726d6f9508b87fa2f80ea2f05c23b7603c565ceff6ed0`.
The result is specific to this build, the default paths and this host.

### PCM24 follow-up at the same candidate

From `arch-delivery`, copied the unchanged `examples/showcase` directory
to `/tmp/opencode/q1-0030401/pcm24/examples/showcase`. With the working
directory set to `/tmp/opencode/q1-0030401/pcm24`, the equivalent command
under `rd-env` was:

```sh
TMPDIR=$PWD LOCALAPPDATA=$PWD/profile nice -n 10 python3 -B /home/mojo/projects/rizzdaw/rizzdaw-wt/arch-delivery/tools/check-renders.py /tmp/opencode/q1-0030401/rizzdaw-cli
```

Exit 0: Gravity, Neon Cathedral and Paper Lanterns each matched the original
Linux PCM24 SHA-256 at 512 and 4096 frames. All six were unclipped. The
project and reference checker match the baseline source. See the baseline
digests below. Local log: `/tmp/opencode/q1-0030401/pcm24.log`.

**Linux Float32 and PCM24 baselines complete.** Serial, resident CLI from clean `87327959d0398a707e6cd34f948da75589afded9`,
build started before any edits. Red test `2af4cf1`, tool `b3fdcdf`, quick diagnosis and
further tests `643880a`. Candidate build, candidate SHA and review belong to the
coordinator. This branch changes no runtime path. Revert by omitting the tool.

Linux 6.12.113+deb13-cloud-amd64, x86_64 GNU, glibc 2.41, rustc 1.100.1
(20ddd0171, LLVM 23.1.5), unoptimized dev, debug info off, incremental off,
one build job, busy shared VM. Local transient artifacts under `/dev/shm/c181`:

* `debug/rizzdaw-cli` SHA-256 `c916288eaa3ea240d49890914df46a6ed18f452e30bc2fdf71cff21e918e39ee`
* `debug/librizz_test_plugin.so` SHA-256 `5bb6487701487bea5966de8e198561897aeafe9f89be38df661db893a1f91a2b`
* `quick/report.json` plus `quick/src` and both WAVs per setting; `self/` and
  `recheck/` are same-binary controls. `base/` is the longer showcase run.

## Reproduction

From `arch-Q1`. Use fresh output paths. `rd-env` sets up the local offline toolchain;
the Python tool uses only the standard library. Use only the trusted repository
fixture binary: the scanner probes it explicitly with `--one`, the tool records its
descriptor and file identity in a private v1 cache, and the CLI loads native code.
Keep the **same plugin binary** for both builds on one host.

```bash
b=/dev/shm/c181
sha=87327959d0398a707e6cd34f948da75589afded9
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/c181 CARGO_BUILD_JOBS=1 cargo build --locked -p rizzdaw-cli -p rizz-test-plugin
python3 tools/test_render_parity.py
bash /tmp/opencode/rd-env python3 tools/render-parity.py "$b/debug/rizzdaw-cli" "$b/base" --revision "$sha" --profile dev-debug0 --examples ../core/examples --plugin "$b/debug/librizz_test_plugin.so"
bash /tmp/opencode/rd-env python3 tools/render-parity.py "$b/debug/rizzdaw-cli" "$b/quick" --revision "$sha" --profile dev-debug0 --generated-only --plugin "$b/debug/librizz_test_plugin.so"
```

For immediate candidate comparison, provide the separately built dev CLI and
its git SHA. The control used this command with the pristine CLI and SHA, outputs
`$b/self` then `$b/recheck`. To include Gravity use `--examples ../core/examples`
instead of `--generated-only`, `--baseline "$b/base"`,
and another new output directory. Never substitute a candidate as its own reference.

```bash
bash /tmp/opencode/rd-env python3 tools/render-parity.py "$CANDIDATE_CLI" "$b/candidate" --revision "$CANDIDATE_SHA" --profile dev-debug0 --generated-only --plugin "$b/debug/librizz_test_plugin.so" --baseline "$b/quick"
```

## Reference and checks

Reviewed Microsoft's [RIFF chunk layout](https://learn.microsoft.com/en-us/windows/win32/xaudio2/resource-interchange-file-format--riff-)
and [WAVEFORMATEXTENSIBLE](https://learn.microsoft.com/en-us/windows/win32/api/mmreg/ns-mmreg-waveformatextensible).
Validate little-endian IEEE float (including extensible stereo), chunk boundaries
and padding, rate, frame stride, count and finite samples. Reject silence or any
sample at or beyond full scale on these headroom fixtures. Compare **entire WAVs**
for repeats. For block pairs use R-ENG-06 max absolute error ≤1e-6, checking all
ten pairs of 64, 256, 480, 512, 4096. No alignment correction, gain fit, dither
or normalization. Detect exact zero-padded shifts independently per channel
from both ends, including cropped signals below the delta threshold.
Same-host candidate checks require exact sample bits per block. `--cross-host`
labels host/plugin changes and still fails sample-bit drift. Metadata-only changes
are distinct from sample changes; either breaks repeat determinism. `report.json`
records settings and source hashes, WAV/data SHA-256, peak, clipping, elapsed
render time and each null (max, RMS over all samples, changed words including
signed zero, zero-based first frame/channel). The profile is operator-supplied.

Generated v1 projects use fixed IDs and integer-only mono 48 kHz PCM16: 16384
frames, first sample 16384, silence until frame 4096, then a 192-sample-period
decaying triangle hit. Media SHA-256 `acda23f46b4f3c31311e9461349d5c71bedd79bf5d6dba5333d96f31452d29a5`.
The BLAKE3 in the projects was computed once with the locked Rust dependency.
At 120 bpm one tick is 25 frames. The gain, impulse and plugin expectations come
from that timing, 10^(dB/20), the centre-pan law and the test plugin's RZTP
state. No CLI analyzer, renderer or production WAV parser computes these values.

| Case | Frames | Check | Serial data SHA-256 prefix |
|---|---:|---|---|
| gain | 12500 | −6 dB, first hit at 500 | `119dda03fbc28dd8` |
| impulse | 26000 | one impulse at 24000 | `db6d9619fb8f0854` |
| compressor | 12500 | −28 dB threshold, 6:1, 1/50 ms | `5869c26805f71afe` |
| plugin | 26000 | half gain + dry, PDC coincidence at 24064 | `ac0f021f9f78aa3c` |
| overlap | 12500 | nested impulse replaces hit at 1025, hit resumes at 1525 | `b94e330198b1439b` |
| automation | 12500 | pan moves left to right then centre | `18b6873d815be7a7` |
| drums | 4128 | 750 bpm; retriggers at 256, 320, 480, 512, 4096 | `644db303cefb29b1` |

`quick` exit 0: 70 renders, **105 identical** (35 whole-file repeats, 70 block
pairs), zero clipped, max and RMS null 0, zero differing words, no first mismatch.
`self` and `recheck` exit 0 each: 70 renders and 140 comparisons including 35
against `quick`. These exercise the comparison path only. The quick baseline took
6.56 s summed CLI wall time, not a benchmark. This generated-only fallback omits
Gravity because even a two-bar debug export took minutes on this host. The first
Gravity 64-frame run (144 bpm, 160000 frames) parsed successfully, peak
0.223520294, zero clipped, sample SHA-256 `2d8660a5c5d2be445b94faa3e15d3d607fa9cee12690e93d600fde12ea348227`.

`python3 tools/test_render_parity.py`: red exit 5 (missing tool), then exit 0,
12 passed. The four-frame vector `(0,0),(.5,-.25),(0,0),(0,0)` delayed by one
frame has first difference `[1,0]`, four changed words, max .5 and RMS √(.625/8).
Other mutations cover gain, invalid headers and extension, NaN/±Inf, repeated
render metadata, partial and truncated frames, clipping, silence, signed zero,
threshold straddling and incompatible reference settings.

### Review follow-up

`python3 tools/test_render_parity.py` reproduced the review issues at `5c8e881`
(exit 1, six failures and one error including subtests). After fixing both and
adding a leading-crop case, exit 0, **17 tests passed**. With a fixed .5 left
impulse, moving the 5e-7 right impulse ±1 or ±5 frames now fails alignment.
The overlap check decodes both channels: either sign of zero is silent, so a
signed-zero gap passes and a silent resume fails. No Rust rebuild.

```bash
bash /tmp/opencode/rd-env python3 tools/render-parity.py "$b/debug/rizzdaw-cli" "$b/review" --revision "$sha" --profile dev-debug0 --generated-only --plugin "$b/debug/librizz_test_plugin.so" --baseline "$b/quick"
```

Exit 0, 70 renders and 140 comparisons passed (`review/report.json`).

The full baseline subsequently exited 0 (`base/report.json`): **80 renders,
120 identical comparisons** including Gravity. Rechecked the saved files with
the corrected oracle `9bd41d1` using Python `runpy.run_path`: verified `sources`
against the manifest, ran `parse` and `check_signal` on every file, verified each
container hash and repeated `compare` for 40 repeats and 80 block pairs. All 120
were identical. All ten Gravity Float32 renders had 160000 frames and container SHA-256
`6469c635ec7ac9c415b08c1b2ef28e9d2a904a8ce1bf4145510d96e075f54e73`.

Separate Paper Lanterns timing probe: `time bash /tmp/opencode/rd-env "$b/debug/rizzdaw-cli" render "$b/pcm24/examples/showcase/paper-lanterns/Paper Lanterns.rizz.json" "$b/smoke/paper.wav" --block 64 --rate 48000 --range 0.125 --plugin-cache "$b/smoke/cache.json"`
exited 0 in 21m49.961s wall time. The oracle parsed 20000 stereo Float32 frames,
peak 0.251149505, zero clipped, sample SHA-256
`9b32d063dfb74f108ccfd0f7db4db63b94e1a365aeabc1fbd0b7e098cf63b767`.
This single short export illustrates the debug-host cost; it does not establish parity.

## Existing gates and remaining evidence

Cargo commands below used `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/c181 CARGO_BUILD_JOBS=1`.
The build above exited 0 (four existing unused workspace dependency warnings).
The following exited 0 with no failed or ignored tests:

* `cargo test --locked -p rizz-engine --test transport --test routing_time --test playback --test rt_safety`
  — 47 passed (10 + 4 + 14 + 19), including latency, wrapping and seek during
  playback, block-size independence, overlap, allocation guards and fallback silence.
* `cargo test --locked -p rizz-engine --test plugins` — 8 passed including actual
  fixture latency compensation, half gain and missing-plugin fallback (`plugins.log`).
* `cargo test --locked -p rizz-persist --features fault-injection` — 76 passed (`fault.log`).
* `cargo test --locked -p rizz-audio-io` — 52 passed (`audio.log`).
* `cargo fmt --all -- --check`, `cargo deny --offline check licenses bans advisories`,
  `bash /tmp/opencode/rd-env pwsh -NoProfile -File scripts/cleanroom-check.ps1`, `git diff --check`.

Separate **unchanged** PCM24 check, disposable copy of all three showcases,
512/4096, 48 kHz. Run from the sparse checkout with a fresh `b` as above:

```bash
mkdir -p /dev/shm/c181/pcm24/examples
cp -r ../core/examples/showcase /dev/shm/c181/pcm24/examples/
bash /tmp/opencode/rd-env env TMPDIR=/dev/shm/c181 LOCALAPPDATA=/dev/shm/c181/profile python3 -c 'import os,runpy; tool=os.path.abspath("tools/check-renders.py");os.chdir("/dev/shm/c181/pcm24");runpy.run_path(tool,run_name="__main__")' /dev/shm/c181/debug/rizzdaw-cli > /dev/shm/c181/pcm24.log 2>&1
```

PCM24 exit 0 (`pcm24.log`): all six renders matched their existing references,
zero clipped samples. For each song the WAV hashes were identical at both block sizes.

| Song | Frames per render | SHA-256 at 512 and 4096 |
|---|---:|---|
| Gravity | 5440000 | `93e029c363475802a369b23d022549441f8c8fdfb9773355b44ddba0874bfb27` |
| Neon Cathedral | 6451200 | `0740e2755f8a11ffe2888d5453b1c6f7cc5d4d69ef5c299cf8b1b00e115d2156` |
| Paper Lanterns | 5760000 | `1704522f2a1b34092c3eea9660d5b086475d224cf98fd6741ee0fc0bf5892344` |

No change to exact references. The historical [cross-machine PCM24
mismatch](windows-foundation-integration.md#cross-platform-render-investigation-showcase-pcm)
remains open for owner decision; same-host results cannot settle it.

`timeout 90s bash scripts/check-linux.sh` exited **124** during workspace clippy
after fmt (`linux.log`); resource-bounded because the sparse worker shares a
nearly full disk and tmpfs with other builds. `bash /tmp/opencode/rd-env powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
exited **127**, no Windows PowerShell. Pending: full workspace gate, Windows/MSVC,
cross-host renders, external plugins, GUI/ignored journeys, soak and release perf
probe. No device or reference-machine measurements, 256-frame acceptance or
worker/streaming performance claims. Run the integrated verification packet on
the candidate with the coordinator.
