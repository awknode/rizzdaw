# RizzDAW 0.9.2 — Windows x64

## Start Rune Studio

1. Download the Windows ZIP and `SHA256SUMS.txt` from the
   [official release](https://github.com/mojomast/rizzdaw/releases/tag/v0.9.2).
   In PowerShell, run `Get-FileHash .\rizzdaw-0.9.2-windows-x64.zip -Algorithm SHA256`.
   Compare the entire digest with the downloaded checksum. Stop if it differs.
2. Extract the entire ZIP into a new writable folder on Windows 10 or 11 x64.
   Keep your previous installation. Back up projects and all referenced audio.
3. Launch **studio.exe**. Check the output device in Settings and start at low
   volume. On Welcome choose **Enter Studio →** for Night Market. Press
   **Space** to play or stop. If a previous preference opens another song,
   use **File → Open…** and choose `examples\night-market\Night Market.rizz.json`.
4. To start your own music, choose **Empty project** and follow the
   [Paper Satellites tutorial](https://daw.rizz.click/tutorial.html).

## Edit, save and export

- Select a MIDI clip and press **Ctrl+E** to edit its notes. Use **Ctrl+Z**
  to undo. **Ctrl+2** opens the Mixer and **Ctrl+3** opens Devices.
- Work on a copy when upgrading. Use **Ctrl+Shift+S** to save under a new name.
  Use **Collect and save…** to copy referenced media with the project, then
  reopen the collection. To roll back, open the untouched original with
  your previous installation. See the [upgrade guide](https://daw.rizz.click/release.html).
- Choose **File → Export / output…** (**Ctrl+8**) and **Render WAV** for a
  stereo mix or **Mix + stems** for aligned tracks. Use native devices for
  stems. Wait for completion and check the reported peak.
- `rizzdaw.exe` is the Classic editor. `rizzdaw-cli.exe` is the command-line
  tool. Keep both alongside Studio. Some bundled guides describe Classic.

## Source and licenses

- [Executable source](https://github.com/mojomast/rizzdaw/commit/bf9d14212a4ae02e61f37876ee439ef79777c55a): `bf9d14212a4ae02e61f37876ee439ef79777c55a`
- Source tree: `e72b2f9fa9ba5834ae9ebdd53067686d8097be71`
- Source commit date: `2026-12-21T14:16:30-05:00` · Windows x64 MSVC, release profile
- Distribution: `v0.9.2`. The public package uses the verified executable
  bytes from the revision above. Only this guide and its entry in the internal
  checksum manifest were updated for distribution.

See `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY_LICENSES_RUNE.md` and
`THIRD_PARTY_LICENSES.md`. The `SHA256SUMS.txt` **inside** this folder lists
the other extracted files. The separately downloaded checksum covers the ZIP.
