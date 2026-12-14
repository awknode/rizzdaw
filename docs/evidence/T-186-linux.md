# T-186 / P2 — bounded VST3 main-only adapter

Linux x86_64 6.12.113+deb13-cloud-amd64, 2026-12-14. Base `0f16699`,
red `615238f`, adapter `131e669caf111999f064bda7cb3055ed3e8d8585`.
Independent review pending. [CR-007](../changes/CR-007.md) and the
[T-179 cases](T-179-linux.md) define the limits and fixture oracle.

## P4 interface and rollback

Use `RIZZ_MAIN_ONLY=1` for both child scans and the control processes opening
and printing plugins. Any other value selects strict mode. Policy is sampled
on component creation and is not a live switch. Do a new scan with a fresh
disposable cache when changing modes until P4 versions probe results. Preserve
quarantine and session bytes. Never infer authorization from these tags.

* `PluginDescriptor.audio_ports` is the **verified effective** mixer layout:
  `[2] → [2]` or `[] → [2]`. Look in `features` for `rizz:main-only` when
  physical auxiliary audio buses exist but will not be routed. Ordinary
  stereo successes have no extra tag. A default layout may change on recall;
  this is information about the scanned default only.
* `None` and `rizz:unsupported:<reason>` means a known policy rejection;
  `None` and `rizz:probe-failed:<reason>` means a class probe failed. Parse
  only the prefix. Module-level failures still use the scanner error path.
  Old untagged results need a probe generation change, including on rollback.
* Scan checks one frame since the device is not known. Activation checks the
  actual maximum and can still fail, e.g. refusal to deactivate an extra.
  Strict restore of the Change fixture preserves the rejected blob. Main-only
  restore re-enumerates and disables the new key. Class IDs, opaque state and
  consent stay on their existing paths. No new routing or editor behavior.

## Native references and RT review

