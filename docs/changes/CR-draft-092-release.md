# 0.9.2 Desktop — version and packaging approval request

**Reason:** Make the 0.9.2 Desktop build independently identifiable and reproducible. See [the release manifest](../release-092/README.md), gates 5–7.

**Old behaviour:** The integrated source still declares 0.9.1. Its inherited packaging templates identify the prior release. The historical candidate is a read-only baseline.

**New behaviour:** Request integrator approval for the minimal 0.9.2 workspace and Rune package versions, corresponding lockfile version entries, package labels, and accurate first-run text in the integrator-owned templates. Preserve the two locked build roots, deterministic provenance, separate notices and fail-closed packaging. No dependency refresh, new public API or toolchain change requested.

**Affected crates and tasks:** Workspace version inheritors, `rizzdaw-rune`, Windows Integrator and Release Engineering. Stage the approved delta separately for review before adoption on `task/092-integration`.

**Notice coverage:** The existing `scripts/package.ps1` gate checks `clipboard-win` and `error-code` in `THIRD_PARTY_LICENSES_RUNE.md`. Also require the `midir 0.11.2` row and its MIT grant and copyright for the newly incorporated MIDI I/O path. Confirm a missing row or missing attribution is rejected on a disposable copy. A checksum check on the crate cache cannot establish notice coverage in the ZIP.

**Compatibility impact:** No change to project schema, preset encoding or public contracts; no persistence migration for the version bump itself. Use verified copies to test earlier projects and rollback with original media intact.

**Checks to rerun:** `scripts/check.ps1`, persistence fault injection, locked Rune build/tests, both dependency and notice checks, clean installation, CLI and Studio versions, relaunch, migration/rollback, isolated repeated packaging and SHA-256 comparison.

**Status:** Engineering review accepted on 2026-12-21. Integrated `32f95200`
via `92bafe47`, with standalone perf/journeys lock corrections at `58ae615e`.
This resolves the source request only. Native verification and release approval remain open.

## Packaging review of `28a3796c`

`scripts/package.ps1` selects the correct Rune manifest, binary and target
directory. The independent checker needs `--desktop-092` at both call sites
to require `midir 0.11.2`, the Reisert/RtMidi attribution and the complete
MIT grant **in the same section of the shipped Rune notice**. A loose
`midir 0.` plus a surname anywhere can accept a wrong version or missing
grant. The historical Rune lock at `251cba2f` has no midir dependency;
leave the historical checker invocation and archive unchanged.

For the next private package keep the existing template heading, evaluation
warning and four provenance fields. Replace the content after `Variant`
in `scripts/package-readme.md` with the text below. Do this at source, not
by editing a generated package. Avoid unverified suite, snapshot, or
reproducibility claims. The new `docs/first-run.md` distinguishes frontends.

```markdown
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
```
