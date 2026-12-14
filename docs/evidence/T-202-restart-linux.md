# T-202 — offline restart repair (Linux)

Base `18a4a77`, branch `task/T-202-restart`. Scope: offline portions of
R-PLUG-06, R-ENG-05 and R-ENG-06. No contract or dependency changes.

The CLI worker now consumes every restart and latency request in activation,
block and retirement batches, coalescing by instance within a batch. Only
activation ignores latency already accounted for in the compiled plan. The
retirement poll runs even on error or an earlier restart. A late request
invalidates even a finalized WAV. Only a clean, retired pass can reach the
100-byte completion marker; three invalid passes fail the export. Retries
reuse the private file via the existing rewind/truncate writer. All polling
and diagnostic changes are outside the engine callback.

The supervisor keeps the start and end of worker diagnostics within 16 KiB
even after lossy UTF-8 conversion. Successful paged-mode workers summarize
resident fallback count from the media provider after plugin teardown. The
supervisor never infers status from stderr. Individual import reasons in the
omitted middle can still be lost. This limits diagnostic reads and returned
text, not the size of the temporary log on disk.

## Focused checks from the worktree root

```bash
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli render::tests
```

Red (test seam with original control flow): 4 failed, exit 101. Only the
first activation request was serviced, a block restart masked a retirement
request, the finished WAV skipped retries, and repeated retirement requests
incorrectly reached 100. Same command after repair: 4 passed.

```bash
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizzdaw-cli --lib render_warnings
```

Red with original head-only read: 1 failed, exit 101 (missing final paging
decision following 32 KiB of invalid UTF-8). Green in the combined run:

```bash
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli --lib --test cli -- render::tests render_warnings verified_paged_export_matches_resident_and_refuses_changed_input render_never_overwrites_a_project_media_or_previous_mix scanned_clap_gain_after_compressor_matches_half_the_dry_mix
bash /tmp/opencode/rd-env rustfmt --edition 2024 --config skip_children=true --check apps/rizzdaw-cli/src/render.rs apps/rizzdaw-cli/src/render/tests.rs apps/rizzdaw-cli/src/lib.rs
```

9 passed (5 worker, 1 diagnostic, 3 integration), 0 failed. Includes matching
activation latency and restart failure while servicing peers. Existing unused
workspace dependency warnings. Focused rustfmt check passed.

The worker regressions script host event timing with real plan compilation,
offline rendering and staged files. The CLAP integration test covers the
in-tree gain fixture, not a native plugin issuing retirement callbacks.
Windows, third-party plugins and the full workspace gate were not run in this
focused Linux task. Next: integrated verification by the parent session.

I did not access forbidden sources (§0.2).