Consulted Steinberg's published [component](https://raw.githubusercontent.com/steinbergmedia/vst3_pluginterfaces/master/vst/ivstcomponent.h),
[processor](https://raw.githubusercontent.com/steinbergmedia/vst3_pluginterfaces/master/vst/ivstaudioprocessor.h),
[process context](https://raw.githubusercontent.com/steinbergmedia/vst3_pluginterfaces/master/vst/ivstprocesscontext.h)
and [restart flags](https://raw.githubusercontent.com/steinbergmedia/vst3_pluginterfaces/master/vst/ivsteditcontroller.h).
The host bounds counts before enumeration, verifies float32 when initialized,
negotiates the complete arrangement while inactive, checks actual masks and
widths even after a decline and checks again after setup. Defaults are wishes.
Failed activation disables successful enables in reverse order; a refused
teardown prevents reuse. Latency comes from the activated processor. The
existing main-thread restart/latency events request retirement and plan
rebuild; at poll the old checkout latches silence until reactivation.

Host control/checkout owns allocations. RT rebinds fixed-size heap tables
in physical order each segment, including valid per-channel pointer arrays
for every disabled bus. Only those disabled sample addresses are null.
The stereo mains always have independent usable storage, including silence.
No new allocation, free, locks, file access or native queries in processing.
The invalidation check is atomic. Rebinding is linear in bounded total
channels; clear/copy cost scales with the stereo main block. Unit tests poison
and rebind tables, including a 64-channel inactive output. Dynamic checkout
uses the host allocation/deallocation guard (cannot instrument the DLL).
Unannounced layout mutations or plugins violating the ABI cannot be made
safe in process. A restart notification needs UI polling; there is no
cross-thread interruption of a running native call.

## Linux verification

Commands from worktree root; prefix Cargo invocations with
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/c186 CARGO_BUILD_JOBS=1`
then any indicated selector. Debug/test profile, no incremental build or
debug symbols. Existing unused workspace dependencies produce four warnings.
Counts omit child self-runs. Exit 0 unless noted.

* `RIZZ_VST3_LAYOUTS=1 cargo build --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml`
  succeeded. Dynamic test module SHA-256
  `216c3572023284f72a6ac9d6f6e5fb33be1faa6e96bbd740bf474d4b64df2325`.
* Base `cargo test --locked -p rizz-plugin-clap --test vst3`: 3 passed.
  Red `cargo test --locked -p rizz-plugin-clap --test vst3_layout`: exit 101,
  all three failed (Key had no layout, Aux ineligible, strict Change restore
  accepted). First green: 3 passed. `cargo test --locked -p rizz-plugin-clap --lib vst3::`
  passed 12 during implementation. Native tests cover child scan, consent,
  timing-aware play/process, offsets across 4-frame chunks, 1-frame delay,
  sample-budget rejection, activation failure/retry on the same instance,
  state, strict unity and declined fallback, and both synth prints with
  exact 480..560 note extent in 640 frames, parameter recall and repeat.
* `cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml`
  with and without `RIZZ_VST3_LAYOUTS=1`: 8 passed each (optional cases
  return early without selector). `cargo test --locked -p rizz-plugin -p rizz-plugin-clap --quiet`:
  81 passed (26+23+9+9+3+5+3+3), 2 ignored (policy timing, X11 editor).
  Includes rebind poisoning, suspend/resume and the three dynamic tests.
* `cargo test --locked -p rizz-engine --test live_instrument --test transport --test rt_safety`:
  34 passed during implementation. Final `cargo test --locked -p rizz-engine --test effect_lanes --test live_instrument --test routing_time --test transport --test rt_safety --quiet`:
  42 passed including those suites. `cargo test --locked -p rizzdaw --test instrument_print --quiet`:
  2 passed. `cargo test --locked -p rizzdaw-cli --test cli` and final
  repeat with `--quiet`: 11 passed each. No ignored tests in these suites.
* First attempts at desktop instrument_print, selector-on fixture tests and
  combined plugin tests exited 101 before tests (shared tmpfs exhausted).
  Retried after reclaiming disposable build artifacts; results above.
* `cargo fmt -p rizz-plugin-clap --check`, `cargo clippy --locked -p rizz-plugin-clap --all-targets -- -D warnings`,
  `git diff --check`, `git diff --cached --check`: exit 0.

## CLI render experiment

During development, `D=/tmp/opencode/c186`, `RIZZ_MAIN_ONLY=1`,
`HOME` and `LOCALAPPDATA` set to `$D/profile`, `CLAP_PATH` set to the
fixture bundle parent in `$D/layout-tests/vst3-fixture-build/pid-711484`:
`$D/debug/rizzdaw-cli scan-plugins` probed one module, 11 classes, 0 failures.
The cache had four main-only entries and two unsupported (duplicate mains,
negative count). A disposable `python3 -` driver used `wave` to generate
one second of mono 48 kHz PCM16, sample 4095 = 8192, all others zero;
BLAKE3 `63702292d71e0c23c72d4100b1d91d68547263f93ac3da0eb454aac4d27fb61c`
via `rustc -` with the built workspace blake3 library. From the repository's
Afterglow-Mix JSON keep only the first two tracks and one clip per track,
remove mix routing, set both to that media, 0 dB, center, 0..1920 ticks at
120 BPM, loop off. Just track two inserts Key with default state. No example
media used. Generated `$D/key.rizz.json` SHA-256
`337cf92ca8e7561b8c08968437937b40c0d1f7a6eee0ca375f8de9f5fcc66560`.

`$D/debug/rizzdaw-cli render $D/key.rizz.json $D/key$i.wav --block $n --plugin-cache $D/profile/RizzDAW/plugins/clap-cache.json`
for `n=64,256,480,512,4096,512` in order, i=0..5. All six exited 0,
48,000 frames; measured wall times 106,315,210,117,295,218 ms including
startup and I/O during concurrent builds. Diagnostic only. Independent
`struct.iter_unpack('<ff', ...)` check: exactly one nonzero frame 4096,
both channels 0.2651650309562683 (expected `0.375 / sqrt(2)` within 1e-6).
The delayed wet impulse coincides with the dry path. All six WAV SHA-256
`feb22cbcfdb050253c9f3c0278833a1ad005c95d47be7e0fcd80dc7197ec8c69`.
Repeated the six renders at `131e669` to `$D/final$i.wav`: 97,168,214,199,
158,251 ms respectively; all matched `$D/key0.wav` byte-for-byte. With
`RIZZ_MAIN_ONLY` **unset** and the same main-only cache, render to
`$D/strict.wav` at block 512 refused as expected (exit 4, `Extra(Input, 1)`).
Disposable profile, builds and WAVs removed after verification.

## Limits

Targeted Linux checks only. No full workspace/Windows gate, hardware,
licensed installations, native editor attach/resize, listening or cache
migration tests. Windows sizing and editor code untouched. The optional
module checks its ABI tables and audio, not timing fields; timing assertions
come from the COM probe and engine suites. The fixture reports activation
latency; it does not issue a mid-play native restart. Restart handling was
reviewed through `PluginHostService` and desktop polling; suspension tested
at the checkout level. Nonzero release-tail and real-time performance gates
remain separate. P4 cache compatibility and Windows checks before rollout.
