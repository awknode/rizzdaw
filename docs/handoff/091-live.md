# Native Rune instrument workflow · development only

Frozen 0.9.1 remains on publication HOLD. [Assignments](091-queue.md). Round 2 was on `7e906e2c`. Round 3 was on `4f9ccfa92ca69f6f0e7c0910af5c95319457a985`. No independent merge for musicians.

### Round 7 · Studio composition and delivery

[Joint assignment for Baba and Windows QA](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7896893960) · [Engineering inventory and verification](091-round7-engineering.md).

Use `302ca335afd2ef5d706b452d556c501e0b0ff8a6`, tree `c441a8e7a9409d27d03c15a53d8e821d3f5913bb`, on `task/rune-live-integration`. Use that commit even if a branch advances. Start Studio at 1920×1080 or larger. Use scratch copies and fresh output names.

**Baba — make a new piece.** From an empty project, use the native GUI, musical typing and pointer for the entire journey. Choose your own arrangement, including direct Forge, drums, automation and a fixed audio clip. Replace a sound on a written part, edit the notes, change tempo both ways, mix, save, close, reopen and deliver Mix + stems. Report any obstacle that would require external editing, generated MIDI or a CLI workaround. Keep original audio, projects and screenshots private.

- Across at least two adjoining clips, count intended attacks before writing, then compare placed, reopened and heard attacks. Note the first differing clip, pitch, beat, gesture and status message. Distinguish a refused edit from a trimmed attack or a lost stored note. Check a held note through the boundary.
- With Notes focused, P picks pitch/velocity, O onset, Q a representable written duration. B/C find the previous/next free step for the whole voicing. Shift+End carries to a clear adjoining clip; click **Insert** to write. For a phrase, Ctrl+C, Shift-click an empty cell to anchor, then Ctrl+Shift+V across clips. Ctrl+V stays local. L loops the played selection; Shift+Enter seeks.
- For plain audio, raise the Clip inspector to see Fades. Type milliseconds at in/out; inspect actual duration before Enter, or cancel with Escape. Check beat start, audible end and fades after tempo changes. Fixed PCM keeps its duration; an unrepresentable change should leave the song intact. Compare the master estimate with playback and the completed render. Try Undo and confirm which render the result describes.

**Windows QA — verify the same source independently.** Carry headroom, Escape, inspector and any accepted duration checks. Exercise compact and full layouts, graphical note entry with typing armed, Snap at clip boundaries, floating inspector blur/close, Undo after a rejected grouped edit, and tempo changes with both fixed PCM and a live instrument. Check drum edits before save, reuse on reopen and preservation of prior saves. Confirm original hashes. State real vs null audio. Public reports are text only.

For engineering fixture coverage, carry the corrected explicit unknown-preset test. Any new Windows reproduction must verify the original factory label and nonempty settings, prove the label changed, then prove clearing the settings changed the fixture. A renamed complete embedded instrument should play. The empty unknown preset must fail explicitly. Compare validation, overview and rendering. Use disposable fixtures outside the musician exercise.

Optional precise seam control for QA: Night Market → Lanterns → first Lantern call, Ctrl+5 → Ctrl+Shift+G → `240 960` → Enter. Copy two attacks, Shift-click source tick 14880, then Ctrl+Shift+V. Expect one local attack and one at tick 0 of Over the roofs, one Undo. Q on the 360-tick first note should work; 194 ticks should refuse without replacing settings.

Carry Round 6 full productions, 24-preset recall and export retry. Report time to first sound, friction, first reproducible discrepancy, final counts, alignment, clipping and whether the piece could be finished entirely in Studio.

### Round 5 · Studio delivery exercise

One development revision for Windows QA and Baba: `74a13c755a6e95f081a236416aa33fc260d8164b`, tree `0407c7e9a2db400595dd81b7e089853dbaa4d395` on `task/rune-live-integration`. No combining branches. Use 1920×1080 first. Previous exact checks carry; concentrate on these changes:

