//! Forge capture fixture builder: writes a verified project whose first
//! track carries an enabled, editable Forge instrument, so the cohesive
//! section capture scenes (`forge-adsr1`, `forge-voice`, ...) have real
//! content on any machine. Opt-in verification tooling, not a shipping
//! binary — the same production conversion path the browser install uses,
//! mirrored from the journey fixtures.
//!
//! Usage: forge_fixture <output-project.rizz> [preset-name]

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use rizzdaw_rune::controller::Controller;
use rizzdaw_rune::controller::forge::{ForgeEdit, ForgeEditPoll};

fn finish_forge(ctl: &mut Controller) -> Result<()> {
    for _ in 0..4_000 {
        match ctl.poll_forge_edit() {
            ForgeEditPoll::Finished(result) => {
                return result.map(|_| ()).map_err(anyhow::Error::msg);
            }
            ForgeEditPoll::Running => std::thread::sleep(Duration::from_millis(2)),
            ForgeEditPoll::None => anyhow::bail!("Forge job disappeared"),
        }
    }
    anyhow::bail!("Forge job did not finish")
}

fn main() -> Result<()> {
    let out = std::env::args()
        .nth(1)
        .map(std::path::PathBuf::from)
        .context("usage: forge_fixture <output-project.rizz> [preset-name]")?;
    let preset = std::env::args()
        .nth(2)
        .unwrap_or_else(|| rizz_dsp::forge::presets::ALL[0].name.to_owned());
    let dir = out
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    fs::create_dir_all(&dir)?;
    let seed = Controller::create(&dir.join("Seed.rizz"))?;
    let mut ctl = Controller::open(&seed, true)?;
    let track = ctl.project().tracks()[0].id();
    // Type 1, 480 PPQ, two bars including silence, one C4 quarter note.
    let midi = dir.join("phrase.mid");
    fs::write(&midi, b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0")?;
    ctl.import_midi(track, &midi)?;
    ctl.start_forge_edit(
        track,
        ForgeEdit::ApplyPreset {
            preset: preset.clone(),
        },
    )?;
    finish_forge(&mut ctl)?;
    ctl.save_as(&out)?;
    println!("forge fixture written to {}", out.display());
    Ok(())
}
