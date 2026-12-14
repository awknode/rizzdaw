# Flow · print a track

Select a source track, then open **Project → Production tools… → Print**.
Use **Freeze chain** to save CPU while keeping the clips and insert settings
for later. **Bounce in place** gives you an editable audio clip instead;
undo it before closing the session if you need the original arrangement.

If a rack is active, tick **Bypass** in Rizz Rack and click **Apply rack**
before printing. To include the active rack in your mix, use **Project →
Export WAV** instead. See [Freeze and restore](flow.md#freeze-and-restore).

1. Check the source. Finish imports, let parameter edits settle, unlink
   shared clips and enable any trusted external instruments for this session.
2. Choose Freeze or Bounce. The desktop app launches the same isolated
   renderer used by WAV export. Keep the project unchanged until the new
   stereo print appears. A stale render is rejected rather than overwriting
   newer edits. The original recording is never edited in place.
3. Play the result. Track volume, pan, the mix graph and master processing
   remain live. The rendered clip starts at the project origin, including
   leading silence. Keep the CLI beside the desktop binary.
4. For a frozen track, use **Restore frozen track** to edit the original
   clips and devices. Remove newly added inserts before restoring. Keep
   source media available, including when moving the project. An unavailable
   plugin still needs its original installation to play after restore.

The print command works on a single source track, not group or return buses.
Bypass an active Rizz Rack before printing its source. To include the rack
in rendered audio, use WAV export instead.
The file uses the current engine sample rate. It follows the export range;
leave space after the last note when a release or delay tail is important.
The freeze archive is limited to 32 MiB of encoded data. An oversized source
is rejected before rendering.
