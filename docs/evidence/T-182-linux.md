# T-182 · A1 clip gain · Linux

Base `8732795`, isolated red `061a160`, implementation `0170575` on
`task/T-182-A1`. Builder evidence; independent review and desktop integration
pending. Debian Linux 6.12.113 x86_64, EPYC 7742, rustc 1.100.1, debug profile
without debug info, offline, one build job. No callback or engine changes.

## Decision and compatibility

The old `agent/edit.rs` rebuilt a clip even for gain alone. `session/arrange.rs`
and `app/inspector/clips.rs` build `SetClipGain`, `session.rs` checks permissions,
and `DocumentController::edit_batch` pushes only after all commands succeed.
The new [application API](../changes/CR-draft-T-182.md) uses that core command
and its stable-ID replacement in `crates/rizz-core/src/edit/mod.rs`. Keep
`Session` guards and use the existing batch path on the same snapshot. Arrange's
base slider starts at −96; the shared v1 request floor is −120. The core model
itself accepts lower levels. Menu wiring and visual results belong to integration.

Selectors remain local to the CLI. The v1 catalog checks the parsed number
before narrowing to `Db`. [RFC 8259 §§4,6](https://www.rfc-editor.org/rfc/rfc8259.txt)
was consulted directly for duplicate members, number grammar and precision;
`"-inf"` is the existing project string convention. The revision still hashes
the exact source bytes. Private steps preserve optional revision checks,
unknown fields and compound actions. Output still uses a verified sibling
and no-replace hard link. No permission, schema or dependency changes.

## Parity and refusals

`apps/rizzdaw-cli/tests/clip_gain.rs` generates fixed IDs and two equal-start
clips referencing the same offline WAV. Source BLAKE3
`bfb17044e17e8138d46d63cc44a85eed4164d7c339b206bf2946fd95358357f8`.
From −2.375 dB, the test compares preview, apply, reopened tracks and media,
typed command and a separately constructed core command. It checks exact
undo/redo snapshot pointers. The menu column is an integration expectation,
not a claim of GUI execution.

| v1 request | CLI plan + copy reopened | typed/core outcome | expected menu history |
|---|---|---|---|
| 3.5 / −3 | +3.5 / −3 dB | same | one each |
| `"-inf"` | silence | `Db::NEG_INF` | one |
| −120 / +24 | exact finite endpoints | same | one each |
| −2.375 | `changed:false`, copy allowed | no typed command | zero |
| −120.0000001 / 24.0000001 | invalid before f32 rounding | typed rejects −120.125 / 24.125 | refuse outside domain |
| frozen sibling (both markers) | invalid even on equality | planner refuses | refuse |
| missing clip | invalid | planner refuses | refuse |

Other checked file boundaries: duplicate clip names require UUID; wrong types,
nonfinite tokens, overflow, unknown action field, empty recipe or change,
invalid second step and invalid compound fade publish nothing. A future schema
is read-only. Stale revision, non-sibling output and overwrite are refused.
The valid no-op and an unchanged sibling exercise the skip path. Fixtures and
temporary copies are generated and removed by tests; no audio required.

## Commands and observations

Each `cargo` command below used the exact prefix
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/c182 CARGO_BUILD_JOBS=1`.
Four existing unused workspace dependency warnings. Exit 0 unless noted;
successful Rust tests had zero failures and zero ignored.

| Command | Result |
|---|---|
| `cargo test --locked -p rizzdaw-cli --test clip_gain` | red exit 101 E0432 missing module |
| `cargo test --locked -p rizzdaw-cli --test clip_gain --test agent` | initial green 1 + 10 |
| `cargo test --locked -p rizzdaw-cli --test clip_gain -- --nocapture` | expanded 5 passed, fixture hash above |
| `cargo test --locked -p rizzdaw-cli` | 60 passed including 5 gain, existing render and agent tests |
| `cargo fmt -p rizzdaw-cli -- --check` | clean |
| `cargo clippy --locked -p rizzdaw-cli --all-targets -- -D warnings` | clean |
| `cargo build --locked -p rizzdaw-cli` | baseline and candidate built |
| `python3 -B scripts/check-mcp.py --cli /dev/shm/c182/debug/rizzdaw-cli` | Link guards, discovery, plan/apply/reopen and other probes passed |
| `cargo test -q --locked -p rizz-persist --features fault-injection` | first timed out at 120 s; retry with 360 s allowance: 76 passed including doc test |
| `cargo test -q --locked -p rizz-engine --lib analysis` | 4 passed, 37 filtered |
| `git diff --check`, `git diff --cached --check` | clean |

### Control-side timing diagnostic

`/dev/shm/c182/debug/rizzdaw-cli inspect examples/afterglow/Afterglow-Mix.rizz.json`
provided revision and first nonempty track's first clip. Input SHA-256
`ac7774d2f3f00cb233a4f500ae6c3f21b49958d08e4b59bde3130cf4a0458c2a`.
Python `subprocess.check_output` ran the same executable with `plan` on this
file and `-` for stdin, v1 recipe with revision, UUID selectors and alternating
−3/−6 dB starting at −3. Timed complete processes via `perf_counter_ns`,
checked final gain outside timing. Raw elapsed milliseconds, warm-up first:

- One action: 60.583; 61.591, 15.231, 14.606, 72.215, 17.559.
- 128 actions: 146.652; 181.720, 352.309, 136.395, 174.325, 164.024.

Shared host, no isolation or baseline comparison. These are CLI diagnostics
only. Gain alone skips the generic clip reconstruction/sort; selection, freeze
and core ID lookup scan clips, and each step still validates the document.
No measured speedup or device performance claim.

**Pending:** combined desktop/UI tests, menu parity and listening, full Linux
and Windows gates, hardware and integrated review journey. This lease covered
the shared application API and CLI. **Rollback:** remove desktop callers first,
then revert `0170575` and `061a160` together to restore the original file editor.
No project conversion or switch required.
