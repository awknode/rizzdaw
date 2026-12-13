# 0.1.1 · Audio recording reliability

[Timeline Takes](takes-linux.md) reported a failed count-in on virtual
output. [Signal on Windows](windows-signal-integration.md) deferred the
interactive count-in checks. Source review found that the recording worker
cancelled an audible count-in on **any** output error, including playback
underruns that the ALSA backend tries to recover. An output setup error
also prevented opening the input. These are reproducible failure paths;
the original virtual-device session was not repeated here.

The recorder now follows the input clock across output failures. After a
reported playback underrun the click skips missed beats. Loss of output
leaves a visual count and a warning. Input overruns and timestamp gaps
remain fatal. The writer checks the WAV header and reads the final frame
before offering each file, including on clean stops. This is a bounded
readability check, not a checksum or a guarantee against later file edits.

## Linux checks

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/../signal/target cargo test --locked --config 'profile.test.package.rizzdaw.codegen-units=128' -p rizzdaw --lib capture:: -- studio::takes:: recording_controls_clear_the_take_footer --test-threads=1
bash /tmp/opencode/rd-env rustfmt --edition 2024 --check apps/rizzdaw/src/capture.rs
git diff --check
```

37 tests passed and both formatting checks passed. The package override
forced a worktree rebuild after the shared target reused stale tests. Four
existing unused workspace dependency warnings. The input-only ALSA fixture
deliberately reports a missing playback slave. Its one-bar count and one-bar
punch at 240 BPM produced exactly one second of WAV at the requested tick.
Injected output gaps tested 44.1 kHz input and 48 kHz click under the
allocation guard. Additional regressions cover missing saved input, cancelling
a visual fallback and rejecting a truncated WAV on a clean stop.

Remaining: full integration gate, physical device and Windows checks,
including actual click audibility, timing, unplug/reconnect and overdubs.
Independent streams and backing playback remain approximate.
