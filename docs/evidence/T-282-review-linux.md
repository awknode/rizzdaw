# T-282 · V12 factory banks and discovery

Audio authored the factory library. Lead review covered the bank counts,
the two detector bands, patch provenance and selection semantics. The
factory expands to the existing v1 controls and routes. The CLI and MCP
store that expansion. An ordinary edit keeps the existing values even if
the factory label is present. Selecting another preset resets the patch.

## Listening · `0d377bf` · `nl1-presetbanks-cccd9f470f`

```sh
cargo fmt --check
cargo test --locked -p rizz-dsp --lib -- forge::presets
cargo test --locked --release -p rizzdaw-cli --test forge_presets -- --include-ignored --test-threads=1 --nocapture
cargo clippy --locked -p rizzdaw-cli -p rizz-dsp --all-targets -- -D warnings
```

Four passed, zero failed or ignored. All **384** stereo one-bar renders
(128 presets × C1, C3 and C5 at 140 BPM) were audible and unclipped.
Linear peaks ranged from 0.00545462 to 0.14950351. All 24 Wobble presets
matched their declared rates within 3% at 140 BPM. Crosswalk's four beats
also passed at 150 BPM. The largest of its eight errors was 2.25%.

| Wobble 1/8T | A3 journey rate | Peak-to-trough | Sample peak |
|---|---:|---:|---:|
| 140 BPM | 7.00 Hz | 27.55 dB | −24.22 dBFS |
| 150 BPM | 7.50 Hz | 27.55 dB | −24.34 dBFS |

The first pass had used the general 150–2,000 Hz band for the J1 sweep.
It reported no confident rate (ratios 0.279 and 0.265). The regression now
reports that result separately and asserts the prescribed 200–2,000 Hz
journey measurement with the stricter 2% limit. The other patches use the
general band. Metallic bass patches use periodic tables for their timbre;
they do not introduce a new FM synthesis engine.

## Discovery · `e64baae2` · `nl1-presetdiscovery-9e3ba51b39`

```sh
cargo fmt --check
cargo build --locked -p rizzdaw-cli
cargo test --locked -p rizzdaw-cli --lib --bin rizzdaw-cli --test agent --test forge --test forge_presets --no-fail-fast
cargo clippy --locked -p rizzdaw-cli --all-targets -- -D warnings
python3 -B scripts/check-mcp.py --cli "$RIZZ_TEST_CLI"
python3 -B /tmp/opencode/nl1-8894eaf/two-astra/forge_mcp.py "$RIZZ_TEST_CLI" --presets
```

`RIZZ_TEST_CLI` denotes the isolated debug binary. **84 passed, zero failed,
two ignored** (release listening cases above). Formatting, strict Clippy
and both probes passed. The CLI planned one preset from each of eight banks.
All 48 Wobble/Bass entries advertise four mappings. On Crosswalk, M1 at
0.75 cleared the pattern and selected 1/16, M2 at 0.5 produced depth 0.25,
M3 at 0.25 gave 4.5 dB filter drive and 9 dB Shaper drive without changing
bias, and M4 at 0.125 set table position. Two enabled Shapers rejected the
recipe before file creation. Inspection after reopening preserved the edit;
a subsequent level change did not re-expand the selected sound.

Integration `b9e405f` has the same `apps` and `crates` content as `e64baae2`.
This covers V12. V10 desktop controls, U2 audition, human J1 and the native
Windows gate remain separate checks. No contract changes or dependencies.
I did not access forbidden sources (§0.2).
