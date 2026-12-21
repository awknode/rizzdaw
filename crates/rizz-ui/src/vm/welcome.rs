//! First-run state and explicit tour replay. A closed tour never owns input.
use std::path::Path;

pub const STEPS: [(&str, &str); 6] = [
    (
        "Play",
        "Open a song, then press Space to start and stop playback.",
    ),
    (
        "Mute a track",
        "Click M on a track. Click again to hear the part return.",
    ),
    (
        "Explore Forge macros",
        "On a track with an editable Forge patch, open its macro controls. Printed audio alone has no live macros.",
    ),
    (
        "Change the wobble rate",
        "On an editable synced LFO, compare quarter and eighth notes. The eighth moves twice as fast.",
    ),
    (
        "Add Pump",
        "Select a track, open Devices and insert Pump. Raise Depth to hear a deeper dip.",
    ),
    (
        "Export",
        "Choose Project → Export WAV… and leave space for the last echo.",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Closed,
    Choose,
    Styles,
    Demos,
    Tour(usize),
}

pub fn start(suppressed: bool, preference: &Path) -> Page {
    if suppressed || preference.is_file() {
        Page::Closed
    } else {
        Page::Choose
    }
}

impl Page {
    pub fn advance(&mut self, preference: &Path) -> std::io::Result<()> {
        if let Self::Tour(index) = self
            && *index < STEPS.len() - 1
        {
            *index += 1;
            return Ok(());
        }
        self.dismiss(preference)
    }
    pub fn dismiss(&mut self, preference: &Path) -> std::io::Result<()> {
        *self = Self::Closed;
        if let Some(dir) = preference.parent() {
            std::fs::create_dir_all(dir)?;
        }
        match std::fs::File::create_new(preference) {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && preference.is_file() => {
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}

pub fn replay(ctx: &egui::Context) {
    ctx.data_mut(|m| m.insert_temp(egui::Id::unique("replay tour"), true));
}
pub fn take_replay(ctx: &egui::Context) -> bool {
    ctx.data_mut(|m| {
        m.remove_temp::<bool>(egui::Id::unique("replay tour"))
            .unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn welcome_suppression_tour_and_replay() {
        let path = std::env::temp_dir().join(format!(
            "rizz-tour-{}",
            rizz_core::DeviceId::new().as_uuid()
        ));
        assert_eq!(start(true, &path), Page::Closed);
        assert_eq!(start(false, &path), Page::Choose);
        let mut p = Page::Tour(0);
        for i in 0..6 {
            assert_eq!(p, Page::Tour(i));
            assert!(!path.exists());
            p.advance(&path).unwrap();
        }
        assert_eq!(p, Page::Closed);
        assert_eq!(start(false, &path), Page::Closed);
        let ctx = egui::Context::default();
        replay(&ctx);
        assert!(take_replay(&ctx));
        assert!(!take_replay(&ctx));
        Page::Tour(1).dismiss(&path).unwrap();
        assert_eq!(start(false, &path), Page::Closed);
        std::fs::remove_file(path).unwrap();
    }
}
