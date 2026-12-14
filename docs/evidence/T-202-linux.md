# T-202 · integration checks (Linux, in progress)

Worktree `core`, debug settings `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true`, pinned toolchain, separate Cargo outputs. Shell prefix for Cargo below: `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core CARGO_BUILD_JOBS=1` (initial baseline and stamp check used 2 jobs). Logs under `/tmp/opencode/` on this host. Four unused workspace dependency warnings predate this work. Do not use this busy VM for device acceptance.

## Serial reference and counterexamples

`8732795` pristine baseline: `cargo test --locked -p rizzdaw --lib audio::soak` passed 1. Q1 baseline [reproduction](T-181-linux.md) uses `arch-Q1`, `/dev/shm/c181`. Isolated `core` candidate CLI `901438c` built with `cargo build --locked -p rizzdaw-cli`. First synthetic run passed. Independent review found two false passes in the original checker: low-level single-channel shifts and signed-zero silence. After repair `9bd41d1`, the same candidate passed 70 renders and 140 comparisons:

```sh
bash /tmp/opencode/rd-env python3 tools/render-parity.py /dev/shm/core/debug/rizzdaw-cli /dev/shm/core/control-2 --revision 901438cb3abe1846823e0e0500bf00eaaf5c29aa --profile dev-debug0 --generated-only --plugin /dev/shm/c181/debug/librizz_test_plugin.so --baseline /dev/shm/c181/quick
```

This checks the harness across separate builds, before I1 integration. Index-vs-scan audio and search measurements are [separate](T-180-linux.md). Review found no blocking order or ownership defect. Same-content swaps alone cannot prove adoption, and near-dense schedules may still visit most of the tree. Keep the default scan.

## R-PERF-01 baseline

Detached `arch-baseline` at `8732795`. Copied the root lockfile into the fresh benchmark checkout only. `CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=/tmp/opencode/c-base` under `rd-env`. All processes exited 0, but the 8× target **was missed**. These times include the CLI process and contention with concurrent compilers. Single-thread 48 kHz, 256 frames, 32 × 8 clips and 97 devices, 768,000 frames total. Source and logs local to this run: `/tmp/opencode/core-v1` and `/tmp/opencode/core-release-base.log`.

```sh
cargo build --release --locked -p rizzdaw-cli
cargo build --release --manifest-path benches/perf/Cargo.toml
b=/tmp/opencode/c-base/release
"$b/rizz-perf" generate /tmp/opencode/core-v1
"$b/rizzdaw-cli" validate /tmp/opencode/core-v1/perf.rizz
"$b/rizz-perf" render /tmp/opencode/core-v1 "$b/rizzdaw-cli"
```

Elapsed 7.436488, 7.281909, 10.278300 s = 2.152×, 2.197×, 1.557×; median 2.152×. All three BLAKE3 `4baa4602e3357264c1a3e102813f6dbe608ee04a4877cc0739376fd37a8297b8`, matching the earlier Linux T-31 file. No device or promotion inference.

## Desktop edit identity and operation

T-202 owns `crates/rizz-ui/src/model/controller.rs`, the application edits in `apps/rizzdaw/src/session{.rs,/arrange*}` and Inspector, plus integration documentation. [ADR 03](../architecture/core-decisions.md) explains why returning to the same `Arc` after undo is not sufficient proof of freshness. `8e826f8` adds the regression before implementation. Its first build waited behind the desktop build and ran **after** the implementation landed; no observed compiler failure claimed. One duplicate invocation timed out on the target lock. `cargo test --locked -p rizz-ui --lib model::controller` passed 7; `cargo test --locked -p rizz-ui --lib proposal_generation` passed again after switching the deprecated atomic call to `try_update`. One relaxed stamp update per document mutation, none on the audio path. Disable callers to roll back; no serialized field.

