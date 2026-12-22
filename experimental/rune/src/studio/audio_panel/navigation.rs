//! Native frame boundaries. Always subtract the source origin before converting
//! distances to floating point, including for a one-frame view late in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn len(self) -> usize {
        self.end - self.start
    }

    pub fn at(self, fraction: f64) -> usize {
        self.start + ((self.len() as f64 * fraction.clamp(0., 1.)).round() as usize).min(self.len())
    }

    pub fn fraction(self, frame: usize) -> f64 {
        (frame.clamp(self.start, self.end) - self.start) as f64 / self.len() as f64
    }

    pub fn window(self, start: usize, len: usize) -> Self {
        let start = start.clamp(self.start, self.end - len);
        Self {
            start,
            end: start + len,
        }
    }

    pub fn zoom(self, view: Self, fraction: f64, factor: f64) -> Self {
        if !fraction.is_finite() || !factor.is_finite() || factor <= 0. {
            return view;
        }
        let scaled = view.len() as f64 * factor;
        let len = if factor > 1. {
            scaled.ceil()
        } else {
            scaled.floor()
        };
        let len = (len as usize).clamp(1, self.len());
        let anchor = view.at(fraction);
        let before = Span { start: 0, end: len }.at(fraction);
        self.window(anchor.saturating_sub(before), len)
    }

    /// Move most of a page with overlap for following a phrase. Always make
    /// progress, even when zoomed down to a single frame.
    pub fn page(self, view: Self, forward: bool) -> Self {
        let step = view.len() - view.len() / 8;
        let start = if forward {
            view.start.saturating_add(step)
        } else {
            view.start.saturating_sub(step)
        };
        self.window(start, view.len())
    }

    // Inside the viewport retain the point grabbed. A click outside centers
    // the window; subsequent moves use the original grab, even after clamping.
    pub fn grab(self, frame: usize) -> usize {
        if (self.start..=self.end).contains(&frame) {
            frame - self.start
        } else {
            self.len() / 2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grab_offset_survives_edge_clamping_and_outside_click_centers() {
        let full = Span {
            start: 307,
            end: 2307,
        };
        let view = full.window(900, 200);
        let grab = view.grab(1075);
        let pan = |frame: usize| full.window(frame.saturating_sub(grab), view.len());
        assert_eq!(pan(1075), view);
        assert_eq!(pan(307).start, 307);
        assert_eq!(pan(2307).end, 2307);
        assert_eq!(pan(1175).start, 1000);
        assert_eq!(full.window(1800 - view.grab(1800), view.len()).start, 1700);
    }

    #[test]
    fn tiny_window_late_in_huge_source_preserves_frame_precision() {
        let end = usize::MAX;
        let full = Span {
            start: end - 10000,
            end,
        };
        let view = full.window(end - 30, 20);
        let magnified = full.zoom(view, 0.75, 0.05);
        assert_eq!(magnified.len(), 1);
        assert_eq!(magnified.at(0.75), end - 15);
        assert_eq!(magnified.fraction(end - 16), 0.);
        assert_eq!(full.page(magnified, true).start, end - 15);
        assert_eq!(full.page(full.window(end - 20, 20), true).end, end);
        assert_eq!(full.zoom(magnified, 0.75, 1e9), full);
    }
}
