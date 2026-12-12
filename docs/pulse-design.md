# Pulse · shared rhythm and listening tools

## A bar that survives the handoff

The desktop and agent should agree on a small, inspectable musical object.
Use four independent pad lanes rather than a list of mutually exclusive
steps. A kick and a hat must be able to sound on the same sixteenth note.
Store velocity in 1–127 and use 0 for a rest. Keep the source sample outside
the recipe: loading a recipe must never silently choose a local file.

The [Web Audio source scheduling model](https://www.w3.org/TR/webaudio/#AudioBufferSourceNode)
separates the source offset from the time a sound should play. Slice edges
divide the original sound; tempo and swing move the trigger. At 120 BPM
and 48 kHz the 16 sixteenth notes occupy exactly 96,000 frames. A 25% swing
delays the second sixteenth from frame 6,000 to 7,500. At noninteger frames
per step calculate each onset from the bar origin to avoid drift.

For a grid with many repeated cells, [keyboard access](https://www.w3.org/WAI/WCAG22/Understanding/keyboard.html)
and [non-color cues](https://www.w3.org/WAI/WCAG22/Understanding/use-of-color.html)
matter as much as touch targets. Distinguish rests from accents, label the
four beats, and let a musician audition a sound before printing it.

## Measure the file that will actually be heard

[ITU-R BS.1770-5](https://www.itu.int/rec/R-REC-BS.1770-5-202311-I/en)
defines separate measures of programme loudness and true peak. Samples at
or above digital full scale are a useful signal to check gain staging, but
sample peak alone cannot measure intersample overs. A stereo signal with
identical channels should have correlation +1, inverted channels −1 and
silence no meaningful correlation. Do not recommend clipping a quiet mix
to reach a fixed loudness target. Use a known signal and silence to test
measurement rather than relying on plausible-looking values in the UI.

## Recording and instruments

[CPAL capture timestamps](https://docs.rs/cpal/0.18.2/cpal/struct.InputStreamTimestamp.html)
distinguish capture from callback arrival. Split takes at absolute frame
boundaries after the count-in, outside the callback. Preserve the original
recording if any step fails. A fixed-length take is not proof of alignment
between independent hardware clocks.

CLAP requires [sample-ordered events](https://github.com/free-audio/clap/blob/main/include/clap/events.h)
and [state operations on the main thread](https://github.com/free-audio/clap/blob/main/include/clap/ext/state.h).
Keep native code execution out of project inspection. Check trusted plugin
identity independently of the saved project, and test a generated score
with the original fixture before attempting third-party instruments.

## Agent interface

The [MCP tool specification](https://modelcontextprotocol.io/specification/2025-06-18/server/tools)
supports structured results. Use a typed, bounded input for each musical
operation. Treat song and sample names as data. A local bridge needs an
explicit workshop boundary, read-only discovery and guarded new-file writes.
