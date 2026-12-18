//! MIDI driver callback -> bounded SPSC -> application update. Only the UI owns a take.
use super::{BAR, MAX_NOTES, MidiStudio, Note, Pattern};
use crate::capture::keyboard::{Message, Monitor, Wheels};
use midir::{Ignore, MidiInput, MidiInputConnection};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const CAPACITY: usize = 512;
const COMPUTER: u8 = 16;
const LIVE_RECORD_BARS: u32 = 16;

#[derive(Clone, Copy)]
struct Event {
    time: Instant,
    channel: u8,
    key: u8,
    velocity: u8,
}

enum Packet {
    Key(Event),
    Control(u8, u8, u8, Instant),
    Bend(u8, i16),
    Reset(Instant),
    Overflow(Instant),
}

struct Writer {
    tx: Producer<Packet>,
    overflow: Arc<AtomicBool>,
    anchor: Option<(u64, Instant)>,
    last: Option<Instant>,
}

impl Writer {
    fn receive(&mut self, micros: u64, data: &[u8], now: Instant) {
        if self.overflow.load(Ordering::Acquire) {
            return;
        }
        let packet = match data {
            [status @ 0x80..=0x9f, k @ 0..=127, v @ 0..=127] => Packet::Key(Event {
                time: self.timestamp(micros, now),
                channel: status & 15,
                key: *k,
                velocity: if *status < 0x90 { 0 } else { *v },
            }),
            // MIDI 1.0 Tables 1 and 3: bend is LSB first, centred on 0x2000.
            [
                status @ 0xb0..=0xbf,
                cc @ (1 | 64 | 120 | 121 | 123..=127),
                v @ 0..=127,
            ] => Packet::Control(status & 15, *cc, *v, self.timestamp(micros, now)),
            [status @ 0xe0..=0xef, lo @ 0..=127, hi @ 0..=127] => {
                self.timestamp(micros, now);
                Packet::Bend(status & 15, i16::from(*hi) * 128 + i16::from(*lo) - 8192)
            }
            [0xff] => Packet::Reset(self.timestamp(micros, now)),
            _ => return,
        };
        // The sole producer reserves the last slot for the first loss. Suspend
        // publishing until the consumer acknowledges that ordered marker.
        let packet = if self.tx.slots() == 1 {
            self.overflow.store(true, Ordering::Release);
            Packet::Overflow(self.last.unwrap_or(now))
        } else {
            packet
        };
        let _ = self.tx.push(packet);
    }

    fn timestamp(&mut self, micros: u64, now: Instant) -> Instant {
        // Anchor device-relative microseconds to the monotonic UI clock. Recover from
        // timestamp rollover and driver clock changes without extrapolating far ahead.
        let time = match self
            .anchor
            .and_then(|(first, t)| t.checked_add(Duration::from_micros(micros.checked_sub(first)?)))
        {
            Some(t)
                if now.saturating_duration_since(t) < Duration::from_millis(250)
                    && t.saturating_duration_since(now) < Duration::from_millis(25)
                    && self.last.is_none_or(|last| t >= last) =>
            {
                t.min(now)
            }
            _ => {
                self.anchor = Some((micros, now));
                now
            }
        };
        self.last = Some(time);
        time
    }
}

fn queue(label: String) -> (Writer, Device) {
    let (tx, rx) = RingBuffer::new(CAPACITY + 1);
    let overflow = Arc::<AtomicBool>::default();
    (
        Writer {
            tx,
            overflow: overflow.clone(),
            anchor: None,
            last: None,
        },
        Device {
            connection: None,
            rx,
            overflow,
            label,
        },
    )
}

struct Device {
    connection: Option<MidiInputConnection<Writer>>,
    rx: Consumer<Packet>,
    overflow: Arc<AtomicBool>,
    label: String,
}

struct Take {
    before: Pattern,
    epoch: Instant,
    ticks: f64,
    bpm: f64,
    held: BTreeMap<(u8, u8), (u64, u8, u8)>, // tick, velocity, pitch at attack
}

impl Take {
    fn position(&self, t: Instant) -> f64 {
        self.ticks + t.saturating_duration_since(self.epoch).as_secs_f64() * self.bpm * 16.
    }
}

