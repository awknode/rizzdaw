//! Compile-only downstream consumer. Place in a disposable copy of
//! manifold-native/tests, never in a product crate.
#![allow(dead_code, unexpected_cfgs)]
use manifold_core::graph::ExecutionPlan;
use manifold_native::{
    CustomNode, CustomNodeFactory, CustomProcessCtx, NativeProcessor, NodeRegistry,
};
use std::{cell::Cell, sync::Arc};

fn movable<T: Send>() {}
fn shareable<T: Sync + ?Sized>() {}

fn baseline() {
    movable::<ExecutionPlan>();
    movable::<NativeProcessor>();
    movable::<Box<dyn CustomNode>>();
    shareable::<dyn CustomNodeFactory>();
    shareable::<NodeRegistry>();
    movable::<Arc<NodeRegistry>>();
}

#[cfg(probe_plan)]
fn shared_consumer() {
    shareable::<ExecutionPlan>();
    movable::<Arc<ExecutionPlan>>();
    movable::<&'static ExecutionPlan>();
}

#[cfg(probe_processor)]
fn shared_processor() {
    shareable::<NativeProcessor>();
}

// Cell is Send but not Sync. No foreign plugin, graph or audio logic needed.
struct Exclusive(Cell<f32>);

#[cfg(probe_exclusive)]
impl CustomNode for Exclusive {
    fn process(&mut self, _: &mut CustomProcessCtx<'_>) {}
    fn set_parameter(&mut self, _: u32, value: f32) -> bool {
        self.0.set(value);
        true
    }
    fn parameter_target(&self, _: u32) -> Option<f32> {
        Some(self.0.get())
    }
}
