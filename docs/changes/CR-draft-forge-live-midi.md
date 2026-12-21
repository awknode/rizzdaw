# CR draft — editable Forge MIDI tracks

## Reason

Studio integration phase C (R-P2-02, R-ENG-06, R-RT-01) needs arrangement
notes to remain editable and playable after a native instrument is assigned.

## Old behaviour

CR-014 admits a native instrument only with a verified compatibility print.
An enabled, verified slot replaces its one wrapper clip. Disabled slots and
readers unable to verify the source play the backing audio.

## New behaviour

Opt in with track extension `"org.rizzdaw.live-midi": 1` (integer) alongside
the existing `org.rizzdaw.forge` slot. The track may be empty or contain
ordinary `org.rizzdaw.pattern` v1 synth MIDI clips. Their media references
remain part of the project; they supply timing metadata, not Forge audio.
Reject mixed audio, nested score wrappers and unresolved project inputs.
Use the existing score timing and lane allocator (256 clips, 4096 encoded
notes, 32 simultaneous voices per track) and canonical project patch binder.
Compile once per plan at the device/render rate. The marked slot owns all
notes: no second clip synth, compatibility print, or WAV resolution. A
disabled marked slot is silent. Invalid enabled modeled sources fail plan
compilation. All unmarked slots retain CR-014 verification and fallback.

## Affected crates and tasks

`rizz-engine` (T-13), `rizzdaw-cli` project codec (T-24), Studio assignment
and MIDI editing, and the persistence/contract owners (T-12, T-02).

## Compatibility impact

No Rust type, schema-version, or migration change. Existing unknown-field
passthrough carries the marker. Older readers or codecs without this policy
may leave the slot opaque and play the clip's ordinary synth sound instead;
there is no sonic compatibility guarantee for this opt-in mode. Update the
CR-014 disabled-slot documentation on acceptance. Saving modeled slots still
requires a Forge-aware codec and canonical JSON. Existing printed projects
remain unchanged (R-FILE-04).

## Checks to rerun

Run `./scripts/check.ps1`, the engine Forge score, print, detached MIDI and
offline tests, CLI project codec round trips and Studio assign/edit/undo/
save/reopen/export journeys. Include invalid markers and damaged prints.

## Status

Draft — 2026-12-19. Awaiting integrator approval.
