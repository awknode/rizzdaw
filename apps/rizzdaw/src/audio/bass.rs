//! Desktop plan-time meter capture. Only readers reach the UI; all history,
//! allocation and identity matching stay outside the audio callback.
use super::{DspProcessorFactory, RenderPlan};
use rizz_core::{
    BuiltinKind as K, DeviceId, DeviceKind, DeviceSlot, Document, TrackId, processor::Processor,
};
use rizz_dsp::{clocked::Effect, template_effect::Meter};
use rizz_engine::ProcessorFactory;
use rizz_ui::views::devices::{BassReading as Reading, DeviceCardData};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

mod dynamics;
use dynamics::Gain;

#[derive(Clone)]
enum Tap {
    Bands(Arc<AtomicBool>, [Meter; 3]),
    Wet(Arc<AtomicBool>, Meter),
    Tick(rizz_dsp::pump::Playhead),
    Filter(rizz_dsp::auto_filter::Trace),
}
impl Tap {
    fn kind(&self) -> K {
        match self {
            Self::Bands(..) => K::Squash,
            Self::Wet(..) => K::Crush,
            Self::Tick(_) => K::Pump,
            Self::Filter(_) => K::AutoFilter,
        }
    }
    fn take(&self, history: &mut Vec<(f32, f32)>) -> Option<Reading> {
        match self {
            Self::Bands(flag, m) if flag.swap(false, Ordering::Acquire) => {
                Some(Reading::SquashDb(m.each_ref().map(Meter::load)))
            }
            Self::Wet(flag, m) if flag.swap(false, Ordering::Acquire) => {
                Some(Reading::CrushWet(m.load()))
            }
            Self::Tick(t) => t.take().map(Reading::PumpTick),
            Self::Filter(t) => {
                let pair = t.take()?;
                if history.len() == 192 {
                    history.remove(0);
                }
                history.push(pair);
                Some(Reading::AutoFilter(history.as_slice().into()))
            }
            _ => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Factory {
    direct: RefCell<HashMap<DeviceId, Tap>>,
    gains: RefCell<HashMap<DeviceId, Gain>>,
    forge: RefCell<super::forge::Patches>,
}
impl ProcessorFactory for Factory {
    fn forge_patch(
        &self,
        _: &Document,
        track: &rizz_core::Track,
        _: &rizz_engine::forge_score::Prepared,
    ) -> Result<rizz_engine::forge_node::Patch, &'static str> {
        let slot = track
            .native_instrument()
            .ok_or("Missing Forge instrument")?;
        self.forge
            .borrow_mut()
            .remove(&slot.id)
            .filter(|(owner, _)| *owner == track.id())
            .map(|(_, patch)| patch)
            .ok_or("Forge source could not be verified; playing compatibility audio")
    }

    fn create(&self, kind: K, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        if matches!(slot.kind(), DeviceKind::Builtin(actual) if *actual == kind)
            && let Some(p) = self.observe(kind, slot.id())
        {
            return Ok(p);
        }
        DspProcessorFactory.create(kind, slot)
    }
    fn create_crush(
        &self,
        slot: &DeviceSlot,
        owner: Option<TrackId>,
    ) -> Result<Box<dyn Processor>, String> {
        if !matches!(slot.kind(), DeviceKind::Builtin(K::Crush)) {
            return DspProcessorFactory.create_crush(slot, owner);
        }
        let flag = Arc::default();
        let (p, m) = rizz_dsp::crush::create_observed(owner, Arc::clone(&flag));
        self.direct
            .borrow_mut()
            .insert(slot.id(), Tap::Wet(flag, m));
        Ok(p)
    }
    fn create_clocked(&self, kind: K) -> Option<Effect> {
        DspProcessorFactory.create_clocked(kind)
    }
    fn create_clocked_for(&self, kind: K, slot: &DeviceSlot) -> Option<Effect> {
        let mut p = self.create_clocked(kind)?;
        let tap = match &mut p {
            Effect::AutoFilter(f) => Tap::Filter(f.trace()),
            Effect::Pump(p) => Tap::Tick(p.playhead()),
        };
        self.direct.borrow_mut().insert(slot.id(), tap);
        Some(p)
    }
}

impl Factory {
    pub(super) fn verified(patches: super::forge::Patches) -> Self {
        Self {
            forge: RefCell::new(patches),
            ..Default::default()
        }
    }

    // New observers arrive with their device IDs. A carried processor does
    // not call the factory, so it keeps its matching observer across edits.
    pub(super) fn bind(
        self,
        doc: &Document,
        plan: &RenderPlan,
        previous: Option<&RenderPlan>,
        old: &Readings,
    ) -> Readings {
        let previous = previous.filter(|p| {
            p.config().sample_rate == plan.config().sample_rate
                && p.config().max_block == plan.config().max_block
        });
        let mut taps = self.direct.into_inner();
        let mut gains = self.gains.into_inner();
        // prepare_observed binds after rendering the private seek prefix.
        // Only later publications can belong to installed playback.
        for gain in gains.values_mut() {
            gain.discard();
        }
        let slots = doc
            .tracks()
            .iter()
            .flat_map(|t| t.devices())
            .chain(doc.master().devices())
            .filter_map(|slot| match slot.kind() {
                DeviceKind::Builtin(kind) => Some((slot.id(), *kind, None)),
                _ => None,
            });
        let stages = doc.tracks().iter().flat_map(|track| {
            plan.rack_stage_devices(doc, track.id())
                .map(move |(id, kind, active)| (id, kind, Some((track, active))))
        });
        for (id, kind, stage) in slots.chain(stages) {
            if plan.device_available(id) == Some(true)
                && previous.is_some_and(|p| p.device_available(id) == Some(true))
            {
                if stage.is_none()
                    && let Some(t) = old.taps.get(&id).filter(|t| t.kind() == kind)
                {
                    taps.entry(id).or_insert_with(|| t.clone());
                }
                if let Some(g) = old.gains.get(&id).filter(|g| g.kind == kind) {
                    gains.entry(id).or_insert_with(|| g.carried());
                }
            }
            if let Some((track, active)) = stage
                && let Some(g) = gains.get_mut(&id)
            {
                g.rack = Some((track.id(), track.passthrough().clone(), active));
            }
        }
        Readings {
            taps,
            gains,
            ..Default::default()
        }
    }
}

#[derive(Default)]
struct Display {
    history: Vec<(f32, f32)>,
    latest: Option<(Instant, Reading)>,
}

#[derive(Default)]
pub(crate) struct Readings {
    taps: HashMap<DeviceId, Tap>,
    gains: HashMap<DeviceId, Gain>,
    displays: HashMap<DeviceId, Display>,
}
impl Readings {
    pub(crate) fn poll(
        &mut self,
        cards: &[DeviceCardData],
        playing: bool,
    ) -> Vec<(DeviceId, Reading)> {
        let now = Instant::now();
        let mut readings = Vec::new();
        for (&id, tap) in &self.taps {
            if !playing
                || !cards
                    .iter()
                    .any(|c| c.id == id && c.enabled && c.type_id == tap.kind().type_str())
            {
                self.displays.remove(&id);
                match tap {
                    Tap::Bands(f, _) | Tap::Wet(f, _) => f.store(false, Ordering::Relaxed),
                    Tap::Tick(t) => {
                        t.take();
                    }
                    Tap::Filter(t) => {
                        t.take();
                    }
                }
                continue;
            }
            let display = self.displays.entry(id).or_default();
            if display
                .latest
                .as_ref()
                .is_some_and(|(time, _)| now.duration_since(*time) > Duration::from_millis(150))
            {
                display.history.clear();
                display.latest = None;
            }
            if let Some(value) = tap.take(&mut display.history) {
                display.latest = Some((now, value));
            }
            if let Some((_, value)) = &display.latest {
                readings.push((id, value.clone()));
            }
        }
        readings
    }
}

#[cfg(test)]
mod tests;
