# Native instruments and unified rendering: decision record, 22 December 2026

**Continue the opt-in native instrument. Hold renderer replacement.** The historical offline jobs were faster on the candidate. The paired synthetic graph was slower in 22 of 24 measured pairs, and neither backend met the deadline gate. These are different workloads.

## Compatibility and provenance

Studio baseline `0baab77ecffe394c8d6ac7697ab7958d112ef2d9`. The [isolated spike](https://github.com/mojomast/rizzdaw/tree/da9eaa81001e8fb1228ed67e45c807d54d5040aa/experimental/manifold-spike) is `exp/manifold-level-3-5-spike` at X `da9eaa81001e8fb1228ed67e45c807d54d5040aa`, 12 files under `experimental/manifold-spike/`. It uses U `306875991be96255cd02378c7827227794b719aa`, with the independent lab at L `1347cc9b7c86e917e1564e3c459711b39260dc03`. See the [first review](review-30687599.md) for the original matrix and earlier controls.

| Boundary | Evidence | Decision |
|---|---|---|
| Current Studio `.rizz`, media, transport, track FX, returns, master and post-fader stems | Existing engine remains authoritative. Native source renders dry PCM; editable notes, patch and lanes are in a separate track extension. | Prototype only; retain old reader compatibility, require reprint after timing changes. |
| Plucked String | [Native adapter](https://github.com/mojomast/rizzdaw/commit/2a8735fc47781bd2245df49f4142f81cba13a21d) uses upstream `cc42fb663b94811eea403b369a63cc8c53659d03`. [RE library](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7939666869) at `dfea3d41`: 11 native + 11 monitor tests passed. | Live dry audition, separate printed playback. Pressure/wheel unsupported. Physical monitoring and long-run callback qualification open. |
| Forge | Earlier X `8816c30b` music differential matched 389/389 PCM/state/latency; [deadline receipt](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7939088359) recorded 4/5/8 misses over 49,530 callbacks each. | Occurrence identity does not imply per-note expression; refuse unsupported expression. Preserve original patch and plugin identities. |
| Transaction and programmable-device substrate | [Independent U/L qualification](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7939280350): 11 transaction, 6 compile-fail, 4 resource, 6 ring, 9 receipt, 4 retirement, 8 upstream programmable, 4 downstream replay checks passed. Both same-build resumes and both foreign-feature refusals passed. | Evidence bounded to U. External path consumer VM identity, long-term scheduling bounds and trust policy remain separate checks. No automatic execution on project open. |
| Typed MIDI and custom nodes | `Send` node / `Send + Sync` factory; review transitive `Sync` assumptions. New `NoteOnId`, `NoteOffId`, `Panic` require negotiated support at every hop. | Refuse a lossy legacy conversion where identity or hard silence is required. New capability declarations at `51dc35a9` still need independent testing. |
| Unified renderer | X [8 library, 2 live and 6 probe tests plus transaction vectors and historical masters](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7939127961). | Static/live seeded producer coverage in progress. No production migration or change to `ParamBlock`. |

## Performance relative to the current renderer

[Same-host symmetric offline measurements](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7939127961), render-only milliseconds, four rounds per backend per run. Zero peak and RMS residual, both masters matched their accepted hashes in both runs.

| Project | Run 1 current → X | Run 2 current → X | X/current |
|---|---:|---:|---:|
| Afterglow | 86.66 → 70.80 | 88.73 → 71.24 | 0.817 / 0.803 |
| Night Market | 183.04 → 158.20 | 182.87 → 152.26 | 0.864 / 0.833 |

[Paired synthetic benchmark](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7939211281) and [both retained repetitions](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7939441677). 48 kHz, three FX per track, 64-frame compensation and master limiter. Median of eight reported wall-time ratios per case; overruns are sums across four pairs per repetition. These are callback-sized render measurements, not a physical device latency test.

| Tracks / frames | Median X/current (range) | Run 1 overruns current / X | Run 2 current / X |
|---|---:|---:|---:|
| 16 / 256 | 1.121 (1.041–1.242) | 23 / 15 | 4 / 21 |
| 16 / 128 | 1.136 (1.043–1.707) | 15 / 145 | 36 / 1 |
| 32 / 256 | 1.117 (0.976–1.161) | 35 / 7 | 17 / 45 |

PCM matched in all pairs. The 16/128 candidate's worst reported p99 was 2,826 µs in run 1 against 2,666.7 µs available. Reversal in overrun counts between runs warrants per-callback CPU and scheduling evidence. Process totals cannot establish the cause of an individual miss.

## Upstream Manifold inventory

[ShamanicArts/manifold PR 5](https://github.com/ShamanicArts/manifold/pull/5), `exp/level-3-5-daw-substrate`. Exact delta `493504405723aa168f949979ba3f210b58e6a8bd..51dc35a9476e1a6d339a83133f794767ab24f311`, tree `f660d4478385aaa5c7c5a0e8e99fea7ed168929e`. Nine commits, 44 files, +10,184/−291. The last three commits follow U; **none is part of the X timing result**.

* `8425146`, `7ced6ea`, `119d166`, `86e9c1b`, `a6536df`, `3068759`: node contracts, routing, compensation, parameter transactions, ownership and receipt hardening, budgets, catalog, replay and build identity.
* `7521994`: command-owned delivery reservation release and pruning, bounded audit and explicit host identity for session exchange. External checkout detection still needs an independent path-consumer test.
* `cc42fb6`: Plucked String reset randomness, edge/quiet state transfer, 8,192-sample delay and frequency-domain query.
* `51dc35a`: signed occurrence and panic negotiation, main voice bank panic handling, zero extension of short kernel inputs and custom-node migration notes.

Exact output of `git diff --numstat 49350440 51dc35a9` (insertions, deletions, path):

```text
32 11 crates/manifold-auv3/src/lib.rs
63 14 crates/manifold-clap/src/graph.rs
6 3 crates/manifold-clap/src/graph_tests.rs
13 1 crates/manifold-core/examples/render_midi_note_filter_events.rs
13 1 crates/manifold-core/examples/render_midi_transpose.rs
958 0 crates/manifold-core/src/custom_node_tests.rs
854 0 crates/manifold-core/src/descriptor_catalog.rs
68 10 crates/manifold-core/src/graph/compile.rs
140 35 crates/manifold-core/src/graph/control.rs
56 20 crates/manifold-core/src/graph/execute.rs
295 46 crates/manifold-core/src/graph/mod.rs
1 0 crates/manifold-core/src/lib.rs
2 1 crates/manifold-core/src/midi_arpeggiator.rs
278 65 crates/manifold-core/src/midi_note_router.rs
4 0 crates/manifold-core/src/short_delay.rs
3 2 crates/manifold-core/src/voice.rs
2 2 crates/manifold-core/src/voice_allocator.rs
32 0 crates/manifold-native/src/lib.rs
1921 0 crates/manifold-native/src/parameter_transactions.rs
1 0 crates/manifold-native/src/project/mod.rs
40 0 crates/manifold-native/src/project/prepare.rs
1032 0 crates/manifold-native/src/resource_budget.rs
68 4 crates/manifold-node/src/custom_node.rs
77 0 crates/manifold-node/src/events.rs
6 2 crates/manifold-node/src/lib.rs
30 0 crates/manifold-node/src/node_abi.rs
20 0 crates/manifold-pack-main/src/lib.rs
9 14 crates/manifold-pack-main/src/voice_bank/mod.rs
2 4 crates/manifold-pack-sampler/src/sample_instrument.rs
284 6 crates/manifold-pack-synth/src/plucked_string.rs
40 1 crates/manifold-plugin-host/src/lib.rs
4 1 crates/manifold-plugin-host/src/lifecycle.rs
3 0 crates/manifold-project-js/Cargo.toml
276 0 crates/manifold-project-js/build.rs
196 0 crates/manifold-project-js/examples/session_exchange_probe.rs
1000 0 crates/manifold-project-js/src/command_scope.rs
604 0 crates/manifold-project-js/src/deterministic_replay.rs
10 0 crates/manifold-project-js/src/engine.rs
251 25 crates/manifold-project-js/src/lib.rs
112 11 crates/manifold-project-js/src/psychoscript_adapter.rs
1338 0 crates/manifold-project-js/tests/g7_programmable_devices.rs
9 11 crates/manifold-vst3/src/graph_processor.rs
14 1 crates/manifold-web/src/lib.rs
17 0 docs/custom-nodes.md
```