`cargo test --locked -p rizzdaw --lib -- session::arrange audio::soak` passed 8 at the `0f4ddb5` source (initial invocation without `--` rejected by Cargo). The Arrange test drives a real batch across two clips, finite endpoints, silence, refusal and exact snapshot undo. Inspector review identified overflow into silence, rounding across the ceiling and filtering equal clips before checking frozen tracks. `9000260` addresses these in the desktop adapter before narrowing or no-op removal. Keep file selectors, policy and publication at the respective edges. [CR-011](../changes/CR-011.md) is application-only.

`cargo test --locked -p rizzdaw --lib -- session::arrange audio::soak app::inspector` passed 10 at `9000260` source, including simulated Inspector keystrokes for all three range counterexamples. `git diff --check 8732795..HEAD` exited 0 at `980267e`.

## Timing

Original soak tests passed 2 after `041b8b2`. Independent review required busy-slot invalidation, sticky faults after the last poll, retirement of retained callbacks and a baseline taken under the slot. Second review confirmed the four fixes and identified a fault persisting across successful reprepare. See [H1](T-184-linux.md) for the additional generation regression, isolated test count and release probe.

`cargo build --locked -p rizzdaw -p rizzdaw-cli` passed with H1 `5481725`. `cargo test --locked -p rizz-engine --test clip_index --test rt_safety` passed 6 + 19. The diagnostic below exited 0. Debug null driver in heavy contention: 164 × 256 at 48 kHz, 41,984 frames, 0.875 s audio in 1.503 s wall, no skipped callbacks, 349,760,146 ns service (39.988%), 44 backend xrun increments, 6 engine xrun increments, 6 bridge deadline misses. Counters may overlap. This run misses deadlines.

```sh
/dev/shm/core/debug/rizzdaw --soak examples/afterglow/Afterglow-Mix.rizz.json --null-audio --minutes 0.025 --rate 48000 --buffer 256 --report /dev/shm/core/soak-new.json
```

`python3 tools/test_check_soak.py` passed three checks including the exact 40% boundary, mixed periods ending at 256 and independent miss counts. `python3 tools/check-soak.py /dev/shm/core/soak-new.json` correctly exited 1 on the null run (short window, backend and engine increments and deadline misses).

## Layout review

Review of `6f0631b`: mutable precision could invalidate policy, a VST3 fixture reborrowed a channel table while retaining its pointer, and CLAP retry could succeed without port restoration. At `0709ad3` the first test below failed specifically on retry without rollback. At `4f50de4` the tests passed 2, 4 (1 ignored timing probe) and 8 respectively. P3 must verify masks per port and stable pointers independently of wrapper capacity.

```sh
RIZZ_CLAP_LAYOUT=fail cargo test --locked -p rizz-test-plugin --lib layout::
cargo test --locked -p rizz-plugin --lib layout::
RIZZ_VST3_LAYOUTS=1 cargo test --locked --manifest-path test-support/rizz-vst3-fixture/Cargo.toml
```

## Combined preflights

The first pass at `1f69ab5` stopped at rustfmt on the new retry assertion. At `0f16699`, with the Cargo environment above and `RUST_TEST_THREADS=1`, all commands below exited 0. Counts are per invocation; repeated runs are not additive. This is a focused Linux checkpoint, not the final workspace gate.

```sh
cargo fmt --all -- --check
cargo test --locked -p rizz-media -p rizz-plugin -p rizz-audio-io -p rizz-plugin-clap  # 183 passed, 3 ignored
cargo test --locked -p rizz-engine --lib analysis  # 13 passed
cargo test --locked -p rizzdaw --lib -- session::lanes session::library session::arrange app::inspector audio::soak  # 16 passed, 2 ignored
cargo test --locked -p rizz-persist --features fault-injection  # 76 passed
cargo deny --offline check licenses bans advisories
pwsh -NoProfile -File scripts/cleanroom-check.ps1  # 1798 files
```

At `5100011` the audio I/O hygiene test rejected the modified CPAL patch register. Reviewed `git diff 8732795 HEAD -- vendor/cpal`: only the endpoint ID guard and patch register changed. Updated the two local pins at `cebd2d8`. `python3 tools/check-cpal.py --crate /home/mojo/.cargo/registry/cache/index.crates.io-1949cf8c6b5b557f/cpal-0.18.2.crate` verified the archive, 74 pristine files and 9 local pins. The same commit makes the model's active plan private to prevent replacing it while a worker owns state.

