//! A single preview stream with a shared clock and click-free A/B switching.
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
};
use std::time::{Duration, Instant};

use super::{Frame, device};

pub(crate) struct Pair {
    pub rate: u32,
    pub a: Vec<Frame>,
    pub b: Vec<Frame>,
}

pub(crate) fn output_rate() -> Result<u32, String> {
    device::output().map(|(_, config)| config.sample_rate())
}

fn require_stereo(channels: u16) -> Result<(), &'static str> {
    if channels < 2 {
        Err("Full-mix A/B requires stereo output")
    } else {
        Ok(())
    }
}

pub(crate) fn stereo_output_rate() -> Result<u32, &'static str> {
    let (_, config) = device::output().map_err(|_| "No preview output")?;
    require_stereo(config.channels())?;
    Ok(config.sample_rate())
}

#[derive(Default)]
struct Control {
    reference: AtomicBool,
    head: AtomicUsize,
}

struct Cursor {
    data: Arc<Pair>,
    control: Arc<Control>,
    index: usize,
    mix: f32,
    step: f32,
    until: Option<Instant>,
    block_left: Option<usize>,
}

impl device::Source for Cursor {
    fn next(&mut self) -> Frame {
        let Some(&a) = self.data.a.get(self.index) else {
            return [0.; 2];
        };
        // Link previews have an absolute lease. Read the monotonic clock
        // once per buffer, independent of UI polling. Also bound the last
        // partial buffer, rather than submitting an entire block at expiry.
        if let Some(until) = self.until {
            let left = self.block_left.get_or_insert_with(|| {
                let remaining = until.saturating_duration_since(Instant::now());
                (remaining.as_secs_f64() * f64::from(self.data.rate)) as usize
            });
            if *left == 0 {
                self.index = self.data.a.len();
                return [0.; 2];
            }
            *left -= 1;
        }
        let b = self.data.b.get(self.index).copied().unwrap_or_default();
        self.index = self.index.saturating_add(1);
        self.mix = if self.control.reference.load(Relaxed) {
            (self.mix + self.step).min(1.)
        } else {
            (self.mix - self.step).max(0.)
        };
        [
            a[0] * (1. - self.mix) + b[0] * self.mix,
            a[1] * (1. - self.mix) + b[1] * self.mix,
        ]
    }

    fn publish(&mut self) {
        self.block_left = None;
        self.control.head.store(self.index, Relaxed);
    }
}

pub(crate) struct Player {
    stream: device::Playing,
    // Retain both allocations on the controller until stream teardown.
    data: Arc<Pair>,
    control: Arc<Control>,
    drain: Option<Instant>,
}

impl Player {
    pub fn start(data: Pair, reference: bool) -> Result<Self, String> {
        Self::open(data, reference, None)
    }

    pub fn start_until(data: Pair, reference: bool, until: Instant) -> Result<Self, String> {
        Self::open(data, reference, Some(until))
    }

    fn open(data: Pair, reference: bool, until: Option<Instant>) -> Result<Self, String> {
        let (output, config) = device::output()?;
        if until.is_some() {
            // The default endpoint can change between measurement and play.
            require_stereo(config.channels())?;
        }
        if data.rate != config.sample_rate() {
            return Err("Output rate changed · try again".into());
        }
        let data = Arc::new(data);
        let control = Arc::new(Control::default());
        control.reference.store(reference, Relaxed);
        let source = Cursor {
            data: data.clone(),
            control: control.clone(),
            index: 0,
            mix: if reference { 1. } else { 0. },
            step: 200. / data.rate as f32,
            until,
            block_left: None,
        };
        let stream = device::speaker(&output, config, source)?;
        if until.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err("Preview expired".into());
        }
        let stream = stream.play()?;
        Ok(Self {
            stream,
            data,
            control,
            drain: None,
        })
    }

    pub fn poll(&mut self, reference: bool) -> Result<Option<f64>, String> {
        self.control.reference.store(reference, Relaxed);
        if let Some(error) = self.stream.fault() {
            return Err(error);
        }
        let head = self.control.head.load(Relaxed);
        if head >= self.data.a.len()
            && self.drain.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(250)
        {
            return Ok(None);
        }
        Ok(Some(head as f64 / f64::from(self.data.rate)))
    }
}

#[test]
fn export_switch_crossfades_on_the_same_clock_without_allocation() {
    let mut cursor = Cursor {
        data: Arc::new(Pair {
            rate: 48000,
            a: vec![[0.; 2]; 4],
            b: vec![[0.; 2], [0.5; 2], [0.75; 2], [1.; 2]],
        }),
        control: Arc::default(),
        index: 0,
        mix: 0.,
        step: 0.5,
        until: None,
        block_left: None,
    };
    let mut out = [0.; 10];
    rizz_engine::alloc_guard::assert_no_alloc(|| {
        device::render(&mut cursor, &mut out[..2], 2);
        cursor.control.reference.store(true, Relaxed);
        device::render(&mut cursor, &mut out[2..], 2);
    });
    assert_eq!(out, [0., 0., 0.25, 0.25, 0.75, 0.75, 1., 1., 0., 0.]);
    assert_eq!(cursor.control.head.load(Relaxed), 4);
}

#[test]
fn leased_comparison_silences_on_expiry_without_a_ui_poll() {
    assert!(require_stereo(1).is_err());
    assert!(require_stereo(2).is_ok());
    let mut cursor = Cursor {
        data: Arc::new(Pair {
            rate: 48000,
            a: vec![[0.5; 2]; 32],
            b: vec![[0.25; 2]; 32],
        }),
        control: Arc::default(),
        index: 0,
        mix: 0.,
        step: 0.5,
        until: Some(Instant::now() + Duration::from_secs(10)),
        block_left: None,
    };
    let mut out = [42.; 8];
    rizz_engine::alloc_guard::assert_no_alloc(|| {
        device::render(&mut cursor, &mut out[..2], 2);
        cursor.until = Some(Instant::now());
        device::render(&mut cursor, &mut out[2..], 2);
    });
    assert_eq!(out, [0.5, 0.5, 0., 0., 0., 0., 0., 0.]);
    assert_eq!(cursor.control.head.load(Relaxed), 32);
}
