# Using VST3 plugins

1. Install a trusted native 64-bit plugin. Keep its whole `.vst3` bundle
   together, including its resources. In Settings → Plugins, add the parent
   folder if needed, then scan. The default locations include
   `%COMMONPROGRAMFILES%\VST3`, `%LOCALAPPDATA%\Programs\Common\VST3`
   on Windows and `~/.vst3` and system VST3 directories on Linux.
2. **Effects:** choose the track or master and insert the entry marked
   `· VST3`. Open Plugin controls to adjust parameters. On Windows a plugin
   with a supported editor can also open its own window. Linux uses generic
   controls. Start with a stereo effect with one stereo input and output.
3. **Instruments:** for a MIDI track use **Live plugins…** in the piano roll.
   Choose a synth with one event input, no audio input and a stereo output.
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
<<<<<<< HEAD
to ten seconds. These previews do not provide VST2, cross-architecture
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
* **Through the Linux 0.8.3 preview**, the host still requires exactly one
  stereo audio output and either one stereo audio input (effect) or none
  (instrument). Even an optional sidechain or extra output can prevent a
  plugin from being selected. Rescanning alone cannot change this limit.
  A disabled entry can also mean that probing the component failed.
=======
to ten seconds. This release does not provide VST2, cross-architecture
bridging, MIDI output, sidechain routing, multi-output routing, sample-accurate
host transport context or sandboxing of live processors. Check tempo-synced
plugins and special bus layouts before relying on a render.
>>>>>>> origin/main
