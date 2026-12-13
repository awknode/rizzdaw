# Compose integration · recipe verification

The 0.1.0 creation probe requires an exact match with the public recipe
catalog. The new `trim`, `crossfade` and `uncrossfade` actions must each run
through plan, apply and reopen as part of that probe. Retain the exact-set
guard, and use two adjacent audio clips from the beat import as targets.
No frozen Rust contracts, dependencies or file schema changes required.
