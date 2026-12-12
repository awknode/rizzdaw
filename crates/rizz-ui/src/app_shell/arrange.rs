//! Backwards-compatible re-export: the arrange view now lives in
//! [`crate::views::arrange`] (T-20 replaced the T-15a mock shell with the
//! real editing view). This module exists so existing imports keep working.

pub use crate::views::arrange::{
    ArrangeView, GridStep, HEADER_WIDTH, RULER_HEIGHT, TRACK_HEIGHT_RANGE, zoom_limits,
};
