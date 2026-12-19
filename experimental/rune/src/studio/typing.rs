//! Notes typing and armed MIDI share one worker and one audio owner. Never
//! route text fields or command chords here. The device callback only sees IDs.
use super::{Page, Studio};
use rizz_core::Track;
use rizzdaw_rune::controller::{
    forge::live_midi,
    monitor::{Input, Voice},
};
use rune::{Key, KeyEvent, Tx};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

const KEYS: &[u8] = b"awsedftgyhujk";

#[derive(Default)]
pub struct State {
    target: Option<Target>,
    held: u16,
    // Only one preparation in flight, even while browsing rapidly.
    preparing: Option<mpsc::Receiver<Result<Voice, String>>>,
    discarded: bool,
    ready: bool,
    suspended: bool,
}

struct Target {
    // Keep the immutable instrument snapshot, including rack macro bases.
    track: Arc<Track>,
    rate: u32,
    bpm: f64,
}

pub fn focus(s: &mut Studio, focused: bool) {
    s.typing.suspended = !focused;
    if !focused {
        cancel(s);
    }
}

pub fn cancel(s: &mut Studio) {
    if s.typing.target.take().is_some() {
        s.song.ctl.panic_monitor();
    }
    s.typing.held = 0;
    s.typing.ready = false;
    s.typing.discarded = true;
}

fn selected(s: &Studio) -> Option<&Arc<Track>> {
    if (s.page != Page::Notes && !crate::midiin::monitoring(s))
        || s.typing.suspended
        || s.lost
        || s.welcome.is_some()
        || s.prompt.is_some()
        || s.commands.is_open()
        || s.link.open
        || s.dock.modal()
        || s.menus.is_open()
        || s.menus.access_keys_active()
        || s.tour.is_some()
    {
        return None;
    }
    let track = s.song.doc().tracks().get(s.track)?;
    let slot = track.native_instrument()?;
    (slot.enabled && live_midi(track)).then_some(track)
}

fn matches(s: &Studio) -> bool {
    let Some(target) = &s.typing.target else {
        return false;
    };
    selected(s).is_some_and(|track| {
        Arc::ptr_eq(&target.track, track)
            && target.rate == s.song.ctl.render_rate()
            && target.bpm == s.song.doc().tempo().get()
    })
}

pub fn ready(s: &Studio) -> bool {
    s.typing.ready && matches(s)
}

fn prepare(s: &mut Studio, tx: &mut Tx) {
    if s.typing.preparing.is_some() || s.typing.target.is_some() {
        return;
    }
    let Some(track) = selected(s).cloned() else {
        return;
    };
    let rate = s.song.ctl.render_rate();
    let bpm = s.song.doc().tempo().get();
    s.typing.target = Some(Target {
        track: track.clone(),
        rate,
        bpm,
    });
    s.typing.discarded = false;
    let (send, receive) = mpsc::sync_channel(1);
    let worker = std::thread::Builder::new()
        .name("forge-monitor".into())
        .spawn(move || {
            let result =
                Voice::prepare_for_track(&track, rate, rizz_engine::forge_studio::MAX_FRAMES)
                    .map(|mut voice| {
                        voice.set_transport(bpm, 0, 0.);
                        voice
                    })
                    .map_err(|_| "Unable to prepare Forge monitor".to_owned());
            let _ = send.send(result);
        });
    match worker {
        Ok(_) => {
            s.typing.preparing = Some(receive);
            tx.wake_after(Duration::from_millis(8));
        }
        Err(err) => {
            s.notice = format!("Monitor unavailable: {err}");
            s.midiin.monitor = false;
        }
    }
}

fn send(s: &mut Studio, index: usize, down: bool) {
    let pitch = 60 + index as u8;
    let note_id = 0x10000 + index as i32;
    let event = if down {
        Input::NoteOn {
            sample: 0,
            channel: 0,
            pitch,
            note_id,
            velocity: 96. / 127.,
        }
    } else {
        Input::NoteOff {
            sample: 0,
            channel: 0,
            pitch,
            note_id,
        }
    };
    if let Err(err) = s.song.ctl.monitor_input(event) {
        cancel(s);
        s.notice = err.to_string();
    }
}

pub fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    if tx.text_focused() || !matches(s) {
        cancel(s);
    }
    if let Some(rx) = &s.typing.preparing {
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                tx.wake_after(Duration::from_millis(8));
                return false;
            }
            Err(_) => Err("Forge keyboard preparation stopped".into()),
            Ok(result) => result,
        };
        s.typing.preparing = None;
        if !s.typing.discarded
            && let Some(target) = &s.typing.target
        {
            match result.and_then(|voice| {
                s.song
                    .ctl
                    .install_monitor(voice, target.rate)
                    .map_err(|e| e.to_string())
            }) {
                Ok(()) => {
                    s.typing.ready = true;
                    // Released while loading? Never play a late attack.
                    for index in 0..KEYS.len() {
                        if s.typing.held & (1 << index) != 0 {
                            send(s, index, true);
                        }
                    }
                }
                Err(message) => {
                    s.notice = message;
                    s.typing.held = 0;
                    s.midiin.monitor = false;
                }
            }
            return true;
        }
    }
    if !tx.text_focused() {
        prepare(s, tx);
    }
    false
}

