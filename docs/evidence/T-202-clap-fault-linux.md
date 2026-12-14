# T-202 — CLAP process failures during export (Linux)

Base `0ff9657`, branch `task/T-202-clap-fault`. Scope: R-ENG-06,
R-PLUG-02/06 and R-RT-01. No contract or dependency changes.

`ClapInstance::poll_main_thread` compares the existing cumulative error
counter with the last count reported for this activation. New failures
request a restart; repeated polls retain the diagnostic count without
repeating the request. The callback still silences failed chunks, with no
new callback operations. Both offline drivers poll before writing a block.
The worker discards a failed pass and can publish only after a complete
clean pass. Persistent failure exhausts its existing three-pass limit and
returns the generic restart diagnostic.

## Red → green

Commands below ran in the worktree with more than 5 GiB available. Each
`cargo` command used this prefix:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1
```

Both commands ran before and after the fix:

```sh
cargo test --locked -p rizzdaw-cli --test cli clap_process_failure
cargo test --locked -p rizz-plugin-clap --lib process_failure_requests_restart
```

- CLI: two failures before (both returned exit 0 despite the fixture's
  `unexpected note address` error); two passes after. The actual CLI renders
  16 simultaneous voices audibly, then rejects 17 with exit 4, no destination
  WAV and no staging leftovers. Notes start at tick 240 after multiple good
  blocks. A silent audio track and the verified-WAV diagnostic distinguish
  the paged driver from the resident one.
- Instance: before, `poll_main_thread().restart` was false after the error.
  After, one pass: the allocation guard covers the failed and recovered
  process calls; failed output is silent, polling reports once, the counter
  remains 1, and a new activation renders normally.

## Additional checks

```sh
cargo test --locked -p rizz-plugin-clap --lib --test instance --test host_service -p rizzdaw-cli --test cli -p rizz-engine --test live_instrument 2>&1 | grep -E '^(error|test result|failures:| *Running|.*FAILED|thread .* panicked)'
cargo fmt --check -p rizz-plugin-clap -p rizzdaw-cli
cargo clippy --locked -p rizz-plugin-clap -p rizzdaw-cli --lib --tests --no-deps -- -D warnings
```

All seven test binaries reported success: engine 67 + 5, plugin host
29 + 14 + 9, CLI 2 + 20 (146 passed, 4 ignored, excluding a nested test
process). Formatting and Clippy passed; Cargo reported the four existing
unused workspace dependency warnings. `git diff --check` passed.

Targeted Linux checks only. Windows/PowerShell workspace gate, hardware and
third-party plugins were not tested. I did not access forbidden sources (§0.2).
