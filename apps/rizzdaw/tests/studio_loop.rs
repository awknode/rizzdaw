//! T-51: Studio loop edits through the host, null driver and project writer.
use egui::{Key, Modifiers};
use egui_kittest::{Harness, kittest::Queryable};
use rizz_core::{ProjectId, Ticks};
use rizz_ui::model::{ModelAction, TransportCmd, UiModel};
use rizzdaw::{RizzApp, Session};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("rizz-studio-{}", ProjectId::new()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn open(&self, path: &Path) -> Studio<'_> {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1440., 900.))
            .build_ui_state(
                |ui, app: &mut Option<RizzApp>| {
                    app.get_or_insert_with(|| RizzApp::null_audio(ui.ctx(), &self.0).unwrap())
                        .ui(ui);
                },
                None,
            );
        session(&mut h).open(path).unwrap();
        wait(session(&mut h), |s| !s.busy());
        h.run_steps(2);
        let s = session(&mut h);
        assert_eq!(s.peaks().media.len(), 4);
        assert!(!s.is_dirty());
        assert_eq!(s.undo_len(), 0);
        h
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Studio<'a> = Harness<'a, Option<RizzApp>>;

fn session<'a>(h: &'a mut Studio<'_>) -> &'a mut Session {
    &mut h.state_mut().as_mut().unwrap().session
}

#[track_caller]
fn wait(s: &mut Session, ready: impl Fn(&Session) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        s.tick().unwrap();
        if ready(s) {
            return;
        }
        assert!(Instant::now() < deadline, "Timed out: {:?}", s.engine());
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn seek(s: &mut Session, tick: i64, sample: i64) {
    s.apply(ModelAction::Transport(TransportCmd::Seek(Ticks(tick))))
        .unwrap();
    wait(s, |s| s.engine().position_samples == sample);
}

fn afterglow(profile: &Profile) -> Studio<'_> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow/Afterglow.rizz.json");
    let mut h = profile.open(&path);
    let s = session(&mut h);
    assert_eq!(s.engine().sample_rate, 48_000);
    assert_eq!(s.document().loop_range(), Some((Ticks(0), Ticks(15360))));
    assert!(s.document().loop_enabled());
    seek(s, 4800, 120_000); // Bar 2 beat 2, 120 BPM, 960 PPQ.
    h.step();
    h
}

fn set_preset(h: &mut Studio<'_>) {
    h.get_by_label("Loop 2 bars").click();
    h.run_steps(3);
    let s = session(h);
    assert_preset(s, true);
    assert!(s.is_dirty());
    assert_eq!(s.undo_len(), 1);
}

#[track_caller]
fn assert_preset(s: &Session, enabled: bool) {
    assert_eq!(s.document().loop_range(), Some((Ticks(3840), Ticks(11520))));
    assert_eq!(s.document().loop_enabled(), enabled);
}

#[test]
fn preset_and_l_are_independent_undo_steps() {
    let profile = Profile::new();
    let mut h = afterglow(&profile);
    let original = session(&mut h).document().clone();
    set_preset(&mut h);
    let preset = session(&mut h).document().clone();

    h.key_press(Key::L);
    h.run_steps(2);
    assert_preset(session(&mut h), false);
    assert_eq!(session(&mut h).undo_len(), 2);

    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(2);
    assert!(Arc::ptr_eq(&preset, session(&mut h).document()));
    assert!(session(&mut h).is_dirty());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(2);
    assert!(Arc::ptr_eq(&original, session(&mut h).document()));
    assert!(!session(&mut h).is_dirty());

    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    h.run_steps(2);
    assert_preset(session(&mut h), true);
    assert!(session(&mut h).is_dirty());
}

fn check_playback(h: &mut Studio<'_>, looping: bool) {
    // Start one tick (25 samples) before bar 4. Poll for rendered audio, not
    // a particular callback: the null driver runs independently of egui.
    seek(session(h), 11519, 287_975);
    h.key_press(Key::Space);
    h.run_steps(2);
    wait(session(h), |s| {
        let status = s.engine();
        let pos = status.position_samples;
        if !status.playing || pos == 287_975 {
            return false;
        }
        if looping {
            assert!((96_000..288_000).contains(&pos), "did not wrap: {pos}");
            // The 192,000-sample loop spans 375 null blocks. Discarding the
            // partial block at the seam would lose the 25-sample offset.
            assert_eq!((pos - 96_000 + 25) % i64::from(status.block_size), 0);
            // Observe bar 2 specifically, even if CI skipped ahead to bar 3.
            if pos >= 192_000 {
                return false;
            }
        } else {
            assert!(pos > 288_000, "disabled loop still wrapped: {pos}");
        }
        s.master_meter().peak_l > 0.
    });
    h.key_press(Key::Space);
    h.run_steps(2);
    wait(session(h), |s| !s.engine().playing);
}

fn save(s: &mut Session, path: &Path) {
    s.save_as(path).unwrap();
    wait(s, |s| !s.busy());
    assert!(!s.is_dirty());
    assert_eq!(s.project_path(), Some(path));
}

#[test]
fn live_and_reopened_loop_wrap_only_when_enabled() {
    let profile = Profile::new();
    let path = profile.0.join("loop.rizz");
    let mut h = afterglow(&profile);
    set_preset(&mut h);
    check_playback(&mut h, true);
    save(session(&mut h), &path);
    drop(h);

    let mut h = profile.open(&path);
    assert_preset(session(&mut h), true);
    check_playback(&mut h, true);
    h.key_press(Key::L);
    h.run_steps(2);
    assert_preset(session(&mut h), false);
    assert!(session(&mut h).is_dirty());
    check_playback(&mut h, false);
    save(session(&mut h), &path);
    drop(h);

    let mut h = profile.open(&path);
    assert_preset(session(&mut h), false);
    check_playback(&mut h, false);
}