Second pass (`/tmp/opencode/core-second2.log`) started at `cebd2d8` and picked up the Q2 benchmark-only merge `86a383c` before running the Python tests. All exited 0. The standalone Rust benchmark changed and requires its own release rerun; these checks do not qualify the original five pairs for promotion.

```sh
cargo fmt --all -- --check
cargo test --locked -p rizz-audio-io -p rizz-media  # 117 passed, 1 ignored (including nested test processes)
cargo test --locked -p rizz-engine --lib scheduler  # 8 passed
cargo test --locked -p rizz-engine --test rt_safety --test transport --test routing_time  # 33 passed
python3 -B benches/perf/test_matrix.py  # 9 passed
python3 -B tools/test_render_parity.py  # 17 passed
python3 -B tools/test_check_soak.py  # 3 passed
pwsh -NoProfile -File scripts/cleanroom-check.ps1
```

## Selection, native review and audition checkpoint

L2 re-review accepted `cebb061` for fault silence and synth fallback. It found
one more boundary: a valid mono PCM24 final sample followed by a RIFF pad.
`cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli odd_pcm24_data_excludes_the_riff_alignment_byte`
failed with `unsupported_wav` at `15d1e7f`, then passed at `434ca7c` with
the single sample decoded as 0.5 and bad data lengths refused. The same
command with filter `full_float_export_matches_every_frame` failed to compile
at `17a599e` (missing resident audition API). With [CR-010](../changes/CR-010.md)
the test matches **23,975 stereo frames** bitwise and rejects cancellation.
The shared source runs only on an offline worker. Neither form of review
loads external modules. The desktop must still snapshot the resident media
and validate its pairing, target and generation before playback.

`/tmp/opencode/core-audition.log`: 16 binary and four integration tests passed;
fixed a dead field warning before `cargo clippy --locked -p rizzdaw-cli --all-targets --no-deps -- -D warnings`
and `cargo fmt --all -- --check` passed. Repeated the tests on the committed
source `1dbb6d7` with the environment above and `RUST_TEST_THREADS=1`.
All commands exited 0 (`/tmp/opencode/core-smoke-1dbb6d7.log`):

```sh
cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli --test review  # 16 + 4
cargo test --locked -p rizzdaw --lib link::  # 13
cargo test --locked -p rizz-persist --features fault-injection  # 76
python3 scripts/check-mcp.py --cli /dev/shm/core/debug/rizzdaw-cli
pwsh -NoProfile -File scripts/cleanroom-check.ps1  # 1827 files
```

The existing MCP tests cover file operations, status and transport. Separately,
`python3 -B tools/test_link_proposals.py` failed to import the missing channel
at `5a68d14` and passed four loopback cases with `fbff474`: opt-in negotiation,
selection/proposal/receipt, bad arguments and revocation, and peer redaction.
The desktop peer in these four tests is a fake. [Bridge activation](../changes/CR-draft-T-195.md)
is pending; no stdio proposal support is claimed. Neither the A/B UI nor
listening was verified by these tests. These are focused Linux checks.

## Combined plugin and desktop tests

`5c80117` first combined the desktop A/B code and CR-010. `cargo test --locked
-p rizzdaw --lib link::` passed 17 tests in 15.29 s. The separately run
[Night Market CLI journey](T-202-musical-linux.md) changed Glass tide from
−2 to −3 dB, measured −1.000000 dB on its dry track and −0.105048 dB on
mix RMS, and preserved the original and all 38 WAV files.

Both adapter repairs were independently re-reviewed with no further blocker
in scope. Combined at `ecb309d`, using the same environment, single Cargo job
and `RUST_TEST_THREADS=1`. The following commands exited 0. Log:
`/tmp/opencode/core-plugins-ecb309d.log`. The P2 evidence-only merge to
`780091f` did not change these sources.

