# T-192 · H2 output period preflight — Linux

Base `54817257ced5148c87044125f1519282bd6df30d` (H1), red `303c762`,
candidate `350db5ef0f99b8837a0e4697ba67649b3d318c9c`. Independent review
and native trial pending. No measured Windows result in this report.

## What a request means

`CpalBackend::output_periods` is an opt-in control-thread diagnostic. It
uses the same device lookup and candidate selection as `open_output`.
Inspect `request` and `cpal_attempt` separately: unsupported rates can fall
back to the default rate. `shared` concerns only the selected rate, channels
and encoding. Re-query on device or format change; no cache or reservation.

* Pinned [CPAL 0.18.2 device](../../vendor/cpal/src/host/wasapi/device.rs)
  `supported_configs` substitutes a singleton `GetDevicePeriod` range on
  software stacks when no buffer limits are available. Thus a 48 kHz/256
  request can already be `Fixed(480)` at the backend boundary. CPAL calls
  `IAudioClient::Initialize` with shared mode, conversion enabled, a buffer
  duration and periodicity zero. The existing `UnsupportedConfig` retry uses
  `Default`. Neither attempt sets `InitializeSharedAudioStream` periodicity.
  `buffer_size()` reports a default-period estimate (capacity fallback);
  [render packets](../../vendor/cpal/src/host/wasapi/stream.rs) depend on
  capacity minus padding. Check [H1](T-184-linux.md) for observed callbacks.
* Windows preflight reacquires the stable endpoint ID on the COM-initialized
  caller thread. [Activate](https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-immdevice-activate)
  a fresh client, query `IAudioClient3`, use default client properties and
  the same [format](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ksmedia/ns-ksmedia-waveformatextensible)
  as CPAL (including DIRECTOUT, 24-in-32, PCM vs extensible).
  [IsFormatSupported](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-isformatsupported)
  must return S_OK; release any closest-match allocation, never substitute it.
  [GetSharedModeEnginePeriod](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient3-getsharedmodeengineperiod)
  returns default, fundamental, min, max in frames. The legal
  [direct request](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient3-initializesharedaudiostream)
  is within inclusive bounds and divisible by the fundamental. Example
  fixtures `(480,48,96,480)` and `(480,16,64,480)` respectively reject and
  allow 256 despite equal defaults. Capability alone cannot prove an open.
* Missing endpoint/configuration is an outer error. Non-WASAPI, invalid
  formats/bounds, closest-match-only or API failure yield explicit diagnostic
  errors; no inferred supported size. Tests cover virtual ALSA, missing ID,
  simulated closest match and invalid/overflow formats, plus existing fake
  loss/null/reopen paths. No native COM error path exercised here.
* RT/perf: no query in playback, polling, stream worker or callback. COM
  references are released on the acquiring thread. Selection uses a linear
  first-minimum scan with the previous stable ranking. Diagnostic-only work
  includes endpoint enumeration, allocation and synchronous driver calls;
  latency unmeasured. No direct playback path, optional driver or vendor
  change. Omit the diagnostic to disable it; revert candidate and red together
  for code rollback. The earlier [480-frame run](windows-foundation-integration.md)
  cannot settle whether a direct request would work.

## Local checks

Linux x86_64, rustc 1.100.1. Each Cargo command prefixed with
`bash /tmp/opencode/rd-env env CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=/dev/shm/c192`.
Four pre-existing unused workspace dependency warnings. Exit 0 unless noted.

```sh
cargo test --locked -p rizz-audio-io --lib
cargo test --locked -p rizz-audio-io --test periods
cargo check --locked -p rizz-audio-io --target x86_64-pc-windows-msvc --lib
cargo test --locked -p rizz-audio-io --quiet
cargo test --locked -p rizz-audio-io
cargo fmt -p rizz-audio-io -- --check
cargo clippy --locked -p rizz-audio-io --all-targets -- -D warnings
cargo clippy --locked -p rizz-audio-io --target x86_64-pc-windows-msvc --all-targets -- -D warnings
git diff --check
git diff --cached --check
git diff --check 5481725..HEAD
```

Baseline library 21 passed. Focused red exit 101 E0432 missing `periods`;
green 4 passed. Intermediate quiet suite 67 passed, 1 ignored. Final 68
passed (25 unit, 5 allocator, 1 vendor/assets, 1 virtual ALSA, 4 periods,
32 state machine; subprocess fixtures counted once), 0 failed, 1 ignored
`probe_overhead`. Windows library check during development and final Windows
Clippy are cross-checks only. No native linking or execution. No separate
raw logs retained; `/dev/shm/c192` removed. Fixture SHA-256 under
`crates/rizz-audio-io/tests`:

* `periods.rs` `42618f393fdb55e669acd74f86632b94bbb2362fc6215933ec02a1bd599a796a`
* `alsa-null.conf` `d01a91606db5a2daa49dc1f5450911b1a1592feffa4c6264e898851d6fa737c5`

## Pending native handoff

Targeted audio checks only here. Integrator: run the workspace gates,
persistence fault injection, desktop soak tests, release builds and T-31
fixture commands in [verification](../parallel-core/verification.md). On a
quiet Windows host, keep levels low and use fresh paths. Capture stdout.

```powershell
cargo test --locked -p rizz-audio-io --test periods wasapi_output_periods -- --ignored --nocapture
cargo test --locked -p rizz-audio-io --test wasapi_cycles -- --ignored --nocapture --test-threads=1
cargo test --locked -p rizz-audio-io --test wasapi_cpal_raw -- --ignored --nocapture --test-threads=1
.\target\release\rizzdaw.exe --soak target/perf-v1/perf.rizz --minutes 10 --rate 48000 --buffer 256 --report target/h2-new.json
```

Preflight lists IDs and probes the default; set `$env:RIZZ_PERIOD_DEVICE_ID`
to an exact listed ID for another endpoint and pass its unique display name
to soak via `--device`. Record OS, driver, endpoint, format, bounds, clamp,
and each report. Check the actual endpoint and format again. Require physical
48 kHz, `actual.null=false`, `actual.fixed_buffer=256`, only 256 in bins,
no interruption, skipped callbacks or overflow, 600 s, zero xruns and mean
load ≤40% for R-PERF-04. Inspect deadline misses separately. Repeat at 128
and 64 if supported; record other sizes separately. Exercise recording,
switch, unplug, reconnect and repeated drop; check handle growth and the
known fast-drop race. Only consider a direct backend trial after observing
a useful supported period missed by CPAL. Physical round trip needs a safe
calibrated loopback; no latency claim. Hour run deferred by owner.
## T-202 independent review follow-up

Review at `00ce99f` found that a 481-frame default with 16-frame granularity
could pass validation despite not being a multiple. The bounds constructor now
checks this explicitly. The WASAPI endpoint lookup also returned a COM-owned
ID without a guard; the existing `ComString` now releases it even on conversion
error. See the local CPAL patch register. No change to playback configuration.

`bash /tmp/opencode/rd-env env CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=/tmp/opencode/c192r cargo test --locked -p rizz-audio-io --test periods` passed 4.
With that prefix, `cargo clippy --locked -p rizz-audio-io --target x86_64-pc-windows-msvc --all-targets -- -D warnings` exited 0. This was a Linux cross-check only; repeat endpoint enumeration and monitor memory on Windows.
