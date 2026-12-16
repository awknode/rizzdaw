# Mixing in the channel bank

Open **Mixer** in the bottom dock. Choose **Full mixer** for long fader throws
and an unobstructed bank. **Dock mixer** or **Tab** brings back the timeline,
browser and inspector at their previous sizes. Transport stays available.

- **Narrow** fits more tracks. **Expanded** gives each strip more space for
  names, stereo meters and a dBFS scale. Drag the divider on the right of a
  strip to resize just that channel. Double-click the divider to restore its
  width. Changing presets resets all individual widths. These are session
  preferences; they don't change the song or create undo steps.
- Click the coloured name strip to select a channel. The bank scrolls to a
  newly selected track. **Master** stays pinned at the right, even with no
  tracks. Click its header to target the main output.
- Shift-drag a fader for fine control. Ctrl-click or press Enter on a
  focused fader to type a level such as `-6dB`. Double-click a fader to
  return to unity or double-click pan to centre it.

## Use a second display

Press **Ctrl+Shift+M** to move the mixer into its own window. Enlarge it
to see **Strip width**. Choose **S**, **M** or **L**. The mixer remembers
the choice in your window preferences. Double-click a strip's title to
rename it, then press Enter. Escape cancels the edit.

- **L** opens the sends, duck controls and insert list above the fader.
  Scroll within this section on a shorter display. **Less** hides sends
  after the first two; click the remaining count to open them again.
- Use **−** on a group to fold its members and **+** to show them again.
  A folded channel keeps playing.
- Drag the coloured overview below the strip bank to move around a large
  project. Returns have their own bank at the right, beside **Master**.
  When that bank overflows, its overview scrolls independently.

## Share a return

1. Choose **+ Return → Room return** or **Echo return**. The new bus has its
   own fader, pan, mute and solo. The folder icon marks a group, the loop an
   echo, the pulse a room and the waveform an ordinary track.
2. On the source, click **Send +** (in a very short dock, click the icon next
   to the channel name). Choose the return. This adds a copy while keeping
   the original output. Repeat on another track to share the return.
3. The starting level is −12 dB. Release the level control to apply the
   change. In the expanded send controls each slot has its own level
   (−60 to +6 dB) and **Pre** switch. Pre takes the signal before mute and
   the source fader. Use the return fader to balance its sources together.
4. **Disconnect send** or **Remove send** removes that copy. Undo restores
   the previous route. The same connections appear in Mix Map. A channel
   supports up to eight distinct sends. A send cannot target its own strip
   or its direct output. Graph checks also reject feedback loops.

For a complete group, wet chain or sidechain setup, choose a
[routing recipe](routing.md) from **+ Return**.

## Read the meters

Bright bars show RMS, lighter extensions show sample peaks and the horizontal
marks hold for 1.5 seconds before falling. **MAX** remembers the highest
observed sample peak in dBFS. **CLIP** latches at 0 dBFS or higher. Hover the
meters for L/R values. Click a meter or its maximum to reset that channel;
**Clear peaks** resets the bank. This does not erase the engine's cumulative
master clipping count. Held levels reflect readings received by the open mixer.

Where the host supplies live compressor readings, the amber bar shows the
largest gain reduction among enabled compressors on the channel (24 dB scale).
Wider strips label it **GR**. The current native host supplies peak/RMS and a
mono scope, without live compressor telemetry or paired stereo samples. For
measured L/R correlation, check the stereo export analysis.
