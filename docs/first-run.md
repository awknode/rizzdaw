# First run: choose the right window

For **Rune Studio** launch `studio.exe`. On the default Welcome screen,
choose **Enter Studio →** for the bundled Night Market demo, then press
**Space** to play. Use **Open project…** for an existing song or start an
**Empty project**. In the editor, **File → Export / output…** (Ctrl+8)
offers **Mix + stems**. If you see **Project → Export WAV…** instead,
you opened the classic app. Save your work before switching windows.

To keep edits to the demo, press Ctrl+S and choose a new sibling `.rizz`
filename. Keep originals and media backed up. Studio stores preferences in
your user profile. Use Settings to check the output device before playback.

## Classic frontend (`rizzdaw.exe`) only

The chooser, guided tour and command-line switches below apply to the
classic frontend. The factory options depend on installed content.

On the first interactive desktop launch, choose a starting point. Use Tab to
focus a button and Enter to activate it.

- **Start from a style** offers **Glass Orchard**, an eight-bar D minor song
  at 114 BPM. Put `rizzdaw-cli` (`rizzdaw-cli.exe` on Windows) beside the
  desktop executable. **Preview 10 seconds** renders on demand and plays
  through the default output. Replay reuses the session cache while the
  companion's file size and modification time match. **Create song** writes
  a fresh folder under the displayed **Style songs** directory and opens
  `Song.rizz`. Cancel preparation to stop waiting. If creation has already
  written a folder, cancellation does not remove that project.
- **Open a demo** lists Afterglow, Night Market and the full factory mixes
  Rose Quartz, Signal Hill and Silt Radio when installed. For the starter
  versions, use **File → Open** and choose a project in `examples/factory/sessions`.
- **Empty project** keeps the blank arrangement ready for your own tracks.

**Take the guided tour** opens a movable guide. You can keep working while
reading, go back, or skip. Its six topics are play, mute, Forge macros, wobble
rate, Pump and WAV export. The Forge steps require an editable patch; opening
a demo or style does not guarantee one. The guide does not change your sound.
Open **Help → Guided tour** to replay it.

Closing or skipping the guide, finishing it, or dismissing the chooser records
`welcome-v1.done` beside the profile settings. Opening a demo or creating a
song leads into the tour. Changing projects, losing focus or opening a dialog
can interrupt a pending preview. Return to the style page to start it again.

The CLI has no welcome step. Passing a project, `--no-start-dialog`,
`--null-audio`, `--dev-gallery`, `--mix-map`, or a recovery policy of
`defer`, `restore` or `discard` bypasses the automatic chooser without marking
the tour complete. Recovery is separate: use `--recovery=defer` to leave
recovery offers untouched during automation.

You can also launch the editor with a quoted project path, for example
`rizzdaw.exe "D:\Songs\First Take.rizz.json"`. This uses ordinary Open.
Windows displays an error if the editor cannot start. `--no-start-dialog`,
`--recovery=defer` and `--null-audio` each suppress that error dialog;
the process still reports the error on stderr and exits unsuccessfully.
For unattended runs use `--no-start-dialog --recovery=defer` together.