#[derive(Default)]
pub(super) struct Input {
    bpm: f64,
    device: Option<Device>,
    ports: Vec<(String, String)>,
    take: Option<Take>,
    // A linear take never edits the roll, even transiently during autosave.
    linear: Option<Pattern>,
    failed: Option<String>,
    monitor: Option<Monitor>,
    plugin_keys: Option<BTreeMap<(u8, u8), u8>>,
    wheels: [Wheels; 17],
    pedal: [bool; 17],
    sounding: BTreeMap<(u8, u8), (bool, u8)>, // raw identity -> (down, monitored pitch)
    pub(super) keyboard: bool,
    computer_keys: [Option<u8>; 13],
    last_ui: Option<Instant>,
}

impl Input {
    pub(super) fn tempo(&self) -> f64 {
        if (20.0..=999.).contains(&self.bpm) {
            self.bpm
        } else {
            120.
        }
    }
}

impl MidiStudio {
    pub(crate) fn monitoring(&self) -> bool {
        self.input.monitor.is_some() || self.input.plugin_keys.is_some()
    }

    pub(crate) fn use_instrument(&mut self) {
        self.close_monitor();
        self.input.plugin_keys = Some(BTreeMap::new());
    }

    pub(crate) fn plugin_keys(&self) -> Option<[u8; 128]> {
        let mut keys = [0u8; 128];
        for (&(_, key), &velocity) in self.input.plugin_keys.as_ref()? {
            keys[key as usize] = keys[key as usize].max(velocity);
        }
        Some(keys)
    }

    pub(crate) fn open_monitor(&mut self) -> Result<(), String> {
        if !self.monitoring() {
            self.input.monitor = Some(Monitor::open(self.input.wheels)?);
        }
        Ok(())
    }

    pub(crate) fn close_monitor(&mut self) {
        self.input.monitor = None;
        self.input.plugin_keys = None;
    }

    fn disconnect_monitor(&mut self) {
        self.close_monitor();
        self.input.wheels.fill(Wheels::default());
        self.input.pedal.fill(false);
        self.input.sounding.clear();
    }

    fn send(&mut self, msg: Message) {
        if let Some(keys) = &mut self.input.plugin_keys {
            match msg {
                Message::On(ch, key, v, _) => {
                    keys.insert((ch, key), v);
                }
                Message::Off(ch, key) => {
                    keys.remove(&(ch, key));
                }
                Message::Silence(ch) => keys.retain(|(channel, _), _| *channel != ch),
                Message::Wheels(..) => (),
            }
            return;
        }
        if let Some(monitor) = &mut self.input.monitor
            && !monitor.send(msg)
        {
            self.monitor_failed("output queue full");
        }
    }

    fn monitor_failed(&mut self, reason: &str) {
        self.close_monitor();
        self.message = format!("MIDI monitor stopped: {reason} · Check default output");
        if self.input.linear.is_some() {
            self.input.failed = Some(self.message.clone());
        }
    }

    pub(crate) fn live_ready(&self) -> bool {
        self.keys_ready() && (self.input.keyboard || self.input.device.is_some())
    }

    pub(crate) fn begin_linear(&mut self, bpm: f64) -> Result<(), String> {
        if self.recording() || !self.live_ready() {
            return Err("Select MIDI input or enable Keys A–K first".into());
        }
        self.release_computer(Instant::now());
        self.start(Instant::now(), bpm, 0);
        if !self.recording() {
            return Err(self.message.clone());
        }
        self.input.failed = None;
        self.input.linear = Some(Pattern {
            notes: Vec::new(),
            ..self.pattern.clone()
        });
        Ok(())
    }

    pub(crate) fn linear_done(&self) -> bool {
        self.input.failed.is_some()
            || self
                .input
                .take
                .as_ref()
                .is_none_or(|t| t.position(Instant::now()) >= f64::from(LIVE_RECORD_BARS * BAR))
    }

    pub(crate) fn end_linear(&mut self) -> Result<(serde_json::Value, u32), String> {
        self.stop(Instant::now());
        self.close_monitor();
        self.release_computer(Instant::now());
        let pattern = self.input.linear.take().ok_or("No MIDI take")?;
        if let Some(reason) = self.input.failed.take() {
            return Err(reason);
        }
        if pattern.notes.is_empty() {
            return Err("No notes played".into());
        }
        let data = serde_json::to_value(&pattern).map_err(|e| e.to_string())?;
        Ok((data, pattern.bars * BAR))
    }

    pub(crate) fn live_keys(&mut self, ui: &mut egui::Ui) {
        self.play_keys(ui);
        let tick = self
            .input
            .take
            .as_ref()
            .map_or(0, |t| t.position(Instant::now()) as u32);
        ui.label(format!(
            "Bar {} / {LIVE_RECORD_BARS} · {} sounding · Sustain {}",
            (tick / BAR + 1).min(LIVE_RECORD_BARS),
            self.input.sounding.len(),
            if self.input.pedal.contains(&true) {
                "on"
            } else {
                "off"
            }
        ));
    }

