# WSP2 predecessor 0c8c38715 — historical evidence only

Superseded by [5f112d239](wsp2-qualification-5f112d239.md). Earlier statuses below are frozen at their original review; see the successor matrix for subsequent independent receipts and the limited Windows first-play exception.

The [integration ledger](wsp2-integration.md) points to this exact engineering source. This page supersedes earlier candidate designations; a subsequent documentation commit does not change the build input.

| Item | Value |
|---|---|
| Product | `0c8c38715fc7984f355f88d05300876d849eb2f5` tree `051e17e3324b211fb1784b582800f065c97dfd37` |
| Failing test parent | `f5dd0413e9d692c548a0434dde248ca31447c281` tree `59295589f28224dd0435770be3cd691aa15b56b0` |
| Parent of test revision | `420f6e7f651ed88a124f0dde72cd4bf839e4cce8` tree `7e1212e7bcda9ca7e7b8cdcfbc3816cc269cd924` (RE2 driver only) |
| Previous product | `a43060880c24c75d9f69aca8321c229da6f7372d` tree `9648426af0cc4cb7a8790c068de42628545a7309`. Same production code through the failing test revision. |
| Assignment | [RE1/RE2](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7961857679), [RE1 exact discovery](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7962008362), [Windows readiness](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7961857707) |

## Acceptance matrix · 22 December 2026

All current rows use the full product SHA, tree and parent above. A dash means no executable identified. Evidence from other revisions is historical. [RE1 closeout](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7963738533) · [RE2 status request](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7963801786) · [Windows progress](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7963720113) · [owner session](wsp2-owner-session.md). WW17–28 and local first-play preparation are authorized on the existing laptop. Formal private musician handoff remains on HOLD.

