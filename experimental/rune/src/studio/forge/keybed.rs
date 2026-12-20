//! Pointer keybed on the shared monitor: the VM contract owns key geometry,
//! note ownership and hold lifetimes; this host owns pixels, voice routing
//! and the note-id namespaces. Keybed input is editor-local audition — it
//! must never dirty the draft, enter undo or publish a document edit.
//!
//! Host-owned note ids live at 0x30000+ for pointer owners and 0x10000+ for
//! physical (typing) owners, staying distinct from the MIDI input namespace
//! (0x20000..0x207ff) so mixed releases retire exactly the right voice.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use rizz_core::Track;
use rizz_vm::forge::keybed::{Keybed, KeybedIntent, KeybedOwner, KeybedPointerButton, keybed_view};
use rizzdaw_rune::controller::monitor::{Input, Voice};
use rizzdaw_rune::design::{CAPTION, LABEL, Tokens};
use rune::{Color, El, Phase, col, el, text};

use super::super::Studio;

/// The one pointer this host surfaces to the contract model. Rune drags
/// capture the mouse, so a single owner id is exact for mouse input; the
/// namespace separation from typing and MIDI happens at note-id translation.
const POINTER: u64 = 1;
const POINTER_NOTE_BASE: i32 = 0x30000;
const TYPING_NOTE_BASE: i32 = 0x10000;

fn band(owner: KeybedOwner) -> i32 {
    match owner {
        KeybedOwner::Pointer(_) => POINTER_NOTE_BASE,
        KeybedOwner::Physical(_) => TYPING_NOTE_BASE,
    }
}

/// Immutable preparation snapshot: the worker thread reads only these owned
/// values, and the poll loop revalidates them against live state before the
/// prepared voice is allowed anywhere near the monitor.
struct Snapshot {
    patch_json: String,
    rate: u32,
    bpm: f64,
}

#[derive(Default)]
pub struct State {
    model: Keybed,
    /// Preparation or installation failed: the monitor is unavailable this
    /// session. Sticky so a dead audio device never spins the worker.
    failed: bool,
    target: Option<Snapshot>,
    preparing: Option<Receiver<Result<Voice, String>>>,
    ready: bool,
    /// Token to its opening pitch and host note id: contract NoteOff intents
    /// correlate by token alone, while engine releases need both. Two owners
    /// holding one pitch keep independent tokens, so mixed releases retire
    /// exactly the opening they belong to.
    opens: BTreeMap<u64, (u8, i32)>,
}

impl State {
    /// Read-only contract model access for status surfaces and tests.
    pub fn model(&self) -> &Keybed {
        &self.model
    }

    /// A prepared monitor instrument is installed on the session's track:
    /// live input can sound at any moment, so meter telemetry must keep
    /// flowing even while the transport is stopped.
    pub fn live(&self) -> bool {
        self.ready
    }

    /// Translate contract intents into monitor input events. Opens record
    /// their pitch/id pair first so a NoteOff in the very same batch still
    /// resolves exactly.
    fn translate(&mut self, intents: &[KeybedIntent]) -> Vec<Input> {
        let mut events = Vec::with_capacity(intents.len());
        for intent in intents {
            match *intent {
                KeybedIntent::NoteOn {
                    token,
                    owner,
                    key,
                    velocity,
                } => {
                    let id = band(owner) + (token.0 % 0x8000) as i32;
                    self.opens.insert(token.0, (key, id));
                    events.push(Input::NoteOn {
                        sample: 0,
                        channel: 0,
                        pitch: key,
                        note_id: id,
                        velocity: velocity as f32 / 127.,
                    });
                }
                KeybedIntent::NoteOff { token } => {
                    if let Some((pitch, id)) = self.opens.remove(&token.0) {
                        events.push(Input::NoteOff {
                            sample: 0,
                            channel: 0,
                            pitch,
                            note_id: id,
                        });
                    }
                }
            }
        }
        events
    }

    fn send(
        &mut self,
        ctl: &mut rizzdaw_rune::controller::DocumentController,
        intents: Vec<KeybedIntent>,
    ) {
        let events = self.translate(&intents);
        if events.is_empty() {
            return;
        }
        if self.ready && ctl.monitor_inputs(&events).is_err() {
            ctl.panic_monitor();
        }
        // Not ready yet: the model still owns the holds, and the post-install
        // replay in poll re-opens anything pressed during preparation —
        // the same late-attack discipline typing uses.
    }

