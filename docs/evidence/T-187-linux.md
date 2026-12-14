# T-187 / P3 — optional CLAP ports

Linux 6.12.113+deb13-cloud-amd64 x86_64, 2026-12-14. Base `0f16699`,
red `7a94a5d`, implementation `8b621787d2a37d551ef9e72b5e4edff7139ffcb9`.
Focused debug/test preflight. Independent review and P4 integration pending.

## Use and rollback

`RIZZ_MAIN_ONLY=1` in the scanner, host and print environment enables the
adapter. Only the control thread reads this setting. Other values or unset
select strict. P4: invalidate derived successes when policy changes, retain
quarantine, project bytes and explicit session consent. Rescan. A usable
descriptor has only the effective stereo path (no audio input for a synth).
`rizz:main-only` in `features` means extras; no marker on ordinary stereo.
Unsupported: empty `Some` layout and `rizz:unsupported:<reason>`. Probe or
creation failure: `None`. Strip plugin-supplied `rizz:` tags. Scanning does
not activate and cannot guarantee that a subsequent activation will succeed.

CLAP references: [ports](https://raw.githubusercontent.com/free-audio/clap/main/include/clap/ext/audio-ports.h),
[activation](https://raw.githubusercontent.com/free-audio/clap/main/include/clap/ext/audio-ports-activation.h),
[process](https://raw.githubusercontent.com/free-audio/clap/main/include/clap/process.h).
Physical index order, roles, IDs and defined flags retained. Explicit stereo
main at zero; native note input zero and instrument feature required for
instruments. Lone mono main duplication remains print-only. No auxiliary
routing. Float32 required by CLAP. CR-007 count, width and direction bounds
apply during probing, actual sample budgets before activation. Restore and
activation re-probe while inactive. A LIST rescan invalidates activation;
never reuse invalidated indices. The two activation IDs use the same C ABI.
The extension isn't enabled in the pinned clack features; a private two-entry
table calls only set_active while inactive. Missing extension: clear inputs,
discard extra outputs. Refusal: fail closed. On partial failure undo disables
in reverse order; report rollback refusal. Native code remains trusted.

## RT and checks

clack-host 0.2.0 `process/audio_buffers.rs`: the input builder uses the port
index in its bit shift; pointer repair on growth slices `last_len..channel_count`
instead of ending at the cumulative offset. Allocate capacity for every
channel and every port. Use the writable builder for both directions, reset
all masks per channel, then reborrow initialized inputs read-only. Scratch
is planar and distinct; clear the full used prefix each call. Invalidation
is atomic: suspend, silence and increment errors until off-thread restart;
failed process calls do not commit the parameter FIFO. No new RT locks,
allocation/free, I/O, environment queries or layout negotiation. Allocation
guard covers the host; plugin DLLs have their own allocator.

From worktree root, prefix each Cargo invocation with
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/c187 CARGO_BUILD_JOBS=1`.
`T` = `--target-dir /tmp/opencode/c187/slice` while desktop builds held the
outer target lock. Raw artifacts and logs in assigned disposable target,
removed after checks. Exit 0, no failures or ignored tests unless noted;
four existing unused workspace-dependency warnings. Exclude nested child
test counts.

* `RIZZ_CLAP_LAYOUT=<case> cargo build --locked -p rizz-test-plugin` for
  `key neutral refuse change fail pass mandatory invalid aux multi`, adding
  `--features instrument` for aux and multi. After each build copy
  `/tmp/opencode/c187/debug/librizz_test_plugin.so` to
  `/tmp/opencode/c187/<case>.clap`. All ten built. `sha256sum /tmp/opencode/c187/*.clap`:

```text
bc626adfccaa3b6db5c2642020204b6b2ffa6ebef62269e0aa8a67288b55af48 aux
b022bc6bc1a829ee7f9d92f3bc0eb519fc26fd2144c0bc92e03ac4ffcffc69a6 change
67fa33c4f2d3b31e05cd7dd8ea1a114b8c63fc9fc0c6df3577acdd38de644cc3 fail
3a23894b8272ed89c7611a39dbdbccb7d48553e4b6d80bee242c33a8326cfa7d invalid
5924ed2675376fb239e82fe08403cd54c784ea0a854101578ec432c1383f23fb key
364d68fd9ff6b3d8b7a626aa134f14a187bb335561e7a2966880d92d6029b289 mandatory
05ce6afa60a26b17fadc873a8a86d482eab24e752a487f83eaecb31bf08da486 multi
8071c8258a4be532f918190651c722b8e8e0006d48afa7141165dd2b99c0b376 neutral
cd992564cde56ccde214dc770c1285a7a2d4cea21b8f07e3392b510b918094a0 pass
213197a651de63f4fba7f8429ebadb43c041e5df3fb457fd60348b982fc32abd refuse
```

* `RIZZ_CLAP_MATRIX=/tmp/opencode/c187 cargo test --locked -p rizz-plugin-clap --test clap_layout T -- --ignored --nocapture`:
  red without T: exit 101, 1 failure (`key` descriptor not usable). During
  development with T: exit 101 on aux discovery (test confused normalized
  vs plain units; corrected using print contract). Final with T: 1 passed,
  both isolated policy children exercised all ten binaries. `fail` prints
  its intentional refusal once, then retries successfully on same instance.
  Key and neutral pass; refuse explicitly rejects activation. State changes
  introduce a key and succeed only with opt-in. Invalid and multiple mains
  reject. Effects exact for 4101 frames split 64/512/4096, step at 65, key
  delay seven. Aux and multi: consent, live notes + automation on 7/64/9/1
  frame calls across loop and seeks (fixture enforces steady time), short
  poisoned extra outputs, parameter discovery, patch restore, automated print
  and capture, exact 1205 frames including five-sample release.
* Diagnostic in matrix: actual service checkout, 48 kHz, 100 warm-up then
  4000 guarded 256-frame calls. Final elapsed key/main-only 285.056059 ms,
  pass/main-only 109.069396 ms, pass/strict 127.299786 ms. Earlier run
  122.124576 / 65.569393 / 91.758888 ms. Two more successful runs without T:
  283.443983 / 97.813279 / 93.484494 and 146.320857 / 49.570476 / 158.607966 ms.
  Concurrent compilers, unoptimized,
  variable load; key also has a real delay. No device or speedup claim.
* `cargo test --locked -p rizz-plugin -p rizz-plugin-clap T`: 78 passed,
  3 ignored (policy timing, matrix run separately, X11). Includes actual
  rescan callback simulation, guarded silence/recovery and mask/poison
  checks for disabled mono and 64-channel input and output.
* `cargo fmt -p rizz-plugin-clap --check`, `cargo clippy --locked -p rizz-plugin-clap --all-targets T -- -D warnings`, `git diff --check` and `git diff --cached --check` passed.
* `cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml`:
  8 passed with default selector (includes opt-in cases returning early).
* `cargo test --locked -p rizz-engine --test live_instrument --test transport --test rt_safety --test effect_lanes --test routing_time`: 42 passed (5+10+19+4+4).
* `cargo test --locked -p rizzdaw --test instrument_print`: 2 passed (desktop build started during development).
* `cargo test --locked -p rizz-persist --features fault-injection`: 76 passed.
* `cargo test --locked -p rizzdaw-cli --test cli`: first exit 101 before tests,
  shared tmpfs full during engine compilation. Removed only this card's target
  and retried from clean: 11 passed, exit 0.

Not verified: full workspace / Windows gates and journeys, hardware, editor,
third-party modules, draft-only activation, mono print fixture, or a native
plugin refusing rollback. No separate P4 cache, browser, licensed-module or
optional-layout CLI export claim. Independent review needed for ABI lifetime,
rescan and rollback. Known stricter checks: explicit main type and index,
native note port zero for instruments including print, inactive state restore.
