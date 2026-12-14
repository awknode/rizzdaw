# T-195 · Agent Link proposal bridge activation

**Status** — The owner approved the v2-only proposal boundary on 2026-12-14:
fresh keys, mutual proof on each connection, no v1 fallback and re-pairing
for prototype users. `74427c5` restricts production v1 to status and optional
playback. The remaining v2 implementation is a draft pending integrator
dependency and script review, native permission checks and interoperability
tests. Use synthetic loopback pairings only in prototype tests.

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

### Version boundary and session lifetime

The owner decision supersedes CR-009's bearer transport for proposals. Keep its
selection, intent, local decision and receipt semantics. The existing v1
proposal prototype is for isolated tests only. A v1 pairing must then reject
proposal verbs even when addressed directly. Pairing choice is local.

| Pairing | Live status | Transport | Selection, proposal and receipt |
|---|---|---|---|
| v1 | Existing `--live-session` | Both playback permissions | Deny |
| v2 | Authenticated `--live-session` | Authenticated and both playback permissions | Require local permission, `--allow-proposals`, successful authenticated negotiation and the current epoch |

Check the same matrix at discovery and invocation. `--allow-write` grants no
Link authority. A v2 launch without the proposal flag does not negotiate or
advertise those tools. Neither version exposes approval. A new pairing gets
a fresh key and epoch. Disconnect, project replacement, path or editor epoch
change, worker termination or 30 minutes on the desktop monotonic clock ends
the session. Check again after local input at UI dispatch and before applying
an edit. Review and audition end at the earlier of 120 seconds after proposal
or pairing expiry. Terminal session failure revokes the bridge catalog and
pending calls; never renegotiate in place.

### Proposed v2 framing

The v2 private file is exactly `{"version":2,"port":P,"key":"K"}` plus LF,
where P is an integer 1024–65535 and K is 64 lowercase hexadecimal digits.
Use a fresh, create-new regular file outside the workshop in the private Link
directory. Reject redirects, symlinks, reparse points and multiple links.
Require owner-only access on Unix (0700 directory, 0600 file) and verified
per-user ownership and ACLs on Windows. Reopen securely, compare the handle's
file identity and contents to startup before and after every transaction,
and refuse if those checks are unavailable. Do not log credentials, paths,
proofs or peer text. Native Windows access checks require Windows review.

One transaction per IPv4 loopback socket. Proposed lines in strict order,
each terminated by a single LF, with literal ASCII spaces as shown:

```text
client  V2 H <client-nonce>
server  V2 S <server-nonce> <proof>
client  V2 C <tag> <request-body>
server  V2 R <tag> <reply-body>
```

Nonces, proofs and tags are 64 lowercase hex digits. The body is the entire
remaining line after the fixed prefix, one UTF-8 JSON object with integer
`version:2`, no token, no CR/LF, duplicate fields, nonfinite values or extra
envelope fields. Authenticate the bytes before parsing the body. Client
half-closes after `C`; await EOF before dispatch. Server closes after `R`;
await EOF before accepting the reply. Reject trailing bytes. Count all
prefixes, handshake lines and LF toward the aggregate 16,384 bytes **per
direction**. The desktop has 750 ms from accept and the bridge two seconds
from call start, absolute across all phases. Retain the eight-client limit,
one-slot UI inbox and local-input priority. LF-only playback applies only to
v1. All v2 operations, including status and playback, use this authenticated
exchange and both EOF checks.

Close silently before authentication on any protocol failure. Require a
valid tag and validated schema for both success and error replies. Only
return allowlisted errors. After submission, a missing or invalid reply
means **outcome unknown**. Query the original operation ID only if the same
pairing is still valid. Do not auto-retry, rebase, infer rejection, or equate
an applied edit with audio adoption.

**Integrator review requested** — dependency selection for
RustCrypto `hmac` and `sha2` (MIT OR Apache-2.0) for the desktop. The bridge
can use the Python standard library. Dependency selection and lockfile
updates require integrator review. References: [Python HMAC](https://docs.python.org/3/library/hmac.html),
[RustCrypto HMAC](https://docs.rs/hmac/latest/hmac/) and
[RFC 4231 vectors](https://www.rfc-editor.org/rfc/rfc4231#section-4).

**Affected crates and tasks** — T-195 desktop Link worker, pairing, bridge
and smoke test, scripts/rizz-mcp.py and scripts/check-mcp.py. Prototype under
tools/ pending script integration.

**Compatibility impact** — opt-in launch flag and a fresh pairing. Existing
v1 clients retain the legacy catalog for v1 sessions. Disconnect and create
a fresh v1 pairing for legacy playback. Never convert a proposal pairing to v1.

**Checks to rerun** — proposal loopback tests, old bridge smoke, actual
desktop pairing with local acceptance, duplicate receipt, stale generation,
revoked permissions and disabled tools; Linux and Windows gates.
