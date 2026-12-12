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
