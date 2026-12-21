//! Worker-only measurement of a selection. Read the same linked preview
//! curve the listener gets or the unmodified prints, without retaining PCM.
use super::*;

enum Signal {
    Raw,
    Preview,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Level {
    peak: f32,
    // Selection-relative, earliest in playback order. Silence has no peak.
    first: Option<usize>,
    rms: f64,
}

impl Crop<'_> {
    fn levels(
        &self,
        selection: Range<usize>,
        signal: Signal,
        mut proceed: impl FnMut() -> bool,
    ) -> Result<[Level; 2], &'static str> {
        if selection.is_empty() || selection.end > self.frames {
            return Err("Select frames inside the crop");
        }
        const BLOCK: usize = 1024;
        let mut scratch = [[0.; BLOCK]; 2];
        let mut levels = [Level::default(); 2];
        let frames = selection.len();
        for at in (0..frames).step_by(BLOCK) {
            if !proceed() {
                return Err("Measurement cancelled");
            }
            let n = BLOCK.min(frames - at);
            let [l, r] = &mut scratch;
            match signal {
                Signal::Raw => self.read(selection.start + at, &mut l[..n], &mut r[..n])?,
                Signal::Preview => {
                    self.audition_range(selection.clone(), at, &mut l[..n], &mut r[..n])?
                }
            };
            for (level, plane) in levels.iter_mut().zip(&scratch) {
                for (i, &v) in plane[..n].iter().enumerate() {
                    if v.abs() > level.peak {
                        level.peak = v.abs();
                        level.first = Some(at + i);
                    }
                    level.rms += f64::from(v) * f64::from(v);
                }
            }
        }
        if !proceed() {
            return Err("Measurement cancelled");
        }
        for level in &mut levels {
            level.rms = (level.rms / frames as f64).sqrt();
        }
        Ok(levels)
    }
}

#[test]
fn beatcut_mailbox_crop_meter_uses_playback_order_and_exact_partial_blocks() {
    let mut mono = vec![0.; 1950];
    mono[1800] = -0.75;
    mono[1024] = 0.5;
    mono[248] = 0.75;
    let source = DecodedBuffer::new(vec![mono], 48_000).unwrap();
    let settings = Transform {
        reverse: true,
        ..Default::default()
    };
    let owner =
        Mailbox::prepare_while(&source, 0..2049, 2049, &settings, 80_000, &mut |_| true).unwrap();
    let crop = owner.crop(&owner.cursor, 0..1).unwrap();
    assert_eq!(
        crop.levels(0..99, Signal::Raw, || true),
        Ok([Level::default(); 2])
    );
    // Trim 128 frames off each end. Both outside impulses land halfway
    // through the 240-frame taper, leaving the middle impulse strongest.
    let measure = |signal| crop.levels(128..1921, signal, || true).unwrap();
    let raw = measure(Signal::Raw);
    assert_eq!(
        raw,
        [Level {
            peak: 0.75,
            first: Some(120),
            rms: (1.375_f64 / 1793.).sqrt()
        }; 2]
    );
    assert_eq!(
        measure(Signal::Preview),
        [Level {
            peak: 0.5,
            first: Some(896),
            rms: (0.53125_f64 / 1793.).sqrt()
        }; 2]
    );
    for stop in 1..=4 {
        let mut polls = 0;
        let result = crop.levels(0..2049, Signal::Preview, || {
            polls += 1;
            polls != stop
        });
        assert_eq!(result, Err("Measurement cancelled"));
        assert_eq!(polls, stop);
    }
    assert_eq!(measure(Signal::Raw), raw);
}

#[test]
fn beatcut_mailbox_crop_meter_excludes_neighbors_and_keeps_distinct_stereo_peaks() {
    let mut l = vec![0.; 2048];
    let mut r = l.clone();
    l[9] = 1.;
    l[1010] = -0.5;
    r[1034] = 0.25;
    r[1099] = 0.25;
    r[1100] = 1.;
    let source = DecodedBuffer::new(vec![l, r], 48_000).unwrap();
    let settings = Transform {
        markers: vec![Marker {
            source: 500,
            destination: 500,
        }],
        ..Default::default()
    };
    let owner =
        Mailbox::prepare_while(&source, 0..2048, 2048, &settings, 80_000, &mut |_| true).unwrap();
    let crop = owner.crop(&owner.cursor, 0..2).unwrap();
    let [left, right] = crop.levels(10..1100, Signal::Raw, || true).unwrap();
    assert_eq!((left.peak, left.first), (0.5, Some(1000)));
    assert_eq!((right.peak, right.first), (0.25, Some(1024)));
    assert_eq!(right.rms, (0.125_f64 / 1090.).sqrt());
    assert!(crop.levels(1..1, Signal::Preview, || true).is_err());
    assert!(crop.levels(0..2049, Signal::Raw, || true).is_err());
}
