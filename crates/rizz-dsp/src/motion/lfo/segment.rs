//! Signed frame rounding on a live host tempo segment.
use super::{Frame, Segment};

/// For a positive tick denominator D, compare the edge N/D to the musical
/// position at the far half-frame. Keep the original host quarters Q intact:
/// even adjacent Q values can round to the same tick but select different frames.
pub(super) fn reached(
    frame: Frame,
    bpm: f64,
    tick_num: f64,
    tick_den: f64,
    segment: Segment,
) -> bool {
    let delta = i128::from(frame.absolute) - i128::from(segment.frame);
    let odd = 2 * delta + 1;
    let rate = f64::from(frame.sample_rate);
    let a = tick_num * rate;
    let b = segment.music * (960. * rate) * tick_den;
    let c = odd as f64 * (8. * bpm) * tick_den;
    let residual = (a - b) - c;

    // Each term has at most three roundings (including the odd integer cast).
    // With two subtractions, 32 eps times the largest term covers their total
    // absolute error. The unit floor also covers flushed subnormals for these
    // bounded grid denominators. Never classify an uncertain sign as a tie.
    let scale = a.abs().max(b.abs()).max(c.abs()).max(1.);
    if (1.0..=65536.0).contains(&tick_den)
        && residual.is_finite()
        && residual.abs() > (32. * f64::EPSILON) * scale
    {
        return residual < 0.;
    }
    exact(frame, bpm, tick_num, tick_den, segment.music, odd)
}

// A finite binary64 is an integer of at most 53 bits times 2^exp, including
// subnormals. Keep zero in this representation too.
fn parts(value: f64) -> (i128, i32) {
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let mut mantissa = i128::from(bits & ((1 << 52) - 1));
    if exponent != 0 {
        mantissa |= 1 << 52;
    }
    if bits >> 63 != 0 {
        mantissa = -mantissa;
    }
    (mantissa, exponent.max(1) - 1075)
}

// Two finite binary64 factors and the signed frame factor (including 8)
// occupy powers from -2148 through at most 2115. Leave room for carries.
const BITS: usize = 30;
const MASK: i128 = (1 << BITS) - 1;
type Bins = [i128; 144]; // powers -2160..=2159

fn add(bins: &mut Bins, mantissa: i128, exponent: i32, factor: i128) {
    let offset = (exponent + 2160) as usize;
    let shift = offset % BITS;
    let factor = if mantissa < 0 { -factor } else { factor };
    let mut digits = mantissa.abs();
    // At most 106 mantissa bits. Each term contributes at most once per bin:
    // 30 digit bits + 65 factor bits + 29 shift bits leave room for all three
    // terms and the incoming carry in a signed i128.
    for bin in bins.iter_mut().skip(offset / BITS).take(4) {
        *bin += ((digits & MASK) * factor) << shift;
        digits >>= BITS;
    }
}

#[cold]
#[inline(never)]
fn exact(frame: Frame, bpm: f64, num: f64, den: f64, music: f64, odd: i128) -> bool {
    if !num.is_finite() || !den.is_finite() || !music.is_finite() || !bpm.is_finite() {
        return false;
    }
    let (n, ne) = parts(num);
    let (d, de) = parts(den);
    if d <= 0 {
        return false;
    }
    let (q, qe) = parts(music);
    let (b, be) = parts(bpm);
    let rate = i128::from(frame.sample_rate);
    let mut bins = [0; 144];
    add(&mut bins, n, ne, rate);
    add(&mut bins, q * d, qe + de, -960 * rate);
    add(&mut bins, b * d, be + de + 3, -odd);

    // Arithmetic right shift propagates a borrow as a negative carry. A true
    // half-away tie includes the edge only at a negative *absolute* frame.
    let mut carry = 0;
    let mut nonzero = 0;
    for &bin in &bins {
        let sum = bin + carry;
        nonzero |= sum & MASK;
        carry = sum >> BITS;
    }
    carry < 0 || (carry == 0 && nonzero == 0 && frame.absolute < 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(rate: u32, bpm: f64, anchor: i64, music: f64, n: f64, d: f64, expected: i64) {
        let segment = Segment {
            frame: anchor,
            music,
        };
        for (absolute, want) in [(expected - 1, false), (expected, true)] {
            let frame = Frame {
                absolute,
                sample_rate: rate,
            };
            assert_eq!(
                reached(frame, bpm, n, d, segment),
                want,
                "{rate} Hz, {bpm} BPM, {music} quarters at {anchor}, {n}/{d} ticks at {absolute}"
            );
        }
    }

    #[test]
    fn binary64_host_positions_on_both_sides_of_half_frames() {
        // First frames from exact rational evaluation of the binary64 inputs.
        // The first two anchors follow 120 -> 160 and 110 -> 128 BPM changes.
        edge(44100, 160., 22016, 0.9984580498866213, 960., 1., 22041);
        edge(48000, 128., 1024, 0.03911111111111111, 40., 1., 1082);
        edge(48000, 128., 64, 0.002, 120., 1., 2831);
        edge(48000, 128., -4096, 0.0026666666666666666, 120., 1., -1343);
        // Even with an exact anchor tick, the edge is 623.5 - 2^-44 frames.
        edge(48000, 120., 0, 0.47402083333333334, 480., 1., 623);
    }

    #[test]
    fn adjacent_positions_with_identical_rounded_ticks() {
        let q = f64::from_bits(0x3fef_fb64_5a1c_ac08);
        assert_eq!(q * 960., q.next_up() * 960.);
        edge(48000, 120., 24000, q, 960., 1., 24014);
        edge(48000, 120., 24000, q.next_up(), 960., 1., 24013);
    }

    #[test]
    fn step_and_rate_pattern_ratios_agree() {
        for (n, d) in [(40., 3.), (23040., 1728.)] {
            edge(48000, 128., 256, 0.012, n, d, 298);
        }
        for (n, d) in [(960., 7.), (23040., 168.)] {
            edge(44100, 160., 3776, 0.14270597127739984, n, d, 3779);
        }
    }

    #[test]
    fn half_away_uses_absolute_frame_sign() {
        // Relative distances of +937.5 and -937.5 frames respectively.
        edge(48000, 128., 0, 0., 40., 1., 938);
        edge(48000, 128., -1024, 0., 40., 1., -87);
        edge(48000, 128., 1024, 0., -40., 1., 87);
        edge(48000, 128., 0, 0., -40., 1., -938);
    }

    #[test]
    fn exact_path_spans_subnormals_and_overflowing_products() {
        // Even the smallest positive anchor moves the edge below 937.5.
        edge(48000, 128., 0, f64::from_bits(1), 40., 1., 937);
        edge(32768, 128., 0, 0., f64::MAX, f64::MAX, 16);

        // At 16 frames/tick this offset is exactly 2^64 frames. The full
        // i64 frame span is one frame shorter, even though f64 merges them.
        let ticks = (1_u64 << 60) as f64;
        let segment = Segment {
            frame: i64::MIN,
            music: 0.,
        };
        let frame = Frame {
            absolute: i64::MAX,
            sample_rate: 32768,
        };
        assert!(!reached(frame, 128., ticks, 1., segment));
    }
}
