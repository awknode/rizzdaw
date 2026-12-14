# Production previews · Windows integration

Start with the [0.7.1 handoff](vst3-windows.md). The Linux checkpoints are
cumulative, based on `61017ba`. Use the chosen milestone tip, **not** an
additional merge of every task branch. Retain the Windows branch's native
fixes, root files and version choices. See [the version proposal](../changes/CR-draft-T-178.md).

| Preview | Source checkpoint | Main change |
| --- | --- | --- |
| `preview/0.7.2-sync` | `d5b9afc` | CLAP and VST3 transport |
| `preview/0.8.0-flow` | `855e13a` | Production tools: automation, Arrange, library and Print |
| `preview/0.8.1-stretch` | `e8839da` | New audio transforms and exact overlap correction |
| `preview/0.8.2-groove` | `0e1bdab` | Velocity painting and piano roll tools |
| `preview/0.8.3-rack` | see [integrated evidence](../evidence/T-178-linux.md) | Parallel native layers, macros and presets |

## Coordinate VST3 bus negotiation

The Linux series adds timing and parameter delivery for accepted layouts.
It still expects exactly one stereo audio output, and one stereo input for
effects or no audio inputs for instruments. The scanner can also return no
layout on component creation or other probing errors. Record the actual
failure before attributing every unsupported class to bus count.

If integrating main-stereo playback for multi-bus modules in Windows, preserve
that work when merging T-171. Review these paths in `crates/rizz-plugin-clap/src/vst3/`:

* `mod.rs` derives scan results from `component.rs::layout`. `activate`
  rechecks counts, and `note_input` affects instrument detection. Negotiate
  bounded arrays for the reported buses, verify the resulting main stereo
  arrangement and note input, and explicitly deactivate unused buses.
* `audio.rs::process_audio` builds `ProcessData`. Carry both the negotiated
  bus arrays and the new per-sub-block `processContext` and PPQ offsets.
  [Steinberg's IAudioProcessor and AudioBusBuffers contracts](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/vst/ivstaudioprocessor.h)
  require correctly sized channel-pointer arrays even for inactive buses;
  their sample pointers may be null. Prepare storage before playback.
* Check the registry, Flow's `session/library/catalog.rs` and instrument
  consent against the **usable** main layout. Refresh previous failed and
  unsupported cache entries. Verify an extra-input effect, a multi-output
  instrument and a rejected layout as well as the ordinary stereo fixtures.
  A main-only success does not imply routable sidechains or separate outs.

## Checks to run on the integrated Windows source

Use a dedicated target directory per checkout. After accepting the T-170
resolution, run from the repository root:

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
cargo build --locked -p rizzdaw-cli -p rizz-test-plugin -p rizzdaw
$env:RIZZ_FLOW_BIN = Join-Path $env:CARGO_TARGET_DIR 'debug'
$env:RIZZ_LIBRARY_FIXTURE = Join-Path $env:RIZZ_FLOW_BIN 'rizz_test_plugin.dll'
cargo test --locked -p rizzdaw --lib session::lanes -- --include-ignored
cargo test --locked -p rizzdaw --lib session::library -- --include-ignored
cargo test --locked -p rizz-engine --test effect_lanes --test live_instrument --test routing_time --test rt_safety
cargo test --locked -p rizz-persist --features fault-injection
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

## Musician's acceptance pass

1. In [Groove](../groove.md), voice a chord, strum it and preview before
   committing. Add a native synth clip, apply Crosswind and compare a macro
   move, undo and redo. Check Understory at keys 59/60 and velocities 89/90.
2. Fit an audio loop to project tempo in Stretch. Verify the trim, reverse,
   pitch, new WAV and original after undo. Use Arrange to duplicate a track
   with an automated effect; check that editing one copy leaves the other alone.
3. Check a trusted third-party VST3 and CLAP effect against seek, loop,
   stop, tempo and sample-rate changes. Record a gesture on a generic slider,
   check the pass in Read and test a native editor's last-touched selection.
4. On a source track without an active Rack, freeze the inserts, save, quit,
   reopen, restore and check the plugin state. Export the song with Rack
   enabled. Compare playback and export, including tails and loop boundaries.
   Record actual versions, devices, frame sizes and discrepancies.

See the [guide index](../production-series.md) for scope and data limits.
