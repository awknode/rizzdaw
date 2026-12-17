//! Control-thread adapter for an installed plan's insert observations and diagnostics.
//! Never hold a reading across a stop, seek, document edit or plan replacement.
use super::{Id, Value, valid_span};
use rizz_core::{DeviceId, TrackId, params::ParamDesc};
use rizz_engine::{RenderPlan, modulators::InsertRoute};

/// Borrowed routes carry stable source identities, signed depth and polarity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring<'a> {
    pub id: Id,
    pub generation: u64,
    pub desc: &'static ParamDesc,
    pub base: Value,
    /// Configured travel, not sampled extrema.
    pub normalized_range: [f32; 2],
    /// Last pre-smoothing target at this base, not the audible output.
    pub observed: Option<Value>,
    pub routes: &'a [InsertRoute],
}

/// Supply the generation acknowledged by the playback host. While a plan is
/// pending, withhold observations rather than substituting a prior reading.
pub fn ring(plan: &RenderPlan, installed: u64, id: Id) -> Option<Ring<'_>> {
    if plan.generation() != installed {
        return None;
    }
    let reading = plan.modulation_reading(id.device, id.key)?;
    if !valid_span(reading.desc, reading.normalized_span) {
        return None;
    }
    let [low, normalized, high] = reading.normalized_span;
    Some(Ring {
        id,
        generation: reading.generation,
        desc: reading.desc,
        base: Value {
            plain: reading.base_plain,
            normalized,
        },
        normalized_range: [low, high],
        observed: reading.target_plain.map(|plain| Value {
            plain,
            normalized: reading.desc.normalize(plain),
        }),
        routes: reading.routes,
    })
}

/// Linear peak of the aligned stereo key at a device, with source identity.
/// A newly routed silent signal reads zero. Following audio, the meter
/// decays 20 dB per 300 ms. This is not gain reduction in dB.
/// A routed signal can meter even when the plugin runs unkeyed. Consult
/// [`key_refusal`] before describing the route; a peak never proves delivery.
pub fn key_peak(plan: &RenderPlan, installed: u64, device: DeviceId) -> Option<(TrackId, f32)> {
    if plan.generation() != installed {
        return None;
    }
    plan.device_key_peak(device)
}