```sh
cargo fmt --all -- --check
export RIZZ_CLAP_MATRIX=/dev/shm/core/matrix
mkdir -p "$RIZZ_CLAP_MATRIX"
for layout in key neutral refuse change fail pass mandatory invalid aux multi; do
  flags=()
  case "$layout" in aux|multi) flags=(--features instrument);; esac
  RIZZ_CLAP_LAYOUT="$layout" cargo build --locked -p rizz-test-plugin "${flags[@]}" || exit 1
  cp "$CARGO_TARGET_DIR/debug/librizz_test_plugin.so" "$RIZZ_CLAP_MATRIX/$layout.clap" || exit 1
done
cargo test --locked -p rizz-plugin-clap --test clap_layout -- --ignored --nocapture
cargo test --locked -p rizz-plugin -p rizz-plugin-clap
cargo test --locked -p rizzdaw --lib link::
```

Both policy children passed the ten-layout matrix. 4,000 guarded 256-frame
debug calls took 69.44 ms (key), 41.54 ms (pass, main-only) and 58.55 ms
(pass, strict); no performance qualification. Plugin suites: 88 passed, three
ignored, excluding filtered child processes. Link: 17 passed in 19.60 s.
Review identified competing audition voices, expiry across UI stalls and
mono downmix as follow-ups. Strict stereo remains the default. These probes
do not qualify third-party modules, a physical device or audible matching.

## Workspace gate and merged resident/streaming checks

