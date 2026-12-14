# T-202 · M2 paged CLI export review (Linux)

Branch `task/T-202-paged-cli`, base `18a4a77`, regression tests `5615b7d`.
Scope: CR-008, R-MEDIA-02 and R-ENG-06, export worker only.

## Reproduction

The original opt-in fallback trusted project geometry for sizing and used
ordinary import, which hashes and decodes via different opens. With matching
hashes, the real CLI published mixes for understated length, an out-of-clip
NaN and a three-channel source with a dropped-channel warning. The truncated
RIFF fixture was already refused by the old decoder; that red assertion was
about the diagnostic, not evidence of publication.

## Correction and limits

`RIZZ_PAGED_EXPORT=1` still scans same-rate sources for pages. Check the
scanned channels, native rate and frame count against the project as well as
the saved hash. For short or rate-converted WAV, read exactly the bounded file
length, check EOF and hash that snapshot. Only that byte slice reaches the
header check and decoder. Check complete sample geometry, all native samples,
and the exact converted shape and finiteness before cache insertion. This
binds audio to saved content even if a path changes after capture. It does
not monitor subsequent edits to an already captured resident source.

Fallback accepts canonical RIFF fmt + data, mono/stereo full-width PCM16/24/32
and Float32, 8–384 kHz. Unsupported layouts, codecs and unverifiable inputs
fail explicitly. Unset the variable for the ordinary resident importer.

The 256 MiB fallback **buffer** budget cumulatively charges actual file bytes
before capture, native planar f32 and, for conversion, twice the rounded-up
output PCM (including a possible copy during boxing). Serial imports share
an 8 MiB scratch reserve. At most 48× conversion, two channels, 1,024-frame
chunks and the current 256-tap/256-phase sinc filter bound temporary table,
delay and chunk storage. Revisit that reserve if resampling changes. This
is conservative even for freed inputs; it is not an RSS cap for the worker,
page indexes, peaks, plugin allocations or engine scratch.

`RenderArgs` at this revision has no dedicated diagnostic path. The worker
emits a single fallback summary on stderr before load warnings and plugin
initialization, so it reaches the supervisor's first 16 KiB of `render.log`.
No additional file protocol or supervisor changes here.

## Checks

From `rizzdaw-wt/arch-M2-cli`, prefix each Cargo command below with
`bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1`.

```sh
cargo test --locked -p rizzdaw-cli --test cli paged_  # red: exit 101, 4 failed, 1 passed; green: 5 passed
cargo test --locked -p rizzdaw-cli --test cli         # 17 passed including added short case
cargo test --locked -p rizzdaw-cli --bin rizzdaw-cli project::fallback  # 1 passed, cumulative budget
cargo clippy --locked -p rizzdaw-cli --bin rizzdaw-cli --test cli --no-deps -- -D warnings  # exit 0
cargo fmt -p rizzdaw-cli -- --check  # exit 0
git diff --cached --check  # exit 0
```

Complete WAV byte comparisons against ordinary resident output: 48 kHz
pages at 64, 256, 480, 512 and 4096 frames per block, 44.1 kHz conversion,
and an 8,192-frame same-rate short fallback. The refusal cases check status
4 and absence of a published mix and staging directory. Cargo emitted existing
unused workspace dependency warnings. No Windows gate (`powershell` absent),
hardware, live playback, RSS measurement or concurrent replacement test.
