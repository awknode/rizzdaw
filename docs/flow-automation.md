# Flow · effect automation

Open **Project → Production tools… → Automation**. In Plugin controls,
right-click an eligible slider to select it for automation, or choose
**Use last touched effect control** after moving a slider or starting a
gesture in a native editor. Confirm the selection and add a point.

Select a **track or master effect** and a continuous control in the automation window. A dot marks a parameter with a lane. Choose **Create lane** to capture its current value at the playhead, or click in the graph to set the first point. Start tick and Beats set the visible horizontal range; **At playhead** moves it to the current beat. Each beat is 960 ticks.

- Click empty space to add, or drag a point to change time and value. Dropping on an occupied tick replaces the point. Use **Duplicate +1 beat** to copy to a free tick. Right-click a point or choose Delete to remove it. Deleting the last point removes the lane.
- Select a point and choose how to reach the next one: **Step** holds, **Linear** interpolates in plain parameter units, **Curved** eases in and out. Outside the points the nearest endpoint holds. Undo and redo use the project history, with one entry per completed graph drag.
- The first master edit creates a visible **Master automation** track. Keep it: deleting this track deletes the master lanes, too. Undo restores them. Track effect data lives on the original track. Removing a device makes its lanes dormant; the same stable ID is required to play them again.

See [Draw a four-bar sweep](flow.md#draw-a-four-bar-sweep) for an illustrated
example using four points on the Lanterns filter.

## Recording one control

Create the lane first. Keep the automation window visible while playing. Move **Write value** or the matching generic device control. The editor samples gestures at UI cadence at the reported playhead tick. Playback evaluates the resulting envelope at audio sample resolution.

| Mode | While playing |
| --- | --- |
| Read | Play the stored envelope. No points are recorded. |
| Touch | Begin on movement; return to the lane on release. |
| Latch | Begin on movement; hold the last value until the pass ends. |
| Write | Start immediately and overwrite the covered interval, even without movement. |

Stop playback or select Read to commit. A backward seek or loop wrap ends the pass. Discard pass abandons the draft. Finish before saving, closing or switching projects: drafts are local to the window and only committed edits are persisted. A busy plug-in checkpoint can delay commit. Generic device edits may also produce their normal separate undo entries. Native plug-in editor gestures are not a recording source. Monitoring expires after 250 ms of processed audio without renewal.

## Format and execution

Track passthrough `org.rizzdaw.effect-lanes` version 1 holds `master` and `lanes`. Each lane contains `device`, `parameter` (built-in kind + descriptor key, or plug-in identifier + parameter ID) and strictly increasing `{tick,value,shape}` points. A same-tick write replaces its predecessor. Unknown versions are preserved, not rewritten. Limits: 64 lanes/project, 8/device, 4,096 points/lane. No root schema changes. Read/write modes are session-only; every new session starts in Read.

The plan compiler resolves stable keys, validates ranges and converts times through the tempo map. Rendering uses actual loop/seek positions delayed by the input path and earlier devices, including on the master. Built-ins read a private parameter block in single-frame slices, retaining DSP smoothing. CLAP and VST3 effects get sorted `ParamEvent`s via the existing processor interface. Each sub-block holds at most 256 automation events, reserving half of the CLAP wrapper's 512 slots for manual edits. Very large simultaneous manual bursts can still exhaust that wrapper. Plug-ins decide whether to honor sample offsets. Removing a lane stops event delivery; a plug-in may retain the last received value. Dense automation increases CPU cost; there is no measured real-time track-count guarantee.

### Research and scope

The [CLAP parameters specification](https://github.com/free-audio/clap/blob/main/include/clap/ext/params.h) recommends stable IDs, plain values and process-time delivery. The [VST3 parameter queue contract](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/vst/ivstparameterchanges.h) describes sample offsets, interpolation and adjacent samples for jumps. The existing VST3 bridge uses normalized units. Sending both sides of every transition supports jumps and curved segments without relying on block-rate updates.

The selector and compiler check native effect automation permission in addition to visibility, editability and range. Instrument steps, enumerated controls and the delay's host-supplied BPM are outside this editor.
