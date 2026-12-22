//! One native host's normal-frame recovery. Resize and centre are requests:
//! their effects can arrive separately, or be interrupted by minimization.

type Area = ((i32, i32), (u32, u32));
type Display = (Area, f64);
type Size = (f32, f32);

#[derive(Clone, Copy, Default)]
pub(super) enum Fit {
    #[default]
    New,
    Pending(Display),
    Interrupted,
    Settled(Display),
}

#[derive(Debug, PartialEq)]
pub(super) enum Action {
    Store,
    Wait,
    Correct(Size),
}

impl Fit {
    pub(super) fn interrupt(&mut self) {
        if matches!(self, Self::Pending(_)) {
            *self = Self::Interrupted;
        }
    }

    pub(super) fn without_display(self) -> Action {
        // No work-area support is fine. A transient gap after the OS already
        // supplied one is not confirmation that a frame is safe to save.
        match self {
            Self::New => Action::Store,
            _ => Action::Wait,
        }
    }

    pub(super) fn normal(
        &mut self,
        display: Display,
        size: Size,
        resize: Option<Size>,
        reachable: bool,
    ) -> Action {
        if matches!(self, Self::Settled(previous) if *previous == display) {
            // A manual resize on the same monitor is not a restore.
            return if reachable {
                Action::Store
            } else {
                Action::Wait
            };
        }
        if resize.is_none() && reachable {
            *self = Self::Settled(display);
            return Action::Store;
        }
        if matches!(self, Self::Pending(previous) if *previous == display) {
            return Action::Wait;
        }
        *self = Self::Pending(display);
        Action::Correct(resize.unwrap_or(size))
    }
}

// Rune reports the monitor containing most of the window. The title bar may
// be on another monitor above it. Compare in physical desktop pixels except
// on macOS, where each display scales its own global point coordinates.
pub(super) fn title_on(frame: Display, work: Display, global_points: bool) -> bool {
    let (((x, y), (width, height)), scale) = frame;
    let (((left, top), (w, h)), backing) = work;
    if w == 0 || h == 0 || !backing.is_finite() || backing <= 0. {
        return false;
    }
    // Match Rune's reopen rule: a 64 × 16 point grip in the top 32 points
    // on one display. A seam with only a few pixels would be discarded on
    // restart; don't let it overwrite a usable placement during recovery.
    let ratio = if global_points { scale / backing } else { 1. };
    let unit = backing * ratio;
    let overlap = |start: i32, length: f64, origin: i32, extent: u32| {
        let end = (f64::from(origin) + f64::from(extent)) * ratio;
        (f64::from(start) + length).min(end) - f64::from(start).max(f64::from(origin) * ratio)
    };
    let width = f64::from(width);
    let strip = f64::from(height).min(32. * unit);
    overlap(x, width, left, w) >= width.min(64. * unit)
        && overlap(y, strip, top, h) >= strip.min(16. * unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOWER: Display = (((0, 0), (1600, 1000)), 1.25);

    #[test]
    fn title_on_upper_monitor_survives_mixed_scale_desktop() {
        let frame = (((140, -80), (1200, 800)), 1.25);
        assert!(!title_on(frame, LOWER, false));
        assert!(title_on(frame, (((0, -1080), (1920, 1080)), 2.), false));
        // On a point desktop the upper screen begins at x=1000 points,
        // i.e. x=1250 frame pixels. On Windows it starts at pixel 2000.
        let above_right = (((2000, -1400), (2000, 1400)), 2.);
        assert!(title_on(frame, above_right, true));
        assert!(!title_on(frame, above_right, false));
    }

    #[test]
    fn require_one_grabbable_patch_on_the_target_monitor() {
        let visible = |position| title_on(((position, (1000, 700)), 1.25), LOWER, false);
        assert!(visible((-920, -20)));
        assert!(!visible((-921, -20)));
        assert!(!visible((-920, -21)));
        assert!(!visible((i32::MAX, i32::MIN)));
    }

    #[test]
    fn resize_and_recenter_must_both_land_before_saving() {
        let mut fit = Fit::default();
        let large = (1400., 900.);
        let small = (1264., 752.);
        assert_eq!(
            fit.normal(LOWER, large, Some(small), false),
            Action::Correct(small)
        );
        assert_eq!(fit.without_display(), Action::Wait);
        assert_eq!(fit.normal(LOWER, large, Some(small), true), Action::Wait);
        assert_eq!(fit.normal(LOWER, small, None, false), Action::Wait);
        fit.interrupt();
        assert_eq!(fit.without_display(), Action::Wait);
        assert_eq!(
            fit.normal(LOWER, small, None, false),
            Action::Correct(small)
        );
        assert_eq!(fit.normal(LOWER, small, None, true), Action::Store);
        fit.interrupt();
        assert_eq!(fit.normal(LOWER, large, Some(small), true), Action::Store);
    }
}
