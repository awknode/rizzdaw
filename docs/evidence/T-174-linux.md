# T-174 · Stretch · Linux builder evidence

Implementation `7f0b588` on `task/T-174-stretch`. The host embeds
`Session::stretch_ui`. See [the workflow and limits](../stretch.md).

## Design and licensing

- Background reading: Driedger & Müller, [A Review of Time-Scale Modification
  of Music Signals](https://doi.org/10.3390/app6020057), especially waveform
  similarity, transient skipping/doubling and pitch shifting. The repository's
  existing stereo-linked overlap-add implementation was moved into
  `rizz-media` and extended. Each warp segment uses absolute analysis
  positions, a shared coarse/fine overlap-error search across channels and
  a pinned tail blend before the next segment. Equal-length segments copy
  exactly. Pitch changes use a fixed speed of `2^(total_cents/1200)` via the
  existing delay-compensated [sinc converter](https://docs.rs/rubato/5.1.0/rubato/),
  then overlap-add fits the independent target frame count.
- The estimator examines up to 30 seconds. Positive RMS changes in roughly
  5 ms blocks feed a bounded autocorrelation search (about 60–200 BPM).
  Up to 24 quarter-second Hann windows feed a Goertzel bank (MIDI 36–83),
  folded to chroma and scored against major/minor triads. Channel powers
  combine without cancelling opposite polarities. These heuristics favor
  steady pulses and simple harmony; no corpus accuracy claim.
- New work is original Rust. No third-party implementation, audio asset,
  template data or new dependency imported. Local package manifests list
  rubato 5.1.0 as MIT OR Apache-2.0 and hound 3.5.1 as Apache-2.0. Existing
  managed print/import, unpublished-file cleanup and default-device audition
  are reused. No new code enters the engine callback or project schema.

## Checks run

Linux sparse worktree with the integrator's existing local manifest patch:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/n174 CARGO_BUILD_JOBS=1 cargo test -p rizz-media
bash /tmp/opencode/rd-env rustfmt --edition 2024 --check crates/rizz-media/src/lib.rs apps/rizzdaw/src/media.rs apps/rizzdaw/src/session.rs
git diff --cached --check
```

All exited 0. Media: 10 unit tests, 23 integration tests, 0 doctests;
four unused workspace dependency warnings. The dedicated target was removed.
The media suite checks independent pitch/duration including cents (440 Hz
fixture, <3 Hz tolerance), anti-phase stereo, exact marker attacks, trim
isolation, reverse, bad ranges, non-finite samples, 120 BPM clicks, major and
minor triads and silent abstention.

Desktop tests added for advanced print/preview parity, undo and rejection of
protected fields were **not run here**. Desktop compilation, integration of
the panel, clippy, full repository and Windows gates, listening tests and
physical-device checks remain with integration. Suggested manual check:
preview a trimmed stereo loop, switch selection while rendering, then print,
undo, redo, save and reopen. Verify the dry preview stops, the source bytes
stay unchanged and the printed trim is still playable after reopen.
