//! Raw design tokens, exactly as specified in SPEC §6.2.
//!
//! Every colour, radius and stroke width used by the UI comes from here so the
//! look stays consistent (rubric §6.5 item 3).

use egui::Color32;

/// Window background `#0B0D12`.
pub const BG: Color32 = Color32::from_rgb(0x0B, 0x0D, 0x12);
/// Panel fill `#12151C`.
pub const PANEL: Color32 = Color32::from_rgb(0x12, 0x15, 0x1C);
/// Raised surfaces (cards, controls) `#1A1E27`.
pub const RAISED: Color32 = Color32::from_rgb(0x1A, 0x1E, 0x27);
/// Hairline strokes `#262B36`.
pub const STROKE: Color32 = Color32::from_rgb(0x26, 0x2B, 0x36);
/// Primary text `#E6E9EF`.
pub const TEXT: Color32 = Color32::from_rgb(0xE6, 0xE9, 0xEF);
/// Secondary text `#8A93A6`.
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8A, 0x93, 0xA6);
/// Rizz gradient start `#7C5CFF`.
pub const ACCENT_A: Color32 = Color32::from_rgb(0x7C, 0x5C, 0xFF);
/// Rizz gradient end `#FF4D8D`.
pub const ACCENT_B: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x8D);
/// Success `#3DDC97`.
pub const SUCCESS: Color32 = Color32::from_rgb(0x3D, 0xDC, 0x97);
/// Warning `#FFB547`.
pub const WARNING: Color32 = Color32::from_rgb(0xFF, 0xB5, 0x47);
/// Danger `#FF5470`.
pub const DANGER: Color32 = Color32::from_rgb(0xFF, 0x54, 0x70);

/// Twelve vivid track colours, auto-assigned in rotation (§6.2).
pub const TRACK_COLORS: [Color32; 12] = [
    Color32::from_rgb(0x7C, 0x5C, 0xFF), // violet
    Color32::from_rgb(0xFF, 0x4D, 0x8D), // pink
    Color32::from_rgb(0x3D, 0xDC, 0x97), // mint
    Color32::from_rgb(0xFF, 0xB5, 0x47), // amber
    Color32::from_rgb(0x38, 0xBD, 0xF8), // sky
    Color32::from_rgb(0xF9, 0x73, 0x16), // orange
    Color32::from_rgb(0xA3, 0xE6, 0x35), // lime
    Color32::from_rgb(0xE8, 0x79, 0xF9), // orchid
    Color32::from_rgb(0x22, 0xD3, 0xEE), // cyan
    Color32::from_rgb(0xFB, 0x71, 0x85), // rose
    Color32::from_rgb(0xFA, 0xCC, 0x15), // yellow
    Color32::from_rgb(0x60, 0xA5, 0xFA), // blue
];

/// Track colour for the `index`-th track (rotation through [`TRACK_COLORS`]).
#[must_use]
pub fn track_color(index: usize) -> Color32 {
    TRACK_COLORS[index % TRACK_COLORS.len()]
}

/// Corner radius of panels and cards, in points (§6.2: 8 px).
pub const RADIUS_PANEL: u8 = 8;
/// Corner radius of controls, in points (§6.2: 6 px).
pub const RADIUS_CONTROL: u8 = 6;
/// Stroke width, in points (§6.2: 1 px).
pub const STROKE_WIDTH: f32 = 1.0;
/// Base spacing grid, in points (rubric §6.5 item 3: 4 px).
pub const GRID: f32 = 4.0;

/// UI text size (Inter), in points.
pub const FONT_BODY: f32 = 13.0;
/// Small/caption text size, in points.
pub const FONT_SMALL: f32 = 11.0;
/// Panel heading size, in points.
pub const FONT_HEADING: f32 = 15.0;
/// Large display (e.g. the transport clock), in points.
pub const FONT_DISPLAY: f32 = 20.0;
/// Numeric readouts (JetBrains Mono), in points.
pub const FONT_MONO: f32 = 12.0;

/// Duration of micro-interactions (hover, press), seconds (§6.1: 120–180 ms).
pub const ANIM_FAST: f32 = 0.12;
/// Duration of panel transitions, seconds (§6.1: 120–180 ms).
pub const ANIM_PANEL: f32 = 0.18;

/// Linear interpolation between two colours in gamma space.
#[must_use]
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

/// Colour of the rizz gradient at `t ∈ [0, 1]`.
#[must_use]
pub fn rizz_gradient(t: f32) -> Color32 {
    lerp_color(ACCENT_A, ACCENT_B, t)
}

/// WCAG relative luminance of an sRGB colour.
#[must_use]
pub fn relative_luminance(c: Color32) -> f32 {
    let lin = |v: u8| {
        let s = f32::from(v) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// WCAG contrast ratio between two colours (≥ 4.5 required for text, §6.1).
#[must_use]
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_spec_hex() {
        let hex = |c: Color32| format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b());
        assert_eq!(hex(BG), "#0B0D12");
        assert_eq!(hex(PANEL), "#12151C");
        assert_eq!(hex(RAISED), "#1A1E27");
        assert_eq!(hex(STROKE), "#262B36");
        assert_eq!(hex(TEXT), "#E6E9EF");
        assert_eq!(hex(TEXT_DIM), "#8A93A6");
        assert_eq!(hex(ACCENT_A), "#7C5CFF");
        assert_eq!(hex(ACCENT_B), "#FF4D8D");
        assert_eq!(hex(SUCCESS), "#3DDC97");
        assert_eq!(hex(WARNING), "#FFB547");
        assert_eq!(hex(DANGER), "#FF5470");
    }

    #[test]
    fn shape_tokens_match_spec() {
        assert_eq!(RADIUS_PANEL, 8);
        assert_eq!(RADIUS_CONTROL, 6);
        assert!((STROKE_WIDTH - 1.0).abs() < f32::EPSILON);
        assert!((0.12..=0.18).contains(&ANIM_FAST));
        assert!((0.12..=0.18).contains(&ANIM_PANEL));
    }

    #[test]
    fn twelve_track_colours_rotate() {
        assert_eq!(TRACK_COLORS.len(), 12);
        assert_eq!(track_color(0), track_color(12));
        assert_ne!(track_color(0), track_color(1));
    }

    #[test]
    fn text_contrast_at_least_4_5() {
        for bg in [BG, PANEL, RAISED] {
            assert!(contrast_ratio(TEXT, bg) >= 4.5, "text on {bg:?}");
            assert!(contrast_ratio(TEXT_DIM, bg) >= 4.5, "dim text on {bg:?}");
        }
    }

    #[test]
    fn gradient_endpoints() {
        assert_eq!(rizz_gradient(0.0), ACCENT_A);
        assert_eq!(rizz_gradient(1.0), ACCENT_B);
    }
}
