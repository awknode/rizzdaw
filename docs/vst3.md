# Using VST3 plugins · 0.7.1 preview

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
to ten seconds. This preview does not provide VST2, cross-architecture
bridging, MIDI output, sidechain routing, multi-output routing, sample-accurate
host transport context or sandboxing of live processors. Check tempo-synced
plugins and special bus layouts before relying on a render.
