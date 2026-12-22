//! Explicit, machine-local recall for the Compose preset. Never deserialize
//! live editor state or bind a track from another document during recall.
use super::{Panel, Studio, compose::Compose};
use crate::layout::BottomTab;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

const FILE: &str = "workspace-compose-v1.json";
const LIMIT: u64 = 4096;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    left: String,
    ratio_bp: u16,
    height: f32,
    browser: bool,
    browser_width: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mixer_devices_ratio: Option<u16>,
}

impl Saved {
    fn current(s: &Studio) -> Self {
        Self {
            version: 1,
            left: s.workspace.lower.left().key().to_owned(),
            ratio_bp: s.workspace.lower.ratio_bp(),
            height: s.layout.bottom_height_editor.clamp(150., 4096.),
            browser: s.layout.browser_open,
            browser_width: s.layout.browser_width.clamp(200., 4096.),
            mixer_devices_ratio: s.float_group.saved_ratio(),
        }
    }

    fn checked(&self) -> io::Result<Panel> {
        if self.version != 1
            || self
                .mixer_devices_ratio
                .is_some_and(|v| !(1..10_000).contains(&v))
            || !(1..10_000).contains(&self.ratio_bp)
            || !(150. ..=4096.).contains(&self.height)
            || !(200. ..=4096.).contains(&self.browser_width)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Panel::from_key(&self.left).ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    fn load(dir: &Path) -> io::Result<Self> {
        let mut bytes = Vec::new();
        let file = fs::File::open(dir.join(FILE))?;
        if !file.metadata()?.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let saved: Self = serde_json::from_slice(&bytes)?;
        saved.checked()?;
        Ok(saved)
    }

    fn write(&self, dir: &Path) -> io::Result<()> {
        self.checked()?;
        fs::create_dir_all(dir)?;
        let bytes = serde_json::to_vec_pretty(self)?;
        let temp = dir.join(format!("{FILE}.{}.tmp", uuid::Uuid::new_v4()));
        let mut file = fs::File::create_new(&temp)?;
        let result = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        result
            .and_then(|_| fs::rename(&temp, dir.join(FILE)))
            .inspect_err(|_| {
                let _ = fs::remove_file(&temp);
            })
    }

    fn apply(self, s: &mut Studio) -> bool {
        let Ok(panel) = self.checked() else {
            return false;
        };
        if s.layout.float_editor || s.automation.active() {
            return false;
        }
        let mut lower = Compose::default();
        if !lower.activate(panel) {
            return false;
        }
        lower.resize(f32::from(self.ratio_bp) / 10_000., true);
        if lower.ratio_bp() != self.ratio_bp {
            return false;
        }
        let state = &mut s.workspace;
        state.lower = lower;
        state.enabled = true;
        state.solo = None;
        state.chrome.active = Some(self.left);
        state.chrome.focus = panel.index();
        state.chrome.open_menu = None;
        s.layout.bottom_open = true;
        s.layout.bottom_tab = BottomTab::Editor;
        s.layout
            .set_bottom_tab_height(BottomTab::Editor, self.height);
        s.layout.browser_open = self.browser;
        s.layout.browser_width = self.browser_width;
        true
    }
}

pub fn restore_startup(s: &mut Studio) {
    match Saved::load(&s.paths.local) {
        Ok(saved) => {
            let group = saved.mixer_devices_ratio;
            if saved.apply(s)
                && !s.layout.floats_restored
                && !s.layout.float_devices
                && let Some(ratio) = group
            {
                s.layout.float_mixer = true;
                s.float_group.request_restore(ratio);
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(_) => s.notice = "Couldn't read saved Compose layout · using local defaults".into(),
    }
}

pub(super) fn save(s: &mut Studio) {
    if s.workspace.lower.previewing() {
        s.notice = "Finish resizing before saving the workspace".into();
        return;
    }
    s.notice = match Saved::current(s).write(&s.paths.local) {
        Ok(()) => "Compose layout saved · restored on startup".into(),
        Err(e) => format!("Could not save workspace: {e}"),
    };
}

pub(super) fn restore(s: &mut Studio) {
    s.notice = match Saved::load(&s.paths.local) {
        Ok(saved) => if saved.apply(s) {
            "Compose layout restored"
        } else {
            "Finish the pass or redock Editor first"
        }
        .into(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => "Save a Compose layout first".into(),
        Err(e) => format!("Saved layout unavailable · unchanged: {e}"),
    };
}

pub(super) fn reset(s: &mut Studio) {
    let default = Saved {
        version: 1,
        left: "notes".into(),
        ratio_bp: 5000,
        height: 360.,
        browser: false,
        browser_width: 320.,
        mixer_devices_ratio: None,
    };
    s.notice = if default.apply(s) {
        "Compose reset · saved layout still available"
    } else {
        "Finish the pass or redock Editor first"
    }
    .into();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recall_survives_restart_without_song_or_transient_state() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("recall-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir)?;
        let path = crate::Controller::create(&dir.join("Song.rizz"))?;
        let mut s = Studio::new(crate::Score::load(&path, true)?);
        s.paths.local = dir.clone();
        reset(&mut s);
        super::super::show(&mut s, Panel::Automation, true);
        s.workspace.lower.resize(0.625, true);
        s.layout.browser_open = true;
        save(&mut s);
        assert!(dir.join(FILE).is_file());
        drop(s);
        let mut s = Studio::new(crate::Score::load(&path, true)?);
        s.paths.local = dir.clone();
        let doc = s.song.doc().clone();
        restore_startup(&mut s);
        assert!(s.layout.browser_open && s.workspace.enabled);
        assert_eq!(s.workspace.lower.left(), Panel::Automation);
        assert_eq!(s.workspace.lower.ratio_bp(), 6250);
        assert!(s.workspace.solo.is_none());
        for malformed in [b"{bad".to_vec(), vec![b' '; 4097], br#"{"version":99,"ratio_bp":1250,"left":"notes","height":400,"browser":false,"browser_width":240}"#.to_vec()] {
            fs::write(dir.join(FILE), &malformed)?;
            restore(&mut s);
            assert_eq!(s.workspace.lower.ratio_bp(), 6250);
            assert_eq!(fs::read(dir.join(FILE))?, malformed);
        }
        assert!(std::sync::Arc::ptr_eq(&doc, s.song.doc()));
        assert!(!s.song.ctl.undo_stack().is_dirty());
        drop(s);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