    /// Relinquish typing and finish an in-flight edit without ending a hardware take.
    pub fn set_editor_focus(&mut self, focused: bool) {
        self.editor_inactive = !focused;
        if !focused {
            self.release_computer(Instant::now());
            self.finish_drag();
        }
    }

    pub fn recording(&self) -> bool {
        self.input.take.is_some()
    }

    /// Drain at most one queue capacity per update, including when the roll isn't visible.
    pub fn poll(&mut self, bpm: f64) {
        self.input.bpm = bpm;
        self.drain_cut();
        if let Some(e) = self.input.monitor.as_mut().and_then(Monitor::fault) {
            self.monitor_failed(&e);
        }
        self.advance(Instant::now(), bpm);
    }

    // slots() acquires the producer tail once. Process that exact prefix under
    // the old transport state; later arrivals belong to the next interval.
    fn drain_cut(&mut self) -> bool {
        let Some(mut device) = self.input.device.take() else {
            return true;
        };
        let mut ok = true;
        for _ in 0..device.rx.slots() {
            let Ok(packet) = device.rx.pop() else {
                break;
            };
            match packet {
                Packet::Overflow(t) => {
                    let why = if self.recording() {
                        "MIDI overflow: incomplete take stopped"
                    } else {
                        "MIDI overflow: input lost"
                    };
                    self.reset(t, why);
                    device.overflow.store(false, Ordering::Release);
                    ok = false;
                }
                _ if !ok => (),
                Packet::Reset(t) => {
                    self.reset(t, "MIDI system reset");
                    ok = false;
                }
                Packet::Control(ch, cc, value, time) => self.control(ch, cc, value, time),
                Packet::Bend(ch, bend) => {
                    self.input.wheels[ch as usize].bend = bend;
                    self.publish_wheels(ch);
                }
                Packet::Key(event) => self.event(event),
            }
        }
        self.input.device = Some(device);
        ok
    }

    fn publish_wheels(&mut self, channel: u8) {
        self.send(Message::Wheels(
            channel,
            self.input.wheels[channel as usize],
        ));
    }

    fn control(&mut self, channel: u8, cc: u8, value: u8, time: Instant) {
        let i = channel as usize;
        match cc {
            1 => {
                self.input.wheels[i].modulation = value;
                self.publish_wheels(channel);
                return;
            }
            121 => {
                self.input.wheels[i] = Wheels::default();
                self.publish_wheels(channel);
                self.input.pedal[i] = false;
            }
            64 => {
                self.input.pedal[i] = value >= 64;
                if self.input.pedal[i] {
                    return;
                }
            }
            120 => self.send(Message::Silence(channel)),
            _ => (),
        }
        let keys: Vec<_> = self
            .input
            .sounding
            .range((channel, 0)..=(channel, 127))
            .filter_map(|(&(_, key), &(down, _))| (!down || !matches!(cc, 64 | 121)).then_some(key))
            .collect();
        for key in keys {
            if cc == 120 {
                self.input.sounding.remove(&(channel, key));
            }
            self.event(Event {
                channel,
                key,
                velocity: 0,
                time,
            });
        }
    }

    fn advance(&mut self, now: Instant, bpm: f64) {
        if self
            .input
            .last_ui
            .is_some_and(|t| now.duration_since(t) > Duration::from_millis(250))
        {
            self.release_computer(now);
        }
        if let Some(take) = &mut self.input.take
            && take.bpm != bpm
            && (20.0..=999.0).contains(&bpm)
        {
            take.ticks = take.position(now);
            take.epoch = now;
            take.bpm = bpm;
        }
    }

    fn start(&mut self, now: Instant, bpm: f64, tick: u32) {
        if self.recording() || !self.drain_cut() {
            return;
        }
        if !(20.0..=999.0).contains(&bpm) {
            self.message = "Invalid tempo".into();
            return;
        }
        self.input.take = Some(Take {
            before: self.pattern.clone(),
            epoch: now,
            ticks: tick as f64,
            bpm,
            held: BTreeMap::new(),
        });
        self.message.clear();
    }

