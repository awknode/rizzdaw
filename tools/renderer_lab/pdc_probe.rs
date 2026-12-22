// Append as a cfg(test) child of manifold-core/src/graph/mod.rs in a disposable copy.
#[cfg(test)]
mod downstream_delay_probe {
    use super::DelayAligner;

    fn transition(channels: usize, packed: bool) {
        let mut old = DelayAligner::new(channels, 257, 512);
        let mut next = DelayAligner::new(channels, 257, 512);
        let mut start = 0;
        for count in [127, 31, 1, 128, 12, 256] {
            if start == 159 {
                assert!(next.transfer_state_from(&mut old));
            }
            let current = if start < 159 { &mut old } else { &mut next };
            let lag = if start < 299 { 257 } else { 0 };
            current.set_delay(lag);
            let stride = if packed { count } else { 512 };
            let signal = |ch: usize, t: usize| (1 + ch * 1024 + t) as f32;
            let mut input = vec![f32::NAN; channels * stride];
            for ch in 0..channels {
                for t in 0..count {
                    input[ch * stride + t] = signal(ch, start + t);
                }
            }
            current.process_planar(&input, stride, stride, count);
            for ch in 0..channels {
                let output = if packed {
                    &current.output_packed(count)[ch * count..(ch + 1) * count]
                } else {
                    current.output(ch, count)
                };
                for (t, sample) in output.iter().enumerate() {
                    let at = start + t;
                    let expected = if at < lag { 0.0 } else { signal(ch, at - lag) };
                    assert_eq!(*sample, expected, "channel {ch}, frame {at}, delay {lag}");
                }
            }
            start += count;
        }
    }

    #[test]
    fn stereo_history_then_zero() {
        transition(2, false);
    }
    #[test]
    fn foa_history_then_zero() {
        transition(4, true);
    }

    #[test]
    fn exact_payload_and_overflow() {
        for channels in [2, 4] {
            assert_eq!(
                DelayAligner::required_bytes(channels, 257, 512),
                Some(channels * 770 * 4)
            );
            assert_eq!(
                DelayAligner::required_bytes(channels, usize::MAX, 512),
                None
            );
            assert_eq!(
                DelayAligner::required_bytes(channels, 257, usize::MAX),
                None
            );
        }
    }
}
