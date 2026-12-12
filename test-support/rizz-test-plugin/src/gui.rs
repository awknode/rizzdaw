//! Minimal native editor (R-PLUG-05 smoke test).
//!
//! On Windows the editor is a single `STATIC` child window that shows a fixed
//! label inside the host-provided parent window. Only embedding is supported
//! (`is_floating == false`), so hosts must create the top-level window
//! themselves. Linux supports both floating and embedded X11 windows.

use std::cell::Cell;

use clack_extensions::gui::{GuiApiType, GuiConfiguration, GuiSize, PluginGui, PluginGuiImpl};
use clack_plugin::prelude::*;

use crate::{TestMainThread, TestPlugin};

#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub use x11::TestDisplay;

/// Editor size in pixels.
pub const EDITOR_SIZE: GuiSize = GuiSize {
    width: 320,
    height: 120,
};

/// Registers the GUI extension.
pub(crate) fn declare(builder: &mut PluginExtensions<TestPlugin>) {
    builder.register::<PluginGui>();
}

/// Main-thread editor state.
#[derive(Default)]
pub struct EditorState {
    created: Cell<bool>,
    /// The child window handle (`HWND` as an integer, 0 = none).
    child: Cell<isize>,
    #[cfg(target_os = "linux")]
    window: std::cell::RefCell<Option<x11::Window>>,
    #[cfg(target_os = "linux")]
    floating: Cell<bool>,
}

fn supported(configuration: &GuiConfiguration) -> bool {
    #[cfg(target_os = "linux")]
    if configuration.api_type == GuiApiType::X11 {
        return match std::env::var("RIZZ_TEST_PLUGIN_EDITOR").as_deref() {
            Ok("none") => false,
            Ok("embedded") => !configuration.is_floating,
            Ok("fail-show") => configuration.is_floating,
            _ => true,
        };
    }
    cfg!(windows) && configuration.api_type == GuiApiType::WIN32 && !configuration.is_floating
}

impl PluginGuiImpl for TestMainThread<'_> {
    fn is_api_supported(&self, configuration: GuiConfiguration) -> bool {
        supported(&configuration)
    }

    fn get_preferred_api(&self) -> Option<GuiConfiguration<'_>> {
        let api_type = GuiApiType::default_for_current_platform()?;
        [true, false]
            .map(|is_floating| GuiConfiguration {
                api_type,
                is_floating,
            })
            .into_iter()
            .find(supported)
    }

    fn create(&self, configuration: GuiConfiguration) -> Result<(), PluginError> {
        if !supported(&configuration) {
            return Err(PluginError::Message("unsupported GUI configuration"));
        }
        if self.gui.created.get() {
            return Err(PluginError::Message("editor already created"));
        }
        #[cfg(target_os = "linux")]
        {
            self.gui.floating.set(configuration.is_floating);
            if configuration.is_floating {
                self.gui.window.replace(Some(x11::Window::create(None)?));
            }
        }
        self.gui.created.set(true);
        Ok(())
    }

    fn destroy(&self) {
        #[cfg(target_os = "linux")]
        self.gui.window.take();
        let child = self.gui.child.replace(0);
        if child != 0 {
            win::destroy(child);
        }
        self.gui.created.set(false);
    }

    fn set_scale(&self, _scale: f64) -> Result<(), PluginError> {
        Ok(())
    }

    fn get_size(&self) -> Option<GuiSize> {
        Some(EDITOR_SIZE)
    }

    fn set_size(&self, size: GuiSize) -> Result<(), PluginError> {
        if size == EDITOR_SIZE {
            Ok(())
        } else {
            Err(PluginError::Message("fixed-size editor"))
        }
    }

    fn set_parent(&self, window: clack_extensions::gui::Window) -> Result<(), PluginError> {
        if !self.gui.created.get() {
            return Err(PluginError::Message("editor not created"));
        }
        #[cfg(target_os = "linux")]
        if !self.gui.floating.get()
            && let Some(parent) = window.as_x11_handle()
        {
            self.gui
                .window
                .replace(Some(x11::Window::create(Some(parent))?));
            return Ok(());
        }
        let parent = window
            .as_win32_hwnd()
            .ok_or(PluginError::Message("expected a win32 parent"))?;
        let child = win::create_child(parent as isize, EDITOR_SIZE)
            .ok_or(PluginError::Message("failed to create editor window"))?;
        let old = self.gui.child.replace(child);
        if old != 0 {
            win::destroy(old);
        }
        Ok(())
    }

    fn set_transient(&self, _window: clack_extensions::gui::Window) -> Result<(), PluginError> {
        Err(PluginError::Message("transient mode not supported"))
    }

    #[cfg(target_os = "linux")]
    fn suggest_title(&self, title: &str) {
        if let Some(window) = self.gui.window.borrow().as_ref() {
            window.title(title);
        }
    }

    fn show(&self) -> Result<(), PluginError> {
        #[cfg(target_os = "linux")]
        {
            let window = self.gui.window.borrow();
            let window = window
                .as_ref()
                .ok_or(PluginError::Message("missing X11 window"))?;
            window.show();
            if self.gui.floating.get() {
                if matches!(
                    std::env::var("RIZZ_TEST_PLUGIN_EDITOR").as_deref(),
                    Ok("fail-show" | "retry")
                ) {
                    return Err(PluginError::Message("test show failure"));
                }
                self.shared.host.request_callback();
            }
        }
        Ok(())
    }

    fn hide(&self) -> Result<(), PluginError> {
        #[cfg(target_os = "linux")]
        if let Some(window) = self.gui.window.borrow().as_ref() {
            window.hide();
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
impl TestMainThread<'_> {
    pub(super) fn poll_editor(&self) {
        use clack_extensions::gui::HostGui;
        if self.gui.floating.get()
            && let Some(window) = self.gui.window.borrow().as_ref()
        {
            let host = &self.shared.host;
            if window.close_requested() {
                window.hide();
                if let Some(gui) = host.get_extension::<HostGui>() {
                    gui.closed(host, false);
                }
            } else {
                host.request_callback();
            }
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod win {
    use clack_extensions::gui::GuiSize;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, IsWindow, WS_CHILD, WS_VISIBLE,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Creates the label child window inside `parent`.
    pub(super) fn create_child(parent: isize, size: GuiSize) -> Option<isize> {
        let class = wide("STATIC");
        let text = wide("RizzDAW test plugin editor");
        let w = i32::try_from(size.width).ok()?;
        let h = i32::try_from(size.height).ok()?;
        // SAFETY: `parent` is a window handle supplied by the host through
        // `clap_plugin_gui.set_parent`; the class and text buffers are valid
        // NUL-terminated UTF-16 strings that outlive the call. The predefined
        // STATIC class needs no registration.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                text.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                w,
                h,
                parent as _,
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        (!hwnd.is_null()).then_some(hwnd as isize)
    }

    /// Destroys a child window created by [`create_child`], if it still exists
    /// (it is destroyed automatically with its parent).
    pub(super) fn destroy(hwnd: isize) {
        // SAFETY: `IsWindow` accepts any value; `DestroyWindow` is only called
        // for a live window created by this module on this (main) thread.
        unsafe {
            if IsWindow(hwnd as _) != 0 {
                DestroyWindow(hwnd as _);
            }
        }
    }
}

#[cfg(not(windows))]
mod win {
    use clack_extensions::gui::GuiSize;

    pub(super) fn create_child(_parent: isize, _size: GuiSize) -> Option<isize> {
        None
    }

    pub(super) fn destroy(_hwnd: isize) {}
}
