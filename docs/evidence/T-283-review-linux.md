# T-283 · M4 desktop Forge automation

Lead implementation, Studio review of `0045061`, lead corrections through
`54e29eaa3adf1ad15e893e7e3f9ee4e618a52b21`. `nl1-forgelanes-54e1474864`
passed **108 tests, 0 failed, 2 ignored**. Formatting and strict Clippy
passed. The two ignored Flow journeys require the plugin matrix or host
binaries. Windows file sharing and hardware playback still need native QA.

```sh
cargo fmt --check
cargo test --locked -p rizzdaw --lib -- session::lanes session::rack project::forge audio::forge app::trusted --test-threads=1
cargo test --locked -p rizzdaw-cli --test agent --test forge --test forge_host --no-fail-fast
cargo test --locked -p rizz-engine --test forge_print --test forge_wobble --test rt_safety --test transport --test routing_time --no-fail-fast
cargo test --locked -p rizz-ui --lib -- model::controller
cargo clippy --locked -p rizzdaw -p rizz-ui -p rizz-engine -p rizzdaw-cli --all-targets -- -D warnings
```

* The reviewer found a missing test trait import and a discrepancy between
  the slider's displayed value and Add. With a 20 Hz base, the real editor
  now inserts a held 9,000 Hz value, leaves the same point alone, honors an
  explicit 800 Hz edit and inserts 1,200 Hz halfway between 600 and 1,800.
  An earlier recheck found an unnamed picker. The final test keeps the
  accessibility check on. Track numbers distinguish duplicate names.
* Only seven continuous keys can be selected; last touch checks the track,
  device and control. The cutoff lane and printed media enter one undo
  entry. Undo/redo, trusted reopen, compatibility reopen and live stereo
  blocks compared with the offline renderer passed.
* The worker holds verified input and output handles. A replaced file,
  project switch, path change, intervening edit or undo invalidates the
  result. Staged audio is evicted from the original cache on cancellation
  or shutdown. The Unix substitution test left the replacement intact.
  There remains a filesystem race between the final path metadata check
  and removal; the test covers substitution **before** that check.
* `d68ffea1` explicitly transfers the new CLI print from its receipt to
  the batch rollback directory. The CLI plan/apply/reopen tests passed.

No dependency or core contract changes. I did not access forbidden sources (§0.2).
