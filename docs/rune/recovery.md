# Rune Studio checkpoints (experimental)

After a crash, open the original project in Studio. The background scan can
offer a newer checkpoint. Open it as a separate project, inspect the edits,
then use **Save as** with a fresh sibling filename. The normal unsaved-edit
prompt still applies when switching projects. Dismissing an offer hides it
for this session only. The original and all completed checkpoints remain on
disk, even after undo, Save as, or a clean exit. An offer means there is a
different saved version, not proof of a crash.

On the experimental workspace branch after WSP1, Studio queues the first
eligible unsaved edit immediately. While edits continue, it coalesces revisions
on a ten-second schedule. A gesture or pending plugin edit defers capture until
commit; it does not restart that interval. Failed writes show a notice and
retry after five seconds. WSP1 and the ordinary non-workspace policy use a
120-second interval. Clean documents and an already checkpointed undo snapshot
do not trigger writes.
Checkpointing never marks the session saved. Edits during a write remain live;
the next interval can capture them. A queued job is not yet a backup: a crash
or exit can lose changes since the last completed checkpoint.

Welcome automatically checks recent projects. Temporary projects are excluded
from recents. For any unlisted project choose **Find recovery…** on Welcome and
select the original `.rizz`, or enter its absolute path. This searches only
that original's checkpoint family. While editing, check the File menu for
**Recovery checkpoint available**; a foreground error can remain visible at
the same time. On systems without a native file chooser, **Open path…** and
**Save as path…** also work. Verify the fresh sibling before resuming work.

## Storage and limits

- The worker uses Rune's verified `.rizz` sibling publisher. It stages privately
  and creates a new hard link without replacing any destination. Permissions,
  path length, space or missing hard-link support can prevent publication;
  check Studio's notice and use Save as before closing.
- Names are `<original filename>.rune_<project UUID>_<Unix ns>_<nonce UUID>.rizz`.
  The directory, exact filename and project ID distinguish even Save As copies
  sharing an ID. Further checkpoints from a recovered file retain the original
  family. Discovery skips older generations, symlinks, corrupt containers and
  wrong project IDs. It uses timestamps; after clock changes, renaming, or
  loss of the original, open a checkpoint directly with **Open**.
- Checkpoints reference external media. Keeping them beside the original
  preserves relative paths. The normal open path verifies the media and can
  fail if files were moved or changed. No audio is embedded.
- Rune never scans or modifies production recovery storage. There is no
  automatic pruning. After verifying a permanent save and backing up the media,
  archive or remove unneeded checkpoints yourself.
