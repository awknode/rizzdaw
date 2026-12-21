# Desktop save and browser guard review

Reviewed `36f9554`, `97411a2`, `b3af00d` and `c194350` against their
respective parents. Scope: source integrity in the desktop snapshot and
freeze workers, plus focus and project replacement in the browser.

## Verified documents

`Writer` uses the captured track and slot identities, then asks `ProjectForge`
to revalidate the current document, not just an earlier digest. A new save
destination changes the relative base. Autosave removes native backing paths
relative to the originating project; the generation can live elsewhere.
The isolated export retains embedded source-reference metadata while requiring
only the backing for playback. Reopening through the default desktop codec
still leaves the slot opaque. `snapshot_native_round_trips_and_rejects_stale_print_before_replace`
exercised the worker, recovery offer, project, JSON, collect and private export.
The prior save remained intact after changing the tempo and after corrupting
the backing. This is verification during save, not a lock against later file
replacement. Approval covers already prepared local instruments only.

`97411a2` detects the archive structurally instead of matching arbitrary user
strings. Both archive tests passed with disabled and opaque instruments,
conflicting metadata and corrupt data. Do not infer support for unrelated
hosted chains, external modulator graphs or arbitrary editor mutations.

## Browser

`b3af00d` bounds the tools and waveform area before laying out the result
list. The second result can now receive the real click previously sent to an
offscreen row. `c194350` keys row interaction by path and suppresses stale
activation after a filter change. The original cancellation and document
identity checks remain. Both the full desktop selection and the separate
unsaved-project rerun passed. The narrow-layout UI selection still needs
the corrected EQ-test base. Approval covers the desktop guard, not all U2
sources.

Commands, blocked checks and batch IDs: [Linux evidence](next-level-nl1-linux.md).
I did not access forbidden sources (§0.2).
