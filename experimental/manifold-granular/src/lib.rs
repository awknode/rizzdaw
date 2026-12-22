//! Prepared monophonic source-mode adapter around Manifold's native granulator.
//!
//! The adapter owns note gating, root/pitch validation, deterministic generated
//! source PCM and bounded planar processing. It does not copy the upstream
//! grain DSP: all granulation is performed by `manifold_pack_spectral`'s
//! `Granulator` at the exact pinned revision.

pub use manifold_pack_spectral::granulator::GrainSnapshot;
use manifold_pack_spectral::granulator::{
    DEFAULTS, Granulator, GranulatorBehavior, SharedStereoSource,
};
use std::error::Error;
use std::fmt;

pub const MAX_EVENTS_PER_BLOCK: usize = 64;
pub const ROOT_KEY_CONTROL: u32 = 11;
pub const CONTROL_COUNT: usize = 12;
pub const DEFAULT_SOURCE_SECONDS: f32 = 1.0;
pub const MAX_SOURCE_SECONDS: f32 = 4.0;
pub const DEFAULT_MEMORY_CEILING_BYTES: usize = 12 * 1024 * 1024;
pub const ATTACK_SECONDS: f32 = 0.005;
pub const RELEASE_SECONDS: f32 = 0.080;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlSpec {
    pub id: u32,
    pub key: &'static str,
    pub name: &'static str,
    pub minimum: f32,
    pub maximum: f32,
    pub default: f32,
    pub discrete: bool,
}