    /// Every loss boundary: retire the contract holds exactly once, then make
    /// sure the audio side drops anything already playing or queued.
    pub fn retire(&mut self, ctl: &mut rizzdaw_rune::controller::DocumentController) {
        let intents = self.model.close();
        self.send(ctl, intents);
        ctl.panic_monitor();
        self.opens.clear();
        self.ready = false;
        self.failed = false;
        self.target = None;
        self.preparing = None;
    }

    /// Blur-style loss: retire holds through the contract's exact-once blur
    /// path but keep the preparation target — visibility can return without
    /// an instrument change.
    pub fn loss(&mut self, ctl: &mut rizzdaw_rune::controller::DocumentController) {
        let intents = self.model.blur();
        self.send(ctl, intents);
        ctl.panic_monitor();
        self.opens.clear();
    }
}

/// The keybed auditions the committed instrument of the track its editor
/// session is bound to. Eligibility mirrors the session's own bound check:
/// an enabled native instrument slot on the target track.
fn eligible_track(s: &Studio, e: &super::editor::Editor) -> Option<Arc<Track>> {
    if !e.current(s) {
        return None;
    }
    let target = e.draft.target();
    let track = s.song.doc().track(target.track)?;
    let slot = track.native_instrument()?;
    (slot.enabled && slot.id == target.slot && !rizz_engine::freeze::is_frozen(track))
        .then(|| Arc::clone(track))
}

/// Prepare on a worker thread: voice compilation is heavy enough to stall
/// the frame, and the monitor contract documents worker-side preparation.
fn prepare(state: &mut State, track: Arc<Track>, patch_json: String, rate: u32, bpm: f64) {
    state.ready = false;
    let worker = track.clone();
    let (txc, rxc) = mpsc::channel();
    std::thread::Builder::new()
        .name("forge-keybed".into())
        .spawn(move || {
            let prepared =
                Voice::prepare_for_track(&worker, rate, rizz_engine::forge_studio::MAX_FRAMES)
                    .map_err(|_| "Cannot prepare this Forge instrument for live input".to_string());
            let _ = txc.send(prepared);
        })
        .ok();
    state.target = Some(Snapshot {
        patch_json,
        rate,
        bpm,
    });
    state.preparing = Some(rxc);
}

