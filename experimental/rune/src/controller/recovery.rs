//! Rune-only checkpoints. The active project and every earlier generation are inputs,
//! never save targets. Open an offer through the normal guarded project transition.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow};
use rizz_core::{Document, ProjectId};
use rizz_persist::AutosavePolicy;

use super::{Controller, project};

// Include the exact original filename: Save As and Save Copy preserve the UUID.
// Strip just our own strictly parsed suffix when checkpointing a recovered file.
fn generation(path: &Path, id: ProjectId) -> Option<(PathBuf, u128)> {
    if path.extension()? != "rizz" {
        return None;
    }
    let stem = Path::new(path.file_stem()?);
    let mut fields = stem.extension()?.to_str()?.split('_');
    if fields.next()? != "rune" || fields.next()?.parse::<ProjectId>().ok()? != id {
        return None;
    }
    let time = fields.next()?.parse().ok()?;
    fields.next()?.parse::<ProjectId>().ok()?;
    if fields.next().is_some() {
        return None;
    }
    Some((path.with_file_name(stem.file_stem()?), time))
}

fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn destination(source: &Path, id: ProjectId, time: u128) -> PathBuf {
    let mut base = generation(source, id).map_or_else(|| source.to_owned(), |(base, _)| base);
    base.as_mut_os_string()
        .push(format!(".rune_{id}_{time}_{}.rizz", ProjectId::new()));
    base
}

fn discover(source: &Path, original: &Document, before: u128) -> Result<Option<PathBuf>> {
    let id = original.meta().id;
    let (base, opened) = generation(source, id).unwrap_or_else(|| (source.to_owned(), 0));
    let modified = fs::metadata(source)?.modified()?;
    let mut found = Vec::new();
    for entry in fs::read_dir(source.parent().context("missing project directory")?)? {
        let entry = entry?;
        let path = entry.path();
        if let Some((owner, time)) = generation(&path, id)
            && owner == base
            && time > opened
            && time <= before
            && entry.file_type().is_ok_and(|kind| kind.is_file())
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|m| m >= modified)
        {
            found.push((time, path));
        }
    }
    found.sort_unstable();
    // Ignore torn, unsupported or misnamed containers, not all earlier generations.
    for (_, path) in found.into_iter().rev() {
        if let Ok(loaded) = project::read_preserving(&path)
            && loaded.document.meta().id == id
        {
            return Ok((loaded.document.as_ref() != original).then_some(path));
        }
    }
    Ok(None)
}

type Scan = JoinHandle<Result<Option<PathBuf>>>;
type Write = JoinHandle<Result<Arc<Document>>>;

#[derive(Default)]
pub struct Recovery {
    source: PathBuf,
    scan: Option<Scan>,
    candidate: Option<PathBuf>,
    write: Option<Write>,
    saved: Option<Arc<Document>>,
    since: Option<Instant>,
    last_time: u128,
}

impl Recovery {
    pub fn next_wake(&self) -> Option<std::time::Duration> {
        if self.write.is_some() || self.scan.is_some() {
            return Some(std::time::Duration::from_millis(150));
        }
        self.since
            .map(|t| AutosavePolicy::DEFAULT_INTERVAL.saturating_sub(t.elapsed()))
    }
    fn bind(&mut self, ctl: &Controller) -> Result<()> {
        if self.source != ctl.source() {
            // A detached writer still owns the old source and snapshot. Its result
            // must never mark a new Save As destination as checkpointed.
            let source = ctl.source().to_owned();
            let doc = ctl.project().clone();
            let cutoff = timestamp();
            *self = Self {
                source: source.clone(),
                last_time: generation(&source, doc.meta().id)
                    .map_or(cutoff, |(_, t)| t.max(cutoff)),
                ..Self::default()
            };
            self.scan = Some(
                Builder::new()
                    .name("rune-discover".into())
                    .spawn(move || discover(&source, &doc, cutoff))?,
            );
        }
        Ok(())
    }

    /// Poll from the UI timer, including during stopped transport. A returned
    /// notice means a new offer or a failure; the offer persists until dismissed.
    pub fn tick(&mut self, ctl: &Controller) -> Option<String> {
        match self.poll(ctl, Instant::now()) {
            Ok(true) => Some("Rune recovery snapshot available".into()),
            Ok(false) => None,
            Err(e) => Some(format!("Recovery: {e:#}")),
        }
    }

    fn poll(&mut self, ctl: &Controller, now: Instant) -> Result<bool> {
        self.bind(ctl)?;
        if let Some(worker) = self.write.take_if(|w| w.is_finished()) {
            self.saved = Some(
                worker
                    .join()
                    .map_err(|_| anyhow!("snapshot worker failed"))??,
            );
        }
        if ctl.plugin_changes_pending()
            || !ctl.undo_stack().is_dirty()
            || ctl.undo_stack().in_gesture()
            || self
                .saved
                .as_ref()
                .is_some_and(|d| Arc::ptr_eq(d, ctl.project()))
        {
            self.since = None;
        } else if now.duration_since(*self.since.get_or_insert(now))
            >= AutosavePolicy::DEFAULT_INTERVAL
            && self.write.is_none()
        {
            self.since = Some(now);
            self.snapshot(ctl)?;
        }
        if let Some(worker) = self.scan.take_if(|w| w.is_finished()) {
            self.candidate = worker
                .join()
                .map_err(|_| anyhow!("discovery worker failed"))??;
            return Ok(self.candidate.is_some());
        }
        Ok(false)
    }

