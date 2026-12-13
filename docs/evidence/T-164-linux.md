# T-164 · Typed arrangement draft · Linux

2026-12-13, isolated `task/T-164-typed`, input `907ba41`. **Proposed —
needs owner acceptance.** See [contract request](../changes/CR-draft-T-164.md).
The experimental writer emits schema 2, including for autosaves. Work on
copies. No public core change; the typed projections still use CR-002
snapshot storage. The branch is the isolation boundary.

## Commands and observations

From the `f164` root, offline debug profile, one Cargo job. Before editing
product code, retained a CLI built from the input for comparison:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo build --locked -p rizzdaw-cli
cp target/debug/rizzdaw-cli target/before
```

Focused checks (some repeated during development):

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-engine --test synth --test mixing
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-engine --test routing --test routing_time --test patch_persistence --test synth --quiet 2>target/engine.err
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizz-persist --test migration --test schema --test format --test passthrough --quiet 2>target/persist.err
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizzdaw-cli --test typed_projects --quiet
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizzdaw-cli --test new_song --test typed_projects --test agent --quiet 2>target/cli.err
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo clippy --locked -p rizz-persist -p rizz-engine -p rizzdaw-cli --tests --quiet -- -D warnings >target/lint.log 2>&1
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo clippy --locked -p rizzdaw --lib --quiet -- -D warnings >target/gui-lint.log 2>&1
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo clippy --locked -p rizzdaw --lib --tests --quiet -- -D warnings >target/gui-tests.log 2>&1
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo clippy --locked -p rizzdaw-cli --test typed_projects --quiet -- -D warnings >target/typed-lint.log 2>&1
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo fmt -p rizz-persist -p rizz-engine -p rizz-ui -p rizzdaw -p rizzdaw-cli -- --check
git diff --check
```

- Engine: 28 and 29 passed respectively (13 synth tests in both runs).
  Persistence: 27 passed. CLI: 1 and 14 passed respectively (one long
  comparison ignored by default). Clippy, formatting and whitespace
  passed. Cargo reports existing unused workspace dependencies.
- Repeated `typed_projects` after adding explicit bus, send, return and
  sidechain assertions: two passed, long test ignored. Verified control
  feedback rejection and pointer-identical undo/redo before reloading.
- Round trips: 20 examples (all Afterglow variants, factory starters and
  full mixes, Night Market, Gravity, Neon Cathedral, Paper Lanterns) and
  four fixtures (synthetic v0 and expected v1, v1 JSON and container).
  Both formats reloaded with equal snapshots, extension mirrors and
  warnings, writing from the snapshot alone. The legacy fixtures lack
  playable source assets; they are migration checks only.
- A new CLI song had no warnings after relocation. Editing a note changed
  rendered audio and emitted a stale warning. Tone, tempo, invalid/missing
  keys and gain-only edits exercised the binding on open and re-save.
  A missing key is unverified, even if the audio happens to match.
- Initial `--test synth --test mix` failed (no `mix` target; corrected to
  `mixing`). The first migration test compared entire raw device objects
  after re-encoding and failed on normal enum token/default canonicalization.
  It now compares the full raw migration and checks the relevant opaque
  fields and media after re-encoding. The corrected runs above passed.

## Render checks

`examples/glass-ferry.json` is a drum rack rather than a project container.
Ran `beat examples/glass-ferry.json <fresh.wav> --bpm 110` and the same with
`--pad 1` under both `target/before` and `target/debug/rizzdaw-cli` and
compared WAV SHA-256 using Python `hashlib`. Both versions produced
`50bccfd985138f18f053e28e5b4030747708dcc7f8a1d8452522821c88e1cf07`
for the full rack and `67a5b3240938d163c731eff5480c6a1829b65025bfae1e0ac6c98f6622f7b986`
for pad 1.

```sh
python3 scripts/check-afterglow.py --cli target/before
python3 scripts/check-afterglow.py
RIZZ_T164_BASE=$PWD/target/before bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 cargo test --locked -p rizzdaw-cli --test typed_projects -- --ignored --nocapture >target/compare.log 2>&1
```

Both Afterglow probes passed: 384000 stereo frames, PCM24 at 48 kHz,
identical at blocks 64/512/4096, SHA-256
`90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.
The long test compares full WAV bytes at 512 frames, input binary on
the original vs draft CLI on a re-encoded compressed v2 copy. It resolves
the media to absolute paths for the temporary copy only.
**20/20 example projects rendered byte-identically**, including all three
showcases. The long comparison passed (1 test, 5177.38 s). It started at
`cc96d1a`, before the separate backing-warning integration; the Afterglow
probe also passed after that integration. The separate baseline digest run
completed all 20 with five clip-to-media length clamp warnings. It initially
hit the CLI's existing-output guard and was restarted with explicit removal
of the disposable WAV:

```sh
python3 -c 'import hashlib,subprocess,pathlib
for p in sorted(pathlib.Path("examples").rglob("*.rizz.json")):
 w=pathlib.Path("target/base.wav")
 w.unlink(missing_ok=True)
 subprocess.run(["target/before","render",p,w,"--rate","48000","--block","512","--pcm24"],check=True)
 print(hashlib.sha256(w.read_bytes()).hexdigest(),p,flush=True)' >target/before.sha
```

`git diff --exit-code v0.1.0..HEAD -- examples/afterglow examples/night-market`
exited 0. The comparison therefore covers original v0.1.0 project content
from both trees. The comparison CLI was built from `907ba41`; the released
Windows executable was not run.

## Limits and Windows follow-up

No physical hardware, plugin listening or Windows verification. Hash provenance
covers native MIDI source renders, not a third-party instrument's output,
post-FX audio or proof of sonic equivalence. Legacy WAVs are never
automatically certified. Existing audio hash verification still applies.

On Windows x64 MSVC, build and retain a separate `907ba41` CLI, then from
the draft checkout run:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
cargo test --locked -p rizz-persist --features fault-injection
cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked
$env:RIZZ_T164_BASE = 'C:\T164\before\rizzdaw-cli.exe'
cargo test --locked -p rizzdaw-cli --test typed_projects -- --ignored --nocapture
python scripts/check-afterglow.py
python scripts/check-mix-map.py
python scripts/check-live-midi.py
python scripts/check-create.py
```

In a disposable project check the stale warning on desktop open and
recovery, then Update MIDI, save and reopen. Exercise freeze/thaw across
save, undo/redo linked clips, buses/sends/ducking, comp/revert and Collect
and Save. Verify source paths, missing-media handling, plugin fallback and
read-only behavior with a newer schema. Retain originals for rollback.

## Isolated integration run at `e085f82`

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
without T-163. No other failures: formatting, strict Clippy, persistence
faults, dependency policy, cleanroom, builds, 16 journeys, eight probes
and factory byte/render checks passed. The local driver equivalent to
T-163's `tools/check-renders.py` verified all six 48 kHz PCM24 showcase
hashes (512/4096), unchanged levels and zero clipping. This later run
includes the backing-warning integration.
