# T-251 · resident prepared playback review

Reviewed `cf8b581..608fb6d` by `git show` and `git diff` against the M0
clock/state contract. `git diff --check cf8b581..608fb6d` passed. Accept
the scoped engine API and regression coverage. This review does not extend
to the ongoing follower integration or desktop transport.

* `SeekRequest` owns its snapshot, sample, request epoch and configuration.
  The producer checks engine identity, revision and epoch; the consumer
  rechecks epoch on removal. A new transport or graph submission cancels
  pending work. Claim ownership moves from one private replay engine to the
  live consumer without resetting or repeating the one-shot claim.
* The worker rejects unsupported graph inputs, primes from zero without a
  loop or transport fade and checks progress on each block. The worker owns
  all new allocations and the discarded audio. Installation replaces state
  at a callback boundary, skipping both ordinary handover and seek reset.
* The one-entry queue bounds work. A held retired plan suppresses installation;
  both rejected entries and displaced graphs use `retire_plan`. Queue pressure
  and stale results are exercised under the allocator guard. The pinned
  [86-test batch](next-level-nl1-linux.md) includes exact Filter samples
  12347..14396 vs continuous playback through Shaper and a subsequent edit.
* Host integration requirement: the revision must include media and fast
  parameter writes. Invalidate queued jobs **before** those writes, refresh
  the host's active-plan and parameter references after installation, and
  handle queue-full without claiming the requested position was reached.
  Resident built-ins only; explicit rejection for hosted processors, paged
  media and prefixes over 600 seconds. Keep ordinary transport available.

I did not access forbidden sources (§0.2).
