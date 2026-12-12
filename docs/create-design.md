# From an idea to a reproducible edit

RizzDAW has two kinds of operators. A musician can point at a sound,
listen, and change their mind. A program needs stable names, units,
limits and a way to inspect the result. Both should be able to hand a
song to the other and continue working in the same project.

## Design references

- [MCP tool discovery](https://modelcontextprotocol.io/specification/2025-06-18/server/tools)
  describes named tools, structured arguments, result data and errors.
  List operations and concrete examples from the installed binary. An
  agent should never have to infer a button's location from a screenshot.
- [RFC 6902 §5](https://www.rfc-editor.org/rfc/rfc6902#section-5) describes
  stopping on the first failed operation. Apply that principle to musical
  actions rather than accepting arbitrary edits to serialized project internals.
  Use a revision from the inspected file to detect stale decisions. Preview
  the whole batch before writing a new file.
- [Web Audio parameter automation](https://www.w3.org/TR/webaudio/#AudioParam)
  distinguishes linear and exponential ramps. A sweep from 200 to 3,200 Hz
  spans four octaves. Moving through 800 Hz halfway is more useful for a
  musical sweep than an arithmetic midpoint of 1,700 Hz. The saved control
  points use Hz; the timeline uses project ticks, not pixels or percentages.
- [Keyboard access](https://www.w3.org/WAI/WCAG22/Understanding/keyboard.html)
  and [alternatives to dragging](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html)
  inform native controls. Provide named choices, editable values and explicit
  confirmation when replacing notes. These are design references, not an
  accessibility certification.

## Acceptance questions

1. Can someone make a four-bar idea without knowing the notes of a chord?
   Does the piano roll show notes they can still move and delete?
2. Can an agent discover an editable track, generate notes and a filter
   sweep, then deliver a new project without changing the source or its media?
3. Does an ambiguous track name, stale revision, invalid point or feedback
   cycle leave the source and existing destinations alone?
4. Does the filtered sound actually differ from an unfiltered render of
   the same notes? Does it stay identical across render block sizes?
5. Can the recipient reopen the copy, inspect the curve, load the pattern
   in Studio and make their next edit without a running agent?

## Boundaries for further automation

**Plugin parameters and instruments.** [CLAP parameters](https://github.com/free-audio/clap/blob/main/include/clap/ext/params.h)
carry individual capabilities and stable IDs. A numeric value alone does
not tell us that a parameter can safely change during playback. Query
`CLAP_PARAM_IS_AUTOMATABLE`, respect stepped values and range, and address
events with the plugin's parameter ID rather than its current index. Persist
the device state using the [state extension](https://github.com/free-audio/clap/blob/main/include/clap/ext/state.h)
on the main thread. A change to [reported latency](https://github.com/free-audio/clap/blob/main/include/clap/ext/latency.h)
can require a restart. Test a save, reinstantiate and render with known
changes before enabling direct plugin automation in project recipes.

**Recording alignment.** CPAL distinguishes the instant the input was
[captured](https://docs.rs/cpal/0.18.2/cpal/struct.InputStreamTimestamp.html)
from the predicted [playback instant](https://docs.rs/cpal/0.18.2/cpal/struct.OutputStreamTimestamp.html).
Callback arrival time alone is not the delay between those two instants.
Verify the clocks share a time base, compare a loopback measurement with
the prediction and check drift across several minutes. A saved edit to a
recorded clip must not assume hardware timing from the machine that later
opens the file.
