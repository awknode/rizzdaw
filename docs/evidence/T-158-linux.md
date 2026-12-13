# T-158 — Linux reproduction and handoff

Reviewed `907ba411b34edb2d7afb7e3c6fac6278559e1f66` (`origin/site/inspire` at
branch creation). [Findings and source citations](T-158-cpal-review.md).
Commands below use Bash from the worktree root unless `cd` is shown. Start
each block in a new shell. Python 3.13.5, rustfmt 1.11.0-stable. No Cargo
builds or tests during the initial audit. See the subsequent Linux run below.
No Windows gate, native instrumentation or device checks run.

## Provenance and exact diff

```sh
curl -fsSL https://static.crates.io/crates/cpal/cpal-0.18.2.crate -o /tmp/opencode/f158.crate
sha256sum /tmp/opencode/f158.crate
curl -fsSL https://index.crates.io/cp/al/cpal | grep '"vers":"0.18.2"' | python3 -c 'import json,sys;print(json.load(sys.stdin)["cksum"])'
sha256sum ~/.cargo/registry/cache/*/{cpal-0.18.2,audio_thread_priority-0.35.1}.crate
```

Downloaded, registry-index and cached CPAL checksums matched
`6f02e8d0327b42d3e2e4ab2119af397344eb9fc54a34bf0ddeaa1277af8681f1`.
Priority helper SHA-256 `7b1b4a0adbf971420cca66a75361a1190f34a6762d66361e5cde03dda35d1ed3`
matched `Cargo.lock`. Inspected the extracted package, local bindings,
Microsoft Learn pages linked in the review, vendored and consumer sources,
[T-52](T-52.md), [T-102](T-102.md) and historical Windows evidence.

```sh
mkdir /tmp/opencode/f158
tar xzf /tmp/opencode/f158.crate -C /tmp/opencode/f158
diff -qr /tmp/opencode/f158/cpal-0.18.2 vendor/cpal
git diff --no-index --numstat /tmp/opencode/f158/cpal-0.18.2 vendor/cpal
```

Both comparisons before adding `RIZZDAW-PATCHES.md` returned 1 as expected:
`.cargo-ok` +1, `Cargo.lock` −1639, `mod.rs` +1, `device.rs` +130/−32,
`stream.rs` +260/−59. To recover that exact pre-register patch after later edits:

```sh
w=/tmp/opencode/f158
git archive 907ba411b34edb2d7afb7e3c6fac6278559e1f66 vendor/cpal | tar x -C "$w"
cd "$w"
git diff --no-index --full-index cpal-0.18.2 vendor/cpal > reviewed.diff || test $? = 1
sha256sum reviewed.diff
grep -c '^@@' reviewed.diff
grep '^diff --git' reviewed.diff
```

`reviewed.diff` SHA-256 `4629838e458ff9aa1d954ce881063908af9a402b0c838a1b58de9cce166c84e2`;
38 hunks (36 source, two packaging), five files. Diff rendering depends on
Git settings; byte verification below is independent of diff presentation.

## Offline guard

```sh
python3 tools/check-cpal.py
python3 tools/check-cpal.py --crate /tmp/opencode/f158.crate
```

Both exited 0: `cpal 0.18.2: OK (76 pristine, 5 locally pinned)` and
`cpal 0.18.2: OK (76 pristine, 5 locally pinned, archive verified)`.
The default needs no cache, Git or network. It hashes every regular file by
relative POSIX path and raw bytes, including hidden and ignored files. It
doesn't pin directories, mode bits or workspace dependency selection. The
optional check authenticates compressed bytes before reading members in memory.

Negative fixture, separate copy only:

```sh
set -eu
f=/tmp/opencode/f158/negative
mkdir -p "$f"/vendor "$f"/tools
cp -r vendor/cpal "$f"/vendor/
cp tools/check-cpal.py "$f"/tools/
cd "$f"
reject() { if python3 tools/check-cpal.py "$@"; then exit 1; else test $? = 1; fi; }
python3 tools/check-cpal.py
head -c 64 /tmp/opencode/f158.crate > bad.crate
reject --crate bad.crate
touch vendor/cpal/.extra
reject
rm vendor/cpal/.extra
mv vendor/cpal/LICENSE LICENSE
reject
ln -s ../../LICENSE vendor/cpal/LICENSE
reject
mv -f LICENSE vendor/cpal/LICENSE
echo drift >> vendor/cpal/src/host/wasapi/stream.rs
reject
```

Fixture exited 0. Clean copy passed; truncated archive, hidden addition,
missing license, symlink to identical license and modified approved source
each exited 1. The final rejection named `src/host/wasapi/stream.rs`.

## Upstream drafts

```sh
export PATH="$HOME/.cargo/bin:$PATH"
git ls-remote https://github.com/RustAudio/cpal.git refs/heads/master
git clone --depth 1 --branch master https://github.com/RustAudio/cpal.git /tmp/opencode/f158/master
out=$PWD/docs/upstream/cpal
cd /tmp/opencode/f158/master
git rev-parse HEAD
git apply --check --whitespace=error "$out/01-worker.patch"
git apply --check --whitespace=error "$out/02-capture.patch"
git apply --whitespace=error "$out/01-worker.patch" "$out/02-capture.patch"
git diff --check
rustfmt --edition 2024 --check src/host/wasapi/{device,stream}.rs
sha256sum "$out"/*.patch
```

