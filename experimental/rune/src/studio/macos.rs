//! Finder launches need neither the checkout nor a writable installation.
use std::{fs, path::PathBuf, sync::OnceLock};

use anyhow::{Context, Result, ensure};

pub(super) static DEMOS: OnceLock<PathBuf> = OnceLock::new();

/// Recordings, renders and recovery files can live next to the session.
/// Give the musician a writable, stable copy outside the signed .app; a
/// version upgrade must not invalidate media paths in saved projects.
pub(super) fn prepare_bundle() -> Result<()> {
    let exe = std::env::current_exe()?;
    let Some(bin) = exe.parent().filter(|p| p.ends_with("Contents/MacOS")) else {
        return Ok(()); // cargo run or standalone executable
    };
    let source = bin
        .parent()
        .context("Missing Contents")?
        .join("Resources/examples");
    let local = super::AppPaths::local().local;
    ensure!(local.is_absolute(), "Cannot locate Application Support");
    let demos = local.join(concat!("Demos-", env!("CARGO_PKG_VERSION")));
    if !demos.exists() {
        fs::create_dir_all(&local)?;
        let temp = local.join(format!(".demos-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&temp)?;
        let result = (|| -> Result<()> {
            for folder in ["night-market", "afterglow"] {
                let dest = temp.join(folder);
                fs::create_dir(&dest)?;
                for entry in fs::read_dir(source.join(folder))? {
                    let entry = entry?;
                    if entry.file_type()?.is_file() {
                        fs::copy(entry.path(), dest.join(entry.file_name()))?;
                    }
                }
            }
            ensure!(
                temp.join(super::welcome::NIGHT_MARKET).is_file(),
                "Missing bundled project"
            );
            fs::rename(&temp, &demos)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(temp);
            // A concurrent launch may have published first.
            if !demos.join(super::welcome::NIGHT_MARKET).is_file() {
                result.context("Preparing bundled Studio projects")?;
            }
        }
    }
    let _ = DEMOS.set(demos);
    Ok(())
}
