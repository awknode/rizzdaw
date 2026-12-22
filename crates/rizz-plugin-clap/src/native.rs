//! Shared, internal extension of the frozen effect interface. Format selection
//! happens on the control thread; moving processors never moves UI ownership.
use std::sync::Arc;

use crate::{
    ClapInstance, ClapProcessor, InstrumentEvents, PluginTransport,
    processor::Keyboard,
    vst3::{VstInstance, VstProcessor},
};
use rizz_core::plugin_api::{ParamEvent, PluginError, PluginInstance, PluginProcessor};

pub(crate) trait NativeInstance: PluginInstance {
    fn key_width(&self) -> Option<usize> {
        None
    }
    fn set_keyed(&mut self, keyed: bool) -> Result<(), PluginError> {
        if keyed {
            return Err(PluginError::Unsupported(
                "This format does not support external key input".into(),
            ));
        }
        Ok(())
    }
    fn is_active(&self) -> bool;
    fn supports_state(&self) -> bool;
    fn enable_instrument(&mut self) -> Result<(), PluginError>;
    fn keyboard(&self) -> Option<&Arc<Keyboard>>;
    fn automatable(&self) -> Vec<u32>;
    fn checkout(&mut self) -> Result<Box<dyn NativeProcessor>, PluginError>;
    fn try_set_param(&self, id: u32, value: f64) -> Result<(), PluginError>;
    fn is_editor_open(&self) -> bool;
}

pub(crate) trait NativeProcessor: PluginProcessor {
    fn play(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: &InstrumentEvents,
        time: Option<PluginTransport>,
    );
    fn effect(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        frames: usize,
        events: &[ParamEvent],
        time: PluginTransport,
    );
}

macro_rules! backend {
    ($instance:ty, $processor:ty $(, $key:item)*) => {
        impl NativeInstance for $instance {
            $($key)*
            fn is_active(&self) -> bool {
                <$instance>::is_active(self)
            }
            fn supports_state(&self) -> bool {
                <$instance>::supports_state(self)
            }
            fn enable_instrument(&mut self) -> Result<(), PluginError> {
                <$instance>::enable_instrument(self)
            }
            fn keyboard(&self) -> Option<&Arc<Keyboard>> {
                self.keyboard.as_ref()
            }
            fn automatable(&self) -> Vec<u32> {
                <$instance>::automatable(self)
            }
            fn checkout(&mut self) -> Result<Box<dyn NativeProcessor>, PluginError> {
                Ok(Box::new(self.take_processor()?))
            }
            fn try_set_param(&self, id: u32, value: f64) -> Result<(), PluginError> {
                <$instance>::try_set_param(self, id, value)
            }
            fn is_editor_open(&self) -> bool {
                <$instance>::is_editor_open(self)
            }
        }
        impl NativeProcessor for $processor {
            fn play(
                &mut self,
                left: &mut [f32],
                right: &mut [f32],
                events: &InstrumentEvents,
                time: Option<PluginTransport>,
            ) {
                <$processor>::play(self, left, right, events, time);
            }
            fn effect(
                &mut self,
                inputs: &[&[f32]],
                outputs: &mut [&mut [f32]],
                frames: usize,
                events: &[ParamEvent],
                time: PluginTransport,
            ) {
                <$processor>::render(self, inputs, outputs, frames, events, Some(time));
            }
        }
    };
}

backend!(
    ClapInstance,
    ClapProcessor,
    fn set_keyed(&mut self, keyed: bool) -> Result<(), PluginError> {
        self.configure_key(keyed)
    },
    fn key_width(&self) -> Option<usize> {
        self.active_key_width()
    }
);
backend!(
    VstInstance,
    VstProcessor,
    fn set_keyed(&mut self, keyed: bool) -> Result<(), PluginError> {
        self.configure_key(keyed)
    },
    fn key_width(&self) -> Option<usize> {
        self.active_key_width()
    }
);