    fn event(&mut self, e: Event) {
        let id = (e.channel, e.key);
        if e.velocity == 0
            && self.input.pedal[e.channel as usize]
            && let Some((down, _)) = self.input.sounding.get_mut(&id)
        {
            *down = false;
            return;
        }
        // Two physical keys may share one monitor pitch. Only the final release
        // silences it; capture still keeps each raw gate independent.
        if let Some((_, pitch)) = self.input.sounding.remove(&id)
            && !self
                .input
                .sounding
                .range((e.channel, 0)..=(e.channel, 127))
                .any(|(_, &(_, other))| other == pitch)
        {
            self.send(Message::Off(e.channel, pitch));
        }
        let key = self.input_pitch(e.key);
        if e.velocity > 0 {
            self.input.sounding.insert(id, (true, key));
            if self.monitoring() {
                self.send(Message::on(
                    e.channel,
                    key,
                    e.velocity,
                    self.pattern.tone,
                    self.input.tempo(),
                    self.input.monitor.as_ref(),
                ));
            } else if self.input.linear.is_none() {
                self.trigger(key, e.velocity);
            }
        }
        let Some(take) = &mut self.input.take else {
            return;
        };
        let tick = take.position(e.time).round() as u64;
        let previous = take.held.remove(&id);
        if e.velocity > 0 {
            take.held.insert(id, (tick, e.velocity, key));
        }
        if let Some((on, velocity, pitch)) = previous {
            self.gate(pitch, velocity, on, tick);
        }
    }

    // One loop at most per held key; split a wrapped gate into two editable segments.
    fn gate(&mut self, key: u8, velocity: u8, on: u64, off: u64) {
        if let Some(pattern) = &mut self.input.linear {
            let end = u64::from(LIVE_RECORD_BARS * BAR);
            if on >= end {
                return;
            }
            if pattern.notes.len() >= MAX_NOTES {
                self.input.failed = Some("MIDI take full (4096 notes)".into());
                return;
            }
            let duration = off.min(end).saturating_sub(on).max(1) as u32;
            pattern.notes.push(Note {
                start: on as u32,
                duration,
                key,
                velocity,
            });
            return;
        }
        let len = self.length_ticks();
        let start = (on % len as u64) as u32;
        let duration = off.saturating_sub(on).clamp(1, len as u64) as u32;
        let first = duration.min(len - start);
        if self.pattern.notes.len() + 1 + usize::from(duration > first) > MAX_NOTES {
            self.message = "Incomplete take: pattern full (4096 notes)".into();
            return;
        }
        self.pattern.notes.push(Note {
            start,
            duration: first,
            key,
            velocity,
        });
        if duration > first {
            self.pattern.notes.push(Note {
                start: 0,
                duration: duration - first,
                key,
                velocity,
            });
        }
        self.changed();
    }

    fn stop(&mut self, now: Instant) {
        self.drain_cut();
        self.finish(now);
    }

    fn finish(&mut self, now: Instant) {
        if let Some(take) = self.input.take.take() {
            let off = take.position(now).round() as u64;
            for (on, velocity, key) in take.held.into_values() {
                self.gate(key, velocity, on, off);
            }
            if let Some(pattern) = &mut self.input.linear {
                let end = pattern
                    .notes
                    .iter()
                    .map(|n| n.start + n.duration)
                    .max()
                    .unwrap_or(0);
                pattern.bars = end.div_ceil(BAR).max(1);
            } else {
                self.checkpoint(take.before);
            }
        }
    }

    fn panic_input(&mut self, why: &str) {
        if self.drain_cut() {
            self.reset(Instant::now(), why);
        }
    }

    fn reset(&mut self, time: Instant, why: &str) {
        self.finish(time);
        if self.input.linear.is_some() {
            self.input.failed = Some(why.into());
        }
        self.disconnect_monitor();
        self.triggers.clear();
        self.input.computer_keys.fill(None);
        self.message = why.into();
    }

    fn release_computer(&mut self, time: Instant) {
        for key in std::mem::take(&mut self.input.computer_keys)
            .into_iter()
            .flatten()
        {
            self.event(Event {
                channel: COMPUTER,
                key,
                time,
                velocity: 0,
            });
        }
        self.input.last_ui = None;
    }

