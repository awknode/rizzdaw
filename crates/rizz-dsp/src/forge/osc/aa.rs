//! Smooth the junctions between phase segments without adding voice state.
//! The second read continues the opposite segment through the junction,
//! so a change in slope is treated even when the two values already agree.
use super::{Mip, Morph, Tables, Warp};

// Tail of an integrated cubic B-spline, symmetric about the junction.
// At the seam each extension contributes half. Outside the window the
// opposite side contributes nothing, with three continuous derivatives.
fn weight(x: f64) -> f32 {
    let outer = (2. - x).powi(4);
    let inner = (1. - x).max(0.).powi(4);
    ((outer - 4. * inner) / 24.) as f32
}

pub(super) fn sample(
    tables: &Tables,
    phase: f64,
    rate: f64,
    mode: Warp,
    (read, mult): (f64, f64),
    morph: Morph,
    mip: &mut Mip,
) -> f32 {
    let speed = rate.abs();
    let fastest = speed * mult;
    if mult == 1. || fastest >= 0.5 {
        return tables.read_carrier(phase, morph, rate, mip);
    }
    let mut lookup = |x| tables.read(x, morph, rate * mult, mip);
    let mut y = lookup(read);

    // Work in master phase. Negative steps trace the same curve backwards.
    // Keep the nearest seam unique even for very short master periods.
    let mirror = matches!(mode, Warp::MirrorAa);
    let radius = (3. * speed).min(if mirror { 0.25 } else { 0.5 });
    let wrap = phase.min(1. - phase);
    let distance = if mirror {
        wrap.min((phase - 0.5).abs())
    } else {
        wrap
    };
    if distance < radius {
        let other = if !mirror {
            if phase < 0.5 {
                read + mult
            } else {
                read - mult
            }
        } else {
            // Rising slope 1+a, falling slope 1-3a. At a wrap, continue
            // across cycle 1 or 0. At the apex use the other line directly.
            let falling = 4. - 3. * mult;
            if phase < 0.25 {
                2. - mult + falling * phase
            } else if phase < 0.5 {
                mult * 0.5 + falling * (phase - 0.5)
            } else if phase < 0.75 {
                mult * phase
            } else {
                mult * (phase - 1.)
            }
        };
        y += weight(2. * distance / radius) * (lookup(other) - y);
    }

    // Even the least bright mip retains its fundamental. Give the pitch
    // back to the unwarped master before that fundamental folds back.
    if fastest > 0.4 {
        let t = ((fastest - 0.4) * 10.) as f32;
        // The dry read has a different rate. Keep the lane's warped mip hot.
        let dry = tables.read_carrier(phase, morph, rate, &mut Mip::default());
        y += t * t * (3. - 2. * t) * (dry - y);
    }
    y
}
