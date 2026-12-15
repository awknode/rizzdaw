# Find and audition sounds

Open **Files** in the left browser (Ctrl+K → **Toggle Browser** if hidden).
Start with **Factory** or choose **Folder…** to include a local folder and
its subfolders. **Refresh** rescans both sources. Use **All files** to switch
between Factory, User, Favorites and Recent, and **All types** to narrow the
list to Samples, Loops, Kits, MIDI, Templates, Songs, Devices, Chains,
Inspire, Styles, Racks or Forge.

When the mixer leaves little height, scroll the controls above the results
separately to reach the waveform and loop settings. After changing filters,
focus the desired result before pressing Enter. On projects, click the folder
button or focus the name and press Enter to open. Pending MIDI imports and
unsaved edits trigger the same confirmation. **Cancel** keeps the current song.

* Search combines words, ignoring case. Try `drums 120`, a folder name, a
  factory tag, or `key:Am` for an exact key. Hover for the full path and tags.
* The sparkle beside each entry toggles a favorite. Favorites and the 64 most
  recently used paths are local settings, shared across projects. Only paths
  in the current index appear. Switch back to a previous folder to see its
  favorites again. Recent moves a path to the top when playback starts, a
  silent preview waveform arrives, or the browser action succeeds. A failed
  decode, cancelled request or rejected drop doesn't promote it. A successful
  preview still counts if you later cancel a different action. Importing
  external audio outside Files doesn't add a sound to this list.
* Focus a sound name and press **Space** to audition it. Check the
  waveform, duration and playback position above the list. Activate the same
  sound again or use **Stop** to end playback. Use Tab to reach the separate
  row actions. With null audio, selecting a sound displays the waveform silently.

## Native sounds and effects

Search terms combine: try `type:chain bass`, `genre:house character:dusty`
or `type:style key:Dm`. Sort by source, name, type, key, genre or character;
Recent always keeps the newest entry first. **Kits** can include other file
kinds: `type:midi` finds a MIDI file even in a Kits folder. Genre and character
are separate fields. Catalog strings `genre` and `character` take precedence
over scoped tags and recognized legacy words. Other words remain searchable.

Select a track before applying a native sound. Click an Inspire voice to
audition it. Focus an effect or chain and press Space to hear four beats of
Prism through its native processors at project tempo, followed by a one-second
tail. The note selector sets the audition root. Auditions don't edit tracks.
Enter assigns the focused voice or inserts the effect or chain. Clicking an
effect or chain also **inserts** it; use Space to hear it first. Drag to the
desired arrangement lane, or drop an effect or chain on a device **+** to
choose the insertion point. Undo removes the entire insertion.

### Starter styles: preview or create

Use Tab to focus a style such as **Glass Orchard** or, where installed,
**Pressure Lock**. **Space** auditions the starter in its own key and tempo
(D minor at 114 BPM for Glass Orchard), keeping your edits. Press Space again to cancel
preparation or stop playback. Switching projects cancels the preview and
discards late audio. With null audio you get a silent waveform. Move focus
back to the arrangement before using Space for transport.

**Click or Enter** requests a new song. Save first and let pending operations
finish. If you edit the current song during creation, the browser reports
where to open the generated project manually. Both actions require the
companion `rizzdaw-cli` beside the desktop executable. Preview uses temporary
files; creation writes a fresh folder under **Style songs**.

### Forge presets

Try `type:forge bank:wobble key:C1`. Forge key search checks the preset's
playable note range. Click or press Space to hear the chosen pitch class in
the preset's register at project tempo. **Enter** on a selected track or a
drop on a lane requests a Forge draft. Resolve existing edits first. Opening
the draft counts as use; choose **Apply** in Forge to commit the track edit.

## Factory racks and beats

Search `type:rack` for **Crosswind** and **Understory** (native synth layers
and splits), **Side light** (parallel effects) or **Empty** (direct FX path).
Click or press Space for a one-bar phrase at project tempo through the rack.
Enter assigns it to the selected track; dragging to a lane targets that track.
Use an editable regular track without a rack or assigned instrument. Synth
layers need native MIDI clips to play in the arrangement. Undo restores the
previous track. Use the rack editor to replace an existing rack deliberately.

Search `type:kit` for **Pulse beat**, **House beat** and **Breaks beat**
alongside indexed kits. Click or press Space to audition a bar at project
tempo. Enter loads the beat in Drums; use **Undo beat** there to restore the
previous beat. Kits and starter styles have dedicated destinations; neither
is a lane drag. Loading a beat does not insert a clip. The browser omits the
silent empty drum template and skips unavailable presets.

## Preview and use