    pub(super) fn keyboard(&mut self, ui: &egui::Ui, base: u8, velocity: u8) {
        use egui::Key::*;
        let now = Instant::now();
        if self.editor_inactive
            || !self.input.keyboard
            || !ui.is_enabled()
            || self.generator.is_some()
            || self.groove.is_some()
            || ui.ctx().egui_wants_keyboard_input()
            || egui::Popup::is_any_open(ui.ctx())
            || !ui.input(|i| i.focused && i.modifiers.is_none())
        {
            self.release_computer(now);
            return;
        }
        self.input.last_ui = Some(now);
        for (i, button) in [A, W, S, E, D, F, T, G, Y, H, U, J, K]
            .into_iter()
            .enumerate()
        {
            // A held arrangement key may auto-repeat after focus returns to Studio.
            let pressed = ui.input(|s| {
                s.events.iter().any(|event| {
                    matches!(event,
                        egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. }
                            if *key == button && modifiers.is_none()
                    )
                })
            });
            if pressed && self.input.computer_keys[i].is_none() {
                let key = base + i as u8;
                self.input.computer_keys[i] = Some(key);
                self.event(Event {
                    channel: COMPUTER,
                    key,
                    velocity,
                    time: now,
                });
            }
            if !ui.input(|s| s.key_down(button))
                && let Some(key) = self.input.computer_keys[i].take()
            {
                self.event(Event {
                    channel: COMPUTER,
                    key,
                    velocity: 0,
                    time: now,
                });
            }
        }
    }

    fn scan(&mut self) -> Result<(), String> {
        self.input.ports.clear();
        let midi = MidiInput::new("RizzDAW input").map_err(|e| e.to_string())?;
        for port in midi.ports() {
            if let Ok(name) = midi.port_name(&port) {
                self.input.ports.push((port.id(), name));
            }
        }
        self.message = format!("{} MIDI inputs found", self.input.ports.len());
        Ok(())
    }

    fn connect(&mut self, id: &str, label: String) -> Result<(), String> {
        let mut midi = MidiInput::new("RizzDAW input").map_err(|e| e.to_string())?;
        // Ignore SysEx, timing and active sensing before application dispatch.
        midi.ignore(Ignore::All);
        let port = midi
            .find_port_by_id(id)
            .ok_or("MIDI device unavailable; scan again")?;
        let (writer, mut device) = queue(label);
        let connection = midi
            .connect(
                &port,
                "RizzDAW notes",
                |t, data, w| w.receive(t, data, Instant::now()),
                writer,
            )
            .map_err(|e| e.to_string())?;
        device.connection = Some(connection);
        self.disconnect_monitor();
        self.input.device = Some(device);
        self.message.clear();
        Ok(())
    }

    pub(super) fn input_bar(&mut self, ui: &mut egui::Ui, bpm: f64, head: Option<u32>) {
        let rec = self.recording();
        let button = if rec { "Stop take" } else { "Overdub" };
        if ui
            .add(
                egui::Button::new(
                    egui::RichText::new(button).color(rizz_ui::theme::tokens::ACCENT_B),
                )
                .selected(rec),
            )
            .on_hover_text(
                "Loop recording from preview position or beat one; play MIDI or computer keys",
            )
            .clicked()
        {
            if rec {
                self.stop(Instant::now());
            } else {
                self.start(Instant::now(), bpm, head.unwrap_or(0));
            }
        }
        if ui
            .button("Panic")
            .on_hover_text("End take, release held notes and discard pending auditions")
            .clicked()
        {
            self.panic_input("All keys released");
        }
        ui.toggle_value(&mut self.input.keyboard, "Keys A–K")
            .on_hover_text("Play A W S E D F T G Y H U J K from the visible C");
        if rec || self.input.device.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(12));
        }
    }

    pub(super) fn devices(&mut self, ui: &mut egui::Ui) {
        ui.add_enabled_ui(!self.recording(), |ui| {
            if ui
                .button("Scan")
                .on_hover_text("Refresh MIDI input list")
                .clicked()
                && let Err(e) = self.scan()
            {
                self.message = e;
            }
            let name = self
                .input
                .device
                .as_ref()
                .map_or("MIDI input", |d| d.label.as_str());
            let mut selected = None;
            egui::ComboBox::from_id_salt("midi_in")
                .width(140.)
                .truncate()
                .selected_text(name)
                .show_ui(ui, |ui| {
                    if ui.button("Disconnect").clicked() {
                        self.disconnect_monitor();
                        self.input.device = None;
                        self.triggers.clear();
                    }
                    for (id, label) in &self.input.ports {
                        if ui.button(label).clicked() {
                            selected = Some((id.clone(), label.clone()));
                        }
                    }
                })
                .response
                .on_hover_text("MIDI input device");
            if let Some((id, label)) = selected
                && let Err(e) = self.connect(&id, label)
            {
                self.message = e;
            }
        });
    }

    pub(super) fn record_head(&self) -> Option<u32> {
        self.input
            .take
            .as_ref()
            .map(|t| (t.position(Instant::now()) as u64 % self.length_ticks() as u64) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_focus_closes_only_computer_gates_and_ignores_key_repeat() {
        let mut studio = MidiStudio::default();
        let ctx = egui::Context::default();
        let press = |s: &mut MidiStudio, key| {
            super::super::tests::frame(
                &ctx,
                s,
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        };
        studio.input.keyboard = true;
        studio.start(Instant::now(), 120., 0);
        studio.event(Event {
            time: Instant::now(),
            channel: 0,
            key: 60,
            velocity: 85,
        });
        press(&mut studio, egui::Key::A);
        assert_eq!(studio.take_triggers(), [(60, 85), (60, 100)]);
        studio.set_editor_focus(false);
        assert_eq!(studio.pattern.notes.len(), 1);
        assert!(
            studio
                .input
                .take
                .as_ref()
                .unwrap()
                .held
                .contains_key(&(0, 60))
        );
        press(&mut studio, egui::Key::G);
        studio.set_editor_focus(true);
        press(&mut studio, egui::Key::G);
        assert!(studio.take_triggers().is_empty());
        press(&mut studio, egui::Key::D);
        assert_eq!(studio.take_triggers(), [(64, 100)]);
        studio.stop(Instant::now());
        assert_eq!(studio.pattern.notes.len(), 3);
    }

    fn connected() -> (MidiStudio, Writer) {
        let (writer, device) = queue("test".into());
        let mut studio = MidiStudio::default();
        studio.input.device = Some(device);
        (studio, writer)
    }

    #[test]
    fn linear_take_preserves_draft_retrigger_and_per_channel_pedal() {
        let (mut studio, mut writer) = connected();
        let before = studio.save();
        studio.begin_linear(120.).unwrap();
        let t = studio.input.take.as_ref().unwrap().epoch;
        for (ms, msg) in [
            (0, [0x90, 60, 85]),
            (0, [0x91, 60, 77]),
            (0, [0xb0, 64, 64]),
            (125, [0x90, 60, 0]),
            (125, [0x81, 60, 60]),
            (250, [0x90, 60, 100]),
            (375, [0x80, 60, 0]),
            (500, [0xb0, 64, 63]),
            (4500, [0x91, 64, 90]),
            (4625, [0xb1, 64, 127]),
            (4625, [0x81, 64, 0]),
            (4750, [0xb1, 121, 0]),
        ] {
            writer.receive(ms * 1000, &msg, t + Duration::from_millis(ms));
        }
        studio.poll(120.);
        assert_eq!(studio.save(), before);
        let (take, length) = studio.end_linear().unwrap();
        assert_eq!(studio.save(), before);
        assert_eq!(studio.revision(), 0);
        assert_eq!(length, 11520);
        studio.restore(&take).unwrap();
        assert_eq!(
            studio.notes(),
            [
                (0, 240, 60, 77),
                (0, 480, 60, 85),
                (480, 480, 60, 100),
                (8640, 480, 64, 90)
            ]
        );
    }

    #[test]
    fn wheels_decode_both_bytes_and_reset_only_their_channel() {
        let (mut studio, mut writer) = connected();
        let t = Instant::now();
        for msg in [
            [0xe0, 127, 127],
            [0xe1, 0, 0],
            [0xe2, 0, 64],
            [0xb0, 1, 111],
            [0xb1, 1, 89],
            [0xe0, 0, 128],
        ] {
            writer.receive(0, &msg, t);
        }
        studio.poll(120.);
        let w = studio.input.wheels;
        assert_eq!((w[0].bend, w[1].bend, w[2].bend), (8191, -8192, 0));
        assert_eq!((w[0].modulation, w[1].modulation), (111, 89));
        writer.receive(0, &[0xb1, 121, 0], t);
        studio.poll(120.);
        let w = studio.input.wheels;
        assert_eq!((w[0].bend, w[1].bend, w[1].modulation), (8191, 0, 0));
    }

    #[test]
    fn linear_does_not_wrap_or_publish_an_empty_or_overflowed_take() {
        let (mut studio, mut writer) = connected();
        studio.begin_linear(120.).unwrap();
        assert!(studio.end_linear().is_err());
        studio.begin_linear(120.).unwrap();
        studio.gate(60, 86, 61200, 63000);
        studio.gate(70, 86, 61440, 63000);
        let (take, length) = studio.end_linear().unwrap();
        assert_eq!(length, 61440);
        assert_eq!(take["notes"].as_array().unwrap().len(), 1);
        assert_eq!(take["notes"][0]["duration"], 240);
        studio.begin_linear(120.).unwrap();
        let t = Instant::now();
        for _ in 0..=CAPACITY {
            writer.receive(0, &[0x90, 60, 100], t);
        }
        assert!(studio.end_linear().unwrap_err().contains("overflow"));
        assert!(studio.notes().is_empty());
    }

    #[test]
    fn tempo_change_keeps_elapsed_ticks() {
        let t = Instant::now();
        let mut studio = MidiStudio::default();
        studio.start(t, 120., 960);
        studio.event(Event {
            time: t,
            key: 64,
            velocity: 90,
            channel: 7,
        });
        studio.advance(t + Duration::from_millis(500), 60.);
        studio.stop(t + Duration::from_secs(1));
        assert_eq!(studio.notes(), [(960, 1440, 64, 90)]);
    }

    #[test]
    fn locked_overdub_keeps_raw_releases_and_snapped_monitor_across_wrap() {
        let mut s = MidiStudio::default();
        s.pattern.scale = crate::midi::Scale::Major;
        s.view.lock = true;
        let t = Instant::now();
        s.start(t, 120., 7440);
        s.input.plugin_keys = Some(Default::default());
        let event = |key, velocity, ms| Event {
            channel: 2,
            key,
            velocity,
            time: t + Duration::from_millis(ms),
        };
        s.event(event(61, 91, 0));
        s.event(event(60, 80, 125));
        s.control(2, 64, 127, t + Duration::from_millis(130));
        s.event(event(61, 0, 150));
        assert!(s.notes().is_empty());
        s.control(2, 64, 0, t + Duration::from_millis(250));
        assert_eq!(s.input.plugin_keys.as_ref().unwrap().len(), 1);
        assert!(s.input.plugin_keys.as_ref().unwrap().contains_key(&(2, 60)));
        s.event(event(60, 0, 375));
        assert!(s.input.plugin_keys.as_ref().unwrap().is_empty());
        s.stop(t + Duration::from_millis(500));
        assert_eq!(
            s.notes(),
            [(0, 240, 60, 91), (0, 480, 60, 80), (7440, 240, 60, 91)]
        );
        s.history(false);
        assert!(s.notes().is_empty());
    }

    #[test]
    fn timestamped_capture_wraps_and_undoes_as_one_take() {
        let (mut studio, mut writer) = connected();
        let origin = Instant::now();
        studio.start(origin, 120., 7440);
        writer.receive(40_000, &[0x92, 60, 87], origin);
        writer.receive(290_000, &[0x92, 60, 0], origin + Duration::from_millis(280));
        studio.poll(120.);
        studio.stop(origin + Duration::from_millis(500));
        assert_eq!(studio.notes(), [(0, 240, 60, 87), (7440, 240, 60, 87)]);
        assert_eq!(studio.take_triggers(), [(60, 87)]);
        studio.history(false);
        assert!(studio.notes().is_empty());
        studio.history(true);
        assert_eq!(studio.notes().len(), 2);
    }

    #[test]
    fn stop_closes_chords_and_panic_discards_pending_auditions() {
        let mut studio = MidiStudio::default();
        let time = Instant::now();
        studio.start(time, 60., 0);
        for key in [60, 64, 71] {
            studio.event(Event {
                time,
                channel: COMPUTER,
                key,
                velocity: 104,
            });
        }
        studio.stop(time + Duration::from_millis(500));
        assert_eq!(
            studio.notes(),
            [(0, 480, 60, 104), (0, 480, 64, 104), (0, 480, 71, 104)]
        );
        studio.panic_input("Reset");
        assert!(studio.take_triggers().is_empty());
        assert!(!studio.recording());
    }

    #[test]
    fn queue_handles_malformed_input_note_off_and_reset() {
        let (mut writer, mut device) = queue(String::new());
        let rx = &mut device.rx;
        let now = Instant::now();
        for data in [&[][..], &[0x90, 60], &[0x90, 255, 127], &[0xf8]] {
            writer.receive(0, data, now);
        }
        assert!(rx.pop().is_err());
        writer.receive(0, &[0x80, 60, 64], now);
        assert!(matches!(
            rx.pop(),
            Ok(Packet::Key(Event { velocity: 0, .. }))
        ));
        writer.receive(0, &[0xff], now);
        assert!(matches!(rx.pop(), Ok(Packet::Reset(_))));
    }

    #[test]
    fn transitions_drain_notes_published_after_poll_under_old_state() {
        let (mut studio, mut w) = connected();
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        studio.poll(120.);
        w.receive(0, &[0x90, 60, 90], t);
        studio.start(ms(125), 120., 960);
        studio.poll(120.);
        w.receive(250_000, &[0x90, 60, 0], ms(250));
        w.receive(250_000, &[0x90, 64, 96], ms(250));
        w.receive(375_000, &[0x80, 64, 0], ms(375));
        w.receive(375_000, &[0x90, 67, 100], ms(375));
        studio.stop(ms(625));
        w.receive(750_000, &[0x90, 72, 50], ms(750));
        studio.poll(120.);
        assert_eq!(studio.notes(), [(1200, 240, 64, 96), (1440, 480, 67, 100)]);
        assert_eq!(
            studio.take_triggers(),
            [(60, 90), (64, 96), (67, 100), (72, 50)]
        );
        studio.history(false);
        assert!(studio.notes().is_empty());
    }

    #[test]
    fn channel_mode_messages_preserve_other_channels_and_computer_in_one_batch() {
        for cc in [120, 123] {
            let (mut studio, mut w) = connected();
            let t = Instant::now();
            let ms = |n| t + Duration::from_millis(n);
            studio.start(t, 120., 0);
            studio.event(Event {
                channel: COMPUTER,
                key: 62,
                velocity: 70,
                time: t,
            });
            w.receive(0, &[0x90, 60, 80], t);
            w.receive(0, &[0x91, 60, 90], t);
            w.receive(125_000, &[0xb1, cc, 0], ms(125));
            w.receive(250_000, &[0x80, 60, 0], ms(250));
            w.receive(250_000, &[0x91, 64, 100], ms(250));
            studio.poll(120.);
            assert!(studio.recording());
            assert_eq!(studio.notes(), [(0, 240, 60, 90), (0, 480, 60, 80)]);
            studio.stop(ms(500));
            assert_eq!(
                studio.notes(),
                [
                    (0, 240, 60, 90),
                    (0, 480, 60, 80),
                    (0, 960, 62, 70),
                    (480, 480, 64, 100)
                ]
            );
        }
    }

    #[test]
    fn stop_at_overflow_preserves_prefix_and_closes_at_first_loss() {
        let (mut studio, mut w) = connected();
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        studio.start(t, 120., 0);
        w.receive(0, &[0x90, 60, 96], t);
        studio.poll(120.);
        w.receive(125_000, &[0x90, 64, 91], ms(125));
        w.receive(250_000, &[0x80, 64, 0], ms(250));
        for _ in 2..512 {
            w.receive(250_000, &[0x80, 66, 0], ms(250));
        }
        w.receive(375_000, &[0x80, 60, 0], ms(375));
        w.receive(500_000, &[0x90, 72, 90], ms(500));
        studio.stop(ms(1000));
        assert_eq!(studio.notes(), [(0, 720, 60, 96), (240, 240, 64, 91)]);
        assert!(studio.message.contains("incomplete"));
        assert!(!studio.recording());
        assert!(studio.take_triggers().is_empty());
        studio.history(false);
        assert!(studio.notes().is_empty());
        studio.start(ms(1000), 120., 0);
        w.receive(1_000_000, &[0x90, 70, 64], ms(1000));
        studio.stop(ms(1250));
        assert_eq!(studio.notes(), [(0, 480, 70, 64)]);
    }

    #[test]
    fn audition_limit_does_not_truncate_the_recorded_chord() {
        let (mut studio, mut w) = connected();
        let t = Instant::now();
        studio.start(t, 120., 0);
        for key in 48..60 {
            w.receive(0, &[0x90, key, 100], t);
        }
        studio.stop(t + Duration::from_millis(250));
        assert_eq!(studio.take_triggers().len(), 8);
        assert!(studio.message.contains("Audition"));
        assert_eq!(
            studio.notes(),
            (48..60).map(|key| (0, 480, key, 100)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn timestamps_reanchor_on_regression_and_counter_wrap() {
        let (mut w, _device) = queue(String::new());
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        assert_eq!(w.timestamp(0, t), t);
        assert_eq!(w.timestamp(100_000, ms(100)), ms(100));
        assert_eq!(w.timestamp(90_000, ms(101)), ms(101));
        assert_eq!(w.timestamp(u64::MAX - 10, ms(150)), ms(150));
        assert_eq!(w.timestamp(1, ms(151)), ms(151));
        assert_eq!(w.timestamp(50_001, ms(205)), ms(201));
    }
}
