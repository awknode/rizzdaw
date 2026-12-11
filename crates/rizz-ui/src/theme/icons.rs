//! Lucide icons (ISC), bundled as SVG and rasterized at the current DPI scale
//! by the egui SVG loader (SPEC §6.2).
//!
//! The SVG `currentColor` is rewritten to white at load time so that icons can
//! be tinted with any token colour.

use std::sync::Arc;
use std::sync::OnceLock;

use egui::{Color32, Image, ImageSource, Rect, Ui, Vec2, load::Bytes};

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        /// A bundled Lucide icon.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[allow(missing_docs)]
        pub enum Icon { $($variant),* }

        impl Icon {
            /// Every bundled icon (used by the style gallery).
            pub const ALL: &'static [Icon] = &[$(Icon::$variant),*];

            /// The Lucide file stem, e.g. `"play"`.
            #[must_use]
            pub fn name(self) -> &'static str {
                match self { $(Icon::$variant => $file),* }
            }

            fn raw_svg(self) -> &'static [u8] {
                match self {
                    $(Icon::$variant => include_bytes!(concat!("../../assets/icons/", $file, ".svg"))),*
                }
            }
        }
    };
}

icons! {
    Activity => "activity",
    AudioWaveform => "audio-waveform",
    Bug => "bug",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    Circle => "circle",
    CircleCheck => "circle-check",
    CircleX => "circle-x",
    Command => "command",
    Cpu => "cpu",
    Ellipsis => "ellipsis",
    FileAudio => "file-audio",
    FilePlus => "file-plus",
    Folder => "folder",
    FolderOpen => "folder-open",
    Gauge => "gauge",
    GripVertical => "grip-vertical",
    Headphones => "headphones",
    Info => "info",
    Keyboard => "keyboard",
    Magnet => "magnet",
    Mic => "mic",
    Music => "music",
    PanelBottom => "panel-bottom",
    PanelLeft => "panel-left",
    Play => "play",
    Plug => "plug",
    Plus => "plus",
    Power => "power",
    Redo => "redo-2",
    Repeat => "repeat",
    Save => "save",
    Search => "search",
    Settings => "settings",
    SkipBack => "skip-back",
    SkipForward => "skip-forward",
    SlidersHorizontal => "sliders-horizontal",
    Sparkles => "sparkles",
    Square => "square",
    TriangleAlert => "triangle-alert",
    Undo => "undo-2",
    Volume => "volume-2",
    X => "x",
    ZoomIn => "zoom-in",
    ZoomOut => "zoom-out",
}

fn white_svg(icon: Icon) -> Arc<[u8]> {
    static CACHE: OnceLock<Vec<Arc<[u8]>>> = OnceLock::new();
    let all = CACHE.get_or_init(|| {
        Icon::ALL
            .iter()
            .map(|i| {
                let s = String::from_utf8_lossy(i.raw_svg()).replace("currentColor", "#FFFFFF");
                Arc::from(s.into_bytes().into_boxed_slice())
            })
            .collect()
    });
    let idx = Icon::ALL.iter().position(|i| *i == icon).unwrap_or(0);
    all[idx].clone()
}

impl Icon {
    /// The image source (`bytes://lucide/<name>.svg`).
    #[must_use]
    pub fn source(self) -> ImageSource<'static> {
        ImageSource::Bytes {
            uri: format!("bytes://lucide/{}.svg", self.name()).into(),
            bytes: Bytes::Shared(white_svg(self)),
        }
    }

    /// An [`Image`] of this icon at `size` points, tinted with `tint`.
    #[must_use]
    pub fn image(self, size: f32, tint: Color32) -> Image<'static> {
        Image::new(self.source())
            .fit_to_exact_size(Vec2::splat(size))
            .tint(tint)
    }

    /// Paints the icon centred in `rect` at `size` points.
    pub fn paint(self, ui: &Ui, rect: Rect, size: f32, tint: Color32) {
        let r = Rect::from_center_size(rect.center(), Vec2::splat(size));
        self.image(size, tint).paint_at(ui, r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_recoloured_svg() {
        for i in Icon::ALL {
            let s = white_svg(*i);
            let text = std::str::from_utf8(&s).expect("utf8");
            assert!(text.contains("<svg"), "{}", i.name());
            assert!(!text.contains("currentColor"), "{}", i.name());
        }
    }
}
