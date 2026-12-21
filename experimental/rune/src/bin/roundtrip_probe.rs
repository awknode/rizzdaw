//! Cross-frontend round-trip verification probe.
//!
//! Opens a project through the Rune controller, writes a fresh copy through
//! Rune's save path, and renders a reference WAV through Rune's export path.
//! An outer witness then validates/renders the same files with the shipping
//! (egui) rizzdaw-cli and compares. Opt-in verification tooling.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use rizzdaw_rune::controller::Controller;

fn main() -> Result<()> {
    let project = PathBuf::from(
        std::env::args()
            .nth(1)
            .context("usage: roundtrip_probe <project.rizz|project.rizz.json> <workdir>")?,
    );
    let work = PathBuf::from(std::env::args().nth(2).context("workdir")?);
    fs::create_dir_all(&work)?;
    // Open a copy inside the workdir so export siblings land there too.
    // Project media live beside the document, so mirror the whole folder.
    if let Some(parent) = project.parent() {
        for entry in fs::read_dir(parent)? {
            let entry = entry?;
            if entry.file_type()?.is_file()
                && let Some(name) = entry.file_name().to_str()
                && !name.starts_with("Rune Mix")
                && name != "rune-saved.rizz"
                && name != "egui-edited.rizz"
                && name != "cli-render.wav"
            {
                fs::copy(entry.path(), work.join(name))?;
            }
        }
    }
    let local = work.join(project.file_name().context("project file name")?);
    if !local.exists() {
        fs::copy(&project, &local)?;
    }
    let ctl = Controller::open(&local, true)?;
    let saved = ctl.save_copy_to(work.join("rune-saved.rizz"))?;
    eprintln!("probe: rune-saved copy at {}", saved.display());
    let wav = ctl.export_wav()?;
    eprintln!("probe: rune export at {}", wav.display());
    println!("{}", wav.display());
    Ok(())
}
