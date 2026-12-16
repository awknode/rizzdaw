//! T-213 comparison backend. Keep the caller's precision, including inputs
//! to table construction and other work done before the first callback.
//! `q4-experiment` uses the pinned library's defaults. `q4-soft` disables
//! architecture shortcuts for all consumers of the same library instance.
//! Neither feature alone migrates a render call site.

/// Binary32 operations with Rust's scalar method names and argument order.
pub mod single {
    pub use libm::{
        cosf as cos, exp2f as exp2, expf as exp, expm1f as exp_m1, hypotf as hypot,
        log1pf as ln_1p, log2f as log2, log10f as log10, logf as ln, powf, sincosf as sin_cos,
        sinf as sin, tanf as tan,
    };

    /// Evaluate saturation with guard bits before rounding to the sample type.
    /// The direct binary32 kernel rounds some mid-level inputs one step low.
    #[inline]
    pub fn tanh(x: f32) -> f32 {
        libm::tanh(f64::from(x)) as f32
    }
}

/// Binary64 operations. `sin_cos` returns the sine first, as in Rust.
pub mod double {
    pub use libm::{
        cos, exp, exp2, expm1 as exp_m1, hypot, log as ln, log1p as ln_1p, log2, log10, sin,
        sincos as sin_cos,
    };

    /// Away from the primary interval, share one reduction for sin and cos.
    /// Use the double-angle identity only where the divisor is at least one.
    #[inline]
    pub fn tan(x: f64) -> f64 {
        if x.abs() > std::f64::consts::FRAC_PI_4 && x.abs() <= f64::MAX / 2. {
            let (s, c) = sin_cos(2. * x);
            if c >= 0. {
                return s / (1. + c);
            }
        }
        libm::tan(x)
    }

    /// Near zero, add the small correction to x just once. Odd Taylor series
    /// through x^21; coefficients from y' = 1 - y^2, y(0) = 0. At |x| <= 1/4
    /// the first omitted term bounds the truncation error by 5.6e-19.
    #[inline]
    pub fn tanh(x: f64) -> f64 {
        if x.abs() > 0.25 || x == 0. {
            return libm::tanh(x);
        }
        let z = -x * x;
        let mut p = 9.691537956929451e-5;
        for c in [
            0.00023912911424355248,
            0.000590027440945586,
            0.0014558343870513183,
            0.003592128036572481,
            0.008863235529902197,
            0.021869488536155203,
            0.05396825396825397,
            0.13333333333333333,
            1. / 3.,
        ] {
            p = c + z * p;
        }
        x + x * z * p
    }

    /// Octave ratios have an exact binary logarithm of +1 or -1. Avoid the
    /// general power approximation and its rounding error at half octaves.
    #[inline]
    pub fn powf(base: f64, exponent: f64) -> f64 {
        match base {
            2.0 => exp2(exponent),
            0.5 => exp2(-exponent),
            _ => libm::pow(base, exponent),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{double as d, single as s};

    // Independent 90-decimal-digit values rounded to IEEE binary32/binary64.
    // Inputs are exact dyadics. Never bless the output of the backend here.
    #[test]
    fn portable_reference_bits() {
        macro_rules! bits {
            ($op:ident($($x:literal),+), $f:literal, $g:literal) => {
                assert_eq!(s::$op($($x),+).to_bits(), $f, stringify!($op));
                assert_eq!(d::$op($($x),+).to_bits(), $g, stringify!($op));
            };
        }
        bits!(sin(0.5), 0x3ef5_7744, 0x3fde_aee8_744b_05f0);
        bits!(cos(0.5), 0x3f60_a940, 0x3fec_1528_065b_7d50);
        bits!(tan(0.5), 0x3f0b_da7b, 0x3fe1_7b4f_5bf3_474a);
        bits!(exp(0.5), 0x3fd3_094c, 0x3ffa_6129_8e1e_069c);
        bits!(exp2(0.5), 0x3fb5_04f3, 0x3ff6_a09e_667f_3bcd);
        bits!(ln(0.5), 0xbf31_7218, 0xbfe6_2e42_fefa_39ef);
        bits!(log10(0.5), 0xbe9a_209b, 0xbfd3_4413_509f_79ff);
        bits!(powf(0.5, 1.5), 0x3eb5_04f3, 0x3fd6_a09e_667f_3bcd);
        bits!(tanh(0.5), 0x3eec_9a9f, 0x3fdd_9353_d756_8af3);
        bits!(log2(1.5), 0x3f15_c01a, 0x3fe2_b803_473f_7ad1);
        bits!(exp_m1(0.5), 0x3f26_1299, 0x3fe4_c253_1c3c_0d38);
        bits!(ln_1p(0.5), 0x3ecf_991f, 0x3fd9_f323_ecbf_984c);
        bits!(hypot(3.0, 4.0), 0x40a0_0000, 0x4014_0000_0000_0000);
        bits!(powf(2.0, -1.5), 0x3eb5_04f3, 0x3fd6_a09e_667f_3bcd);
        bits!(powf(2.0, 10.5), 0x44b5_04f3, 0x4096_a09e_667f_3bcd);
        bits!(powf(0.5, -3.5), 0x4135_04f3, 0x4026_a09e_667f_3bcd);
        bits!(powf(3.0, 2.5), 0x4179_6a52, 0x402f_2d4a_4563_5640);
        bits!(tanh(-0.5), 0xbeec_9a9f, 0xbfdd_9353_d756_8af3);
        bits!(tanh(0.125), 0x3dfe_acc9, 0x3fbf_d599_2bc4_b835);
        bits!(tanh(-2.5), 0xbf7c_92c1, 0xbfef_9258_260a_71c2);
        bits!(sin(1024.0), 0xbe22_5693, 0xbfc4_4ad2_614e_80ab);
        bits!(cos(1024.0), 0x3f7c_c335, 0x3fef_9866_9d7a_edb8);
        bits!(tan(1024.0), 0xbe24_6adf, 0xbfc4_8d5b_e43a_da02);
        let (sn, cs) = s::sin_cos(0.5);
        assert_eq!((sn.to_bits(), cs.to_bits()), (0x3ef5_7744, 0x3f60_a940));
        let (sn, cs) = d::sin_cos(0.5);
        assert_eq!(
            (sn.to_bits(), cs.to_bits()),
            (0x3fde_aee8_744b_05f0, 0x3fec_1528_065b_7d50)
        );
    }

    #[test]
    fn signed_zero_subnormal_edges_and_saturation() {
        for x in [0.0_f32, -0.0] {
            for value in [s::sin(x), s::tan(x), s::tanh(x), s::exp_m1(x), s::ln_1p(x)] {
                assert_eq!(value.to_bits(), x.to_bits());
            }
        }
        for x in [0.0_f64, -0.0] {
            for value in [d::sin(x), d::tan(x), d::tanh(x), d::exp_m1(x), d::ln_1p(x)] {
                assert_eq!(value.to_bits(), x.to_bits());
            }
        }
        assert_eq!(s::exp2(-149.0).to_bits(), 1);
        assert_eq!(d::exp2(-1074.0).to_bits(), 1);
        assert_eq!(s::tanh(-f32::MAX), -1.0);
        assert_eq!(d::tanh(f64::MAX), 1.0);
    }
}
