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

### Proposed authenticated transport (pending review)

Pairings with proposal access need a distinct version. Generate a new random
32-byte key in a private v2 pairing. Refuse v1 bearer authentication for
that pairing, including for status and transport. Never send the key on a
socket. Keep ordinary v1 pairings separate. Do not auto-retry or downgrade.

On one connection, send a fresh 32-byte client nonce. The desktop returns
a fresh 32-byte server nonce and a proof. Verify it before sending IDs or
arguments. Authenticate the exact request bytes and require a response tag
that also binds the request. The server consumes the challenge once, on
that connection only. Check permission, expiry and session epoch at dispatch
as in CR-009. Close and discard outstanding challenges on any error. Keep
the existing deadlines and 16 KiB aggregate limit in each direction; only
dispatch after the final request LF and client write EOF. No crypto work on
the audio thread.

Proposed MAC input: ASCII `rizzdaw.link.v2` followed by a zero byte, a
one-byte direction (`S` server proof, `C` request, `R` reply), then raw
client and server nonces in that order. Append the request for `C` and `R`,
then the reply for `R`. Each appended value starts with its length in bytes
as a big-endian u32. Use the original UTF-8 body without the framing LF;
never reserialize to verify. Use full HMAC-SHA-256 tags, fixed-length
constant-time comparisons, and fresh OS randomness. This authenticates the
exchange; it does not encrypt message bodies or protect a compromised profile.

**Decision requested** — versioned pairing and transport, plus review of
RustCrypto `hmac` and `sha2` (MIT OR Apache-2.0) for the desktop. The bridge
can use the Python standard library. Dependency selection and lockfile
updates require integrator review. References: [Python HMAC](https://docs.python.org/3/library/hmac.html),
[RustCrypto HMAC](https://docs.rs/hmac/latest/hmac/) and
[RFC 4231 vectors](https://www.rfc-editor.org/rfc/rfc4231#section-4).

**Affected crates and tasks** — T-195 desktop Link worker, pairing, bridge
and smoke test, scripts/rizz-mcp.py and scripts/check-mcp.py. Prototype under
tools/ pending script integration.

**Compatibility impact** — opt-in launch flag and a fresh pairing. Existing
v1 clients retain the legacy catalog for v1 sessions. Disconnect and restart
without the flag to restore it. Never convert a proposal pairing to v1.

**Checks to rerun** — proposal loopback tests, old bridge smoke, actual
desktop pairing with local acceptance, duplicate receipt, stale generation,
revoked permissions and disabled tools; Linux and Windows gates.