/// Per-frame lifecycle: keep the prepared voice following the session's
/// committed instrument, install it once ready, and retire everything the
/// moment eligibility is lost. Returns true when visible state changed.
pub fn poll(s: &mut Studio, tx: &mut rune::Tx) -> bool {
    // Phase 1, shared borrows: is the session's instrument still exactly the
    // one any prepared voice was built from?
    let track = match s.forge.editor.as_ref() {
        Some(e) => eligible_track(s, e),
        None => None,
    };
    let rate = s.song.ctl.render_rate();
    let stale = {
        let Some(e) = &s.forge.editor else {
            return false;
        };
        let kb = &e.keybed;
        match (&track, &kb.target) {
            (None, _) => kb.target.is_some() || kb.ready || kb.preparing.is_some(),
            (Some(_), None) => false,
            (Some(track), Some(target)) => {
                track
                    .native_instrument()
                    .is_none_or(|slot| slot.patch_json != target.patch_json)
                    || target.rate != rate
            }
        }
    };
    if stale {
        let ctl = &mut s.song.ctl;
        if let Some(e) = &mut s.forge.editor {
            e.keybed.retire(ctl);
        }
        return true;
    }

    // Phase 2: reap preparation. Field-split borrows keep the editor session
    // and the controller independent.
    let has_preparing = s
        .forge
        .editor
        .as_ref()
        .is_some_and(|e| e.keybed.preparing.is_some());
    if has_preparing {
        let result = {
            let e = s.forge.editor.as_mut().expect("checked above");
            let rx = e.keybed.preparing.as_ref().expect("checked above");
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    tx.wake_after(std::time::Duration::from_millis(8));
                    return false;
                }
                Err(_) => {
                    e.keybed.preparing = None;
                    Err("Forge keybed preparation stopped".to_string())
                }
                Ok(result) => {
                    e.keybed.preparing = None;
                    result
                }
            }
        };
        // A late preparation must never install over a stale instrument: the
        // staleness check above ran first this frame, so a voice landing here
        // still matches the live track.
        let e = s.forge.editor.as_mut().expect("checked above");
        let ctl = &mut s.song.ctl;
        let kb = &mut e.keybed;
        let Some(target) = &kb.target else {
            return true;
        };
        let rate = target.rate;
        let bpm = target.bpm;
        match result {
            Ok(mut voice) => {
                voice.set_transport(bpm, 0, 0.);
                // Route through the session's own track: the measured bus
                // carries the audition through inserts, fader, pan and mute
                // exactly like scored material, so the track and master
                // meters measure it even while the transport is stopped.
                let installed = match &track {
                    Some(track) => ctl.install_track_monitor(voice, rate, track),
                    None => Err(anyhow::anyhow!("Instrument changed · play again")),
                };
                match installed {
                    Ok(()) => {
                        kb.ready = true;
                        // Pressed during loading? Never lose the attack:
                        // replay the still-held openings in contract order,
                        // exactly as typing does. Opens already recorded the
                        // pitch and host id at NoteOn time.
                        let events: Vec<Input> = kb
                            .model
                            .holds()
                            .filter_map(|h| {
                                kb.opens.get(&h.token.0).map(|&(pitch, id)| Input::NoteOn {
                                    sample: 0,
                                    channel: 0,
                                    pitch,
                                    note_id: id,
                                    velocity: h.velocity as f32 / 127.,
                                })
                            })
                            .collect();
                        if !events.is_empty() && ctl.monitor_inputs(&events).is_err() {
                            ctl.panic_monitor();
                        }
                    }
                    Err(_) => {
                        kb.opens.clear();
                        kb.failed = true;
                    }
                }
            }
            Err(_) => {
                kb.opens.clear();
                kb.failed = true;
            }
        }
        return true;
    }

    // Phase 3: nothing prepared yet — start the worker.
    let needs_prepare = s
        .forge
        .editor
        .as_ref()
        .is_some_and(|e| e.keybed.target.is_none() && !e.keybed.ready && !e.keybed.failed);
    if needs_prepare && let Some(track) = track {
        let patch_json = track
            .native_instrument()
            .map(|slot| slot.patch_json.clone())
            .unwrap_or_default();
        let bpm = s.song.doc().tempo().get();
        let e = s.forge.editor.as_mut().expect("checked above");
        prepare(&mut e.keybed, track, patch_json, rate, bpm);
        tx.wake_after(std::time::Duration::from_millis(8));
        return true;
    }
    false
}

/// Pointer press on a key cell: the contract model owns the hold, the host
/// forwards intents. Rune captures the drag, so the release always lands.
pub fn key_down(s: &mut Studio, key: u8) {
    let ctl = &mut s.song.ctl;
    let Some(e) = &mut s.forge.editor else { return };
    let kb = &mut e.keybed;
    if let Ok(intents) = kb
        .model
        .pointer_down(POINTER, key, KeybedPointerButton::Primary)
    {
        kb.send(ctl, intents);
    }
}

pub fn key_up(s: &mut Studio) {
    let ctl = &mut s.song.ctl;
    let Some(e) = &mut s.forge.editor else { return };
    let kb = &mut e.keybed;
    let intents = kb.model.pointer_up(POINTER, KeybedPointerButton::Primary);
    kb.send(ctl, intents);
}

pub fn key_cancel(s: &mut Studio) {
    let ctl = &mut s.song.ctl;
    let Some(e) = &mut s.forge.editor else { return };
    let kb = &mut e.keybed;
    let intents = kb.model.pointer_cancel(POINTER);
    kb.send(ctl, intents);
}

/// Session end, window blur, modal capture: retire everything exactly once.
pub fn host_loss(s: &mut Studio) {
    let ctl = &mut s.song.ctl;
    if let Some(e) = &mut s.forge.editor {
        e.keybed.loss(ctl);
    }
}

// ---------------------------------------------------------------------------
// View: contract geometry rendered with host chrome. The shared frame lays
// out controls, keys and status in one coordinate system; pixels, colors
// and input routing stay here.

/// Height the playable surface reserves for the keybed strip.
pub(super) fn required_height(_width: f32) -> f32 {
    // Frame height is octave-independent: controls band, keyboard band and
    // status line share one vertical budget at every octave.
    rizz_vm::forge::keybed::keybed_required_height(rizz_vm::forge::keybed::KEYBED_MINIMUM_WIDTH, 4)
        .unwrap_or(170.)
        + 8.
}

