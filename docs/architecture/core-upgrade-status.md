# Core architecture · integration ledger

Development branch `preview/core-architecture`, coordinator T-202. [Packets](../parallel-core/README.md) · [dependencies](../parallel-core/dispatch.json) · [decisions](core-decisions.md) · [Windows handoff](../handoff/core-windows.md).

**Verified preview `de48e14`:** [Linux gate](../evidence/T-202-integration-linux.md)
passed 1,356 workspace and 76 fault-injection tests; 28 ignored. Windows
candidate verification remains open. V1 Link pairings are playback-only;
proposals require authenticated v2. The reviewed test-only workshop and
recovery additions at `8d1551c` remain on `task/T-202-link-proof`.

Baseline `87327959d0398a707e6cd34f948da75589afded9` combines Windows `87da6e9`, the cumulative Linux production preview `7c30ea7` and the six planning files from PR #1 (`a9f1041`). Keep CR-005 and the released root files; do not reapply the historical T-170 patch. No new product version.

**Windows refresh, 2026-12-14:** `origin/main` advanced to `e4dadca` (0.8.3).
`f89ea81` integrates the production series and Windows-owned expanded VST3
hosting. Its eight commercial classes passed the Windows matrix per
[the release evidence](https://github.com/mojomast/rizzdaw/blob/e4dadca/docs/evidence/windows-production-083.md).
Those results apply to the release. T-202 merged that history at `18a4a77`,
including the released VST3 guide, CR-006/007, cache v2, editor and production defaults. The
architecture gain and experimental layout decisions are now CR-011/012.
`be21ec5` includes the upstream [0.8.3 publication record](../evidence/windows-production-083.md)
from `eb6a407`. The [Linux integration log](../evidence/T-202-integration-linux.md)
links the follow-up checks for adapters, cache quarantine, export and reset.
`20d1e66` pins the exact owner-approved Windows acceptance screenshot.

## Combined acceptance by capability

See the [before/after assessment](core-assessment.md) for the audible-edit
measurements, experiment limits and rollback instructions.

| Capability | Comparison with the baseline | Remaining decision or external check |
|---|---|---|
| Native mix | `0030401`: [160 identical comparisons](../evidence/T-181-linux.md); `b649d98`: 140 identical generated comparisons | Matched Windows and Linux renders; Q3 only on reproduced drift |
| Native plugins | Windows CR-006 default plus opt-in main-only adapters. [Key on Night Market](../evidence/T-202-plugin-journey-linux.md): seven frames of delay, half gain, missing state survives reopen | Native Windows classes, editor and device tests; optional routing requires P5 approval |
| Playback and export | [Night Market](../evidence/T-202-media-journey-linux.md): 480 and 512 frames, four resident and four verified paged exports, identical bytes. Changed input produced no output | Physical device recovery, sustained page demand and memory measurements before any default change |
| Edit review | [Loopback proposal](../evidence/T-195-journey-linux.md) exercised reject, stale after undo, accept and replay through save/reopen. Separate [v2 proof fixtures](../evidence/T-195-proof-linux.md) passed | Human listening, pairing and dependency approval, Windows permission checks and workshop confinement before MCP activation |
| Scheduling and latency | Sparse lookup improves tested search cost. Dense and wide measurements remain inconclusive; serial processing stays the reference | Quiet-host Q2 pairs and hardware gates. I4 also needs an approved ownership and missed-worker contract |

## Dispatch

Each task branch is `task/<number>-<ID>`. Column **Owner** identifies the assigned specialist. **Review** means independent challenge of the indicated commit, separate from the builder's own tests. A dash means no evidence yet. A staged or partial packet cannot unlock integration of a dependent. For exact commands and hardware gaps see each `docs/evidence/T-<number>-linux.md` as it lands.

| ID | Branch | Owner | Needs | State | Implementation | Review | Tests | Performance | Blocker |
|---|---|---|---|---|---|---|---|---|---|
| P1 | task/T-179-P1 | Layout | — | accepted contract | `6f0631b` + `4f50de4` | precision, aliasing and rollback fixes | 76 plugin, 52 CLAP matrix, 8 VST3; 14 focused after review | [policy probe](../evidence/T-179-linux.md) | P2–P4 adapter and cache tests |
| I1 | task/T-180-I1 | Timeline | — | accepted opt-in | `ea95553` | `3eb9db4` no blockers | 199 engine/media pass; 6 release PCM | [10k → 16 checks, p99 43652 → 220 ns](../evidence/T-180-linux.md) | near-dense, reservation fault and Q2 before promotion |
| Q1 | task/T-181-Q1 | Parity | — | Linux oracle accepted | `9bd41d1` + `8b55d6a` | shifted channels and signed zero repaired | 17 tests; 80 baseline renders / 120 identical comparisons, 6 baseline PCM24 matches | [candidate comparisons](../evidence/T-181-linux.md) | cross-host comparison |
| A1 | task/T-182-A1 | Commands | — | accepted gain | `0170575` + `9000260` | inspector findings fixed | 60 CLI, 76 persistence, 6 Arrange and 2 Inspector passed | [operation measurements](../evidence/T-182-linux.md) | integrated musical journey |
| L1 | task/T-183-L1 | Analysis | — | accepted offline | `9ab897a` | DC offset and timing counterexamples fixed | 13 analysis passed | [8 s stereo pair: 11.689 s debug before corrections](../evidence/T-183-linux.md) | listening validation |
| H1 | task/T-184-H1 | Timing | — | accepted for probes | `5481725` | 4 findings repaired and rechecked; panic recovery regression added | 60 audio I/O, 2 desktop and 3 numeric checks passed | [248 ns paired median](../evidence/T-184-linux.md), null trial missed deadlines | physical device |
| M1 | task/T-185-M1 | Streaming | — | accepted reader | `ee9b3f1` | coalesced bindings and digest invalidation rechecked | 47 media passed | [196608 pool bytes at both durations](../evidence/T-185-linux.md) | M2 required for playback |
| P2 | task/T-186-P2 | VST3 | P1 | accepted opt-in | `9cc92d1` + `d17a5cc` + `b649d98` | [activation and synchronous remaps re-reviewed](../evidence/T-202-vst3-reconcile-linux.md) | 67 plugin tests, 2 ignored at `b649d98` | [six matching exports](../evidence/T-186-linux.md) | Windows candidate |
| P3 | task/T-187-P3 | CLAP | P1 | accepted opt-in | `047b844` + `29b34b0` | [processing failures invalidate offline passes](../evidence/T-202-clap-fault-linux.md) | 10 dynamic fixtures × two policies; 88 combined plugin tests | [development probe](../evidence/T-187-linux.md) | Windows candidate |
| Q2 | task/T-188-Q2 | Load | Q1 | harness accepted | `07f2fc5` | worst-pair and raw evidence rules revised | 5 Rust before review and 9 comparator passed | [130 exploratory runs](../evidence/T-188-linux.md), sparse paired median +98.01% | unqualified; 19 extra deep misses in losing pairs |
| A2 | task/T-189-A2 | Proposals | A1 | local model tested | `fe60e21` + `74427c5` | v1 authorization removed by owner decision | [20 Link tests](../evidence/T-202-integration-linux.md#link-version-boundary) | 21.09 s debug suite | authenticated v2 required |
| L2 | task/T-190-L2 | Range | L1 Q1 | accepted CLI | `6719deb` + `434ca7c` | fault silence and synth fallback re-reviewed; PCM24 padding fixed | [20 CLI tests](../evidence/T-190-linux.md) | 23975 frames exact; two tracks 3.94–4.60 s debug | L3 confinement before MCP |
| I2 | task/T-191-I2 | Ownership | I1 | offline model | `9262a8a` + `cebd2d8` | staged ownership, generation and active privacy | 8 model tests | [640 cases](../evidence/T-191-linux.md) | live exception requires decision |
| H2 | task/T-192-H2 | Periods | H1 | partial | `350db5e` + `c039447` | default multiple and endpoint ID lifetime fixed | 68 audio I/O before review; 4 periods + MSVC-target Clippy after | [native protocol](../evidence/T-192-linux.md) | Windows hardware |
| P4 | task/T-193-P4 | Catalog | P2 P3 | integration | `bd5dd14` + `b6b8fb3` | [v2, three policies and GUI quarantine](../evidence/T-202-cache-guard-linux.md) | 6 cache tests; [37 host checks](../evidence/T-202-host-guard-linux.md) | — | combined native verification |
| M2 | task/T-194-M2 | Playback | M1 I1 Q1 | opt-in integration | `915e75e` + `66ad1b7` + `932a961` | [demand through 32768 frames](../evidence/T-202-demand-linux.md) and [snapshot decode](../evidence/T-202-desktop-pages-linux.md) | 51 CLI, 29 stream/RT at `b649d98` | [524288 PCM bytes at 1× and 10× before fixes](../evidence/T-194-linux.md) | final combined recovery checks |
| A3 | task/T-195-A3 | Audition | A2 L2 | test-only pairing | `1dbb6d7` renderer, `afa14e6` client, `ce670b3` UI | expiry, mono and Studio isolation repaired | [51 desktop](../evidence/T-202-linux.md), 9 prototype | [Night Market desktop](../evidence/T-195-journey-linux.md) and [CLI](../evidence/T-202-musical-linux.md) | v2 implementation and native review |
| I3 | task/T-196-I3 | Workers | I2 Q1 Q2 | accepted test model | `1158b7b` + `a8f6ec9` | delay history, tempo and nonfinite fixes reviewed | [14 scheduler, 1 ignored](../evidence/T-196-linux.md) | earlier 64-track p99 52.50% worse; timings invalidated | fresh Q2 evidence; serial default |
| M3 | task/T-197-M3 | Range edits | M2 | opt-in integration | `c0fb09e` + `03b56d9` + `aeb9cb4` | [publication handshake and late invalidation](../evidence/T-197-linux.md) | 38 combined paged/stretch tests at `6d2c37c` | — | final device-start checks |
| L3 | task/T-198-L3 | Workshop | L2 A3 | fixtures only | `15ae2ad` | default denial and report metadata repaired | 19 isolated fixtures on branch | — | A3, confinement review |
| I4 | task/T-199-I4 | — | I3 H1 | queued | — | — | — | — | missed-worker contract |
| P5 | task/T-200-P5 | — | P4 | conditional | — | — | — | — | routing approval |
| Q3 | task/T-201-Q3 | — | Q1 | conditional | — | — | — | — | reproduced drift and owner decision |

## File leases

Each worker owns its packet paths, tests and individual evidence. Exclusive additional transfers: P1 layout registration in `rizz-plugin/src/lib.rs`; I1 index integration in engine `lib.rs`, `plan.rs` and `render.rs`; L1 review registration in `analysis.rs`; A1 shared operation registration in the CLI library; H1 callback wiring in `rizz-audio-io`. T-202 owns cross-card reconciliation, controller generation tracking, desktop integration, verification and the ledger. Separate Cargo targets per checkout; full checks on the combined preview. Use the existing serial resident path when an experiment is unavailable.

First seven worktrees started at `8732795`. Q2 `44bc057` owns standalone benchmark registration; I2 `d87451e` owns scheduler registration; H2 `5481725` owns period diagnostics; A2 `ff01ac7` owns Link and narrow session adapters; L2 `61a7606` owns CLI review dispatch. [Integration checks and R-PERF-01 baseline](../evidence/T-202-linux.md): 2.152× median in contention, below target.

P2 and P3 use `0f16699`, separate native adapters and instrument print paths with `RIZZ_MAIN_ONLY=1` reserved for development. M2 `20a7ff4` holds the exclusive engine source and processing lease. No live scheduling change is authorized by the I2 model.
I3 `86a383c` owns the isolated scheduler directory and harness only.
A3 starts at `985e87b` with CR-010 available at `5c80117`. P4 starts at
`ecb309d`. M3 `04f3411` and L3 `ecb309d` started with independent fixtures.
After M2 re-review, `9ab2d76` is the common source for desktop playback,
native range editing and the desktop musical journey. L3 remains fixtures only.
T-202 owns CLI export wiring. The Windows fixture and adapter reconciliations
start at `a03c54d` against `e4dadca`.
