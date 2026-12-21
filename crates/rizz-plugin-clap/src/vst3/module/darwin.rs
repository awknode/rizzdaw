//! Small CoreFoundation boundary for a borrowed macOS VST3 entry argument.
//! Never call from the audio thread. No CFBundle executable load: libloading
//! owns exactly one image reference independently of this resource handle.
use std::ffi::c_void;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{NonNull, null};

type Ref = *mut c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        bytes: *const u8,
        len: isize,
        directory: u8,
    ) -> Ref;
    fn CFBundleCreate(allocator: *const c_void, url: Ref) -> Ref;
    fn CFBundleCopyExecutableURL(bundle: Ref) -> Ref;
    fn CFURLGetFileSystemRepresentation(url: Ref, resolve: u8, bytes: *mut u8, len: isize) -> u8;
    fn CFRelease(object: Ref);
    fn pthread_main_np() -> i32;
}

pub(super) fn on_main_thread() -> bool {
    // SAFETY: Darwin query with no arguments, valid from any thread.
    unsafe { pthread_main_np() != 0 }
}

struct Owned(NonNull<c_void>);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: non-null Create/Copy result, never cloned or transferred.
        unsafe { CFRelease(self.0.as_ptr()) };
    }
}

pub(super) struct Bundle(Owned);

impl Bundle {
    pub(super) fn checked(root: &Path, executable: &Path) -> Option<Self> {
        let bytes = root.as_os_str().as_bytes();
        let expected = executable.as_os_str().as_bytes();
        let mut actual = vec![0; expected.len().checked_add(1)?];
        // SAFETY: canonical paths with explicit byte lengths; CFIndex is
        // signed pointer-sized, Boolean is UInt8. All references stay alive
        // through their final use; every early return releases owned objects.
        unsafe {
            let url = Owned(NonNull::new(CFURLCreateFromFileSystemRepresentation(
                null(),
                bytes.as_ptr(),
                bytes.len().try_into().ok()?,
                1,
            ))?);
            let bundle = Self(Owned(NonNull::new(CFBundleCreate(null(), url.0.as_ptr()))?));
            let binary = Owned(NonNull::new(CFBundleCopyExecutableURL(bundle.as_ptr()))?);
            let ok = CFURLGetFileSystemRepresentation(
                binary.0.as_ptr(),
                1,
                actual.as_mut_ptr(),
                actual.len().try_into().ok()?,
            );
            (ok != 0 && actual.strip_suffix(&[0]) == Some(expected)).then_some(bundle)
        }
    }

    pub(super) fn as_ptr(&self) -> Ref {
        (self.0).0.as_ptr()
    }
}
