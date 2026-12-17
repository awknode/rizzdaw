//! Process-scoped IParameterChanges and IParamValueQueue implementations.
//! All IDs have a queue, but only nonempty input queues are exposed. Queues
//! share a fixed point pool so a dense lane can use the whole block budget.

use std::cell::Cell;
use std::ptr::null_mut;
use std::rc::Rc;

use rizz_core::plugin_api::PluginParamChange;
use vst3::Steinberg::Vst::{
    IParamValueQueue, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait,
};
use vst3::Steinberg::{kInvalidArgument, kResultFalse, kResultOk, tresult};
use vst3::{Class, ComWrapper};

#[derive(Default, Clone, Copy)]
struct Point {
    id: u32,
    offset: i32,
    value: f64,
    next: usize,
}

struct Pool {
    points: Box<[Cell<Point>]>,
    used: Cell<usize>,
    frames: Cell<i32>,
    output: bool,
}

struct Queue {
    id: u32,
    pool: Rc<Pool>,
    active: Cell<Option<usize>>,
    count: Cell<usize>,
    first: Cell<usize>,
    last: Cell<usize>,
    // (point index, pool index) for sequential reads.
    cursor: Cell<(usize, usize)>,
}

impl Queue {
    fn append(&self, offset: i32, value: f64) -> Option<i32> {
        if !(0..self.pool.frames.get()).contains(&offset) || !(0.0..=1.0).contains(&value) {
            return None;
        }
        let count = self.count.get();
        let points = &self.pool.points;
        let slot = self.pool.used.get();
        if count > 0 {
            let last = points.get(self.last.get())?;
            let mut prev = last.get();
            if offset < prev.offset {
                return None;
            }
            // A single value per sample. Timeline automation follows UI edits.
            if offset == prev.offset {
                prev.value = value;
                last.set(prev);
                return Some((count - 1) as i32);
            }
            prev.next = slot;
            last.set(prev);
        } else {
            self.first.set(slot);
            self.cursor.set((0, slot));
        }
        points.get(slot)?.set(Point {
            id: self.id,
            offset,
            value,
            next: 0,
        });
        self.pool.used.set(slot + 1);
        self.last.set(slot);
        self.count.set(count + 1);
        Some(count as i32)
    }

    fn point(&self, index: usize) -> Option<Point> {
        let count = self.count.get();
        if index >= count {
            return None;
        }
        // Most processors either read the last value or iterate forwards.
        let points = &self.pool.points;
        if index + 1 == count {
            return Some(points.get(self.last.get())?.get());
        }
        let (mut i, mut slot) = self.cursor.get();
        if i > index {
            (i, slot) = (0, self.first.get());
        }
        for _ in i..index {
            slot = points.get(slot)?.get().next;
        }
        self.cursor.set((index, slot));
        Some(points.get(slot)?.get())
    }
}

impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> u32 {
        self.id
    }

    unsafe fn getPointCount(&self) -> i32 {
        self.count.get() as i32
    }

    unsafe fn getPoint(&self, index: i32, offset: *mut i32, value: *mut f64) -> tresult {
        let Some(p) = self.point(index as usize) else {
            return kResultFalse;
        };
        if offset.is_null() || value.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the caller supplies two writable out-parameters per the ABI.
        unsafe {
            offset.write(p.offset);
            value.write(p.value);
        }
        kResultOk
    }

    unsafe fn addPoint(&self, offset: i32, value: f64, index: *mut i32) -> tresult {
        if !self.pool.output || index.is_null() {
            return kInvalidArgument;
        }
        let Some(i) = self.append(offset, value) else {
            return kResultFalse;
        };
        // SAFETY: the caller supplies a writable index per the ABI.
        unsafe { index.write(i) };
        kResultOk
    }
}

pub(super) struct Changes {
    pool: Rc<Pool>,
    queues: Box<[ComWrapper<Queue>]>,
    active: Box<[Cell<usize>]>,
    count: Cell<usize>,
}

