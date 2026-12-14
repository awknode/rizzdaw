//! External detector inputs for built-in devices.

#[cfg(test)]
mod tests {
    use crate::{alloc_guard::assert_no_alloc, create_builtin};
    use rizz_core::{
        BuiltinKind::{Compressor, Gate},
        processor::ParamBlock,
    };

    #[test]
    fn right_key_controls_both_channels() {
        for kind in [Compressor, Gate] {
            let mut device = create_builtin(kind);
            let base = if kind == Compressor { 8 } else { 6 };
            let p = ParamBlock::new(base + 3);
            for (i, d) in device.params().iter().enumerate() {
                p.set(i, d.default);
            }
            p.set(0, -20.);
            p.set(base, 1.);
            let silent = [0.; 4096];
            let loud = [0.5011872; 4096];
            for key in [&silent, &loud] {
                let mut l = [0.75; 4096];
                let mut r = [-0.75; 4096];
                assert_no_alloc(|| {
                    device.process_with_key(&mut l, &mut r, 4096, &p, Some((&silent, key)))
                });
                if kind == Compressor {
                    if key[0] == 0. {
                        assert!(l.iter().all(|v| v.to_bits() == 0.75f32.to_bits()));
                    } else {
                        assert!((20. * (l[4095] / 0.75).log10() + 10.5).abs() < 0.5);
                    }
                } else if key[0] == 0. {
                    assert!(l[4095] < 0.0001);
                } else {
                    assert_eq!(l[4095], 0.75);
                }
                assert!(l.iter().zip(r).all(|(a, b)| *a == -b));
            }
        }
    }
}
