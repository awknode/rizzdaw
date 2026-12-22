//! A bundled interchange project needs a writable parent for sibling saves,
//! recordings and recovery. Keep the project and its relative WAVs together.
use super::welcome::{GLOW, NIGHT};
use anyhow::{Context, Result, ensure};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub(super) static DEMOS: OnceLock<PathBuf> = OnceLock::new();

pub(super) fn prepare_bundle() -> Result<()> {
    let exe = std::env::current_exe()?;
    let Some(bin) = exe.parent().filter(|p| p.ends_with("Contents/MacOS")) else {
        return Ok(());
    };
    let source = bin
        .parent()
        .context("Missing Contents")?
        .join("Resources/examples");
    if !source.join(NIGHT).is_file() {
        return Ok(()); // No bundled examples: retain standalone resolution.
    }
    // Only demo copies use this location. Keep existing preferences, recents
    // and pairing files at their current paths.
    let dirs = directories::BaseDirs::new().context("Cannot locate Application Support")?;
    let local = dirs.data_dir().join("RizzDAW-Rune");
    ensure!(local.is_absolute(), "Cannot locate Application Support");
    let demos = publish(&source, &local).context("Preparing writable Studio demos")?;
    let _ = DEMOS.set(demos);
    Ok(())
}

fn publish(source: &Path, local: &Path) -> io::Result<PathBuf> {
    let demos = local.join(concat!("Demos-", env!("CARGO_PKG_VERSION")));
    if !demos.try_exists()? {
        fs::create_dir_all(local)?;
        let staging = rizzdaw_cli::Staging::new(local)?;
        let root = staging.path().join("examples");
        fs::create_dir(&root)?;
        for rel in [NIGHT, GLOW] {
            if rel == GLOW && !source.join(rel).try_exists()? {
                continue;
            }
            let project = Path::new(rel);
            let folder = project.parent().unwrap();
            let from = source.join(folder);
            let to = root.join(folder);
            fs::create_dir(&to)?;
            for entry in fs::read_dir(&from)? {
                let entry = entry?;
                let path = entry.path();
                if path.file_name() != project.file_name()
                    && !path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
                {
                    continue;
                }
                if !entry.file_type()?.is_file() {
                    return Err(io::Error::other("Expected regular bundled demo files"));
                }
                // Do not propagate read-only bundle permissions to the copy.
                let mut out = fs::File::create_new(to.join(entry.file_name()))?;
                io::copy(&mut fs::File::open(path)?, &mut out)?;
            }
            if !root.join(rel).is_file() {
                return Err(io::Error::other("Missing bundled demo project"));
            }
        }
        // A concurrent first launch can publish the complete directory first.
        if let Err(error) = fs::rename(root, &demos)
            && !demos.join(NIGHT).is_file()
        {
            return Err(error);
        }
    }
    // Never merge into or overwrite an existing directory of musician saves.
    if !demos.symlink_metadata()?.is_dir() || !demos.join(NIGHT).is_file() {
        return Err(io::Error::other("Incomplete local Studio demos"));
    }
    Ok(demos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_demos_keep_relative_media_and_sibling_saves() -> Result<()> {
        let temp = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let local = temp.path().join("Application Support");
        let copy = publish(&source, &local)?;
        for rel in [NIGHT, GLOW] {
            let path = copy.join(rel);
            let mut ctl = crate::Controller::open(&path, true)?;
            let save = path.with_file_name("My mix.rizz");
            ctl.save_as(&save)?;
            drop(ctl);
            assert_eq!(publish(&source, &local)?, copy);
            let reopened = crate::Controller::open(&save, true)?;
            assert!(!reopened.project().media().is_empty());
            for media in reopened.project().media().values() {
                let wav = media.path_relative().unwrap();
                assert_eq!(
                    fs::read(path.with_file_name(wav))?,
                    fs::read(source.join(rel).with_file_name(wav))?
                );
            }
        }
        Ok(())
    }
}
