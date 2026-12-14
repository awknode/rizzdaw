//! Studio roles in logical points and linear-light Rune colours.

use rune::{Color, Curve, Easing, El, TextStyle, tok::radius};

pub const TITLE: TextStyle = TextStyle::new(22.0, 650.0).lh(28.0);
pub const SECTION: TextStyle = TextStyle::new(16.0, 600.0).lh(20.0);
pub const LABEL: TextStyle = TextStyle::new(13.0, 550.0).lh(16.0);
pub const CAPTION: TextStyle = TextStyle::new(12.0, 450.0).lh(16.0);
pub const NUMBER: TextStyle = TextStyle::new(13.0, 550.0).mono().lh(16.0);
pub const CONTROL_H: f32 = 32.0;
pub const HAIRLINE: f32 = 1.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Precision,
    Instrument,
    Technical,
}

#[derive(Clone, Copy)]
pub struct Tokens {
    pub background: Color,
    pub panel: Color,
    pub raised: Color,
    pub stroke: Color,
    pub text: Color,
    pub secondary: Color,
    pub accent: Color,
    pub tracks: [Color; 3],
    pub ok: Color,
    pub warning: Color,
    pub danger: Color,
    pub panel_radius: f32,
    pub control_radius: f32,
    pub inset: f32,
}

impl Direction {
    pub const ALL: [Self; 3] = [Self::Precision, Self::Instrument, Self::Technical];

    pub fn name(self) -> &'static str {
        match self {
            Self::Precision => "Precision Studio",
            Self::Instrument => "Modern Instrument",
            Self::Technical => "Technical Minimal",
        }
    }

    pub fn tokens(self) -> Tokens {
        let (surface, accent, tracks, panel_radius, control_radius, inset) = match self {
            Self::Precision => (
                [0x0b0d12, 0x12151c, 0x1a1e27, 0x353e50],
                0x76e1da,
                [0x76e1da, 0xc3abff, 0xff99b6],
                radius::MD,
                radius::SM,
                16.0,
            ),
            Self::Instrument => (
                [0x140f19, 0x201927, 0x302539, 0x514058],
                0xffbd8a,
                [0xffbd8a, 0xff91bd, 0xafa7ff],
                16.0,
                radius::LG,
                20.0,
            ),
            Self::Technical => (
                [0x0c1012, 0x12171a, 0x1e2528, 0x414d51],
                0x9ed4ff,
                [0x9ed4ff, 0xc2e39c, 0xffcf91],
                2.0,
                2.0,
                12.0,
            ),
        };
        let [background, panel, raised, stroke] = surface.map(Color::srgb);
        Tokens {
            background,
            panel,
            raised,
            stroke,
            text: Color::srgb(0xe6e9ef),
            secondary: Color::srgb(0xaab4c7),
            accent: Color::srgb(accent),
            tracks: tracks.map(Color::srgb),
            ok: Color::srgb(0x3ddc97),
            warning: Color::srgb(0xffb547),
            danger: Color::srgb(0xff647e),
            panel_radius,
            control_radius,
            inset,
        }
    }
}

impl Tokens {
    /// Keep the inside edge for hover and the outside ring for keyboard focus.
    pub fn interactive(self, element: El) -> El {
        element
            .focusable(true)
            .focus_ring(2.0, 1.0, self.text)
            .hover_border(self.text)
            .press_border(self.accent)
            .press_scale(0.97)
            .hover_motion(
                Curve::tween(0.12, Easing::EASE_OUT),
                Curve::tween(0.16, Easing::EASE_OUT),
            )
            .press_motion(
                Curve::tween(0.06, Easing::EASE_OUT),
                Curve::tween(0.12, Easing::EASE_OUT),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_text_on_studio_surfaces_and_inverted_pads() {
        for direction in Direction::ALL {
            let t = direction.tokens();
            for paper in [t.background, t.panel, t.raised] {
                for ink in [t.text, t.secondary, t.accent, t.ok, t.warning, t.danger]
                    .into_iter()
                    .chain(t.tracks)
                {
                    let ratio = (ink.luminance() + 0.05) / (paper.luminance() + 0.05);
                    assert!(
                        ratio >= 4.5,
                        "{direction:?}: {} on {}: {ratio}",
                        ink.hex(),
                        paper.hex()
                    );
                }
            }
        }
    }
}
