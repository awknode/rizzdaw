# Rizz host fixture

An original, headless Rust `cdylib` for automated VST3 host tests. The synth
generates **DC** for exact sample assertions; use test buffers, not speakers.
The workspace and lockfile are local to this directory. No SDK install or
external audio assets are needed.

## Build and run

From `test-support/rizz-vst3-fixture` on x86-64 Linux:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=/tmp/opencode/vst-fixture-target
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --locked
nm -D --defined-only "$CARGO_TARGET_DIR/debug/librizz_vst3_fixture.so"
install -Dm755 "$CARGO_TARGET_DIR/debug/librizz_vst3_fixture.so" \
  "$CARGO_TARGET_DIR/RizzFixture.vst3/Contents/x86_64-linux/RizzFixture.so"
```

The tests instantiate the classes via `GetPluginFactory` in the test binary.
For external host tests, load the built `.so` directly or scan the staged
`RizzFixture.vst3` directory. Call `ModuleEntry(handle)` before the factory
and `ModuleExit()` after releasing all interfaces, before unloading.

On x64 Windows (PowerShell, same working directory):

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP 'vst-fixture-target'
$env:CARGO_BUILD_JOBS = '1'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_INCREMENTAL = '0'
cargo test --locked
cargo build --locked
$bin = Join-Path $env:CARGO_TARGET_DIR 'RizzFixture.vst3\Contents\x86_64-win'
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$env:CARGO_TARGET_DIR\debug\rizz_vst3_fixture.dll" "$bin\RizzFixture.vst3" -Force
```

Windows exports `InitDll()` and `ExitDll()` around the same `GetPluginFactory`.

## Sidechain test input

The released `SIDECHAIN` effect has two stereo input buses and one stereo
output. The host must explicitly configure input 1 on the creator thread
before activating the component. While inactive, the auxiliary input's
table entry has zero channels and a null channel table. The output then
uses the original `main * gain` arithmetic, including signed zero.

When input 1 is activated, each channel instead produces
`main[i] * gain[i] + key[i] * 0.25`. Use different signed impulses on
the two channels to check routing and timing. This fixture has no extra
delay; the optional one-sample `Key` layout probe is a separate case.

Only `SIDECHAIN` records the creator thread. `activateBus` and `setActive`
compare a module-local thread token before changing state. The token uses
constant-initialized scalar TLS without a destructor: a host thread may
outlive the loaded fixture. The in-process factory tests check identity
and refusal; exercise actual unloading separately with the host integration
test `effect_automation_retirement_recall_and_stale_cache`.

## Stable host contract

Vendor `RizzDAW`, version `0.1.0`. Query `IPluginFactory2` for subcategories.
Both entries are `Audio Module Class`. Create an `IComponent` and query it
for `IAudioProcessor` and `IEditController`. Each is a single combined object:
initialize and terminate once. `getControllerClassId` returns `kResultFalse`.

| Index | Name | Subcategory | Class ID (canonical hex / Linux bytes) | Parameter (index 0) | State tag |
| --- | --- | --- | --- | --- | --- |
| 0 | Rizz Fixture Gain | `Fx` | `52495A5A465854524741494E00000001` | `1` Gain | `RFG1` |
| 1 | Rizz Fixture Synth | `Instrument\|Synth` | `52495A5A4658545253594E5400000002` | `2` Level | `RFS1` |

For portable comparisons pass the four successive 32-bit hex words to
`vst3::uid`. Raw Windows TUID bytes are `5A5A4952584652544741494E00000001`
and `5A5A49525846525453594E5400000002`, respectively.

- Main buses, index 0, default-active. Planar stereo `kSample32` output,
  zero latency and tail. No editor, bypass parameter or event output.
- Gain has one stereo audio input and no event input. Each output sample is
  its corresponding input times Gain, including in-place processing.
- Synth has **zero audio inputs** and one event input (16 channels). Last
  note-on wins. Starting at its offset both channels equal `velocity * Level`.
  A matching note-off silences both channels starting at its offset. Match by
  note ID, or by channel and pitch when ID is `-1`. Release velocity is ignored.
  A held note survives blocks but clears on stop/deactivation. For instance,
  velocity `0.75` on at 1, off at 3 yields `[0, 0.375, 0.375, 0]` at default.
- Both continuous parameters are automatable, normalized = plain, range
  `[0, 1]`, default `0.5`. Controller writes set the shared value directly.
  Send ordered points via `inputParameterChanges` for sample accuracy. Linear
  interpolation starts at the previous value at offset `-1`. To jump from
  `0.5` to `1` at frame 3, send `(2, 0.5), (3, 1)`. The last value persists;
  a zero-frame flush accepts offset 0. Unknown IDs and invalid values are ignored
  in processing and rejected by `setParamNormalized`.
- Component and controller each save 12 bytes: the four ASCII tag bytes above
  followed by one little-endian normalized `f64`. `setState` on either interface
  and `setComponentState` accept the same bytes. Rewind before each read.
  Held notes are transient. Failed restores leave the value unchanged.

ABI references: Steinberg's public [factory](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/base/ipluginbase.h),
[component, processor, controller and event headers](https://github.com/steinbergmedia/vst3_pluginterfaces/tree/master/vst),
[automation segments](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/vst/ivstparameterchanges.h)
and [platform entry points](https://github.com/steinbergmedia/vst3_public_sdk/tree/master/source/main).