fn step_button(
    t: Tokens,
    key: &str,
    label: &str,
    x: f32,
    y: f32,
    act: impl Fn(&mut Studio) + 'static,
) -> El {
    super::super::fx::button(t, key, label, 22., false, true, act)
        .h(22.)
        .absolute(x, y)
}

/// The keybed surface for the playable panel: contract controls, the
/// two-tier keyboard and the status line, all at shared-frame coordinates.
pub(super) fn view(_s: &Studio, e: &super::editor::Editor, t: Tokens, w: f32) -> El {
    let kb = &e.keybed;
    let width = (w - 28.).max(rizz_vm::forge::keybed::KEYBED_MINIMUM_WIDTH);
    let height = required_height(w) - 8.;
    let view = keybed_view(kb.model(), width, height).expect("width and height valid");
    let live = kb.ready;

    let mut surface = el()
        .key("forge-keybed-keys")
        .size(width, view.frame.height.max(height));

    // Octave control: stepper buttons inside the contract bounds, value in
    // the middle. The control band is wide enough for the trio at both
    // compact and expanded sizes.
    let octave = &view.octave_control;
    let (ox, oy, ow) = (octave.bounds.x, octave.bounds.y, octave.bounds.width);
    let oh = octave.bounds.height;
    surface = surface
        .child(step_button(
            t,
            "forge-keybed-octave-down",
            "-",
            ox,
            oy + (oh - 22.) / 2.,
            |s| {
                if let Some(e) = &mut s.forge.editor {
                    e.keybed.model.octave_down();
                }
            },
        ))
        .child(
            text(octave.value_text.clone())
                .font(LABEL)
                .color(t.text)
                .key("forge-keybed-octave-value")
                .label(octave.accessibility_label.clone())
                .absolute(ox + 26., oy + (oh - 14.) / 2.),
        )
        .child(step_button(
            t,
            "forge-keybed-octave-up",
            "+",
            ox + ow - 22.,
            oy + (oh - 22.) / 2.,
            |s| {
                if let Some(e) = &mut s.forge.editor {
                    e.keybed.model.octave_up();
                }
            },
        ))
        .child(
            text("Octave")
                .font(CAPTION)
                .color(t.secondary)
                .key("forge-keybed-octave-label")
                .absolute(ox + 26., oy + oh - 12.),
        );

    let velocity = &view.velocity_control;
    let (vx, vy, vw) = (velocity.bounds.x, velocity.bounds.y, velocity.bounds.width);
    let vh = velocity.bounds.height;
    surface = surface
        .child(step_button(
            t,
            "forge-keybed-velocity-down",
            "-",
            vx,
            vy + (vh - 22.) / 2.,
            |s| {
                if let Some(e) = &mut s.forge.editor {
                    e.keybed.model.step_velocity(-8);
                }
            },
        ))
        .child(
            text(velocity.value_text.clone())
                .font(LABEL)
                .color(t.text)
                .key("forge-keybed-velocity-value")
                .label(velocity.accessibility_label.clone())
                .absolute(vx + 26., vy + (vh - 14.) / 2.),
        )
        .child(step_button(
            t,
            "forge-keybed-velocity-up",
            "+",
            vx + vw - 22.,
            vy + (vh - 22.) / 2.,
            |s| {
                if let Some(e) = &mut s.forge.editor {
                    e.keybed.model.step_velocity(8);
                }
            },
        ))
        .child(
            text("Velocity")
                .font(CAPTION)
                .color(t.secondary)
                .key("forge-keybed-velocity-label")
                .absolute(vx + 26., vy + vh - 12.),
        );

    let pedal = &view.pedal_control;
    let pedal_on = pedal.active;
    surface = surface.child(
        super::super::fx::button(
            t,
            "forge-keybed-pedal",
            "Pedal",
            pedal.bounds.width - 8.,
            pedal_on,
            true,
            |s| {
                let ctl = &mut s.song.ctl;
                if let Some(e) = &mut s.forge.editor {
                    let kb = &mut e.keybed;
                    let next = !kb.model.pedal();
                    let intents = kb.model.set_pedal(next);
                    kb.send(ctl, intents);
                }
            },
        )
        .h(pedal.bounds.height - 8.)
        .help("Momentary sustain: held notes release when the pedal lifts")
        .absolute(pedal.bounds.x + 4., pedal.bounds.y + 4.),
    );

    // Keys: contract bounds inside the keyboard area; black keys overlay
    // whites exactly where the frame puts them. Press states come from the
    // contract view — the host never derives ownership.
    for key in &view.white_keys {
        surface = surface.child(key_cell(key, t, true));
    }
    for key in &view.black_keys {
        surface = surface.child(key_cell(key, t, false));
    }

    surface = surface
        .child(
            text(view.status_text.clone())
                .font(CAPTION)
                .color(t.secondary)
                .max_lines(1)
                .key("forge-keybed-status")
                .label(view.accessibility_status.clone())
                .absolute(view.frame.status_bounds.x, view.frame.status_bounds.y),
        )
        .child(
            text(if live {
                "live"
            } else if kb.failed {
                "monitor unavailable"
            } else {
                "preparing…"
            })
            .font(CAPTION)
            .color(if live { t.accent } else { t.secondary })
            .key("forge-keybed-live")
            .absolute(
                view.frame.status_bounds.x + view.frame.status_bounds.width - 64.,
                view.frame.status_bounds.y,
            ),
        );

    col().key("forge-keybed").child(surface)
}

