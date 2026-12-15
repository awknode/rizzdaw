# T-285 · A7 · bounded wobble and riser review

Lead implementation, Audio independent review and corrections, lead
recheck of `6639b0c..a9c84a4`. See [usage](../agent-sound-design.md).
`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/batch.py sounddesign`
ran on `a9c84a481cbb55d2bf8b24a796bb6d3ee9cb3674`. The isolated Linux
batch `nl1-sounddesign-f8be98a456` passed **154 tests, 0 failed, 1 ignored**.

```sh
cargo fmt --check
cargo test --locked -p rizz-engine --lib -- modulators::
cargo test --locked -p rizz-dsp --lib -- auto_filter::
cargo test --locked -p rizz-engine --test forge_print --test forge_wobble --test modulation_inserts --test rt_safety --test routing_time --test transport --no-fail-fast
cargo test --locked -p rizzdaw-cli --test agent --test forge --test forge_host --no-fail-fast -- --test-threads=1 --nocapture
cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli -- agent:: rack::
cargo test --locked -p rizz-ui --lib -- vm::help
cargo clippy --locked -p rizzdaw-cli -p rizz-engine -p rizz-dsp --all-targets -- -D warnings
```

## Saved Forge wobble

The unchanged A3 listener on a complete interior bar of sustained C1
reported the following rates in Hz. Each beat met the 3% tolerance.

| BPM | 1/4 | 1/8 | 1/8T | 1/16 |
|---|---:|---:|---:|---:|
| 140 | 2.36833 | 4.66667 | 7.00000 | 9.33333 |
| 150 | 2.55625 | 5.00000 | 7.50000 | 10.00000 |

The original `nl1-sounddesign-840e2b3306` failed at activation. The first
quarter after enabling the window still reads high: 2.52 Hz (+8%) at 140,
2.6375 Hz (+5.5%) at 150. Keep this as a diagnostic. Single-beat detection
across activation is unreliable. An independent sample-clock test verifies
the first bar, including the rounded start, exclusive end, both polarities
and repeated traversal. No tolerance or production detector change.

## Host and transaction checks

The tests cover saved Forge reprinting, dry fallback, existing wet automation
and mode, invalid ranges, ambiguous owners, final-tempo riser and 4+4 bar
snare placement, exact span ramp endpoints and recipe audio limits. Source
and print costs are shared; rejected recipes must leave no new media. The
release modulation profile, native Windows and real agent trials were not
run in this batch. No new dependencies or core contract changes.

I did not access forbidden sources (§0.2).
