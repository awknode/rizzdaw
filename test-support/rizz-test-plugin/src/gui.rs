//! Minimal embedded editor (R-PLUG-05 smoke test).
//!
//! On Windows the editor is a single `STATIC` child window that shows a fixed
//! label inside the host-provided parent window. Only embedding is supported
//! (`is_floating == false`), so hosts must create the top-level window
//! themselves. Other platforms report no supported GUI API.

use std::cell::Cell;

use clack_extensions::gui::{GuiApiType, GuiConfiguration, GuiSize, PluginGui, PluginGuiImpl};
use clack_plugin::prelude::*;

use crate::{TestMainThread, TestPlugin};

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
}

fn supported(configuration: &GuiConfiguration) -> bool {
    cfg!(windows) && configuration.api_type == GuiApiType::WIN32 && !configuration.is_floating
}

impl PluginGuiImpl for TestMainThread<'_> {
    fn is_api_supported(&self, configuration: GuiConfiguration) -> bool {
        supported(&configuration)
    }

    fn get_preferred_api(&self) -> Option<GuiConfiguration<'_>> {
        cfg!(windows).then_some(GuiConfiguration {
            api_type: GuiApiType::WIN32,
            is_floating: false,
        })
    }

    fn create(&self, configuration: GuiConfiguration) -> Result<(), PluginError> {
        if !supported(&configuration) {
            return Err(PluginError::Message("unsupported GUI configuration"));
        }
        self.gui.created.set(true);
        Ok(())
    }

    fn destroy(&self) {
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
        Err(PluginError::Message("floating mode not supported"))
    }

    fn show(&self) -> Result<(), PluginError> {
        Ok(())
    }

    fn hide(&self) -> Result<(), PluginError> {
        Ok(())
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