fn key_cell(key: &rizz_vm::forge::keybed::KeybedKeyView, t: Tokens, white: bool) -> El {
    let b = key.bounds;
    let pitch = key.key;
    let fill = if key.held {
        t.accent
    } else if key.sustained {
        t.accent.mix(t.panel, 0.45)
    } else if white {
        Color::WHITE.mix(t.panel, 0.12)
    } else {
        Color::BLACK.mix(t.panel, 0.25)
    };
    let ink = if key.held || !white {
        Color::WHITE
    } else {
        Color::BLACK
    };
    el().key(format!("forge-keybed-key-{pitch}"))
        .label(format!("{} · {}", key.note_name, key.accessibility_label))
        .size(b.width - 1., b.height - 1.)
        .fill(fill)
        .radius(3.)
        .border(1., if key.held { t.accent } else { t.secondary })
        .child(
            text(if white {
                key.note_name.clone()
            } else {
                String::new()
            })
            .font(CAPTION)
            .color(ink)
            .absolute(3., b.height - 16.),
        )
        .absolute(b.x, b.y)
        .on_drag(move |s: &mut Studio, d, tx| {
            match d.phase {
                Phase::Down => key_down(s, pitch),
                Phase::Up => key_up(s),
                _ if d.cancelled() => key_cancel(s),
                _ => {}
            }
            tx.instant();
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_vm::forge::keybed::KeybedPhysicalKey;

    fn press(state: &mut State, key: u8) -> Vec<Input> {
        let intents = state
            .model
            .pointer_down(POINTER, key, KeybedPointerButton::Primary)
            .expect("press valid");
        state.translate(&intents)
    }

    fn release(state: &mut State) -> Vec<Input> {
        let intents = state
            .model
            .pointer_up(POINTER, KeybedPointerButton::Primary);
        state.translate(&intents)
    }

    #[test]
    fn pointer_opens_carry_the_host_pointer_band() {
        let mut state = State::default();
        let events = press(&mut state, 60);
        let [
            Input::NoteOn {
                sample,
                pitch,
                note_id,
                velocity,
                channel,
            },
        ] = events.as_slice()
        else {
            panic!("one opening event: {events:?}");
        };
        assert_eq!(*sample, 0, "live input is stamped at the next block edge");
        assert_eq!(*pitch, 60);
        assert_eq!(*channel, 0);
        assert!(
            *note_id >= POINTER_NOTE_BASE && *note_id < POINTER_NOTE_BASE + 0x8000,
            "pointer notes live at 0x30000+: {note_id:#x}"
        );
        assert!(
            !(0x20000..0x20800).contains(note_id),
            "never collides with the MIDI input band 0x20000..0x207ff"
        );
        assert!(
            (velocity - 100. / 127.).abs() < 1e-6,
            "contract default velocity 100 normalized to the unit range"
        );
    }

    #[test]
    fn exact_release_pairs_pitch_and_id_with_the_opening() {
        let mut state = State::default();
        let opening = press(&mut state, 64);
        let [
            Input::NoteOn {
                note_id: opened,
                pitch,
                ..
            },
        ] = opening.as_slice()
        else {
            panic!("one opening");
        };
        let opened = *opened;
        let pitch = *pitch;
        let events = release(&mut state);
        let [
            Input::NoteOff {
                sample,
                pitch: off_pitch,
                note_id,
                ..
            },
        ] = events.as_slice()
        else {
            panic!("one release: {events:?}");
        };
        assert_eq!(*sample, 0);
        assert_eq!(*off_pitch, pitch);
        assert_eq!(*note_id, opened, "release pairs the opening id exactly");
        assert!(state.opens.is_empty(), "no bookkeeping leaks");
    }

    #[test]
    fn mixed_pointer_and_physical_releases_retire_only_their_own_owner() {
        let mut state = State::default();
        // Physical (typing) owner opens C4 first…
        let physical = state
            .model
            .press_physical(KeybedPhysicalKey::A)
            .expect("physical press valid");
        let physical_events = state.translate(&physical);
        let [
            Input::NoteOn {
                note_id: physical_id,
                pitch: physical_pitch,
                ..
            },
        ] = physical_events.as_slice()
        else {
            panic!("one physical opening");
        };
        let physical_id = *physical_id;
        let physical_pitch = *physical_pitch;
        assert!(
            physical_id >= TYPING_NOTE_BASE && physical_id < TYPING_NOTE_BASE + 0x8000,
            "physical owners keep the typing band 0x10000+: {physical_id:#x}"
        );
        // …then the pointer opens the same pitch (A is C at octave 4, key 60).
        assert_eq!(physical_pitch, 60, "A at the default octave is C4");
        let pointer_events = press(&mut state, 60);
        let [
            Input::NoteOn {
                note_id: pointer_id,
                ..
            },
        ] = pointer_events.as_slice()
        else {
            panic!("one pointer opening");
        };
        let pointer_id = *pointer_id;
        assert_ne!(pointer_id, physical_id, "two owners never share an id");

        // Releasing the pointer must retire only the pointer's opening.
        let events = release(&mut state);
        let [Input::NoteOff { note_id, .. }] = events.as_slice() else {
            panic!("exactly one release: {events:?}");
        };
        assert_eq!(*note_id, pointer_id);
        assert_eq!(state.opens.len(), 1, "the physical hold survives");

        // Releasing the physical key retires its own opening exactly once.
        let intents = state.model.release_physical(KeybedPhysicalKey::A);
        let events = state.translate(&intents);
        let [Input::NoteOff { note_id, .. }] = events.as_slice() else {
            panic!("exactly one release: {events:?}");
        };
        assert_eq!(*note_id, physical_id);
        assert!(state.opens.is_empty());
    }

    #[test]
    fn repeat_pointer_press_never_duplicates_the_opening() {
        let mut state = State::default();
        let first = press(&mut state, 60);
        assert_eq!(first.len(), 1);
        // The press is still owned: a repeated down on the same owner/key is
        // not a second voice.
        let again = state
            .model
            .pointer_down(POINTER, 60, KeybedPointerButton::Primary);
        match again {
            Ok(intents) => {
                let events = state.translate(&intents);
                assert!(
                    events
                        .iter()
                        .filter(|e| matches!(e, Input::NoteOn { .. }))
                        .count()
                        <= 1,
                    "repeat press never duplicates openings: {events:?}"
                );
            }
            Err(_) => {}
        }
        let events = release(&mut state);
        let offs = events
            .iter()
            .filter(|e| matches!(e, Input::NoteOff { .. }))
            .count();
        assert!(offs <= 1, "at most one release for one opening");
    }

    #[test]
    fn pedal_defers_release_until_the_pedal_lifts_exactly_once() {
        let mut state = State::default();
        press(&mut state, 60);
        let pedal_down = state.model.set_pedal(true);
        assert!(
            state.translate(&pedal_down).is_empty(),
            "pedal itself is host-side deferral, never an engine event"
        );
        let events = release(&mut state);
        assert!(
            events.is_empty(),
            "sustained hold emits no release while the pedal is down: {events:?}"
        );
        assert_eq!(state.opens.len(), 1, "the opening is still correlated");
        let pedal_up = state.model.set_pedal(false);
        let events = state.translate(&pedal_up);
        let [Input::NoteOff { note_id, .. }] = events.as_slice() else {
            panic!("pedal lift retires the sustained hold exactly once: {events:?}");
        };
        assert!(*note_id >= POINTER_NOTE_BASE);
        assert!(state.opens.is_empty());
    }

    #[test]
    fn blur_retires_every_hold_exactly_once() {
        let mut state = State::default();
        press(&mut state, 60);
        let intents = state
            .model
            .press_physical(KeybedPhysicalKey::D)
            .expect("valid");
        state.translate(&intents);
        assert_eq!(state.opens.len(), 2);
        let blur = state.model.blur();
        let events = state.translate(&blur);
        let offs: Vec<_> = events
            .iter()
            .filter(|e| matches!(e, Input::NoteOff { .. }))
            .collect();
        assert_eq!(offs.len(), 2, "both owners retire: {events:?}");
        assert!(
            events.iter().all(|e| !matches!(e, Input::NoteOn { .. })),
            "blur never opens"
        );
        // A second blur is a no-op — exactness is not duplicated.
        let second = state.model.blur();
        let again = state.translate(&second);
        assert!(again.is_empty(), "second blur emits nothing: {again:?}");
    }
}

/// Physical performance-key mapping: the positional piano row. Letters map
/// by key identity, not character, so shifted or dead-key layouts still hit
/// the same pitches — matching how the framework documents physical keys.
pub fn physical_key(byte: u8) -> Option<rizz_vm::forge::keybed::KeybedPhysicalKey> {
    use rizz_vm::forge::keybed::KeybedPhysicalKey as PK;
    Some(match byte.to_ascii_lowercase() {
        b'a' => PK::A,
        b'w' => PK::W,
        b's' => PK::S,
        b'e' => PK::E,
        b'd' => PK::D,
        b'f' => PK::F,
        b't' => PK::T,
        b'g' => PK::G,
        b'y' => PK::Y,
        b'h' => PK::H,
        b'u' => PK::U,
        b'j' => PK::J,
        b'k' => PK::K,
        b'o' => PK::O,
        b'l' => PK::L,
        b'p' => PK::P,
        b';' => PK::Semicolon,
        _ => return None,
    })
}

/// Is the keybed's typing input live right now? Only the playable surface
/// performs: the deep editor's text fields and the arrangement's own
/// surfaces keep their keys. Modal capture anywhere above the surface —
/// prompt, commands, link, dock modal, menus — closes the gate.
fn typing_live(s: &Studio, tx: &rune::Tx) -> bool {
    s.forge.playable
        && s.forge.editor.is_some()
        && !tx.text_focused()
        && s.prompt.is_none()
        && !s.commands.is_open()
        && !s.link.open
        && !s.dock.modal()
        && !s.menus.is_open()
}

/// Key down: unmodified performance-row presses open contract holds. The
/// command/ctrl/alt/logo-modified press is a host shortcut conflict per the
/// shared contract — it must never open a note.
pub fn physical_down(s: &mut Studio, event: &rune::KeyEvent, tx: &rune::Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo {
        return false;
    }
    if !typing_live(s, tx) {
        return false;
    }
    let byte = match &event.key {
        rune::Key::Text(t) if t.len() == 1 => t.as_bytes()[0],
        rune::Key::Command(c) if c.is_ascii() => *c as u8,
        _ => return false,
    };
    let Some(key) = physical_key(byte) else {
        return false;
    };
    let ctl = &mut s.song.ctl;
    let Some(e) = &mut s.forge.editor else {
        return false;
    };
    let kb = &mut e.keybed;
    if let Ok(intents) = kb.model.press_physical(key) {
        kb.send(ctl, intents);
    }
    true
}

/// Key up: releases never check modifiers — a key pressed clean and released
/// with Ctrl held must still retire exactly once. The contract model knows
/// whether the owner holds anything; a release with no open hold is a no-op.
pub fn physical_up(s: &mut Studio, event: &rune::KeyEvent) -> bool {
    let byte = match &event.key {
        rune::Key::Text(t) if t.len() == 1 => t.as_bytes()[0],
        rune::Key::Command(c) if c.is_ascii() => *c as u8,
        _ => return false,
    };
    let Some(key) = physical_key(byte) else {
        return false;
    };
    if s.forge.editor.is_none() {
        return false;
    }
    let ctl = &mut s.song.ctl;
    let Some(e) = &mut s.forge.editor else {
        return false;
    };
    let kb = &mut e.keybed;
    let intents = kb.model.release_physical(key);
    if intents.is_empty() {
        return false;
    }
    kb.send(ctl, intents);
    true
}
