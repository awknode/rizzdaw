# Production series · working guide

These are development milestones on top of the VST3 preview, not published
installers. Start with the [VST3 handoff](handoff/vst3-windows.md). The
baseline is `61017ba`, including the proposed T-170 dependency resolution.
When building from this branch without that resolution already integrated,
apply `git apply docs/changes/T-170-cargo.patch` once before locked builds.

| Target | Musician's task | Workstream |
| --- | --- | --- |
| 0.7.2 | Keep a plugin in time with the project | T-171 transport |
| 0.8.0 Flow | Shape a mix, manage plugins and edit or print a track | T-172, T-173, T-177, T-178 |
| 0.8.1 Stretch | Fit recorded material to a song | T-174 |
| 0.8.2 Groove | Edit a musical performance | T-175 |
| 0.8.3 Rack | Build reusable layered sounds | T-176 |

## Integration rules

* Model song time in musical ticks. Resolve it for the actual sample rate
  when compiling a plan or rendering. Never assume a 512-frame callback.
* Keep external code, decoding, file writes and model construction out of
  callback-side editing. Follow [PortAudio's callback guidance](https://www.portaudio.com/docs/v19-doxydocs/writing_a_callback.html)
  on avoiding I/O, locks and allocation in the audio path.
* Use the existing controller history. Treat rendered files as new media;
  publish a replacement only while its source snapshot is still current.
  Keep unknown project fields and missing plugin state intact.
* Group related tools in a single resizable workspace. Keep keyboard focus
  visible and support navigation among sections, following the
  [W3C tab interaction pattern](https://www.w3.org/WAI/ARIA/apg/patterns/tabs/).

## Starting points

* [Plugin timing and loop semantics](plugin-sync.md)
* [Production tools → Print](flow-print.md)
* [Production tools → Plugin library](flow-plugins.md)
* [Production tools → Arrange](flow-arrange.md)
* [Production tools → Automation](flow-automation.md)
* [Production tools → Stretch](stretch.md)
* [Studio → Piano roll → Groove](groove.md)
* [Production tools → Rizz Rack](rizz-rack.md)
* [Integration checks](evidence/T-178-linux.md)
* [Windows handoff and VST3 bus compatibility notes](handoff/production-windows.md)
