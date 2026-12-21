//! Native loader and class enumeration. Only the UI (or scanner child) owns modules.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_char;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::ptr;
use std::rc::{Rc, Weak};

use libloading::Library;
use rizz_core::plugin_api::PluginError;
use vst3::Steinberg::*;
use vst3::{ComPtr, ComWrapper, Interface};

use super::host::Host;

type Exit = unsafe extern "system" fn() -> bool;
type Factory = unsafe extern "system" fn() -> *mut IPluginFactory;

struct Binary {
    library: Library,
    exit: Option<Exit>,
    // Keep the entry argument alive through bundleExit and image teardown.
    #[cfg(target_os = "macos")]
    _bundle: core_foundation::bundle::CFBundle,
}

impl Binary {
    #[cfg(target_os = "linux")]
    fn open(path: &Path) -> Result<Self, PluginError> {
        use libloading::os::unix::{Library as UnixLibrary, RTLD_LOCAL, RTLD_NOW};
        type Entry = unsafe extern "system" fn(*mut std::ffi::c_void) -> bool;
        // SAFETY: as for CLAP, loading runs trusted native code. The SDK's
        // ModuleEntry takes the dlopen handle; immediately restore ownership.
        unsafe {
            let handle = UnixLibrary::open(Some(path), RTLD_LOCAL | RTLD_NOW)
                .map_err(loader_error)?
                .into_raw();
            let library = Library::from(UnixLibrary::from_raw(handle));
            let enter = library
                .get::<Entry>(b"ModuleEntry\0")
                .map_err(loader_error)?;
            let exit = *library.get::<Exit>(b"ModuleExit\0").map_err(loader_error)?;
            if !enter(handle) {
                return Err(PluginError::LoadFailed("VST3 ModuleEntry failed".into()));
            }
            Ok(Self {
                library,
                exit: Some(exit),
            })
        }
    }

    #[cfg(windows)]
    fn open(path: &Path) -> Result<Self, PluginError> {
        use libloading::os::windows::{
            LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library as Dll,
        };
        // SAFETY: SDK entry points; search for bundled dependencies next to
        // this absolute path without changing the process DLL search path.
        unsafe {
            let library = Library::from(
                Dll::load_with_flags(
                    path,
                    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
                )
                .map_err(loader_error)?,
            );
            if let Ok(enter) = library.get::<unsafe extern "system" fn() -> bool>(b"InitDll\0")
                && !enter()
            {
                return Err(PluginError::LoadFailed("VST3 InitDll failed".into()));
            }
            let exit = library.get::<Exit>(b"ExitDll\0").ok().map(|symbol| *symbol);
            Ok(Self { library, exit })
        }
    }

    #[cfg(target_os = "macos")]
    fn open(path: &Path) -> Result<Self, PluginError> {
        use core_foundation::{base::TCFType, bundle::CFBundle, url::CFURL};
        use libloading::os::unix::{Library as UnixLibrary, RTLD_LOCAL, RTLD_NOW};
        type Entry = unsafe extern "C" fn(*mut std::ffi::c_void) -> bool;

        // SAFETY: query only; scanner and app must run initialization on the
        // process main thread. Never dispatch to AppKit from a render worker.
        if unsafe { libc::pthread_main_np() } == 0 {
            return Err(PluginError::Unsupported(
                "macOS VST3 initialization requires the main thread".into(),
            ));
        }
        // `path` has already been canonicalized. Do not let a symlink or a
        // plist redirect the scanner from the exact executable it indexed.
        let invalid = || PluginError::LoadFailed("invalid macOS VST3 bundle layout".into());
        if !rizz_plugin::is_vst3_binary(path) {
            return Err(invalid());
        }
        let root = path.ancestors().nth(3).ok_or_else(invalid)?;
        if !root.join("Contents/Info.plist").is_file() {
            return Err(invalid());
        }
        let bundle = CFURL::from_path(root, true)
            .and_then(CFBundle::new)
            .ok_or_else(invalid)?;
        let executable = bundle.executable_url().and_then(|url| url.to_path());
        if executable.as_deref() != Some(path) {
            return Err(invalid());
        }
        // SAFETY: trusted native code only, as on Linux. Resolve both hooks
        // before entering. This single dlopen owns the image; CFBundle is
        // resource metadata, not a second executable load. Binary::drop
        // always pairs a successful entry, even on later factory failure.
        unsafe {
            let library = Library::from(
                UnixLibrary::open(Some(path), RTLD_LOCAL | RTLD_NOW).map_err(loader_error)?,
            );
            let enter = *library
                .get::<Entry>(b"bundleEntry\0")
                .map_err(loader_error)?;
            let exit = *library.get::<Exit>(b"bundleExit\0").map_err(loader_error)?;
            if !enter(bundle.as_concrete_TypeRef().cast()) {
                return Err(PluginError::LoadFailed("VST3 bundleEntry failed".into()));
            }
            Ok(Self {
                library,
                exit: Some(exit),
                _bundle: bundle,
            })
        }
    }

    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    fn open(_: &Path) -> Result<Self, PluginError> {
        Err(PluginError::Unsupported(
            "VST3 requires Windows, Linux or macOS".into(),
        ))
    }
}

fn loader_error(error: libloading::Error) -> PluginError {
    PluginError::LoadFailed(error.to_string())
}

impl Drop for Binary {
    fn drop(&mut self) {
        if let Some(exit) = self.exit {
            // SAFETY: the factory and its objects have been released; the
            // library containing this function is still loaded until return.
            unsafe { exit() };
        }
    }
}

thread_local! {
    static MODULES: RefCell<HashMap<PathBuf, Weak<Module>>> = RefCell::default();
}

