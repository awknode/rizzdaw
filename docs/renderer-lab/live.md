# Live reference, receipt extension and first spike qualification

Use a clean downstream checkout. Production code is Studio `0baab77ecffe394c8d6ac7697ab7958d112ef2d9`.
`fixtures.py` is unchanged from `ee600bab`. Canonical live plan SHA-256:
`730acf691d81077c3d01da3667cd0af97bb825c83011a9894abd423895a88d97`.
This is an experimental driver pending native build and reference capture. Only
the frozen, trusted case arguments emitted by `live.py` are supported.

```sh
export PATH="$HOME/.cargo/bin:$PATH"
python3 -B -m unittest discover -s tools/renderer_lab -v
cargo build --locked --release -p rizz-engine --example renderer_reference --message-format=json > "$WORK/build.jsonl"
# Use the executable from the successful compiler-artifact message for this example.
python3 -B tools/renderer_lab/live.py "$EXE" "$(git rev-parse HEAD)" "$WORK/A"
python3 -B tools/renderer_lab/live.py "$EXE" "$(git rev-parse HEAD)" "$WORK/B"
python3 -B tools/renderer_lab/compare.py live "$WORK/A" "$WORK/B"
python3 -B tools/renderer_lab/compare.py live "$WORK/A" "$WORK/spike"
```

Linux/macOS wrapper: fresh process per case, `wait4` user+system CPU and peak
RSS, wall including launch/serialization. The Rust example uses preallocated
buffers and a current-thread Rust allocator guard with a positive control;
realloc counts both directions. This excludes other threads and native malloc.
Only actual process spans enter the callback timer. Trace serialization, source
decoding and control-side preparation are outside. A host callback may include
multiple internal tempo spans. These unpaced samples are not device xrun data.

Use [v1 receipt](README.md) plus per-case `latency` (integer output frames),
`gaps` (array of unsupported semantics) and `evidence_sha256` over exact
`<id>.evidence.json` bytes. The latter contains `latency`, `gaps`, `spans`
(`[absolute_start, length]` for every call), `state` (nonempty ordered trace),
`heap_events` (`[absolute_start, allocs, frees]` for nonzero traffic). Report
unsupported whole cases as blockers outside a complete receipt. Never zero-fill
an unimplemented output. The checker flags missing extensions as partial. Compare
same-backend deterministic state exactly; cross-backend internals require semantic
review. Exit 0 with `partial_cases` still leaves those mappings open.

## Reference mappings

* `forge-expression`: factory `Wobble 1/8T`, `ControlState::prepare_generation` →
  `RenderState` → live `ForgeNode`. Stable host ties; i32 ID and f32 velocity,
  CC64 threshold, bend = raw/16384 and pressure = raw/127. Hold previous value
  through offset−1 to avoid anticipatory interpolation. Channel-aware notes;
  performance controls are global. Sustain defers both releases to 8192.
  AllNotesOff respects sustain; Panic clears ownership with Forge transition fade.
* `tempo-history`: component chain. Split internally at 23999, reanchor continuous
  PPQ at 90 BPM. Use production `StereoDelay`, `PositionHistory` and 20 ms master
  smoother compiled from the same private `rt.rs`. Verify all 48,000 historical
  positions/tempos, store five edge samples around 24256. Apply fader targets at
  delayed positions 24000 and 24001. This does not exercise document replacement.
* `swap-active`: preprepare nodes and time `ForgeNode::transfer_from` at both
  swaps while preserving adapter ownership. No full unity-bus graph edit or stale
  generation rejection on this path. Those are separate acceptance requirements.
* `pdc-continuity`: real `recompile` and queue handover before frame 1024.
  Require the old plan retired, fast raw tap at 1023 and opposite slow tap at
  1280. A silent master with missing raw witnesses fails.
* `monitor-exclusion`: rolling `process_block_with_monitor` into a bound Forge
  slot. Independent untimed fresh offline render of that document without the
  monitor supplies `master`. Monitor source must actually mix every frame.
* `nested-key`: actual v2 groups and return. Inner delay 17, post-fader send −6 dB,
  return delay 240. Muted key after 31-frame insert, **pre-fader** to outer external
  detector. Compressor threshold −18 dB, ratio 4, knee 6 dB, attack/release 0.1/120 ms,
  makeup 0, mix 100, detector 0, key 1, key_hp 0, key_hp_hz 80. Master limiter
  drive +12 dB, ceiling −1 dB, release 100 ms. Descriptor snapshots and key peak
  required. Simultaneous post-fader dry/return/outer taps delivered at raw frame
  plus `post_fader_delay`; keep full master latency. These are overlapping taps,
  not additive stems. Only impulse media and pure delay slots are doubles.

## Reproduction ladder

1. Against disposable `ShamanicArts/manifold` `c5202220b01241d0e750a3a5aa22f7bed602c9cd`
   use [Sync probes](transactions-and-sync.md). Copy `ring_probe.rs` to
   `crates/manifold-native/tests/` and run `cargo test --locked -p manifold-native --test ring_probe`.
   In a separate scratch copy append `pdc_probe.rs` once to `crates/manifold-core/src/graph/mod.rs`;
   run `cargo test --locked -p manifold-core --lib downstream_delay_probe`. These
   downstream regressions are expected to expose failures on that pin. Preserve
   each failure and rerun against the corrected revision. Ring tests exercise
   staging, not actual commit, rollback or bounded wait freedom.
2. Spike `68c49b0f0b27e2c546e30c23b6d909b02917623b`: reproduce upstream test/bench
   verbatim before the [paired diagnostic](spike-pair.md). Recheck after engine-pan
   and ordered-sum corrections separately. Save first difference before and after
   the limiter. Require the original fingerprints on the original renderer.
3. Forge: independently run `legacy.py forge` on both producers with the identical
   portable plan `a26f862fb7620898c7d91c2d0f447eb133c4fd22a296b8f8272d068602e49878`.
   Check all 128 attacks, hook and 27 checks. Repeat locally, compare raw samples,
   isolate state and spectral divergence on another ISA. Run 140 partition/tail
   rows separately. Preserve typed exception reports, never replace golden hashes.
4. [Seeds](seeded.md): first 42, then 0–63 and 4294967295. Load via native codec,
   check media and warnings, compare live edits and static stem reconciliation,
   reduce only a deterministic failure with the same symptom. Include legacy
   read-only projects, opaque device bytes and save-as/reopen on a copy.
5. Authorized custodian only: verify inventory, frame count, sample rate and
   anonymous stem mapping first. Compare 200 s master + seven aligned stereo
   stems in resident and paged runs and after reopen. At 48 kHz this is 153,600,000
   scalar samples. Retain per-stem hashes, nulls and outliers privately. Share
   only approved aggregates; repeatability alone does not establish musical parity.
