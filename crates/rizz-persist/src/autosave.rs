//! Autosave policy and recovery discovery (R-FILE-03).
//!
//! The app owns the timer and the recovery root (normally
//! `%LOCALAPPDATA%\RizzDAW\recovery`); this module provides the policy
//! object, the path layout `<root>/<project-uuid>/autosave-<utc>.rizz`, the
//! atomic autosave write with retention, and recovery discovery.
//!
//! `<utc>` is a filename-safe UTC timestamp `YYYYMMDDTHHMMSSmmmZ`
//! (e.g. `20261211T100000123Z`), so names sort chronologically.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rizz_core::{Document, ProjectId};

use crate::mapping::{Extensions, ParamCodec};
use crate::project::FileFormat;
use crate::save::{SaveError, SaveErrorKind, SaveOptions, SaveStep, save_atomic};

/// Autosave policy (R-FILE-03): interval 30–600 s (default 120 s), keep the
/// newest 5 autosaves per project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutosavePolicy {
    interval: Duration,
    retention: usize,
}

impl AutosavePolicy {
    /// Minimum interval (30 s).
    pub const MIN_INTERVAL: Duration = Duration::from_secs(30);
    /// Maximum interval (600 s).
    pub const MAX_INTERVAL: Duration = Duration::from_secs(600);
    /// Default interval (120 s).
    pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(120);
    /// Default retention (5 files).
    pub const DEFAULT_RETENTION: usize = 5;

    /// A policy with the interval clamped to `[30 s, 600 s]` and the default
    /// retention.
    #[must_use]
    pub fn with_interval(interval: Duration) -> Self {
        Self {
            interval: interval.clamp(Self::MIN_INTERVAL, Self::MAX_INTERVAL),
            retention: Self::DEFAULT_RETENTION,
        }
    }

    /// The interval.
    #[must_use]
    pub const fn interval(&self) -> Duration {
        self.interval
    }

    /// How many autosaves are kept per project.
    #[must_use]
    pub const fn retention(&self) -> usize {
        self.retention
    }

    /// Whether an autosave is due: the document is dirty and at least one
    /// interval has elapsed since the last autosave (or since it became
    /// dirty if there was none).
    #[must_use]
    pub fn is_due(&self, dirty: bool, since_last: Duration) -> bool {
        dirty && since_last >= self.interval
    }
}

impl Default for AutosavePolicy {
    fn default() -> Self {
        Self::with_interval(Self::DEFAULT_INTERVAL)
    }
}

/// `<root>/<project-uuid>`.
#[must_use]
pub fn recovery_dir(root: &Path, project: ProjectId) -> PathBuf {
    root.join(project.to_string())
}

/// Formats `t` as `YYYYMMDDTHHMMSSmmmZ` (UTC; times before 1970 clamp to the epoch).
#[must_use]
pub fn format_utc_compact(t: SystemTime) -> String {
    let d = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = d.as_secs();
    let ms = d.subsec_millis();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, day) = civil_from_days(days);
    format!(
        "{y:04}{m:02}{day:02}T{:02}{:02}{:02}{ms:03}Z",
        rem / 3600,
        (rem / 60) % 60,
        rem % 60
    )
}

/// Parses [`format_utc_compact`] output.
#[must_use]
pub fn parse_utc_compact(s: &str) -> Option<SystemTime> {
    let b = s.as_bytes();
    if b.len() != 19 || b[8] != b'T' || b[18] != b'Z' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<u64> {
        let part = s.get(r)?;
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let (y, mo, d) = (num(0..4)?, num(4..6)?, num(6..8)?);
    let (h, mi, se, ms) = (num(9..11)?, num(11..13)?, num(13..15)?, num(15..18)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 59 {
        return None;
    }
    let days = days_from_civil(y as i64, mo as u32, d as u32);
    let secs = u64::try_from(days).ok()? * 86_400 + h * 3600 + mi * 60 + se;
    Some(UNIX_EPOCH + Duration::from_secs(secs) + Duration::from_millis(ms))
}

// Proleptic Gregorian calendar conversions (public-domain algorithms by
// Howard Hinnant, "chrono-Compatible Low-Level Date Algorithms").
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = i64::from(if m > 2 { m - 3 } else { m + 9 });
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `autosave-<utc>.rizz` for time `t`.
#[must_use]
pub fn autosave_file_name(t: SystemTime) -> String {
    format!("autosave-{}.rizz", format_utc_compact(t))
}

/// One autosave file found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosaveEntry {
    /// Path.
    pub path: PathBuf,
    /// Time encoded in the file name.
    pub saved_at: SystemTime,
}

/// Lists a project's autosaves, oldest first. A missing folder yields an
/// empty list. Temp files and foreign files are ignored.
///
/// # Errors
/// I/O errors other than "not found".
pub fn list_autosaves(root: &Path, project: ProjectId) -> std::io::Result<Vec<AutosaveEntry>> {
    let dir = recovery_dir(root, project);
    let rd = match fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for entry in rd {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(ts) = name
            .strip_prefix("autosave-")
            .and_then(|r| r.strip_suffix(".rizz"))
            .and_then(parse_utc_compact)
        {
            out.push(AutosaveEntry {
                path: entry.path(),
                saved_at: ts,
            });
        }
    }
    out.sort_by(|a, b| a.saved_at.cmp(&b.saved_at).then(a.path.cmp(&b.path)));
    Ok(out)
}

/// Deletes all but the newest `keep` autosaves; returns how many were removed.
///
/// # Errors
/// I/O errors listing or deleting.
pub fn prune_autosaves(root: &Path, project: ProjectId, keep: usize) -> std::io::Result<usize> {
    let list = list_autosaves(root, project)?;
    let excess = list.len().saturating_sub(keep);
    for e in &list[..excess] {
        fs::remove_file(&e.path)?;
    }
    Ok(excess)
}

/// Writes an autosave atomically (same procedure as R-FILE-02) to
/// `<root>/<project-uuid>/autosave-<utc>.rizz`, then prunes to the policy's
/// retention. Call it on a worker with an immutable snapshot.
///
/// # Errors
/// [`SaveError`] from the atomic save (folder creation failures are
/// reported as step 3). Pruning failures are ignored (best effort).
pub fn write_autosave(
    root: &Path,
    doc: &Document,
    ext: &Extensions,
    codec: &dyn ParamCodec,
    policy: &AutosavePolicy,
    now: SystemTime,
) -> Result<PathBuf, SaveError> {
    let dir = recovery_dir(root, doc.meta().id);
    fs::create_dir_all(&dir).map_err(|e| SaveError {
        step: SaveStep::WriteTemp,
        kind: SaveErrorKind::Io(e.to_string()),
        cleanup_error: None,
    })?;
    let path = dir.join(autosave_file_name(now));
    let opts = SaveOptions {
        format: Some(FileFormat::Rizz),
        ..SaveOptions::default()
    };
    save_atomic(&path, doc, ext, codec, &opts)?;
    let _ = prune_autosaves(root, doc.meta().id, policy.retention());
    Ok(path)
}

/// An autosave that should be offered for recovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryCandidate {
    /// The project.
    pub project: ProjectId,
    /// The newest autosave.
    pub autosave: AutosaveEntry,
}

