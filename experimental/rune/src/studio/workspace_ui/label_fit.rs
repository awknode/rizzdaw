//! Bounded label fit + contrast truth (fallback B): labels in dense
//! workspace surfaces must never overflow their bounds or sever Unicode
//! clusters, and text colors must carry enough contrast against the
//! surface they render on to stay legible. `fit` is pure and exact —
//! truncation is honest (an ellipsis that itself counts toward the
//! budget), never silent. `contrast_ratio` is the WCAG relative-luminance
//! ratio so tests can pin the design tokens' actual legibility rather
//! than assuming it.

/// Unicode-safe bounded fit: the result never exceeds `max_chars`
/// Unicode scalar values, never severs a grapheme-ish cluster (we
/// approximate with char boundaries + combining-mark safety: a trailing
/// combining mark is never left dangling after a cut), and truncation is
/// always signalled by a single ellipsis that counts toward the budget.
pub fn fit(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_owned();
    }
    if max_chars == 0 {
        return String::new();
    }
    if max_chars == 1 {
        return "…".to_owned();
    }
    // Budget: max_chars-1 content chars + 1 ellipsis.
    let mut end = max_chars - 1;
    // Never cut immediately before a combining mark (U+0300–U+036F and
    // friends) — walk back so the cluster stays whole.
    while end > 0 && is_combining(chars[end]) {
        end -= 1;
    }
    let mut out: String = chars[..end].iter().collect();
    out.push('…');
    out
}

fn is_combining(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// WCAG 2.x relative luminance of an sRGB channel.
fn channel_lum(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Relative luminance of an opaque sRGB color (components 0..=1).
pub fn luminance(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * channel_lum(r) + 0.7152 * channel_lum(g) + 0.0722 * channel_lum(b)
}

/// WCAG contrast ratio 1.0..=21.0 between two opaque colors.
pub fn contrast_ratio(c1: [f32; 3], c2: [f32; 3]) -> f32 {
    let l1 = luminance(c1[0], c1[1], c1[2]);
    let l2 = luminance(c2[0], c2[1], c2[2]);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}
