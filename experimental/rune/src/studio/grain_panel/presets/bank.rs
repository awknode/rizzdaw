//! Explicit per-user storage. Like Compose layouts, keep the opened bytes
//! for cross-instance conflict detection and publish only complete libraries.
use super::{FACTORY, Sound};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

const FILE: &str = "grain-textures-v1.json";
const LIMIT: u64 = 16 * 1024;
const MAX: usize = 16;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    presets: Vec<(String, Sound)>,
}

impl Saved {
    fn check(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported texture library version");
        ensure!(
            self.presets.len() <= MAX,
            "Library full · remove a preset first"
        );
        let mut names: Vec<_> = FACTORY
            .iter()
            .map(|(name, _)| name.to_lowercase())
            .chain(["init".to_owned()])
            .collect();
        for (name, sound) in &self.presets {
            ensure!(
                !name.is_empty()
                    && name.trim() == name
                    && name.chars().count() <= 32
                    && !name.chars().any(char::is_control),
                "Use a name of 1–32 characters"
            );
            let folded = name.to_lowercase();
            ensure!(
                !names.contains(&folded),
                "Name already used · choose another"
            );
            names.push(folded);
            ensure!(sound.valid(), "Invalid grain preset values");
        }
        Ok(())
    }
}

fn read(dir: &Path) -> Result<Option<Vec<u8>>> {
    let path = dir.join(FILE);
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        meta.is_file() && meta.len() <= LIMIT,
        "Invalid texture library file"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "Texture library too large");
    Ok(Some(bytes))
}

pub(super) struct Bank {
    saved: Saved,
    original: Option<Vec<u8>>,
}

impl Bank {
    pub(super) fn load(dir: &Path) -> Result<Self> {
        let original = read(dir)?;
        let saved = match &original {
            Some(bytes) => serde_json::from_slice(bytes)?,
            None => Saved {
                version: 1,
                presets: Vec::new(),
            },
        };
        saved.check()?;
        Ok(Self { saved, original })
    }

    pub(super) fn entries(&self) -> &[(String, Sound)] {
        &self.saved.presets
    }

    pub(super) fn add(&mut self, dir: &Path, name: &str, sound: Sound) -> Result<()> {
        let mut next = self.saved.clone();
        next.presets.push((name.trim().to_owned(), sound));
        self.publish(dir, next)
    }

    pub(super) fn remove(&mut self, dir: &Path, index: usize) -> Result<()> {
        let mut next = self.saved.clone();
        ensure!(index < next.presets.len(), "Preset no longer available");
        next.presets.remove(index);
        self.publish(dir, next)
    }

    fn publish(&mut self, dir: &Path, next: Saved) -> Result<()> {
        next.check()?;
        let bytes = serde_json::to_vec(&next)?;
        ensure!(bytes.len() as u64 <= LIMIT, "Texture library too large");
        fs::create_dir_all(dir)?;
        let lock_path = dir.join("grain-textures.lock");
        if let Ok(meta) = fs::symlink_metadata(&lock_path) {
            ensure!(meta.is_file(), "Invalid texture library lock");
        }
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)?;
        lock.try_lock()
            .map_err(|_| anyhow::anyhow!("Texture library busy · retry"))?;
        ensure!(
            read(dir)? == self.original,
            "Library changed · reopen Presets"
        );
        let temp = dir.join(format!("{FILE}.{}.tmp", uuid::Uuid::new_v4()));
        let mut file = fs::File::create_new(&temp)?;
        let written = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        written
            .and_then(|_| fs::rename(&temp, dir.join(FILE)))
            .inspect_err(|_| {
                let _ = fs::remove_file(&temp);
            })?;
        self.saved = next;
        self.original = Some(bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grain_presets_reject_stale_writes_and_never_replace_a_bad_file() -> Result<()> {
        let folder = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let dir = folder.path();
        let mut a = Bank::load(dir)?;
        let mut stale = Bank::load(dir)?;
        let mut sound = FACTORY[0].1;
        sound.texture.pitch = 12.3;
        sound.position = 0.12345678;
        sound.spray = 1. / 4096.;
        a.add(dir, "Soft rain", sound)?;
        assert_eq!(Bank::load(dir)?.entries()[0].1, sound);
        let before = read(dir)?;
        assert!(stale.add(dir, "Lost update", sound).is_err());
        for name in ["", "vOcAl", "Init", " soft RAIN ", "Bad\nname"] {
            assert!(a.add(dir, name, sound).is_err());
        }
        let mut bad = sound;
        bad.texture.density = 3.;
        assert!(a.add(dir, "Too slow", bad).is_err());
        bad = sound;
        bad.spray = f32::NAN;
        assert!(a.add(dir, "Invalid", bad).is_err());
        assert_eq!(read(dir)?, before);
        a.remove(dir, 0)?;
        assert!(Bank::load(dir)?.entries().is_empty());
        let path = dir.join(FILE);
        for bytes in [
            vec![b' '; LIMIT as usize + 1],
            br#"{"version":2,"presets":[]}"#.to_vec(),
            b"{".to_vec(),
        ] {
            fs::write(&path, &bytes)?;
            assert!(Bank::load(dir).is_err());
            assert!(a.add(dir, "No overwrite", sound).is_err());
            assert_eq!(fs::read(&path)?, bytes);
        }
        Ok(())
    }
}