1. Empty project → add Forge track → Rename, type immediately → Notes. Play a chord and edit multiple bars. Open Notes again, Ctrl+A then Shift+Up before clicking the grid, undo. Try Keys ± or Alt+wheel. Check the last note after entering 118 BPM at the tempo readout, then a faster tempo. Restore the intended tempo.
2. Browser → User presets… → select a folder or type its full path → Import. The two original [portable session JSON sounds](round5-sounds) are legacy-compatible test inputs. Search, favourite and apply one; confirm editable notes, undo and recall. For exact recipe coverage use a compatible portable export. Record any rejection of the private bank with its format; do not convert it silently.
3. Drums → + Drum Rack → + Variation. Real single click on each, save, reopen and edit independently. Count generated WAVs before edits, after a burst and after saving. On a live mono track verify exact Glide entry accepts 1.42 s, retry and Escape.
4. Output → Mix + stems → Enter path… → existing writable parent → confirm. On Linux exercise this without a portal; also try Cancel and an occupied mix filename. Check master and numbered stems for nonzero signal, equal frame lengths, alignment and preserved originals. Stems precede bus/return/master FX. Use a scratch copy of `examples/afterglow` for the four-source control.
5. On private production copies only: reopen and deliver both Glass Harbor variants. Record project, MIDI and sound identity, musical timing, performance and output evidence below. Keep the scored musician path GUI-only. Identify physical input and heard playback separately. The pointer keyboard remains in Windows integration.

[Exact source verification](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875940559): durable-only drum publication, recovery and clipboard tests passed. A synthetic 112 BPM excerpt produced eleven non-silent stems and one non-silent master, all 12,857 frames. Glass Harbor remains an independent production gate.

### Daily driver · Round 4 intake

Baba's independent report on `ee161cdfba9433e7f185dc741d82415e18f11759` closes **CLI live parity** (four patches + control, zero sample difference) and **Voice Glide** (2 s → M7 100%, 14+ intermediate pitch frames). Retain as regression evidence. The 1920×1080 run reached first note in 1.49 s and completed the repeat in 24.55 s (8 pass, 1 partial, 1 blocked); extra tasks 9 pass, 1 partial, 2 failed/blocked. Pinned GUI production stopped at a missing export portal. Separate full-length production is not proof of that path. No subjective listening result.

- [Matched before/after failures](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875684157): stationary Toggle across frames, exact Glide entry and notched wheel through `5a128ddf`.
- [Delivery](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875769044) `94df449f`: Output → Enter path below Render WAV, Bounce stems or Mix + stems. Confirm a new file or existing parent directory. Master and numbered sources publish together in a fresh folder. Afterglow: stereo 96,000 frames, peak 0.597, four aligned non-silent stems. [Variations and mono recall](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875783547). Native non-portal desktop and real production files remain separate gates.
- [Private fixture request](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7875677631): copies only, preserve originals, no public attachments. On receipt check both projects, 24-preset bank, minimal reproductions, 64 bars at 112 BPM, 2,386 notes, eight patch identities, eleven stems, 6,582,857 frames at 48 kHz. Record validation, save/reopen changes, first/last onsets, channel/level, callback deadlines, CPU, memory and disk. Preserve artist choices; spectral differences alone are not a synthesis fault.

### Live track mix · LX-WET-113

[Shared Windows QA and Baba checkpoint](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7875156891) `3210bc9fa2d7a5397094f4ace04557317a161b7d`, tree `ed768585f3e5d93202d39388d56fac4b8694f5cc`. [RE-WET-187](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7875150834) on this exact tree: 77/77 focused tests passed, including mixer 5, positions 4, Studio instrument 18, Forge node 29, audio 3, monitor 10, typing 1 and MIDI 7.

Use Notes typing or Record monitoring on a direct Forge track. Live notes join the scored instrument before track processing. Check a real insert, volume, hard left/right pan, mute and solo, then loop over an existing clip. A post-fader send should follow the fader; muting the track must leave no parallel dry signal. Lower the monitoring volume before comparing with the older quarter-level dry path.

The active plan must match both track and instrument IDs. Removing the track or replacing its instrument drops queued attacks; undo should require a new key press. The synth sleeps only after held gates, pedal, releases and fades clear. While stopped, the mix stays open for two seconds of downstream effects after synthesis; a long delay or reverb may outlast that window. Controller traffic alone must not prolong it. Validate hardware playback independently.

### Automation and transport · LX-MONITOR-106

[QA and Baba extension](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7874957670) `bcd2735a8be6e099c9806426ade4c4349539e7a5` tree `2a85e6c41148a9aa520dac5bed1533fd066793bf`. Add an oscillator-level sweep on a direct Forge track. Hold a chord in Notes or via Record monitoring. Play through the sweep, loop and seek. Listen for the change at the loop boundary without a second attack. At rest, move the playhead to either end and play again: the automation holds its value while oscillators, envelopes and LFOs keep moving. Explicit Stop releases the live keys.

