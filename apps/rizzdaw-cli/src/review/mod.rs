//! Local saved-revision policy. No export worker, plugin host, cache or temporary files.
mod media;
mod render;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;
use std::time::{Duration, Instant};

use rizz_core::{Ticks, TrackId};
use rizz_engine::analysis::review::{self, MAX_TRACKS};
use rizz_persist::container;
use serde_json::{Value, json};

use crate::project::BuiltinParamCodec;
use crate::{EXIT_INVALID_PROJECT, EXIT_IO_ERROR, EXIT_MISSING_MEDIA, EXIT_OK, EXIT_USAGE};

#[derive(Clone, Copy, Debug)]
struct Error(&'static str, &'static str);
type Result<T> = std::result::Result<T, Error>;
const USAGE: Error = Error(
    "usage",
    "Expected review <project> --revision HASH --start TICKS --end TICKS [--track ID ...] [--cancel-file PATH]",
);
const CANCEL: Error = Error("cancelled", "Review cancelled or timed out");
const INVALID: Error = Error("invalid_project", "Invalid or unsupported native project");
const STALE: Error = Error("stale_revision", "Project changed; inspect again");
const PROJECT_BYTES: u64 = 2 << 20;

fn limit(message: &'static str) -> Error {
    Error("limit", message)
}

type Cancel<'a> = dyn FnMut() -> bool + 'a;

fn check(cancel: &mut Cancel<'_>) -> Result<()> {
    if cancel() { Err(CANCEL) } else { Ok(()) }
}

struct Request<'a> {
    project: &'a Path,
    revision: blake3::Hash,
    ticks: Range<Ticks>,
    tracks: Vec<TrackId>,
    sentinel: Option<&'a Path>,
}

impl<'a> Request<'a> {
    fn parse(args: &'a [OsString]) -> Result<Self> {
        let (project, rest) = args.split_first().ok_or(USAGE)?;
        let (mut revision, mut start, mut end, mut sentinel) = (None, None, None, None);
        let mut tracks = Vec::new();
        for pair in rest.chunks(2) {
            let [key, value] = pair else {
                return Err(USAGE);
            };
            let text = || value.to_str().ok_or(USAGE);
            let tick = || text()?.parse::<i64>().map(Ticks).map_err(|_| USAGE);
            match key.to_str() {
                Some("--revision") if revision.is_none() => {
                    revision = Some(blake3::Hash::from_hex(text()?).map_err(|_| USAGE)?)
                }
                Some("--start") if start.is_none() => start = Some(tick()?),
                Some("--end") if end.is_none() => end = Some(tick()?),
                Some("--cancel-file") if sentinel.is_none() && !value.is_empty() => {
                    sentinel = Some(Path::new(value))
                }
                Some("--track") => {
                    let id = text()?.parse().map_err(|_| USAGE)?;
                    if tracks.len() == MAX_TRACKS || tracks.contains(&id) {
                        return Err(limit("Choose at most eight distinct tracks"));
                    }
                    tracks.push(id);
                }
                _ => return Err(USAGE),
            }
        }
        let ticks = start.ok_or(USAGE)?..end.ok_or(USAGE)?;
        if ticks.start < Ticks::ZERO || ticks.is_empty() {
            return Err(USAGE);
        }
        Ok(Self {
            project: project.as_ref(),
            revision: revision.ok_or(USAGE)?,
            ticks,
            tracks,
            sentinel,
        })
    }

    fn bytes(&self, cancel: &mut Cancel<'_>) -> Result<Vec<u8>> {
        let bytes = media::read(self.project, PROJECT_BYTES, cancel)?;
        if blake3::hash(&bytes) != self.revision {
            return Err(STALE);
        }
        Ok(bytes)
    }

    fn execute(&self, cancel: &mut Cancel<'_>) -> Result<Value> {
        let bytes = self.bytes(cancel)?;
        if container::has_magic(&bytes)
            && container::read_header(&bytes)
                .map_err(|_| INVALID)?
                .uncompressed_len
                > PROJECT_BYTES
        {
            return Err(limit("Expanded project exceeds 2 MiB"));
        }
        let loaded = rizz_persist::decode_any(&bytes, &BuiltinParamCodec).map_err(|_| INVALID)?;
        let doc = (*loaded.document)
            .clone()
            .with_loop(None, false)
            .map_err(|_| INVALID)?;
        let selection = render::Selection::new(&doc, &self.ticks, &self.tracks)?;
        if loaded.read_only || !loaded.warnings.is_empty() {
            return Err(Error(
                "unsupported_project",
                "Resolve project version or load warnings before review",
            ));
        }
        let snapshot =
            media::Snapshot::capture(self.project, self.revision, &doc, &selection, cancel)?;
        let audio = selection.render(&doc, &snapshot.provider, cancel)?;
        let signals = audio.signals();
        let report = review::review(
            &snapshot.id,
            &doc,
            &audio.plan,
            self.ticks.clone(),
            &signals,
            &self.tracks,
            &mut *cancel,
        )
        .map_err(|e| {
            if e == "Review cancelled" {
                CANCEL
            } else {
                Error("analysis", "Range analysis unavailable")
            }
        })?;
        let reply = json!({
            "version":1, "ok":true, "revision":self.revision.to_string(), "block_frames":render::BLOCK,
            "report":report, "output_latency_frames":audio.latency,
            "dry_policy":"clips_with_gain_and_fades_center_pan_unity_no_mute_solo_inserts_automation_or_routing_delayed_to_output",
            "unavailable":["in_context_track_taps", "reconstruct_master_from_dry"]
        });
        snapshot.verify(cancel)?;
        self.bytes(cancel)?;
        check(cancel)?;
        Ok(reply)
    }
}

pub(super) fn run(args: &[OsString]) -> u8 {
    let start = Instant::now();
    match Request::parse(args).and_then(|request| {
        request.execute(&mut || {
            start.elapsed() >= Duration::from_secs(120)
                || request
                    .sentinel
                    .is_some_and(|p| p.try_exists().unwrap_or(true))
        })
    }) {
        Ok(reply) => {
            if writeln!(io::stdout().lock(), "{reply}").is_ok() {
                EXIT_OK
            } else {
                EXIT_IO_ERROR
            }
        }
        Err(Error(code, message)) => {
            let error = json!({"version":1,"ok":false,"error":{"code":code,"message":message}});
            let _ = writeln!(io::stderr().lock(), "{error}");
            match code {
                "usage" => EXIT_USAGE,
                "missing_media" => EXIT_MISSING_MEDIA,
                "io" | "cancelled" | "analysis" | "render_fault" => EXIT_IO_ERROR,
                _ => EXIT_INVALID_PROJECT,
            }
        }
    }
}
