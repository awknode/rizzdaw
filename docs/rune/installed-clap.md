# Installed CLAP auxiliary-input check (Linux and Windows)

This is an **opt-in procedure, not an installed-plugin result**. Use the
post-RW26 keyed host and controller together. Set `RIZZ_CLAP_KEY=1` and leave
`RIZZ_MAIN_ONLY` unset during discovery and hosting. Explicitly rescan a
previously rejected module. A saved CLAP route binds the device, instance and
class; it cannot approve a module. With the opt-in disabled, the saved edge
can still be removed offline. Older builds cannot read the extra routing
field; work on a copy. An unsupported layout or missing test is not a pass.

Use a fresh shell and an independently installed effect you are authorized to
run. The single-file probe executes native code in the test process, including
probing other classes in the same module **before** selection. Trust the whole
file first. No hardware, editor, folder search or persistent scan cache is
needed. A fake output device is not a sandbox.

## Inputs

Choose a stateful compressor with stereo main input and output, exactly one
mono or stereo auxiliary input and no other ports. It must duck on an external
key with the settings below. Obtain the exact IDs and safe values from the
installed version. Set all seven variables for the test process only:

| Variable | Required value |
| --- | --- |
| `RIZZ_TEST_CLAP_ALLOW` | `trusted-installed-effect` |
| `RIZZ_TEST_CLAP_EFFECT` | Absolute path to a regular native `.clap` file, not a symlink or directory. |
| `RIZZ_TEST_CLAP_ID` | Exact CLAP descriptor ID, even for single-class modules. |
| `RIZZ_TEST_CLAP_AUX_WIDTH` | `1` for mono or `2` for stereo. |
| `RIZZ_TEST_CLAP_PARAM_ID` | Decimal parameter ID of a visible, writable, persistent, continuous **automatable** output gain. |
| `RIZZ_TEST_CLAP_VALUES` | `A,B` as normalized positions in `[0,1]`, each more than `0.00002` from the other and from the initial position. |
| `RIZZ_TEST_CLAP_AUX_STATE` | `ID=position` for a different visible, writable, persistent control, e.g. an external-key switch or threshold. Use a non-initial normalized position. |

Use settings that leave measurable, unclipped output with and without ducking.
The probe reads normalized settings within `0.00001` and writes **plain**
gain readbacks into the lane. It requires automation; a nonautomatable effect
cannot be qualified by this procedure. Never substitute a row index for an ID.

From the repository root on a complete checkout with cached dependencies:

```sh
cargo test --manifest-path experimental/rune/Cargo.toml --locked --offline --lib -- --ignored --exact controller::plugins::tests::interop::installed::clap::installed_clap_aux_input_journey --nocapture
```

Require **one test run and passed**. The ignored test checks its exact filter
and the inputs before calling `scan_one`. Do not run a broad ignored suite.

## What a pass measures

1. Check the file key across the scan, unique descriptor ID, effect role,
   port layout and negotiated width. Use a session-only scan and explicit
   insert. Two muted, identically named tracks provide early and late keys;
   only the four-second 440 Hz main tone should reach the mix directly.
2. Compare dry, manual A and B, and automated float WAV exports at 1–1.25 s
   and 3–3.25 s. Switching pre-fader source must move at least 1 dB of
   ducking; a muted post-fader tap must remove it. A and B must differ by
   at least 1 dB in both windows. Step A to B at tick 3840 (2 s at 120 BPM).
   At least one stepped reference must differ from dry by 1 dB or more.
3. Reopen the saved song separately for each tap. Adopt the scan, explicitly
   activate and drive the live engine through a stepped stereo device callback.
   At 3 s the key meter must identify the late source, peak above 0.1 pre-fader
   and read zero post-fader. Compare each window to the offline render
   within 0.2 dB. Both paths require complete finite output and stereo RMS
   in `[-90, 0)` dBFS per window.
4. Reopen without a scan, verify identity, route and exact lane, and check
   rejected activation, export and edits. Bypass while offline, re-save and
   reopen with unchanged state bytes. Scan adoption alone must not load the
   effect. Explicitly activate, check state recall and dry bypass, then check
   the stepped export through enable, undo and redo.

Record commit, platform, provenance, vendor, version, ID, settings, width,
logged levels and outcome. Long release, latency or nondeterministic processing
can violate these window comparisons. This does not measure physical audio,
sample accuracy or channel independence. The module-free assertion tests,
project-owned CLAP fixtures and synthetic VST3 detector are separate evidence.
The installed probe rejects `org.rizzdaw.*` and `vst3:` selectors; IDs cannot
authenticate a binary. There is no fallback to fixtures.
