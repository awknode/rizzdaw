//! Channel send strip controls (UIW99/100): one channel's sends with
//! visibly labeled pre/post tap, physical dB gain, and explicit removal.
//! Send identity is stable across reorder — intents carry the send's
//! stable id plus the revision captured at render, so a pointer/keyboard
//! gesture landing after a send reorder refuses rather than hitting
//! whichever send moved into the slot. Values are physical: dB gain is
//! exact, no normalized 0-1 fakes.

use crate::design::{CAPTION, Tokens};
use rune::{col, text, Cx, El, Key};

#[derive(Clone, Debug, PartialEq)]
pub struct SendSlotModel {
    /// Stable host-assigned identity — survives reorder.
    pub send_id: String,
    /// Destination label exactly as the host names it.
    pub destination_label: String,
    /// Tap point: true = pre-fader, false = post-fader.
    pub pre_fader: bool,
    /// Physical gain in dB — exact.
    pub gain_db: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SendStripModel {
    pub key: String,
    /// In host display order — order is host truth, never assumed.
    pub sends: Vec<SendSlotModel>,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SendStripUi {
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SendStripAction {
    SetGain { strip: String, send_id: String, gain_db: f32, revision: u64 },
    ToggleTap { strip: String, send_id: String, revision: u64 },
    Remove { strip: String, send_id: String, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum SendStripIntent {
    GainChanged { strip: String, send_id: String, gain_db: f32, gesture_id: u64 },
    TapToggled { strip: String, send_id: String, pre_fader: bool, gesture_id: u64 },
    Removed { strip: String, send_id: String, gesture_id: u64 },
}

pub trait SendStripHost {
    fn send_strip_ui(&self) -> &SendStripUi;
    fn send_strip_ui_mut(&mut self) -> &mut SendStripUi;
    fn send_strip_model(&self, key: &str) -> Option<&SendStripModel>;
    fn emit_send_strip(&mut self, intent: SendStripIntent);
}

pub fn reduce<S: SendStripHost>(s: &mut S, action: SendStripAction) -> Vec<SendStripIntent> {
    let (strip, send_id, revision) = match &action {
        SendStripAction::SetGain { strip, send_id, revision, .. } => (strip.clone(), send_id.clone(), *revision),
        SendStripAction::ToggleTap { strip, send_id, revision } => (strip.clone(), send_id.clone(), *revision),
        SendStripAction::Remove { strip, send_id, revision } => (strip.clone(), send_id.clone(), *revision),
    };
    let valid = {
        let Some(model) = s.send_strip_model(&strip) else { return vec![] };
        if model.revision != revision {
            return vec![]; // reorder/replacement invalidates the gesture
        }
        model.sends.iter().any(|sd| sd.send_id == send_id)
    };
    if !valid {
        return vec![]; // unknown send never mutates
    }
    let ui = s.send_strip_ui_mut();
    ui.gesture_seq += 1;
    let id = ui.gesture_seq;
    vec![match action {
        SendStripAction::SetGain { gain_db, .. } => SendStripIntent::GainChanged { strip, send_id, gain_db, gesture_id: id },
        SendStripAction::ToggleTap { .. } => {
            let pre = s.send_strip_model(&strip).and_then(|m| m.sends.iter().find(|sd| sd.send_id == send_id)).map(|sd| !sd.pre_fader).unwrap_or(false);
            SendStripIntent::TapToggled { strip, send_id, pre_fader: pre, gesture_id: id }
        }
        SendStripAction::Remove { .. } => SendStripIntent::Removed { strip, send_id, gesture_id: id },
    }]
}

pub fn dispatch_send_strip<S: SendStripHost>(s: &mut S, action: SendStripAction) {
    for intent in reduce(s, action) {
        s.emit_send_strip(intent);
    }
}

fn fmt_db(db: f32) -> String {
    if db <= -90.0 {
        "-inf dB".to_owned()
    } else {
        format!("{:+.1} dB", db)
    }
}

pub fn view<S: SendStripHost + 'static>(s: &S, _cx: &mut Cx<S>, t: Tokens, model: &SendStripModel) -> El {
    let key = format!("wui-send-{}", model.key);
    let revision = model.revision;
    let mut face = col()
        .key(key.clone())
        .role("group")
        .label("sends");
    if model.sends.is_empty() {
        face = face.child(text("No sends.").font(CAPTION).color(t.secondary).key(format!("{key}-empty")));
    }
    for slot in &model.sends {
        let skey = model.key.clone();
        let skey2 = model.key.clone();
        let skey3 = model.key.clone();
        let skey4 = model.key.clone();
        let sid = slot.send_id.clone();
        let sid2 = slot.send_id.clone();
        let sid3 = slot.send_id.clone();
        let sid4 = slot.send_id.clone();
        let tap_label = if slot.pre_fader { "pre-fader" } else { "post-fader" };
        let mut sendrow = col()
            .key(format!("{key}-row-{}", slot.send_id))
            .role("group")
            .label(format!("send to {} — {} tap, {}", slot.destination_label, tap_label, fmt_db(slot.gain_db)));
        // Visibly labeled tap toggle.
        let tap = col()
            .key(format!("{key}-tap-{}", slot.send_id))
            .role("button")
            .focusable(true)
            .label(format!("{tap_label} tap for send to {}", slot.destination_label))
            .child(text(format!("tap: {tap_label}")))
            .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                if s.send_strip_model(&skey).is_none() { return; }
                dispatch_send_strip(s, SendStripAction::ToggleTap { strip: skey.clone(), send_id: sid.clone(), revision });
            })
            .on_key_preview(move |s: &mut S, ev, _tx| {
                if ev.key == Key::Enter {
                    dispatch_send_strip(s, SendStripAction::ToggleTap { strip: skey2.clone(), send_id: sid2.clone(), revision });
                    true
                } else { false }
            });
        sendrow = sendrow.child(tap);
        // Physical dB gain — exact steps, keyboard operable.
        let gain = col()
            .key(format!("{key}-gain-{}", slot.send_id))
            .role("spinbutton")
            .focusable(true)
            .label(format!("send gain {} to {}", fmt_db(slot.gain_db), slot.destination_label))
            .child(text(fmt_db(slot.gain_db)))
            .on_key_preview(move |s: &mut S, ev, _tx| {
                let cur = s.send_strip_model(&skey3).and_then(|m| m.sends.iter().find(|sd| sd.send_id == sid3)).map(|sd| sd.gain_db);
                let Some(cur) = cur else { return false };
                let delta = match ev.key {
                    Key::Up => 0.5,
                    Key::Down => -0.5,
                    _ => return false,
                };
                dispatch_send_strip(s, SendStripAction::SetGain { strip: skey3.clone(), send_id: sid3.clone(), gain_db: cur + delta, revision });
                true
            });
        sendrow = sendrow.child(gain);
        // Explicit removal.
        let remove = col()
            .key(format!("{key}-remove-{}", slot.send_id))
            .role("button")
            .focusable(true)
            .label(format!("remove send to {}", slot.destination_label))
            .child(text("Remove"))
            .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                if s.send_strip_model(&skey4).is_none() { return; }
                dispatch_send_strip(s, SendStripAction::Remove { strip: skey4.clone(), send_id: sid4.clone(), revision });
            });
        sendrow = sendrow.child(remove);
        face = face.child(sendrow);
    }
    let _ = s;
    face
}
