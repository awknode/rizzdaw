//! Worker-only dry phrase printing. Render one continuous cloud, including
//! leading rests and the final gate release. The caller owns the published path.
use super::GrainVoice;
use crate::controller::generated::{Destination, Scratch, regular};
use anyhow::{Context, Result, bail, ensure};
use rizz_core::{MediaId, ProjectId};
use std::{
    fs::{self, File},
    io::{BufWriter, ErrorKind, Read, Seek},
    path::Path,
    sync::Arc,
    time::SystemTime,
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
        "Silent grain print · choose an audible crop or adjust Position and Spray"
    );
    ensure!(
        remaining.is_empty() && u64::from(wav.duration()) == end,
        "Incomplete grain print"
    );
    wav.finalize()?;
    file.sync_all()?;
    Ok(())
}

/// The browser worker holds a strong pin through verified snapshot capture.
pub struct Published(pub(in crate::controller) Arc<Receipt>);

pub(in crate::controller) struct Receipt {
    dest: Destination,
    pin: File,
    length: u64,
    modified: SystemTime,
    pub(in crate::controller) hash: blake3::Hash,
}

impl Receipt {
    pub(in crate::controller) fn check(&self) -> Result<&Path> {
        self.dest.check()?;
        let path = Path::new(self.dest.absolute()?);
        Scratch::verify_file(&self.pin, path).context("Grain WAV replaced · import skipped")?;
        let meta = self.pin.metadata()?;
        ensure!(
            meta.len() == self.length && meta.modified()? == self.modified,
            "Grain WAV changed · import skipped"
        );
        Ok(path)
    }
}

impl Published {
    pub fn import_path(&self) -> Result<&Path> {
        self.0.check()
    }
}

fn publish(stage: &Scratch, dest: &mut Destination, stem: &str) -> Result<()> {
    for suffix in 0..64 {
        dest.set_name(&format!("Grain {stem}-{suffix}.wav"))?;
        dest.check()?;
        stage.verify()?;
        match fs::hard_link(&stage.path, dest.io_path()) {
            Ok(()) => return stage.verify_at(dest.io_path()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).context("Publishing grain print in project media"),
        }
    }
    bail!("Grain print names occupied")
}

/// Consume a freshly prepared voice at its output rate, using the saved
/// project path and the same document identity as the verified source crop.
pub fn write(
    voice: GrainVoice,
    rate: u32,
    notes: &[Note],
    project: &Path,
    owner: ProjectId,
) -> Result<Published> {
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
    ensure!(
        fs::symlink_metadata(project).is_ok_and(|m| regular(&m)),
        "Save the project before printing"
    );
    let stem = MediaId::new().to_string();
    let mut dest = Destination::new(project, owner, &format!("Grain {stem}-0.wav"))?;
    let (stage, file) = dest.scratch()?;
    let mut pin = file.try_clone()?;
    render(voice, rate, &edges, file)?;
    let meta = pin.metadata()?;
    // Hound backpatches the header. Hash the finalized private file via the
    // original open handle, before the public name exists, on the print worker.
    let length = meta.len();
    ensure!(length <= 64 << 20, "Grain print exceeds import limit");
    pin.rewind()?;
    let mut digest = blake3::Hasher::new();
    ensure!(
        std::io::copy(&mut (&pin).take(length + 1), &mut digest)? == length,
        "Grain print changed during verification"
    );
    publish(&stage, &mut dest, &stem)?;
    drop(stage);
    let published = Published(Arc::new(Receipt {
        dest,
        pin,
        length,
        modified: meta.modified()?,
        hash: digest.finalize(),
    }));
    published.import_path()?;
    Ok(published)
}

#[cfg(test)]
#[path = "print/tests.rs"]
mod tests;
