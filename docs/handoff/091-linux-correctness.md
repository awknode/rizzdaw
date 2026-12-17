# 0.9.1 Linux correctness evidence · 2026-12-17

[Current release coordination](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091).
Each row below is an independent branch check. The Windows gate and hardware
results belong to the candidate owner and Windows Verification. The checks
below used isolated Linux targets, locked dependencies and one test thread.
The index hashes identify the archived command, exit code and log digest lists.

## Open origin · high · production fallback

- `task/091-open-origin` `4a528778e865d418f4e693bc1a4eebf9eafbc04b`
  tree `843f7e6d94c30e2a74049454b3a3de03a9c009eb` over `da4e9cb5`.
- `cargo test --locked -p rizzdaw --lib open_origin_matches_decoded_revision_after_sibling_save -- --test-threads=1`
  failed on `e75240e62f57856199ae487741d3b38c9ec4072f`: after a sibling
  saved during open the editor attributed its old document to the newer bytes.
  Normal and trusted opens now hash the same buffer they decode. Focused 1/1.
- `cargo test --locked -p rizzdaw --test recovery_safety -- --test-threads=1` 13 passed;
  `cargo test --locked -p rizz-persist --features fault-injection -- --test-threads=1` 87 passed;
  `cargo test --locked -p rizzdaw --lib -- --test-threads=1` 464 passed, 8 ignored.
- Packages: `-p rizzdaw -p rizz-persist`. Index SHA-256
  `1d113aa82f3a9c59cc7037207a5f6a9f692dd378173090f771a42d39b682f7d5`.

## Forge live clock · medium · externally anchored transport

- `task/091-live-clock` `3056b1c0a3476fd06b3f3a05414a2932a895bbc1`
  tree `4eec5fe072eb8c4dc6a6867e054f451c321ff6af` over `9b1238db`.
  Review the shared code delta separately from the plugin ancestry.
- `cargo test --locked -p rizz-engine --lib live_grid_ -- --test-threads=1`
  failed 3/4 at `f9204a04124f336034a1e01564c0e1d33f0e94fa` on preroll,
  signed half frames and tempo-segment triplets. Keep original host binary64
  quarters for the anchored grid; preserve native unanchored arithmetic.
  Final 5/5 including adjacent host positions. Supersedes `047555bf` (oracle
  compile failure) and `5486bbc9` (alternate module path failed formatting).
- `cargo test --locked -p rizz-engine -p rizz-dsp -- --test-threads=1` 704 passed, 6 ignored.
- Packages: `-p rizz-engine -p rizz-dsp`. Index SHA-256
  `6d6c31dc0251950de73320fc1490a722c892e44b06eec01428c0c1e9972f7ea4`.

## Paged playback · medium · opt-in production path

- `task/091-paged-retry` `6e8d00cb9c9ab79fb6589a58011fe1f4bdcf521f`
  tree `6448d043f3945e4aee36ff60beb146586938b21b` over `4fb31c19`.
- `cargo test --locked -p rizzdaw --lib audio::tests::replacement::paged_retry_ -- --test-threads=1`
  failed 2/5 at `9fa4fd159cb0c80d9c8a4ffaab99bb7119bd3a01`: Stop and a new
  scrub during retry could submit a stale WAV page. Failed preparation drops
  Play, retains deliberate Seek for a fresh Play and cancels or retargets
  pending page reads on Stop or scrub. Focused 5/5.
- `cargo test --locked -p rizzdaw --lib -- --test-threads=1` 465 passed, 8 ignored.
- Packages: `-p rizzdaw`. Index SHA-256
  `874777f0dbaff4fd724bc7902fb461992cfc0e149e216181ea431afa2a044df0`.

## Common checks

All exited zero on each final revision. Substitute the package flags listed above.

```sh
cargo fmt --check $packages
cargo clippy --locked $packages --all-targets -- -D warnings
cargo check --locked --target x86_64-pc-windows-gnu --all-targets $packages
```

GNU was compile-only. Counts use the parent test harness; focused results are
subsets. No MSVC, GPU, installed-package or live Windows DLL claims here.

## Standalone Forge · actual module timing

[Joint receipt](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7820380464).
The [diagnostic](091-forge-step.rs.inc) is the exact archived source, SHA-256
`63dffad65b61d00fa8e0c01efe37f7c51e4adbef3d0d7344aee91827d392eec5`.
Use a disposable clone of `task/091-live-step` at `58f087c9` and append the
diagnostic to `crates/rizz-engine/tests/live_instrument.rs` in that clone only.
Set `FORGE_PROBE_BINARY` to the actual staged module binary. Keep its SHA-256
fixed between host runs. The Linux joint included adapter `2085d9b4` and
clock `3056b1c0`; record the exact build composition for any replication.

```sh
cargo test --locked -p rizz-engine --test live_instrument linux_staged_forge_authored_steps_match_aligned_blocks -- --exact --nocapture --test-threads=1
```

At blocks 64/128/256/512/1024, the `4fb31c19` host changed cutoff at frames
48000/48000/47872/47616/47104, and bend at 48000/48000/47873/47617/47108.
The corrected host changed both at frame 48000 for every block size with
bitwise stereo equality to the aligned reference through frame 95999.
