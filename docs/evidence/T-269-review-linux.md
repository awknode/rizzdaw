# T-269 · Unified Files browser · Linux review

Task `159aa78528dc71b2fd177e0364bf962324b24094` was integrated at
`6439973b`. `nl1-browserbounds-b0b0121089` checked Git tree
`9b45f1fd3d849363ce55bb31212f6520132c2285` from a clean archive using
disk-backed temporary storage. Its application and media code also appear
in `2bfe9c07`. The following ran under Xvfb:

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo clippy --locked -p rizz-media -p rizzdaw --all-targets -- -D warnings` | Passed |
| `cargo test --locked -p rizz-media --no-fail-fast` | 51 passed |
| `cargo test --locked -p rizzdaw --lib -- app::library --test-threads=1` | 46 passed |

Zero failures or ignored tests. The [earlier host run](T-284-review-linux.md)
also covers narrow results, stable sort, combined filters, empty-slot
targets, lane-versus-slot drag, and the interaction with unsaved Forge edits.
The host test groups overlap with this run.

- Space auditions a kit; Enter loads it into Drums with beat Undo. Style
  preview, creation and cancellation have separate outcomes. Neither type
  can create an effect or a lane drop.
- MIDI Enter, lane drop and **+** have distinct destinations. Escape,
  competing imports, pending rack changes and stale completion prevent
  unintended publication. A blocked Forge draft cannot enter Recent.
- The browser promotes a successful action or preview. Palette project
  opens leave the 64 sound-history slots alone, including through a dirty
  project confirmation. Favorites survive undo.
- Keyed audition follows the selected tonic. A changed tonic invalidates
  stale audio. Long one-shots retain a six-second prefix. Loops over 24 s,
  unsafe float samples and incomplete loops with reliable WAV or FLAC
  lengths are refused. Import retains the original audio.

See [preview limits](../inspire-browser.md#audio-preview-limits). The PCM
cap applies to retained samples; decoder scratch space is additional.
Truncation may be undetectable when the container has no reliable length.
Native device playback and keyboard focus at mixed display scales still
need [Windows verification](../handoff/next-level-nl1-windows.md).

## Sampler Recent acknowledgment · `fd3ec986` · 2026-12-16

Windows [reported an intermittent failure in isolation](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7785369952).
The Sampler panel can install a decoded file after the app drains browser
receipts but before Studio publishes its draft. Checking Recent as soon as
the draft is ready can therefore miss the receipt. The test now drives one
more frame for both origins. A Files drag still adds exactly one path;
an OS drop over the floating Sampler still adds none. Replacement, track
count and media assertions stay in force.

`git merge-tree --write-tree 5cb2f0dc fd3ec986` produced
`8c8452d5774832f6d8ae1a7e10d8b0c16b7b0736`. The only delta from the
published preview is four lines in `apps/rizzdaw/src/app/sample_drop/tests.rs`.
The initial build was deferred before compilation at 9.5 GiB free.
`nl1-drop-ack-fd3ec98671-admit` ran the same commands under Xvfb:

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo test --locked -p rizzdaw --lib -- app::sample_drop::tests::docked_files_drag_and_replace_guard --exact --test-threads=1` | 5/5 separate runs |
| `cargo test --locked -p rizzdaw --lib -- app::sample_drop::tests:: --test-threads=1` | 2/2, both origins |
| `cargo clippy --locked -p rizzdaw --lib --tests -- -D warnings` | Passed |

All seven Cargo test/lint invocations reported the same four unused
workspace dependencies as the verified preview: `anyhow`, `clap-sys`,
`raw-window-handle`, `realfft`. [Native confirmation requested](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7786851271).
Results SHA-256 `c0b94579f4c60641868e276604326c33da55b4c5e5d2553cf568284a7dac098a`;
audit `00bd57b6d7a864d9b182513b748776943e66780a33f708c8797997cea3d39888`.

[Windows confirmed the same merge tree](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7787118635)
with five separate zero exits for the exact docked test and two passes in
the grouped run. The earlier, isolated pre-fix failure remains recorded even
though the 435-test parallel configuration passed. The Windows report is
archived under SHA-256 `58e15ec2a9a4ff14bd94668d8ff96d18e4780a794cbf890f27f9d517582b44c8`.
The native log remains on the Windows host at `C:\tmp\nl-q2-logs\sampler-confirm.log`.
