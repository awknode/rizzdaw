# T-276 · V9 Forge editing, macros and reopening

## Findings and corrections

Effects checked the original registry against the patch decoder and the
seven live destination IDs. The first binding lacked macro mapping and
described only a subset of settings. Audio added explicit `null` to clear
an inherited rate pattern, plus a black-box recipe using all 394 scalar
controls and four patterns. The integrated registry lists `target` only for
the seven live continuous destinations. The CLI expands the preset before
writing, so reopening does not depend on the preset library.

Audio's second review found that projecting a scalar or array as a rack
could panic and that desktop writes could change the sound without updating
the backing. `ca34652` projects validated mappings, values, bypass and
automation. `ea6cbca` guards manual commits, removal and written curves on
native and compatibility tracks. The desktop editor is read-only for Forge
racks. Recipe edits recompute the sound from the saved score. Stale, disabled
or unsupported inputs do not authorize a new print.

The 64 MiB budget includes both imported WAV bytes and tick-rounded prints
with a 4 KiB header allowance each. At 192 kHz and 120 BPM, 26,160 ticks
plus 30 seconds of tail leaves 96,768 bytes for an attachment. Both action
orders reject one extra 16-bit sample. A tempo change reprints enabled
owners once at the final tempo. Plan checks the score without publishing;
apply owns the new media directory until the project link succeeds. A
late collision test exercises rollback, not recovery from a process crash.

## Frozen verification

`nl1-forgeguard-a505af1ece` used `2d5d355000946e99d56136d4f4017632dd631e17`
over `c857268`. This corrects the earlier name collision at `56e3a1d`.
All commands below exited zero. **209 passed, 0 failed, 1 ignored.**

```sh
cargo fmt --check
cargo build --locked -p rizzdaw-cli
cargo test --locked -p rizzdaw-cli --test agent --test forge --test forge_host --test forge_export --test modulation --test route_v2 --no-fail-fast
cargo test --locked -p rizz-engine --test forge_print --test forge_score --test forge_wobble --test rt_safety --no-fail-fast
cargo test --locked -p rizz-persist --features fault-injection
cargo test --locked -p rizz-engine --test macro_lanes --test modulation_inserts --no-fail-fast
cargo test --locked -p rizzdaw --lib -- session::rack project::forge app::trusted --test-threads=1
cargo clippy --locked -p rizz-engine -p rizzdaw-cli -p rizz-dsp -p rizzdaw --all-targets -- -D warnings
python3 -B scripts/check-mcp.py --cli "$RIZZ_TEST_CLI"
python3 -B /tmp/opencode/nl1-8894eaf/two-astra/forge_mcp.py "$RIZZ_TEST_CLI"
```

The release-only motion cost test was ignored in this debug run. Coverage
includes live versus printed audio with automated logarithmic macro ranges,
overlapping notes, wrapped playback, stale bindings, protected original
files, corrupt wrappers, allocation guards and the exact-size audio case.
The external stdio probe used a one-bar 120 BPM `new-song` Bass, Wobble
1/8T and an inverted 0.8→0.1 position mapping. It checked read-only planning,
denied writes, stale revision, apply, inspect, one WAV, collision protection
and unchanged source bytes through `scripts/rizz-mcp.py`.

## Follow-up after this pin

Effects traced an insert-only `modulate` to a saved owner without an active
draft. This could invalidate local graph binding on trusted reopen. The
`c1b654b` guard rejects such writes by stable owner, including after rename.
Post-instrument curves remain available with `automate`. It also protects
disabled and opaque clips from trims. Static re-review cleared the blocker;
`6bfc35a` tests reverse order, in which an ordinary insert modulator becomes
ineligible at conversion.

## Full CLI follow-up · `nl1-forgegraph-81f8abddd4`

Tested `6bfc35add41eeb4e9f7473901eda164f7a140905` on published `b75e376`.
**170 passed, 0 failed, 2 ignored.** The release J1 journey and optional
native CLAP key fixture are separate checks. All commands exited zero:

```sh
cargo fmt --check
cargo build --locked -p rizzdaw-cli -p rizz-test-plugin
cargo test --locked -p rizzdaw-cli --no-fail-fast
cargo clippy --locked -p rizzdaw-cli --all-targets -- -D warnings
python3 -B scripts/check-mcp.py --cli "$RIZZ_TEST_CLI"
python3 -B /tmp/opencode/nl1-8894eaf/two-astra/forge_mcp.py "$RIZZ_TEST_CLI"
```

`saved_forge_rejects_insert_motion_even_without_a_patch_edit` passed. The
control recipe proves the insert works on an ordinary track. Both draft
orders, saved standalone edits, tempo permutations and a rename reject the
incompatible graph. A separate device curve retained the original wrapper
and reopened through the trusted reader. Disabled and future slots rejected
trim and insert modulation. No replacement project or partial WAV remained.
The CLI suite also covered legacy mix-lane bytes, six generators, normalized
rack mappings and the seven live Forge targets. This closes the recipe review
for V9 and the remaining M5 integration dependency.
