//! Block-start project time, independent of the CLAP steady sample counter.

use clack_host::events::event_types::{TransportEvent, TransportFlags};
use clack_host::utils::{BeatTime, SecondsTime};
use rizz_core::{ConstantTempoMap, TimeMap};
use vst3::Steinberg::Vst::{ProcessContext, ProcessContext_::StatesAndFlags_ as flags};

/// The engine splits calls at transport discontinuities. A copied snapshot
/// stays local to one call and never outlives the active plan's timing.
#[derive(Debug, Clone, Copy)]
pub struct PluginTransport {
    rate: f64,
    tempo: f64,
    position: i64,
    playing: bool,
    cycle: Option<(i64, i64)>,
}

impl PluginTransport {
    /// Sample coordinates, with an exclusive cycle end. Only supply a cycle
    /// when looping is enabled. Stopped time is the stationary edit cursor.
    #[must_use]
    pub fn new(
        map: &ConstantTempoMap,
        position: i64,
        playing: bool,
        cycle: Option<(i64, i64)>,
    ) -> Self {
        Self {
            rate: f64::from(map.sample_rate()),
            tempo: map.tempo().get(),
            position,
            playing,
            cycle: cycle.filter(|&(a, b)| a >= 0 && b > a),
        }
    }

    /// Clock at an automation sub-block inside the same transport segment.
    #[must_use]
    pub fn offset(mut self, frames: usize) -> Self {
        if self.playing {
            self.position = self.position.saturating_add_unsigned(frames as u64);
        }
        self
    }

    // Fractional quarter notes: quantizing through integer ticks would move
    // events by up to half a tick and introduce jitter at every block.
    fn beats(self, sample: i64) -> f64 {
        sample as f64 * self.tempo / (60.0 * self.rate)
    }

    pub(crate) fn ppq(self) -> f64 {
        self.beats(self.position)
    }

    pub(crate) fn clap(self) -> TransportEvent {
        let (start, end) = self.cycle.unwrap_or_default();
        let seconds = |s: i64| s as f64 / self.rate;
        let mut flags = TransportFlags::HAS_TEMPO | TransportFlags::HAS_TIME_SIGNATURE;
        flags.set(TransportFlags::IS_PLAYING, self.playing);
        flags.set(TransportFlags::IS_LOOP_ACTIVE, self.cycle.is_some());
        // Do not advertise saturated fixed-point coordinates as valid.
        let fits = |x: f64| x.abs() < (1u64 << 32) as f64;
        flags.set(
            TransportFlags::HAS_BEATS_TIMELINE,
            fits(self.ppq()) && fits(self.beats(end)),
        );
        flags.set(
            TransportFlags::HAS_SECONDS_TIMELINE,
            fits(seconds(self.position)) && fits(seconds(end)),
        );
        let bar = (self.ppq() / 4.0).floor();
        TransportEvent {
            header: Default::default(),
            flags,
            song_pos_beats: BeatTime::from_float(self.ppq()),
            song_pos_seconds: SecondsTime::from_float(seconds(self.position)),
            tempo: self.tempo,
            tempo_inc: 0.0,
            loop_start_beats: BeatTime::from_float(self.beats(start)),
            loop_end_beats: BeatTime::from_float(self.beats(end)),
            loop_start_seconds: SecondsTime::from_float(seconds(start)),
            loop_end_seconds: SecondsTime::from_float(seconds(end)),
            bar_start: BeatTime::from_float(bar * 4.0),
            bar_number: bar as i32,
            time_signature_numerator: 4,
            time_signature_denominator: 4,
        }
    }

    pub(crate) fn vst(self) -> ProcessContext {
        let mut state = flags::kTempoValid
            | flags::kProjectTimeMusicValid
            | flags::kTimeSigValid
            | flags::kBarPositionValid;
        if self.playing {
            state |= flags::kPlaying;
        }
        if self.cycle.is_some() {
            state |= flags::kCycleActive | flags::kCycleValid;
        }
        let (start, end) = self.cycle.unwrap_or_default();
        ProcessContext {
            #[allow(clippy::unnecessary_cast)] // SDK enums are i32 on Windows
            state: state as u32,
            sampleRate: self.rate,
            projectTimeSamples: self.position,
            projectTimeMusic: self.ppq(),
            barPositionMusic: (self.ppq() / 4.0).floor() * 4.0,
            cycleStartMusic: self.beats(start),
            cycleEndMusic: self.beats(end),
            tempo: self.tempo,
            timeSigNumerator: 4,
            timeSigDenominator: 4,
            // SAFETY: remaining fields contain only numbers; validity flags
            // for unsupported clock, chord, SMPTE and system time are clear.
            ..unsafe { std::mem::zeroed() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_loop_stopped_and_unrepresentable_positions() {
        let map = ConstantTempoMap::new(rizz_core::TempoBpm::new(90.).unwrap(), 44100).unwrap();
        let t = PluginTransport::new(&map, 132300, true, Some((117600, 235200))).clap();
        let available = TransportFlags::HAS_TIME_SIGNATURE
            | TransportFlags::HAS_TEMPO
            | TransportFlags::HAS_BEATS_TIMELINE
            | TransportFlags::HAS_SECONDS_TIMELINE;
        assert_eq!(
            t.flags,
            available | TransportFlags::IS_PLAYING | TransportFlags::IS_LOOP_ACTIVE
        );
        assert_eq!((t.tempo, t.tempo_inc), (90., 0.));
        assert_eq!(
            (t.time_signature_numerator, t.time_signature_denominator),
            (4, 4)
        );
        assert_eq!(
            (t.song_pos_beats.to_float(), t.song_pos_seconds.to_float()),
            (4.5, 3.)
        );
        assert_eq!((t.bar_number, t.bar_start.to_float()), (1, 4.));
        assert_eq!(
            (t.loop_start_beats.to_float(), t.loop_end_beats.to_float()),
            (4., 8.)
        );
        assert!((t.loop_end_seconds.to_float() - 16. / 3.).abs() < 1e-9);
        let stopped = PluginTransport::new(&map, 44100, false, Some((12, 12)))
            .offset(8192)
            .clap();
        assert_eq!(stopped.flags, available);
        assert_eq!(stopped.song_pos_seconds.to_float(), 1.);
        let far = PluginTransport::new(&map, i64::MAX, true, None)
            .offset(128)
            .clap();
        assert!(
            !far.flags.intersects(
                TransportFlags::HAS_BEATS_TIMELINE | TransportFlags::HAS_SECONDS_TIMELINE
            )
        );
    }
}
