# T-195 · Desktop gain A/B · Linux static handoff

## Independent review follow-up

Integrated base `5c80117` includes the shared renderer. Red fixture `5637a2c`,
desktop revision `514c8b9`. Awaiting integrated build and regression run.

- Preparing Link A/B stops take playback and cancels browser audio, including
  completed decodes awaiting collection. A new local take or browser preview
  discards A/B without deciding the request.
- Pending requests expire at the earlier of pairing expiry and the two-minute
  review cutoff. That absolute deadline bounds the worker and the comparison
  cursor. Even without UI polling, each leased audio buffer checks the monotonic
  clock and silences frames beyond the remaining budget. Audio already submitted
  to a device is subject to its buffering. Acceptance checks the same cutoff after
  player teardown and immediately before mutation.
- A/B requires at least two output channels, checked before measurement and again
  when opening playback. No stereo level match is promised through a mono fold.
- `PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check apps/rizzdaw/src/link.rs apps/rizzdaw/src/capture/comparison.rs apps/rizzdaw/src/app.rs` → 0.
- `git diff --check 5c80117` → 0 on the desktop changes.
- `tail -50 /tmp/opencode/core-a3-link.log` → 0. The **prior** integrator run
  reports 17 passed, 0 failed, 0 ignored, 283 filtered. It predates this revision.
  No Cargo compilation here by request (space). Rerun `cargo test --locked -p rizzdaw --lib`
  with filters `link::`, `capture::comparison::` and `app::library::tests::` separately.
  Hardware, endpoint changes and Windows remain unverified.

## Original static handoff

Base `985e87b`, red fixture `337ef35`, desktop candidate `7f967a4`.

With [CR-009](../changes/CR-009.md) proposals enabled, choose **Review gain →
Prepare full-mix A/B**. The UI rechecks the active pairing, pending receipt,
selection, generation, editability, transport and local availability before
starting work and while reviewing. It discards stale results and drops the
player on revocation. **Discard preview** cancels without deciding. Disconnect
and pair without proposals to disable. No preview verb or approval over Link.

The worker uses a pinned in-memory cache and the unsaved document at engine
rate, with a private `edit::apply` for B. Both passes request the same half-open
interval from clip onset through at most one bar. Limits: one worker per Link,
30 s cooperative deadline or earlier receipt expiry, ≤12 s excerpt, ≤300 s from
origin and ≤16M frames per pass including pre-roll, 8–96 kHz, plus L2 limits.
External slots including disabled ones are refused. The default-output comparison
player switches on one clock. Integrated LUFS matching trims down to the quieter
mix when both readings exist. Uncheck to compare original relative gain. Both
modes share any necessary attenuation within the pair for −1 dBFS sample-peak
headroom after rate conversion. Null audio is visual only.

### Static checks run on the original candidate

- `PATH="$HOME/.cargo/bin:$PATH" rustfmt --edition 2024 --check apps/rizzdaw/src/link.rs` → 0.
- `git diff --cached --check 985e87b` → 0 on the staged desktop candidate.
- `sha256sum apps/rizzdaw/src/link/tests.rs apps/rizzdaw/src/link/proposals/preview/tests.rs` → 0. Fixture source hashes, respectively:
  `84e88ed4e327e64e3381871fd44d615aefdd2daaad121ccef318e2c77fa844a7`,
  `43d97b5553a577b230f7335a3bb8f23ac401410fe6c2200763965be4a4fb62a4`.
- Inspected `rizz_engine::MediaCacheProvider` re-export and `From<MediaCache>`.
  Requires integrator's `rizzdaw_cli::audition::render` entry point. No stub.

### Pending verification at original handoff

No compilation, Clippy, tests (including red), runtime artifacts or listening
results. Build deferred by coordinator for storage and shared interface. After
integration run `cargo test --locked -p rizzdaw --lib link::` and the combined
gates. Fixtures cover real proposal round trips, rejection and undo, cancellation,
disabled external master, missing cache, matching and a 48 kHz two-track mix
with WAVs removed after import. Expected untrimmed B/A for one −3 dB edit:
`(1 + 10^(-3/20))/2 ≈ 0.8539729` over ticks `[960,1920)`. Verify default output,
null fallback, disconnect during playback, Windows and two-session listening
under the [combined journey](../parallel-core/verification.md). MCP is separate.