/// Reason the installed plugin fell back to unkeyed processing. A missing
/// diagnostic does not establish delivery: the plan may still be pending,
/// the device absent or the key unrouted.
pub fn key_refusal(plan: &RenderPlan, installed: u64, device: DeviceId) -> Option<&str> {
    if installed == 0 || plan.generation() != installed {
        return None;
    }
    plan.device_key_refusal(device)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{
        BuiltinKind, DeviceKind, DeviceSlot, Document, MediaRef, ParamValues, Passthrough,
        ProjectId, ProjectMeta, Rgb, Track,
    };
    use rizz_engine::{
        DspProcessorFactory, EngineConfig, MediaBuffer, MediaProvider, NoPlugins, OfflineRenderer,
        compile,
        mix::v2::{DeviceKey, Patch, Tap},
        modulators::KEY,
    };
    use serde_json::json;
    use std::sync::Arc;

    struct NoMedia;
    impl MediaProvider for NoMedia {
        fn decoded(&self, _: &MediaRef, _: u32) -> Option<Arc<dyn MediaBuffer>> {
            None
        }
    }

    #[test]
    fn refusal_requires_the_installed_generation_even_with_a_routed_peak() {
        use rizz_core::{
            PluginInstanceId,
            plugin_api::{ParamEvent, PluginProcessor},
        };
        use rizz_engine::{PluginDevice, PluginProvider};

        // Generic providers have no auxiliary ABI. Exercise the compiler's
        // real fallback path without a platform plugin or a playback host.
        struct MainOnly;
        impl PluginProvider for MainOnly {
            fn processor(&self, _: &DeviceSlot, _: u32, _: usize) -> Result<PluginDevice, String> {
                Ok(PluginDevice {
                    processor: Box::new(MainOnly),
                    latency_samples: 0,
                })
            }
        }
        impl PluginProcessor for MainOnly {
            fn process(&mut self, _: &[&[f32]], _: &mut [&mut [f32]], _: usize, _: &[ParamEvent]) {}
        }
        let source = TrackId::new();
        let device = DeviceId::new();
        let color = Rgb::new(30, 80, 120);
        let slot = DeviceSlot::new(
            device,
            DeviceKind::Clap {
                plugin_id: "org.rizzdaw.test.main-only".into(),
                plugin_name: "Main only".into(),
                instance: PluginInstanceId::new(),
                state: None,
            },
        );
        let track = Track::new(TrackId::new(), "Lead", color).with_devices(vec![slot.into()]);
        let patch = Patch {
            device_keys: vec![DeviceKey {
                device,
                source,
                tap: Tap::PreFader,
            }],
            ..Default::default()
        };
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Test",
            "2026-12-15T00:00:00Z",
            "test",
        ))
        .with_track(Track::new(source, "Key", color).into())
        .with_track(patch.apply(&track).unwrap().into());
        let build = || {
            compile(
                &doc,
                &NoMedia,
                &DspProcessorFactory::new(),
                &MainOnly,
                EngineConfig::new(48000, 512),
            )
            .unwrap()
        };
        let plan = build();
        let live = plan.generation();
        assert_eq!(
            key_refusal(&plan, live, device),
            Some("provider has no auxiliary input")
        );
        assert_eq!(key_peak(&plan, live, device), Some((source, 0.)));
        assert_eq!(key_refusal(&plan, 0, device), None);
        assert_eq!(key_refusal(&plan, build().generation(), device), None);
        assert_eq!(key_refusal(&plan, live, DeviceId::new()), None);
    }

    #[test]
    fn pending_and_replaced_plans_hide_rings_and_silent_detectors() {
        let owner = TrackId::new();
        let source = TrackId::new();
        let id = Id {
            device: DeviceId::new(),
            key: "pan",
        };
        let detector = DeviceId::new();
        let color = Rgb::new(30, 80, 120);
        let metadata = json!({(KEY): {"version":1, "modulators":[{
            "slot":1,"source":{"type":"lfo","shape":"square","sync":"1/64","retrigger":"transport"},
            "targets":[{"device":id.device,"param":"pan","depth":-0.25,"polarity":"unipolar"}]
        }]}});
        let strip = Track::new(owner, "Lead", color)
            .with_passthrough(Passthrough::from_json(metadata.to_string()))
            .with_devices(vec![
                DeviceSlot::new(id.device, DeviceKind::Builtin(BuiltinKind::GainPan)).into(),
                DeviceSlot::new(detector, DeviceKind::Builtin(BuiltinKind::Compressor))
                    .with_params(ParamValues::new().with("key", 1.))
                    .into(),
            ]);
        let patch = Patch {
            device_keys: vec![DeviceKey {
                device: detector,
                source,
                tap: Tap::PreFader,
            }],
            ..Default::default()
        };
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Test",
            "2026-12-15T00:00:00Z",
            "test",
        ))
        .with_track(Track::new(source, "Key", color).into())
        .with_track(patch.apply(&strip).unwrap().into());
        let build = || {
            Arc::new(
                compile(
                    &doc,
                    &NoMedia,
                    &DspProcessorFactory::new(),
                    &NoPlugins,
                    EngineConfig::new(48000, 512),
                )
                .unwrap(),
            )
        };
        let a = build();
        let b = build();
        let live = a.generation();
        assert!(ring(&b, live, id).is_none());
        assert_eq!(key_peak(&b, live, detector), None);
        assert_eq!(ring(&a, live, id).unwrap().observed, None);
        let mut driver = OfflineRenderer::new(a.clone(), 512).unwrap();
        driver.render_into(&mut [0.; 100], &mut [0.; 100]);
        let view = ring(&a, live, id).unwrap();
        assert_eq!(
            view.base,
            Value {
                plain: 0.,
                normalized: 0.5
            }
        );
        assert_eq!(view.normalized_range, [0.25, 0.5]);
        assert_eq!(
            view.observed,
            Some(Value {
                plain: -0.5,
                normalized: 0.25
            })
        );
        assert_eq!(
            view.routes,
            &[InsertRoute {
                source: (owner, 1),
                depth: -0.25,
                bipolar: false
            }]
        );
        assert_eq!(key_peak(&a, live, detector), Some((source, 0.)));
        assert_eq!(key_peak(&a, live, id.device), None);
        assert!(ring(&a, b.generation(), id).is_none());
        assert_eq!(key_peak(&a, b.generation(), detector), None);
    }
}
