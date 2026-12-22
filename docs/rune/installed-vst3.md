# Installed VST3 effect checks (Windows and Linux)

These are **opt-in procedures, not qualification results**. Use a trusted,
independently installed effect. Even the single-file scan executes native code
in the test process, before class selection. Null audio does not sandbox a
module. Use a fresh shell, a full checkout with dependencies cached, and the
exact test name from the repository root. Check that **one test ran and passed**.
Never run the whole ignored suite for this check.

## Inputs

Set these environment variables for the test process. Obtain the IDs and safe
values for the specific installed version first. There are no guessed defaults,
directory searches, downloaded modules or fallback fixtures.

| Variable | Value |
| --- | --- |
| `RIZZ_TEST_VST3_EFFECT` | Absolute path to the native module file (Windows `.vst3`, Linux `.so` inside the bundle), not a directory. |
| `RIZZ_TEST_VST3_CLASS_ID` | Exact `vst3:` followed by 32 lowercase hex digits. May be omitted only for a single supported effect. |
| `RIZZ_TEST_VST3_PARAM_ID` | Decimal VST3 ParamID, not a row number. Choose a visible, writable, continuous, persistent control. |
| `RIZZ_TEST_VST3_VALUES` | `A,B`: two safe normalized positions in `[0,1]`, each different from the initial value and each other by more than `0.00002`. Readback tolerance is `0.00001`. |

### Optional auxiliary input journey

Leave `RIZZ_MAIN_ONLY` **unset**. In addition to the inputs above, set **both**:

* `RIZZ_TEST_VST3_AUX_WIDTH=1` for one mono auxiliary input or
  `RIZZ_TEST_VST3_AUX_WIDTH=2` for one stereo auxiliary input.
* `RIZZ_TEST_VST3_AUX_STATE=<decimal ParamID>=<normalized position>` (the
  variable's value is `ID=value`). Use a **different** visible, writable,
  persistent parameter and a non-initial position in `[0,1]`. This can enable
  external detection (use `0` or `1` for a switch) or adjust threshold when
  the effect already listens to the external input.

Use a stereo compressor that ducks on the external signal with just this setup.
For `RIZZ_TEST_VST3_PARAM_ID`, choose automatable output gain. Both positions
must give measurable, unclipped output and differ by at least 1 dB with and
without ducking. At least one of unkeyed A and ducked B must also differ
from the dry signal by at least 1 dB, so bypass is distinguishable from the
stepped render. Avoid program changes, meters, quantized gain or dynamic
controls. The host cannot identify every multistep parameter.

```sh
cargo test --manifest-path experimental/rune/Cargo.toml --locked --offline --lib -- --ignored --exact controller::plugins::tests::interop::installed::installed_vst3_aux_input_journey --nocapture
```

The controller generates a four-second 440 Hz main tone (0.125 peak) and two
muted, identically named tracks carrying a 1.5-second 220 Hz key (0.8 peak)
at 0 and 2 seconds. Only the main track should reach the mix. The test checks
the negotiated width and keyed activation, writes the controls during null
playback and measures stereo RMS in fresh float WAV exports at 1–1.25 and
3–3.25 seconds. Each render must be finite and each window within
`[-90, 0)` dBFS.

1. Render a dry reference before insertion. Compare manual A and B against
   automation. With constant A, changing the pre-fader source must move at
   least 1 dB of attenuation between windows.
   The unaffected window must match the muted post-fader control within 0.2 dB.
2. On the late key, step from A to B at tick 3840 (2 seconds at 120 BPM).
   Each window must match its manual reference within 0.2 dB. Switching to
   post-fader must remove at least 1 dB of late attenuation. Undo and recheck.
3. Save a copy and reopen offline. Check the device, instance, class, source,
   tap, state blob and exact automation points. Activation without a scan,
   route replacement, automation access and export must fail without changing
   the document. The empty session scan simulates a missing effect; the file
   stays in place.
4. Bypass the offline insert, save another copy and reopen. Only the enabled
   flag may change in the device chain. Compare the saved state byte for byte
   across this offline edit and recheck the exact key and lane. Adopting the
   scan alone must leave the insert offline and export blocked even in bypass.
5. Explicitly activate in bypass. Check keyed activation and the independent
   state parameter. Generic writes and lane edits must fail, and no automation
   IDs should be offered. Both windows must match the dry reference within
   0.2 dB. Enable the effect, check the bound lane and compare both windows
   with their manual A/B references. Undo must return to dry; redo must
   restore the stepped result.

Record commit, OS, class ID, effect version, parameter choices, width, logged
levels and test outcome together. A pass covers that setup only. Long release,
latency, random modulation, extra setup requirements or a detector that does
not duck can fail these criteria. The test measures offline window levels;
it does not establish sample accuracy, stereo channel independence, editor
behavior, physical-device playback or universal compatibility.

## Separate checks

The two-instance state check requires only the common inputs and the
repository's `examples/afterglow/break.wav`. It bypasses the first insert
while both are offline, re-saves and reopens, checks both blobs, activates
in reverse order and checks independent readback through enable and removal.
It does not qualify auxiliary audio.

```sh
cargo test --manifest-path experimental/rune/Cargo.toml --locked --offline --lib -- --ignored --exact controller::plugins::tests::interop::installed_vst3_two_instances_restore_independently --nocapture
```

`controller::plugins::tests::interop::detector::synthetic_detector_journey`
builds and runs the in-tree detector fixture separately. Its known-response
mono/stereo results and the ordinary module-free assertion tests are **not
installed third-party evidence**. The installed harness rejects the in-tree
`RIZZFXTR` class family (including Gain and the bus detectors) when validating
an explicit class ID before scan and when checking the selected class after
scan. This does not authenticate a module. The operator must establish
provenance before running either check.
