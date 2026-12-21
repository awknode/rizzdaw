# M3 · compiled rack lanes and recording

Independent integration review of `5c4dec5`, `7f9af81` and `91f8f92`.

The track extension checks the version, addresses 1–8 before indexing,
distinct targets and 1–4096 increasing ticks with normalized values. A
malformed or unsupported bank cannot be rewritten by the editor. The pass
keeps the original lane and an edit generation, merges the covered interval
and commits through one history operation. Discard clears the monitor.

The compiler builds tick and sample tables before playback. Consumers share
immutable tables, each with its own preview counter. The callback reads the
base at the compensated stage position before adding M2 offsets. A lane
without an M2 source uses the ordinary base through the checked output
lookup. `PositionHistory::clocked` wraps the existing delayed iterator.
Tempo stamps are requested for an active macro binding; plain v1 projects
retain their original history allocation. The new callback code uses no
heap operations, blocking, I/O or reference-count transfers.

**Finding:** removing the last lane omits the field from the live track.
The persistence merger also reads a legacy side map and fills in missing
keys, so reopening a project could cause a cleared lane to return at the
next save. `aa27794` detaches the duplicate during session reset. The new
check performs reopen → clear → undo → redo → save → reopen, checking a
sibling field as well. It also adds a 512-frame partition and distinguishes
the two samples around the 250 ms monitor expiry without M2 saturation.
These additional checks require a fresh run before acceptance.

## Original combined verification

`nl1-writepass-8e4dc6dd9c`, `5b3f25d` plus `91f8f92`: 139 tests passed,
one ignored, zero failed. Formatting and strict Clippy passed.

```sh
cargo fmt --check
cargo test --locked -p rizz-engine --lib -- rack modulation automation modulator --test-threads=1
cargo test --locked -p rizz-engine --test macro_lanes --test modulation_inserts --test rt_safety --test routing_time --test transport --no-fail-fast
cargo test --locked -p rizzdaw --lib -- session::rack automation modulation audio::bass prepared_playback --test-threads=1
cargo test --locked -p rizz-ui --lib -- views::devices widgets::knob widgets::units vm::help rack --test-threads=1
cargo clippy --locked -p rizz-engine -p rizz-audio-io -p rizzdaw-cli -p rizzdaw -p rizz-ui --all-targets -- -D warnings
```

I did not access forbidden sources (§0.2).