/// Recovery discovery for one project (R-FILE-03): the newest autosave if it
/// is newer than the saved project file's modification time, or if the
/// project was never saved (`project_file` is `None` or does not exist).
///
/// # Errors
/// I/O errors listing the folder or reading the project file metadata.
pub fn discover_recovery(
    root: &Path,
    project: ProjectId,
    project_file: Option<&Path>,
) -> std::io::Result<Option<RecoveryCandidate>> {
    let Some(newest) = list_autosaves(root, project)?.pop() else {
        return Ok(None);
    };
    let saved = match project_file {
        Some(p) => match fs::metadata(p) {
            Ok(m) => Some(m.modified()?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        },
        None => None,
    };
    let offer = saved.is_none_or(|s| newest.saved_at > s);
    Ok(offer.then_some(RecoveryCandidate {
        project,
        autosave: newest,
    }))
}

/// Lists every project folder under `root` that has autosaves, with its
/// newest autosave (for launch-time recovery of never-saved projects).
///
/// # Errors
/// I/O errors other than a missing root.
pub fn scan_recovery_root(root: &Path) -> std::io::Result<Vec<RecoveryCandidate>> {
    let rd = match fs::read_dir(root) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for entry in rd {
        let entry = entry?;
        let Ok(id) = entry.file_name().to_string_lossy().parse::<ProjectId>() else {
            continue;
        };
        if let Some(newest) = list_autosaves(root, id)?.pop() {
            out.push(RecoveryCandidate {
                project: id,
                autosave: newest,
            });
        }
    }
    out.sort_by(|a, b| b.autosave.saved_at.cmp(&a.autosave.saved_at));
    Ok(out)
}

/// Deletes a project's recovery folder (clean exit with no unsaved changes,
/// or "discard" in the recovery dialog).
///
/// # Errors
/// I/O errors other than "not found".
pub fn clear_recovery(root: &Path, project: ProjectId) -> std::io::Result<()> {
    match fs::remove_dir_all(recovery_dir(root, project)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_bounds() {
        assert_eq!(
            AutosavePolicy::default().interval(),
            Duration::from_secs(120)
        );
        assert_eq!(AutosavePolicy::default().retention(), 5);
        assert_eq!(
            AutosavePolicy::with_interval(Duration::from_secs(5)).interval(),
            Duration::from_secs(30)
        );
        assert_eq!(
            AutosavePolicy::with_interval(Duration::from_secs(3600)).interval(),
            Duration::from_secs(600)
        );
        assert_eq!(
            AutosavePolicy::with_interval(Duration::from_secs(45)).interval(),
            Duration::from_secs(45)
        );
        let p = AutosavePolicy::default();
        assert!(!p.is_due(false, Duration::from_secs(1000)));
        assert!(!p.is_due(true, Duration::from_secs(119)));
        assert!(p.is_due(true, Duration::from_secs(120)));
    }

    #[test]
    fn utc_format_round_trip() {
        // 2026-12-11T10:00:00.123Z = 1796983200 s since the epoch.
        let t = UNIX_EPOCH + Duration::from_millis(1_796_983_200_123);
        assert_eq!(format_utc_compact(t), "20261211T100000123Z");
        assert_eq!(parse_utc_compact("20261211T100000123Z"), Some(t));
        assert_eq!(format_utc_compact(UNIX_EPOCH), "19700101T000000000Z");
        // Leap day.
        let leap = parse_utc_compact("20240229T235959999Z").unwrap();
        assert_eq!(format_utc_compact(leap), "20240229T235959999Z");
        assert_eq!(parse_utc_compact("2026-12-11T10:00:00Z"), None);
        assert_eq!(parse_utc_compact("20261311T100000123Z"), None);
        assert_eq!(autosave_file_name(t), "autosave-20261211T100000123Z.rizz");
    }
}
