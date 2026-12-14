//! Internal refusal codes shared by saved review and resident audition.
#[derive(Clone, Copy, Debug)]
pub(super) struct Error(pub &'static str, pub &'static str);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

pub(super) type Result<T> = std::result::Result<T, Error>;
pub(super) type Cancel<'a> = dyn FnMut() -> bool + 'a;
pub(super) const CANCEL: Error = Error("cancelled", "Review cancelled or timed out");
pub(super) const INVALID: Error = Error("invalid_project", "Invalid or unsupported native project");

pub(super) fn limit(message: &'static str) -> Error {
    Error("limit", message)
}

pub(super) fn check(cancel: &mut Cancel<'_>) -> Result<()> {
    if cancel() { Err(CANCEL) } else { Ok(()) }
}
