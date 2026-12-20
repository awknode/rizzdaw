//! One complete graph pass per nonempty source track, in document order.

use super::{DocumentController, WavDepth, WavRange};
use anyhow::{Context, Result, ensure};
use rizz_engine::mix::v2::{Patch, Role};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};

// Each pass runs *all* tracks from zero. Bound both graph width and aggregate
// work (including pre-roll); even float output stays below 4 GiB per set.
const MAX_TRACKS: usize = 64;
const MAX_PASS_FRAMES: usize = 512_000_000;

impl DocumentController {
    /// Bounce aligned stereo source WAVs into a fresh subfolder of `parent`.
    /// Post-inserts, duck, pan and fader (including mute/solo routing), before
    /// parent buses, returns and master processing. Not a summable master mix.
    pub fn export_stems_async_to(
        &self,
        parent: &Path,
        range: WavRange,
        depth: WavDepth,
    ) -> Result<JoinHandle<Result<PathBuf>>> {
        self.export_set(parent, range, depth, false)
    }

    /// Publish the stereo master and aligned sources together, from one
    /// immutable snapshot. A failed pass leaves no partial delivery.
    pub fn export_delivery_async_to(
        &self,
        parent: &Path,
        range: WavRange,
        depth: WavDepth,
    ) -> Result<JoinHandle<Result<PathBuf>>> {
        self.export_set(parent, range, depth, true)
    }

    fn export_set(
        &self,
        parent: &Path,
        range: WavRange,
        depth: WavDepth,
        master: bool,
    ) -> Result<JoinHandle<Result<PathBuf>>> {
        ensure!(
            !self.plugins_active() && self.offline_inserts() == 0,
            "Bounce stems requires native devices only · remove external slots first"
        );
        ensure!(
            self.project().tracks().len() <= MAX_TRACKS,
            "Bounce stems supports up to {MAX_TRACKS} tracks including buses"
        );
        let snapshot = self.wav_snapshot();
        let frames = snapshot.frames(range, depth)?;
        let mut tracks = Vec::new();
        for (index, track) in snapshot.doc.tracks().iter().enumerate() {
            if !track.clips().is_empty()
                && Patch::read(track).map_err(anyhow::Error::msg)?.role == Role::Track
            {
                tracks.push((Some(track.id()), file_name(index + 1, track.name())));
            }
        }
        ensure!(
            !tracks.is_empty(),
            "Add clips to a source track before bouncing stems"
        );
        if master {
            tracks.push((None, "Master.wav".into()));
        }
        ensure!(
            frames.end <= MAX_PASS_FRAMES / tracks.len(),
            "Stems exceed 512M frames including pre-roll · choose an earlier end or fewer tracks"
        );
        let parent = parent.to_owned();
        thread::Builder::new()
            .name("rune-stems".into())
            .spawn(move || {
                publish_set(&parent, |stage| {
                    for (id, name) in tracks {
                        let file = File::create_new(stage.join(&name))
                            .with_context(|| format!("creating {name}"))?;
                        let mut out = BufWriter::new(file);
                        snapshot
                            .write_pass(&mut out, frames.clone(), depth, None, id)
                            .with_context(|| format!("bouncing {name}"))?;
                        out.flush()?;
                        out.get_ref().sync_all()?;
                    }
                    Ok(())
                })
            })
            .context("starting stem bounce")
    }
}

fn file_name(number: usize, name: &str) -> String {
    // A numeric prefix also disambiguates case folds and reserved device names.
    // Limit by Unicode scalar count to bound both UTF-8 and UTF-16 components.
    let label: String = name
        .chars()
        .take(48)
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let label = label.trim_matches([' ', '_', '-']);
    let label = if label.is_empty() { "Track" } else { label };
    format!("{number:02} - {label}.wav")
}

struct Stage {
    path: PathBuf,
    published: bool,
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn publish_set(parent: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<PathBuf> {
    let path = parent.join(format!(".rune-{}.tmp", rizz_core::ProjectId::new()));
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    builder
        .create(&path)
        .context("creating temporary stem folder")?;
    let mut stage = Stage {
        path,
        published: false,
    };
    write(&stage.path)?;
    // Generate an independent destination only once every file is closed and
    // synced. Never merge sets. A single same-parent directory rename publishes
    // them together and cannot replace a file, symlink or populated directory.
    let target = parent.join(format!("Rune Stems {}", rizz_core::ProjectId::new()));
    match fs::symlink_metadata(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).context("checking stem destination"),
        Ok(_) => anyhow::bail!("Stem folder already exists · retry bounce"),
    }
    fs::rename(&stage.path, &target).context("publishing stem folder")?;
    stage.published = true;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_second_file_discards_the_entire_stage_and_keeps_existing_files() -> Result<()> {
        let parent = std::env::temp_dir().join(format!("stem-set-{}", rizz_core::ProjectId::new()));
        fs::create_dir(&parent)?;
        let name = file_name(1, "../../CON");
        assert_eq!(name, "01 - CON.wav");
        let original = parent.join(&name);
        fs::write(&original, b"keep")?;
        let result = publish_set(&parent, |stage| {
            fs::write(stage.join(&name), b"first completed")?;
            fs::write(stage.join(file_name(2, "?")), b"second partial")?;
            anyhow::bail!("simulated write failure")
        });
        assert_eq!(result.unwrap_err().to_string(), "simulated write failure");
        assert_eq!(fs::read_dir(&parent)?.count(), 1);
        assert_eq!(fs::read(&original)?, b"keep");
        fs::remove_dir_all(parent)?;
        Ok(())
    }
}
