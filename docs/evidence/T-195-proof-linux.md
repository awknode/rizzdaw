# T-195 · Link proof fixtures · Linux

**Draft only.** At base `04db764`, [the proposed transport](../changes/CR-draft-T-195.md)
is pending review. [These tests](../../tools/test_link_proof.py) model a single
[CR-009](../changes/CR-009.md) receipt exchange. Dispatch appends to a test list.
Pairings exist only in memory. Each test owns its TCP listener on `127.0.0.1:0`;
both peers use Python's standard library. No bridge import or activation.

## Checks

- `python3 -B --version` → Python 3.13.5.
- `python3 -B tools/test_link_proof.py -v` → 11 tests passed.
- `git diff --cached --check 04db764` → clean for the two staged files.

## What the fixtures observed

- With a missing, replaced or revoked local pairing, or with a pinned v1,
  short-key or expired pairing, the listener had no pending connection.
  With an apparently valid pin but an orphaned endpoint (EOF), wrong key,
  replayed or short proof, altered nonce or local rotation during proof, the
  peer read only the fixed hello and then EOF. No IDs or arguments followed.
- A successful exchange matched sent and received bytes in both directions.
  Neither stream contained the synthetic key as raw bytes, lowercase hex or
  standard base64. Nonces and pairing keys use `secrets.token_bytes(32)`.
- Abandoning a connection and repeating the client nonce on the same listener
  yielded a fresh server nonce. The first request tag failed on the second
  connection. Revocation, epoch change and key replacement after proof also
  prevented dispatch. An unchanged pairing challenged at simulated second
  1,799 expired at dispatch at 1,800.
- Whitespace changes preserving parsed JSON broke authentication in either
  direction. A reply signed for a different request failed, as did substituted
  tags, a signed wrong epoch and a signed wrong operation ID. The fixture checks
  full 32-byte tags with `hmac.compare_digest` before JSON decoding.
- Exactly 16,384 aggregate bytes per direction succeeded; one more failed.
  Missing LF, extra LF, trailing bytes and a repeated request failed. A valid
  request with LF but no client write EOF timed out without dispatch. Socket
  operations use remaining monotonic budgets (750 ms server, 2 s client);
  this is not a timing benchmark.

## Known answers

Checked HMAC-SHA-256 against the [RFC Editor's RFC 4231 §§4.2–4.8](https://www.rfc-editor.org/rfc/rfc4231.txt),
cases 1–7. Case 5 compares the published 128-bit prefix and separately checks
that the proof verifier rejects that truncated tag.

The three Link answers in `test_draft_transcript` are **local**, not RFC
vectors. Derived separately with `python3 -B` using `hashlib.sha256` over
the outer and inner HMAC pads (64-byte zero-padded key XOR `5c` and `36`
respectively), without the fixture encoder or `hmac.digest`. Key bytes are
`00..1f`; the input starts with ASCII `rizzdaw.link.v2`, NUL, `S`, `C` or `R`,
then raw `20..3f` and `40..5f`. `S` stops there. `C` and `R` append hex
`0000000a` then UTF-8 `{"x":"é"}`; `R` also appends `0000000c` then
`{"ok": true}`. No framing LF. This pins order, domain, role and big-endian
byte lengths independently of the loopback round trip.

## Choices requiring approval

The draft specifies the MAC input but leaves wire encoding open. Here `M` is
`RL2` plus NUL; nonces and tags are fixed-width binary. The client sends
`M | client nonce`, the server `M | server nonce | S`, then the client
`C | request | LF | write EOF` and the server `R | reply | LF | EOF`.
Headers, tags and LF cost 69 client bytes and 101 server bytes. Both bodies
use `version:2`, no bearer token, and placeholder IDs. Review framing,
mandatory reply EOF, body version, pairing storage and lifecycle, v1 isolation,
and desktop crypto dependencies before any integration.

This models key possession and transcript integrity. It provides no encryption
or protection from transparent relay or a compromised profile. No live files,
OS permissions, desktop, legacy Link, MCP negotiation, full JSON validation,
Rust builds, Windows or workspace gates were exercised. Activation remains blocked.
