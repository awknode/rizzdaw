//! A1 offline command contract. Dispatch and engine adapters follow separately.

use std::path::PathBuf;

#[derive(Debug, PartialEq)]
pub enum Source {
    Project { track: Option<String> },
    Wav { bpm: Option<f64> },
}

#[derive(Debug, PartialEq)]
pub struct Request {
    pub path: PathBuf,
    pub source: Source,
    /// One-based, inclusive; translate each boundary from absolute ticks.
    pub bars: Option<std::ops::RangeInclusive<u32>>,
}

/// Arguments after `listen`. No file access or plugin discovery.
pub fn parse(args: &[String]) -> Result<Request, String> {
    let (file, options) = args
        .split_first()
        .ok_or("listen: expected .rizz or .wav path")?;
    let path = PathBuf::from(file);
    let mut bars = None;
    let mut track = None;
    let mut bpm = None;
    let mut it = options.iter();
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .filter(|v| !v.trim().is_empty() && !v.starts_with("--"))
            .ok_or_else(|| format!("{flag}: missing value"))?;
        match flag.as_str() {
            "--range" if bars.is_none() => {
                let error = "--range: expected inclusive BAR:BAR, starting at 1";
                let (a, b) = value.split_once(':').ok_or(error)?;
                let first = a.parse::<u32>().map_err(|_| error)?;
                let last = b.parse::<u32>().map_err(|_| error)?;
                if first == 0 || last < first {
                    return Err(error.into());
                }
                bars = Some(first..=last);
            }
            "--track" if track.is_none() => track = Some(value.clone()),
            "--bpm" if bpm.is_none() => {
                let error = "--bpm: expected 20..=999";
                let n = value.parse::<f64>().map_err(|_| error)?;
                if !(20.0..=999.0).contains(&n) {
                    return Err(error.into());
                }
                bpm = Some(n);
            }
            _ => return Err(format!("{flag}: unknown or duplicate option")),
        }
    }
    let source = match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("wav") => {
            if track.is_some() {
                return Err("--track: requires a project".into());
            }
            if bars.is_some() && bpm.is_none() {
                return Err("--range: WAV requires --bpm".into());
            }
            Source::Wav { bpm }
        }
        Some(ext) if ext.eq_ignore_ascii_case("rizz") => {
            if bpm.is_some() {
                return Err("--bpm: project supplies tempo".into());
            }
            Source::Project { track }
        }
        _ => return Err("listen: expected .rizz or .wav path".into()),
    };
    Ok(Request { path, source, bars })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(words: &[&str]) -> Result<Request, String> {
        parse(&words.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn project_preserves_track_and_absolute_bars() {
        let request = request(&["song.rizz", "--track", "Main Bass", "--range", "25:40"]).unwrap();
        assert_eq!(request.bars, Some(25..=40));
        assert_eq!(
            request.source,
            Source::Project {
                track: Some("Main Bass".into())
            }
        );
    }

    #[test]
    fn grid_is_optional_for_whole_wav_only() {
        assert_eq!(
            request(&["a.WAV"]).unwrap().source,
            Source::Wav { bpm: None }
        );
        let one = request(&["a.wav", "--range", "3:3", "--bpm", "140.5"]).unwrap();
        assert_eq!(one.bars, Some(3..=3));
        assert_eq!(one.source, Source::Wav { bpm: Some(140.5) });
    }

    #[test]
    fn rejects_ambiguous_or_invalid_requests() {
        for args in [
            &[][..],
            &["mix.mp3"],
            &["a.wav", "--range", "1:2"],
            &["a.wav", "--track", "A"],
            &["a.rizz", "--bpm", "120"],
            &["a.rizz", "--range", "0:1"],
            &["a.rizz", "--range", "2:1"],
            &["a.rizz", "--range", "1:2:3"],
            &["a.rizz", "--range", "1:4294967296"],
            &["a.rizz", "--track", " "],
            &["a.rizz", "--track", "--range"],
            &["a.rizz", "--track"],
            &["a.rizz", "--track", "A", "--track", "B"],
            &["a.wav", "--rate", "48000"],
            &["a.wav", "--bpm", "NaN"],
            &["a.wav", "--bpm", "inf"],
            &["a.wav", "--bpm", "19.99"],
            &["a.wav", "--bpm", "1000"],
        ] {
            assert!(request(args).is_err(), "accepted {args:?}");
        }
    }
}
