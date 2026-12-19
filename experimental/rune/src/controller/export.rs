//! Snapshot-based stereo mixdown. Only the document and resident media are shared.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use anyhow::{Context, Result, ensure};
use rizz_core::{ConstantTempoMap, Document, ProjectId, Ticks, TimeMap};
use rizz_engine::{
    CompileIssueKind, DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins,
    OfflineRenderer, compile,
};

use super::DocumentController;

const BLOCK: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WavRange {
    /// Tick zero through the end of the last clip, ignoring transport looping.
    #[default]
    Song,
    /// One pass over the stored loop, even if playback looping is disabled.
    Loop,
    /// Absolute start (inclusive) and end (exclusive), in project ticks.
    Ticks(i64, i64),
}

impl WavRange {
    /// The same musical bounds for the output preview and the offline renderer.
    pub fn bounds(self, doc: &Document) -> Result<(Ticks, Ticks)> {
        let (from, to) = match self {
            Self::Song => {
                let end = doc
                    .tracks()
                    .iter()
                    .flat_map(|t| t.clips())
                    .map(|c| c.end())
                    .max()
                    .context("no clips to export")?;
                (Ticks(0), end)
            }
            Self::Loop => doc.loop_range().context("no loop range to export")?,
            Self::Ticks(a, b) => (Ticks(a), Ticks(b)),
        };
        ensure!(from >= Ticks(0) && from < to, "invalid WAV range");
        Ok((from, to))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WavDepth {
    #[default]
    Float32,
    Pcm24,
    Pcm16,
}

impl DocumentController {
    pub fn render_rate(&self) -> u32 {
        self.audio.map.sample_rate()
    }
    /// Blocking full-song export to a new sibling WAV. Never call from audio.
    pub fn export_wav(&self) -> Result<PathBuf> {
        self.export_wav_with(WavRange::Song, WavDepth::Float32)
    }

    pub fn export_wav_with(&self, range: WavRange, depth: WavDepth) -> Result<PathBuf> {
        self.export_wav_to(&self.new_wav_path(), range, depth)
    }

    /// Render to a new file, keeping external plugin capture and hosting on the owner thread.
    pub fn export_wav_to(&self, path: &Path, range: WavRange, depth: WavDepth) -> Result<PathBuf> {
        let mut mix = self.wav_snapshot(path)?;
        if self.plugins_active() || self.offline_inserts() > 0 {
            mix.doc = self.captured_project()?;
            let host = self.export_host(&mix.doc)?;
            return mix.render(range, depth, Some(&host));
        }
        mix.render(range, depth, None)
    }

    /// Capture edits now. Poll `is_finished` before joining on the UI thread.
    pub fn export_wav_async(&self) -> Result<JoinHandle<Result<PathBuf>>> {
        self.export_wav_async_with(WavRange::Song, WavDepth::Float32)
    }

    pub fn export_wav_async_with(
        &self,
        range: WavRange,
        depth: WavDepth,
    ) -> Result<JoinHandle<Result<PathBuf>>> {
        self.export_wav_async_to(&self.new_wav_path(), range, depth)
    }

    pub fn export_wav_async_to(
        &self,
        path: &Path,
        range: WavRange,
        depth: WavDepth,
    ) -> Result<JoinHandle<Result<PathBuf>>> {
        ensure!(
            !self.plugins_active() && self.offline_inserts() == 0,
            "External effects require owner-thread export"
        );
        let snapshot = self.wav_snapshot(path)?;
        thread::Builder::new()
            .name("rune-wav".into())
            .spawn(move || snapshot.render(range, depth, None))
            .context("starting WAV export")
    }

    fn new_wav_path(&self) -> PathBuf {
        self.source()
            .with_file_name(format!("Rune Mix {}.wav", ProjectId::new()))
    }

    fn wav_snapshot(&self, path: &Path) -> Result<Snapshot> {
        Ok(Snapshot {
            target: wav_target(path)?,
            doc: self.project().clone(),
            media: MediaCacheProvider::new(self.audio.cache.clone()),
            rate: self.render_rate(),
        })
    }
}

fn wav_target(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().context("Enter a WAV filename")?;
    // file_name skips trailing separators and `/.`. Never redirect a directory
    // selection to a sibling, or rebuild the native path from display text.
    ensure!(
        path.as_os_str()
            .as_encoded_bytes()
            .ends_with(name.as_encoded_bytes())
            && !name
                .to_str()
                .is_some_and(|n| n.trim().is_empty() || n.trim().eq_ignore_ascii_case(".wav")),
        "Enter a filename before .wav"
    );
    let target = match path.extension() {
        None if path.is_dir() => anyhow::bail!("Choose a filename inside the folder"),
        None => path.with_extension("wav"),
        Some(ext) if ext.eq_ignore_ascii_case("wav") => path.to_owned(),
        _ => anyhow::bail!("Choose a .wav filename"),
    };
    // Fail early even for a dangling symlink. publish still enforces create-new
    // atomically if the name is claimed while the renderer is working.
    match fs::symlink_metadata(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(target),
        Err(e) => Err(e).context("checking WAV destination"),
        Ok(_) => anyhow::bail!("WAV destination already exists · choose a new filename"),
    }
}

struct Snapshot {
    doc: Arc<Document>,
    media: MediaCacheProvider,
    rate: u32,
    target: PathBuf,
}

impl Snapshot {
    fn render(
        self,
        range: WavRange,
        depth: WavDepth,
        host: Option<&rizz_plugin_clap::host_service::PluginHostService>,
    ) -> Result<PathBuf> {
        let (from, to) = range.bounds(&self.doc)?;
        let map = ConstantTempoMap::new(self.doc.tempo(), self.rate)?;
        let start = map.ticks_to_samples(from).get();
        let end = map.ticks_to_samples(to).get();
        ensure!(end > start, "WAV range shorter than one frame");
        // Bound work including pre-roll, and reject RIFF overflow before any I/O.
        let limit = (u32::MAX - 50) / u32::from(depth.frame_bytes());
        ensure!(end <= i64::from(limit), "WAV range exceeds RIFF limit");
        let (start, end) = (start as usize, end as usize);

        // Never recompile against the live plan: its processors are in use.
        let doc = (*self.doc).clone().with_loop(None, false)?;
        let external = host.map(rizz_engine::plugin_node::ClapPluginProvider::new);
        let provider: &dyn rizz_engine::PluginProvider = match &external {
            Some(p) => p,
            None => &NoPlugins,
        };
        let plan = compile(
            &doc,
            &self.media,
            &DspProcessorFactory::new(),
            provider,
            EngineConfig::new(self.rate, BLOCK),
        )
        .context("compiling WAV mix")?;
        for warning in &plan.report().warnings {
            ensure!(
                !matches!(
                    warning.kind,
                    CompileIssueKind::MediaUnavailable
                        | CompileIssueKind::DeviceUnavailable
                        | CompileIssueKind::SynthBudgetExceeded
                ),
                "incomplete WAV mix: {}",
                warning.message
            );
        }
        let plan = Arc::new(plan);
        let mut renderer = OfflineRenderer::new(plan.clone(), BLOCK)?;
        let target = self.target;
        publish(&target, |out| {
            depth.header(out, self.rate, (end - start) as u32)?;
            let mut dither = Dither(0x5DEE_CE66_2B58_1D01);
            let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
            // Run from zero so effects and automation match a trim of the full mix.
            for offset in (0..end).step_by(BLOCK) {
                let n = BLOCK.min(end - offset);
                renderer.render_into(&mut left[..n], &mut right[..n]);
                ensure!(!renderer.engine_mut().is_faulted(), "offline engine fault");
                for i in start.saturating_sub(offset)..n {
                    for sample in [left[i], right[i]] {
                        ensure!(sample.is_finite(), "non-finite WAV sample");
                        match depth {
                            WavDepth::Float32 => out.write_all(&sample.to_le_bytes())?,
                            WavDepth::Pcm24 => {
                                out.write_all(&dither.pcm(sample, 24).to_le_bytes()[..3])?
                            }
                            WavDepth::Pcm16 => {
                                out.write_all(&dither.pcm(sample, 16).to_le_bytes()[..2])?
                            }
                        }
                    }
                }
            }
            for device in super::plugins::slots(&doc) {
                ensure!(
                    plan.device_nonfinite_count(device.id()).unwrap_or_default() == 0,
                    "Device returned non-finite audio; WAV discarded"
                );
            }
            Ok(())
        })?;
        Ok(target)
    }
}

impl WavDepth {
    fn frame_bytes(self) -> u16 {
        match self {
            Self::Float32 => 8,
            Self::Pcm24 => 6,
            Self::Pcm16 => 4,
        }
    }

    // Stereo RIFF/WAVE. The frame count is known, so no seeking or header rewrite.
    fn header(self, out: &mut impl Write, rate: u32, frames: u32) -> Result<()> {
        let align = self.frame_bytes();
        let data = frames * u32::from(align);
        let float = self == Self::Float32;
        let (tag, fmt_size, overhead) = if float {
            (3u16, 18u32, 50)
        } else {
            (1, 16, 36)
        };
        out.write_all(b"RIFF")?;
        out.write_all(&(data + overhead).to_le_bytes())?;
        out.write_all(b"WAVEfmt ")?;
        out.write_all(&fmt_size.to_le_bytes())?;
        out.write_all(&tag.to_le_bytes())?;
        out.write_all(&2u16.to_le_bytes())?;
        out.write_all(&rate.to_le_bytes())?;
        out.write_all(&(rate * u32::from(align)).to_le_bytes())?;
        out.write_all(&align.to_le_bytes())?;
        out.write_all(&(align * 4).to_le_bytes())?;
        if float {
            out.write_all(&0u16.to_le_bytes())?; // cbSize
            out.write_all(b"fact\x04\0\0\0")?;
            out.write_all(&frames.to_le_bytes())?;
        }
        out.write_all(b"data")?;
        out.write_all(&data.to_le_bytes())?;
        Ok(())
    }
}

// Same deterministic xorshift64* TPDF stream as the CLI, across both channels.
struct Dither(u64);

impl Dither {
    fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let bits = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        bits as f64 / (1u64 << 53) as f64 - 0.5
    }

    fn pcm(&mut self, sample: f32, bits: u32) -> i32 {
        let scale = f64::from(1u32 << (bits - 1));
        let noise = self.uniform() + self.uniform();
        (f64::from(sample).clamp(-1.0, 1.0) * scale + noise)
            .round()
            .clamp(-scale, scale - 1.0) as i32
    }
}

fn publish(target: &Path, write: impl FnOnce(&mut BufWriter<File>) -> Result<()>) -> Result<()> {
    let stage = target.with_file_name(format!(".rune-{}.tmp", ProjectId::new()));
    let file = File::create_new(&stage).context("creating temporary WAV")?;
    let result = (|| -> Result<()> {
        let mut out = BufWriter::new(file);
        write(&mut out)?;
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        // Atomic create-new, even when a competing writer has claimed the name.
        fs::hard_link(&stage, target)
            .with_context(|| format!("publishing {}", target.display()))?;
        Ok(())
    })();
    let _ = fs::remove_file(stage);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_media::decode_file;
    use serde_json::{Value, json};

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Result<Self> {
            let path = std::env::temp_dir().join(format!("rune-wav-{}", ProjectId::new()));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }

        fn open(&self) -> Result<DocumentController> {
            let source = self.0.join("song.rizz.json");
            let mut file: Value = serde_json::from_str(include_str!(
                "../../../../examples/afterglow/Afterglow.rizz.json"
            ))?;
            let project = &mut file["project"];
            project["media"] = json!([project["media"][0]]);
            project["tracks"] = json!([project["tracks"][0]]);
            project["loop"] = json!({"enabled":true, "start_ticks":240, "end_ticks":480});
            let clips = &mut project["tracks"][0]["clips"];
            clips[0]["length_ticks"] = json!(960);
            clips[1]["start_ticks"] = json!(1920);
            clips[1]["length_ticks"] = json!(960);
            fs::write(
                self.0.join("break.wav"),
                include_bytes!("../../../../examples/afterglow/break.wav"),
            )?;
            fs::write(&source, serde_json::to_vec(&file)?)?;
            DocumentController::open(source, true)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn full_song_uses_resident_snapshot_and_ignores_playback_loop() -> Result<()> {
        let folder = Folder::new()?;
        let mut ctl = folder.open()?;
        let source = ctl.source().to_owned();
        let original = fs::read(&source)?;
        fs::remove_file(folder.0.join("break.wav"))?;
        let track = ctl.project().tracks()[0].id();
        ctl.set_pan(track, -1.0)?;
        let edited = ctl.project().clone();
        let job = ctl.export_wav_async()?;
        ctl.set_pan(track, 1.0)?;
        let first = job.join().expect("worker panicked")?;
        assert_eq!(first.parent(), source.parent());
        assert_eq!(first.extension().unwrap(), "wav");
        let audio = decode_file(&first)?.buffer;
        assert_eq!((audio.sample_rate(), audio.num_channels()), (48_000, 2));
        assert_eq!(audio.frames(), 72_000);
        assert!(audio.channel(0)[24_000..48_000].iter().all(|x| *x == 0.0));
        assert!(audio.channel(0)[48_000..].iter().any(|x| x.abs() > 0.01));
        assert!(audio.channel(1).iter().all(|x| x.abs() < 0.0001));
        assert!(ctl.undo()?);
        let second = ctl.export_wav()?;
        assert_ne!(first, second);
        assert_eq!(fs::read(first)?, fs::read(second)?);
        assert!(Arc::ptr_eq(ctl.project(), &edited));
        assert!(ctl.undo_stack().is_dirty() && ctl.undo_stack().can_redo());
        assert_eq!(ctl.source(), source);
        assert_eq!(fs::read(source)?, original);
        Ok(())
    }

    #[test]
    fn loop_is_a_trim_and_integer_exports_are_deterministic() -> Result<()> {
        let folder = Folder::new()?;
        let ctl = folder.open()?;
        let song = decode_file(&ctl.export_wav()?)?.buffer;
        let region = decode_file(&ctl.export_wav_with(WavRange::Loop, WavDepth::Float32)?)?.buffer;
        assert_eq!(region.frames(), 6_000);
        assert_eq!(region.channel(0), &song.channel(0)[6_000..12_000]);
        for (depth, bits) in [(WavDepth::Pcm16, 16u16), (WavDepth::Pcm24, 24)] {
            let first = ctl.export_wav_with(WavRange::Ticks(240, 480), depth)?;
            let second = ctl.export_wav_with(WavRange::Loop, depth)?;
            let bytes = fs::read(&first)?;
            assert_eq!(&bytes[34..36], &bits.to_le_bytes());
            assert_eq!(bytes, fs::read(second)?);
            let pcm = decode_file(&first)?.buffer;
            assert_eq!(pcm.frames(), 6_000);
            let tolerance = 1.5 / (1u32 << (bits - 1)) as f32;
            for (&a, &b) in pcm.channel(0).iter().zip(region.channel(0)) {
                assert!((a - b).abs() <= tolerance);
            }
        }
        Ok(())
    }

    #[test]
    fn named_exports_use_chosen_directory_range_and_depth() -> Result<()> {
        let folder = Folder::new()?;
        let ctl = folder.open()?;
        let output = folder.0.join("Other folder");
        fs::create_dir(&output)?;
        let source = ctl.source().to_owned();
        let original = ctl.project().clone();
        let path = output.join("Loop mix.WAV");
        assert_eq!(
            ctl.export_wav_to(&path, WavRange::Loop, WavDepth::Pcm24)?,
            path
        );
        let clip = ctl.project().tracks()[0].clips()[1].as_ref();
        let job = ctl.export_wav_async_to(
            &output.join("Second clip"),
            WavRange::Ticks(clip.start().get(), clip.end().get()),
            WavDepth::Pcm16,
        )?;
        let rendered = job.join().expect("worker panicked")?;
        assert_eq!(rendered, output.join("Second clip.wav"));
        for (file, frames, bits) in [(path, 6_000, 24), (rendered, 24_000, 16)] {
            let wav = hound::WavReader::open(file)?;
            assert_eq!(wav.duration(), frames);
            assert_eq!(wav.spec().bits_per_sample, bits);
        }
        assert!(Arc::ptr_eq(&original, ctl.project()));
        assert_eq!(ctl.source(), source);
        Ok(())
    }

    #[test]
    fn named_exports_reject_invalid_names_and_competing_writers() -> Result<()> {
        let folder = Folder::new()?;
        let ctl = folder.open()?;
        let media = folder.0.join("break.wav");
        let original = fs::read(&media)?;
        fs::create_dir(folder.0.join("dir"))?;
        let before = fs::read_dir(&folder.0)?.count();
        for name in [
            "break",
            "break.wav",
            "song.rizz.json",
            "mix.mp3",
            ".wav",
            "  ",
            "dir",
            "dir/",
            "dir/.",
        ] {
            let path = folder.0.join(name);
            assert!(
                ctl.export_wav_to(&path, WavRange::Loop, WavDepth::Float32)
                    .is_err()
            );
            assert!(
                ctl.export_wav_async_to(&path, WavRange::Loop, WavDepth::Float32)
                    .is_err()
            );
        }
        assert_eq!(fs::read(media)?, original);
        let target = wav_target(&folder.0.join("race.wav"))?;
        assert!(
            publish(&target, |out| {
                out.write_all(b"staged")?;
                fs::write(&target, b"competing writer")?;
                Ok(())
            })
            .is_err()
        );
        assert_eq!(fs::read(target)?, b"competing writer");
        assert_eq!(fs::read_dir(&folder.0)?.count(), before + 1);
        Ok(())
    }

    #[test]
    fn failures_leave_no_partial_output_or_replacement() -> Result<()> {
        let folder = Folder::new()?;
        let ctl = folder.open()?;
        let count = || fs::read_dir(&folder.0).unwrap().count();
        let before = count();
        for (a, b) in [(-1, 2), (1, 1), (2, 1), (0, i64::MAX)] {
            assert!(
                ctl.export_wav_with(WavRange::Ticks(a, b), WavDepth::Float32)
                    .is_err()
            );
        }
        let target = folder.0.join("break.wav");
        let original = fs::read(&target)?;
        assert!(publish(&target, |_| Ok(())).is_err());
        assert_eq!(fs::read(target)?, original);
        assert!(
            publish(&folder.0.join("new.wav"), |out| {
                out.write_all(b"incomplete")?;
                anyhow::bail!("simulated failure")
            })
            .is_err()
        );
        assert_eq!(count(), before);
        Ok(())
    }
}