| Milestone / required behavior | Owner · executable | Result and evidence | Remaining condition / scope blocked |
|---|---|---|---|
| A. Published source accounting | Astra · — | PASS: [inventories](wsp2-deliveries.md), audit amendments below; 452 remote heads refreshed | WS-MODEL successors, AWK01/Channel Rack and WT274 stay reserved. Windows historical dispositions recorded below. |
| B. Locked Linux production builds | RE1 · S/D/C below | PASS: [R1](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7962882111), provenance confirmed in closeout | Linux scope. |
| B. Program continuity and key graph | RE1 · R; Astra · Engine below | PASS: [corrected target](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7962965303) 9/9, named local confirmation below | Original R2 void. Fixture coverage only. |
| B. Mounted retry, Notes, Welcome, save, recovery, record, import | RE1 · T | PASS: [R3](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7962888343) | Full executable workflow and physical recording separate. |
| B. Persistence and routing fault paths | Astra · local tests below | PASS: persistence 88; engine controls below | Preserve ignored frozen CLI exception. |
| B. Wider Forge editor/control | RE1 · T; Astra · Studio test below | FAIL: two reproduced cases, 64 passes, one ignored. Ensemble stale test and unavailable default ALSA output adjudicated below | Test-only successor results remain separate. No production change indicated. |
| B. Forge audition with verified virtual output | RE1 · T | PASS: exact 1/1 on null PCM | Physical output remains a native gate. |
| B. CLI 396 notes, Mixer, monitoring, instruments, Grains, collected media and export | RE1 · T/L/C, integration targets by name | PASS: [closeout counts](#independent-linux-receipts) including the explicit ignored 396 case | No physical device or latency credit. |
| B. Tidemarks paired deliveries | RE1 · C/D | PASS: [R4](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7962891427), five audible-source files by signal test, no overs; hashes below | Playback judgment separate. |
| B. Genuine generated-song edit/undo/redo, cold reopen and changed delivery | RE1 · S | PASS: [sibling edit](#independent-linux-receipts), original untouched, velocity restored by undo, changed render after redo | Selection clears on history operations. No separate PCM null test of the undone state reported. |
| B. Strict recovery and live reopened delivery | RE2 · — | HISTORICAL EVIDENCE ONLY: `d7e072ad9` below, two premature exits. Current driver controls passed locally | Execution unconfirmed. Require new PID/window, live `opened` and `exported`, original and delivery inventory across quit. Private gate. |
| B. Northbound paired profiles | RE2 · — | HISTORICAL EVIDENCE ONLY: matched `d7e072ad9` pair | Repeat debug/release at 127 and 512 with identical local inputs. |
| B. Callback deadlines, retirement, memory and shutdown | RE2 · — | NOT RUN in current receipts; [workload](rw26-callback.md) | Repeat 64/128/256/512; separate 256 scheduler series, allocations, peak RSS and shutdown. Private gate. |
| B/C. Grains device-clock behavior | RE2 + Windows Integrator · — | NOT RUN in current receipts | Measure pointer-down → audio vs displayed meter, hold, release, cancellation, retrigger and print/reopen/export. Private gate. |
| C. Windows locked release executable | Windows Integrator · — | BLOCKED pending successful build: [j2 retry](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7963720113) under commit pressure | Verified non-test path, hash, bytes and launch. Preserve cache. |
| C. Physical output, recording and native persistence | Windows Integrator + Kyle · — | NOT RUN: trusted default output and built-in microphone authorized | Hear playback, brief take, playback and cold restore. Edit MIDI, print, mix, transport, collect/relocate, recover and export. |
| C. Accessibility, displays and lifecycle | Windows Integrator · — | NOT RUN: new accessibility build required | Keyboard and UIA on main/float before and after entry; focus, move across 125%/175%, restore and recover. |
| C. Installed VST3 processing | Windows Integrator · — | NOT RUN: existing modules approved | [Probes](#installed-effect-boundary), live verified width, state, automation, latency and export. |
| C. Physical MIDI input and installed CLAP | Windows Integrator · — | DEFERRED WITH REASON: neither available | No hold on MIDI editing or native first play. No hardware or installed CLAP interoperability credit. |
| D. Local owner first play | Windows Integrator + Kyle · — | BLOCKED pending verified launch and audible editable project | [Local card](wsp2-owner-session.md), working copy, intact reference, playback, edit and save/cold reopen. Prepare independently of historical attribution. |
| E. Monitored listening and musical acceptance | Kyle; Baba only after explicit release of hold · — | NOT RUN | Record perceived timing, dynamics, usability and musical judgment separately. No new score. |
| F. Repository and later distribution gates | Windows Integrator + Astra + Kyle · — | BLOCKED: full PowerShell check, native checks, notices and private extraction readiness outstanding | Preserve formatting finding below. No distribution approval. |

### Windows admission and retained scope

MAN-WINDOWS harness `task/man-windows-checks` at `89ca6019f4d910cdbaaa2074f81c12df210df2c1`. [WW17 inventory](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7963720113) confirms exact detached HEAD/tree/parent and clean tracked files in the build cwd, Rust 1.100.1 MSVC, Windows 11, two mixed-DPI displays and cold dependency cache. [Current UIA check](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7963434317) requires descendants, roles, focus and actions before/after entry. Passive observation during operator input.

The locked both-feature Studio/delivery build failed at j12 and again at j4 after 313 dependency artifacts. Reported commit headroom about 5.7 GB for j2. Pressure is a working diagnosis, not established by the exit code alone. [Coordination](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7963801867): preserve admitted work and cache, serial j1 fallback if needed, first executable receipt or exact blocker. No owner-process or system changes. The operator confirms the retained WW07 hash today; that does not resolve the conflicting contemporaneous WW11 file header in the [platform inventory](wsp2-deliveries-platform.tsv). This historical discrepancy does not gate the new build.

**HISTORICAL EVIDENCE ONLY**: retained source `debfe99ba9591aed14dbd84bd218b80e4f99baa6`, WW07 SHA-256 `ab6e301430ad6522e99ffa5630107d000c49426476494fc055bf4021dfdc9c66`. [Operator breakdown](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7963366113): WW29 done via WW08 (zero descendants, not an accessibility pass); 30/32/34/37/38/39/41/45/46/47/49/52 partial; 31/33/35/36/40/42/43/44/48/50/51 open. WW34 panic credit is provisional because WW11's historical executable differs from WW07. These dispositions do not authorize a new queue.

### Independent Linux receipts

[RE1 closeout](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7963738533) accepted. RE1 confirms pre/post clean guards, exact HEAD/tree/parent, `--release --locked` binaries with both intended features for S/D and root default features for R. Astra matched the source triple against Git and the three genuine hashes against R1. The excerpts do not include raw Cargo profile JSON. These identities are Linux-only. [RE1 standing by](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7963810687); no reruns assigned.

| ID | Target | Bytes | SHA-256 |
|---|---|---:|---|
| S | release Studio | 97959320 | `56cc9197ba79f41b1f6003159dae4d139afa264e5ba8225f245fd02043bc4e59` |
| D | release rune_delivery | 14924128 | `aba08ce45d0ad6070ded66e8e1d8a3c84d79714511085071e4273260c9df7e4d` |
| C | release CLI | 74624160 | `75ec1241d806e690644166bdc7fdd03938742eae6e79714ae8e52cb6865ee9e4` |
| T | Studio test | — | `b980094c5cc580087405283326e9f23355b2761b1dc868376bbf1f0a05a831dc` |
| L | Rune library test | — | `0f435a71de5e30a3c1b3b2ba8768987249abf2539e7dd359554aa32bd94532fb` |
| R | release integration test `vst3_key_routes` | — | `12f07e99d6b92334048d4d7602692b154dde9e857b872b002d59c4136a5567e6` |

**[R2](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7962885335) invalid:** `cargo test --release --locked vst3_key_routes` filtered by function name. Exit 0, zero credit. RE1 corrected to `cargo test --release --locked -p rizz-engine --test vst3_key_routes -- --test-threads=1`, 9 passed. Astra reran the previously recorded Engine binary below with `--test-threads=1`, checking SHA-256, HEAD/tree/parent and tracked cleanliness before/after. Exit 0, nine passed, no failures, ignores or filtered cases. Named local results:

```text
clap_keys_bind_class_and_instance_and_survive_offline_retirement ok
compensated_program_survives_detector_replacement ok
feedback_crosses_output_second_send_duck_builtin_and_hosted_keys ok
key_permission_does_not_extend_to_arbitrary_hosted_inserts ok
missing_source_disables_the_edge_but_only_disconnect_erases_the_saved_key ok
replacing_one_key_keeps_parallel_sibling_dependencies ok
restart_removes_only_the_retiring_key_and_preserves_the_saved_document ok
unavailable_vst3_keeps_the_aligned_key_but_passes_only_main_audio ok
unknown_class_still_participates_in_self_and_transitive_cycle_checks ok
```

**R3**: T discovered 22 playable cases; 22 passed plus the inline and overflow pinned-expression returns (one each). Exact retry passed again within those 22. Other successful filters: `welcome` 34, `save` 33, `recovery` 28, `record::` 7, `import` 12. These filters can overlap. The marker belongs to the engine target above.

**R4**: render, both native deliveries and `--reports` comparison exited 0. Master CLI/native and all six native/repeat pairs (Master, Drift, Plumb, Shingle, Skiff, Flint) reported peak and RMS residuals 0, no first differing frame. `passed=True`, `repeat_checked=True`. [Comparator](../../examples/agent-tidemarks/compare_delivery.py) requires verified encoder reports, same project digest, distinct directories/files, 215040 ticks, 6,720,000 stereo frames at 48 kHz and signal in every output. Matching samples alone cannot establish unclipped input, exact container hashes or listening quality.

**Additional same-pin results:** T with C, `--ignored --exact notes::midi_parity::actual_cli_apply_396_notes_round_trip`: 1/1. RE1 reports Mixer 21, monitoring 15, instrument 34, grain 35, lib export 47, bin export 1, send 25 and automation 39 passed. `collected_instruments` 1/1 and `instrument_signal` 3/3 are integration targets (individual hashes not in excerpt). Bare `collected` in the Studio binary matched zero and gets no credit. Do not sum overlapping filters.

**Forge adjudication:** `forge::editor::` 61 passed, two failed, one ignored; `forge::controls::` 3/3. This agrees with the wider local union below. On T the exact audition passed 1/1 with verified ALSA null PCM and failed without a usable default card. Ensemble reproduced the stale Unload assertion at `editor.rs:2448`. Only the separate test revision `7ee50b175` updates the retained root correctly. No physical-audio conclusion or blanket green editor result.

**R4 retained facts:** project BLAKE3 `5eb76542929a26efea40249c764134d0db33e0f7aa089d921875fe227b6b2d77`, master BLAKE3 `333e39e40ee57740b2270f74f4203ca021293c2b8eebcb45cb5b393e1de3701c`. Stereo float32; first/last nonzero frames 0/6,719,999 on both channels. Pre-clamp peak 0.4816676676273346, zero above full scale on both channels, five post-fader sources, no silent stems.

**Genuine Studio sibling edit:** unchanged original SHA-256 prefix `cc94ee51`. Drift Channels C♯4 (61), local tick 0, duration 3,792 ticks. Selected-note +10 took velocity 66 → 76; undo 66, redo 76, with reselection. Save, graceful quit (0) and cold reopen under a fresh profile retained 76, confirmed by container inspection. Master meter −13.2 dB during playback on null ALSA. Two 6,720,000-frame stereo float32 renders (reported prefixes `83de48ac` → `08427e83`) first differed at frame 480,001; maximum absolute difference 0.006938830 at 10.36 s. Both peaks −6.345 dBFS, RMS −23.807/−23.806 dBFS. This ordinary cold reopen does not cover RE2's interrupted recovery path.

**Independent score check:** Astra evaluated [the pinned score](../../examples/agent-tidemarks/score.py) with Python `-B` under clean pre/post guards. `pattern('Drift', 'Channels')` has exactly one event at tick 0: key 61, duration 3,792, velocity 66. `sections()` places Channels at bar 5, frame 480,000; `BARS * FRAMES` is 6,720,000. The reported first change is one frame after the expected onset. No private WAVs were moved to perform this check.

### Installed-effect boundary

Use only named, owner-approved modules. Record OS, architecture, module version/hash, exact class or descriptor ID, reported latency, confirmed live auxiliary width (1 or 2), gain ParamID and safe A/B plus a distinct persistent control. No broad discovery. On the matched Rune library test binary use `--ignored --exact` with `controller::plugins::tests::interop::` followed by each suffix. Require one test executed per invocation:

- [VST3](installed-vst3.md): `installed_vst3_two_instances_restore_independently` then `installed::installed_vst3_aux_input_journey` with the same eligible module. Check independent restore, source/tap changes, bypass, undo/redo, automation and offline WAV response.
- [CLAP](installed-clap.md): `installed::clap::installed_clap_aux_input_journey`, `RIZZ_TEST_CLAP_ALLOW=trusted-installed-effect`, `RIZZ_CLAP_KEY=1`. Both keyed probes require `RIZZ_MAIN_ONLY` absent. CLAP's stepped callback comparison is virtual.

For each format measure latency alignment against an impulse reference on both paths, individual stereo channels where present, live/offline response, editor lifecycle and offline missing-effect recovery on a copy. Never move an installed module to induce absence. Report unsupported widths explicitly. Use supported master export; project stems currently reject external inserts. No transfer of synthetic detector credit.

### CLAP port invalidation challenge · defensive case

`12a91d571` review amendment: reproduced the one-chunk exposure under an **invalid active LIST rescan**. [CLAP audio ports contract](https://github.com/free-audio/clap/blob/e0657772aac32bb40ab383d9bc2e342ee77aab6a/include/clap/ext/audio-ports.h) marks LIST `[!active]`. A normal restart request sets a different flag. Defer defensive hardening; no conforming-plugin failure established and no adoption of historical partial-key semantics.

Astra, Rust 1.100.1, guarded direct `rustc --edition=2024 -Cdebuginfo=0` isolation with cached dependencies, compiling the pin's unmodified `crates/rizz-plugin-clap/src/lib.rs` as rlib (`101414c0e2f617ca23b920e8f24caea2fea65305db8917ed0c7e80d0b4e34799`). Synthetic gain fixture derived from `test-support/rizz-test-plugin` (`2b8117acb0a3a60c51a8781f055f1f2f48ca2cd90c034442f9af06a5809056f4`), driver `190b1104dbc64e34a3cd9dc7b5811e83eac87645abd1414706c91f3da20b929b`. Private probe retained locally. Diagnostic synchronization is confined to the fixture; no RT timing credit.

Reproduce at 48 kHz / 64 frames with gain ID 1 queued at 0.5, verify save reports pending, feed 0.5. In separate processes pause the fixture once inside start or immediately before successful process return. Request a main-thread callback and wait for it to send NAMES or LIST through the host extension, then resume. Measure output, counter, errors and save before rendering again; drop processor, deactivate, reactivate, repeat. Both phases repeated twice:

- NAMES: PASS, exit 0, no restart, 0.25 throughout, one initial process, zero errors and successful save.
- LIST: FAIL against the stricter fail-closed expectation, exit 101. Restart observed, first chunk still 0.25, one process, zero initial errors and save succeeded. Following chunk silent with one error; reactivation restored 0.25. `processor.rs::process_chunk` checks before start only. This supersedes the earlier non-reproduction below.

## Audit amendments

**First-pass denominator correction.** The private `wsp2-a-git.tsv` contains 3,079 records: 269 ref, 292 worktree and 2,518 commit rows. For the 184 local `task/astra093-*` tips recorded there, `git rev-list` excluding `0baab77ec` returns **719** Astra commits. The previously reported 714 accounted for 508 ancestors, two historical trees, 190 patches, twelve adaptations and two exceptions at `5fafdbfdd`. The inventory actually has 19 `review` rows, of which those last two groups account for only 14. The five additional rows have these patch witnesses by `f9ca439d7` in [local audit](wsp2-local-audit.tsv), columns `commit` and `target_match`:

| Earlier source | Integrated witness | Delivery |
|---|---|---|
| `8a4a2c58e` | `d2e67798a` | Notes selection transforms |
| `a87a9dbcf` | `267b9a7c7` | Relink/Collect messaging |
| `207c14946` | `3db322330` | Forge focus diagnostics |
| `6e264e7a2` | `117eba35e` | Tidemarks comparator |
| `0f05950c0` | `4bef7aa2a` | Strings/Grains entry sheet |

The later 758-commit snapshot includes a wider time range. Do not add these counts. At the `0c8c38715` ref refresh, only the integration tip differed from the [452-row remote snapshot](wsp2-remote-audit.tsv); 276 reachable including the tip, 176 divergent, 15 remote Astra names. The 14 large comparisons include 12 overlapping standalone Forge relatives (463 distinct outside commits), PR9 (844 files) and the visual model (410 files). No file-count truncation. The two corrections below supersede the historical code 7 WI-RETRYFOCUS-104 and the relevant portion of code 8 R7 only (both now 2, independent verification pending).

**Other retention decisions.** Keep R7 selection export, Beatcut, experimental scheduling and tail drain isolated (5). Its fan/reorder stress fixtures rely on the research runtime; current testing uses production plan swaps. Keep standalone lifetime trials and preset corpus on their source lines (5). `12a91d571` post-start and post-process CLAP invalidation checks remain a review item (8): a concurrent invalidation was not reproduced. Do not adopt the historical short-key-prefix policy. `abde5b871` optimizer controls remain historical (5): isolated `rustc --edition 2024 --test -O` runs against both current allocator implementations and their unmodified positive-control test functions at `420f6e7f6` passed 1/1 each. These runs do not qualify the full release workspace.

**UIW consumer corrections** to [the historical UI delta](wsp2-ui-delta.tsv). The second source check against `a43060880` confirmed 40 identical, seven different and two absent; these files are unchanged at `0c8c38715`. Paths relative to `experimental/rune/src/studio`:

- `welcome.rs:758–771,3154–3163` now exposes BPM and the empty audio-track list; `record.rs:114–133,294–306,597` shares concrete input blockers across hints and Start. These supersede the older UIW375/376 omissions. `workspace_ui/preset_switcher.rs:590` and `progress_list.rs:176,261` consume label fitting. `mix/detail/strip.rs:38–53` and `mix/detail/narrow.rs:67` consume cue levels. `mix/point.rs:9,63–65` and `workspace_ui/automation_precision.rs:19` use point-value kinds.
- `workspace_ui/strip.rs:229–265,309` and `workspace/tabs.rs:25–99,155,249–265` cover measured neighbors, overflow, selected-tab focus and Escape. `notes/group_journey.rs:283–364` returns inline and via 720×840 overflow with the same draft. It asserts tab focus and clicks the entry for submit. Automatic entry focus and 150% native presentation remain unproven. `notes.rs:1771–1850,2317–2325,2556–2561,3258` implements the toolbar, grid and passive ruler. `notes/tools.rs:321–328` handles modal return. The preview `navstop.rs:147–181,218–242` makes root and members focusable concurrently.
- `workspace.rs:330–344`, `welcome/review.rs:500` and `record/header.rs:85,199,256` consume host adaptations. No active binding identified for the generic value widget or identical `multiband`, `drop_overlay`, `transfer`, `mod_routes`, `surface_picker` and `arp_lane` modules. Source preservation alone gives no interaction credit.

## Two independently reproduced failures

1. **Program dropout**. On the parent, the allocation-guarded `vst3_key_routes::compensated_program_survives_detector_replacement` test failed at line 144, exit 101, 0 passed / 1 failed. At the pre/post switch the expected 0.25 marker became 0. The marker had left the clip and was waiting in the insert delay. `crates/rizz-engine/src/render.rs::carry_devices` now carries that delay for an audible predecessor with the same owner, arrival and delay length. It transfers detector delay only for the same key source, tap and delay. The test compares the entire output against an uninterrupted render for tap, source and bypassed source changes. It uses a fixture compressor, not an installed VST3. Source: `task/rune-r7-research` `25c70df28e69fc0470838e59e43fc184bffc0f0f` and `2719b8feff386542de509a4f031294254c36bba9`. The reference renderer and current hosted processing remain in use.
2. **Lost playable focus**. On the parent, `forge::playable_journey::playable_retry_keeps_focus_and_never_leaks_to_transport` failed at line 1062, exit 101, 0 passed / 1 failed. Focus was `None` after submitting a time unit for cutoff. The test stopped before the subsequent transport assertion. `experimental/rune/src/studio/forge/playable.rs:291–345` now shares the deep editor's descriptor check (`controls.rs:62`), preserves the original edit on rejection, explicitly restores focus and retires a matching draft on blur. The test checks correction without re-clicking, a separate space keystroke with transport stopped, Enter and blur. Source: `task/forge-studio-playable` `7c09d69e48c9fdd38c3c808ef2c03891facb7ade` (WI-RETRYFOCUS-104).

## Linux tests on the corrective pin

Run each stage from its verified checkout root. Check HEAD, tree, parent and tracked cleanliness before and after. These local test binaries are different from non-test release executables. Rust 1.100.1, incremental off, test debug info disabled. Local runs used `--offline --locked -j1 -q` and one test thread. The affected runs below returned 0.

```sh
cargo test --offline --locked -j1 -q -p rizz-engine --test vst3_key_routes -- --test-threads=1
cargo test --offline --locked -j1 -q --manifest-path experimental/rune/Cargo.toml \
  --features workspace-experimental,manifold-experimental --bin studio -- \
  forge::playable_journey:: pinned_expression_until_explicit_submit --test-threads=1
```

| Target | Result | Test executable SHA-256 |
|---|---|---|
| Engine | 9/9 including compensated handover, parallel sibling and mixed feedback | `72854c2b6970e6ee69a0b774cfa30e6569a4bdd8b0a4e71f0f668424d7a5d8b6` |
| Studio | 24/24 of 955 discovered: 22 playable + 2 Notes returns | `4d6a579c180e517deb13f55ba9de87b461a59ebe02c417d30a810b41115cf8fa` |

### Supplementary handover, routing and detector checks

At `0c8c38715`, same clean pre/post guards including the nested fixture cwd. Both Cargo invocations returned 0; 44 additional engine tests passed. `vst3_key_audio` launches an isolated child: the parent and child report the same test, counted once. Also ran the five Linux journey driver controls on this pin (5/5, exit 0).

```sh
cargo test --locked --offline -j1 -p rizz-engine --test routing_keys --test routing_v2 --test routing_compat --message-format=json -- --test-threads=1
CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked --offline -j1 -p rizz-engine --test rt_safety --test key_meter --test vst3_key_audio --message-format=json -- --test-threads=1 --nocapture
python3 -B docs/rune/rw25-journey/test_re2.py -v
```

| Target | Passed | Test executable SHA-256 |
|---|---:|---|
| `routing_compat` | 7 (+1 ignored: external frozen v1 CLI comparison) | `008035cab180095fa5733059d0d1448495a5a3183d266c80b3bfab788186f392` |
| `routing_keys` | 6 | `d66e1a363e0dc076a50161352bc8afac4608bb98bdacd34f49687434d790769f` |
| `routing_v2` | 10 | `c7c55098286c7562df6a98aeaf52e6169fa5761362c900578840d76a6c5ace99` |
| `key_meter` | 1 | `2179e4e906afe132d9e840c3ca8558cf55ed0a0ffb1349b3765ebe362329e992` |
| `rt_safety` | 19 | `99516933eff70c405ed6d13075ff08312d4d369a8ec9e1c806bf8afac1e993de` |
| `vst3_key_audio` | 1 | `6bafd25a57fcdf3110a31a61638f8f6442f61ebf793c03e6f39ede3392d6cfc0` |

The RT suite includes newest-plan retirement, full retire queue, allocation-guarded swaps and state continuity through both compile paths. The native detector fixture exercises scanning, mono/stereo keys, PDC on either side, pre/post taps, bypass, automation, live transport fade, offline samples, state capture and keyed reactivation. Installed-effect activation, physical playback, timing under contention and monitored listening remain open.

**Persistence fault injection (R-FILE-02):** `cargo test --locked --offline -j1 -p rizz-persist --features fault-injection --message-format=json -- --test-threads=1` on `0c8c38715`, clean guards, exit 0. **88 passed, 0 failed, 0 ignored** across library, integration targets and doctest. Atomic save 10/10 included all five `faults::` cases: retention after sync, corrupted container and JSON rejection, every named step and no publication on a failed first save. This feature was enabled only for the debug test invocation.

### Wider Studio runs and follow-up

**Expanded run on the same Studio test binary**: `--test-threads=1 forge::controls:: forge::editor::` returned 101, **64 passed, 2 failed, 1 ignored** (fixture regeneration). Both failures repeated with exact filters. These results are separate from the 24 above.

- `forge::editor::tests::ensemble_browses_compares_and_unloads_only_untouched_drafts`: the test directly edited state outside a handler, leaving the old Unload control mounted. Test-only successor `7ee50b1754bdc2520c1d93b5df4da007c5ae3e4d`, tree `998e8b19bdebc428d0da144070571757c62f6a71`, uses `rt.update`, asserts successful edit and revision change, and preserves the unload, disabled browse/load, publication, exact patch and undo checks. Guarded both-feature exact rerun 1/1, exit 0. The production pin remains `0c8c38715`.
- `forge::editor::tests::audition_renders_settled_edits_against_the_clip_score`: the independent output stream returned device unavailable at `editor.rs:6497` on this headless Linux host. No `/dev/snd`; the default CPAL device handle alone did not establish usability. Preserve the playback assertion and [repeat with verified output](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7962272562). No playback pass claimed.

**Virtual control on test-only `7ee50b175`**: Studio test SHA-256 `76794306fcd015589830abd4aa32fcfebb5bad8f5fbecf8055cfee6b9a81bf87`. With `ALSA_CONFIG_PATH` pointing to a process-local config containing `pcm.!default { type null hint.description "WSP2 virtual discard only" }`, the exact audition case returned 0 (1/1). The full `--test-threads=1 forge::controls:: forge::editor::` union then returned 0, **66 passed, 0 failed, 1 ignored** (`forge_fixture` regeneration), 888 filtered out. Clean pin and executable hash guards. This exercises a discard device; retain the unavailable-default result and physical-output gate.

**Post-pin hygiene**: `rustfmt --edition 2024 --check --config skip_children=true` reported indentation in `render.rs` on the pin and line wrapping in the revised Ensemble test on `efdaf9f93`. `b88d36a26b204c5176be6dbfb4cf64056c371334` corrects only whitespace in Rust. The same check passed for `crates/rizz-engine/{src/render,tests/vst3_key_routes}.rs` and `experimental/rune/src/studio/forge/{controls,playable,playable_journey,editor}.rs`. The [RE2 run sheet](rw26-callback.md) now checks the parent, both features, executable discovery and failed build exits. `bash -n` and five mock JSON selection controls passed. No callback timing measured by these checks. No PowerShell executable or `cargo-deny` here; full `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` remains outstanding. No qualification transfer to the branch tip.

## Prior product `a43060880`: guarded delivery and actual Studio edit

`run.py "$OUT" --sparse --measure` with the CLI identified in the integration ledger: all seven saved stages reopened and validated. Tidemarks is 56 bars, 29 clips, 1,039 notes. Manifest SHA-256 `054e8600894b7c81393a92377f70c3f8307a4c5c211daaad32141bd93aea53c3`. All eight section measurements had zero clipped samples. Section sample peaks ranged from −16.66 to −6.35 dBFS. Section loudness ranged from −28.63 to −20.02 LUFS. This is numerical evidence only.

Two `rune_delivery` runs with `215040` and the [automated `--reports` invocation](../../examples/agent-tidemarks/delivery.md) exited 0. Each WAV was stereo float32, 6,720,000 frames at 48 kHz. Both reports verified encoder output, no silent stems, zero pre-clamp overs and peak 0.4816676676. CLI vs native master peak/RMS residual **0/0**, no differing frame. All six native file SHA-256s matched on repeat. CLI container SHA-256 `1168992fd36b7f4e20829ca7436a26b6e4c42e5cf6ca628630edbde5e60ee31a` also matches the retained `44654451` local debug WAV. Native master SHA-256 `ae9a89974cafb55945154882cc357b3b17ea57d3b521b953590b5ddbaeb0d47e`. Local debug `rune_delivery` SHA-256 `595f8d28030e527fd661ee8c6f952e453d3bba3592e9b66df9d10cfa73975b2c`.

Local non-test debug Studio SHA-256 `e873f7e4d309faa89cf83dfdd18e039104d3aa85a3c930b5231038f2ef1e8bdb`, private Xvfb 1920×1080, XTest pointer/keyboard, `RIZZ_AUDIO=0`. Initial four-second discovery was too early (first frame 6.788 s); the disposable first probe timed out and was terminated, exit −15. The subsequent driver waited for the mapped window. Two exploratory New velocity adjustments left the file unchanged. On a sibling copy, Note › then the **selected-note** +10 changed Drift Channels C♯4 at local tick 0 from velocity 66 to 76. Ctrl+Z cleared selection; Ctrl+Y restored the edited selection. Ctrl+S, quit and cold reopen all completed; the selected note displayed 76. Separate CLI inspections, no warnings, confirmed just that note's velocity changed, duration still 3,792 ticks, other tracks, tempo, media and master intact. Original project SHA-256 `2898a6f6a4ab12aaefab2856f684f514d59be9c711b61bc447e9acbab4023b57` remained unchanged; copy SHA-256 `3caaf89798ecf07fd5c889ff71a98de84a8077a332e92fda9b588ceb9e7520c1` before and after cold reopen. No physical output or human performance credit.

[RE1 a430 closeout](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7961940070): release SHA-256 Studio `e2c827691270a13345d2d691632c00dab3268435202ebd4c314f15621c5b4934`, delivery `e9d5ee9d4394290df5abf8e94b88ea6c718070c8611ea32a03f6bc4389bb4f6c`, CLI `466851c3621d05cb21b3f7e2465ca7416597e4b46c258ca7916e5f8ea39de4b6`. Integration targets 3/3 and 1/1, detector passed, key transitions 7, export 47 (+1 ignored), browser 7, relink 1, save 14, recovery 18 and grain 16 passed. Automated delivery exact comparison passed; malformed path control exit 2 confirmed. Preserve the original R5 exit 2 as a harness error. Root test compilation timeout 124 and the missing lib-filter 396 case give no execution credit. The 396 test is in `--bin studio`.

The saved copy was re-rendered with the same CLI, `render PROJECT WAV --rate 48000 --range 56`. Finite 6,720,000-frame stereo result, peak 0.4816676676, WAV SHA-256 `020ef08807a4a436e957aed41023ee23480d5f6839e1955a756f83a8b6ca43c9`. The first changed frame was 480,001, one frame after bar 5 starts. 2,063,557 samples differed across both channels. The test verified a changed render, not subjective improvement or a second native delivery of the edit.

[RE1 genuine release interaction](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7962199704) on `a43060880`: fresh Welcome → Empty → Add Forge → two C4 notes → save → cold reopen passed. On a copy, horizontal move to tick 1,920, undo, vertical move to C5 at 480, save/reopen and identical repeated 8 s stereo master export passed. This is a separate two-note song. The generated project edit above used the local debug executable.

## RE2 predecessor and strict reopen exception

[RE2 on `d7e072ad9`](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7961225689): Ctrl+Shift+Z and Ctrl+Y restored the native editor, Linux import survived reopen, wrong relink rejected, exact match recovered, grouped −3 dB edit and three PCM24 exports matched across reopen. Northbound Static paired debug/release comparisons at 127 and 512 yielded **zero changed samples out of 5,945,806** at each size, WAV SHA-256 `0235dcffa297151fdb61484796f31debf254bb49f5415fb835a93e7fe9a3c46b`. The older differing hash was not reproduced by this controlled pair. No first divergent sample exists in that pair.

Stepped fake device, 4,096 callbacks per phase: no misses, heap calls, status xruns or retained plans after shutdown at 128/256/512. At 256 scripted p50/p95/p99/max were 131,308/217,444/257,236/3,028,016 ns. This does not resolve the prior 256 spikes, lock wait, hardware or scheduling questions. Five Grains test-executable runs measured gate→live 72.740–74.962 ms, last read→stale 121.231–123.853 ms, last read→retirement 501.603–506.220 ms. Virtual Pulse controls came from RW21. Current-pin pointer-to-audio timing remains open.

Two strict reopen children exited 0 before export; manual reopen succeeded. A controlled early-exit child reproduced the old runner's misleading `Expected one delivery` diagnosis at `af484f6e5`. The Studio cause remains unproven. The [revised driver](rw25-journey/README.md) at `420f6e7f6` records PID and times and requires a release barrier, live confirmations and inventory checks. `python3 -B docs/rune/rw25-journey/test_re2.py -v` passed 5/5 on that driver revision. Studio must still pass the complete strict run independently. `Alt+E,D` is Duplicate; `Ctrl+K` → `drum rack` → Enter creates the track (`menus.rs:583`, `commands.rs:261`). The checked-in step 4 already named the palette.
