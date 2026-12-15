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
