//! Record-page journeys through the real input queue, Studio poll and Forge worker.
use super::{Page, Studio};
use crate::{Controller, Score, typing};
use rizzdaw_rune::midi_input::{CAPACITY, Writer};
use rune::{Env, Runtime};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Rig {
    rt: Runtime<Studio>,
    writer: Writer,
    source: Arc<rizz_core::Document>,
    history: usize,
    _folder: Folder,
}

impl Rig {
    fn new(second_instrument: bool) -> anyhow::Result<Self> {
        let folder = Folder(
            std::env::temp_dir().join(format!("rune-monitor-{}", rizz_core::ProjectId::new())),
        );
        fs::create_dir(&folder.0)?;
        let path = Controller::create(&folder.0.join("Song.rizz"))?;
        let mut song = Score::load(&path, true)?;
        let armed = song.ctl.add_forge_track("Floor Pillow")?;
        if second_instrument {
            song.ctl.add_forge_track("Ballast")?;
        }
        song.reindex();
        let source = song.doc().clone();
        let history = song.ctl.undo_stack().undo_len();
        let lane = source
            .tracks()
            .iter()
            .position(|t| t.id() == armed)
            .unwrap();
        let mut studio = Studio::new(song);
        studio.select_track(lane);
        studio.switch(Page::Record);
        let writer = studio.midiin.input.inject("Stage keys");
        let mut rt = Runtime::new(studio, crate::view, (1440., 1000.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        rt.frame(0.016);
        assert!(!rt.state.midiin.monitor && !typing::ready(&rt.state));
        assert!(rt.find("midi-monitor").is_some());
        assert!(rt.find("midi-record").is_some());
        Ok(Self {
            rt,
            writer,
            source,
            history,
            _folder: folder,
        })
    }

    fn wait_ready(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !typing::ready(&self.rt.state) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(4));
            self.rt.frame(0.016);
        }
        assert!(typing::ready(&self.rt.state), "{}", self.rt.state.notice);
    }

    fn record(&mut self) {
        self.rt.click("midi-monitor");
        self.wait_ready();
        self.rt.click("midi-record");
        assert!(self.rt.state.midiin.input.recording());
        assert!(typing::ready(&self.rt.state));
    }

    fn play(&mut self, messages: &[[u8; 3]]) {
        let now = Instant::now();
        for message in messages {
            self.writer.receive(0, message, now);
        }
        self.rt.frame(0.016);
    }

    fn unchanged(&self) {
        let song = &self.rt.state.song;
        assert!(Arc::ptr_eq(&self.source, song.doc()));
        assert_eq!(song.ctl.undo_stack().undo_len(), self.history);
    }
}

#[test]
fn record_during_monitor_warmup_then_commit_one_editable_take() -> anyhow::Result<()> {
    let mut rig = Rig::new(false)?;
    let lane = rig.rt.state.track;
    let starter = &rig.source.tracks()[lane].clips()[0];
    assert!(Controller::midi_grid(starter)?.notes.is_empty());
    let starter_id = starter.id();
    rig.rt.click("midi-monitor");
    assert!(rig.rt.state.midiin.monitor);
    assert!(!typing::ready(&rig.rt.state));
    // Runtime::click pumps frames. Hold off the next worker-result poll so
    // even a fast machine actually presses Record while the voice is cold.
    rig.rt.poll = None;
    rig.rt.click("midi-record");
    rig.rt.poll = Some(crate::poll);
    assert!(rig.rt.state.midiin.input.recording());
    rig.play(&[[0x90, 55, 72], [0x80, 55, 0]]);
    rig.wait_ready();
    assert_eq!(rig.rt.state.midiin.input.activity(), (0, false));
    assert!(
        rig.rt
            .state
            .midiin
            .input
            .take_monitor_events()
            .unwrap()
            .is_empty()
    );

    rig.play(&[[0x92, 60, 85], [0x92, 64, 90], [0x92, 67, 101]]);
    assert_eq!(rig.rt.state.midiin.input.activity(), (3, false));
    rig.play(&[[0xb2, 64, 127], [0x82, 60, 0], [0x92, 64, 0], [0x82, 67, 0]]);
    assert_eq!(rig.rt.state.midiin.input.activity(), (3, true));
    assert!(typing::ready(&rig.rt.state));
    // Cancelling the sound must not swallow the pedal lift from the take.
    rig.rt.update(|s, _| typing::cancel(s));
    assert!(!typing::ready(&rig.rt.state));
    assert!(rig.rt.state.midiin.input.recording());
    rig.play(&[[0xb2, 64, 0]]);
    assert_eq!(rig.rt.state.midiin.input.activity(), (0, false));
    rig.unchanged();

    rig.rt.click("midi-stop");
    let midi = &rig.rt.state.midiin;
    assert!(!midi.monitor && !typing::ready(&rig.rt.state));
    assert!(!midi.input.recording() && midi.active());
    assert_eq!(midi.pending.as_ref().unwrap().notes.len(), 4);
    assert!(rig.rt.find("midi-commit").is_some());
    assert!(rig.rt.find("midi-discard").is_some());
    rig.unchanged();

    rig.rt.click("midi-commit");
    let s = &mut rig.rt.state;
    assert!(!s.midiin.active(), "{}", s.notice);
    assert_eq!(s.song.ctl.undo_stack().undo_len(), rig.history + 1);
    let clip = s.song.doc().tracks()[lane].clips()[0].clone();
    assert_eq!(clip.id(), starter_id);
    let mut notes = Controller::midi_grid(&clip)?.notes;
    notes.sort_by_key(|n| n.key);
    assert_eq!(
        notes
            .iter()
            .map(|n| (n.key, n.velocity))
            .collect::<Vec<_>>(),
        [(55, 72), (60, 85), (64, 90), (67, 101)]
    );
    assert!(notes.iter().all(|n| n.duration > 0));
    s.song.ctl.remove_note(&clip, 0)?;
    assert_eq!(
        Controller::midi_grid(&s.song.doc().tracks()[lane].clips()[0])?
            .notes
            .len(),
        3
    );
    assert!(s.song.ctl.undo()?); // Remove note
    assert!(s.song.ctl.undo()?); // Entire take
    rig.unchanged();
    Ok(())
}

