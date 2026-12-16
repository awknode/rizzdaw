//! Run the shipped CLI as a separate process. Each case owns its files,
//! plugin search roots, cache and recovery tree, including on Windows.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use rizz_core::ProjectId;
use serde_json::Value;

fn target() -> PathBuf {
    if let Some(dir) = env::var_os("CARGO_TARGET_DIR").map(PathBuf::from)
        && dir.is_absolute()
    {
        return dir;
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("target")
}

pub fn artifacts() -> PathBuf {
    target().join("debug")
}

pub fn case_root() -> PathBuf {
    target().join("journeys")
}

pub struct Case {
    pub dir: PathBuf,
}

impl Case {
    pub fn new(name: &str) -> Self {
        Self::under(&case_root(), name)
    }

    fn under(root: &Path, name: &str) -> Self {
        fs::create_dir_all(root).unwrap();
        // Imports and the desktop media worker resolve paths before saving.
        // Start the fixture with that spelling too, even when Cargo supplied
        // C:/... or a symlink. Keep the document comparisons byte-sensitive.
        let root = rizz_persist::paths::canonical_path(root).unwrap();
        let dir = root.join(format!("{name} {}", ProjectId::new()));
        fs::create_dir(&dir).unwrap();
        Self { dir }
    }

    pub fn song(&self) -> PathBuf {
        self.dir.join("MySong.rizz")
    }

    pub fn cli(&self) -> Command {
        let mut cmd =
            Command::new(artifacts().join(format!("rizzdaw-cli{}", env::consts::EXE_SUFFIX)));
        cmd.current_dir(&self.dir)
            .env("APPDATA", self.dir.join("roaming"))
            .env("LOCALAPPDATA", self.dir.join("local"))
            .env("CLAP_PATH", self.dir.join("unrelated"));
        cmd
    }

    pub fn info(&self, project: &Path) -> Value {
        let output = run(self.cli().arg("validate").arg(project));
        assert_eq!(output.trim(), "valid");
        let info = run(self.cli().arg("info").arg(project));
        serde_json::from_str(&info).unwrap()
    }

    /// Returns interleaved L/R samples, checking the audio format and
    /// frame count before allowing sample-by-sample comparisons.
    pub fn render(&self, project: &Path, name: &str, block: usize, frames: usize) -> Vec<f32> {
        let out = self.dir.join(name);
        assert!(!out.exists());
        run(self
            .cli()
            .arg("render")
            .arg(project)
            .arg(&out)
            .arg("--plugin-cache")
            .arg(self.dir.join("private.json"))
            .args(["--rate", "48000", "--block", &block.to_string()]));
        let mut wav = hound::WavReader::open(out).unwrap();
        assert_eq!(
            wav.spec(),
            hound::WavSpec {
                channels: 2,
                sample_rate: 48_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            }
        );
        let samples: Vec<_> = wav.samples::<f32>().map(Result::unwrap).collect();
        assert_eq!(samples.len(), frames * 2);
        assert!(samples.iter().all(|s| s.is_finite()));
        assert!(samples.iter().any(|s| s.abs() > 0.01), "silent {name}");
        samples
    }
}

#[cfg(windows)]
#[test]
fn mixed_windows_root_produces_native_fixture_paths() {
    let parent = Case::new("path spelling");
    let mixed = parent.dir.to_str().unwrap().replace('\\', "/");
    let child = Case::under(Path::new(&mixed), "mixed target");
    // Path equality on Windows treats both separators as equivalent. The
    // media path inside the saved Document is a string, so compare spelling.
    let actual = child.song();
    let expected = parent
        .dir
        .join(child.dir.file_name().unwrap())
        .join("MySong.rizz");
    assert_eq!(actual.as_os_str(), expected.as_os_str());
}

pub fn run(cmd: &mut Command) -> String {
    let output = cmd
        .output()
        .unwrap_or_else(|err| panic!("{cmd:?}: {err}; see tests/journeys/README.md"));
    assert!(output.status.success(), "{cmd:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

impl Drop for Case {
    fn drop(&mut self) {
        if env::var_os("RIZZ_JOURNEYS_KEEP").is_some() || std::thread::panicking() {
            eprintln!("preserved fixtures at {}", self.dir.display());
        } else if let Err(error) = fs::remove_dir_all(&self.dir) {
            eprintln!("cleanup {}: {error}", self.dir.display());
        }
    }
}
