# Round 8 • independent musician source checkpoint

**Closed — owner accepted [Baba's independent report](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7913404410).** The instructions below preserve the original plan, not the final arrangement. Actual *Salt on the Lens*: 80 bars at 96 BPM (200 s), five live Forge parts, 945 MIDI notes placed/saved/reopened, a 76-bar four-variation Drum Rack (1,088 hits), one fixed 8 s audio clip and six automation points. Master and seven aligned stereo Float32 stems at 48 kHz (9,600,000 frames each) rendered in 14.14 s. No clipped samples, −7.39 dBFS peak, −23.9 LUFS; maximum absolute master vs gain-adjusted stem sum difference 3.199e−08. No crashes. Silent Linux, no monitored listening claim. 87.5/100 versus 72.5; daily-driver YES within that exercise. The corrupt-preset warning was not rerun, and drum edits left ten extra WAVs; both axes remain partial.

**[Post-assessment custody and polish](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7917305062):** Corrupt custom preset handling passed separately without rescoring. Of ten drum WAVs, six are active; four are retained in the media table without a timeline or backup clip reference, alongside eleven unreferenced Pattern WAVs. Preserve all files. Defer media pruning and the Notes grid/octave reset (S3), internal title retention after Save As (S4), and single-click multitrack MIDI export to the next cycle. The private inventory distinguishes the native WAVs from derived Type-1 MIDI and 320 kbps MP3. Do not publish the project, recording, captures or handoff information.

**Single designated source:** `task/rune-r8-integration` commit `05c1b29b8f28283f3b5de97799b96e2beb0df102`, tree `8f541256ad5d654e4b570472d30a4d1eb2eac10f`. This is the full song exercise. Do not follow a moving release branch or import later fixes into the assessment. Production build receipt is separate from source designation. Verify the build and first launch before starting the clock. If either fails, preserve the first diagnostic and stop; do not score a substitute build.

## Private golden regression fixture · retained

[RC1 comparison and separate relocation passed](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7920564521). Preserve the original project, 62 media files, patch identities, reference master and seven stems, inventory, diary, R8 binaries and original score read-only on the authorized machine. Retain the verified collected copy separately: the original imported PCM was absolute-only. Keep the harness and its private evidence with the fixture. Future authorized comparisons use disposable copies only. No fixture files, transfer links or private hashes belong in the repository, candidate ZIP or website. The exercise is complete; the reproduction instructions below are historical.

## Reproduce from source

Use a new full checkout (not a sparse tree), Git, Python 3, Rust 1.100.1 and the host dependencies in `docs/linux-development.md`. Keep examples available. The root and `experimental/rune` have separate lockfiles. Rune is pinned to `be411453add75cc6c9fae62d627a54d7a4e9a8a3`. The old manifest version is expected on the exercise build; identify it by the commit, tree and locally recorded binary hash. The package version will change separately.

```bash
git clone --single-branch --branch task/rune-r8-integration https://github.com/mojomast/rizzdaw.git r8-music
cd r8-music
git checkout --detach 05c1b29b8f28283f3b5de97799b96e2beb0df102
git rev-parse HEAD 'HEAD^{tree}'
git status --porcelain
```

Require the pair above and clean status. Linux: use an existing admitted build if it matches. Otherwise the private build slot removes its temporary target on exit; preserve only the two binaries in a fresh private folder **outside** the checkout. Allow room above the 11 GiB admission threshold for the retained copies and project. The following invocation runs from the repository root.

```bash
export PATH="$HOME/.cargo/bin:$PATH"
export R8_BIN="$(mktemp -d "$HOME/r8-music-bin.XXXXXXXX")"
python3 -B docs/next-level/build_slot.py bash -eu -c '
  test -n "$R8_BIN"
  cargo build --locked --release --manifest-path experimental/rune/Cargo.toml --bin studio
  cargo build --locked --release -p rizzdaw-cli
  install -m 700 "$CARGO_TARGET_DIR/release/studio" "$CARGO_TARGET_DIR/release/rizzdaw-cli" "$R8_BIN/"
'
sha256sum "$R8_BIN/studio" "$R8_BIN/rizzdaw-cli"
RIZZ_AUDIO=0 "$R8_BIN/studio"
```

Use `RIZZ_AUDIO=1` instead only on a monitored host with working audio. On a silent host record the limitation explicitly. Windows independent build from the same root: `cargo build --locked --release --manifest-path experimental/rune/Cargo.toml --bin studio` and `cargo build --locked --release -p rizzdaw-cli`. With default Cargo targets the programs are `experimental/rune/target/release/studio.exe` and `target/release/rizzdaw-cli.exe`. Use a fresh profile. No changes to system configuration. No public uploads of builds or production assets.

## Exercise and stop rules

1. Start Empty. Produce the prepared original 80-bar, 3:12 piece with nine tracks and seven original Forge patches via native GUI only. Work through arrangement development, performance, drums, automation, mixer, editing, guarded save, clean relaunch, verification and native Mix + stems. Record actual deviations rather than repairing counts externally.
2. Independently test the three corrected paths on disposable GUI projects. At 120→140→96, four and one musical bars at 48 kHz occupy 480000 and 120000 frames at 96 BPM. Preserve real short-PCM warnings and compare Studio to read-only `validate`, `info`, `inspect`, `overview` on a closed save. A four-second fixed clip remains 192000 frames with 250/500 ms fades. For replacement check generated vs confirmed titles, legacy titles, user patches, one Undo and reopen. Ctrl+I must allow Files/path entry without a Linux portal; verify missing path, retry and cancellation during decode.
3. Prior result: 18 intended, 12+5 stored, 17 reopened, 14 distinct onset beats. F4 from tick 13440 to 15360 lost 960 requested ticks and **zero** events from that gesture. Unknown unmatched intention. Count each pitch at a shared onset individually. Match intent ID, clip, pitch, absolute tick, duplicate ordinal, requested and stored duration, gesture and before/after count. Separate carry-ins, selection, refusal, Undo and paste. Preserve the first discrepancy before correction. Never infer the original gesture from a fresh trial.
4. Log wall/active time, time to first response vs heard sound, friction and lost minutes, RSS/CPU/free space, rate/buffer/device, stalls and underruns, export seconds, stem alignment, peaks, clipped samples, tail and reprint parity. Inspect immutable copies only. Distinguish objective results from monitored musical judgment.
5. Preserve the GUI-only attempt before any assistance. Report blockers, native alternatives and any derivative conversion separately. A failed native stage is not a pass through another tool. Keep the project, referenced media, lossless master, MP3, MIDI, stems, patches, diary, checksums and verdict private. Use only approved private transfer; audio exclusively to the verified owner device. Report text-only results.

Score using the existing rubric: keyboard/editing 10, custom bank 15, tempo 15, automation 15, drums 10, live consistency 10, export 15, portability 10. Unobserved categories remain unscored. Also report whether the music benefits from the arrangement, expressive patch changes and mix, with listening conditions.

**Limits:** R8 uses the pre-release device defaults and earlier recovery shell. The release branch separately reconciles those paths. Legacy unmarked track titles are intentionally conservative. External plugin chains can prevent stems; use native devices. No demonstrated physical polyphony guarantee or new time-stretch/freeze capability. One end-to-end assessment; targeted integration deltas only afterwards.