#[test]
fn changing_instrument_mid_take_does_not_redirect_monitor_or_recording() -> anyhow::Result<()> {
    let mut rig = Rig::new(true)?;
    let lane = rig.rt.state.track;
    let other = lane + 1;
    assert!(rig.source.tracks()[other].native_instrument().is_some());
    rig.record();
    rig.play(&[[0x90, 60, 90]]);
    assert!(typing::ready(&rig.rt.state));
    rig.rt.update(|s, _| s.select_track(other));
    assert!(!typing::ready(&rig.rt.state));
    rig.play(&[[0x80, 60, 0], [0x90, 71, 88]]);
    assert!(!rig.rt.state.midiin.monitor);
    // Even an explicit attempt to arm this second instrument must fail.
    rig.rt.click("midi-monitor");
    assert!(!rig.rt.state.midiin.monitor && !typing::ready(&rig.rt.state));
    assert!(rig.rt.state.midiin.input.recording());
    rig.rt.click("midi-stop");
    let pending = rig.rt.state.midiin.pending.as_ref().unwrap();
    assert_eq!(pending.track, rig.source.tracks()[lane].id());
    assert_eq!(pending.notes.len(), 2, "Stop must close the held note");
    rig.unchanged();
    rig.rt.click("midi-commit");
    let tracks = rig.rt.state.song.doc().tracks();
    let grid = Controller::midi_grid(&tracks[lane].clips()[0])?;
    assert_eq!(
        grid.notes.iter().map(|n| n.key).collect::<Vec<_>>(),
        [60, 71]
    );
    assert!(
        Controller::midi_grid(&tracks[other].clips()[0])?
            .notes
            .is_empty()
    );
    Ok(())
}

#[test]
fn blur_keeps_capture_but_same_named_reconnection_cannot_inherit_it() -> anyhow::Result<()> {
    let mut rig = Rig::new(false)?;
    rig.record();
    rig.play(&[[0x90, 62, 70]]);
    rig.rt.update(|s, _| typing::focus(s, false));
    rig.play(&[[0x80, 62, 0], [0x90, 71, 76]]);
    assert!(!typing::ready(&rig.rt.state));
    assert!(rig.rt.state.midiin.input.recording());
    assert!(
        rig.rt
            .state
            .midiin
            .input
            .take_monitor_events()
            .unwrap()
            .is_empty()
    );
    rig.rt.update(|s, _| typing::focus(s, true));
    rig.wait_ready();
    rig.play(&[[0x80, 71, 0]]);
    rig.writer = rig.rt.state.midiin.input.inject("Stage keys");
    rig.play(&[[0x90, 62, 100]]);
    let midi = &rig.rt.state.midiin;
    assert!(!midi.monitor && !typing::ready(&rig.rt.state));
    assert!(!midi.active());
    assert_eq!(midi.input.take_failure(), Some("MIDI input replaced"));
    rig.unchanged();
    Ok(())
}

#[test]
fn monitor_overflow_silences_output_without_breaking_the_take() -> anyhow::Result<()> {
    let mut rig = Rig::new(false)?;
    rig.record();
    rig.play(&[[0x90, 62, 96]]);
    // One full driver batch exceeds the smaller monitor queue but loses
    // no source packets. Only the dry monitor should be dropped.
    rig.play(&[[0xb0, 1, 32]; CAPACITY]);
    assert!(!rig.rt.state.midiin.monitor && !typing::ready(&rig.rt.state));
    assert!(rig.rt.state.midiin.input.take_failure().is_none());
    assert!(rig.rt.state.midiin.input.recording());
    rig.play(&[[0x80, 62, 0]]);
    rig.rt.click("midi-stop");
    let notes = &rig.rt.state.midiin.pending.as_ref().unwrap().notes;
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].key, notes[0].velocity), (62, 96));
    rig.rt.click("midi-discard");
    assert!(!rig.rt.state.midiin.active());
    rig.unchanged();
    Ok(())
}

#[test]
fn panic_and_driver_overflow_release_sustain_and_fail_the_take() -> anyhow::Result<()> {
    for overflow in [false, true] {
        let mut rig = Rig::new(false)?;
        rig.record();
        rig.play(&[[0xb0, 64, 127], [0x90, 65, 88], [0x80, 65, 0]]);
        assert_eq!(rig.rt.state.midiin.input.activity(), (1, true));
        assert!(typing::ready(&rig.rt.state));
        if overflow {
            rig.play(&[[0xb0, 1, 32]; CAPACITY + 1]);
        } else {
            rig.rt.click("midi-panic");
        }
        assert!(!rig.rt.state.midiin.monitor && !typing::ready(&rig.rt.state));
        rig.rt.frame(0.016);
        let midi = &rig.rt.state.midiin;
        assert!(midi.input.connected());
        assert_eq!(midi.input.activity(), (0, false));
        let reason = midi.input.take_failure().expect("failed take");
        if overflow {
            assert!(reason.contains("overflow"), "{reason}");
        }
        assert!(!midi.active());
        assert!(rig.rt.find("midi-commit").is_none());
        rig.unchanged();
    }
    Ok(())
}