    pub fn candidate(&self) -> Option<&Path> {
        self.candidate.as_deref()
    }

    /// Hide this session's offer only. Never unlink a path from discovery.
    pub fn dismiss(&mut self) {
        self.scan = None;
        self.candidate = None;
    }

    /// Request an immediate checkpoint. False means clean, unchanged or busy.
    /// Completion/error is polled by `tick`; even a successful write is not Save As.
    pub fn snapshot(&mut self, ctl: &Controller) -> Result<bool> {
        self.bind(ctl)?;
        if !ctl.undo_stack().is_dirty()
            || self.write.is_some()
            || self
                .saved
                .as_ref()
                .is_some_and(|doc| Arc::ptr_eq(doc, ctl.project()))
        {
            return Ok(false);
        }
        let source = self.source.clone();
        let doc = ctl.project().clone();
        let extensions = ctl.extensions().clone();
        self.last_time = timestamp().max(
            self.last_time
                .checked_add(1)
                .context("snapshot time overflow")?,
        );
        let target = destination(&source, doc.meta().id, self.last_time);
        self.write = Some(
            Builder::new()
                .name("rune-checkpoint".into())
                .spawn(move || {
                    project::publish(&source, &target, &doc, &extensions)?;
                    Ok(doc)
                })?,
        );
        self.since = Some(Instant::now());
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Result<Self> {
            let dir = std::env::temp_dir().join(format!("rune-recovery-{}", ProjectId::new()));
            fs::create_dir(&dir)?;
            Ok(Self(dir))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn settle(state: &mut Recovery, ctl: &Controller) -> Result<()> {
        let start = Instant::now();
        loop {
            state.poll(ctl, Instant::now())?;
            if state.scan.is_none() && state.write.is_none() {
                return Ok(());
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn dirty_interval_coalesces_and_save_as_scopes_offers() -> Result<()> {
        let folder = Folder::new()?;
        let source = Controller::create(&folder.0.join("take.a.rizz"))?;
        let mut ctl = Controller::open(&source, true)?;
        let track = ctl.project().tracks()[0].id();
        let mut state = Recovery::default();
        assert!(!state.snapshot(&ctl)?);
        settle(&mut state, &ctl)?;
        ctl.set_pan(track, 0.25)?;
        let start = Instant::now();
        state.poll(&ctl, start)?;
        state.poll(&ctl, start + Duration::from_secs(119))?;
        assert!(state.write.is_none());
        state.poll(&ctl, start + Duration::from_secs(120))?;
        assert!(state.write.is_some());
        assert!(!state.snapshot(&ctl)?);
        settle(&mut state, &ctl)?;
        assert!(ctl.undo_stack().is_dirty());
        assert!(!state.snapshot(&ctl)?);
        assert!(ctl.undo()?);
        assert!(!state.snapshot(&ctl)?);
        assert_eq!(fs::read_dir(&folder.0)?.count(), 2);
        let mut reopened = Recovery::default();
        settle(&mut reopened, &ctl)?;
        let offer = reopened.candidate().unwrap().to_owned();
        ctl.save_as(&folder.0.join("take.b.rizz"))?;
        settle(&mut reopened, &ctl)?;
        assert!(reopened.candidate().is_none());
        assert!(offer.exists());
        Ok(())
    }

    #[test]
    fn repeated_recovery_preserves_input_snapshots_and_external_media() -> Result<()> {
        let folder = Folder::new()?;
        let source = Controller::create(&folder.0.join("mix.rizz"))?;
        let original = fs::read(&source)?;
        let mut ctl = Controller::open(&source, true)?;
        let id = ctl.project().meta().id;
        let track = ctl.project().tracks()[0].id();
        let wav = folder.0.join("break.wav");
        fs::write(
            &wav,
            include_bytes!("../../../../examples/afterglow/break.wav"),
        )?;
        ctl.import_audio(&wav, track, 0)?;
        let mut state = Recovery::default();
        assert!(state.snapshot(&ctl)?);
        ctl.set_pan(track, 0.75)?;
        settle(&mut state, &ctl)?;
        let base = project::load(&source)?.document;
        let first = discover(&source, &base, u128::MAX)?.unwrap();
        let bytes = fs::read(&first)?;
        let mut recovered = Controller::open(&first, true)?;
        assert_ne!(recovered.project().tracks()[0].pan(), 0.75);
        let media = recovered.project().tracks()[0].clips()[0].media();
        assert_eq!(recovered.native_audio(media).unwrap().frames(), 192_000);
        settle(&mut state, &recovered)?;
        assert!(state.candidate().is_none());
        recovered.set_pan(track, -0.5)?;
        assert!(state.snapshot(&recovered)?);
        settle(&mut state, &recovered)?;
        let second = discover(&source, &base, u128::MAX)?.unwrap();
        assert_ne!(first, second);
        assert_eq!(project::load(&second)?.document.tracks()[0].pan(), -0.5);
        assert!(recovered.save_copy_to(&first).is_err());
        assert!(ctl.save_copy_to(&second).is_err());
        fs::write(destination(&source, id, state.last_time + 1), b"broken")?;
        Controller::create(&destination(&source, id, state.last_time + 2))?;
        assert_eq!(discover(&source, &base, u128::MAX)?, Some(second.clone()));
        state.dismiss();
        assert!(second.exists());
        assert_eq!(fs::read(first)?, bytes);
        assert_eq!(fs::read(source)?, original);
        Ok(())
    }
}