fn index(ev: &KeyEvent) -> Option<usize> {
    let byte = match &ev.key {
        Key::Text(t) if t.len() == 1 => t.as_bytes()[0],
        Key::Command(c) if c.is_ascii() => *c as u8,
        _ => return None,
    };
    KEYS.iter().position(|k| *k == byte.to_ascii_lowercase())
}

pub fn down(s: &mut Studio, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.page != Page::Notes
        || !matches!(&ev.key, Key::Text(_))
        || ev.mods.cmd
        || ev.mods.ctrl
        || ev.mods.logo
        || ev.mods.alt
        || tx.text_focused()
        || selected(s).is_none()
    {
        return false;
    }
    let Some(i) = index(ev) else {
        return false;
    };
    if !matches(s) {
        cancel(s);
        prepare(s, tx);
    }
    if s.typing.target.is_none() || (!s.typing.ready && s.typing.preparing.is_none()) {
        s.notice = "Keyboard unavailable · release and try again".into();
        cancel(s);
        return true;
    }
    if s.typing.held & (1 << i) == 0 {
        s.typing.held |= 1 << i;
        if s.typing.ready {
            send(s, i, true);
        }
    }
    true
}

pub fn up(s: &mut Studio, ev: &KeyEvent, _: &mut Tx) -> bool {
    let Some(i) = index(ev) else {
        return false;
    };
    if s.typing.held & (1 << i) == 0 {
        return false;
    }
    s.typing.held &= !(1 << i);
    if s.typing.ready {
        send(s, i, false);
    }
    true
}

pub fn status(s: &Studio) -> Option<String> {
    if s.page != Page::Notes || !matches(s) {
        return None;
    }
    let notes = KEYS
        .iter()
        .enumerate()
        .filter(|(i, _)| s.typing.held & (1 << i) != 0)
        .map(|(_, k)| char::from(k.to_ascii_uppercase()))
        .collect::<String>();
    Some(if notes.is_empty() {
        "Forge · A W S E D F T G Y H U J K   /   C4–C5".into()
    } else {
        format!("Forge · held {notes}   /   Stop releases all")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::TrackId;
    use rune::{Env, Runtime};
    use std::{fs, sync::Arc, time::Instant};

    #[test]
    fn instrument_chord_and_cancellation_keep_source_editable() -> anyhow::Result<()> {
        struct Folder(std::path::PathBuf);
        impl Drop for Folder {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = Folder(std::env::temp_dir().join(format!("keys-{}", TrackId::new())));
        fs::create_dir(&dir.0)?;
        let path = crate::Controller::create(&dir.0.join("New.rizz"))?;
        let s = Studio::new(crate::Score::load(&path, true)?);
        let mut rt = Runtime::new(s, crate::view, (1920., 1080.), Env::new(true, 1.));
        rt.state.apply_action("track-forge");
        assert!(rt.state.page == Page::Notes, "{}", rt.state.notice);
        let source = rt.state.song.doc().clone();
        let lane = rt.state.track;
        assert!(live_midi(&source.tracks()[lane]));
        let key = |c: char| KeyEvent::from(Key::Text(c.to_string()));
        rt.update(|s, tx| {
            for c in ['a', 'd', 'g', 'g'] {
                assert!(crate::studio_key_capture(s, &key(c), tx));
            }
            assert_eq!(s.typing.held.count_ones(), 3);
            assert!(up(s, &key('D'), tx));
            assert!(!up(s, &key('d'), tx));
            assert!(!down(s, &KeyEvent::from(Key::Command('a')), tx));
        });
        let until = Instant::now() + Duration::from_secs(15);
        while !rt.state.typing.ready && Instant::now() < until {
            rt.update(|s, tx| {
                poll(s, tx);
            });
            std::thread::sleep(Duration::from_millis(4));
        }
        assert!(rt.state.typing.ready, "{}", rt.state.notice);
        assert!(status(&rt.state).unwrap().contains("AG"));
        rt.state.stop_transport();
        assert_eq!(rt.state.typing.held, 0);
        rt.update(|s, tx| {
            assert!(down(s, &key('s'), tx));
            s.select_track(0);
            assert!(!up(s, &key('s'), tx));
            assert!(!down(s, &key('a'), tx));
        });
        assert!(Arc::ptr_eq(&source, rt.state.song.doc()));
        rt.state
            .song
            .ctl
            .add_note(&source.tracks()[lane].clips()[0], 4000, 64, 95)?;
        let saved = rt.state.song.ctl.save_copy()?;
        let mut reopened = crate::Controller::open(saved, true)?;
        let clip = reopened.project().tracks()[lane].clips()[0].clone();
        assert_eq!(crate::Controller::midi_grid(&clip)?.notes[0].start, 4000);
        reopened.add_note(&clip, 4120, 71, 102)?;
        Ok(())
    }
}
