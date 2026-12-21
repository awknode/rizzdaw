//! Private bridge adapter. The bridge owns the isolated, immutable directory,
//! process deadline and final identity check against the original workshop.
use super::{PROJECT_BYTES, linear_document, listen, media};
use rizz_core::{DeviceKind, Document};
use rizzdaw_cli::listen::{Request, Source};
use serde_json::Value;
use std::{
    ffi::OsString,
    io::{self, Write},
    path::{Component, Path},
};

const MEDIA_BYTES: u64 = 96 << 20;
const OUTPUT_BYTES: usize = 400 << 10;

struct Job {
    request: Request,
    revision: blake3::Hash,
    pack: Option<Value>,
}

fn parse(args: &[OsString]) -> Option<Job> {
    let (file, flags) = args.split_first()?;
    let mut words = vec![file.to_str()?.to_owned()];
    let mut revision = None;
    let mut pack = None;
    for pair in flags.chunks(2) {
        let [flag, value] = pair else { return None };
        let value = value.to_str()?;
        match flag.to_str()? {
            "--revision" if revision.is_none() => {
                let hash = blake3::Hash::from_hex(value).ok()?;
                if hash.to_hex().as_str() != value {
                    return None;
                }
                revision = Some(hash);
            }
            "--style" if pack.is_none() => pack = Some(crate::style::bundled_pack(value).ok()?),
            "--range" if value.bytes().all(|c| c.is_ascii_digit() || c == b':') => {
                words.extend(["--range".to_owned(), value.to_owned()]);
            }
            "--track" if !value.chars().any(char::is_control) => {
                words.extend(["--track".to_owned(), value.to_owned()]);
            }
            _ => return None,
        }
    }
    let request = rizzdaw_cli::listen::parse(&words).ok()?;
    let Source::Project { track } = &request.source else {
        return None;
    };
    if pack.is_some() && track.is_some() {
        return None;
    }
    Some(Job {
        request,
        revision: revision?,
        pack,
    })
}

// Check parents from the root down, before opening a child. The bridge
// supplies private copies, never links to mutable workshop assets.
fn regular(path: &Path) -> Option<()> {
    if path.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let ancestors: Vec<_> = path
        .ancestors()
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    for part in ancestors.into_iter().rev() {
        let meta = part.symlink_metadata().ok()?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            // FILE_ATTRIBUTE_REPARSE_POINT includes junctions.
            if meta.file_attributes() & 0x400 != 0 {
                return None;
            }
        }
        if part == path {
            if !meta.is_file() {
                return None;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.nlink() != 1 {
                    return None;
                }
            }
        } else if !meta.is_dir() {
            return None;
        }
    }
    Some(())
}

fn wav_name(name: &str) -> bool {
    // Check the raw wire spelling too: Path components normalize away `./`.
    let mut parts = name.split('/');
    let Some(first) = parts.next() else {
        return false;
    };
    let file = parts.next().unwrap_or(first);
    parts.next().is_none()
        && [first, file].iter().all(|part| {
            !part.is_empty()
                && !part.ends_with(['.', ' '])
                && !part.contains([':', '\\'])
                && !part.chars().any(char::is_control)
        })
        && Path::new(file)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
}

fn verify_media(project: &Path, doc: &Document) -> Option<()> {
    let mut remaining = MEDIA_BYTES;
    // Deliberately use the entire saved media table, not export_media_ids.
    for entry in doc.media().values() {
        let name = entry.path_relative()?;
        if !wav_name(name) {
            return None;
        }
        let path = project.parent()?.join(name);
        regular(&path)?;
        let bytes = media::read(&path, remaining, &mut || false).ok()?;
        remaining = remaining.checked_sub(bytes.len() as u64)?;
        if blake3::hash(&bytes).to_hex().as_str() != entry.content_hash().as_str() {
            return None;
        }
        let spec = media::header(&bytes, entry).ok()?;
        if spec.sample_format == hound::SampleFormat::Float
            && !hound::WavReader::new(bytes.as_slice())
                .ok()?
                .samples::<f32>()
                .all(|s| s.is_ok_and(f32::is_finite))
        {
            return None;
        }
    }
    Some(())
}

