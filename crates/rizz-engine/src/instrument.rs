//! Native instrument source. Decode the same Studio v1 pattern as the built-in
//! synth, then compile sorted edges for playback and indexed lanes for chase.
//! No document/JSON/host access in the audio callback.

use std::collections::BTreeMap;

use rizz_core::{Clip, ConstantTempoMap, PluginInstanceId, Ticks, TimeMap, Track};
use rizz_plugin_clap::{
    InstrumentEvents,
    host_service::{ManagedProcessor, PluginHostService},
};
use serde::Deserialize;

use crate::synth::{Note, SynthBudget};

const VOICES: usize = 32;
const BLOCK_EVENTS: usize = 4096;

#[derive(Deserialize)]
struct Steps {
    instance: PluginInstanceId,
    version: u32,
    points: Vec<Point>,
}

#[derive(Deserialize)]
struct Point {
    tick: i64,
    id: u32,
    value: f64,
}

#[derive(Clone, Copy)]
enum Edge {
    Off(usize),
    On(usize, Note),
    Step(u32, f64, Option<f64>),
}

#[derive(Default)]
pub(crate) struct Score {
    lanes: Vec<Vec<Note>>,
    steps: BTreeMap<u32, Vec<(i64, f64)>>,
    edges: Vec<(i64, Edge)>,
}

impl Score {
    pub(crate) fn steps(
        &mut self,
        track: &Track,
        host: &PluginHostService,
        instance: PluginInstanceId,
        map: &ConstantTempoMap,
    ) {
        let Some(text) = track
            .passthrough()
            .as_json()
            .filter(|s| s.len() <= 1024 * 1024)
        else {
            return;
        };
        let Ok(mut data) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        let Some(raw) = data.get_mut("org.rizzdaw.live-params") else {
            return;
        };
        let Ok(steps) = serde_json::from_value::<Steps>(raw.take()) else {
            return;
        };
        if steps.version != 1
            || steps.instance != instance
            || steps.points.len() > 1024
            || !steps
                .points
                .windows(2)
                .all(|w| (w[0].tick, w[0].id) < (w[1].tick, w[1].id))
        {
            return;
        }
        let ids = host.instrument_automation_ids(instance);
        if ids.is_empty() {
            return;
        }
        let Ok(params) = host.generic_params(instance) else {
            return;
        };
        for point in steps.points {
            if point.tick < 0
                || !ids.contains(&point.id)
                || !params.iter().any(|p| {
                    let i = &p.info;
                    i.id == point.id
                        && !i.is_read_only
                        && !i.is_hidden
                        && (i.min..=i.max).contains(&point.value)
                        && (!i.is_stepped || point.value.fract() == 0.)
                })
            {
                continue;
            }
            let at = map.ticks_to_samples(Ticks(point.tick)).get();
            let lane = self.steps.entry(point.id).or_default();
            let previous = lane.last().map(|&(_, value)| value);
            lane.push((at, point.value));
            self.edges
                .push((at, Edge::Step(point.id, point.value, previous)));
        }
    }

    pub(crate) fn pattern(
        &mut self,
        clip: &Clip,
        map: &ConstantTempoMap,
        src: i64,
        budget: &mut usize,
    ) -> Result<bool, &'static str> {
        let Some((_, mut notes, _)) = SynthBudget::parse(clip, map, src) else {
            return Ok(false);
        };
        *budget = budget
            .checked_sub(notes.len())
            .ok_or("Plan exceeds 65536 instrument notes")?;
        notes.sort_by_key(|n| n.start);
        Self::place(&mut notes, clip, map, src);
        self.allocate(notes)?;
        Ok(true)
    }

    /// Apply trim and project placement once. Keep the untrimmed tick for
    /// note-synced voice state even when playback starts mid-note.
    pub(crate) fn place(notes: &mut Vec<Note>, clip: &Clip, map: &ConstantTempoMap, src: i64) {
        let start = map.ticks_to_samples(clip.start()).get();
        let end = map.ticks_to_samples(clip.end()).get();
        notes.retain_mut(|n| {
            n.start = start.saturating_add(n.start.saturating_sub(src)).max(start);
            n.off = start.saturating_add(n.off.saturating_sub(src)).min(end);
            n.start < n.off
        });
    }

    pub(crate) fn allocate(&mut self, notes: Vec<Note>) -> Result<(), &'static str> {
        for n in notes {
            let lane = self
                .lanes
                .iter()
                .position(|v| v.last().is_none_or(|a| a.off <= n.start))
                .unwrap_or(self.lanes.len());
            if lane == VOICES {
                return Err("Track exceeds 32 simultaneous instrument notes");
            }
            if lane == self.lanes.len() {
                self.lanes.push(Vec::new());
            }
            self.lanes[lane].push(n);
            self.edges.push((n.start, Edge::On(lane, n)));
            self.edges.push((n.off, Edge::Off(lane)));
        }
        Ok(())
    }

    /// Traverse in the same order as hosted instrument note-on events.
    pub(crate) fn onsets(&self) -> impl Iterator<Item = (u8, Note)> + '_ {
        self.edges.iter().filter_map(|(_, edge)| match *edge {
            Edge::On(lane, n) => Some((lane as u8, n)),
            _ => None,
        })
    }

    pub(crate) fn finish(&mut self) {
        self.edges.sort_by_key(|(at, e)| {
            (
                *at,
                match e {
                    Edge::Step(..) => 0,
                    Edge::Off(_) => 1,
                    Edge::On(..) => 2,
                },
            )
        });
    }
}

