//! Forge capture fixture builder: writes a verified project whose first
//! track carries an enabled, editable Forge instrument, so the cohesive
//! section capture scenes (`forge-adsr1`, `forge-voice`, ...) have real
//! content on any machine. Opt-in verification tooling, not a shipping
//! binary — the same production conversion path the browser install uses,
//! mirrored from the journey fixtures.
//!
//! Usage: forge_fixture <output-project.rizz> [preset-name] [--compose|--session]

#[cfg(feature = "workspace-experimental")]
#[path = "forge_fixture/session.rs"]
mod session;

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
    #[cfg(feature = "workspace-experimental")]
    if let Some(mode @ ("--compose" | "--session")) = std::env::args().nth(3).as_deref() {
        return compose(&dir, &out, &preset, mode == "--session");
    }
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

/// Original four-bar phrase. Use the same MIDI take and live instrument
/// transactions as the editor so the captured project can actually be played.
#[cfg(feature = "workspace-experimental")]
fn compose(dir: &Path, out: &Path, preset: &str, session_mix: bool) -> Result<()> {
    use rizz_core::time::TICKS_PER_BAR;
    use rizzdaw_rune::controller::MidiNote;
    let seed = Controller::create(&dir.join("Seed.rizz"))?;
    let mut ctl = Controller::open(&seed, true)?;
    let lead = ctl.project().tracks()[0].id();
    ctl.rename_track(lead, "Glass current")?;
    let bass = ctl.add_track("Low tide")?;
    let pulse = ctl.add_track("Reflections")?;
    for (track, patch, phrase, stride, duration, velocity) in [
        (lead, preset, [60, 63, 67, 70, 67, 65, 63, 67], 480, 370, 86),
        (
            bass,
            "Floor Pillow",
            [36, 36, 43, 36, 36, 36, 43, 36],
            960,
            820,
            72,
        ),
        (
            pulse,
            "Gold Finch",
            [72, 79, 75, 79, 72, 79, 75, 79],
            480,
            135,
            48,
        ),
    ] {
        let mut notes = Vec::new();
        for (bar, shift) in [0, 5, 3, 0].into_iter().enumerate() {
            for step in 0..TICKS_PER_BAR / stride {
                if track == pulse && (step % 2 == 0 || bar == 0) {
                    continue;
                }
                notes.push(MidiNote {
                    start: bar as i64 * TICKS_PER_BAR + step * stride,
                    duration,
                    key: phrase[step as usize] + shift,
                    velocity: velocity + if step % 4 == 0 { 10 } else { 0 },
                });
            }
        }
        ctl.record_midi(track, 0, notes)?;
        ctl.assign_live_preset(track, patch)?;
    }
    if session_mix {
        session::populate(&mut ctl)?;
    }
    ctl.save_as(out)?;
    let reopened = Controller::open(out, true)?;
    let first = &reopened.project().tracks()[0];
    anyhow::ensure!(first.native_instrument().is_some());
    if session_mix {
        anyhow::ensure!(first.devices().len() == 5 && !first.devices()[2].enabled());
        anyhow::ensure!(reopened.project().master().devices().len() == 1);
    }
    anyhow::ensure!(
        Controller::editable_midi_grid(first, &first.clips()[0])?
            .notes
            .len()
            == 32
    );
    println!("Verified Compose project: {}", out.display());
    Ok(())
}
