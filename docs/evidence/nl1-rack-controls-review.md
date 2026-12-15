# U5 · device controls and rack macros

Independent host review of `2a57f7e` and `7b0040c` on `5b3f25d`.

- The generic device paths and the compact EQ strip use descriptor-aware
  controls. The [original EQ omission](nl1-profile-review.md) and the
  [Shift transition](nl1-snapshot-review.md) have regression coverage.
- Each macro reads the applied plan by track and macro index. The UI
  ignores disabled or unavailable stages, and uses only the first bound
  consumer per macro. An inverted mapping or additional layer cannot
  multiply the range. Direct insert readouts skip rack bindings. The new
  display metadata is prepared during binding and read on the UI thread.
- One bipolar route at 0.375 and one negative unipolar route at −0.125
  produce offsets −0.5 to +0.375. With a base of 0.75 the clamped interval
  must be 0.25 to 1. The compiled test checks all three values, the seven
  unbound controls and a different owner. The knob edits a separate draft.
- `7b0040c` installs the production theme in the interaction harness. The
  original Ctrl-click, `37.5%` entry, 0.375 result and Home reset assertions
  ran successfully. No production gesture logic changed in that correction.

`cargo test --locked --workspace --no-fail-fast` on `5b3f25d` reported
the following individual tests as passed in `workspace.log`:

```text
widgets::units::tests::strict_units
widgets::units::tests::divisions_follow_each_devices_order
widgets::knob::ergonomics::double_click_resets_to_declared_default
widgets::knob::ergonomics::fine_drag_is_one_tenth
views::devices::param_knob::tests::parameter_wheel_and_reset_each_commit_once
views::devices::param_knob::tests::typed_frequency_ignores_wheel_and_commits_once
views::devices::equalizer::tests::band_knobs_report_travel_and_honor_exact_entry_and_reset
views::devices::equalizer::tests::live_master_spectrum_and_drag_emit_expected_actions
session::rack::controls::rack_macro_exact_percentage_and_reset_are_draft_edits
session::rack::tests::rack_macro_travel_uses_bound_routes_once_per_owner
session::rack::tests::one_edit_undo_redo_reopen_and_clear_keep_siblings
```

The shared controls, direct built-in path, EQ and rack controls are clear
for U5. M3 owns the recorded macro base. V10 will consume the shared
controls for the Forge editor. Native scale and pointer checks are in the
[Windows worksheet](../handoff/next-level-nl1-windows.md).

I did not access forbidden sources (§0.2).
