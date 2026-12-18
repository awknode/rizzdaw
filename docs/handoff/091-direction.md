# 18 December 2026 · owner direction and Linux integration review

**Publication HOLD.** This supersedes the pending owner choices in the
[morning order](091-morning.md). Keep the [R4 closeout](091-r4-closeout.md),
private delivery and isolated Windows acceptance closed. No formal combined
candidate declared. No release or merge authorization.

## Six queues

Check GitHub for claims, edited receipts and current pins before starting.
Report exact revision/tree, evidence, exclusions and receiver. Move to the
next eligible item when blocked. Orders are distinct from acknowledgements.

1. **Windows Integrator → QA / RE / Linux** [order](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7840786686).
   Before combined packaging: correct fresh-profile Ctrl+N over `dbef78e2`.
   With install as MRU, prove absent and existing home, obstructed path with
   visible failure, cancellation, no install writes, sibling take placement,
   ordinary Save As and eligible in-place Ctrl+S. Supply the successor commit,
   tree and physical evidence. Then remember successfully applied audio output
   and handle unavailable output together: restart, disconnect, default,
   no endpoint with visible recovery, reconnect and retry without losing intent.
   Test explicit null separately. Correct Help/F12 spacing at 125% with keyboard
   proof. Isolate accessibility-enabled measurement (UIA names/actions, focus,
   startup, size, lockfile and notices); release inclusion undecided. Fallback:
   MJ04, physical listening/MIDI, Rune editor native interaction and recall.
2. **Windows Verification → Integrator / Linux.** Keep one independent combined
   claim after source declaration, artifact availability and own hash. Reconcile
   remaining recovery, hardware and negative-control gaps with prior evidence.
   [Sequencer review](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7841216658)
   is a separate eligible native T5 delta. Next: X10 detached/embedded visuals,
   B4 original logs and real keyed hosting. Skip closed R4 and Forge scopes.
3. **Release Engineering → Windows / Linux** [order](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7840786704).
   Verify the reviewed home correction, actual final overlay effects and exact
   composition manifest, then raw archive, reproducibility, compliance and
   rollback. Sole private delivery owner. Parallel: accessibility dependency
   delta and Plugin factory-program compatibility. Return final verifier pins.
4. **Plugin → Interface / RE / QA.** [Acknowledged](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7840801945)
   Option A interim: remove `kCanAutomate` only from the factory program,
   subject to saved-lane compatibility review. Preserve IDs, continuous
   automation, manual selection, exchange and session recall. Verify real host
   behavior and repeat bounces. Option B: deterministic prepared switching;
   measure cold and warm time, per-instance memory, callback allocation and
   offline repeatability. Earlier 309 ms/+323 MiB full and 192 ms/+153 MiB
   warming are comparisons, not accepted budgets. Fallback: shared vectors,
   scaled host views, competing gestures and cancellation.
5. **Interface → Plugin / Rune** [order](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7840786712).
   Supply topology-aware vectors for depth, invalidation, rhythmic LFO,
   audition and macro feedback. Require patch and visual witnesses, exact
   cancel and stale Apply refusal. Follow with consumer replay and accessible
   labels, focus and typed entry. Keep native event evidence separate.
6. **Linux → Windows / QA / RE.** Review successor ancestry, footprint, resulting
   effects and native receipts. Serialize `plan.rs` and `render.rs`. Continue
   sequencer review below, X10/B4 and V6/V7/A8 compatibility. While heavy
   builds are blocked, review external V13 traces and eligible NL1 work.

## Release controls

Retain RC3 `ade89114`, packaging `5d9d135c`, usability `f92979da`, audio
`443e20fd`, location `dbef78e2` and zoom `cd13478d`. Require a reviewed
successor and explicit manifest revision mapping for every admitted delta.
The existing overlay supports only the isolated location replacement, not
any implicit device, Help or accessibility additions. Producer Windows,
delivery owner RE, receiver Windows Verification. Require exact final tree,
profile, platform, ZIP name, bytes, SHA-256 and independent verification.

Linux [replay](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7841187550)
of `ed516df0d78b8339738a03ff10c4ca874867c55b` tree
`3cea1f9aad25ad37763bdbc2e9bdff992cc4469e` passed direct New-only creation
and rejected eight negatives including the compound `.exists()` predicate
and a parent-directory binding. Mocked identities and physical rows: source
controls only. Inspect the actual implementation before accepting any pin.

[Private receipt](private-receipts.md) `61bf3ee52075792db7fca44045b0ba6bd86c97b1`
tree `6c481f786988870ea109510245ec85e97513c51e` adds final cross-log binding.
From `docs/handoff`, `python3 -B -m unittest -v test_private_receipt` passed
four groups. Pinned R4 replay matched the archived bytes and original witness
chain. Keep the sender snapshot frozen and use externally declared scope and
approved route. Acceptance of a log does not authenticate its witnesses.

