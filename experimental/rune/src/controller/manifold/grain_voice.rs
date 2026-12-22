//! One last-note-priority, velocity-gated Manifold cloud. Prepare and drop on
//! a worker; deliver events between render slices at their exact frame edges.
//! A fresh instance reproduces the seeded stream. Upstream reset clears grains
//! but deliberately continues its random sequence, including after panic.
use anyhow::{Result, ensure};
pub mod print;
use manifold_pack_spectral::granulator::{DEFAULTS, Granulator, PARAM_COUNT, set_value};

const BLOCK: usize = 128;
const SILENCE: [f32; BLOCK] = [0.; BLOCK];
const ROOT: u8 = 60;
const PITCH: usize = 3;
const WINDOW: usize = 7;
const ENABLE: usize = 8;

/// Fixed storage for the 128 MIDI keys. Repeated strikes refresh velocity
/// and priority; each positive note-on requires its own matching note-off.
#[derive(Default, Clone, Copy)]
struct Key {
    midi: u8,
    velocity: f32,
    count: u32,
}

pub struct GrainVoice {
    node: Granulator,
    params: [f32; PARAM_COUNT],
    held: [Key; 128],
    keys: usize,
    gain: f32,
    goal: f32,
    remaining: usize,
    attack: usize,
    release: usize,
    smoothing: bool,
}

impl GrainVoice {
    /// Takes ownership of a verified, interleaved LR native crop. Only this
    /// physical slice is readable, even when grain interpolation wraps at EOF.
    pub fn prepare(stereo: Vec<f32>, source_rate: u32, output_rate: u32) -> Result<Self> {
        ensure!(
            (8_000..=192_000).contains(&source_rate) && (8_000..=192_000).contains(&output_rate),
            "Grain rates must be 8–192 kHz"
        );
        let frames = stereo.len() / 2;
        ensure!(
            stereo.len().is_multiple_of(2) && (2..=1_440_000).contains(&frames),
            "Expected 2–1,440,000 native stereo frames"
        );
        // Same nearest-frame conversion as load_stereo. At -24 st the f32
        // read cursor needs quarter-frame precision, including grain travel.
        let converted =
            (frames as f64 * f64::from(output_rate) / f64::from(source_rate)).round() as usize;
        ensure!(
            (4..=(1 << 22) - output_rate as usize / 2).contains(&converted),
            "Grain crop too short or long at output rate"
        );
        ensure!(
            stereo
                .iter()
                .all(|v| v.is_finite() && v.abs() <= f32::MAX / 1024.),
            "Invalid grain samples"
        );
        let mut node = Granulator::new(output_rate as f32, BLOCK, DEFAULTS);
        ensure!(
            node.load_stereo(stereo, source_rate as f32),
            "Could not preload stereo grain crop"
        );
        Ok(Self {
            node,
            params: DEFAULTS,
            held: [Key::default(); 128],
            keys: 0,
            gain: 0.,
            goal: 0.,
            remaining: 0,
            attack: (output_rate as usize * 5).div_ceil(1000),
            release: (output_rate as usize * 80).div_ceil(1000),
            smoothing: false,
        })
    }

    fn pitch(&self) -> f32 {
        let key = if self.keys == 0 {
            ROOT
        } else {
            self.held[self.keys - 1].midi
        };
        (self.params[PITCH] + (f32::from(key) - f32::from(ROOT))).clamp(-24., 24.)
    }

    fn ramp(&mut self, goal: f32, frames: usize) {
        if self.goal != goal {
            self.goal = goal;
            self.remaining = if self.gain == goal { 0 } else { frames };
        }
    }

    pub(crate) fn idle(&self) -> bool {
        self.remaining == 0 && self.gain == 0.
    }

    // A fresh gate latches controls before the first spawn. During legato,
    // already sounding grains keep their pitch, new grains follow the key.
    fn retarget(&mut self) {
        if self.keys == 0 {
            self.ramp(0., self.release);
            return;
        }
        if self.params[ENABLE] < 0.5 {
            self.ramp(0., self.attack);
            return;
        }
        let pitch = self.pitch();
        if self.idle() {
            let mut params = self.params;
            params[PITCH] = pitch;
            self.node.reset_to(params);
            self.smoothing = false;
        } else if self.node.target_parameter(WINDOW as u32) != Some(self.params[WINDOW]) {
            // Envelope mode affects *existing* grains instantly. Switch at
            // zero gain rather than introducing a discontinuity.
            self.ramp(0., self.attack);
            return;
        } else if self.node.target_parameter(PITCH as u32) != Some(pitch) {
            self.node.set_parameter(PITCH as u32, pitch);
            self.smoothing = true;
        }
        self.ramp(self.held[self.keys - 1].velocity, self.attack);
    }

