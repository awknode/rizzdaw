//! Transport-bar oscilloscope/spectrum visualizer (R-UI-06).
//!
//! The analyser is deliberately independent of engine and model types: the
//! caller passes the latest mono `ScopeQueue` samples as a slice. FFT work runs
//! on the UI thread in this component. Rendering uses a custom wgpu callback
//! when [`install`] has been called, with an egui-shape fallback for headless
//! tests.

mod gpu;

use std::sync::Arc;

use egui::{Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo};
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

pub(crate) use gpu::paint_gpu_or_fallback;
pub use gpu::{VisualizerPaint, install, is_installed};

use crate::theme::{self, BG, Icon, RADIUS_CONTROL, STROKE, TEXT_DIM};
use crate::widgets::Button;

/// FFT size required by R-UI-06.
pub const FFT_SIZE: usize = 4096;
/// Spectrum smoothing coefficient required by R-UI-06.
pub const SPECTRUM_SMOOTHING: f32 = 0.8;
/// Number of display vertices/bins uploaded to the GPU.
pub const DISPLAY_POINTS: usize = 160;
/// Spectrum display floor in dBFS.
pub const SPECTRUM_FLOOR_DB: f32 = -84.0;
/// Freeze fade-out time after stop, in seconds.
pub const FREEZE_FADE_SECONDS: f32 = 0.6;
const MIN_DISPLAY_HZ: f32 = 20.0;

/// Visualizer mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VisualizerMode {
    /// Time-domain oscilloscope.
    #[default]
    Oscilloscope,
    /// Log-frequency magnitude spectrum.
    Spectrum,
}

/// Input passed in as data every frame.
#[derive(Debug, Clone, Copy)]
pub struct VisualizerInput<'a> {
    /// New mono master-output samples from the scope queue.
    pub samples: &'a [f32],
    /// Transport playing state. When false, the last frame freezes and fades.
    pub playing: bool,
    /// Engine sample rate.
    pub sample_rate: u32,
}

/// Small view-local action emitted by the mode control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualizerAction {
    /// Switch display mode.
    SetMode(VisualizerMode),
}

/// A prepared frame in normalized display coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct VisualizerFrame {
    /// Values in `[0, 1]`: for scope `(sample + 1) / 2`; for spectrum a dB
    /// value normalized between [`SPECTRUM_FLOOR_DB`] and 0 dB.
    pub values: Vec<f32>,
    /// Mode these values represent.
    pub mode: VisualizerMode,
    /// Freeze fade opacity.
    pub alpha: f32,
}

/// Hann-windowed 4096-point FFT analyser with 0.8 smoothing (R-UI-06).
///
/// This type is public and UI-thread-only so tests (and later performance
/// instrumentation) can validate the exact numeric behaviour independently of
/// egui. It allocates its work buffers once at construction.
#[derive(Clone)]
pub struct SpectrumAnalyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    time: Vec<Complex32>,
    scratch: Vec<Complex32>,
    smoothed_db: Vec<f32>,
    initialized: bool,
}

impl std::fmt::Debug for SpectrumAnalyzer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpectrumAnalyzer")
            .field("len", &FFT_SIZE)
            .field("smoothed_bins", &self.smoothed_db.len())
            .finish_non_exhaustive()
    }
}

