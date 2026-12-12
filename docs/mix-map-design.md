# Mix Map · design decisions and review protocol

The map answers three questions: **what am I hearing, where does it go,
and how can I change it back?** Use the same names on the canvas, in the
mixer and in the arrangement. The example project uses Drums, Bass,
Chords and Lead so a listener can identify a part without knowing the
terminology of a mixing desk.

## One action, two ways to do it

The design follows [WCAG 2.2 on drag alternatives](https://www.w3.org/WAI/WCAG22/Understanding/dragging-movements.html),
[keyboard operation](https://www.w3.org/WAI/WCAG22/Understanding/keyboard.html),
[target size](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html)
and [use of color](https://www.w3.org/WAI/WCAG22/Understanding/use-of-color.html).
These are design references for a native application, not a conformance claim.

- Make a connection directly or select its destination by name. A precise
  pointer movement should not be a prerequisite for routing sound.
- Treat 24 logical points as a minimum target for independent interactive
  controls, with spacing around small ports. Prefer larger rows for common
  operations. Test both pointer and keyboard selection.
- Distinguish a destination, a copy and a control link through their text,
  endpoints and connector treatment. Do not rely on hue alone.
- Explain a change in terms of the selected sounds. A compressor detector
  is easier to hear when the listener can ask for less bass under a drum hit.
- Preserve the user's mix on cancel, rejected cycles, undo and reopen. Card
  placement is visual metadata; it must never change rendered samples.

## Sound model

The [PipeWire graph overview](https://docs.pipewire.org/page_overview.html)
describes directed nodes and ports. Here, a link is an internal project
connection between stable track IDs. It does not change OS audio routing.

| Decision | Audible consequence |
|---|---|
| One main destination | A group receives the sound instead of doubling it at the output. |
| One optional post-fader send | A second path receives a level-controlled copy. A wet-only return avoids another copy of the dry signal. |
| One optional ducking source | Another track controls gain reduction. Its samples never enter the destination through the control link. |
| Acyclic dependency order | Reject paths that feed themselves, including indirect control cycles. Internal echo feedback is confined to the effect. |
| Relative level and pan curves | Existing faders remain useful. A zero-offset curve leaves their settings alone. |

The [Web Audio automation specification](https://www.w3.org/TR/webaudio/#dom-audioparam-linearramptovalueattime)
is a useful reference for scheduled ramps. Convert absolute project ticks
to sample positions outside the callback. Check edits at intermediate
positions, after seeks, at a loop wrap, and on either side of block
boundaries. Reserve all delay lines before playback. Delay compensation
aligns parallel paths without removing an intentional musical echo.

## Acceptance session

Use a fresh copy of `examples/afterglow/Afterglow-Mix.rizz.json`.

1. At 1280×720, identify where the bass goes, which two sounds share a
   fader and which sound has an echo. Repeat with a larger window and at
   higher OS scaling. Check label clearance, focus, and access to offscreen
   items. Try a long track name and a project without tracks.
2. Mute the rhythm group, listen for both parts to drop out, then undo.
   Turn off just the Lead's copy and compare the dry tone. Remove the Bass
   control link; the drum's own level should remain the same.
3. Change a route without dragging. Then try the cable gesture. Attempt an
   indirect loop; compare the state and undo history before and after.
4. Move a card, edit the level curve, save and reopen. Check that a cleared
   connection stays cleared even if it was present in the original file.
5. Run `python3 scripts/check-mix-map.py` against the debug CLI. The script
   changes each path separately, checks the actual exported audio, then
   checks silence, layout neutrality and 64/512/4096-frame block sizes.

For usability review, give a first-time participant the song and three tasks:
“turn down drums and bass together”, “add echo to the lead”, “put it back”.
Observe attempts, misroutes and where they ask for help before explaining
any terminology. Automated checks cannot substitute for this listening session.
