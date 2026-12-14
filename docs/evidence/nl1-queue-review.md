# NL1 queue · independent static review

Detached base `74d6e9f`. Inspected frozen objects with `git show`, `git diff`
and `git grep`, plus the supplied screenshot. No builds or test execution.
Test descriptions below are source observations, not run results.

## B5 · 9957a70..712e143 — accept both fixes

`agent/edit/route.rs` now validates finite f64 levels and timings before
narrowing. With `send:null, send_db:-3`, removing A leaves B's target, pre
tap and −6 dB intact; −3 becomes the idle level. The v2 writer cannot lower
a remaining send with nondefault idle level to v1. `route_v2.rs` checks the
persisted sibling and idle value, plus just-outside send, duck, attack and
release bounds with exact errors and no publication. A parsed device UUID
now matches only a local slot ID; non-ID type/name selection retains the
uniqueness check. Add a missing-ID versus UUID-shaped plugin-name regression
before hosted keys. No remaining blocker in this delta.

## M7 hosts · bea98bc, 642a3a6 — accept scoped integration

The LFO wire shape keeps transport retrigger and canonical sync required.
Optional `pattern` is closed, defaults to reset, accepts continuous, and
requires 1–32 closed length/rate pairs. Only rate accepts `hold`. Schema and
parser agree; bad counts, mode, unknown keys and noncanonical divisions fail
with field paths. Forge rejects patterned free Hz and global nontransport
origins. Missing patterns retain the old readout.

Parsing, allocation and hashing occur during preparation. Per-frame calls
borrow the compiled pattern, scan bounded prefixes and pass absolute frames
to V4. Forge evaluates global lanes once and local lanes with the voice's
note tick. No new callback allocation, release, lock or I/O found. Track
history remains bounded by `MAX_LAG + 1`; `transfer_matching` compares the
full source including pattern contents before reusing history. Forge hashes
lane, mode, count, lengths, rates and holds; incompatible templates chase
instead of swapping stale state. Guarded tests inspect the 6856/6857 edge,
hold, changed rate, matching transfer and a manually anchored note. Useful
follow-up: exercise a real note event and a delayed track read across a
mode-only edit. Scope excludes detector evidence, Forge registry and A7.

## W1 · b1f42e2..7b4c632 and dd77902 — accept scoped fixes

The modal test measures the focused child's Master volume bounds through
AccessKit and checks the same target for both gestures. It asserts blocked
undo, playback and gain changes, then proves the unlocked keys work, the
drag lowers gain, adds one undo entry and can be undone. This rules out a
missed drag satisfying both cases. Initial keys arrive on the first error
frame; the pointer gesture follows it.

`dialogs.rs` reserves content height, keeps header and close outside the
scroll area and switches to one column below 650 points of list width.
In `shell-images-dd77902f1f/t15_shortcuts_1280x720.new.png` both columns,
the mixer shortcut, final Zoom to Fit and Developer Overlay rows, and close
control are legible inside the panel. Narrow scrolling and native Windows
focus/geometry remain unverified by this image.

## K7 · 86ac9ff — request changes

1. **Overlapping same-key pickup.** In `compose.rs`, `reese` + `build`,
   root 60, degree 1, swing 0: both the sustain and pickup use `r - 12`
   before the build octave shift. Key 60 sounds over [0,3456) and again
   over [3360,3792), overlapping by 96 ticks. End the sustain before the
   pickup or use a genuinely different octave. Assert disjoint same-key
   spans at zero swing; the section sweep uses swing 60, hiding this case.
2. **64 bars is generator-only at this pin.** CLI schema advertises 64,
   but `crates/rizz-engine/src/synth.rs:81` rejects patterns above 16.
   `studio.rs:220–226` correctly requires an existing matching length, so
   increasing a short pattern cannot exercise this path. Coordinate host
   admission and test a matching 17/64-bar project through edit and replay,
   plus rejection of a request longer than the existing pattern.

Seven styles and all K1 modes are present; octave arithmetic preserves scale
membership. Seed defaults to zero and affects velocity. Seed-1 one-bar
goldens cover all seven styles; the scale sweep checks pitch and duration.
808 uses long gates; no slide field in this pin's four-field synth notes.

I did not access forbidden sources (§0.2).