/// Carried along with the processor, including across skipped render plans.
pub(crate) struct Player {
    processor: Box<ManagedProcessor>,
    events: InstrumentEvents,
    held: [Option<Note>; VOICES],
    keys: [u8; 128],
    ids: [u32; VOICES + 128],
    serial: u32,
    next: Option<i64>,
    monitor: usize,
    tail: usize,
}

impl Player {
    pub(crate) fn new(processor: Box<ManagedProcessor>, rate: u32) -> Self {
        Self {
            processor,
            events: InstrumentEvents::with_capacity(BLOCK_EVENTS),
            held: [None; VOICES],
            keys: [0; 128],
            ids: [0; VOICES + 128],
            serial: 0,
            next: None,
            monitor: 0,
            tail: rate as usize * 2,
        }
    }

    fn keyboard(&mut self, enabled: bool) {
        for (i, old) in self.keys.iter_mut().enumerate() {
            let v = if enabled {
                self.processor.velocity(i)
            } else {
                0
            };
            if v != 0 || *old != 0 {
                self.monitor = self.tail;
            }
            if *old == v {
                continue;
            }
            let id = &mut self.ids[VOICES + i];
            if *old != 0 {
                self.events.note(0, *id, i as u8, 0);
            }
            if v != 0 {
                *id = self.serial;
                self.serial = (self.serial + 1) & i32::MAX as u32;
                self.events.note(0, *id, i as u8, v);
            }
            *old = v;
        }
    }

    fn release(&mut self, at: u32, lane: usize) {
        if let Some(note) = self.held[lane].take() {
            self.events.note(at, self.ids[lane], note.key, 0);
        }
    }

    fn attack(&mut self, at: u32, lane: usize, n: Note) {
        // A released voice can still be sounding. Never reuse the lane as
        // its CLAP note ID when retriggering during that release.
        self.ids[lane] = self.serial;
        self.serial = (self.serial + 1) & i32::MAX as u32;
        self.events.note(at, self.ids[lane], n.key, n.velocity);
        self.held[lane] = Some(n);
    }

    // Chase on seek/loop, and reconcile held keys on block boundaries so a
    // plan edit cannot strand a note or retrigger an unchanged sustain.
    fn segment(&mut self, score: &Score, offset: u32, first: i64, end: i64, enabled: bool) -> bool {
        let running = enabled && first >= 0;
        let jump = self.next != Some(first);
        self.next = running.then_some(end);
        // Keep a full release bank in reserve, even on a pathological loop.
        if self.events.remaining() < 3 * VOICES + score.steps.len() + 256 {
            return false;
        }
        if running {
            for (&id, points) in &score.steps {
                let i = points.partition_point(|(t, _)| *t <= first);
                if i != 0 {
                    let (t, v) = points[i - 1];
                    if jump || t == first {
                        self.events.parameter(offset, id, v);
                    }
                }
            }
        }
        if offset == 0 {
            self.keyboard(enabled);
        }
        let mut wanted = [None; VOICES];
        if running {
            for (slot, notes) in wanted.iter_mut().zip(&score.lanes) {
                *slot = notes
                    .get(notes.partition_point(|n| n.off <= first))
                    .copied()
                    .filter(|n| n.start <= first);
            }
        }
        for (i, n) in wanted.iter().enumerate() {
            if jump || *n != self.held[i] {
                self.release(offset, i);
            }
        }
        for (i, n) in wanted.iter().enumerate() {
            if let Some(n) = n
                && self.held[i].is_none()
            {
                self.attack(offset, i, *n);
            }
        }
        if !running {
            return true;
        }
        let start = score.edges.partition_point(|(at, _)| *at <= first);
        for &(time, edge) in &score.edges[start..] {
            if time >= end {
                break;
            }
            if self.events.remaining() <= VOICES {
                return false;
            }
            let at = offset + (time - first) as u32;
            match edge {
                Edge::Step(id, v, previous) => self.events.step(at, id, v, previous),
                Edge::Off(i) => self.release(at, i),
                Edge::On(i, n) => self.attack(at, i, n),
            }
        }
        true
    }

    /// Returns whether a keyboard performance needs the stopped monitor bus.
    pub(crate) fn play(
        &mut self,
        score: &Score,
        positions: &[i64],
        enabled: bool,
        l: &mut [f32],
        r: &mut [f32],
        time: rizz_plugin_clap::PluginTransport,
    ) -> bool {
        self.events.clear();
        let mut offset = 0;
        while let Some(&first) = positions.get(offset) {
            let mut limit = offset + 1;
            while limit < positions.len()
                && (if first < 0 {
                    positions[limit] < 0
                } else {
                    positions[limit] == first.saturating_add((limit - offset) as i64)
                })
            {
                limit += 1;
            }
            let end = first.saturating_add((limit - offset) as i64);
            if !self.segment(score, offset as u32, first, end, enabled) {
                // Overload: cut score voices at block end; chase again next block.
                for lane in 0..VOICES {
                    self.release((positions.len() - 1) as u32, lane);
                }
                self.next = None;
                break;
            }
            offset = limit;
        }
        self.processor.play_at(l, r, &self.events, time);
        let monitor = self.monitor > 0 && enabled;
        self.monitor = self.monitor.saturating_sub(positions.len());
        monitor
    }
}
