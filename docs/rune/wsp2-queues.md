# Studio rolling assignments — RW26

Coordinator: Astra. [Integrated source](wsp2-deliveries.md) · [qualification](wsp2-integration.md). The linked briefs define individual deliverables, consumers and acceptance. Numbers are assignments, not test counts. Do not reset an accepted range when refining its scope. Mark an exact prior execution credited rather than rerunning it for volume.

**Cadence:** on six remaining promote the next compatible 12 and stage another 12. At four, refill immediately. Four independent fallbacks per brief. Compatible work can proceed without a second coordinator ACK, subject to pin, ownership and device gates. Report base SHA, files, conflicts; close with parent/commit/tree, command and discovered counts, exit, hashes, observations, gaps and next owner. Retain the existing checkout until its stage releases. No results transfer between revisions.

| Owner and scope | Done / accepted | Assigned and active | Staged / dependencies |
|---|---|---|---|
| [Forge](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7958504281) · visual-model recipes | FW241–252 `f974e8364d5072cb5db54262ff89c72e98ffc512` | [ACK](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7958529916) FW253–264 production; [six remaining](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7958661190), [265–276 READY](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7958695704) flagship bank | FW277–288 reusable production workflow. Studio browser + CLI. Collaboration grid: 108 BPM, D minor, 4/4, Dm–Bb–F–C twice with A7 turnaround. |
| [Shared](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7958504386) · workspace_ui and preview | Through UIW348 `c094820ab0b0580382ff8cc00ff1b3cf9758a39c` | [ACK](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7958527749) UIW349–360 Notes toolbar. Stereo report work retained as fallback, not another numbered wave. | UIW361–372 Mixer/automation; UIW373–384 musician flow. B/H integrate Notes, C mixer, D preset, A recovery. Preview-only until wired and checked. |
| [Lucas](https://github.com/mojomast/rizzdaw/issues/14#issuecomment-7958504348) · Manifold upstream fixtures | Through P219 `dfb2e6fd587fcc7950dbb6997ad230f4a7bcc46f` | [ACK](https://github.com/mojomast/rizzdaw/issues/14#issuecomment-7958640992) P220–231 expressive strings; [confirmed grid](https://github.com/mojomast/rizzdaw/issues/14#issuecomment-7958664971) | P232–243 texture design; P244–255 ensemble exchange. E consumes compatible gestures, no pin upgrade. |
| [RE1](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7958504367) · primary compile and regression | RW25 B 12/12 stages reported including [R11/12 correction](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7958655861); Matrix red | RW25 B supplementary 12 acknowledged, remaining count pending | [RW26](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7958683070) 12 after checkout release. Capture first diagnostics, guarded full suites, packaging and manifest. |
| [RE2](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7958504361) · independent guarded VM | [Retirement](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7958176425), [P0 RW23](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7958656005) complete | [ACK](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7957803896) [12 corrective checks](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7957351986) at `d7e072ad9514101040bacb196f007ff41f71dd39` | 12 repeats, 64–512 callback coverage, workload stress, music replay; 64 awaits harness. No physical listening credit. |
| [Windows](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7958504456) · existing laptop | WW07–16 closed on older source | Availability and WW29–40 status unknown. WW41–52 retained work only. | WW17–28 gated on explicit current build GO. No new IDs pending reconciliation. |

### Internal handoffs

| Lane | Owner boundary | Status at first consolidation |
|---|---|---|
| A | Browser import, journey | `67b4be88d` integrated; new late chooser case pending |
| B | CLI quantize/phrases | `2d7b80330` integrated; 27 focused CLI tests green on RW26 |
| C | Mixer, automation precision | Group routes integrated; precision adapter pending |
| D | Forge patch browser | Reviewing bank and Studio management |
| E | Grain panel, Strings | Gesture integration on separate descendant |
| F | Callback harness | 64-frame and repeat diagnostics pending |
| G | CLAP crate | Opt-in probe integrated; keyed processing pending, Astra owns host admission |
| H | Shared Record header | `6f648dd6a` + `17bb2975d` integrated, native input not verified |
| I | Low Lantern recipes | `aaf81f93b` integrated after RW26; CLI replay separate |
| J | Independent read-only audit | Review source, tests, consumption and attribution; Astra assigns corrections |

Reserved: WS-MODEL and AWK01 remain with their original owners. No cloud Windows work. Private evidence stays off GitHub. Product and publication decisions remain with Kyle; musician acceptance with Baba.

### Subsequent receipts and promotions (supersede the opening snapshot)

- Forge [FW253–264 complete](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7958731234), [FW265–276 ACK](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7958752821), FW277–288 staged. [Phrase boundaries handed to Lucas](https://github.com/mojomast/rizzdaw/issues/14#issuecomment-7958778325).
- Shared [UIW349–360 and stereo fallback complete](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7958747894), [UIW361–372 active](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7958778329), UIW373–384 staged. B owns Notes toolbar, A stereo adapter; H owns portability. Host checks pending.
- Lucas [P220–225 complete](https://github.com/mojomast/rizzdaw/issues/14#issuecomment-7958742198), P226–231 in progress, P232–243 promoted at six remaining, P244–255 staged. Phrase map from Forge `0fa3bcd9c8dbb4219921ff2e3eb4535491d7a273` available.
