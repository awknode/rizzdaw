//! Deterministic executor. One fixed lane per independent strip. All phases
//! and endpoints are visible to the test driver, never shared between threads.
use crate::{NodeKind, PlanNode};
use rtrb::{Consumer, Producer, PushError, RingBuffer};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Control-thread only. Preserve compiled order within each wave. Master
/// advances every PDC line, including dry paths hidden by solo, so put it
/// behind an all-track barrier even if its audible inputs finish earlier.
pub(super) fn ready_sets(nodes: &[PlanNode]) -> Option<Vec<Vec<usize>>> {
    let (master, tracks) = nodes.split_last()?;
    if master.kind != NodeKind::Master || master.deps.iter().any(|&d| d >= tracks.len()) {
        return None;
    }
    let mut levels = Vec::with_capacity(tracks.len());
    let mut waves = Vec::new();
    for (i, node) in tracks.iter().enumerate() {
        if node.kind == NodeKind::Master {
            return None;
        }
        let mut depth = 0;
        for &dep in &node.deps {
            depth = depth.max(*levels.get(dep)? + 1);
        }
        if depth == waves.len() {
            waves.push(Vec::new());
        }
        waves[depth].push(i);
        levels.push(depth);
    }
    waves.push(vec![tracks.len()]);
    Some(waves)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ticket {
    pub slot: usize,
    pub generation: u64,
    pub plan: u64,
    pub block: u64,
    pub segment: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Available,
    Assigned,
    Processing,
    Returned,
    Reclaimed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Abort {
    Deadline,
    Cancel,
    Reset,
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Idle,
    Open,
    Draining(Abort, u8),
    Serial,
    Quarantined,
}

// None is a test-only pressure injection. A real packet always moves the
// entire state, never just a pointer or notification authorizing a borrow.
type Packet<T> = Option<(Ticket, T)>;
struct Wire<T> {
    tx: Producer<Packet<T>>,
    rx: Consumer<Packet<T>>,
}

impl<T> Wire<T> {
    fn new() -> Self {
        let (tx, rx) = RingBuffer::new(1);
        Self { tx, rx }
    }

    fn send(&mut self, key: Ticket, owner: &mut Option<T>) -> bool {
        let state = owner.take().expect("single owner");
        if let Err(PushError::Full(packet)) = self.tx.push(Some((key, state))) {
            *owner = packet.map(|(_, state)| state);
            return false;
        }
        true
    }

    fn receive(&mut self, key: Ticket) -> Option<T> {
        if self.rx.peek().ok()?.as_ref()?.0 != key {
            return None;
        }
        Some(self.rx.pop().ok()??.1)
    }

    fn fill(&mut self) {
        assert!(self.tx.push(None).is_ok());
    }

    fn clear(&mut self) {
        assert!(matches!(self.rx.pop(), Ok(None)));
    }
}

struct Lane<T> {
    phase: Phase,
    generation: u64,
    home: Option<T>,
    request: Wire<T>,
    worker: Option<T>,
    reply: Wire<T>,
}

/// Unique plan owner. Only the diagnostic counter is shared with the test.
#[derive(Debug)]
pub(super) struct Plan {
    id: u64,
    pub drops: Arc<AtomicUsize>,
}

impl Plan {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            drops: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl Drop for Plan {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

pub(super) struct Model<T, const N: usize> {
    lanes: [Lane<T>; N],
    active: Plan,
    staged: Option<Plan>,
    holding: Option<Plan>,
    pending: (Producer<Plan>, Consumer<Plan>),
    retired: (Producer<Plan>, Consumer<Plan>),
    submitted: u64,
    last: Option<(u64, u64)>,
    mode: Mode,
}

impl<T: Send + 'static, const N: usize> Model<T, N> {
    pub fn new(plan: u64, states: [T; N]) -> Self {
        Self {
            lanes: states.map(|state| Lane {
                phase: Phase::Available,
                generation: 0,
                home: Some(state),
                request: Wire::new(),
                worker: None,
                reply: Wire::new(),
            }),
            active: Plan::new(plan),
            staged: None,
            holding: None,
            pending: RingBuffer::new(3),
            retired: RingBuffer::new(1),
            submitted: plan,
            last: None,
            mode: Mode::Idle,
        }
    }

    pub fn active(&self) -> &Plan {
        &self.active
    }

    pub fn begin(&mut self, block: u64, segment: u64) -> bool {
        let next = (block, segment);
        if self.mode != Mode::Idle || self.last.is_some_and(|last| next <= last) {
            return false;
        }
        self.last = Some(next);
        self.mode = Mode::Open;
        true
    }

    pub fn assign(&mut self, slot: usize) -> Option<Ticket> {
        let lane = self.lanes.get_mut(slot)?;
        if self.mode != Mode::Open || lane.phase != Phase::Available {
            return None;
        }
        let (block, segment) = self.last?;
        let generation = lane.generation.checked_add(1)?;
        let key = Ticket {
            slot,
            generation,
            plan: self.active.id,
            block,
            segment,
        };
        if !lane.request.send(key, &mut lane.home) {
            return None;
        }
        lane.generation = generation;
        lane.phase = Phase::Assigned;
        Some(key)
    }

    /// Cancellation observed before processing skips DSP but still returns
    /// ownership. A racing cancellation is modeled by starting before abort.
    pub fn start(&mut self, key: Ticket, process: impl FnOnce(&mut T)) -> bool {
        let Some(lane) = self.lanes.get_mut(key.slot) else {
            return false;
        };
        let Some(state) = lane.request.receive(key) else {
            return false;
        };
        let state = lane.worker.insert(state);
        lane.phase = Phase::Processing;
        if self.mode == Mode::Open {
            process(state);
        }
        true
    }

    /// Only retry the transfer on backpressure, never the work.
    pub fn finish(&mut self, key: Ticket) -> bool {
        let Some(lane) = self.lanes.get_mut(key.slot) else {
            return false;
        };
        if lane.phase != Phase::Processing
            || self.active.id != key.plan
            || lane.generation != key.generation
            || self.last != Some((key.block, key.segment))
            || !lane.reply.send(key, &mut lane.worker)
        {
            return false;
        }
        lane.phase = Phase::Returned;
        true
    }

    pub fn reclaim(&mut self, key: Ticket) -> bool {
        let Some(lane) = self.lanes.get_mut(key.slot) else {
            return false;
        };
        let Some(state) = lane.reply.receive(key) else {
            return false;
        };
        lane.home = Some(state);
        lane.phase = Phase::Reclaimed;
        true
    }

    /// All-or-nothing offline publication. No partial segment may escape.
    pub fn publish(&mut self) -> bool {
        if self.mode != Mode::Open || self.lanes.iter().any(|l| l.phase != Phase::Reclaimed) {
            return false;
        }
        for lane in &mut self.lanes {
            lane.phase = Phase::Available;
        }
        self.mode = Mode::Idle;
        true
    }

    pub fn abort(&mut self, reason: Abort) {
        if reason == Abort::Shutdown {
            self.mode = Mode::Quarantined;
        } else if matches!(self.mode, Mode::Open | Mode::Idle) {
            self.mode = Mode::Draining(reason, 0);
        }
    }

    /// Simulated watchdog, sampled after one bounded drain per subsequent
    /// callback. More events cannot restart or extend the grace period.
    pub fn boundary(&mut self) {
        if let Mode::Draining(reason, age) = self.mode
            && !self.drained()
        {
            self.mode = if age == 0 {
                Mode::Draining(reason, 1)
            } else {
                Mode::Quarantined
            };
        }
    }

    pub fn recover_serial(&mut self, mut reset: impl FnMut(&mut T)) -> bool {
        if !matches!(self.mode, Mode::Draining(..)) || !self.drained() {
            return false;
        }
        for lane in &mut self.lanes {
            reset(lane.home.as_mut().expect("drained"));
            lane.phase = Phase::Available;
        }
        self.mode = Mode::Serial;
        true
    }

    /// Control side retains ownership on rejection.
    pub fn submit(&mut self, plan: Plan) -> Result<(), Plan> {
        let id = plan.id;
        if id <= self.submitted {
            return Err(plan);
        }
        self.pending.0.push(plan).map_err(|PushError::Full(p)| p)?;
        self.submitted = id;
        Ok(())
    }

    fn retire(&mut self, plan: Plan) {
        assert!(self.holding.is_none());
        if let Err(PushError::Full(plan)) = self.retired.0.push(plan) {
            self.holding = Some(plan);
        }
    }

    /// One bounded snapshot of compatible edits. The lanes represent device
    /// state carried intact into the winner. No dequeue with leases in flight.
    pub fn swap(&mut self) -> bool {
        if !matches!(self.mode, Mode::Idle | Mode::Serial) {
            return false;
        }
        if let Some(held) = self.holding.take() {
            self.retire(held);
            if self.holding.is_some() {
                return false;
            }
        }
        for _ in 0..self.pending.1.slots() {
            let next = self.pending.1.pop().expect("snapshot");
            if let Some(skipped) = self.staged.replace(next) {
                self.retire(skipped);
                if self.holding.is_some() {
                    return false;
                }
            }
        }
        let Some(winner) = self.staged.take() else {
            return false;
        };
        let old = std::mem::replace(&mut self.active, winner);
        self.retire(old);
        true
    }

    pub fn owners(&self) -> (u64, Option<u64>, Option<u64>, usize) {
        (
            self.active.id,
            self.staged.as_ref().map(|p| p.id),
            self.holding.as_ref().map(|p| p.id),
            self.pending.1.slots(),
        )
    }

    pub fn collect(&mut self) -> Option<u64> {
        self.retired.1.pop().ok().map(|plan| plan.id)
    }

    /// Clean shutdown after draining edits, returns and retirement.
    pub fn shutdown_to_collector(mut self) {
        self.abort(Abort::Shutdown);
        assert!(self.drained());
        assert_eq!(self.owners(), (self.active.id, None, None, 0));
        assert!(self.retired.0.push(self.active).is_ok());
        drop(self.retired.1.pop().unwrap());
    }

    pub fn drained(&self) -> bool {
        self.lanes.iter().all(|l| l.home.is_some())
    }

    pub fn quarantined(&self) -> bool {
        self.mode == Mode::Quarantined
    }

    // Test observations and pressure injection only.
    pub fn home(&self, slot: usize) -> Option<&T> {
        self.lanes[slot].home.as_ref()
    }
    pub fn phase(&self, slot: usize) -> Phase {
        self.lanes[slot].phase
    }
    pub fn fill_request(&mut self, slot: usize) {
        self.lanes[slot].request.fill();
    }
    pub fn clear_request(&mut self, slot: usize) {
        self.lanes[slot].request.clear();
    }
    pub fn fill_reply(&mut self, slot: usize) {
        self.lanes[slot].reply.fill();
    }
    pub fn clear_reply(&mut self, slot: usize) {
        self.lanes[slot].reply.clear();
    }
}
