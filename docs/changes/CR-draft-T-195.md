# T-195 · Agent Link proposal bridge activation

**Status** — Draft, 2026-12-14. Activation blocked on peer authentication and
integrator script wiring. Use synthetic loopback pairings only in prototype tests.

**Review blocker** — Checking a private pairing file is insufficient to prove
the identity of a listener on a reused loopback port. A stale file can survive
desktop shutdown. Require proof of desktop identity on the same connection
before sending a reusable credential, and test expired, replaced and orphaned
pairings before enabling the new tools. Removing a file at shutdown alone
would not cover crashes or races. Re-review legacy Link separately.

**Reason** — [A3](../parallel-core/agent.md) exposes [CR-009](CR-009.md) to
an MCP client with separate local permission and operation IDs. Preserve
R-DOC-01/02, R-RT-01 and the existing pairing, workshop and transport limits.

**Old behaviour** — `scripts/rizz-mcp.py` advertises status with a pairing
and optional playback controls. File writes are a separate launch permission.

**New behaviour** — Require both `--live-session` and `--allow-proposals`.
Negotiate once at startup; advertise selection, propose and receipt only on
success. Pin the pairing and epoch. Recheck the private pairing file on every
call. Reject unknown arguments, operation-ID mismatch and stale epochs; no
automatic retries. Neither transport nor write access grants this capability.
The musician alone approves the edit at the desktop. Never relay a peer
message or token. Use the MCP [2025-06-18 tools rules](https://modelcontextprotocol.io/specification/2025-06-18/server/tools)
for discovery, annotations, validation and structured errors.

**Affected crates and tasks** — T-195 bridge and smoke test, scripts/rizz-mcp.py
and scripts/check-mcp.py. Prototype under tools/ pending script integration.

**Compatibility impact** — opt-in launch flag; no old client or pairing-file
change. Restart without the flag to restore the earlier catalog.

**Checks to rerun** — proposal loopback tests, old bridge smoke, actual
desktop pairing with local acceptance, duplicate receipt, stale generation,
revoked permissions and disabled tools; Linux and Windows gates.
