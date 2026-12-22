//! Explicit, machine-local recall for the Compose preset. Never deserialize
//! live editor state or bind a track from another document during recall.
use super::{Panel, Studio, compose::Compose};
use crate::layout::BottomTab;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const FILE: &str = "workspace-compose-v1.json";
const LIMIT: u64 = 32 * 1024;

#[path = "recall/library.rs"]
pub(crate) mod library;
#[path = "recall/picker.rs"]
pub(crate) mod picker;

fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

// Only the canonical file is committed. Never promote or sweep other temps:
// even a complete one can belong to a writer that lost the comparison.
struct Pending<'a> {
    temp: PathBuf,
    dest: PathBuf,
    bytes: &'a [u8],
}

impl<'a> Pending<'a> {
    fn stage(dir: &Path, name: &str, bytes: &'a [u8], limit: u64) -> io::Result<Self> {
        if bytes.len() as u64 > limit {
            return Err(io::ErrorKind::InvalidData.into());
        }
        fs::create_dir_all(dir)?;
        let temp = dir.join(format!("{name}.{}.tmp", uuid::Uuid::new_v4()));
        let mut file = fs::File::create_new(&temp)?;
        let pending = Self {
            temp,
            dest: dir.join(name),
            bytes,
        };
        let result = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        result?;
        Ok(pending)
    }

    fn publish(self) -> io::Result<()> {
        if read_bounded(&self.temp, self.bytes.len() as u64)? != self.bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Incomplete workspace save",
            ));
        }
        fs::rename(&self.temp, &self.dest)?;
        // Rename is the commit point. Flush the directory where supported;
        // a post-commit error cannot truthfully be reported as a failed edit.
        #[cfg(unix)]
        if let Some(dir) = self.dest.parent() {
            let _ = fs::File::open(dir).and_then(|d| d.sync_all());
        }
        Ok(())
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temp);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mixer_devices_arrangement: Option<(bool, bool)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<String>,
}

impl Saved {
    fn current(s: &Studio) -> Self {
        Self {
            version: 2,
            left: s.workspace.lower.left().key().to_owned(),
            ratio_bp: s.workspace.lower.ratio_bp(),
            height: s.layout.bottom_height_editor.clamp(150., 4096.),
            browser: s.layout.browser_open,
            browser_width: s.layout.browser_width.clamp(200., 4096.),
            mixer_devices_ratio: s.float_group.saved_ratio(),
            mixer_devices_arrangement: s.float_group.saved_arrangement(),
            layout: s.workspace.lower.encode(),
        }
    }

    fn checked(&self) -> io::Result<Panel> {
        if !matches!(
            (self.version, self.layout.is_some()),
            (1, false) | (2, true)
        ) || (self.mixer_devices_arrangement.is_some() && self.mixer_devices_ratio.is_none())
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
        let bytes = read_bounded(&dir.join(FILE), LIMIT)?;
        let saved: Self = serde_json::from_slice(&bytes)?;
        saved.checked()?;
        Ok(saved)
    }

    fn write(&self, dir: &Path) -> io::Result<()> {
        self.staged().ok_or(io::ErrorKind::InvalidData)?;
        Pending::stage(dir, FILE, &serde_json::to_vec_pretty(self)?, LIMIT)?.publish()
    }

    fn staged(&self) -> Option<Compose> {
        let panel = self.checked().ok()?;
        let mut lower = Compose::default();
        if let Some(encoded) = self.layout.as_deref() {
            if !lower.restore(encoded, panel) {
                return None;
            }
        } else {
            if !lower.activate(panel) {
                return None;
            }
            lower.resize(f32::from(self.ratio_bp) / 10_000., true);
        }
        (lower.ratio_bp() == self.ratio_bp).then_some(lower)
    }

    fn apply(self, s: &mut Studio) -> bool {
        let Some(lower) = self.staged() else {
            return false;
        };
        let panel = lower.left();
        if s.layout.float_editor || !super::can_leave(s) {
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
            let arrangement = saved.mixer_devices_arrangement.unwrap_or_default();
            // Import legacy Compose groups only until a committed split or
            // redock is available alongside the actual host flags.
            if !saved.apply(s) {
                s.notice = "Saved Compose layout unavailable · keeping local layout".into();
            } else if s.layout.float_mixer_devices.is_none()
                && !s.layout.floats_restored
                && !s.layout.float_devices
                && let Some(ratio) = group
            {
                s.layout.float_mixer = true;
                s.float_group
                    .request_arrangement(arrangement.0, arrangement.1);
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
            s.workspace.picker.applied(s.session_id, false);
            "Compose layout restored"
        } else {
            "Layout unavailable · check saved panels, active pass or floating Editor"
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
        mixer_devices_arrangement: None,
        layout: None,
    };
    s.notice = if default.apply(s) {
        s.workspace.picker.applied(s.session_id, false);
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
        for malformed in [b"{bad".to_vec(), vec![b' '; LIMIT as usize+1], br#"{"version":99,"ratio_bp":1250,"left":"notes","height":400,"browser":false,"browser_width":240}"#.to_vec()] {
            fs::write(dir.join(FILE), &malformed)?;
            restore(&mut s);
            assert_eq!(s.workspace.lower.ratio_bp(), 6250);
            assert_eq!(fs::read(dir.join(FILE))?, malformed);
        }
        fs::write(dir.join(FILE),br#"{"version":1,"ratio_bp":4625,"left":"notes","height":400,"browser":false,"browser_width":240}"#)?;
        restore(&mut s);
        assert_eq!(s.workspace.lower.ratio_bp(), 4625);
        assert_eq!(s.workspace.lower.left(), Panel::Notes);
        assert!(s.workspace.lower.dock(rizz_workspace_model::DropTarget {
            window: rizz_workspace_model::WindowId::MAIN,
            group: s.workspace.lower.group_of(Panel::Notes).unwrap(),
            kind: rizz_workspace_model::DropZoneKind::Edge(rizz_workspace_model::DropEdge::Top),
        }));
        save(&mut s);
        reset(&mut s);
        restore(&mut s);
        assert!(
            s.workspace.lower.mounted(Panel::Notes) && s.workspace.lower.mounted(Panel::Automation)
        );
        assert!(std::sync::Arc::ptr_eq(&doc, s.song.doc()));
        assert!(!s.song.ctl.undo_stack().is_dirty());
        drop(s);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