Remote and checkout: `7e5f262ac0fd531dd0dadc6fcd53a92d155e0ed7`. Each
[draft](../upstream/cpal/) generated separately in the temporary clone,
restoring its files before application checks. Both independent checks,
combined application, whitespace and format checks exited 0. No type-check,
unit test execution, publication, PR or push. Patch SHA-256:

- Worker: `324ae64286714642b353227f87945512b49e752c3c41e71c1005b7e7f8dc04df`.
- Capture: `fd7098f2038d2e5d94754dbb8b21e3742b32f1486e282a68afb1480f241180fd`.

Workspace `git diff --check 907ba411b34edb2d7afb7e3c6fac6278559e1f66` exited
0. `HOME=/tmp/opencode/f158/pwsh-home DOTNET_CLI_HOME=/tmp/opencode/f158/pwsh-home /tmp/opencode/rizz-pwsh/pwsh -NoProfile -File scripts/cleanroom-check.ps1`
exited 0 (1,621 files scanned).

## Subsequent isolated Linux run at `16e4eb8`

The first driver created a self-referential target symlink. Its results are
invalid. After correcting that directory, in the Linux `bash /tmp/opencode/rd-env`
environment with `CARGO_BUILD_JOBS=1`, `CARGO_TARGET_DIR=$PWD/target`,
`CARGO_PROFILE_RELEASE_DEBUG=0`, `RUST_TEST_THREADS=1` and the standalone
Inspire journeys lock:

```sh
cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin
xvfb-run -a bash scripts/check-linux.sh
xvfb-run -a cargo test --manifest-path tests/journeys/Cargo.toml --features gui --locked -- --nocapture
cli="$CARGO_TARGET_DIR/debug/rizzdaw-cli"
for p in link mcp create pulse mix-map live-midi afterglow sound; do python3 -B scripts/check-$p.py --cli "$cli"; done
python3 -B examples/factory/generate.py "$cli" --check --render
cargo build --locked --release -p rizzdaw-cli
python3 /tmp/opencode/foundation-showcase.py "$CARGO_TARGET_DIR/release/rizzdaw-cli"
```

Gate exit 1. Formatting, strict Clippy, persistence with fault injection,
dependency policy and cleanroom passed. Workspace tests failed nine shell
comparisons against Windows references (before T-163) and `arrange_perf`
(117.14 ms p95 under load). Re-running the same debug executable directly
with `--nocapture` measured 51.76 ms p95 under lower load, below 100 ms.

Both builds, 16 journeys, all eight probes and factory generation, byte
comparison and rendering passed. Local driver equivalent to T-163's
`tools/check-renders.py`: `render PROJECT OUT --pcm24 --rate 48000 --block N`
then `analyze OUT`, N=512 and 4096. Six complete WAV hashes matched the
Inspire references, zero clipped samples. Gravity −16.06 LUFS / −1.60 dBFS,
Neon Cathedral −15.77 / −1.63, Paper Lanterns −16.98 / −1.60.

## Windows acceptance still required

- Run `py -3 tools/check-cpal.py`, the workspace gate
  `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` and
  `cargo test --locked -p rizzdaw --lib capture::`. Verify the selected Windows
  path and `realtime` feature with `cargo tree --locked -e features -i cpal`.
  Test each draft separately in a disposable upstream checkout per its notes.
- On Windows 10/11 MSVC record OS build, device/driver, requested and actual
  sample rate, packet sizes, CPU load and commit. Enumerate with
  `cargo run --locked -p rizz-audio-io --example capture_probe -- list` and
  `cargo run --locked -p rizz-audio-io --example play_probe -- list`. Compare
  pristine vs reviewed vs diagnostic builds with default/pinned capture,
  playback, duplex, loopback and monitored recording. Exercise privacy prompts,
  denied access, delayed completion, dropped-before-play and restart.
- Trace native thread/apartment IDs, HRESULTs, pointer identity and refcounts
  for activation, Initialize, GetService, AddRef, every Release, packet pairs,
  registration, teardown and COM balance. Use debugger or bounded off-thread
  collection. Require matched service owners, no unmatched buffer, no stale
  callback, no post-close use. Compare `CPAL_WASAPI_COM_TRACE` only as a hint.
- Inject setup/clock/registration/notification failures; watch handles and
  join times under repeated preview replacement, failed opens, concurrent stop,
  self-drop, default switch, disable, physical unplug with/without replacement,
  replug, reconnect and quit. Require no hang, resource growth, or destroyed
  active registration; confirm banner, transport stop, fallback and reopen.
- Record raw flags, suppressed count, position deltas, valid QPC deltas and
  accepted frames around restart at 44.1/48 kHz; test just below, on and past
  threshold, straddling packets, empty/silent/timestamp errors, deliberate early
  and late dropouts. Check warnings, counters and playable partial prefixes;
  no silent success across a known gap. Verify content and timing by loopback.
- Observe priority promotion, denial, fallback and retirement separately.
  Stress delayed diagnostic drains at 1,024/1,025 entries, fault racing Stop,
  callback deadlines, allocation/free, lock and log activity by phase. Record
  failures and raw evidence before revisiting sign-off.

No contract or dependency change requested. I did not access forbidden sources (§0.2).