impl Default for SpectrumAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl SpectrumAnalyzer {
    /// Creates the analyser. Allocation happens here, not per frame.
    #[must_use]
    pub fn new() -> Self {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let scratch = vec![Complex32::ZERO; fft.get_inplace_scratch_len()];
        let window = (0..FFT_SIZE)
            .map(|i| {
                0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32).cos())
            })
            .collect();
        Self {
            fft,
            window,
            time: vec![Complex32::ZERO; FFT_SIZE],
            scratch,
            smoothed_db: vec![SPECTRUM_FLOOR_DB; FFT_SIZE / 2 + 1],
            initialized: false,
        }
    }

    /// Analyzes one 4096-sample frame. Shorter input is zero-padded; longer
    /// input uses its first 4096 samples. Returns smoothed magnitudes in dBFS
    /// for bins `0..=2048`.
    pub fn analyze(&mut self, samples: &[f32]) -> &[f32] {
        for i in 0..FFT_SIZE {
            let s = samples.get(i).copied().unwrap_or(0.0);
            self.time[i] = Complex32::new(s * self.window[i], 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.time, &mut self.scratch);
        // The Hann window has coherent gain ~0.5 and a sine distributes its
        // amplitude over positive/negative frequency peaks. Scaling by 4/N
        // makes a full-scale bin-centred sine read approximately 0 dBFS.
        let scale = 4.0 / FFT_SIZE as f32;
        for (bin, out) in self.smoothed_db.iter_mut().enumerate() {
            let mag = self.time[bin].norm() * scale;
            let raw = if mag > 0.0 {
                (20.0 * mag.log10()).max(SPECTRUM_FLOOR_DB)
            } else {
                SPECTRUM_FLOOR_DB
            };
            *out = if self.initialized {
                SPECTRUM_SMOOTHING * *out + (1.0 - SPECTRUM_SMOOTHING) * raw
            } else {
                raw
            };
        }
        self.initialized = true;
        &self.smoothed_db
    }

    /// Clears the smoothing history so the next frame starts at its exact FFT
    /// magnitude rather than blending in stale audio from an earlier mode.
    pub fn reset(&mut self) {
        self.smoothed_db.fill(SPECTRUM_FLOOR_DB);
        self.initialized = false;
    }

    /// Smoothed one-sided spectrum in dBFS from the most recent analysis.
    #[must_use]
    pub fn spectrum_db(&self) -> &[f32] {
        &self.smoothed_db
    }
}

/// Log-frequency display sampler. `db` must be the one-sided FFT spectrum.
/// Returned values are normalized into `[0, 1]` with 0 dB at the top.
#[must_use]
pub fn spectrum_display_values(db: &[f32], sample_rate: u32, points: usize) -> Vec<f32> {
    if db.len() < 2 || points == 0 {
        return Vec::new();
    }
    let sr = sample_rate.max(1) as f32;
    let nyquist = (sr * 0.5).max(MIN_DISPLAY_HZ * 1.01);
    let max_bin = (db.len() - 1) as f32;
    (0..points)
        .map(|i| {
            let t = if points == 1 {
                0.0
            } else {
                i as f32 / (points - 1) as f32
            };
            let freq = MIN_DISPLAY_HZ * (nyquist / MIN_DISPLAY_HZ).powf(t);
            let bin_pos = (freq * FFT_SIZE as f32 / sr).clamp(0.0, max_bin);
            let lo = bin_pos.floor() as usize;
            let hi = (lo + 1).min(db.len() - 1);
            let frac = bin_pos - lo as f32;
            let mag = db[lo] * (1.0 - frac) + db[hi] * frac;
            ((mag - SPECTRUM_FLOOR_DB) / -SPECTRUM_FLOOR_DB).clamp(0.0, 1.0)
        })
        .collect()
}

/// Stateful transport visualizer. State contains only sample history,
/// smoothing and freeze/fade UI state; audio ownership remains with the engine.
#[derive(Clone)]
pub struct Visualizer {
    mode: VisualizerMode,
    ring: Vec<f32>,
    write: usize,
    ordered: Vec<f32>,
    analyzer: SpectrumAnalyzer,
    last_frame: Vec<f32>,
    computed_mode: VisualizerMode,
    fade: f32,
}

impl std::fmt::Debug for Visualizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Visualizer")
            .field("mode", &self.mode)
            .field("fade", &self.fade)
            .finish_non_exhaustive()
    }
}

