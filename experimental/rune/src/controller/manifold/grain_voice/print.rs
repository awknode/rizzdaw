//! Worker-only dry phrase printing. Render one continuous cloud, including
//! leading rests and the final gate release. The caller owns the published path.
use super::GrainVoice;
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File},
    io::{BufWriter, ErrorKind},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Half-open output-frame offsets from phrase zero, velocity in (0, 1].
#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub start: u64,
    pub end: u64,
    pub pitch: u8,
    pub velocity: f32,
}

struct Edge {
    frame: u64,
    pitch: u8,
    velocity: Option<f32>,
}

fn schedule(rate: u32, notes: &[Note]) -> Result<Vec<Edge>> {
    ensure!(
        (8_000..=192_000).contains(&rate),
        "Invalid grain print rate"
    );
    ensure!(
        (1..=4096).contains(&notes.len()),
        "Expected 1–4096 grain notes"
    );
    let mut edges = Vec::with_capacity(notes.len() * 2);
    for &Note {
        start,
        end,
        pitch,
        velocity,
    } in notes
    {
        ensure!(
            start < end && end <= 30 * u64::from(rate),
            "Expected a positive grain note within 30 seconds"
        );
        ensure!(
            pitch < 128 && velocity > 0. && velocity <= 1.,
            "Invalid grain pitch or velocity"
        );
        edges.push(Edge {
            frame: start,
            pitch,
            velocity: Some(velocity),
        });
        edges.push(Edge {
            frame: end,
            pitch,
            velocity: None,
        });
    }
    // Release before re-attack. Preserve input priority for coincident attacks.
    edges.sort_by_key(|e| (e.frame, e.velocity.is_some()));
    Ok(edges)
}

fn render(mut voice: GrainVoice, rate: u32, edges: &[Edge], file: File) -> Result<()> {
    let end = edges
        .last()
        .context("Empty grain schedule")?
        .frame
        .checked_add(voice.release as u64)
        .context("Grain release overflow")?;
    let mut wav = hound::WavWriter::new(
        BufWriter::new(&file),
        hound::WavSpec {
            channels: 2,
            bits_per_sample: 32,
            sample_rate: rate,
            sample_format: hound::SampleFormat::Float,
        },
    )?;
    let mut left = [0.; 1024];
    let mut right = [0.; 1024];
    let mut position = 0;
    let mut remaining = edges;
    let mut signal = false;
    while position < end {
        while let Some((edge, rest)) = remaining.split_first() {
            if edge.frame != position {
                break;
            }
            match edge.velocity {
                Some(v) => voice.note_on(edge.pitch, v),
                None => voice.note_off(edge.pitch),
            }
            remaining = rest;
        }
        let next = remaining.first().map_or(end, |edge| edge.frame);
        let n = (next - position).min(left.len() as u64) as usize;
        left[..n].fill(f32::NAN);
        right[..n].fill(f32::NAN);
        voice.render(&mut left[..n], &mut right[..n]);
        for i in 0..n {
            for sample in [left[i], right[i]] {
                ensure!(sample.is_finite(), "Nonfinite grain print sample");
                // GrainVoice limits to ±1, so a rail hit may already be clipped.
                ensure!(
                    sample.abs() < 1.,
                    "Grain print reached full scale at frame {} · lower velocity or wet mix",
                    position + i as u64
                );
                signal |= sample != 0.;
                wav.write_sample(sample)?;
            }
        }
        position += n as u64;
    }
    ensure!(
        signal,
        "Silent grain print · check the source, density and note lengths"
    );
    ensure!(
        remaining.is_empty() && u64::from(wav.duration()) == end,
        "Incomplete grain print"
    );
    wav.finalize()?;
    file.sync_all()?;
    Ok(())
}

struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        // Never unlink the public name: it may no longer belong to us.
        let _ = fs::remove_file(&self.0);
    }
}

fn publish(stage: &Stage, dir: &Path, stem: &str) -> Result<PathBuf> {
    for suffix in 0..64 {
        let target = dir.join(format!("Grain {stem}-{suffix}.wav"));
        match fs::hard_link(&stage.0, &target) {
            Ok(()) => return Ok(target),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).context("Publishing grain print beside project"),
        }
    }
    bail!("Grain print names occupied")
}

/// Consume a freshly prepared voice at its output rate. The directory must
/// already exist and support same-filesystem hard links (atomic no-replace).
pub fn write(voice: GrainVoice, rate: u32, notes: &[Note], dir: &Path) -> Result<PathBuf> {
    let edges = schedule(rate, notes)?;
    // The voice stores rounded ramp lengths, not a recoverable exact clock.
    ensure!(
        voice.attack == (rate as usize * 5).div_ceil(1000)
            && voice.release == (rate as usize * 80).div_ceil(1000),
        "Grain voice and print rates disagree"
    );
    ensure!(
        voice.keys == 0 && voice.idle(),
        "Prepare a fresh grain voice before printing"
    );
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let stem = format!("{}-{now}", std::process::id());
    // The clock only suggests a name. Exclusive creation and linking decide
    // ownership, including on filesystems with coarse timestamp resolution.
    for suffix in 0..64 {
        let path = dir.join(format!(".rune-grain-{stem}-{suffix}.tmp"));
        let file = match File::create_new(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).context("Staging grain print beside project"),
        };
        let stage = Stage(path);
        render(voice, rate, &edges, file)?;
        return publish(&stage, dir, &stem);
    }
    bail!("Grain staging names occupied")
}

#[cfg(test)]
#[path = "print/tests.rs"]
mod tests;
