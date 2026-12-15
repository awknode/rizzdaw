# Find and audition sounds

Open **Files** in the left browser (Ctrl+K → **Toggle Browser** if hidden).
Start with **Factory** or choose **Folder…** to include a local folder and
its subfolders. **Refresh** rescans both sources. Use **All files** to switch
between Factory, User, Favorites and Recent, and **All types** to narrow the
list to Samples, Loops, Kits, MIDI, Templates or Songs.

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
  favorites again.
* Focus a sound name and press **Space**, or click it. Enter applies it. Check the
  waveform, duration and playback position above the list. Activate the same
  sound again or use **Stop** to end playback. Use Tab to reach the separate
  row actions. With null audio, selecting a sound displays the waveform silently.

## Native sounds and effects

Files also indexes the registered native Devices, factory Chains, Inspire
voices and Glass Orchard style. Search terms combine: try `type:chain bass`,
`genre:house character:dusty` or `type:style key:Dm`. Genre and character
search the tags supplied by the source. Sort by source, name, type or key;
Recent always keeps the newest entry first. The sparkle saves a favorite.

Select a track before applying a native sound. Click an Inspire voice to
audition it. Focus an effect or chain and press Space to hear four beats of
Prism through its native processors at project tempo, followed by a one-second
tail. The note selector sets the audition root. Auditions don't edit tracks.
Enter assigns the focused voice or inserts the effect or chain. Drag to the
desired arrangement lane, or drop an effect or chain on a device **+** to
choose the insertion point. Undo removes the entire insertion.

### Glass Orchard: preview or create

Use Tab to focus the **Glass Orchard** result. **Space** auditions ten seconds
in D minor at 114 BPM while keeping your edits. Press Space again to cancel
preparation or stop playback. Switching projects cancels the preview and
discards late audio. With null audio you get a silent waveform. Move focus
back to the arrangement before using Space for transport.

**Click or Enter** requests a new song. Save first and let pending operations
finish. If you edit the current song during creation, the browser reports
where to open the generated project manually. Both actions require the
companion `rizzdaw-cli` beside the desktop executable. Preview uses temporary
files; creation writes a fresh folder under **Style songs**.

Forge preset browsing is pending V12. The separate J1 listening projects
are opened as projects, not selected as browser presets.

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
previous beat. Loading a beat does not insert a clip. The browser omits the
silent empty drum template and skips unavailable presets.

## Preview and use

**Sync loops** fits whole loops with a BPM tag to the project tempo on audition,
using Sampler's pitch-preserving fit. An eight-second loop at 90 BPM takes six
seconds at 120 BPM. Loops repeat until stopped; without a BPM tag or with Sync
off they repeat at source speed. Preview runs through the default output and
starts immediately, independently of transport position. It doesn't change
the project. After changing the tempo, audition again.

* **Audio**: drag to the timeline, or use **+** at the playhead on the selected
  track. These import the original. For a permanent tempo fit use Sampler's
  region fit and print. The waveform button loads a WAV into Sampler with its
  usual draft replacement check. Right-click for the audio actions.
* **MIDI**: preview with the built-in synth at project tempo. **+** adds an
  editable MIDI clip on a new track at the playhead, keeping the Studio draft.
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

Audio previews are bounded to regular files up to 8 MiB and 1024 decode packets
at 8–192 kHz. One-shots preview up to six seconds. Loops must fit 24 seconds;
sync accepts 80 ms–24 s input and output and ¼–4× duration. If preview fails,
try disabling Sync, or import the original to Arrange.