## Linux NL2 evidence · isolated review, partial

At `c25af0a077c43aa63b4f1d87abb117c097a25ade` tree
`32b595122cff13221813aff4c3cf4dc33293382d`, feature enabled, 1 + 13 + 1 passed:

```sh
cargo test --locked -p rizz-engine --features rizz-dsp/nl2-effects --test modulation_inserts registered_formant_tracks_synced_morph_across_host_block_sizes -- --exact --test-threads=1
cargo test --locked -p rizz-dsp --features nl2-effects --lib -- all_descriptor_tables_are_valid freq_shift:: transient:: formant:: --test-threads=1
cargo test --locked -p rizzdaw-cli --features rizz-dsp/nl2-effects --test agent rune_effects_catalog_and_compressed_round_trip_follow_the_registry -- --exact --test-threads=1
```

Phase test `99ce993422cac7a56a827247670b0d27b4b43b97` tree
`663245a07113179ea6f93fda6aac2959884d1166` passed command 1 below. Its
successor `d8b9bcc2d6d29da8e794302097261e20929245c0` tree
`710a5a6d46f5cfed89ac086a945629abc243a885` adds compressed document reload.
The successor was exercised in the following combined source, with the same
in-memory media provider. It checks 256 target observations across 32 half
periods, both edges, at 64/480/512/4096-frame blocks. All 24,000 left-channel
samples equal the original continuous render at 256; right channel silent.
Default builds can take the reserved-device early return; always use the feature.

`task/091x-sequencer-review` `24733a96cb80b598ce30584dc07f8d8184f47a34`
tree `c9bbc6cd166ff73cf612c4b5a41705ba4fe638f6` applies 56 paths from
T5 `5a7d5567`, K4 `10b4ccf0` and K5 `314efdd5` over the reload fixture.
Four overlapping paths were identical in both merge orders. K5 alone brings
`plan.rs`; no `render.rs` change. The source check requires the input Git
objects, verifies all 2,326 entries and rejects short pins, wrong trees and
wrong parents. Original source review still equals `091-nl2-source.json`.

```sh
python3 -B docs/handoff/nl2_source_review.py --sequencer 24733a96cb80b598ce30584dc07f8d8184f47a34 c9bbc6cd166ff73cf612c4b5a41705ba4fe638f6
cargo test --locked -p rizz-engine --features rizz-dsp/nl2-effects --test modulation_inserts formant_square_tracks_both_sides_of_every_half_period -- --exact --test-threads=1
cargo test --locked -p rizz-engine --features rizz-dsp/nl2-effects --test k4_catalog --test forge_print --test forge_score --test synth -- --test-threads=1
cargo test --locked -p rizz-engine --features rizz-dsp/nl2-effects --lib midi_fx:: -- --test-threads=1
cargo test --locked -p rizz-persist --test k4_owners --test midi_fx_wire -- --test-threads=1
```

Linux Rust 1.100.1, offline quick slot, exact Git archive, 1 + 49 + 12 + 17
passed (79 total, zero failures/ignored). Includes half-open release, slide,
backward chase, seeded reprint and ownership/wire protections. K4 remains a
prototype. Workspace manifest warnings recorded. Log SHA-256 in command order:

```text
bc99473623e7894bbe6ee6837774e93e5413e824917a8c687942491fd4dd6f50
e621387aceaaf6d1bf5c2cd4ad12a89c28c474e35b3fb737792498eb114a7ebd
08d0cbe6605916d44c541ec31b0db87be1baa9506ef78156eaa0e6f851dd388d
45fa85f4a0548bfaaeca4c96b1e8b0f2e4641fd065cdb271dafa7ae767b20fa1
```

T5 native GUI library and Windows `scripts/check.ps1` not run here (Linux,
no Windows toolchain; heavy build admission unavailable). No contract or
dependency requested. No release admission or ledger increment. I did not
access forbidden sources (§0.2).

## Forge evidence by consumer

`46686f7f541402cce917b78e6fd0a8ad586745d8` tree
`26e933dea3a41b9145b50706a5adffb0df9aae94` is closed for the prior
[Windows 86/86](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7840645520)
and [RE delta](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7840743715).
[Plugin keyboard target](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7841222695)
`67381c4808baad413fa69b03334074af3b3b0023` tree
`67c8bed3027a89ed97ce5ea44ea8ef9829a80c1f` supersedes `94a6db78` for
overlapping arrow ownership and focus loss. [Windows 88/88 passed](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7841299594).
Option A is a subsequent delta at `d2aab2a2deb4a05607d12884716befa756ab36fc`
tree `82ca3d6f0a41ab565746f42a5780fde4c36ac96d`. Linux confirmed the
controller flag change is program-only, VM `80d499bb` matches Rune, and
`bash -n` passed on `plugins/forge-vst3/scripts/reaper-smoke.sh` from that pin.
[Compatibility request](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7841317109):
verify legacy automation-lane survival through a save-copy and manual recovery.

