# Core architecture · integration ledger

Development branch `preview/core-architecture`, coordinator T-202. [Packets](../parallel-core/README.md) · [dependencies](../parallel-core/dispatch.json) · [decisions](core-decisions.md) · [Windows handoff](../handoff/core-windows.md).

Baseline `87327959d0398a707e6cd34f948da75589afded9` combines Windows `87da6e9`, the cumulative Linux production preview `7c30ea7` and the six planning files from PR #1 (`a9f1041`). The only textual conflict was the title of the VST3 guide. Keep CR-005 and the released root files; do not reapply the historical T-170 patch. No new product version. Recheck the Windows integration before accepting overlapping files.

The fetched branch inventory matched the planning baseline. Existing transport, automation, Rack, native clip print, Waveform/Stretch, Link status and optional transport, quarantine, project recipes, mix analysis and recording probes are inputs. Windows added native VST3 editor sizing, probes and path handling; those changes are included. Further Windows work outside fetched branches is unknown.

## Dispatch

Each task branch is `task/<number>-<ID>`. Column **Owner** identifies the assigned specialist. **Review** means independent challenge of the indicated commit, separate from the builder's own tests. A dash means no evidence yet. A staged or partial packet cannot unlock integration of a dependent. For exact commands and hardware gaps see each `docs/evidence/T-<number>-linux.md` as it lands.

| ID | Branch | Owner | Needs | State | Implementation | Review | Tests | Performance | Blocker |
|---|---|---|---|---|---|---|---|---|---|
| P1 | task/T-179-P1 | Layout | — | active | — | — | — | — | — |
| I1 | task/T-180-I1 | Timeline | — | active | — | — | — | — | — |
| Q1 | task/T-181-Q1 | Parity | — | active | — | — | — | — | — |
| A1 | task/T-182-A1 | Commands | — | active | — | — | — | — | — |
| L1 | task/T-183-L1 | Analysis | — | active | — | — | — | — | — |
| H1 | task/T-184-H1 | Timing | — | revision | `041b8b2` | 4 findings at `89a40b6` | 56 audio I/O passed, 1 opt-in | [536 ns paired median with probe](../evidence/T-184-linux.md), noisy VM | missed callbacks, stale handles, shutdown faults and start boundary |
| M1 | task/T-185-M1 | Streaming | — | active | — | — | — | — | — |
| P2 | task/T-186-P2 | — | P1 | queued | — | — | — | — | policy |
| P3 | task/T-187-P3 | — | P1 | queued | — | — | — | — | policy |
| Q2 | task/T-188-Q2 | — | Q1 | queued | — | — | — | — | parity |
| A2 | task/T-189-A2 | — | A1 | queued | — | — | — | — | semantic parity |
| L2 | task/T-190-L2 | — | L1 Q1 | queued | — | — | — | — | calibrated report |
| I2 | task/T-191-I2 | — | I1 | queued | — | — | — | — | serial reference |
| H2 | task/T-192-H2 | — | H1 | queued | — | — | — | — | periods and hardware |
| P4 | task/T-193-P4 | — | P2 P3 | queued | — | — | — | — | both adapters |
| M2 | task/T-194-M2 | — | M1 I1 Q1 | queued | — | — | — | — | residency contract |
| A3 | task/T-195-A3 | — | A2 L2 | queued | — | — | — | — | permission review |
| I3 | task/T-196-I3 | — | I2 Q1 Q2 | queued | — | — | — | — | ownership review |
| M3 | task/T-197-M3 | — | M2 | queued | — | — | — | — | backing access |
| L3 | task/T-198-L3 | — | L2 A3 | queued | — | — | — | — | confinement review |
| I4 | task/T-199-I4 | — | I3 H1 | queued | — | — | — | — | missed-worker contract |
| P5 | task/T-200-P5 | — | P4 | conditional | — | — | — | — | routing approval |
| Q3 | task/T-201-Q3 | — | Q1 | conditional | — | — | — | — | reproduced drift and owner decision |

## File leases

Each worker owns its packet paths, tests and individual evidence. Exclusive additional transfers: P1 layout registration in `rizz-plugin/src/lib.rs`; I1 index integration in engine `lib.rs`, `plan.rs` and `render.rs`; L1 review registration in `analysis.rs`; A1 shared operation registration in the CLI library; H1 callback wiring in `rizz-audio-io`. T-202 owns cross-card reconciliation, controller generation tracking, desktop integration, verification and the ledger. Separate Cargo targets per checkout; full checks on the combined preview. Use the existing serial resident path when an experiment is unavailable.
