# Link design notes

## Know what the musician authorized

The [MCP tools specification](https://modelcontextprotocol.io/specification/2025-06-18/server/tools)
recommends keeping a person in control of tool use. A saved-project operation
and a transport request have very different consequences. Reading the
current playhead should not require granting permission to play sound.
Similarly, being able to create new songs in a workshop should not let a
client control the active session.

- Offer status separately from transport. Let the musician end the link
  in the desktop UI. Keep pairing information outside the shared workshop.
- Keep the local bridge on IPv4 loopback. Give each connection a deadline
  and each message a size limit. Do not put network or JSON work in the
  audio callback. Report acceptance separately from observed playback.
- Use stable, named operations rather than screen coordinates or keypresses.
  Report position in 960 PPQ ticks to match `inspect`, clip edits and
  automation. Bar three starts at tick 7,680 in the 4/4 grid.

## Hear and understand edits

The [WAI dialog guidance](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/)
describes focus handling and Escape. The desktop implementation uses native
egui controls. Every option needs a name and a visible effect beyond a color
change. Describe an edit before applying it, preserve existing work, and
derive the saved recipe and the applied change from the same proposal.

A drum draft is editable data. A printed bar is audio. A project containing
both must round-trip them independently: changing a velocity in the grid
must not rewrite audio someone already mixed. Use explicit filenames for
sample loads and never follow an embedded rack path when inspecting a song.

## Check the timing of a take

[CPAL's input timestamp](https://docs.rs/cpal/0.18.2/cpal/struct.InputStreamTimestamp.html)
distinguishes the time of capture from callback arrival. Comparing two WAVs
can measure the offset of their content, but cannot identify which device,
driver, performer or editing decision caused it. The [cross-correlation
example](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.correlate.html)
illustrates detecting a known signal in noise. Use independent signals in
tests, including weak and ambiguous matches. A recording delayed by 600
frames at 48 kHz is 12.5 ms late. Its compensating move is earlier.

## Instrument changes within a print

CLAP separates [parameter metadata and automation flags](https://github.com/free-audio/clap/blob/main/include/clap/ext/params.h),
[time-ordered events](https://github.com/free-audio/clap/blob/main/include/clap/events.h)
and [main-thread state](https://github.com/free-audio/clap/blob/main/include/clap/ext/state.h).
Resolve IDs and ranges against the trusted instance. Parameter changes at
the start of a note should reach it before the note-on. Keep the original
default print available for instruments without automation or saved state.
Project inspection must not start native plugin code.
