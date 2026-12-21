# Independent static review at 19963bd

**5b58e02 — accept.** `prepare_renderer` advances the generation inside
exclusive access before `stream.play`, even when rate and block match.
`ensure_null` does the same before starting a new null driver. This covers
failed opens and automatic restarts without waiting for UI event delivery.
The desktop invalidates the seek epoch, leaving queued plan retirement to
the consumer. No callback-side work was added. A callback already committed
before the exclusive handoff can legitimately win. Other renderers inherit
a no-op; format preparation retains its old conditions. The fault regression
renders the replacement before polling Audio and checks both pin and pan.

**d093666 — accept.** Both drag speeds now apply relative displacement
to the current parameter. Zero movement on Shift release emits no edit;
vertical movement only affects modes using gain. The test injects modifier
events rather than writing the removed RawInput field.

**c689985 — accept the test change.** The pattern is now the only patch
edit. Explicit lengths prevent truncated range comparisons passing via zip.
Missing rates, wrong divisions and >3% errors still fail after collecting
diagnostics for both tempos. This is a test review, not a release run.

I did not access forbidden sources (§0.2).
