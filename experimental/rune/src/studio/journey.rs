use super::*;
use rune::{Env, Runtime};
use std::{
    fs,
    time::{Duration, Instant},
};

struct CopyFolder(PathBuf);
impl Drop for CopyFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn await_audio(rt: &mut Runtime<Studio>, ready: impl Fn(&Studio) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(&rt.state) {
        assert!(
            Instant::now() < deadline,
            "transport failed: {}",
            rt.state.notice
        );
        std::thread::sleep(Duration::from_millis(10));
        rt.frame(0.01);
    }
}

fn key(rt: &mut Runtime<Studio>, key: rune::Key, shift: bool) {
    let event = rune::KeyEvent {
        key,
        mods: rune::Mods {
            shift,
            ..Default::default()
        },
    };
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.016);
}

#[test]
fn night_market_from_click_to_reopen() -> anyhow::Result<()> {
    let original = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/night-market");
    let temp = std::env::temp_dir().join(format!("rune-studio-{}", rizz_core::ProjectId::new()));
    fs::create_dir(&temp)?;
    let _cleanup = CopyFolder(temp.clone());
    for entry in fs::read_dir(original)? {
        let entry = entry?;
        if entry.path().is_file() {
            fs::copy(entry.path(), temp.join(entry.file_name()))?;
        }
    }
    let source = temp.join("Night Market.rizz.json");
    let baseline = fs::read(&source)?;
    let score = Score::load(&source, true)?;
    let glass = score.doc().tracks()[2].clips()[0].id();
    let mut rt = Runtime::new(Studio::new(score), view, (1280., 720.), Env::new(true, 1.));
    rt.poll = Some(poll);
    rt.frame(0.);
    use rune::Key;
    key(&mut rt, Key::Down, false);
    assert_eq!(rt.state.track, 1);
    let selected = &rt.state.song.doc().tracks()[1].clips()[rt.state.clip];
    assert_eq!(selected.name(), "Arcade");
    assert_eq!(selected.start().get(), 15360);
    for _ in 0..7 {
        key(&mut rt, Key::Down, false);
    }
    assert_eq!(rt.state.track, 8);
    for _ in 0..7 {
        key(&mut rt, Key::Up, false);
    }
    assert_eq!(rt.state.anchor, 15360);
    key(&mut rt, Key::Enter, false);
    await_audio(&mut rt, |s| s.position == 15360);
    rt.click(&format!("clip-{glass}"));
    assert_eq!((rt.state.track, rt.state.clip), (2, 0));
    key(&mut rt, Key::Enter, false);
    await_audio(&mut rt, |s| s.position == 0);
    rt.click("bar-4");
    await_audio(&mut rt, |s| s.position == 15360);
    rt.click("play");
    await_audio(&mut rt, |s| s.playing && s.position > 15360);
    rt.click("play");
    await_audio(&mut rt, |s| !s.playing && s.position > 15360);
    rt.click("play");
    await_audio(&mut rt, |s| s.playing);
    rt.click("stop");
    await_audio(&mut rt, |s| !s.playing && s.position == 0);
    rt.click("gain-0");
    assert_eq!(
        rt.state.song.doc().tracks()[2].clips()[0].gain_db().get(),
        -3.
    );
    rt.click("volume-1");
    assert_eq!(rt.state.song.doc().tracks()[2].volume_db().get(), -9.);
    rt.click("Undo");
    assert_eq!(rt.state.song.doc().tracks()[2].volume_db().get(), -10.);
    rt.click("Redo");
    rt.update(|_, tx| tx.focus("volume-1", true));
    key(&mut rt, Key::Up, true);
    assert_eq!(rt.state.song.doc().tracks()[2].volume_db().get(), -8.9);
    key(&mut rt, Key::Down, true);
    key(&mut rt, Key::Escape, false);
    key(&mut rt, Key::Down, false);
    assert_eq!(rt.state.track, 3);
    rt.click("save-copy");
    let copy = fs::read_dir(&temp)?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|ext| ext == "rizz"))
        .expect("published sibling");
    drop(rt);
    let reopened = Score::load(&copy, true)?;
    assert_eq!(reopened.doc().tracks()[2].volume_db().get(), -9.);
    assert_eq!(reopened.doc().tracks()[2].clips()[0].gain_db().get(), -3.);
    assert_eq!(baseline, fs::read(source)?);
    Ok(())
}