pub(super) struct Module {
    // Drop order: release the factory, exit and unload, then drop context.
    factory: ComPtr<IPluginFactory>,
    _binary: Binary,
    pub host: ComPtr<FUnknown>,
}

impl Module {
    pub fn load(path: &Path) -> Result<Rc<Self>, PluginError> {
        let key = path
            .canonicalize()
            .map_err(|e| PluginError::LoadFailed(format!("{}: {e}", path.display())))?;
        if let Some(module) = MODULES.with_borrow(|m| m.get(&key).and_then(Weak::upgrade)) {
            return Ok(module);
        }
        let binary = Binary::open(&key)?;
        // SAFETY: SDK GetPluginFactory returns one owned reference. The
        // local binary guard survives all failure paths including null.
        let factory = unsafe {
            let get = binary
                .library
                .get::<Factory>(b"GetPluginFactory\0")
                .map_err(loader_error)?;
            ComPtr::from_raw(get())
        }
        .ok_or_else(|| PluginError::LoadFailed("VST3 factory returned null".into()))?;
        let host = ComWrapper::new(Host)
            .to_com_ptr::<FUnknown>()
            .ok_or_else(|| PluginError::LoadFailed("VST3 host context unavailable".into()))?;
        if let Some(v3) = factory.cast::<IPluginFactory3>() {
            // SAFETY: host outlives the factory. This method is optional.
            unsafe { v3.setHostContext(host.as_ptr()) };
        }
        let module = Rc::new(Self {
            factory,
            _binary: binary,
            host,
        });
        MODULES.with_borrow_mut(|m| {
            m.retain(|_, entry| entry.strong_count() != 0);
            m.insert(key, Rc::downgrade(&module));
        });
        Ok(module)
    }

    pub fn create<I: Interface>(&self, cid: &TUID) -> Result<ComPtr<I>, PluginError> {
        let mut object = ptr::null_mut();
        // SAFETY: both IDs are 16 bytes in platform ABI order; a successful
        // factory call transfers an owned reference of the requested type.
        unsafe {
            if self
                .factory
                .createInstance(cid.as_ptr(), I::IID.as_ptr().cast(), &mut object)
                == kResultOk
                && let Some(object) = ComPtr::from_raw(object.cast::<I>())
            {
                return Ok(object);
            }
        }
        Err(PluginError::InstantiateFailed(format!(
            "VST3 factory could not create {}",
            class_id(*cid)
        )))
    }

    pub fn classes(&self) -> Result<Vec<ClassInfo>, PluginError> {
        let v3 = self.factory.cast::<IPluginFactory3>();
        let v2 = self.factory.cast::<IPluginFactory2>();
        let mut classes = Vec::new();
        // SAFETY: all info structs are C records of integers and fixed
        // arrays. Read only successful results, never scan past the arrays.
        unsafe {
            let count = self.factory.countClasses();
            if !(0..=4096).contains(&count) {
                return Err(PluginError::LoadFailed(
                    "Invalid VST3 factory class count".into(),
                ));
            }
            let mut info: PFactoryInfo = std::mem::zeroed();
            let vendor = if self.factory.getFactoryInfo(&mut info) == kResultOk {
                narrow(&info.vendor)
            } else {
                String::new()
            };
            for index in 0..count {
                let mut w: PClassInfoW = std::mem::zeroed();
                let mut a: PClassInfo2 = std::mem::zeroed();
                let mut basic: PClassInfo = std::mem::zeroed();
                let (cid, category, name, sub, mut maker, version) = if v3
                    .as_ref()
                    .is_some_and(|f| f.getClassInfoUnicode(index, &mut w) == kResultOk)
                {
                    (
                        w.cid,
                        w.category,
                        wide(&w.name),
                        narrow(&w.subCategories),
                        wide(&w.vendor),
                        wide(&w.version),
                    )
                } else if v2
                    .as_ref()
                    .is_some_and(|f| f.getClassInfo2(index, &mut a) == kResultOk)
                {
                    (
                        a.cid,
                        a.category,
                        narrow(&a.name),
                        narrow(&a.subCategories),
                        narrow(&a.vendor),
                        narrow(&a.version),
                    )
                } else if self.factory.getClassInfo(index, &mut basic) == kResultOk {
                    (
                        basic.cid,
                        basic.category,
                        narrow(&basic.name),
                        String::new(),
                        String::new(),
                        String::new(),
                    )
                } else {
                    continue;
                };
                if narrow(&category) != "Audio Module Class" {
                    continue;
                }
                if maker.is_empty() {
                    maker.clone_from(&vendor);
                }
                classes.push(ClassInfo {
                    cid,
                    name,
                    vendor: maker,
                    version,
                    instrument: sub.split('|').any(|s| s.eq_ignore_ascii_case("Instrument")),
                });
            }
        }
        Ok(classes)
    }
}

pub(super) struct ClassInfo {
    pub cid: TUID,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub instrument: bool,
}

pub(super) fn class_id(mut cid: TUID) -> String {
    // Windows TUIDs use COM GUID byte order for the first 3 fields.
    if cfg!(windows) {
        cid[..4].reverse();
        cid[4..6].reverse();
        cid[6..8].reverse();
    }
    let mut id = String::from("vst3:");
    for byte in cid {
        let _ = write!(id, "{:02x}", byte as u8);
    }
    id
}

fn narrow(s: &[c_char]) -> String {
    let bytes: Vec<_> = s
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

pub(super) fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap_or_default())
}

#[cfg(test)]
#[test]
fn class_ids_are_platform_independent() {
    assert_eq!(
        class_id(vst3::uid(0x00112233, 0x44556677, 0x8899aabb, 0xccddeeff)),
        "vst3:00112233445566778899aabbccddeeff"
    );
}
