# T-159 · capture startup observability (requires Windows verification)

The pre-fix inventory is [T-158](T-158-cpal-review.md). At the first 100 ms of
delivered frames, the old gate could hide genuine loss. A discontinuity with
an observed forward jump from the preceding packet's expected end now follows
the normal Xrun path immediately. The test uses device frames, not QPC time.
`TIMESTAMP_ERROR` invalidates that packet's position, including for the next
comparison. On restart both position history and the delivered counter reset.
After the window even a zero-position flag is reported. Ambiguous startup
flags increment a relaxed process-lifetime counter. It is read in Record's
input settings and live status, including monitor-only starts. It is neither
a lost-frame estimate nor a per-take counter. No new logging, locks or
allocation on the callback; normal Xrun delivery still uses CPAL's existing
error path. A driver omitting flags, an invalid clock, or actual loss before
the first observable packet can't be reconstructed from these fields alone.

Linux commands (Cargo and rustc via `bash /tmp/opencode/rd-env`):

```sh
rustc --edition=2021 --test vendor/cpal/src/capture_start.rs -o /tmp/opencode/f159-policy
/tmp/opencode/f159-policy
CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=1 cargo check --locked -p cpal --target x86_64-pc-windows-msvc
python3 tools/check-cpal.py
python3 tools/check-cpal.py --crate /tmp/opencode/f158.crate
git diff --check
```

All exited 0: one policy test; MSVC target **type check only**; 75 pristine
and seven pinned files. No native execution. Separately verify a slow and
a fast endpoint, restart counters, true packet loss inside and outside the
window, loaded recording, strict mode, diagnostics visibility, teardown,
device invalidation and a wired alignment reference. See also T-158's
independent findings. Follow-up: repeated the cross-check after introducing
shared RAII ownership of the command event. The last owner closes it after
the last wait/signal, including failed construction and self-drop. Verify
with Get-Process HandleCount under repeated rejected opens. This addresses
the command-event part of findings 4/5 only; other teardown risks remain.
