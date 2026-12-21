# Flow · effect automation

Open **Project → Production tools… → Automation**. In Plugin controls,
right-click an eligible slider to select it for automation, or choose
**Use last touched effect control** after moving a slider or starting a
gesture in a native editor. Confirm the selection and add a point.

Select a **track or master effect** and a continuous control in the automation window. A dot marks a parameter with a lane. Choose **Create lane** to capture its current value at the playhead, or click in the graph to set the first point. Start tick and Beats set the visible horizontal range; **At playhead** moves it to the current beat. Each beat is 960 ticks.

- Click empty space to add, or drag a point to change time and value. Dropping on an occupied tick replaces the point. Use **Duplicate +1 beat** to copy to a free tick. Right-click a point or choose Delete to remove it. Deleting the last point removes the lane.
- Select a point and choose how to reach the next one: **Step** holds, **Linear** interpolates in plain parameter units, **Curved** eases in and out. Outside the points the nearest endpoint holds. Undo and redo use the project history, with one entry per completed graph drag.
- The first master edit creates a visible **Master automation** track. Keep it: deleting this track deletes the master lanes, too. Undo restores them. Track effect data lives on the original track. Removing a device makes its lanes dormant; the same stable ID is required to play them again.

## Forge instrument lanes

Open your own project with **Project → Open trusted Forge project…**. In
**Automation**, choose a `Forge` control on an enabled instrument track.
The two filter cutoffs use Hz, oscillator positions and levels use 0–1,
and glide uses seconds. Active macro mappings own their targets; those
controls are omitted from the direct lane list. Ordinary Open plays the
compatibility audio and doesn't offer instrument edits.

Choose **Point value** and **Create lane** or **Add at playhead**. You can
also click or drag in the graph. **Use last touched Forge control** returns
to the last eligible control you changed. The graph edits the base value
before modulation. Each completed edit renders a new backing WAV beside the
project. Wait for that render to finish before the next edit. Undo and
redo switch both the curve and audio. Keep the generated WAVs for history.
If the source changes during rendering, the edit is cancelled.

## Recording one effect control

Create the lane first. Keep the automation window visible while playing. Move **Write value** or the matching generic device control. The editor samples gestures at UI cadence at the reported playhead tick. Playback evaluates the resulting envelope at audio sample resolution.

| Mode | While playing |
| --- | --- |
| Read | Play the stored envelope. No points are recorded. |
| Touch | Begin on movement; return to the lane on release. |
| Latch | Begin on movement; hold the last value until the pass ends. |
| Write | Start immediately and overwrite the covered interval, even without movement. |

Stop playback or select Read to commit. A backward seek or loop wrap ends the pass. Discard pass abandons the draft. Finish before saving, closing or switching projects: drafts are local to the window and only committed edits are persisted. A busy plug-in checkpoint can delay commit. Generic device edits may also produce their normal separate undo entries. Native plug-in editor gestures are not a recording source. Monitoring expires after 250 ms of processed audio without renewal.

## Rack macro lanes

Apply a musical rack, then select M1–M8 in **Macro lanes**. Set **Write
value** (0–1) and the outgoing shape. **Create lane** or **Set point** writes
at the current tick; **Delete lane** removes that macro's envelope. A dot
marks stored lanes. Unmapped stages have no audible target.

Use the same four modes above on an existing lane. Record with **Write value**
while the rack is visible; the normal rack knobs still edit the manual preset.
Touch commits on release. Stop, Read or a backwards transport jump finishes a
pass in one undo entry. Discard before switching tracks or saving. Edits to
the project invalidate a pending pass. Monitoring expires after 250 ms of
processed audio without renewal. No graph drag or external controller capture
is provided for rack lanes.

The `org.rizzdaw.rack-macro-lanes` track field uses version 1 and a `lanes`
array. Each entry has `target` (`rack.macro.1` through `rack.macro.8`) and
1–4096 Flow points in ascending tick order. Unknown versions remain dormant.
Lanes belong to the rack slot and remain on the track when the rack is removed.
Playback reads the monitored or stored base at each stage's compensated time,
adds M2 offsets, clamps to 0–1, then maps to each destination. The outer dot
shows an applied base from a mapped stage; the arc is possible travel.

## Format and execution

Track passthrough `org.rizzdaw.effect-lanes` version 1 holds `master` and `lanes`. Each lane contains `device`, `parameter` (built-in kind + descriptor key, or plug-in identifier + parameter ID) and strictly increasing `{tick,value,shape}` points. A same-tick write replaces its predecessor. Unknown versions are preserved, not rewritten. Limits: 64 lanes/project, 8/device, 4,096 points/lane. No root schema changes. Read/write modes are session-only; every new session starts in Read.

The plan compiler resolves stable keys, validates ranges and converts times through the tempo map. Rendering uses actual loop/seek positions delayed by the input path and earlier devices, including on the master. Built-ins read a private parameter block in single-frame slices, retaining DSP smoothing. CLAP and VST3 effects get sorted `ParamEvent`s via the existing processor interface. Each sub-block holds at most 256 automation events, reserving half of the CLAP wrapper's 512 slots for manual edits. Very large simultaneous manual bursts can still exhaust that wrapper. Plug-ins decide whether to honor sample offsets. Removing a lane stops event delivery; a plug-in may retain the last received value. Dense automation increases CPU cost; there is no measured real-time track-count guarantee.

### Research and scope

The [CLAP parameters specification](https://github.com/free-audio/clap/blob/main/include/clap/ext/params.h) recommends stable IDs, plain values and process-time delivery. The [VST3 parameter queue contract](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/vst/ivstparameterchanges.h) describes sample offsets, interpolation and adjacent samples for jumps. The existing VST3 bridge uses normalized units. Sending both sides of every transition supports jumps and curved segments without relying on block-rate updates.

The selector and compiler check native effect automation permission in addition to visibility, editability and range. Instrument steps, enumerated controls and the delay's host-supplied BPM are outside this editor.
