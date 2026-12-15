# T-223 · independent review of 9081c5e

`commit_timeline` applies the allowed clip and loop commands to a private
snapshot. It resolves lane owners once, replaces the complete cue sheet,
and validates before pushing history and refreshing projections. This avoids
transient overlap when neighbouring sections move together. The API trusts
the caller to supply current, validated track extensions; keep planning and
commit synchronous. No controller or sections change requested.

The existing invalid-marker test exercises failure after staging the loop.
Extended the three-operation history regression: between undo and redo,
reject duplicate and missing lane owners after staging changes, check the
document identity, history depth and generation, then recover the exact
successful snapshot. No forbidden sources accessed (§0.2).
