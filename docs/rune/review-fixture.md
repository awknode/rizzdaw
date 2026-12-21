# Offline clip gain review · R-11

The [Rune example](../../experimental/rune/src/bin/review.rs) asks one question:
can a musician tell an old decision from the **current** gain after undo?
It starts idle. Choose **Start example** to review an absolute change from
−2 to −3 dB on the whole of example clip 07, track 02, bars 5–8.
**New example** starts a separate run after a decision, conflict or timeout.

This is a window-local model of [CR-009](../changes/CR-009.md) decisions.
Redaction is by construction: the fixture has only synthetic numbers and
fixed UI copy. It never imports project names, paths, opaque IDs, peer text,
credentials, plugin state or media. It has no authentication, pairing, socket,
agent bridge, audition, editor, save or engine path. An applied receipt describes
only the example revision; it makes no claim about audio adoption.

The [v2-only policy](../changes/CR-draft-T-195.md) still applies to any real
proposal: a fresh pairing, mutual proof, separate permissions and authenticated
negotiation, with no v1 fallback or remote approval. This example cannot be
connected to a session. It does not simulate pairing expiry, multiple pending
proposals or a receipt store across runs.

## Try the states

After integration, from the repository root:

```sh
cargo run --manifest-path experimental/rune/Cargo.toml --bin review
cargo run --manifest-path experimental/rune/Cargo.toml --bin review -- --scene stale --snap review-stale.png
```

Start a fresh example for each row. The last column names Rune snapshot scenes.

| Action | Expected result | Scene |
|---|---|---|
| Start | Pending at revision 42. The 120-second countdown runs on Rune's logical clock. | `pending` |
| Reject example | Rejected at −2 dB, revision 42. | `rejected` |
| Expire now, or wait 120 seconds | Expired. A decision at the deadline is too late even without a timer wake. | `expired` |
| Simulate edit | Local −4 dB at revision 43 conflicts with expected revision 42. | `conflict` |
| Simulate edit → Undo example | −2 dB again, now revision 44. Stale; no rebase. | `stale` |
| Accept example | Applied once, −3 dB at revision 43. | `applied` |
| Accept example → Undo example → Check duplicate | Current −2 dB at revision 44, still applied at 43. No replay. | `duplicate` |

**Check duplicate** keeps the same receipt and deadline. **Check ID conflict**
tries a different value (−6 dB) for that same example and is refused. A new
run discards the previous receipt and ignores callbacks from its old controls.

Check Tab and Shift+Tab order, visible focus, Space and Enter activation, and
disabled decisions after expiry. Verify that the two status messages are read
without announcing every timer tick. Check wrapping and scrolling at 420 points
wide, 100% and 150% scale, and system reduced motion. The view uses the
[Precision tokens](design-system.md).

## Model checks without a Rune build

```sh
sed -n '/^mod model {/,$p' experimental/rune/src/bin/review.rs | rustc --edition 2024 --test -Dwarnings -o /tmp/opencode/r11-model -
/tmp/opencode/r11-model
rustfmt --edition 2024 --check experimental/rune/src/bin/review.rs
```

These check transitions and formatting only. Building the integrated binary,
running its scenes and inspecting keyboard and screen-reader behavior are
separate integration checks.