On a detached checkout of **`8b17977`** the following command exited 0
(`/tmp/opencode/arch-gate-8b17977.log`):

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh
```

Formatting, Clippy, workspace tests, fault injection, dependency policy and
cleanroom passed (1,813 files). Unfiltered test summaries: 1,215 passed,
21 ignored, then 76 passed in the fault stage. This predates the following
integration work. Its disposable target and checkout were removed after exit.

### Opt-in CLI delivery

`task/T-202-paged-cli` on T-194 `04f3411` uses the worker-side scan and
checked driver from [M2](T-194-linux.md) and [CR-008](../changes/CR-008.md).
`RIZZ_PAGED_EXPORT=1` selects the experiment in the export worker. All
sources share 32 pages per pass. Eligible same-rate WAVs use the saved digest;
errors fail the staged export. Ineligible media use ordinary import with a
reported reason and an estimated 256 MiB aggregate resident PCM ceiling based
on declared metadata. This is not an RSS or hostile-input bound. Unset the
variable to revert. No change to live playback, project format, plugin consent
or undo. No file or allocation work is added to the process callback.

In the separate CLI checkout, `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/core-cli-pages CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1` preceded Cargo commands.
`cargo test --locked -p rizzdaw-cli --test cli verified_paged_export` exited
101 at `c17924f` (no verified-page signal). After wiring, the test passed;
strict Clippy rejected the inline render closure type. Introduced a named
type. At `8970164` source the following exited 0 (`/tmp/opencode/paged-cli-final.log`):

```sh
cargo test --locked -p rizzdaw-cli --test cli  # 12 passed, 14.42 s
cargo clippy --locked -p rizzdaw-cli --bin rizzdaw-cli --test cli --no-deps -- -D warnings
cargo fmt -p rizzdaw-cli -- --check
git diff --check
```

The test compares complete WAV bytes including real DSP at blocks 64, 256,
480, 512 and 4096, verifies a 44.1 kHz resident fallback and refusal after
a one-byte source edit with no published destination. The temporary target
was removed. Desktop playback integration and performance qualification remain open.

### Combined checks

`7d187f1` stopped at rustfmt on the stream regression. `307e9e8` corrected it.
At `093e827` the worker test runtime lacked `RtState::stream` (E0063).
`a8f6ec9` refuses paged plans in the resident-only test harness before
creating that runtime. This keeps the unsupported combination explicit.
Using the normal `/dev/shm/core` target with one job and one test thread,
all of these exited 0 (`/tmp/opencode/core-combined-pages2.log`):

```sh
cargo fmt --all -- --check
cargo test --locked -p rizz-engine --lib scheduler  # 14 passed, 1 ignored
cargo test --locked -p rizz-engine --test stream_source --test rt_safety --test transport --test routing_time  # 40 passed, 2 ignored
cargo test --locked -p rizzdaw-cli --test cli --test review  # 16 passed
cargo test --locked -p rizzdaw --lib -- link:: capture::comparison app::library media::stretch::tests::native_range  # 36 passed
```

M2 and I3 follow-up reviews found no further blockers in the tested scope.
Keep the offline scheduler test-only: the original speed measurements predate
the fixes and did not qualify. A3 review still identified docked Studio
auditions as a potential competing signal. `python3 -B tools/test_link_proposals.py`
failed two new cases at `9b2b72c`; an intermediate fix lost revocation on
an error containing the token. All seven passed at `afa14e6`. Peer identity
on a reused loopback port remains an activation blocker; see the draft CR.

`ce670b3` added Studio exclusion in both directions. At `a03c54d`,
`cargo test --locked -p rizzdaw --lib -- link:: capture::comparison studio::tests::`
passed 51 tests with one ignored, exit 0, 23.12 s. Log:
`/tmp/opencode/core-studio-ab.log`. This is a null/test playback check.

The subsequent `git fetch --no-tags origin main` observed Windows 0.8.3
at `e4dadca`. `git merge-tree --write-tree --name-only HEAD e4dadca` first
reported 11 conflicting paths. Renumbering the preview records at `9ab2d76`
resolved the two contract collisions. Nine files remain for source and
documentation reconciliation. Retest the merged build before promotion.

## Windows 0.8.3 reconciliation · Linux checks

`18a4a77` merged `e4dadca`, retaining the released core predicates, workspace
version, Windows probes, editor and production tests. The reconciled
[VST3 adapter](T-202-vst3-reconcile-linux.md) and [fixture](T-202-fixture-linux.md)
support a production default and the explicit strict and experimental policies.
The released guide supersedes the baseline's unresolved text. `be21ec5`
incorporates the upstream [publication evidence](windows-production-083.md)
from `eb6a407`. The following exited 0:

```sh
git diff --exit-code eb6a407 -- docs/evidence/windows-production-083.md website/build.py Cargo.lock Cargo.toml docs/STATUS.md README.md scripts/package.ps1 crates/rizz-core/src/plugin_api.rs
git diff --check eb6a407 HEAD
```

`e62d8b4` exposed two failures: a released physical multi-output instrument
was labelled unsupported, and explicit strict rollback reused a production
scan. `bd5dd14` separates probe generations, preserves v2 physical layouts
and keeps mono CLAP in the print picker. The version test checks migration
of successful v1 VST3 files and preservation of failures and CLAP records.
Commands below use `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1` before each Cargo command.

```sh
cargo test --locked -p rizz-plugin --test cache_policy  # red: 4 passed, 2 failed; green: 6 passed
cargo fmt --all -- --check
cargo test --locked -p rizz-plugin -p rizz-plugin-clap --no-fail-fast
cargo test --locked -p rizzdaw-cli --test cli --test review
cargo test --locked -p rizzdaw --lib -- night_market_paired_gain_journey session::library:: instrument:: studio::tests:: --nocapture
cargo clippy --locked -p rizz-plugin -p rizz-plugin-clap -p rizzdaw --lib --tests --no-deps -- -D warnings
```

All green runs exited 0. Logs: `/tmp/opencode/core-v2-{red,check}.log`
and `/tmp/opencode/core-083-bd5dd14.log`. Unfiltered plugin suite summaries
total 103 passes, 4 ignored (filtered child invocations excluded), including
9 production VST3 tests and 8 layout tests. CLI: 16 passed. Filtered desktop:
39 passed, 2 ignored. Native Windows-only probes run zero cases on Linux.
`python3 -B tools/test_link_proposals.py` passed 9 prototype cases including
pairing replacement during a call and stale receipt checks. At `eacb397`,
`python3 -B tools/test_workshop_review.py` passed 19 isolated fixtures.

**Review follow-up before promotion:** revalidate routed widths and roles
after VST3 setup; handle changed parameter IDs after retirement; recheck
cached effects before state restoration; preserve GUI-only quarantine on CLI
scans. Paged export also needs strict resident fallback identity, completeness,
budget enforcement and final restart handling. The MCP prototype remains
blocked on same-connection peer proof. Windows verification of this merged
architecture is outstanding.

## Combined delivery and native range tests

The opt-in desktop worker (`72e6b7a`) and M3 native edits (`de66456`)
were connected at `fd46e17`. The application checks stale stretch jobs
before polling and retains the existing session edit/save locks. The CLI
worker gains [bounded verified WAV fallback](T-202-export-review-linux.md)
and [restart draining](T-202-restart-linux.md). Diagnostics preserve the
beginning and end of the log; import reports the fallback decision once.

The integration failures were:

* `b1506ce`: 24 passed, 1 failed. A stale print can now cancel before
  creating its destination directory. `f997ce1` created it earlier but
  `f9af723` then failed the independent cancellation-before-I/O case (24/1).
  `e81982c` restores late directory creation. The stale-output test starts
  with an empty folder and `remove_dir` still proves it contains no file.
* `1a72de7`: 25 desktop tests passed. The CLI failed one of 17 integration
  cases: two independently implemented summaries reported the same fallback.
  `814cf86` retains only the early aggregate with reasons. The cache guard
  adds the GUI-only quarantine regression at `0030401`.

Commands used `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1` as a prefix. Logs: `/tmp/opencode/core-stream-desktop.log`
and `/tmp/opencode/core-stream-restart{,2,3}.log`.

```sh
cargo test --locked -p rizzdaw --lib -- paged stretch::  # 25 passed at 1a72de7
# At 0030401:
cargo fmt --all -- --check
cargo test --locked -p rizzdaw-cli --lib --bins --test cli --test review  # 46 passed
cargo test --locked -p rizz-plugin-clap --test vst3 --test vst3_layout  # 9 + 11 passed
cargo clippy --locked -p rizzdaw -p rizzdaw-cli --all-targets --no-deps -- -D warnings
```

All listed final invocations exited 0. Includes production VST3 revalidation
after activation and suspension for changed parameter IDs (`ce99c95`).
[Cache quarantine](T-202-cache-guard-linux.md), [pre-state role checks](T-202-host-guard-linux.md)
and [eight-track demand priority](T-202-demand-linux.md) have individual
evidence. Remaining desktop review includes same-poll rebinds, detached
worker limits, Stop while priming, rate replacement, peak reuse and absolute
retry batches. Real device and native Windows coverage remain outstanding.

### Recheck and CLI documentation

`0030401`: `bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/dev/shm/core CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 xvfb-run -a bash scripts/check-linux.sh`
exited 1. Formatting, Clippy, deny and cleanroom exited 0. Workspace test
linking stopped with a linker bus error on `rizz-ui` test `shell`; the fault
stage failed to compile with OS error 28 (no space). Neither test stage
qualifies. Retained `/tmp/opencode/core-gate-0030401.log`, retired the unused
debug cache and selected a fresh target for the next run.

Using the copied `0030401` CLI, with `bash /tmp/opencode/rd-env` and
`cli=/tmp/opencode/q1-0030401/rizzdaw-cli`, these checks exited 0:

```sh
python3 -B scripts/check-mcp.py --cli "$cli"
"$cli" inspect "$copy/Night Market.rizz.json"
"$cli" review "$copy/Night Market.rizz.json" --revision 144fe8dadcb8aea626b3fa2f4c801c51ad24e2fa5f13506f335adb2841bc0903 --start 0 --end 3840 --track 5b23d5cd-5ee4-5a18-81be-a8968a04c103
```

`$copy` was a disposable copy of `examples/night-market`. The report matched
the inspected revision and used 512-frame blocks. MCP exercised the existing
stdio catalog, Link guards, loopback status/transport, analysis, file recipe
and reopen paths. Proposal and workshop review activation remain pending.
