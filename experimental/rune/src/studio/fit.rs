//! Work-area-aware main-window sizing at startup/restore.
//!
//! The design floor (`min_size` 640x400) and the first-run size (1440x900) both
//! assume a desktop monitor. On a small or scaled display — a 1366x768 laptop at
//! 150% logical-scales to a 910x512 work area — the window opens larger than the
//! screen and the enforced minimum keeps the user from ever shrinking it into
//! view. Placement events carry the display's work area, so the first settled
//! placement of the main window is the one reliable chance to correct this:
//! shrink an oversized window to fit, re-centre it, and clamp the runtime size
//! limits so the floor never exceeds what the monitor can actually show.
//!
//! Only the startup correction happens here. Once the user has the window where
//! they want it, partially-offscreen positions are their business, and the
//! framework already drops positions saved on disconnected displays.

use super::Studio;
use rune::Tx;

/// The design minimum the window was specified with; the runtime floor never
/// exceeds the work area, and never grows past this either.
pub const DESIGN_MIN: (f32, f32) = (640.0, 400.0);

/// Runtime fit state: evaluated once, on the first settled main-window
/// placement that carries a work area.
#[derive(Default)]
pub struct State {
    done: bool,
}

/// What the fit decided for one placement. Pure data, so the decision logic is
/// unit-testable without a window system.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    /// Clamped size limits to apply: the design floor shrunk per-axis to the
    /// work area where the work area is smaller.
    pub min_size: (f32, f32),
    /// Resize to this logical content size when the window does not fit.
    pub resize: Option<(f32, f32)>,
    /// Re-centre after resizing so the shrunken window is fully visible.
    pub center: bool,
}

/// Decide what the first settled placement needs. `size` is the window's logical
/// content size, `work` the logical work area `(origin, size)` of its display;
/// origins may be negative on multi-monitor desktops. Maximised and full-screen
/// windows fit by construction and are skipped by the caller.
pub fn decide(size: (f32, f32), work: ((f64, f64), (f32, f32))) -> Decision {
    let (_, (work_w, work_h)) = work;
    let min_size = (DESIGN_MIN.0.min(work_w), DESIGN_MIN.1.min(work_h));
    // Content should leave room for the frame around it: titlebar and borders
    // sit outside the content size but inside the work area. A flat allowance
    // covers platform chrome without querying decoration metrics the first
    // placement does not carry.
    const FRAME_ALLOWANCE: (f32, f32) = (16.0, 48.0);
    let fit_w = (work_w - FRAME_ALLOWANCE.0).max(160.0);
    let fit_h = (work_h - FRAME_ALLOWANCE.1).max(120.0);
    let resize = (size.0 > fit_w || size.1 > fit_h).then(|| (size.0.min(fit_w), size.1.min(fit_h)));
    Decision {
        min_size,
        resize,
        center: resize.is_some(),
    }
}

