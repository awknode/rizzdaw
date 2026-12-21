# RizzDAW 0.9.2 — private evaluation candidate (@VARIANT@)

**This is a private release candidate for personal evaluation. Not a public release.**

- Source revision: `@REVISION@`
- Tree: `@TREE@`
- Built from commit dated: `@DATE@` — Windows x64 (MSVC), release profile
- Variant: @VARIANT@

## Start Rune Studio

1. Extract the entire ZIP into a new writable folder. Keep your old version
   and back up your project files and all referenced audio separately.
2. Launch **studio.exe**. The other desktop program, **rizzdaw.exe**, is the
   classic interface. Its Project → Export WAV… menu and classic guides do
   not describe Rune Studio. **rizzdaw-cli.exe** is the command-line tool.
3. On the default Welcome screen, choose **Enter Studio →** for Night Market.
   Check Settings and start at low volume. Press **Space** to play or stop.
   If an earlier startup preference opens another song, use File → Open…
   and choose `examples\night-market\Night Market.rizz.json`.
4. To open your own working copy, use **Open project…** on Welcome or
   **File → Open…** in the editor. You can also use PowerShell from here:
   `.\studio.exe "D:\Songs\My Song.rizz"`.

## Edit, save and export

- Select a Lanterns MIDI clip and press **Ctrl+E** to edit its notes. Use
  **Ctrl+Z** to undo. **Ctrl+2** opens the Mixer and **Ctrl+3** opens Devices.
- Press **Ctrl+S** on the demo and choose a new sibling `.rizz` filename.
  A changed native project can be updated in place. Studio makes a uniquely
  named sibling backup before replacing it. Avoid editing one song in two
  instances; if Save refuses, use **Ctrl+Shift+S** with a new name.
- **File → Export / output…** (**Ctrl+8**) opens the export controls. For
  a mix, select **32-bit float**, choose **Render WAV** and confirm a new
  destination. For a set, choose **Mix + stems**. Wait for completion.
- Studio stores preferences in your user profile. To roll back, close Studio
  and open your untouched backup with your previous installation.

## Package contents

`examples/` includes demo material. `docs/` contains reference guides;
classic menus, source-only examples and development scripts are not required
for the steps above. See `THIRD_PARTY_LICENSES_RUNE.md` and
`THIRD_PARTY_LICENSES.md` for license notices. `SHA256SUMS.txt` lists the
hashes of the other files in the package.