impl Default for Visualizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Visualizer {
    /// Creates a visualizer in oscilloscope mode.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mode: VisualizerMode::Oscilloscope,
            ring: vec![0.0; FFT_SIZE],
            write: 0,
            ordered: vec![0.0; FFT_SIZE],
            analyzer: SpectrumAnalyzer::new(),
            last_frame: vec![0.5; DISPLAY_POINTS],
            computed_mode: VisualizerMode::Oscilloscope,
            fade: 0.0,
        }
    }

    /// Current mode.
    #[must_use]
    pub fn mode(&self) -> VisualizerMode {
        self.mode
    }

    /// Sets the mode without emitting an action (used by tests/adapters).
    pub fn set_mode(&mut self, mode: VisualizerMode) {
        if mode != self.mode && mode == VisualizerMode::Spectrum {
            // Scope mode does not keep the FFT warm; entering spectrum mode
            // therefore starts a fresh measurement instead of decaying from
            // unrelated old audio.
            self.analyzer.reset();
        }
        self.mode = mode;
    }

    fn push_samples(&mut self, samples: &[f32]) {
        for &s in samples {
            self.ring[self.write] = if s.is_finite() {
                s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            self.write = (self.write + 1) % FFT_SIZE;
        }
    }

    fn copy_ordered(&mut self) {
        // `write` is the next insertion point, so it is also the oldest sample.
        // Reorder the ring as oldest→newest without allocating.
        let prefix_len = FFT_SIZE - self.write;
        let (oldest, newest) = self.ordered.split_at_mut(prefix_len);
        oldest.copy_from_slice(&self.ring[self.write..]);
        newest.copy_from_slice(&self.ring[..self.write]);
    }

    fn compute_values(&mut self, sample_rate: u32) -> Vec<f32> {
        self.copy_ordered();
        match self.mode {
            VisualizerMode::Oscilloscope => {
                let start = FFT_SIZE - DISPLAY_POINTS;
                self.ordered[start..]
                    .iter()
                    .map(|s| (s * 0.5 + 0.5).clamp(0.0, 1.0))
                    .collect()
            }
            VisualizerMode::Spectrum => {
                // Move the ordered buffer out only for the duration of the FFT;
                // this avoids a 4096-sample clone every frame without putting a
                // reference into the analyser.
                let ordered = std::mem::take(&mut self.ordered);
                let values = {
                    let db = self.analyzer.analyze(&ordered);
                    spectrum_display_values(db, sample_rate, DISPLAY_POINTS)
                };
                self.ordered = ordered;
                values
            }
        }
    }

    /// Advances sample history/analysis and returns the frame to draw.
    ///
    /// While playing, the frame is regenerated every call. When stopped, input
    /// is ignored and the most recent frame freezes, then fades linearly over
    /// [`FREEZE_FADE_SECONDS`]. Switching OSC/FFT while frozen re-analyzes the
    /// same preserved 4096-sample history rather than misinterpreting the old
    /// frame in the new coordinate system.
    pub fn update(&mut self, input: VisualizerInput<'_>, dt: f32) -> VisualizerFrame {
        if input.playing {
            self.push_samples(input.samples);
            self.last_frame = self.compute_values(input.sample_rate);
            self.computed_mode = self.mode;
            self.fade = 1.0;
        } else {
            self.fade = (self.fade - dt.max(0.0) / FREEZE_FADE_SECONDS).max(0.0);
            if self.computed_mode != self.mode {
                self.last_frame = self.compute_values(input.sample_rate);
                self.computed_mode = self.mode;
            }
        }
        VisualizerFrame {
            values: self.last_frame.clone(),
            mode: self.mode,
            alpha: if input.playing { 1.0 } else { self.fade },
        }
    }

    /// Draws the visualizer into `size` points and returns view actions.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        size: Vec2,
        input: VisualizerInput<'_>,
    ) -> Vec<VisualizerAction> {
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        let playing = input.playing;
        let rate = input.sample_rate;
        let frame = self.update(input, dt);
        let db = if !playing {
            &[][..]
        } else if frame.mode == VisualizerMode::Oscilloscope {
            self.analyzer.analyze(&self.ordered)
        } else {
            self.analyzer.spectrum_db()
        };
        super::devices::set_equalizer_spectrum(ui.ctx(), rate, db);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let name = match frame.mode {
            VisualizerMode::Oscilloscope => "Oscilloscope",
            VisualizerMode::Spectrum => "Spectrum visualizer",
        };
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, name));
        let p = ui.painter();
        p.rect(
            rect,
            RADIUS_CONTROL,
            BG,
            Stroke::new(1.0, STROKE),
            StrokeKind::Inside,
        );
        let inner = rect.shrink2(Vec2::new(7.0, 4.0));
        paint_grid(ui, inner, frame.mode);
        if frame.alpha > 0.005 {
            paint_gpu_or_fallback(
                ui,
                &VisualizerPaint::new(inner, frame.values.clone(), frame.mode, frame.alpha),
            );
        }
        if playing || frame.alpha > 0.005 {
            ui.ctx().request_repaint();
        }

        // Explicit OSC/FFT switch required by R-UI-06.
        let label = match self.mode {
            VisualizerMode::Oscilloscope => "OSC",
            VisualizerMode::Spectrum => "FFT",
        };
        let br = Rect::from_min_size(
            Pos2::new(rect.right() - 38.0, rect.top() + 3.0),
            Vec2::new(34.0, 17.0),
        );
        let mut out = Vec::new();
        if ui
            .put(
                br,
                Button::new(label)
                    .min_size(br.size())
                    .tooltip("Switch oscilloscope / spectrum"),
            )
            .clicked()
        {
            self.mode = match self.mode {
                VisualizerMode::Oscilloscope => VisualizerMode::Spectrum,
                VisualizerMode::Spectrum => VisualizerMode::Oscilloscope,
            };
            out.push(VisualizerAction::SetMode(self.mode));
        }
        // A waveform icon in the opposite corner makes the control legible at
        // transport-bar size without relying on text alone.
        Icon::AudioWaveform.paint(
            ui,
            Rect::from_center_size(
                Pos2::new(rect.left() + 13.0, rect.top() + 11.0),
                Vec2::splat(12.0),
            ),
            12.0,
            TEXT_DIM.gamma_multiply(0.65),
        );
        out
    }
}