    /// MIDI 60 is unity before pitch trim. Velocity is linear in 0..=1.
    pub fn note_on(&mut self, midi: u8, velocity: f32) {
        if midi > 127 || !velocity.is_finite() || velocity < 0. {
            return;
        }
        if velocity == 0. {
            self.note_off(midi);
            return;
        }
        let mut count = 1;
        if let Some(i) = self.index(midi) {
            count = self.held[i].count.saturating_add(1);
            self.remove(i);
        }
        // The active prefix contains distinct valid MIDI keys only.
        self.held[self.keys] = Key {
            midi,
            velocity: velocity.min(1.),
            count,
        };
        self.keys += 1;
        self.retarget();
    }

    fn index(&self, midi: u8) -> Option<usize> {
        self.held[..self.keys]
            .iter()
            .position(|key| key.midi == midi)
    }

    fn remove(&mut self, i: usize) {
        self.held.copy_within(i + 1..self.keys, i);
        self.keys -= 1;
    }

    pub fn note_off(&mut self, midi: u8) {
        let Some(i) = self.index(midi) else { return };
        self.held[i].count -= 1;
        if self.held[i].count == 0 {
            self.remove(i);
            if i == self.keys {
                self.retarget();
            }
        }
    }

    /// Immediate all-sound-off. Keeps the preloaded source and authored controls.
    pub fn panic(&mut self) {
        self.keys = 0;
        self.gain = 0.;
        self.goal = 0.;
        self.remaining = 0;
        self.node.reset_to(self.params);
        self.smoothing = false;
    }

    /// Pinned spectral pack IDs in physical units: 0 ms, 1 grains/s, 2 position,
    /// 3 pitch trim (semitones), 4 spray, 5 wet mix against silence, 7 window,
    /// 8 enable, 9/10 normalized spawn limits. Freeze (6) only affects live
    /// capture, which this preloaded voice never uses. The pack clamps values.
    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 6 || !set_value(&mut self.params, id, value) {
            return false;
        }
        let index = id as usize;
        if index == WINDOW || index == ENABLE {
            self.retarget();
        } else if !self.idle() {
            let target = if index == PITCH {
                self.pitch()
            } else {
                self.params[index]
            };
            if self.node.target_parameter(id) != Some(target) {
                self.node.set_parameter(id, target);
                self.smoothing |= index < 6;
            }
        }
        true
    }

    /// Overwrite stereo. Unequal lengths fail silent without advancing time.
    /// The kernel waits one density interval before its first grain. Render
    /// another 80 ms after the last note-off to include the release.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        if left.len() != right.len() {
            left.fill(0.);
            right.fill(0.);
            return;
        }
        let mut pos = 0;
        while pos < left.len() {
            if self.idle() {
                left[pos..].fill(0.);
                right[pos..].fill(0.);
                return;
            }
            // Upstream tests its smoothing and dry-bypass thresholds once per
            // process call. After a moving target, use a sample clock for those
            // decisions so preview and print chunk boundaries cannot change PCM.
            let limit = if self.smoothing { 1 } else { BLOCK };
            let mut n = limit.min(left.len() - pos);
            if self.remaining != 0 {
                n = n.min(self.remaining);
            }
            let l = &mut left[pos..pos + n];
            let r = &mut right[pos..pos + n];
            self.node.process_planar([&SILENCE[..n]; 2], [l, r]);
            for (a, b) in l.iter_mut().zip(r) {
                if self.remaining > 0 {
                    self.gain += (self.goal - self.gain) / self.remaining as f32;
                    self.remaining -= 1;
                    if self.remaining == 0 {
                        self.gain = self.goal;
                    }
                }
                // Keep headroom for coincident grains; bound pathological
                // overlap and decouple the envelope from the host block size.
                let sample = |x: f32| {
                    if x.is_finite() {
                        (x * (0.5 * self.gain)).clamp(-1., 1.)
                    } else {
                        0.
                    }
                };
                *a = sample(*a);
                *b = sample(*b);
            }
            pos += n;
            if self.idle() && self.keys != 0 && self.params[ENABLE] >= 0.5 {
                self.retarget(); // completed window-change fade
            }
        }
    }
}

#[cfg(test)]
#[path = "grain_voice/tests.rs"]
mod tests;
