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
    clocked: RefCell<Vec<Tap>>,
}
impl ProcessorFactory for Factory {
    fn create(&self, kind: K, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        if kind == K::Squash && matches!(slot.kind(), DeviceKind::Builtin(K::Squash)) {
            let flag = Arc::default();
            let (p, m) = rizz_dsp::squash::create_observed(Arc::clone(&flag));
            self.direct
                .borrow_mut()
                .insert(slot.id(), Tap::Bands(flag, m));
            Ok(p)
        } else {
            DspProcessorFactory.create(kind, slot)
        }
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
        let mut p = DspProcessorFactory.create_clocked(kind)?;
        let tap = match &mut p {
            Effect::AutoFilter(f) => Tap::Filter(f.trace()),
            Effect::Pump(p) => Tap::Tick(p.playhead()),
        };
        self.clocked.borrow_mut().push(tap);
        Some(p)
    }
}

impl Factory {
    // create_clocked lacks a slot argument. The compiler visits track_ids()
    // in render order, then master, skipping carried instances. Check the
    // entire new sequence before binding; never assume document track order.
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
        let mut needed = Vec::new();
        let tracks: HashMap<_, _> = doc.tracks().iter().map(|t| (t.id(), t)).collect();
        let slots = plan
            .track_ids()
            .filter_map(|id| tracks.get(&id))
            .flat_map(|t| t.devices())
            .chain(doc.master().devices());
        for slot in slots {
            let DeviceKind::Builtin(kind) = slot.kind() else {
                continue;
            };
            let id = slot.id();
            if taps.contains_key(&id) || plan.device_available(id) != Some(true) {
                continue;
            }
            if previous.is_some()
                && let Some(t) = old.taps.get(&id).filter(|t| t.kind() == *kind)
            {
                taps.insert(id, t.clone());
            } else if Effect::requires_time(*kind)
                && !previous.is_some_and(|p| {
                    p.device_param_descs(id) == Some(rizz_dsp::builtin_params(*kind))
                })
            {
                needed.push((id, *kind));
            }
        }
        let new = self.clocked.into_inner();
        if needed.iter().map(|v| v.1).eq(new.iter().map(Tap::kind)) {
            taps.extend(needed.into_iter().map(|v| v.0).zip(new));
        }
        Readings {
            taps,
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