impl Job {
    fn project(&self) -> Option<Vec<u8>> {
        let path = &self.request.path;
        regular(path)?;
        let bytes = media::read(path, PROJECT_BYTES, &mut || false).ok()?;
        (blake3::hash(&bytes) == self.revision).then_some(bytes)
    }

    fn report(&self) -> Option<Value> {
        if let Some(pack) = &self.pack {
            let report = crate::critique::execute(&self.request, pack).ok()?;
            // Song generation can cycle the pack, but critique schedules only
            // one pass from bar 1. Check the measured range even without --range.
            let end = pack["sections"]
                .as_array()?
                .iter()
                .try_fold(0_u64, |sum, s| sum.checked_add(s["bars"].as_u64()?))?;
            let first = report["range"]["first_bar"].as_u64()?;
            let last = report["range"]["last_bar"].as_u64()?;
            if first == 0 || first > last || last > end {
                return None;
            }
            // Local critique embeds unresolved roles and tap errors in the
            // section findings. Never relay those details or partial metrics.
            // A measured tap can still have null loudness or undefined dips.
            let mut sections = report["findings"]
                .as_array()?
                .iter()
                .filter(|item| {
                    item["id"]
                        .as_str()
                        .is_some_and(|id| id.starts_with("section_activity."))
                })
                .peekable();
            sections.peek()?;
            if sections.any(|item| item["severity"] == "missing") {
                return None;
            }
            Some(report)
        } else {
            let bytes = listen::measure(&self.request).ok()?;
            let mut report: Value = serde_json::from_slice(&bytes).ok()?;
            report.as_object_mut()?.remove("frames")?;
            Some(report)
        }
    }

    fn execute(self) -> Option<Vec<u8>> {
        let doc = linear_document(&self.project()?).ok()?;
        if doc.media().len() > 256
            || doc
                .tracks()
                .iter()
                .flat_map(|t| t.devices())
                .chain(doc.master().devices())
                .any(|d| !matches!(d.kind(), DeviceKind::Builtin(_)))
        {
            return None;
        }
        verify_media(&self.request.path, &doc)?;
        let report = self.report()?;
        let output = Envelope {
            ok: true,
            version: 1,
            revision: self.revision.to_string(),
            report,
        }
        .encode()?;
        verify_media(&self.request.path, &doc)?;
        self.project()?;
        Some(output)
    }
}

#[derive(serde::Serialize)]
struct Envelope {
    ok: bool,
    version: u8,
    revision: String,
    report: Value,
}

impl Envelope {
    fn encode(&self) -> Option<Vec<u8>> {
        // Serialize privately into a fixed slice. An overrun, including the
        // final line delimiter, must never publish even a prefix on stdout.
        let mut output = vec![0; OUTPUT_BYTES];
        let mut free = output.as_mut_slice();
        serde_json::to_writer(&mut free, self).ok()?;
        free.write_all(b"\n").ok()?;
        let used = OUTPUT_BYTES - free.len();
        output.truncate(used);
        Some(output)
    }
}

pub(crate) fn run(args: &[OsString]) -> u8 {
    let Some(job) = parse(args) else {
        return crate::EXIT_USAGE;
    };
    let Some(output) = job.execute() else {
        return crate::EXIT_INVALID_PROJECT;
    };
    if io::stdout().lock().write_all(&output).is_ok() {
        crate::EXIT_OK
    } else {
        crate::EXIT_IO_ERROR
    }
}

#[test]
fn workshop_line_budget_includes_envelope_and_delimiter() {
    let encode = |n| {
        Envelope {
            ok: true,
            version: 1,
            revision: "a".repeat(64),
            report: serde_json::json!({"track": "x".repeat(n)}),
        }
        .encode()
    };
    let capacity = 400 * 1024 - encode(0).unwrap().len();
    let exact = encode(capacity).unwrap();
    assert_eq!(exact.len(), 409600);
    assert_eq!(exact.last(), Some(&b'\n'));
    assert!(encode(capacity + 1).is_none());
}
