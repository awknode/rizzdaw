//! Per-desktop admission. Media survives project resets; a dropped UI job
//! cancels publication, but cannot release its slot while DSP is still running.
use super::Estimate;
use std::sync::{Arc, Weak};
use std::thread::{Builder, JoinHandle};

#[derive(Default)]
pub(crate) struct Workers {
    pub(crate) print: Slot<()>,
    pub(crate) listen: Slot<Result<Option<Estimate>, String>>,
}

pub(crate) struct Slot<T> {
    lifetime: Option<Arc<()>>,
    worker: Option<JoinHandle<T>>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            lifetime: Some(Arc::new(())),
            worker: None,
        }
    }
}

impl<T: Send + 'static> Slot<T> {
    pub(crate) fn busy(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }

    pub(crate) fn start(
        &mut self,
        name: &str,
        run: impl FnOnce(Weak<()>) -> T + Send + 'static,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("Previous stretch worker still busy. Retry when it finishes.".into());
        }
        if self.worker.is_some() {
            self.finish()?;
        }
        let lifetime = Arc::downgrade(self.lifetime.as_ref().ok_or("Stretch closed")?);
        self.worker = Some(
            Builder::new()
                .name(name.into())
                .spawn(move || run(lifetime))
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }

    pub(crate) fn finish(&mut self) -> Result<T, String> {
        self.worker
            .take()
            .ok_or("Missing stretch worker")?
            .join()
            .map_err(|_| "Stretch worker stopped".into())
    }
}

impl<T> Drop for Slot<T> {
    fn drop(&mut self) {
        // Final teardown only. Project reset never waits on an OS read.
        self.lifetime = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
