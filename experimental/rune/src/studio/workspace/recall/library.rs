//! Machine-local named layouts. Stage the complete candidate before publishing;
//! a corrupt file can never turn into an empty, writable library by accident.
use super::{Saved, publish, read_bounded};
use crate::workspace::compose::presets::{self, FACTORY};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

const FILE: &str = "workspace-layouts-v1.json";
const LIMIT: u64 = 512 * 1024;
const MAX_CUSTOM: usize = 32;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entries {
    version: u32,
    // Preserve duplicates during decoding so registration can reject them.
    custom: Vec<(String, Saved)>,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid layout or duplicate name",
    )
}

impl Entries {
    fn check(&self) -> io::Result<()> {
        if self.version != 1 || self.custom.len() > MAX_CUSTOM {
            return Err(invalid());
        }
        let mut names = presets::registry().ok_or_else(invalid)?;
        for (name, saved) in &self.custom {
            if saved.version != 2 || saved.mixer_devices_ratio.is_some() {
                return Err(invalid());
            }
            saved
                .staged()
                .ok_or_else(invalid)?
                .register(&mut names, name)
                .map_err(|_| invalid())?;
        }
        Ok(())
    }
}

pub(crate) struct Library {
    entries: Entries,
    original: Option<Vec<u8>>,
}

fn read(dir: &Path) -> io::Result<Option<Vec<u8>>> {
    match read_bounded(&dir.join(FILE), LIMIT) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Library {
    pub(crate) fn load(dir: &Path) -> io::Result<Self> {
        let original = read(dir)?;
        let entries = match original.as_deref() {
            Some(bytes) => serde_json::from_slice(bytes)?,
            None => Entries {
                version: 1,
                custom: vec![],
            },
        };
        entries.check()?;
        Ok(Self { entries, original })
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.custom.iter().map(|(name, _)| name.as_str())
    }

    fn change(
        &mut self,
        dir: &Path,
        edit: impl FnOnce(&mut Vec<(String, Saved)>) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut candidate = self.entries.clone();
        edit(&mut candidate.custom)?;
        candidate.check()?;
        let bytes = serde_json::to_vec(&candidate)?;
        fs::create_dir_all(dir)?;
        // Unique temp names prevent partial files; a separate lock protects
        // read/compare/rename when two Studio instances share a profile.
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("workspace-layouts.lock"))?;
        lock.try_lock()
            .map_err(|_| io::Error::other("Layouts are busy · retry"))?;
        if read(dir)? != self.original {
            return Err(io::Error::other("Layouts changed · reopen the picker"));
        }
        publish(dir, FILE, &bytes, LIMIT)?;
        self.entries = candidate;
        self.original = Some(bytes);
        Ok(())
    }

    pub(super) fn create(&mut self, dir: &Path, name: String, mut saved: Saved) -> io::Result<()> {
        // Named Compose layouts never silently spawn or close native windows.
        saved.mixer_devices_ratio = None;
        saved.mixer_devices_arrangement = None;
        self.change(dir, |v| {
            v.push((name, saved));
            Ok(())
        })
    }

    pub(crate) fn rename(&mut self, dir: &Path, old: &str, new: String) -> io::Result<()> {
        self.change(dir, |v| {
            v.iter_mut().find(|(n, _)| n == old).ok_or_else(invalid)?.0 = new;
            Ok(())
        })
    }

    pub(crate) fn delete(&mut self, dir: &Path, name: &str) -> io::Result<()> {
        self.change(dir, |v| {
            let index = v.iter().position(|(n, _)| n == name).ok_or_else(invalid)?;
            v.remove(index);
            Ok(())
        })
    }

    pub(super) fn resolve(&self, name: &str) -> Option<(Saved, bool)> {
        if let Some(recipe) = FACTORY.iter().find(|r| r.name == name) {
            let host = recipe.build()?;
            return Some((
                Saved {
                    version: 2,
                    left: host.left().key().into(),
                    ratio_bp: host.ratio_bp(),
                    layout: Some(host.encode()?),
                    height: recipe.height,
                    browser: recipe.browser,
                    browser_width: 300.,
                    mixer_devices_ratio: None,
                    mixer_devices_arrangement: None,
                },
                recipe.mixer_window,
            ));
        }
        self.entries
            .custom
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, layout)| (layout.clone(), false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_writers_and_invalid_names_never_replace_a_saved_layout() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("layouts-{}", uuid::Uuid::new_v4()));
        let mut a = Library::load(&dir)?;
        let mut b = Library::load(&dir)?;
        let (sound, _) = a.resolve("Sound Design").unwrap();
        a.create(&dir, "Keys".into(), sound.clone())?;
        let before = read(&dir)?;
        assert!(b.create(&dir, "Old".into(), sound.clone()).is_err());
        assert!(a.rename(&dir, "Keys", "Compose".into()).is_err());
        assert!(a.create(&dir, "Keys".into(), sound).is_err());
        assert!(a.delete(&dir, "Drums").is_err());
        assert_eq!(read(&dir)?, before);
        a.rename(&dir, "Keys", "Pad".into())?;
        let mut reopened = Library::load(&dir)?;
        let (saved, float) = reopened.resolve("Pad").unwrap();
        assert!(
            !float
                && saved
                    .staged()
                    .unwrap()
                    .mounted(crate::workspace::Panel::Precision)
        );
        reopened.delete(&dir, "Pad")?;
        assert_eq!(Library::load(&dir)?.names().count(), 0);
        assert!(!dir.join(super::super::FILE).exists());
        fs::write(dir.join(FILE), b"{broken")?;
        assert!(Library::load(&dir).is_err());
        assert_eq!(fs::read(dir.join(FILE))?, b"{broken");
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
