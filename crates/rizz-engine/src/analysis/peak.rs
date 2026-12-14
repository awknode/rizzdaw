//! Shared offline estimator for mastering and listening reports.

/// Estimate the peak in dBTP from the measured linear sample peak plus three
/// normalized 24-tap Hann-sinc interpolation phases. Zero extend both ends.
/// Returns `None` on silence. The caller may cancel between chunks.
///
/// # Errors
/// Propagates the cancellation callback's error.
pub fn true_peak_estimate<S: Copy + Into<f64>, E>(
    samples: &[[S; 2]],
    mut max: f64,
    mut check: impl FnMut() -> Result<(), E>,
) -> Result<Option<f64>, E> {
    const N: usize = 24;
    let phases = [0.25, 0.5, 0.75].map(|offset| {
        let w: [f64; N] = std::array::from_fn(|i| {
            let x = std::f64::consts::PI * (i as f64 - (N / 2 - 1) as f64 - offset);
            x.sin() / x * (0.5 + 0.5 * (x / (N / 2) as f64).cos())
        });
        let sum = w.iter().sum::<f64>();
        w.map(|v| v / sum)
    });
    let mut block = Vec::with_capacity(8192 + 2 * N);
    block.resize(N - 1, [0.; 2]);
    for (i, chunk) in samples.chunks(8192).enumerate() {
        check()?;
        block.extend(chunk.iter().map(|&[a, b]| [a.into(), b.into()]));
        if (i + 1) * 8192 >= samples.len() {
            block.resize(block.len() + N - 1, [0.; 2]);
        }
        for window in block.windows(N) {
            for phase in &phases {
                let (mut l, mut r) = (0_f64, 0_f64);
                for (&[a, b], &k) in window.iter().zip(phase) {
                    l += a * k;
                    r += b * k;
                }
                max = max.max(l.abs()).max(r.abs());
            }
        }
        let tail = block.len() - (N - 1);
        block.copy_within(tail.., 0);
        block.truncate(N - 1);
    }
    Ok((max > 0.).then(|| 20. * max.log10()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_channel_intersample_peak_survives_chunk_boundary() {
        let estimate = |x: &[[f64; 2]]| true_peak_estimate(x, 0., || Ok::<_, ()>(())).unwrap();
        let mut x = vec![[0.; 2]; 8300];
        assert_eq!(estimate(&x), None);
        x[8191][1] = 0.9;
        x[8192][1] = 0.9;
        let db = estimate(&x).unwrap();
        assert!(db > 1.0 && db < 1.3);
        assert_eq!(Some(db), estimate(&x[8170..8210]));
        let mut calls = 0;
        let result = true_peak_estimate(&x, 0.9, || {
            calls += 1;
            if calls == 2 { Err("cancelled") } else { Ok(()) }
        });
        assert_eq!(result, Err("cancelled"));
    }
}