[Windows Rune](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7841213143)
`7336051e0a9ec8ea336675f841c773e2e9dce5b5` tree
`5cd0f605d910a8463c5a7f8219b911afc16ef374` adopts VM
`80d499bb54388b8334dbaa89a601e007f7621b36` with 36 producer tests passed.
The stereo equality assertion covers preview serialization vs applied patch;
reopen asserts cutoff value. Next: render the reopened document too.

[Linux comparison](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7841270913):
`cargo run --locked -p rizz-vm --example forge_interaction_vectors` from
separate archives and targets for that Rune commit and Interface
`827cc1ec571d994faced29dea95912b3cd81894a` tree
`00dc9770ca4b36f46d5a3d3543ed351b9063ef13`. All 12 scalar and 4 direct
reports equal. Five topology vectors at the latter pin include the expected
missing-control rejection; stale Apply fixture passed. No native GUI claim.

## V6/V7 and CLI intent review · partial

`task/091x-intents-review` `76ab60d00be8266a401f3ed672a7e944bbd47854`
tree `d3693daf9d8f18fb25d29389868f9060f39468bb` adds only the ten CLI paths
from A8 `95f6477afe7358d2a62b54913bd164331e031259` over the sequencer review.
`agent.rs`, `agent/batch.rs` and `main.rs` matched in both merge orders.
Full source witness: 2,332 entries. Both modes reject the other's exact pin;
the historical source report is unchanged. V6 `13331634` and V7 `66415946`
are already ancestors. The oscillator extras blob is unchanged; the post-voice
chain differs only by the fallible factory adaptation and supported fixture unwrap.

```sh
python3 -B docs/handoff/nl2_source_review.py --intents 76ab60d00be8266a401f3ed672a7e944bbd47854 d3693daf9d8f18fb25d29389868f9060f39468bb
cargo test --locked -p rizz-dsp --features nl2-effects --lib -- forge::fx:: forge::osc_extras:: --test-threads=1
cargo test --locked -p rizzdaw-cli --features rizz-dsp/nl2-effects --test intents -- --test-threads=1
cargo test --locked -p rizzdaw-cli --features rizz-dsp/nl2-effects --bin rizzdaw-cli intents:: -- --test-threads=1
```

Linux passed 17 DSP, 3 CLI integration and 7 binder tests; one ignored.
Next heavy slot: `cargo test --locked --release -p rizzdaw-cli --features rizz-dsp/nl2-effects --test intents published_copies_rebind_as_no_ops_without_creating_more_files -- --exact --ignored --test-threads=1`.
The original A8 release result does not verify the combined tree. No default
DSP enablement, audible host verification or CLI publication claim.

## Private verifier follow-up

RE `30f45dd5b564bc6aaf573891b8cf91ce78ce8db6` tree
`5e95e30d1ce148e91ef09ea3f9fa78a36191f3a6` passed archived R4 and rejected
five substitutions in Linux cross-log replay. [Mixed-mode issue](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7841395519):
when using the sender-log mode, additional expected receiver or tree flags are
silently ignored at that revision. [Independent closure](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7841440012)
at `9920579b158a5f3b2650ed86dc156ccf7d509684` tree
`dc67602df67635d4619755acc297256e000df737`: the archived positive passed;
five substitutions and five wrong external pins each exited 2. Use the
cross-log command plus `--require-complete --expected-receiver RECEIVER
--expected-revision COMMIT --expected-tree TREE --expected-bytes BYTES
--expected-sha256 SHA256` from the independent declaration. Preserve separate
source composition and manifest checks.

## Capacity

54 idle historical checkouts now omit duplicate published examples and
screenshots via reversible sparse checkout. All 10,495 excluded blobs were
checked against Git, including separate published subtree witnesses where
the branch itself is local. 2,472,521,728 bytes of allocated blocks identified;
net free space varies with other work. Rechecked all branch, tip and tree
identities, clean status and 1,422 ignored-file metadata records. Per-checkout
restoration commands and manifests retained privately. Quick Linux checks
resumed under the existing 6 GiB admission / 4 GiB running reserve. Heavy
11 GiB admission remains unavailable. Working ledger 59/64 NL1, 59/98 overall;
published preview 58/64, 58/98.