[Before](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874861320): toggling a two-bar M5 lane changed 0 of 95,744 monitor samples. [After](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874948636): measured stopped peaks 0.0226 and 0.1043 at opposite ends; rolling signal distinct from both. Engine positions 4/4, Studio instrument 14/14, Forge node 29/29, monitor 9/9, typing 1/1 and MIDI 7/7 at `4c1d050a`. [Renderer 1/1](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874955161) on the test-only successor above, same-rate resize 128 → 5280 frames, one held key across a queued loop. Dry instrument signal: [inserts and pan](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874902772) are outside this path. Native desktop and physical listening remain separate.

### Live MIDI monitor · LX-INPUT-110

[QA and Baba extension](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7874439388) `51549a773dc5c5e4a73e20fa0bdb8c9f44dd6d6b`, tree `f06707bde1fce83328ca3f734079038153df4bc7`. Select a direct Forge instrument, then Record → Scan → Next input if needed → Connect → Monitor off. Wait for Monitor on. Silent driver identifies a null device. Record → Stop → Commit take adds one editable history entry. Cancel, changing tracks or losing focus silences the old monitor. A monitor-only overflow disarms monitoring and preserves capture; actual input loss fails the incomplete take.

The dry instrument uses the saved patch and manual macro bases including glide. Bend, wheel and channel pressure are live, instrument-wide; sustain extends recorded gates on its own channel. Automation, downstream effects and transport alignment are outside this comparison. The requested 4 ms wake interval is not a measured device latency.

[Input 15/15 and monitor 5/5](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874415464) on `d4286996`; [Studio MIDI 7/7, typing 1/1, engine 11/11](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874433342) on `51549a77`, including injected overlap, cancellation, same-name replacement, dry rack signal and guarded processing. Physical performance and native desktop verification remain open.

### Round 3 · Kinetic Amber

Baba reports 2.55 s first note in the software exercise, 977/977 notes after four preset changes, five live Forge instruments and three drums, 52 bars at 124 BPM. Studio WAV reported −11.2 LUFS, −1.4 dBTP, no clipped samples. Subjective listening and physical playback unconfirmed. Drum construction and stem production used helpers. The three-instrument ceiling did not recur.

| Finding | Engineering evidence and next check |
|---|---|
| CLI render | [RE reproduced](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874083464) 49,196 differing non-silent frames on `d2ce0653`. [RE verified byte-identical PCM](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874200725) on `e14d8409` with the same four-preset fixture, legacy flag unset. |
| Mono glide | Studio manual M7 mapped 0–250 ms over the saved patch. RE verified 1.42 s edit with overlap, detached and legato-only controls and retention of dedicated automation, 2/2. |
| Matrix and Browser | Windows fixes through `5914c03a` integrated at `540de7cb`. [Real Win32 dock miss](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7873673118) corrected in source at `f72f0b13`. [RE verified](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874225690) Runtime Browser 9/9 including a live Ballast hit, sticky Matrix and choice direction on `ff437f77`; native recheck pending. |
| Session | `f72f0b13` guarded Ctrl+Q, direct Browser tabs and Linux New fallback; verify no portal, dirty and cancel. `ff437f77` disambiguates new same-preset track names. |
| Production | [Multi-clip rejection confirmed](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874137039). `e14d8409` direct apply 2/2 and post-fader source stems with sidechains running, export 9/9 and Output 3/3. `22c93038` adds native drum creation, variation and concise Forge captions. |
| Other QA | [Voice inactive lanes and geometry](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7873879338) → WI-VOICE-41; [compact keyboard ceiling and slim collisions](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7874149851) plus [wheel granularity](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7874271478) → WI-SLIM-42. |

[Drum controller 9/9 and captions 1/1](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874241112) at `22c93038`; the focusable drum grid intercepted Variation. [Corrected interaction 5/5 and session 10/10](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874300666) at `ee161cdf` including cancellation of a template before opening another project. [Recovery](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7874271583) preserved original bytes and direct notes.

**[Successor exercise · QA and Baba](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7874299996):** `ee161cdfba9433e7f185dc741d82415e18f11759` (tree `512c65a7db13acf2463c99ef2413cba6834aa017`, `task/rune-live-integration`). The historical Round 3 result stays on `4f9ccfa9`. Use a separate new project. From Welcome → Empty project, add two Forge instruments and apply Ballast from the dock. Play an overlapping octave with mono glide set to 0 then 1.42 s. Add a second Matrix route, check Apply, and return to the roll. In Drums → + Drum Rack → + Variation, edit the same kick step differently in each bar, switch clips, undo/redo, save and reopen. Render the same range as a full mix and as stems via Output. Check alignment and sidechain action; post-fader stems exclude downstream bus/return/master effects. Try Ctrl+Q with unsaved edits on Automation, cancel, then continue editing. Record first failure and separate software input from heard audio.