pub const CONTROL_SPECS: [ControlSpec; CONTROL_COUNT] = [
    ControlSpec {
        id: 0,
        key: "grainSize",
        name: "Grain size",
        minimum: 1.0,
        maximum: 500.0,
        default: 80.0,
        discrete: false,
    },
    ControlSpec {
        id: 1,
        key: "density",
        name: "Density",
        minimum: 1.0,
        maximum: 100.0,
        default: 20.0,
        discrete: false,
    },
    ControlSpec {
        id: 2,
        key: "position",
        name: "Position",
        minimum: 0.0,
        maximum: 1.0,
        default: 0.5,
        discrete: false,
    },
    ControlSpec {
        id: 3,
        key: "pitch",
        name: "Base pitch offset",
        minimum: -24.0,
        maximum: 24.0,
        default: 0.0,
        discrete: false,
    },
    ControlSpec {
        id: 4,
        key: "spray",
        name: "Spray",
        minimum: 0.0,
        maximum: 1.0,
        default: 0.2,
        discrete: false,
    },
    ControlSpec {
        id: 5,
        key: "wetMix",
        name: "Wet mix",
        minimum: 0.0,
        maximum: 1.0,
        default: 1.0,
        discrete: false,
    },
    ControlSpec {
        id: 6,
        key: "freeze",
        name: "Freeze",
        minimum: 0.0,
        maximum: 1.0,
        default: 0.0,
        discrete: true,
    },
    ControlSpec {
        id: 7,
        key: "envelope",
        name: "Grain envelope",
        minimum: 0.0,
        maximum: 4.0,
        default: 0.0,
        discrete: true,
    },
    ControlSpec {
        id: 8,
        key: "enabled",
        name: "Granulator enable",
        minimum: 0.0,
        maximum: 1.0,
        default: 1.0,
        discrete: true,
    },
    ControlSpec {
        id: 9,
        key: "regionStart",
        name: "Region start",
        minimum: 0.0,
        maximum: 1.0,
        default: 0.0,
        discrete: false,
    },
    ControlSpec {
        id: 10,
        key: "regionEnd",
        name: "Region end",
        minimum: 0.0,
        maximum: 1.0,
        default: 1.0,
        discrete: false,
    },
    ControlSpec {
        id: 11,
        key: "rootKey",
        name: "Root key",
        minimum: 0.0,
        maximum: 127.0,
        default: 60.0,
        discrete: true,
    },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GranularEvent {
    /// Start or monophonically replace the single prepared voice. Velocity is
    /// an adapter-level loudness scale; upstream has no velocity input.
    NoteOn {
        occurrence_id: u64,
        pitch_midi: f32,
        velocity: f32,
    },
    NoteOff {
        occurrence_id: u64,
    },
    ControlChange {
        control_id: u32,
        value: f32,
    },
    Panic,
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedEvent {
    pub sample_offset: u32,
    pub event: GranularEvent,
}

impl TimedEvent {
    pub fn new(sample_offset: u32, event: GranularEvent) -> Self {
        Self {
            sample_offset,
            event,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrepareConfig {
    pub sample_rate: f32,
    pub max_frames: usize,
    pub source_seconds: f32,
    pub memory_ceiling_bytes: usize,
}

impl PrepareConfig {
    pub fn new(sample_rate: f32, max_frames: usize) -> Self {
        Self {
            sample_rate,
            max_frames,
            source_seconds: DEFAULT_SOURCE_SECONDS,
            memory_ceiling_bytes: DEFAULT_MEMORY_CEILING_BYTES,
        }
    }

    pub fn with_source_seconds(mut self, seconds: f32) -> Self {
        self.source_seconds = seconds;
        self
    }

    pub fn with_memory_ceiling_bytes(mut self, bytes: usize) -> Self {
        self.memory_ceiling_bytes = bytes;
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SourcePeakBin {
    pub frame_start: usize,
    pub frame_end: usize,
    pub left_min: f32,
    pub left_max: f32,
    pub right_min: f32,
    pub right_max: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryReport {
    pub ring_frames: usize,
    pub ring_bytes: usize,
    pub stamp_bytes: usize,
    pub source_frames: usize,
    pub source_bytes: usize,
    pub input_silence_bytes: usize,
    pub total_bytes: usize,
    pub ceiling_bytes: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PrepareError {
    InvalidSampleRate,
    InvalidMaxFrames,
    InvalidSourceDuration,
    MemoryCeilingExceeded { required: usize, ceiling: usize },
    SourceRejected,
}

impl fmt::Display for PrepareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl Error for PrepareError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProcessError {
    InvalidBlock,
    TooManyEvents,
    MisorderedEvents,
    EventOutOfRange,
    InvalidPitch,
    PitchOutOfRange,
    InvalidVelocity,
    InvalidControl,
    InvalidControlValue,
    DuplicateOccurrence,
    UnknownOccurrence,
}

impl fmt::Display for ProcessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl Error for ProcessError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GatePhase {
    Attack,
    Sustain,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct VoiceState {
    occurrence_id: u64,
    pitch_midi: f32,
    velocity: f32,
    gain: f32,
    stage: GatePhase,
    stage_progress: u32,
    stage_start_gain: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceSnapshot {
    pub occurrence_id: u64,
    pub pitch_midi: f32,
    pub velocity: f32,
    /// Linear adapter gate level in the inclusive range 0..=1.
    pub gain: f32,
    pub phase: GatePhase,
    /// Integer frames already advanced in the current attack/release phase.
    pub phase_progress_frames: u32,
}

pub struct PreparedGranular {
    kernel: Granulator,
    sample_rate: f32,
    max_frames: usize,
    controls: [f32; CONTROL_COUNT],
    voice: Option<VoiceState>,
    input_left: Vec<f32>,
    input_right: Vec<f32>,
    memory: MemoryReport,
}

impl PreparedGranular {
    pub fn prepare(config: PrepareConfig) -> Result<Self, PrepareError> {
        if !config.sample_rate.is_finite()
            || config.sample_rate < 8_000.0
            || config.sample_rate > 192_000.0
        {
            return Err(PrepareError::InvalidSampleRate);
        }
        if config.max_frames == 0 || config.max_frames > 8192 {
            return Err(PrepareError::InvalidMaxFrames);
        }
        if !config.source_seconds.is_finite()
            || config.source_seconds <= 0.0
            || config.source_seconds > MAX_SOURCE_SECONDS
        {
            return Err(PrepareError::InvalidSourceDuration);
        }
        let memory = memory_report(config);
        if memory.total_bytes > memory.ceiling_bytes {
            return Err(PrepareError::MemoryCeilingExceeded {
                required: memory.total_bytes,
                ceiling: memory.ceiling_bytes,
            });
        }

        let mut kernel = Granulator::new_source_only_unloaded(config.sample_rate, DEFAULTS)
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(RESET_SEED),
                immediate_first_grain: true,
            });
        let generated = generated_stereo(config.sample_rate, memory.source_frames);
        let source = SharedStereoSource::from_interleaved(
            &generated,
            config.sample_rate,
            config.sample_rate,
            memory.source_frames,
        )
        .map_err(|_| PrepareError::SourceRejected)?;
        if kernel.try_install_shared_source(source).is_err() {
            return Err(PrepareError::SourceRejected);
        }
        kernel.set_parameter(8, 0.0);
        Ok(Self {
            kernel,
            sample_rate: config.sample_rate,
            max_frames: config.max_frames,
            controls: CONTROL_SPECS.map(|spec| spec.default),
            voice: None,
            input_left: vec![0.0; config.max_frames],
            input_right: vec![0.0; config.max_frames],
            memory,
        })
    }

    /// Prepare another idle independent voice that shares this voice's
    /// immutable source PCM through an `Arc` clone. This is a worker/off-audio
    /// operation. The new voice copies the current adapter control values but
    /// has independent upstream grain state, independent gate state and its own
    /// preallocated silent input block. It is a memory/voice-scaling primitive,
    /// not a voice allocator or polyphonic note-routing contract.
    pub fn prepare_independent_shared_voice(&self) -> Result<Self, PrepareError> {
        let source = self
            .kernel
            .shared_source()
            .cloned()
            .ok_or(PrepareError::SourceRejected)?;
        let mut kernel = Granulator::new_source_only_unloaded(self.sample_rate, DEFAULTS)
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(RESET_SEED),
                immediate_first_grain: true,
            });
        if kernel.try_install_shared_source(source).is_err() {
            return Err(PrepareError::SourceRejected);
        }
        kernel.set_parameter(8, 0.0);
        let mut voice = Self {
            kernel,
            sample_rate: self.sample_rate,
            max_frames: self.max_frames,
            controls: self.controls,
            voice: None,
            input_left: vec![0.0; self.max_frames],
            input_right: vec![0.0; self.max_frames],
            memory: self.memory,
        };
        for control_id in 0..ROOT_KEY_CONTROL {
            voice.apply_control(control_id, voice.controls[control_id as usize]);
        }
        Ok(voice)
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn max_frames(&self) -> usize {
        self.max_frames
    }

    pub fn memory_report(&self) -> MemoryReport {
        self.memory
    }

    pub fn control_value(&self, control_id: u32) -> Option<f32> {
        self.controls.get(control_id as usize).copied()
    }

    pub fn control_specs() -> &'static [ControlSpec] {
        &CONTROL_SPECS
    }

    pub fn active_occurrence(&self) -> Option<u64> {
        self.voice.map(|voice| voice.occurrence_id)
    }

    /// Immutable interleaved stereo source (`[L0, R0, ...]`) installed in the
    /// upstream kernel. This is read-only generated/reference PCM for worker or
    /// UI preparation; it must never be mutated or used as a second DSP path.
    pub fn source_interleaved(&self) -> Option<&[f32]> {
        self.kernel
            .shared_source()
            .map(manifold_pack_spectral::granulator::SharedStereoSource::as_interleaved)
    }

    /// Fill caller-provided peak bins over the full supplied source. Bin `i`
    /// covers the exact half-open frame range
    /// `floor(i*N/bin_count)..floor((i+1)*N/bin_count)`, so bins are contiguous
    /// and cover the source without overlap. This performs no allocation and is
    /// intended for worker/UI preparation, not per-sample audio rendering.
    pub fn source_peak_bins(&self, out: &mut [SourcePeakBin]) -> usize {
        let Some(samples) = self.source_interleaved() else {
            return 0;
        };
        let frames = samples.len() / 2;
        if frames == 0 || out.is_empty() || out.len() > frames {
            return 0;
        }
        let bins = out.len();
        for (index, bin) in out.iter_mut().enumerate() {
            let start = index * frames / bins;
            let end = (index + 1) * frames / bins;
            let mut left_min = f32::INFINITY;
            let mut left_max = f32::NEG_INFINITY;
            let mut right_min = f32::INFINITY;
            let mut right_max = f32::NEG_INFINITY;
            for frame in start..end {
                let left = samples[frame * 2];
                let right = samples[frame * 2 + 1];
                left_min = left_min.min(left);
                left_max = left_max.max(left);
                right_min = right_min.min(right);
                right_max = right_max.max(right);
            }
            *bin = SourcePeakBin {
                frame_start: start,
                frame_end: end,
                left_min,
                left_max,
                right_min,
                right_max,
            };
        }
        bins
    }

    /// Copy active upstream grain snapshots into caller storage without
    /// allocation. Call only from the render owner; UI exchange/decimation is
    /// host work outside the audio callback.
    pub fn snapshot_active_grains(&self, out: &mut [GrainSnapshot]) -> usize {
        self.kernel.snapshot_active_grains(out)
    }

    /// Retire the shared source explicitly. Call this on a worker/non-audio
    /// thread; the name is part of the ownership contract because dropping the
    /// final Arc on an audio callback is forbidden.
    pub fn retire_on_worker(mut self) {
        let _ = self.kernel.take_shared_source();
    }

    pub fn voice_snapshot(&self) -> Option<VoiceSnapshot> {
        self.voice.map(|voice| VoiceSnapshot {
            occurrence_id: voice.occurrence_id,
            pitch_midi: voice.pitch_midi,
            velocity: voice.velocity,
            gain: voice.gain,
            phase: voice.stage,
            phase_progress_frames: voice.stage_progress,
        })
    }

    pub fn set_control(&mut self, control_id: u32, value: f32) -> bool {
        let mut controls = self.controls;
        let Some(value) = validated_control(&mut controls, control_id, value) else {
            return false;
        };
        if self.combined_pitch_valid(controls) {
            self.controls = controls;
            self.apply_control(control_id, value);
            true
        } else {
            false
        }
    }

    pub fn process_planar(
        &mut self,
        events: &[TimedEvent],
        mut output: [&mut [f32]; 2],
    ) -> Result<(), ProcessError> {
        let frames = output[0].len();
        if frames == 0 || frames > self.max_frames || output[1].len() != frames {
            return Err(ProcessError::InvalidBlock);
        }
        self.validate_events(events, frames)?;

        let [out_l, out_r] = &mut output;
        let mut position = 0usize;
        let mut event_index = 0usize;
        while event_index < events.len() && events[event_index].sample_offset == 0 {
            self.apply_event(events[event_index].event);
            event_index += 1;
        }
        while position < frames {
            let end = if event_index < events.len() {
                events[event_index].sample_offset as usize
            } else {
                frames
            };
            if end > position {
                self.render_segment(position, end, out_l, out_r);
                position = end;
            }
            while event_index < events.len()
                && events[event_index].sample_offset as usize == position
            {
                self.apply_event(events[event_index].event);
                event_index += 1;
            }
        }
        Ok(())
    }

    fn validate_events(&self, events: &[TimedEvent], frames: usize) -> Result<(), ProcessError> {
        if events.len() > MAX_EVENTS_PER_BLOCK {
            return Err(ProcessError::TooManyEvents);
        }
        let mut previous = None;
        let mut controls = self.controls;
        let mut voice = self.voice;
        for timed in events {
            if timed.sample_offset as usize >= frames {
                return Err(ProcessError::EventOutOfRange);
            }
            if let Some(previous) = previous
                && timed.sample_offset < previous
            {
                return Err(ProcessError::MisorderedEvents);
            }
            previous = Some(timed.sample_offset);
            match timed.event {
                GranularEvent::NoteOn {
                    occurrence_id,
                    pitch_midi,
                    velocity,
                } => {
                    if voice.is_some_and(|active| active.occurrence_id == occurrence_id) {
                        return Err(ProcessError::DuplicateOccurrence);
                    }
                    validate_note(controls, pitch_midi, velocity)?;
                    voice = Some(self.attack_voice(
                        occurrence_id,
                        pitch_midi,
                        velocity,
                        voice.map_or(0.0, |old| old.gain),
                    ));
                }
                GranularEvent::NoteOff { occurrence_id } => {
                    let Some(active) = voice else {
                        return Err(ProcessError::UnknownOccurrence);
                    };
                    if active.occurrence_id != occurrence_id {
                        return Err(ProcessError::UnknownOccurrence);
                    }
                    voice = Some(release_voice(active));
                }
                GranularEvent::ControlChange { control_id, value } => {
                    if CONTROL_SPECS.get(control_id as usize).is_none() {
                        return Err(ProcessError::InvalidControl);
                    }
                    validated_control(&mut controls, control_id, value)
                        .ok_or(ProcessError::InvalidControlValue)?;
                    if !self.combined_pitch_valid_for(controls, voice) {
                        return Err(ProcessError::PitchOutOfRange);
                    }
                }
                GranularEvent::Panic | GranularEvent::Reset => {
                    voice = None;
                }
            }
        }
        Ok(())
    }

    fn combined_pitch_valid(&self, controls: [f32; CONTROL_COUNT]) -> bool {
        self.combined_pitch_valid_for(controls, self.voice)
    }

    fn combined_pitch_valid_for(
        &self,
        controls: [f32; CONTROL_COUNT],
        voice: Option<VoiceState>,
    ) -> bool {
        let Some(voice) = voice else {
            return true;
        };
        combined_pitch(controls, voice.pitch_midi).is_some()
    }

    fn apply_event(&mut self, event: GranularEvent) {
        match event {
            GranularEvent::NoteOn {
                occurrence_id,
                pitch_midi,
                velocity,
            } => {
                let gain = self.voice.map_or(0.0, |voice| voice.gain);
                self.voice = Some(self.attack_voice(occurrence_id, pitch_midi, velocity, gain));
                self.kernel.reset_with_seed(occurrence_seed(occurrence_id));
                self.update_kernel_pitch();
                self.sync_kernel_enable();
            }
            GranularEvent::NoteOff { .. } => {
                if let Some(voice) = self.voice {
                    self.voice = Some(release_voice(voice));
                }
            }
            GranularEvent::ControlChange { control_id, value } => {
                if let Some(value) = validated_control(&mut self.controls, control_id, value) {
                    self.apply_control(control_id, value);
                }
            }
            GranularEvent::Panic => {
                self.voice = None;
                self.kernel.set_parameter(8, 0.0);
            }
            GranularEvent::Reset => {
                self.voice = None;
                self.kernel.reset();
                self.kernel.set_parameter(8, 0.0);
                self.update_kernel_pitch();
            }
        }
    }

    fn apply_control(&mut self, control_id: u32, value: f32) {
        match control_id {
            0..=10 if control_id != 3 && control_id != 8 => {
                self.kernel.set_parameter(control_id, value);
            }
            3 => self.update_kernel_pitch(),
            8 => self.sync_kernel_enable(),
            ROOT_KEY_CONTROL => self.update_kernel_pitch(),
            _ => {}
        }
    }

    fn update_kernel_pitch(&mut self) {
        let pitch = self
            .voice
            .and_then(|voice| combined_pitch(self.controls, voice.pitch_midi))
            .unwrap_or(self.controls[3]);
        self.kernel.set_parameter(3, pitch);
    }

    fn sync_kernel_enable(&mut self) {
        let enabled = self.controls[8] >= 0.5 && self.voice.is_some();
        self.kernel
            .set_parameter(8, if enabled { 1.0 } else { 0.0 });
    }

    fn attack_frames(&self) -> u32 {
        (ATTACK_SECONDS * self.sample_rate).round().max(1.0) as u32
    }

    fn release_frames(&self) -> u32 {
        (RELEASE_SECONDS * self.sample_rate).round().max(1.0) as u32
    }

    fn attack_voice(
        &self,
        occurrence_id: u64,
        pitch_midi: f32,
        velocity: f32,
        gain: f32,
    ) -> VoiceState {
        let attack_frames = self.attack_frames();
        let sustained = gain >= 1.0;
        VoiceState {
            occurrence_id,
            pitch_midi,
            velocity,
            gain,
            stage: if sustained {
                GatePhase::Sustain
            } else {
                GatePhase::Attack
            },
            stage_progress: if sustained {
                attack_frames
            } else {
                (gain * attack_frames as f32)
                    .round()
                    .min(attack_frames as f32) as u32
            },
            stage_start_gain: 0.0,
        }
    }

    fn render_segment(&mut self, start: usize, end: usize, out_l: &mut [f32], out_r: &mut [f32]) {
        self.kernel.process_planar(
            [&self.input_left[start..end], &self.input_right[start..end]],
            [&mut out_l[start..end], &mut out_r[start..end]],
        );
        let attack_frames = self.attack_frames();
        let release_frames = self.release_frames();
        for index in start..end {
            let mut scale = 0.0;
            if let Some(mut voice) = self.voice {
                match voice.stage {
                    GatePhase::Attack => {
                        voice.stage_progress = (voice.stage_progress + 1).min(attack_frames);
                        voice.gain = (voice.stage_progress as f32 / attack_frames as f32).min(1.0);
                        if voice.stage_progress >= attack_frames {
                            voice.gain = 1.0;
                            voice.stage = GatePhase::Sustain;
                        }
                    }
                    GatePhase::Sustain => {
                        voice.gain = 1.0;
                    }
                    GatePhase::Release => {
                        voice.stage_progress = (voice.stage_progress + 1).min(release_frames);
                        if voice.stage_progress >= release_frames {
                            voice.gain = 0.0;
                        } else {
                            let remaining = release_frames - voice.stage_progress;
                            voice.gain =
                                voice.stage_start_gain * remaining as f32 / release_frames as f32;
                        }
                    }
                }
                scale = voice.gain * voice.velocity;
                let finished = voice.stage == GatePhase::Release && voice.gain == 0.0;
                if finished {
                    self.voice = None;
                    self.sync_kernel_enable();
                } else {
                    self.voice = Some(voice);
                }
            }
            out_l[index] *= scale;
            out_r[index] *= scale;
        }
    }
}

fn release_voice(mut voice: VoiceState) -> VoiceState {
    voice.stage = GatePhase::Release;
    voice.stage_progress = 0;
    voice.stage_start_gain = voice.gain;
    voice
}

fn validate_note(
    controls: [f32; CONTROL_COUNT],
    pitch_midi: f32,
    velocity: f32,
) -> Result<(), ProcessError> {
    if !pitch_midi.is_finite() || !(0.0..=127.0).contains(&pitch_midi) {
        return Err(ProcessError::InvalidPitch);
    }
    if !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
        return Err(ProcessError::InvalidVelocity);
    }
    if combined_pitch(controls, pitch_midi).is_none() {
        return Err(ProcessError::PitchOutOfRange);
    }
    Ok(())
}

fn combined_pitch(controls: [f32; CONTROL_COUNT], pitch_midi: f32) -> Option<f32> {
    let combined = controls[3] + pitch_midi - controls[ROOT_KEY_CONTROL as usize];
    if combined.is_finite() && (-24.0..=24.0).contains(&combined) {
        Some(combined)
    } else {
        None
    }
}

fn validated_control(
    controls: &mut [f32; CONTROL_COUNT],
    control_id: u32,
    value: f32,
) -> Option<f32> {
    let spec = CONTROL_SPECS.get(control_id as usize)?;
    if !value.is_finite() || value < spec.minimum || value > spec.maximum {
        return None;
    }
    let value = if spec.discrete { value.round() } else { value };
    controls[control_id as usize] = value;
    Some(value)
}

fn memory_report(config: PrepareConfig) -> MemoryReport {
    // UP22 source-only kernels have no capture-ring or stamp-table allocation.
    let ring_frames = 0;
    let ring_bytes = 0;
    let stamp_bytes = 0;
    let source_frames = (config.sample_rate * config.source_seconds).round() as usize;
    let source_bytes = source_frames * 2 * std::mem::size_of::<f32>();
    let input_silence_bytes = config.max_frames * 2 * std::mem::size_of::<f32>();
    let total_bytes = ring_bytes + stamp_bytes + source_bytes + input_silence_bytes;
    MemoryReport {
        ring_frames,
        ring_bytes,
        stamp_bytes,
        source_frames,
        source_bytes,
        input_silence_bytes,
        total_bytes,
        ceiling_bytes: config.memory_ceiling_bytes,
    }
}

const RESET_SEED: u64 = 0x5eed_1234_abcd;
const SEED_MASK: u64 = 0xffff_ffff_ffff;

fn occurrence_seed(occurrence_id: u64) -> u64 {
    let mut z = occurrence_id.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31)) & SEED_MASK
}

fn generated_stereo(sample_rate: f32, frames: usize) -> Vec<f32> {
    let seconds = frames as f32 / sample_rate;
    let cycles = (261.625_58 * seconds).round().max(1.0);
    let fundamental = cycles / seconds;
    let mut stereo = vec![0.0; frames * 2];
    for frame in 0..frames {
        let t = frame as f32 / sample_rate;
        let phase = std::f32::consts::TAU * fundamental * t;
        let left = (phase.sin() * 0.52
            + (phase * 2.0 + 0.31).sin() * 0.27
            + (phase * 3.0 + 0.73).sin() * 0.15)
            * 0.42;
        let right = ((phase + 0.19).sin() * 0.50
            + (phase * 2.0 - 0.41).sin() * 0.24
            + (phase * 4.0 + 0.11).sin() * 0.14)
            * 0.42;
        stereo[frame * 2] = left;
        stereo[frame * 2 + 1] = right;
    }
    stereo
}

#[cfg(test)]
mod tests;
