//! A slot owns one root's audio and chain from dispatch to the barrier.
//! Incoming audio edges (including delayed ones) always stay on the serial
//! side; only delayed automation positions need worker-local scratch.

use crate::plan::{DeviceInfo, DeviceProc, DeviceRt, DeviceSig, RtState};
use crate::{NodeKind, RenderPlan, automation, render};
use std::mem::{swap, take};
use std::sync::atomic::Ordering;

pub(super) struct Slot {
    index: usize,
    info: Vec<DeviceInfo>,
    devices: Vec<DeviceRt>,
    left: Box<[f32]>,
    right: Box<[f32]>,
    positions: Vec<Box<[i64]>>,
}

impl Slot {
    pub(super) fn roots(plan: &RenderPlan, rt: &RtState) -> Vec<Self> {
        let mut slots = Vec::new();
        for (index, (info, state)) in plan.tracks.iter().zip(&rt.tracks).enumerate() {
            let node = &plan.nodes()[index];
            if node.kind != NodeKind::Track(info.id)
                || !node.deps.is_empty()
                || info.is_bus
                || !state.inputs.is_empty()
                || state.side.is_some()
                || state.channel.is_some()
                || !state.clip_delay.is_empty()
                || !state.signal_delay.is_empty()
                || info.devices.is_empty()
                || info.devices.len() != state.devices.len()
                || !info.devices.iter().zip(&state.devices).all(|(d, s)| {
                    matches!(d.sig, DeviceSig::Builtin(_))
                        && d.score.is_none()
                        && matches!(s.proc, Some(DeviceProc::Builtin(_)))
                })
            {
                continue;
            }
            slots.push(Self {
                index,
                info: vec![],
                devices: vec![],
                left: Box::default(),
                right: Box::default(),
                positions: info
                    .devices
                    .iter()
                    .map(|d| {
                        if d.curves.is_empty() {
                            Box::default()
                        } else {
                            vec![-1; plan.config.max_block].into_boxed_slice()
                        }
                    })
                    .collect(),
            });
        }
        slots
    }

    pub(super) fn assign(&mut self, plan: &mut RenderPlan, rt: &mut RtState, n: usize) {
        self.info = take(&mut plan.tracks[self.index].devices);
        let t = &mut rt.tracks[self.index];
        self.devices = take(&mut t.devices);
        self.left = take(&mut t.l);
        self.right = take(&mut t.r);
        for (info, scratch) in self.info.iter().zip(&mut self.positions) {
            if !scratch.is_empty() {
                let positions = rt.history.delayed(info.arrival, &rt.positions[..n]);
                for (dest, src) in scratch.iter_mut().zip(positions) {
                    *dest = *src;
                }
            }
        }
    }

    pub(super) fn process(&mut self, n: usize) {
        let (l, r) = (&mut self.left[..n], &mut self.right[..n]);
        for ((d, state), positions) in self.info.iter().zip(&mut self.devices).zip(&self.positions)
        {
            let Some(DeviceProc::Builtin(p)) = &mut state.proc else {
                unreachable!("checked at preparation")
            };
            state.bypass.process(d.enabled, l, r, |l, r| {
                if positions.is_empty() {
                    p.process(l, r, n, &d.params);
                } else {
                    automation::builtin(
                        p.as_mut(),
                        d,
                        crate::modulators::inserts::Controls {
                            scratch: &state.automation,
                            plan: None,
                        },
                        l,
                        r,
                        positions.iter(),
                        None,
                    );
                }
                let bad = render::scrub(l, r);
                if bad > 0 {
                    d.nonfinite.fetch_add(bad, Ordering::Relaxed);
                }
            });
        }
    }

    // Leave *both* lists empty until process_graph has run. Its serial
    // faders, meters, buses and PDC then see each processed source once.
    pub(super) fn return_audio(&mut self, rt: &mut RtState) {
        let t = &mut rt.tracks[self.index];
        swap(&mut t.l, &mut self.left);
        swap(&mut t.r, &mut self.right);
    }

    pub(super) fn restore(&mut self, plan: &mut RenderPlan, rt: &mut RtState) {
        swap(&mut plan.tracks[self.index].devices, &mut self.info);
        swap(&mut rt.tracks[self.index].devices, &mut self.devices);
    }
}
