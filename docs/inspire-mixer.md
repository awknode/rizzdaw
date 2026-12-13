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
- Shift-drag a fader for fine control. Double-click to type a level or
  Ctrl-click to return to unity. Double-click pan to centre it.

## Share a return

1. Choose **+ Return → Room return** or **Echo return**. The new bus has its
   own fader, pan, mute and solo. The folder icon marks a group, the loop an
   echo, the pulse a room and the waveform an ordinary track.
2. On the source, click **Send +** (in a very short dock, click the icon next
   to the channel name). Choose the return. This adds a copy while keeping
   the original output. Repeat on another track to share the return.
3. Click the destination name on the source strip to adjust its send from
   −60 to 0 dB. The starting level is −12 dB. Release the slider to apply
   the new level. Use the return fader to balance all its sources together.
4. **Disconnect send** removes that copy. Undo restores the previous route.
   The same connections appear in Mix Map. Each channel supports one send,
   to a group or effect bus other than its direct output or itself. Mix Map's
   graph checks also reject feedback loops.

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
