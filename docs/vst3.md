# Using VST3 plugins

1. Install a trusted native 64-bit plugin. Keep its whole `.vst3` bundle
   together, including its resources. In Settings → Plugins, add the parent
   folder if needed, then scan. The default locations include
   `%COMMONPROGRAMFILES%\VST3`, `%LOCALAPPDATA%\Programs\Common\VST3`
   on Windows and `~/.vst3` and system VST3 directories on Linux.
2. **Effects:** choose the track or master and insert the entry marked
   `· VST3`. Open Plugin controls to adjust parameters. On Windows a plugin
   with a supported editor can also open its own window. Linux uses generic
   controls. Effects need a stereo main input and output; auxiliary
   sidechain inputs are fine and stay deactivated.
3. **Instruments:** for a MIDI track use **Live plugins…** in the piano roll.
   Choose a synth with one event input and a stereo main output. Extra
   output buses and audio inputs are tolerated and stay deactivated.
   Live plugins run in RizzDAW. After reopening a project, check the module
   path and enable a trusted instrument for the session. Use **Release all
   keys** to clear held keys.
4. **Print plugins…** creates a stereo audio track from the notes. Discover
   parameters for stepped automation, or print and remember the patch for
   later. Discovery and printing launch separate processes. Keep the printed
   audio to share a project with someone who lacks the plugin.
5. Save a copy of the project. A missing installation or rejected state
   keeps the original data in a placeholder. Check the installed version,
   remove duplicate installations, rescan and retry. A class ID identifies
   the plugin, not the name displayed by the browser.

`rizzdaw-cli scan-plugins` updates the same local cache. Use an absolute
`--plugin-cache` path when rendering with a specific cache. To render live
instruments from a trusted project pass `--trust-instruments` as well.
An installed plugin is native code; process isolation during scanning is
crash containment, not a security sandbox.

## Scope

Native VST3 stereo float32 audio, note on/off, normalized parameter changes,
latency reporting and component/controller state. Stereo instruments and
effects share the existing project slot, so older tools may call these slots
CLAP. VST3 IDs start with `vst3:`; the state envelope is specific to RizzDAW.
Combined state is limited to 8 MiB per instance. A print limits release tails
to ten seconds. This release does not provide VST2, cross-architecture
bridging, MIDI output, sidechain routing, multi-output routing or sandboxing
of live processors.

## Which changes affect compatibility?

* **0.7.2** sends the [project clock](plugin-sync.md) to supported plugins,
  including tempo, musical position, playback state and active loop points.
  Test tempo-locked delays and arpeggiators across seeks and loop wraps.
* **0.8.0** adds [continuous effect automation](flow-automation.md),
  [library and preset tools](flow-plugins.md) and [chain printing](flow-print.md).
  To automate an effect, choose a continuous parameter that the plugin
  declares automatable.
* **0.8.3** expands VST3 bus negotiation on Windows (CR-006). Effects with
  optional sidechain or auxiliary inputs and instruments with multiple
  outputs now load: the host activates only the stereo main buses and
  deactivates the rest. The main stereo output is what you hear; auxiliary
  buses are not yet routable. Plugins whose main bus cannot do stereo, or
  with unsound topologies, stay disabled, and the scanner cache migrates
  automatically so previously rejected plugins are reconsidered.

