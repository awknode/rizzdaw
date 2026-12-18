# Private artifact handoff

Use a separate log for each exact artifact, receiver and verification scope.
Copy [the R4 sender example](091-r4-sender.json); retain original evidence
and append ordered events. Cite dated receipts by comment ID or a private
evidence reference, never an access URL, token, or session identifier. Name
one producer, one delivery owner and one independent intended receiver.

1. Producer: `BUILD_COMPLETE`, `ARTIFACT_HASHED`. Freeze product, profile,
   platform, source commit/tree, filename, bytes and lowercase SHA-256.
2. Producer or delivery owner: `TRANSFER_INITIATED`. A relay or upload is
   only this state. For inaccessible bytes report the blocker to the delivery
   owner; reuse exact bytes via the existing private attachment route. Never
   rebuild to fix access. Escalate owner-only attachment privately.
3. Intended receiver: `AVAILABLE_TO_RECEIVER` after opening the attachment
   from the actual test environment. `RECEIVER_HASH_VERIFIED` requires new
   `observed_bytes` and `observed_sha256` computed there. Mismatch: stop,
   preserve evidence and notify delivery owner. Never substitute a rebuild.
4. Receiver: `VERIFICATION_CLAIMED`, `VERIFICATION_COMPLETE`, then `ACCEPTED`
   or `REJECTED`, each with the same explicit `scope` (checks, verifier,
   backend, build profile), evidence, actor and digest. Preserve earlier queue
   reservations; a reservation alone never advances the log. Record skipped
   tests and negative controls separately. No verdict grants publication.

Run `python3 -B private_receipt.py record.json --local path/to/package.zip`
or omit `--local` for an evidence-only check. A local match never advances
the receiver state. Reviewers must authenticate the cited witnesses and
cross-check the source manifest; the checker validates consistency only.
