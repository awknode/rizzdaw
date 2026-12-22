# WSP2 · Forge integrity correction · HOLD

22 Dec 2026. [Integration](wsp2-integration.md) · [owner session](wsp2-owner-session.md) · [promotion plan](wsp2-promotion.md) · [previous evidence](wsp2-qualification-5f112d239.md). The build input is this triple, never a moving branch or a later documentation revision:

| Identity | Git object |
|---|---|
| Commit | `d39538b44cc913beba730eb5e9d3db0e0bec5e92` |
| Tree | `bf99cd543bd4fa8ef0ec8b2ed9c0e0268b195c52` |
| Parent | `8fb07a548c3dda8434db9fbbf4a48df0dbf99487` |

Before and after each stage, from the actual build/test cwd, check `git rev-parse HEAD HEAD^{tree} HEAD^` and `git status --porcelain -uno`. Use Rust 1.100.1, locked dependencies, `workspace-experimental,manifold-experimental`, reference renderer and Windows accessibility. Record SHA-256 and byte size of the selected Cargo artifact, `profile.test=false` for genuine programs. Retain prior evidence privately on each host, use new output locations and provide sanitized results only. Zero discovery is void.

## Decisions and assignments

| Gate | Owner | Result | Evidence or remaining requirement |
|---|---|---|---|
| Source | Astra | PASS | [Delivery boundaries](wsp2-deliveries.md); M→C 0/562. Both lock blobs unchanged. No Windows harness imported. |
| Local Forge regressions | Astra | PASS | Three targeted red/green checks below. Direct rustc only. |
| Broader local controls | Astra / RE1 | FAIL | Cached-dependency staccato result below needs matching Cargo disposition. |
| Independent builds and affected coverage | RE1 | NOT RUN | [Admission](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7967199588). Require genuine Studio, delivery, CLI, applicable controller, routing, RT, meter, persistence fault injection, Forge editor and controls. No historical repetition of the 396 transaction. |
| Project integrity and music | RE1 | NOT RUN | Rejected Stretch/reverse, move, paste, muted assignment leave history, backing and Save intact; neutral assignment works. Tidemarks independent editable media, undo/redo/save/cold reopen, paired delivery and measured edit. |
| Timing and resources | RE1 | BLOCKED | [Protocol](rw26-callback.md). Previous misses include above-budget CPU observations. Require corrected-pin phase timing and actual sustained-open/idle/playing RSS. Bound contention, retirement and shutdown or explicitly document unresolved risk for owner disposition. |
| Strict journey | RE2 | NOT RUN | [Assigned](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7967181816), admission unconfirmed. Interrupted recovery and genuinely live distinct reopen through delivery, rejected then valid edits, Grains gate/signal/cue/meter/retrigger/release/print and Northbound same-source 127/512. |
| Windows native | Windows Integrator | BLOCKED | [Custody, card and assignment](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7967181879). Isolated -j1 builds, genuine default endpoint, operator-coordinated local mic take/commit/play/reopen, [installed VST3](installed-vst3.md), automation, Mixer, workspace, UIA actions, physical keyboard, floats and DPI, transport readout vs pixels, recovery, relocation and export. |
| Physical MIDI / installed CLAP | Windows Integrator | DEFERRED WITH REASON | Unavailable on laptop. |
| Supervised first play | Kyle + Windows Integrator | BLOCKED | Earlier `0c8c38715` launch folder and playback reported. Need exact local card/command, fresh collected Tidemarks with intact independent media, editable blank Forge, note change, undo/redo, save and cold reopen. No packaging prerequisite. |
| Monitored musical acceptance | Kyle | NOT RUN | Listen, make and reopen music on identified build. No inference from loopback or null device. |
| Round 10 | Kyle / Baba | BLOCKED | Owner authorizes after qualification; independent listening and scoring. |
| Repository gates | Astra / RE1 / Windows | NOT RUN | [Commands](wsp2-promotion.md): feature matrix and regression suites on capable Linux host, Windows full `scripts/check.ps1`, guarded source review, legacy project and migration checks. |
| Main | Astra + Kyle | BLOCKED | Exact C review, accepted results and scope, rollback assets, exclusive window, explicit main approval. |
| Distribution | Kyle | BLOCKED | Separate rights, notices, version, feature-specific packaging, signing, platform and release authorization. |

## Why a correction was necessary

- At `5f112d239` a guarded controller probe (`6a4b572445e52b8cff7debe933e4562df556b2c9e2e95c3b9689e9e59afadcb2`, 58977216 B) verified Save/reopen, then accepted 1.5× Stretch of a retained Forge wrapper with slot enabled and disabled. Both Save attempts failed serialization. Pasting ordinary audio on a direct Forge track failed normally while enabled but succeeded then broke Save when disabled. Undo restored Save/reopen. Assigning Floor Pillow to −∞ MIDI changed export left peak from 0 to 0.039167687, retained −∞ and refused reset.
- `8fb07a548`: three exact assertions failed, exit 101. Test executable `9fb935a218c691058083190312996474c135ad22d03e39a2bcb4d679a08c81b6`, 80371152 B. `d39538b44`: all three passed, 479 filtered, `c42138b0680908bdfadfe5cf32e90a0ba4d2337cfa329aacc0d1a54689868e20`, 80374520 B. Direct `rustc --edition=2024 -Cdebuginfo=0 --test --crate-name rizzdaw_rune experimental/rune/src/lib.rs` with both feature cfgs and cached Cargo fingerprint externs. `--exact --test-threads=1` with `controller::notes::tests::{disabled_live_forge_refuses_audio_before_history,live_forge_assignment_cannot_unmute_a_clip,tempo_cannot_invalidate_a_verified_retained_forge_print}` expanded as separate names.
- Stretch now rejects Forge backing before media generation. Disabled direct MIDI takes the same in-memory check as persistence before host changes. Incoming MIDI with non-unity gain or fades is refused on assignment and direct paste/cross-track move. Existing documents are not rewritten. No renderer, DSP, plugin, scheduling, lockfile, version or protected-root changes.
- Same binary serial union `controller::{arrange,notes,forge,stretch,collect,recovery,tests}::`: initial 90 s harness timeout void. Unbounded run 128 passed/2 failed/3 ignored, 349 filtered. Demo budget lacked sparse checkout media; after adding tracked `examples/showcase` only in this isolated checkout exact retest 1/1. `controller::notes::group_tests::staccato_gates_playable_tails_without_reordering_doubles_or_touching_archives` returned unsupported MIDI recipe with cached dependencies. [Fresh Cargo check requested](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7967241881). No product attribution yet.
- `git diff --check` and protected-root diff from M clean, changed Rust files passed `rustfmt --edition 2024 --config skip_children=true --check`. Full independent repository and Windows gates outstanding.
