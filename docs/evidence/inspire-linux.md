# Sound + Inspire · development verification

`preview/inspire` builds on Performance `19c3a00`, including Compose. The
public Windows release is still v0.1.0. Run from the Inspire checkout. The
local `bash /tmp/opencode/compose-run` wrapper set the pinned Linux tools,
library paths, Vulkan and a shared target. After specialist work ended, the
integrator cleaned the affected workspace crates to avoid stale fingerprints.

```sh
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked -- --nocapture
python3 -B examples/factory/generate.py target/debug/rizzdaw-cli --check --render
```

- Build succeeded. Formatting, strict all-target Clippy, persistence fault
  injection, dependency policy and the clean-room scan passed. 245 desktop
  library tests passed (4 ignored) and 141 UI library tests passed.
- **Preflight exit 1:** only `rizz-ui --test shell` failed. Nine comparisons
  differ from the stored Windows snapshots: both demo sizes, both empty
  window sizes, both gallery sizes, the devices dock, palette and unsaved
  dialog. The 2560×1440 empty window and unsaved dialog are additional
  failures relative to Performance. No GPU baselines were replaced.
- All 16 standalone journeys passed after restoring visibility of scanned
  plugins near the top of the insertion menu. The local journey lockfile
  and `target/debug` link pointed to the integrated build. Subsequent fixes
  separated mixer/Studio accessibility names and stopped the timeline clip
  target consuming WAV drops. Both regression tests passed in the final gate.
- The factory verifier regenerated assets byte-for-byte, validated the
  catalog and rendered the supplied projects. Linux GUI captures in the
  [Sound](../sound.md) and [Inspire](../inspire.md) guides use the actual
  application at 1440×900 under Xvfb with null audio.

All eight probes passed:

```sh
python3 scripts/check-sound.py
python3 scripts/check-create.py
python3 scripts/check-afterglow.py
python3 scripts/check-link.py
python3 scripts/check-mcp.py
python3 scripts/check-live-midi.py
python3 scripts/check-mix-map.py
python3 scripts/check-pulse.py
```

The Sound probe plans 30 factory chains, then applies, reopens and renders
14 different processors in one chain at 64 and 4096 frames with identical
PCM24. Create exercises all 18 operations including `tone`. The Afterglow
reference remains `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.

## Native checks still required

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
could not run on Linux (exit 127). Before integrating on Windows, repeat
the Performance checklist, run the gate, inspect each visual change, repeat
the probes and test portable factory discovery in a clean extraction.
Listen to the EQ, modulation, sends, stereo field, master A/B and limiter
with real outputs. Check loop timing, latency compensation, MIDI input,
device changes and CPU budget with many voices and effects. Measure the
limiter against independent reconstructed peaks. The display and null
driver checks are not listening or hardware acceptance tests.
