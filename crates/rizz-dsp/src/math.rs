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
        sinf as sin, tanf as tan, tanhf as tanh,
    };
}

/// Binary64 operations. `sin_cos` returns the sine first, as in Rust.
pub mod double {
    pub use libm::{
        cos, exp, exp2, expm1 as exp_m1, hypot, log as ln, log1p as ln_1p, log2, log10,
        pow as powf, sin, sincos as sin_cos, tan, tanh,
    };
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