The note selector defaults to C. Choose the tonic yourself; Files doesn't
infer project harmony or change major/minor mode. It affects Inspire, Forge,
effects, music racks and tonal audio with a clear key hint. For audio the
shortest shift is −6 to +5 semitones (F♯ to C goes down six, B♭m to C goes
up two). The waveform label shows the shift or why pitch stayed original:
unclear key, percussion or insufficient tonal evidence, or a fit limit.
Changing tonic stops a dependent audition; start it again to hear the change.
MIDI notes, drum kits and style previews don't transpose with this control.

**Sync loops** fits whole loops with a BPM tag to the project tempo on audition,
independently of the tonic. An eight-second loop at 90 BPM takes six
seconds at 120 BPM. Loops repeat until stopped; without a BPM tag or with Sync
off they retain their original duration. One-shots keep their preview duration
even with a BPM tag. Preview runs through the default output and
starts immediately, independently of transport position. It doesn't change
the project. After changing the tempo, audition again.

* **Audio**: drag to the timeline, or use **Enter** or **+** at the playhead on the selected
  track. These import the original. For a permanent tempo fit use Sampler's
  region fit and print. The waveform button loads a WAV into Sampler with its
  usual draft replacement check. You can also drop a WAV onto the Sampler
  launcher, the open Sampler editor or a Drums pad row. Recent updates after
  the clip, sample or pad is installed. Right-click for the audio actions.
* **MIDI**: preview with the built-in synth at project tempo. **Enter** places
  an editable clip on the selected track at the playhead. Drag to an existing
  lane for a snapped start (hold Alt to bypass snapping). Choose a free time
  range on an editable regular track without a rack, bus or native instrument
  assignment, including Forge. **+** adds a new track at the playhead instead.
  The Studio draft stays separate. Escape cancels a pending placement before
  commit; one Undo removes a completed placement.
  The same note import limits apply as in Studio (metrical type 0/1, up to
  16 bars, 4096 notes and 2 MiB).
* **Songs and templates**: activate the project name or folder button to open
  it, with the usual Save / Don't save / Cancel prompt for unsaved changes.
  Use **Save As** to work on a copy.
* **Kits**: audition a Drums rack JSON and use its music button to load it into
  Drums. **Undo beat** restores the previous rack. Slice audio is separate;
  preview uses built-in sounds only. Kit audio, MIDI and `.rizz` projects
  use their usual actions.

## Local files and portable installs

User audio supports WAV, FLAC, MP3 and OGG. Use `Loops/Glow_90bpm_Dm.wav`,
`Kits/Glass/Kick.wav`, `Phrase.mid` or `Templates/Start.rizz` as naming
examples. Folder and file words act as search tags. BPM and key are hints
from names, not measured values. Projects use `.rizz` or `.rizz.json`; project
JSON can also be kept in Songs, Templates or Kits folders. Avoid unrelated JSON
in these folders. Only open projects you trust.

The optional factory pack has a `catalog.json` array with entries like
`{"path":"Loops/Glow.wav","name":"Glow","tags":"warm dusk","bpm":90,"key":"Dm","category":"Loops"}`.
Keep paths relative to the pack. Place the pack at `examples/factory/` or
`factory/` beside the executable, or `../examples/factory/` for a `bin/` layout.
Development builds also look in the source checkout's `examples/factory/`.
Missing or invalid entries are skipped. A partial index can also indicate an
unreadable directory or scan limit (12 levels, 50,000 entries, 10,000 files).

### Audio preview limits

Files checks for a regular file up to 8 MiB before opening it. WAV, FLAC,
MP3 and OGG previews use the same native-frame limits at 8–192 kHz:

* One-shots stop at six seconds, even partway through a decoded packet.
  Only that prefix is auditioned and checked. Loops are rejected if a packet
  would take the decoded audio past 24 seconds, before Sync or pitch fitting.
  Files also checks the decoded loop length against a finalized PCM or float
  RIFF WAV data chunk or a nonzero native FLAC sample count. When the length
  is unknown or estimated (including MP3 and Vorbis), an early end may go
  undetected. A normal end of stream alone doesn't indicate damage.
  For a duration change, Sync accepts 80 ms–24 s input and output and ¼–4×
  duration. Try disabling Sync if a tempo fit fails.
* The decoder admits up to 1,024 container packets. Each decoded packet must
  have at most 32 channels and 262,144 samples across all channels before
  conversion to planar floats. It retains mono or the first two channels.
  At 192 kHz this caps retained native PCM at 1,152,000 frames for a one-shot
  or 4,608,000 for a loop (9,216,000 or 36,864,000 bytes of stereo f32).
* Both retained channels must be finite and within ±2 before half-gain,
  pitch analysis or fitting. The browser rejects nonfinite worker output or
  values outside ±4 before publishing the waveform or starting playback.

These are preview payload limits. Codec and container scratch, allocation
overhead, overlapping conversion and fitting buffers, and device resampling
also use memory. There is no hard process memory or cancellation-time bound.
Imports use the original file and their own validation.
