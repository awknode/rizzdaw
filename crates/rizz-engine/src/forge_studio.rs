//! Single-owner live Forge instrument for Studio.
//!
//! Prepare a replacement on a worker. Transfer ownership to the audio lane at
//! a block boundary and send the old instrument back for **off-thread drop**.
//! If retirement has no room, defer the swap. No shared renderer, lock, or
//! unsafe generation access is needed. This is independent of score playback.
//!
//! Bridge UI/MIDI via a bounded queue of copyable [`Event`]s. Pass a sorted
//! slice to [`StudioInstrument::process`] every callback, including empty
//! slices through releases. Split large callbacks into prepared-size chunks,
//! rebasing event offsets; mix the returned planar scratch into the monitor.
//! If the producer loses an event, signal overflow out of band (e.g. atomic
//! flag), discard stale queued events and call [`StudioInstrument::panic`]
//! on the audio lane. Never rely on enqueueing a final key-up in a full queue.

use crate::{
    forge_live::{
        AdapterEvent, BEND, ControlHook, ForgeLiveError, PRESSURE, RenderState, SUSTAIN, WHEEL,
        patch_parameters, push_adapter,
    },
    forge_node::{ForgeNode, Hooks, lanes::RackInputs},
    forge_patch::RecipeBanks,
    music_rack::MusicRack,
    rack::macro_lanes,
};
use rizz_core::{ConstantTempoMap, NativeInstrumentSlot, TempoBpm, Track};

pub const MAX_FRAMES: usize = 4096;
pub const MAX_EVENTS: usize = crate::forge_live::MAX_HOST_EVENTS;

/// `sample` is a zero-based offset in this block. Match key-up by channel
/// (0..16), pitch (0..128) **and** nonnegative ID. Give overlapping presses
/// distinct IDs; reuse of a still-held ID retriggers that key. For an input
/// without IDs use a constant ID per source. Zero velocity means key-up.
/// Sustain and performance sources are instrument-wide, as in Forge live.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    NoteOn {
        sample: u32,
        channel: u8,
        pitch: u8,
        note_id: i32,
        velocity: f32,
    },
    NoteOff {
        sample: u32,
        channel: u8,
        pitch: u8,
        note_id: i32,
    },
    Sustain {
        sample: u32,
        on: bool,
    },
    /// Unit-range pressure, available to the patch matrix.
    Pressure {
        sample: u32,
        value: f32,
    },
    /// Unit-range modulation wheel.
    Wheel {
        sample: u32,
        value: f32,
    },
    /// Bipolar -1..=1, corresponding to ±2 semitones.
    Bend {
        sample: u32,
        value: f32,
    },
    /// Key-up for all held notes, respecting the pedal.
    AllNotesOff {
        sample: u32,
    },
    /// Clear voices, pedal and performance controls with the node's 1 ms fade.
    Panic {
        sample: u32,
    },
}

impl Event {
    pub fn sample(self) -> u32 {
        match self {
            Self::NoteOn { sample, .. }
            | Self::NoteOff { sample, .. }
            | Self::Sustain { sample, .. }
            | Self::Pressure { sample, .. }
            | Self::Wheel { sample, .. }
            | Self::Bend { sample, .. }
            | Self::AllNotesOff { sample }
            | Self::Panic { sample } => sample,
        }
    }