| Baba Round 2 | Investigation and acceptance |
|---|---|
| BABA2-01 | [Loader 6/6](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7871957082): signed route value, then normalized set override 2x−1. No canonicalization. RE-INVERSE-115 covers GUI/CLI round trips and render. |
| BABA2-02 | RE-PRESET-112, LX-SOURCE-102. Legacy Apply can print; assignment must preserve MIDI, patch, IDs, undo and saved edits. |
| BABA2-03 | Explicit Forge track with editable starter phrase; independent of destructive conversion. |
| BABA2-04 | LX-BARS-105, RE-LENGTH-110. Visible length and final tick, no silent truncation. |
| BABA2-05 | QA-ROLL-56 first: new viewport, octave controls and hidden attack cues. |
| BABA2-06 | WI-DOCK-36 second route, tabs and Apply at 1080p. |
| BABA2-07 | WI-CHOICES-37 direction and focus. |
| BABA2-08 | WI-LABELS-38 long values, oscillator/envelope collisions. |
| BABA2-09 | WI-QUIT-39 automation, focus, dirty work and pass guard. |
| BABA2-10 | RE-RANGE-111, LX-RANGE-103 destination, name, loop and full range. |
| BABA2-11 | Eligible paths vs deliberate temporary, recovery and staging exclusions. Retest relocation, cancel and pin on actual desktop. |
| BABA2-12 | LX-SPACE-104 verify actual field content and caret for two words independently of shortcut routing. |
| BABA2-13 | RE-BEAT-114 inspect documented schema before classifying 32-step stdin. |

## Combined checkpoint and evidence

- [QA/Baba handoff](https://github.com/mojomast/rizzdaw/pull/7#issuecomment-7872377720) at `4f9ccfa92ca69f6f0e7c0910af5c95319457a985`, tree `84784876e14382e98278d008682270a93fbacc40`. Open Tracks → + Forge instrument, then play A D G in Notes. Computer keys cover C4–C5. Use a scratch project for this development-only instrument contract. No independent merge.
- [RE-KEYS-129](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7872362261): Linux typing 1/1, Notes 23/23, engine 7/7 inclusive of 192,000-frame host-neutral parity. No COM, microphone, physical input, listening, visible desktop or 60-second first-note claim.
- [Four-part recall, WAV and literal spaces](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7872450567): the rejection was on a legacy print. On successor `2c66bdcb6aad988b716adc1b5c056cbe807c4c86`, an unsafe change to print automation is refused before publication, direct MIDI M1 round trips and quartet + curved FX passes. `d6f337af6f6a096dc965ee33845cfdb964fc880e` added explicit WAV chooser; tests use Rune dialog responses. Native portal remains open.
- [256-frame capacity CSV](https://github.com/mojomast/rizzdaw/blob/d0af9564e5e4fd8526f478f9c3da853a4a649f03/docs/evidence/forge-capacity-256.csv): 48 kHz, alternating Wobble 1/8T and Parade Float, isolated serial generations on a cloud VM. Mean load idle/active/sustained: 4 = 2.8/22.7/12.2%; 8 = 4.2/37.6/24.4%; 16 = 8.2/80.5/49.1%. First active run missed 14/1/323 out of 1,125 blocks per cell. [Repeat with exact edge classification](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7872468992): 16 active missed 178 between edges, 1 attack, 0 releases. No proof of a three-track cap or safe real-device maximum. Preserve budgets.
- [BABA2-13](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7872020184): production CLI accepted a valid 32-step stdin score; 4–16 pads required. Reproduce with exact original input before treating this as a parser defect.

## Baba acceptance

Time from blank session to audible note (goal ≤60s). Hold/release, play a chord with pointer or typing, edit multiple bars, duplicate, transpose and snap, replace preset without losing notes. Build four independent instruments, automate, add effects, save/close/reopen, edit originals and render to chosen range and destination. No CLI, prebuilt MIDI or manual project edits. Log 1920×1080 native GUI separately from synthetic input, physical devices and subjective listening. Record exact revision and first failure.
