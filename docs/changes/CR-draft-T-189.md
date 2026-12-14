# T-189 · Optional Link `clip_gain.v1`

**Status** — Draft, 2026-12-14. T-202 integrator decision pending.

**Reason** — [A2](../parallel-core/agent.md), R-DOC-01/02, R-RT-01. A client
needs to suggest one gain edit to an unsaved project and recover the result
of a lost reply. The user decides on the desktop.

**Old behaviour** — Link v1 status and independent optional transport with a
private three-field pairing file; no selection or edit suggestions.

**New behaviour** — Separate unchecked desktop permission, starting with a
fresh pairing. Keep one UTF-8 JSON object and LF each way per connection
(16,384 bytes including LF; 750 ms absolute server timeout; 2 s bridge deadline).
For A3 require a separate launch opt-in and successful negotiation before
advertising tools. Bridge reads the pairing itself, injects token privately and
checks reply version, capability, epoch and operation ID. No network approval.
For `clip_gain.v1` only, the client must half-close its write side after LF.
The server waits for EOF and rejects any trailing byte before dispatch.

```json
{"version":1,"token":"T","capability":"clip_gain.v1","action":"negotiate"}
{"version":1,"token":"T","capability":"clip_gain.v1","action":"selection","params":{"epoch":"E","offset":0}}
{"version":1,"token":"T","capability":"clip_gain.v1","action":"propose","params":{"epoch":"E","operation_id":"I","expected_generation":42,"target":"C","gain_db":-3}}
{"version":1,"token":"T","capability":"clip_gain.v1","action":"receipt","params":{"epoch":"E","operation_id":"I"}}
```

T/E/I/C are placeholders. Replies share `version:1,ok:true,capability:"clip_gain.v1",epoch:E`.
E is a fresh random UUID scoped to the pairing and editor (checked against
`studio_epoch`, project path and 30-minute expiry). I is a fresh client UUID
per intent. C is the selected clip UUID. Treat IDs as opaque. No project text,
audio, media or plugin data is returned.

- `negotiate`: also `max_selected:256,page_size:16,review_seconds:120`.
- `selection`: `generation` (exact u64), `unit:"dB",min:-120,max:24,silence:"-inf"`,
  `items:[{target:C,track:<uuid>,gain_db:<number or "-inf">}]`, `next_offset`
  (next multiple of 16 or null), `snapshot` (UUID). Only selected editable clips.
  Omit snapshot on the first page. Send the returned snapshot in `params` on
  later pages. A new first page, differing selection or generation invalidates
  continuation; restart at zero on `stale`. Never silently
  update `expected_generation`. Use absolute dB per [CR-006](CR-006.md).
- `propose`/`receipt`: `operation_id:I,state,applied_generation,audio`.
  State is `pending`, `rejected`, `expired`, `stale` or `applied`. Last two
  fields null unless applied. Applied generation identifies the document;
  audio `pending`, `submitted` (queued, adoption unobserved), `rebuild_failed`
  or `unconfirmed` (superseded before observation). Poll later, never hold a
  connection for review. After a lost response query I or resend identical
  parsed payload with I. No automatic retry, no rebase. Four pending, 128
  retained per pairing, no eviction. Expiry does not free an ID. Disconnect
  revokes access and drops all receipts. Polling across pairings is invalid.

Errors retain `{version:1,ok:false,error:{code,message}}`. `proposals_denied`
or old desktop `invalid_request` means unavailable. Also `busy`, `timeout`,
`unauthorized`, `wrong_epoch`, `read_only`, `selection_limit`, `unavailable`,
`unchanged`, `stale`, `queue_full`, `not_found`, `id_conflict`. Never pass
through raw transport errors. No MCP script change in this card.

**Affected crates and tasks** — desktop rizzdaw T-189; future A3 bridge.

**Compatibility impact** — additive; old v1 requests/replies, pairing file,
schemas and projects unchanged. No persistence migration. Disconnect and
re-pair with proposals off to revert to the previous surface.

**Checks to rerun** — `cargo test --locked -p rizzdaw --lib link::`, full
desktop and UI suites, MCP smoke with both client versions, combined journey
in [verification](../parallel-core/verification.md), `./scripts/check.ps1`.