impl Changes {
    /// `ids` is sorted and unique, prepared on the UI thread.
    pub(super) fn new(ids: &[u32], capacity: usize, output: bool) -> ComWrapper<Self> {
        let pool = Rc::new(Pool {
            points: vec![Cell::default(); capacity].into_boxed_slice(),
            used: Cell::default(),
            frames: Cell::default(),
            output,
        });
        let queues = ids
            .iter()
            .map(|&id| {
                ComWrapper::new(Queue {
                    id,
                    pool: pool.clone(),
                    active: Cell::default(),
                    count: Cell::default(),
                    first: Cell::default(),
                    last: Cell::default(),
                    cursor: Cell::default(),
                })
            })
            .collect();
        ComWrapper::new(Self {
            pool,
            queues,
            active: vec![Cell::default(); ids.len()].into_boxed_slice(),
            count: Cell::default(),
        })
    }

    pub(super) fn reset(&self, frames: i32) {
        for slot in self.active.iter().take(self.count.replace(0)) {
            if let Some(queue) = self.queues.get(slot.get()) {
                queue.active.set(None);
                queue.count.set(0);
            }
        }
        self.pool.frames.set(frames);
        self.pool.used.set(0);
    }

    fn activate(&self, id: u32) -> Option<(&ComWrapper<Queue>, usize)> {
        let slot = self.queues.binary_search_by_key(&id, |q| q.id).ok()?;
        let queue = self.queues.get(slot)?;
        if let Some(index) = queue.active.get() {
            return Some((queue, index));
        }
        let index = self.count.get();
        self.active.get(index)?.set(slot);
        self.count.set(index + 1);
        queue.active.set(Some(index));
        Some((queue, index))
    }

    pub(super) fn push(&self, id: u32, offset: i32, value: f64) {
        if (0.0..=1.0).contains(&value)
            && self.pool.used.get() < self.pool.points.len()
            && let Some((queue, _)) = self.activate(id)
        {
            queue.append(offset, value);
        }
    }

    /// A lone VST3 point describes a ramp from the preceding value. End
    /// the hold one sample before the step, unless a point already does so.
    pub(super) fn step(&self, id: u32, offset: i32, value: f64, previous: Option<f64>) {
        if !(0.0..=1.0).contains(&value) || !(0..self.pool.frames.get()).contains(&offset) {
            return;
        }
        let remaining = self.pool.points.len().saturating_sub(self.pool.used.get());
        if remaining > 0
            && let Some((queue, _)) = self.activate(id)
        {
            if remaining > 1
                && offset > 0
                && let Some(held) = previous
                && (queue.count.get() == 0
                    || self
                        .pool
                        .points
                        .get(queue.last.get())
                        .is_some_and(|p| p.get().offset < offset - 1))
            {
                queue.append(offset - 1, held);
            }
            queue.append(offset, value);
        }
    }

    pub(super) fn publish(&self, sink: &mut rtrb::Producer<PluginParamChange>) {
        // The pool preserves insertion order across parameter IDs. Never wait
        // for UI polling if a plugin fills the feedback queue with meter data.
        for cell in self.pool.points.iter().take(self.pool.used.get()) {
            let p = cell.get();
            if sink.push(PluginParamChange::Value(p.id, p.value)).is_err() {
                break;
            }
        }
    }
}

impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> i32 {
        self.count.get() as i32
    }

    unsafe fn getParameterData(&self, index: i32) -> *mut IParamValueQueue {
        let i = index as usize;
        if i >= self.count.get() {
            return null_mut();
        }
        self.active
            .get(i)
            .and_then(|slot| self.queues.get(slot.get()))
            .and_then(|q| q.as_com_ref::<IParamValueQueue>())
            .map_or(null_mut(), |q| q.as_ptr())
    }

    unsafe fn addParameterData(&self, id: *const u32, index: *mut i32) -> *mut IParamValueQueue {
        if !self.pool.output || id.is_null() || index.is_null() {
            return null_mut();
        }
        // SAFETY: the ABI specifies readable id and writable index references.
        let Some((queue, i)) = self.activate(unsafe { id.read() }) else {
            return null_mut();
        };
        unsafe { index.write(i as i32) };
        queue
            .as_com_ref::<IParamValueQueue>()
            .map_or(null_mut(), |q| q.as_ptr())
    }
}
