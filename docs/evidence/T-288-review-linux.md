# T-288 · A9 saved-copy review · 2026-12-15

The [agent guide](../agent-guide.md), [MCP reference](../mcp.md) and
[CR-018](../changes/CR-018.md) describe the workflow. Code `3bc84e52`,
merged with the editor, browser, Dubstep and offline evaluation work in
`0609c773017b5a917d1c119b600771f5ef57ca84`, tree
`e7a5893f0eb440d6fe2137ea95b50458cdc82ec0`. Linux build
`nl1-studioexpand-0609c77301` used release CLI SHA-256
`33b5512ed35602eb0a9f2debc6463c1e6bb162a4d65fee60b55016a35b3ee952`.

## Verification

These stages passed. `$CLI` points to that build's absolute release path.

| Command | Observed result |
|---|---|
| `cargo fmt --all -- --check` | Clean |
| `cargo clippy --locked --workspace --all-targets -- -D warnings` | Clean |
| `RIZZ_TEST_CLI="$CLI" python3 -B tools/test_workshop_review.py` | 24 passed, no skips, including the real deadline child and stale advice after same-name replacement |
| `python3 -B scripts/check-mcp.py --cli "$CLI"` | Permission, confined WAVs, revision, master, post-fader track, critique and plan/apply/reopen passed over stdio |
| `python3 -B forge_mcp.py "$CLI" --presets` (integrator probe) | Forge discovery, rack motion, read-only plan, apply, no-clobber and reopen passed |
| `cargo test --locked --release -p rizzdaw-cli --test critique --test workshop_report --test style --no-fail-fast` | 5 critique, 7 workshop and 5 style passed; one standalone 32-bar Drop test ignored |

The enabled Forge case now compares the compatibility print inside the
authored bar. The critique control checks each copy's own byte revision.
The other workshop cases reject unknown or ambiguous taps, links, changed
unused sources, external devices even when bypassed, deep media paths and
ranges extending beyond the first declared arrangement. Stale advice cannot
be planned or applied to the replaced file. The complete critique golden
and stale-revision protections remain enabled.

The expanded batch also encountered a desktop timing failure and exhausted
temporary storage during later audio-writing tests. These results cover the
listed stages only. A full integrated preview gate and Windows filesystem
checks remain separate.

## Review scope

Independent follow-up led to explicit revision steps, an Answer-only
`5:6` listening example, and a CLI `--section Drop` example for the
standalone arrangement. The bridge has no section override. `a39a63ca`
clarifies `actions[].fields.roles` and the CLI's on-disk style lookup;
all 17 JSON examples parsed. `rizz_intents` still depends on A8. The
deadline test covers child termination; it does not demonstrate asynchronous
client cancellation or an atomic snapshot under concurrent writers.
