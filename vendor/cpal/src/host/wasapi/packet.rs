//! A WASAPI packet has to be returned by its acquiring worker even when
//! timestamp retrieval fails or a user callback unwinds. No COM cloning.

pub(super) struct Packet<F: FnMut(bool) -> Result<(), E>, E> {
    release: F,
    pending: bool,
}

impl<F: FnMut(bool) -> Result<(), E>, E> Packet<F, E> {
    pub(super) fn new(release: F) -> Self {
        Self {
            release,
            pending: true,
        }
    }

    pub(super) fn finish(mut self) -> Result<(), E> {
        // A failed ReleaseBuffer is not permission to release a second time.
        self.pending = false;
        (self.release)(true)
    }
}

impl<F: FnMut(bool) -> Result<(), E>, E> Drop for Packet<F, E> {
    fn drop(&mut self) {
        if self.pending {
            let _ = (self.release)(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn failed_release_is_never_retried() {
        let mut calls = Vec::new();
        let packet = Packet::new(|completed| {
            calls.push(completed);
            Err(42)
        });
        assert_eq!(packet.finish(), Err(42));
        assert_eq!(calls, [true]);
    }

    #[test]
    fn early_return_and_unwind_discard_incomplete_output() {
        for unwind in [false, true] {
            let calls = Cell::new(0);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _packet = Packet::new(|completed| {
                    calls.set(calls.get() + if completed { 100 } else { 1 });
                    Ok::<(), ()>(())
                });
                assert!(!unwind, "simulated callback failure");
            }));
            assert_eq!(result.is_err(), unwind);
            assert_eq!(calls.get(), 1);
        }
    }
}