    fn valid(self) -> bool {
        let key = |channel, pitch, id| channel < 16 && pitch < 128 && id >= 0;
        match self {
            Self::NoteOn {
                channel,
                pitch,
                note_id,
                velocity,
                ..
            } => key(channel, pitch, note_id) && (0.0..=1.0).contains(&velocity),
            Self::NoteOff {
                channel,
                pitch,
                note_id,
                ..
            } => key(channel, pitch, note_id),
            Self::Pressure { value, .. } | Self::Wheel { value, .. } => {
                (0.0..=1.0).contains(&value)
            }
            Self::Bend { value, .. } => (-1.0..=1.0).contains(&value),
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessError {
    InvalidBlock,
    InvalidEvent,
    Overflow,
}

/// Move this small handle, never clone or share its render state.
pub struct StudioInstrument {
    render: Box<RenderState>,
    rack_bases: bool,
}

// The score node owns the exact plain bases (including logarithmic ranges).
// A full host ControlHook would overwrite all seven with patch parameters.
struct PerformanceOnly([f32; 3]);

impl Hooks for PerformanceOnly {
    fn performance(&mut self) -> [f32; 3] {
        self.0
    }
}

fn manual_rack(track: &Track) -> Result<Option<RackInputs>, String> {
    // Keep the same neutral instrument-chain constraint as BoundSource::live_midi.
    // RackInputs also validates the mappings, stages and direct lane conflicts.
    let Some(rack) = MusicRack::read(track)? else {
        return RackInputs::read(track);
    };
    if rack.bypass {
        return RackInputs::read(track).map(|_| None);
    }
    let [chain] = rack.chains.as_slice() else {
        return Err("Layered racks cannot drive Forge MIDI".into());
    };
    if chain.mute
        || chain.gain_db != 0.
        || chain.pan != 0.
        || chain.keys != [0, 127]
        || chain.velocities != [1, 127]
        || chain.transpose != 0
        || chain.swing != 0.
    {
        return Err("Expected a neutral Forge macro rack".into());
    }
    // With no macro lanes the canonical rack compiler uses each manual value
    // as a constant. Project onto a worker-local copy only when necessary.
    if macro_lanes::Lanes::read(track)?.lanes.is_empty() {
        return RackInputs::read(track);
    }
    let fields = macro_lanes::Lanes::default().apply(track)?;
    RackInputs::read(&track.clone().with_passthrough(fields))
}

impl StudioInstrument {
    /// Worker only. Bind expanded v1 JSON, build tables, and allocate all
    /// storage before publication. The initial clock runs at the default BPM.
    pub fn prepare(
        patch_json: &str,
        sample_rate: u32,
        max_frames: usize,
    ) -> Result<Self, ForgeLiveError> {
        Self::prepare_with_rack(patch_json, None, sample_rate, max_frames)
    }

    /// Worker only. Snapshot the enabled native instrument and the manual
    /// Forge rack bases. No score, automation playback or track FX are run.
    pub fn prepare_for_track(
        track: &Track,
        sample_rate: u32,
        max_frames: usize,
    ) -> Result<Self, ForgeLiveError> {
        let slot = track
            .native_instrument()
            .filter(|slot| {
                slot.enabled && slot.patch_json.len() <= NativeInstrumentSlot::MAX_PATCH_BYTES
            })
            .ok_or(ForgeLiveError::InvalidPatch)?;
        let rack = manual_rack(track).map_err(|_| ForgeLiveError::InvalidPatch)?;
        Self::prepare_with_rack(&slot.patch_json, rack, sample_rate, max_frames)
    }

    fn prepare_with_rack(
        patch_json: &str,
        rack: Option<RackInputs>,
        sample_rate: u32,
        max_frames: usize,
    ) -> Result<Self, ForgeLiveError> {
        if !(1..=MAX_FRAMES).contains(&max_frames) {
            return Err(ForgeLiveError::InvalidPatch);
        }
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, sample_rate)
            .map_err(|_| ForgeLiveError::InvalidPatch)?;
        let mut patch = RecipeBanks::default()
            .bind(patch_json)
            .map_err(|_| ForgeLiveError::InvalidPatch)?;
        let rack_bases = rack.is_some();
        patch.rack = rack;
        let node = ForgeNode::prepare(map, patch, &[]).map_err(|_| ForgeLiveError::InvalidPatch)?;
        let mut render = Box::new(RenderState::prepared(node, max_frames));
        render.automation.initial = patch_parameters(patch_json);
        Ok(Self { render, rack_bases })
    }

    /// Optional project clock anchor for the next sample. Live voices survive
    /// jumps. Without anchors the instrument free-runs, including when stopped.
    pub fn set_transport(&mut self, bpm: f64, sample: i64, quarter_notes: f64) {
        if TempoBpm::new(bpm).is_ok()
            && quarter_notes.is_finite()
            && let Some(node) = &mut self.render.node
        {
            node.set_live_transport(bpm, sample, quarter_notes);
            self.render.frame = sample;
        }
    }

    /// Release even pedal-held keys at the next sample, keeping envelope tails.
    pub fn release_all(&mut self) {
        let render = &mut *self.render;
        render.adapter_events.clear();
        push_adapter(
            render,
            AdapterEvent::Sustain {
                sample: 0,
                on: false,
            },
        );
        push_adapter(render, AdapterEvent::AllNotesOff { sample: 0 });
        render.merge_and_convert(1);
        render.apply_merged_live_events();
        render.adapter_events.clear();
        render.automation.initial[SUSTAIN] = 0.;
    }

    /// Audio-side emergency stop (also suitable for focus loss or queue loss).
    /// Continue processing for the canonical 1 ms transition to silence.
    pub fn panic(&mut self) {
        let render = &mut *self.render;
        render.adapter_events.clear();
        render.live_events.clear();
        render.lanes.clear();
        render.lanes.sustain = false;
        render.automation.initial[SUSTAIN] = 0.;
        render.automation.initial[PRESSURE] = 0.;
        render.automation.initial[WHEEL] = 0.;
        render.automation.initial[BEND] = 0.5;
        if let Some(node) = &mut render.node {
            node.reset_live();
        }
    }

    /// Overwrite equal-length stereo planes. Supply at most [`MAX_EVENTS`]
    /// events in nondecreasing offset order, strictly before the block end.
    /// Equal offsets preserve input order. A malformed or overflowing batch is
    /// rejected as a whole and triggers panic so a lost off cannot strand a key.
    /// A valid-size rejected block still renders the short panic fade.
    pub fn process(
        &mut self,
        events: &[Event],
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<(), ProcessError> {
        let frames = left.len();
        if frames != right.len()
            || frames > self.render.positions.len()
            || self.render.frame.checked_add(frames as i64).is_none()
        {
            self.panic();
            left.fill(0.);
            right.fill(0.);
            return Err(ProcessError::InvalidBlock);
        }
        let error = if events.len() > MAX_EVENTS {
            Some(ProcessError::Overflow)
        } else if events
            .iter()
            .any(|e| !e.valid() || e.sample() as usize >= frames)
            || !events.is_sorted_by_key(|e| e.sample())
        {
            Some(ProcessError::InvalidEvent)
        } else {
            None
        };
        if let Some(error) = error {
            self.panic();
            self.segment(left, right);
            return Err(error);
        }

        // Split on event boundaries so MIDI control steps never interpolate
        // backward from the next callback. Gates within a group all have offset
        // zero, but are seeded at the actual sample by the canonical renderer.
        let mut start = 0;
        for group in events.chunk_by(|a, b| a.sample() == b.sample()) {
            let at = group[0].sample() as usize;
            if start < at {
                self.segment(&mut left[start..at], &mut right[start..at]);
            }
            for &event in group {
                self.queue(event);
            }
            start = at;
        }
        self.segment(&mut left[start..], &mut right[start..]);
        Ok(())
    }

    fn queue(&mut self, event: Event) {
        let gate = match event {
            Event::NoteOn {
                channel,
                pitch,
                note_id,
                velocity,
                ..
            } if velocity > 0. => AdapterEvent::NoteOn {
                sample: 0,
                channel,
                pitch,
                note_id,
                velocity,
            },
            Event::NoteOn {
                channel,
                pitch,
                note_id,
                ..
            }
            | Event::NoteOff {
                channel,
                pitch,
                note_id,
                ..
            } => AdapterEvent::NoteOff {
                sample: 0,
                channel,
                pitch,
                note_id,
            },
            Event::Sustain { on, .. } => AdapterEvent::Sustain { sample: 0, on },
            Event::AllNotesOff { .. } => AdapterEvent::AllNotesOff { sample: 0 },
            Event::Panic { .. } => return self.panic(),
            Event::Wheel { value, .. } => {
                self.render.automation.initial[WHEEL] = f64::from(value);
                return;
            }
            Event::Pressure { value, .. } => {
                self.render.automation.initial[PRESSURE] = f64::from(value);
                return;
            }
            Event::Bend { value, .. } => {
                self.render.automation.initial[BEND] = (f64::from(value) + 1.) * 0.5;
                return;
            }
        };
        push_adapter(&mut self.render, gate);
    }

    fn segment(&mut self, left: &mut [f32], right: &mut [f32]) {
        let render = &mut *self.render;
        render.merge_and_convert(left.len() as i32);
        render.adapter_events.clear();
        // The shared runtime seeds every block from its parameter bank. Here
        // sustain is a MIDI edge, so carry its resulting level across segments.
        render.automation.initial[SUSTAIN] = f64::from(render.lanes.sustain);
        if !self.rack_bases {
            render.render_live_block(render.frame, left, right);
        } else if let Some(node) = &mut render.node {
            // process checked scratch capacity and clock bounds. MIDI levels
            // are constant until the next event boundary, including bend.
            let positions = &mut render.positions[..left.len()];
            for position in positions.iter_mut() {
                *position = render.frame;
                render.frame += 1;
            }
            let mut hook = PerformanceOnly(ControlHook::new(&render.automation).performance());
            node.render_live(positions, &render.live_events, left, right, &mut hook);
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod track_tests;