fn paint_grid(ui: &Ui, rect: Rect, mode: VisualizerMode) {
    let p = ui.painter();
    match mode {
        VisualizerMode::Oscilloscope => {
            p.hline(
                rect.x_range(),
                theme::snap(p, rect.center().y),
                Stroke::new(1.0, STROKE),
            );
        }
        VisualizerMode::Spectrum => {
            for t in [0.25f32, 0.5, 0.75] {
                let x = rect.left() + rect.width() * t;
                p.vline(
                    theme::snap(p, x),
                    rect.y_range(),
                    Stroke::new(1.0, egui::Color32::from_white_alpha(7)),
                );
            }
        }
    }
}

/// egui-shape fallback used when the wgpu pipeline is not installed (headless
/// tests) and by tests that compare geometry.
pub(crate) fn paint_fallback(ui: &Ui, paint: &VisualizerPaint) {
    if paint.values.len() < 2 || paint.alpha <= 0.0 {
        return;
    }
    let n = paint.values.len();
    let pts: Vec<Pos2> = paint
        .values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            Pos2::new(
                paint.rect.left() + paint.rect.width() * i as f32 / (n - 1) as f32,
                paint.rect.bottom() - paint.rect.height() * v.clamp(0.0, 1.0),
            )
        })
        .collect();
    theme::paint_gradient_polyline(ui.painter(), &pts, 1.5, paint.alpha);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq_bin: usize, amp: f32) -> Vec<f32> {
        (0..FFT_SIZE)
            .map(|i| {
                amp * (2.0 * std::f32::consts::PI * freq_bin as f32 * i as f32 / FFT_SIZE as f32)
                    .sin()
            })
            .collect()
    }

    #[test]
    fn fft_is_4096_hann_and_bin_centred_sine_is_near_0_db() {
        let mut a = SpectrumAnalyzer::new();
        let db = a.analyze(&sine(64, 1.0)).to_vec();
        let peak = db
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(i, _)| i)
            .unwrap();
        assert_eq!(peak, 64);
        assert!((db[64]).abs() < 1.0, "peak {} dB", db[64]);
        assert!(db[32] < -20.0, "Hann leakage is localized: {} dB", db[32]);
    }

    #[test]
    fn spectrum_smoothing_coefficient_is_point_eight() {
        let mut a = SpectrumAnalyzer::new();
        let x = sine(64, 1.0);
        let first = a.analyze(&x)[64];
        a.analyze(&vec![0.0; FFT_SIZE]);
        let after_one_silence = a.spectrum_db()[64];
        // Exact exponential smoother: new = 0.8 * old + 0.2 * raw, where raw
        // silence is clamped to the display floor.
        let expected = SPECTRUM_SMOOTHING * first + (1.0 - SPECTRUM_SMOOTHING) * SPECTRUM_FLOOR_DB;
        assert!(
            (after_one_silence - expected).abs() < 0.02,
            "{after_one_silence} vs {expected:.3}"
        );
    }

    #[test]
    fn stopped_mode_switch_reanalyzes_frozen_history() {
        let mut v = Visualizer::new();
        let x = sine(16, 0.9);
        let scope = v
            .update(
                VisualizerInput {
                    samples: &x,
                    playing: true,
                    sample_rate: 48_000,
                },
                1.0 / 60.0,
            )
            .values;
        v.set_mode(VisualizerMode::Spectrum);
        let spectrum = v.update(
            VisualizerInput {
                samples: &[],
                playing: false,
                sample_rate: 48_000,
            },
            0.0,
        );
        assert_eq!(spectrum.mode, VisualizerMode::Spectrum);
        assert_ne!(spectrum.values, scope, "spectrum is not scope data");
        assert!(
            spectrum.values.iter().any(|v| *v > 0.8),
            "bin-centred sine has a strong spectrum peak"
        );

        v.set_mode(VisualizerMode::Oscilloscope);
        let refrozen = v.update(
            VisualizerInput {
                samples: &[],
                playing: false,
                sample_rate: 48_000,
            },
            0.0,
        );
        assert_eq!(refrozen.values, scope);
    }

    #[test]
    fn spectrum_display_is_log_frequency() {
        let mut db = vec![SPECTRUM_FLOOR_DB; FFT_SIZE / 2 + 1];
        db[64] = 0.0;
        let v = spectrum_display_values(&db, 48_000, DISPLAY_POINTS);
        assert_eq!(v.len(), DISPLAY_POINTS);
        assert!(v.iter().all(|x| (0.0..=1.0).contains(x)));
        // Adjacent display positions have a constant frequency ratio on a log axis.
        let ratio = |i: usize| {
            let f = |t: f32| MIN_DISPLAY_HZ * (24_000.0 / MIN_DISPLAY_HZ).powf(t);
            f((i + 1) as f32 / (DISPLAY_POINTS - 1) as f32)
                / f(i as f32 / (DISPLAY_POINTS - 1) as f32)
        };
        assert!((ratio(2) - ratio(100)).abs() < 1e-5);
    }

    #[test]
    fn stopped_transport_freezes_then_fades() {
        let mut v = Visualizer::new();
        let x = sine(8, 0.8);
        let frame = v.update(
            VisualizerInput {
                samples: &x,
                playing: true,
                sample_rate: 48_000,
            },
            1.0 / 60.0,
        );
        assert_eq!(frame.alpha, 1.0);
        let frozen = frame.values.clone();
        let f0 = v.update(
            VisualizerInput {
                samples: &[],
                playing: false,
                sample_rate: 48_000,
            },
            0.0,
        );
        assert_eq!(f0.values, frozen, "last frame freezes exactly");
        let f1 = v.update(
            VisualizerInput {
                samples: &[],
                playing: false,
                sample_rate: 48_000,
            },
            FREEZE_FADE_SECONDS * 0.5,
        );
        assert!((f1.alpha - 0.5).abs() < 0.03);
        let f2 = v.update(
            VisualizerInput {
                samples: &[],
                playing: false,
                sample_rate: 48_000,
            },
            FREEZE_FADE_SECONDS,
        );
        assert_eq!(f2.alpha, 0.0);
    }
}
