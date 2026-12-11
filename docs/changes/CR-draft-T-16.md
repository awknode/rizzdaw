# CR-draft-T-16 — Plugin host contract refinements found by the CLAP spike

- **Task:** T-16 (CLAP host spike). Requirements: R-PLUG-02, R-PLUG-03, R-PLUG-05, R-PLUG-06.
- **File:** `crates/rizz-core/src/plugin_api.rs` (T-16 is the sole Wave 1 owner of this file by integrator grant).
- **Status:** draft. Change 1 was approved by the integrator during T-16; changes 2–3 await review.

## 1. `PluginInstance` is no longer `Send`

**Reason.** A clack-host `PluginInstance<H>` is `!Send + !Sync` by design. CLAP requires
main-thread calls to come from the thread that created the instance, and plugin GUIs
need that thread's Win32 message loop. Forcing `Send` would need an
`unsafe impl Send`, which the integrator ruled out.

**Old.** `pub trait PluginInstance: Send { ... }`

**New.** `pub trait PluginInstance { ... }`. Instances are created, used and dropped on
the UI (main) thread. `PluginProcessor: Send` is unchanged and still moves to the audio
thread. `PluginFormat: Send + Sync` is unchanged, so scanning can still run on a worker
thread.

**Affected.** T-22 (application wiring) and T-23 (plugin integration). The registry or
app must keep `Box<dyn PluginInstance>` on the UI thread: create it there, not on a
worker thread.

**Compatibility.** Source only. No serde or file-format impact.

## 2. `PluginDescriptor::audio_ports: Option<AudioPortLayout>` (new field)

**Reason.** R-PLUG-02 says to list but disable plugins that are not "1 stereo in,
1 stereo out". CLAP plugin descriptors carry no port information, so the scanner
instantiates the plugin once (in the scan child process) and records the layout.

**New.**

```rust
pub struct AudioPortLayout { pub inputs: Vec<u32>, pub outputs: Vec<u32> } // channels per port, main first
impl AudioPortLayout { pub fn is_stereo_effect(&self) -> bool }
// PluginDescriptor gains:
#[serde(default)] pub audio_ports: Option<AudioPortLayout>,
impl PluginDescriptor { pub fn is_supported_phase1(&self) -> bool }
```

**Compatibility.** Serde is backward compatible: a missing field deserializes to `None`,
which means unsupported. Existing struct literals need the new field (only T-16 code
constructs descriptors today).

## 3. `PluginParamChange` and `PluginInstance::take_param_changes` (default method)

**Reason.** R-PLUG-03 requires plugin-initiated changes (its own GUI, or processor
output events) to reach the generic UI within 100 ms, and gesture begin/end to map
to undo gestures. `HostRequests` only carries booleans.

**New.**

```rust
pub enum PluginParamChange { GestureBegin(PluginParamId), Value(PluginParamId, f64), GestureEnd(PluginParamId) }
// on PluginInstance:
fn take_param_changes(&mut self) -> Vec<PluginParamChange> { Vec::new() }
```

**Compatibility.** Additive. Existing implementors compile unchanged because the
method has a default.

## Checks to rerun

`cargo test -p rizz-core`, `cargo test -p rizz-plugin -p rizz-plugin-clap -p rizz-test-plugin`,
and `scripts/check.ps1`.
