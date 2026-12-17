//! Control-thread retirement decisions against a submitted plan.
mod common;

use common::{Proj, plugin_slot, track};
use rizz_core::{DeviceKind, DeviceSlot, PluginInstanceId, TrackId};
use rizz_engine::mix::v2::{DeviceKey, Patch, Tap};
use rizz_engine::plugin_node::{plugin_key_changes, without_plugin_instances};
use std::sync::Arc;

fn instance(slot: &DeviceSlot) -> PluginInstanceId {
    let DeviceKind::Clap { instance, .. } = slot.kind() else {
        unreachable!()
    };
    *instance
}

#[test]
fn resolved_intent_survives_refusal_and_tracks_master_moves() {
    let mut p = Proj::new();
    let slot = Arc::new(plugin_slot("test.latency0"));
    let id = instance(&slot);
    let owner = track(vec![]).with_devices(vec![slot.clone()]);
    p.add_track(owner.clone());
    let source = p.add_track(track(vec![]));
    let other = p.add_track(track(vec![]));
    let ordinary = p.compile(128);
    assert!(!ordinary.plugin_key_requested(slot.id()));
    assert_eq!(ordinary.plugin_checkout_error(slot.id()), None);
    let keyed = |source, tap| {
        Patch {
            device_keys: vec![DeviceKey {
                device: slot.id(),
                source,
                tap,
            }],
            ..Default::default()
        }
        .apply(&owner)
        .unwrap()
    };
    p.replace_track(keyed(source, Tap::PreFader));
    let requested = p.doc.clone();
    assert_eq!(plugin_key_changes(&ordinary, &p.doc).unwrap(), vec![id]);
    // The generic provider refuses the auxiliary, but owns a live processor.
    let refused = p.compile(128);
    assert!(refused.plugin_key_requested(slot.id()));
    assert_eq!(refused.device_available(slot.id()), Some(true));
    assert!(refused.device_key_refusal(slot.id()).is_some());
    assert_eq!(refused.plugin_checkout_error(slot.id()), None);
    assert!(plugin_key_changes(&refused, &p.doc).unwrap().is_empty());
    for (src, tap) in [(source, Tap::PostFader), (other, Tap::PreFader)] {
        p.replace_track(keyed(src, tap));
        assert!(plugin_key_changes(&refused, &p.doc).unwrap().is_empty());
    }
    p.replace_track(keyed(TrackId::new(), Tap::PreFader));
    assert!(plugin_key_changes(&ordinary, &p.doc).unwrap().is_empty());
    assert_eq!(plugin_key_changes(&refused, &p.doc).unwrap(), vec![id]);
    let dry = without_plugin_instances(&p.doc, [id]);
    let master = dry
        .master()
        .as_ref()
        .clone()
        .with_devices(vec![slot.clone()]);
    p.doc = dry.with_master(Arc::new(master));
    assert_eq!(plugin_key_changes(&refused, &p.doc).unwrap(), vec![id]);
    let master_plan = p.compile(128);
    assert_eq!(
        plugin_key_changes(&master_plan, &requested).unwrap(),
        vec![id]
    );
}

#[test]
fn checkout_error_is_distinct_from_key_refusal_and_builtin_routing() {
    let mut p = Proj::new();
    let source = p.add_track(track(vec![]));
    let missing = Arc::new(plugin_slot("missing"));
    let builtin = Arc::new(common::builtin(rizz_core::BuiltinKind::Compressor));
    let owner = track(vec![]).with_devices(vec![missing.clone(), builtin.clone()]);
    p.add_track(owner.clone());
    let ordinary = p.compile(128);
    let id = missing.id();
    assert!(!ordinary.plugin_key_requested(id));
    let reason = ordinary.plugin_checkout_error(id).unwrap();
    assert!(!reason.is_empty());

    let patch = Patch {
        device_keys: [id, builtin.id()]
            .map(|device| DeviceKey {
                device,
                source,
                tap: Tap::PreFader,
            })
            .to_vec(),
        ..Default::default()
    };
    p.replace_track(patch.apply(&owner).unwrap());
    let keyed = p.compile(128);
    assert!(keyed.plugin_key_requested(id));
    assert_eq!(keyed.device_available(id), Some(false));
    assert_eq!(keyed.plugin_checkout_error(id), Some(reason));
    assert_eq!(keyed.device_key_refusal(id), None);
    assert!(keyed.device_key_peak(builtin.id()).is_some());
    for other in [builtin.id(), rizz_core::DeviceId::new()] {
        assert!(!keyed.plugin_key_requested(other));
        assert_eq!(keyed.plugin_checkout_error(other), None);
    }
}

#[test]
fn dry_or_replaced_processor_needs_no_retirement() {
    for name in ["missing", "test.latency1"] {
        let mut p = Proj::new();
        let source = p.add_track(track(vec![]));
        let slot = plugin_slot(name);
        let device = slot.id();
        let owner = track(vec![]).with_devices(vec![Arc::new(slot)]);
        p.add_track(owner.clone());
        let plan = p.compile(128);
        let mut wet = Patch {
            device_keys: vec![DeviceKey {
                device,
                source,
                tap: Tap::PreFader,
            }],
            ..Default::default()
        }
        .apply(&owner)
        .unwrap();
        if name != "missing" {
            wet = wet.with_devices(vec![Arc::new(DeviceSlot::new(
                device,
                plugin_slot(name).kind().clone(),
            ))]);
        }
        p.replace_track(wet);
        assert!(plugin_key_changes(&plan, &p.doc).unwrap().is_empty());
    }
}

#[test]
fn transition_removes_only_retiring_bindings_and_preserves_invalid_input() {
    let mut p = Proj::new();
    let source = p.add_track(track(vec![]));
    let a = Arc::new(plugin_slot("test.latency0"));
    let b = Arc::new(plugin_slot("test.latency1"));
    let owner = track(vec![]).with_devices(vec![a.clone(), b.clone()]);
    let mut patch = Patch {
        device_keys: [a.id(), b.id()]
            .map(|device| DeviceKey {
                device,
                source,
                tap: Tap::PostFader,
            })
            .to_vec(),
        ..Default::default()
    };
    let wet = patch.apply(&owner).unwrap();
    p.add_track(wet.clone());
    let plan = p.compile(128);
    let transition = without_plugin_instances(&p.doc, [instance(&a)]);
    assert_eq!(Patch::read(&p.doc.tracks()[1]).unwrap(), patch);
    patch.device_keys.remove(0);
    let remaining = &transition.tracks()[1];
    assert_eq!(Patch::read(remaining).unwrap(), patch);
    assert_eq!(remaining.devices().len(), 1);
    assert!(Arc::ptr_eq(&remaining.devices()[0], &b));
    assert!(plugin_key_changes(&plan, &transition).unwrap().is_empty());
    p.doc = transition;
    let dry = p.compile(128);
    p.replace_track(wet.clone());
    assert!(plugin_key_changes(&dry, &p.doc).unwrap().is_empty());
    p.replace_track(wet.with_devices(vec![a.clone()]));
    let invalid = without_plugin_instances(&p.doc, [instance(&a)]);
    assert!(plugin_key_changes(&plan, &invalid).is_err());
}
