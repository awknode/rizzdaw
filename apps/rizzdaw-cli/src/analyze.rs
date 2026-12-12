//! Read-only measurements of the encoded samples (including float overs).

use std::ffi::OsString;
use std::path::Path;

use rizz_engine::analysis::{Analysis, analyze};

pub(crate) fn run(args: &[OsString]) -> u8 {
    let [path] = args else {
        crate::print_usage_error("usage: rizzdaw-cli analyze <file.wav>");
        return crate::EXIT_USAGE;
    };
    let path = Path::new(path);
    match read(path) {
        Ok(report) => {
            println!("{}", serde_json::json!(report));
            crate::EXIT_OK
        }
        Err(e) => {
            eprintln!("Cannot analyze {}: {e}", path.display());
            crate::EXIT_IO_ERROR
        }
    }
}

fn read(path: &Path) -> Result<Analysis, String> {
    let mut wav = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = wav.spec();
    match spec.sample_format {
        hound::SampleFormat::Float => {
            analyze(spec.sample_rate, spec.channels, None, wav.samples::<f32>())
        }
        hound::SampleFormat::Int => analyze(
            spec.sample_rate,
            spec.channels,
            Some(spec.bits_per_sample),
            wav.samples::<i32>(),
        ),
    }
}
