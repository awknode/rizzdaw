//! VST3 IPlugView uses logical NSView units, independent of backing scale.
//! https://steinbergmedia.github.io/vst3_doc/base/classSteinberg_1_1IPlugView.html

pub(super) fn pixels(width: u32, height: u32, scale: f64) -> (u32, u32) {
    // Bound the offscreen surface even on very large or virtual displays.
    let scale = if scale.is_finite() {
        scale.clamp(1., 2.)
    } else {
        1.
    };
    let extent = |points| (f64::from(points) * scale).ceil() as u32;
    let size = (extent(width), extent(height));
    if u64::from(size.0) * u64::from(size.1) > 16 * 1024 * 1024 {
        (width, height)
    } else {
        size
    }
}

pub(super) fn pointer(x: f64, y: f64, height: f64, flipped: bool) -> (i32, i32) {
    // AppKit continues to deliver drag coordinates outside the bounds.
    (
        x.floor() as i32,
        (if flipped { y } else { height - y }).floor() as i32,
    )
}

/// Capture belongs to one attachment, never to the whole host window.
#[derive(Default)]
pub(super) struct Capture(bool);

impl Capture {
    pub(super) fn press(&mut self, hit: bool) -> bool {
        self.0 = hit;
        hit
    }

    pub(super) fn held(&self) -> bool {
        self.0
    }

    pub(super) fn release(&mut self) -> bool {
        std::mem::take(&mut self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retina_changes_only_the_raster_and_preserves_outside_drag() {
        assert_eq!(pixels(1280, 720, 2.), (2560, 1440));
        assert_eq!(pixels(801, 501, 1.5), (1202, 752));
        assert_eq!(pixels(800, 500, f64::NAN), (800, 500));
        assert_eq!(pixels(4096, 4096, 2.), (4096, 4096));
        assert_eq!(pointer(23.5, 700.25, 720., false), (23, 19));
        assert_eq!(pointer(23.5, 19.75, 720., true), (23, 19));
        assert_eq!(pointer(-0.1, 721., 720., false), (-1, -1));
    }

    #[test]
    fn capture_does_not_follow_another_child_or_survive_cancellation() {
        let mut a = Capture::default();
        let mut b = Capture::default();
        assert!(a.press(true));
        assert!(!b.press(false));
        assert!(a.held());
        assert!(!b.held());
        assert!(a.release());
        assert!(!a.release());
        assert!(!a.held());
        assert!(b.press(true));
        assert!(!a.release());
        assert!(b.release());
    }
}