/// The main window's first settled placement: apply the startup fit, once.
/// Wired into [`super::float::record_placement`], which hears every placement;
/// later events and floating windows are not the startup correction.
pub fn on_placement(s: &mut Studio, placement: &rune::WindowPlacement, tx: &mut Tx) {
    // The main window carries the key "main"; floating panels carry their panel
    // key. Only the main window gets the startup fit.
    if s.fit.done
        || super::float::Panel::from_window_key(tx.window_key()).is_some()
        || rune::is_headless()
    {
        return;
    }
    if placement.maximized || placement.full_screen {
        // Fits by construction; still clamp the floor so un-maximising or a
        // later manual resize cannot be pinned below an unreachable minimum.
        s.fit.done = true;
        if let Some((_, work)) = placement.logical_work_area() {
            let d = decide((0.0, 0.0), ((0.0, 0.0), work));
            tx.set_window_size_limits(Some(d.min_size), None);
        }
        return;
    }
    let debug = std::env::var_os("RIZZ_FIT_DEBUG").is_some();
    if debug {
        eprintln!(
            "fit: placement pos={:?} content={:?} scale={} max={} fs={} work_area={:?}",
            placement.position,
            placement.content_size,
            placement.scale,
            placement.maximized,
            placement.full_screen,
            placement.work_area,
        );
    }
    let Some(work) = placement.logical_work_area() else {
        // Headless or a platform without work-area reporting: nothing reliable
        // to fit against, and no point re-evaluating every move.
        s.fit.done = true;
        return;
    };
    s.fit.done = true;
    let d = decide(placement.logical_content_size(), work);
    if debug {
        eprintln!(
            "fit: logical content={:?} work={:?} decision={:?}",
            placement.logical_content_size(),
            work,
            d,
        );
    }
    tx.set_window_size_limits(Some(d.min_size), None);
    if let Some(size) = d.resize {
        tx.resize_window_instant(size);
        if d.center {
            tx.center_window();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(w: f32, h: f32) -> ((f64, f64), (f32, f32)) {
        ((0.0, 0.0), (w, h))
    }

    #[test]
    fn ample_monitor_needs_no_resize() {
        let d = decide((1440.0, 900.0), work(2560.0, 1440.0));
        assert_eq!(d.resize, None);
        assert!(!d.center);
        assert_eq!(d.min_size, DESIGN_MIN);
    }

    #[test]
    fn scaled_laptop_shrinks_first_run_size() {
        // 1366x768 at 150%: a 910x512 logical work area. The first-run 1440x900
        // does not fit in either axis and must shrink inside it.
        let d = decide((1440.0, 900.0), work(910.0, 512.0));
        let (w, h) = d.resize.expect("oversized window must resize");
        assert!(w <= 910.0, "width {w} exceeds the work area");
        assert!(h <= 512.0, "height {h} exceeds the work area");
        assert!(d.center);
    }

    #[test]
    fn compact_laptop_work_area_keeps_the_design_floor() {
        // The compact-tier design floor fits a 910x512 logical work area
        // outright: no clamping is needed for the documented small-laptop case.
        let d = decide((910.0, 512.0), work(910.0, 512.0));
        assert_eq!(d.min_size, DESIGN_MIN);
    }

    #[test]
    fn minimum_clamps_below_the_design_floor() {
        // Genuinely tiny work areas — extreme scaling or a ribbon display —
        // still pull the runtime floor down per-axis to what the monitor shows.
        let d = decide((500.0, 300.0), work(500.0, 300.0));
        assert_eq!(d.min_size, (500.0, 300.0));
    }

    #[test]
    fn minimum_clamps_per_axis() {
        // Wide-but-short work area (a rotated or ribbon display): width keeps
        // the design floor, height clamps.
        let d = decide((1100.0, 620.0), work(1920.0, 400.0));
        assert_eq!(d.min_size, (DESIGN_MIN.0, 400.0));
    }

    #[test]
    fn negative_origin_work_area_fits_the_same() {
        // A monitor left of the primary has a negative origin; fitting is about
        // the work-area size, not where the desktop starts.
        let d = decide((1440.0, 900.0), ((-1920.0, 0.0), (910.0, 512.0)));
        assert!(d.resize.is_some());
        assert_eq!(d.min_size, DESIGN_MIN);
    }

    #[test]
    fn restored_oversize_from_larger_monitor_shrinks() {
        // The user last quit on a 1920x1080 desktop monitor; the laptop lid
        // screen now offers far less. The framework keeps the saved size when
        // the position is still visible, so the fit is what recovers it.
        let d = decide((1600.0, 1000.0), work(910.0, 512.0));
        let (w, h) = d.resize.expect("restored oversize must resize");
        assert!(
            w <= 894.0 && h <= 464.0,
            "must fit inside the work area less frame allowance"
        );
    }

    #[test]
    fn exact_fit_does_not_resize() {
        // Content exactly at the fit boundary is fine as it is.
        let d = decide((894.0, 464.0), work(910.0, 512.0));
        assert_eq!(d.resize, None);
    }
}
