//! Saved VST3 keys use the engine's ordinary insert dependencies. TestPlugins
//! deliberately cannot open this class; no scanner, binary or host is needed.
mod common;

use common::*;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::{BuiltinKind, DeviceKind, DeviceSlot, Document, TrackId};
use rizz_engine::mix::v2::{DeviceKey, Patch, Role, Send, Tap};
use rizz_engine::mix::validate_graph;
use rizz_engine::plugin_node::without_plugin_instances;
use rizz_engine::{
    CompileIssueKind, CompileReport, NodeKind, OfflineRenderer, RenderPlan, compile,
};
use rizz_persist::{Extensions, NoCodec, project};
use std::sync::Arc;

const UNKNOWN: &str = "vst3:0123456789ABCDEF0123456789ABCDEF";

fn key(slot: &DeviceSlot, source: TrackId, tap: Tap) -> DeviceKey {
    DeviceKey {
        device: slot.id(),
        source,
        tap,
    }
}

fn build(doc: &Document) -> Result<RenderPlan, CompileReport> {
    compile(
        doc,
        &TestMedia::default(),
        &TestFactory::default(),
        &TestPlugins::default(),
        cfg(64),
    )
}

#[test]
fn unavailable_vst3_keeps_the_aligned_key_but_passes_only_main_audio() {
    for delay_on_key in [false, true] {
        for (tap, muted, peak) in [
            (Tap::PreFader, true, 0.5),
            (Tap::PostFader, true, 0.),
            (Tap::PostFader, false, 0.5),
        ] {
            let mut p = Proj::new();
            let mut trigger = dc(0., 24000);
            trigger[17] = -0.5;
            let src = p.add_media(vec![trigger, dc(0., 24000)]);
            let dry = p.add_media(vec![impulse(24000), dc(0., 24000)]);
            let mut source = hard_left(track(vec![clip(src, 0, BEAT)])).with_mute(muted);
            let effect = plugin_slot(UNKNOWN);
            let binding = key(&effect, source.id(), tap);
            let mut chain = vec![];
            // The fixture compressor is a pure 64-frame delay. Exercise both
            // the detector delay and the compensating wait on the main path.
            let delay = builtin(BuiltinKind::Compressor);
            if delay_on_key {
                source = source.with_devices(vec![delay.into()]);
            } else {
                chain.push(delay.into());
            }
            chain.push(effect.into());
            let owner = hard_left(track(vec![clip(dry, 0, BEAT)])).with_devices(chain);
            let patch = Patch {
                device_keys: vec![binding],
                ..Patch::default()
            };
            // The dependency must reorder the two tracks, even without a processor.
            let target = p.add_track(patch.apply(&owner).unwrap());
            let source = p.add_track(source);
            validate_graph(&p.doc).unwrap();
            let plan = Arc::new(p.compile(64));
            assert_eq!(plan.nodes()[0].kind, NodeKind::Track(source));
            assert_eq!(plan.nodes()[1].kind, NodeKind::Track(target));
            assert_eq!(plan.nodes()[1].deps, [0]);
            assert_eq!(plan.output_latency(), 64);
            assert_eq!(plan.device_available(binding.device), Some(false));
            assert!(plan.report().warnings.iter().any(|w| {
                w.kind == CompileIssueKind::DeviceUnavailable && w.message.contains(UNKNOWN)
            }));

            let mut offline = OfflineRenderer::new(plan.clone(), 64).unwrap();
            let (mut l, mut r) = ([0.; 128], [0.; 128]);
            assert_no_alloc(|| offline.render_into(&mut l[..81], &mut r[..81]));
            assert_eq!(plan.device_key_peak(binding.device), Some((source, 0.)));
            assert_no_alloc(|| offline.render_into(&mut l[81..82], &mut r[81..82]));
            assert_eq!(plan.device_key_peak(binding.device), Some((source, peak)));
            assert_no_alloc(|| offline.render_into(&mut l[82..], &mut r[82..]));
            let mut expected = [0.; 128];
            expected[64] = 1.;
            if !muted {
                expected[81] = -0.5; // exactly one dry copy, never via the insert
            }
            assert_eq!(l, expected);
            assert_eq!(r, [0.; 128]);
        }
    }
}

#[test]
fn compensated_program_survives_detector_replacement() {
    for (replace, bypass) in [(false, false), (true, false), (true, true)] {
        let effect = builtin(BuiltinKind::Compressor).with_enabled(!bypass);
        check_handover(effect, replace, Tap::PostFader, true);
    }
}

#[test]
fn unavailable_program_survives_unchanged_recompile() {
    check_handover(plugin_slot(UNKNOWN), false, Tap::PreFader, false);
}

#[test]
fn unavailable_program_survives_detector_replacement() {
    for (replace, bypass) in [(false, false), (true, false), (true, true)] {
        let effect = plugin_slot(UNKNOWN).with_enabled(!bypass);
        check_handover(effect, replace, Tap::PostFader, false);
    }
}

fn check_handover(effect: DeviceSlot, replace: bool, new_tap: Tap, available: bool) {
    // R7 handover, through the live plan-swap path. Both sources have the
    // same latency. The marker only exists in the insert delay at the swap.
    let mut p = Proj::new();
    let mut source = || {
        let delay = builtin(BuiltinKind::Compressor);
        p.add_track(track(vec![]).with_devices(vec![delay.into()]))
    };
    let first = source();
    let second = source();
    let mut marker = dc(0., 24000);
    marker[93] = 0.25;
    let media = p.add_media(vec![marker, dc(0., 24000)]);
    let owner =
        hard_left(track(vec![clip(media, 0, BEAT)])).with_devices(vec![effect.clone().into()]);
    let route = |source, tap| {
        Patch {
            device_keys: vec![key(&effect, source, tap)],
            ..Patch::default()
        }
        .apply(&owner)
        .unwrap()
    };
    p.add_track(route(first, Tap::PreFader));
    let before = p.compile(64);
    let latency = before.output_latency();
    assert_eq!(before.device_available(effect.id()), Some(available));
    if !available {
        assert_eq!(latency, 64);
    }
    assert!(latency >= 64);
    let reference = render(p.compile(64), 64, 320);
    assert_eq!(reference.0[93 + latency], 0.25);
    let mut player = OfflineRenderer::new(Arc::new(before), 64).unwrap();
    let (mut left, mut right) = ([0.; 320], [0.; 320]);
    assert_no_alloc(|| player.render_into(&mut left[..128], &mut right[..128]));
    p.replace_track(if replace {
        route(second, Tap::PreFader)
    } else {
        route(first, new_tap)
    });
    let next = Arc::new(p.compile(64));
    assert_eq!(next.device_available(effect.id()), Some(available));
    assert_eq!(next.output_latency(), latency);
    player.handle_mut().submit_plan(next.clone()).unwrap();
    assert_no_alloc(|| player.render_into(&mut left[128..], &mut right[128..]));
    assert!(Arc::ptr_eq(
        player.engine_mut().active_plan().unwrap(),
        &next
    ));
    let tap = if replace { Tap::PreFader } else { new_tap };
    assert_eq!(
        left[93 + latency],
        0.25,
        "replace={replace} tap={tap:?} available={available}"
    );
    assert_eq!(left.as_slice(), reference.0);
    assert_eq!(right.as_slice(), reference.1);
}

#[test]
fn unknown_class_still_participates_in_self_and_transitive_cycle_checks() {
    let mut p = Proj::new();
    let effect = plugin_slot(UNKNOWN);
    let owner = track(vec![]).with_devices(vec![effect.clone().into()]);
    let bus = track(vec![]);
    let source = track(vec![]);
    let send = Send {
        target: source.id(),
        db: -6.,
        tap: Tap::PreFader,
    };
    p.add_track(
        Patch {
            role: Role::Group,
            sends: vec![send],
            ..Patch::default()
        }
        .apply(&bus)
        .unwrap(),
    );
    p.add_track(
        Patch {
            role: Role::Return,
            ..Patch::default()
        }
        .apply(&source)
        .unwrap(),
    );
    let mut patch = Patch {
        output: Some(bus.id()),
        ..Patch::default()
    };
    p.add_track(patch.apply(&owner).unwrap());
    validate_graph(&p.doc).unwrap();
    for id in [owner.id(), source.id()] {
        // Owner → group → return → owner, or a direct self-key.
        patch.device_keys = vec![key(&effect, id, Tap::PostFader)];
        p.replace_track(patch.apply(&owner).unwrap());
        assert!(validate_graph(&p.doc).unwrap_err().contains("cycle"));
        let Err(report) = build(&p.doc) else {
            panic!("compiled feedback")
        };
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.kind == CompileIssueKind::Validation && e.message.contains("cycle"))
        );
    }
}

#[test]
fn replacing_one_key_keeps_parallel_sibling_dependencies() {
    let mut p = Proj::new();
    let first = plugin_slot(UNKNOWN);
    let sibling = plugin_slot(UNKNOWN);
    let reverse = plugin_slot(UNKNOWN);
    let a = track(vec![]).with_devices(vec![reverse.clone().into()]);
    let b = track(vec![]).with_devices(vec![first.clone().into(), sibling.clone().into()]);
    let c = p.add_track(track(vec![]));
    p.add_track(a.clone());
    let mut patch = Patch {
        device_keys: vec![
            key(&first, a.id(), Tap::PostFader),
            key(&sibling, a.id(), Tap::PreFader),
        ],
        ..Patch::default()
    };
    p.add_track(patch.apply(&b).unwrap());
    validate_graph(&p.doc).unwrap();
    patch.disconnect_key(first.id());
    patch.device_keys.push(key(&first, c, Tap::PostFader));
    p.replace_track(patch.apply(&b).unwrap());
    validate_graph(&p.doc).unwrap();
    // The sibling still reads A. Allowing B to feed A would create feedback.
    p.replace_track(
        Patch {
            device_keys: vec![key(&reverse, b.id(), Tap::PreFader)],
            ..Patch::default()
        }
        .apply(&a)
        .unwrap(),
    );
    assert!(validate_graph(&p.doc).unwrap_err().contains("cycle"));
    patch.disconnect_key(sibling.id());
    p.replace_track(patch.apply(&b).unwrap());
    validate_graph(&p.doc).unwrap();
}

#[test]
fn feedback_crosses_output_second_send_duck_builtin_and_hosted_keys() {
    let mut p = Proj::new();
    let head = plugin_slot(UNKNOWN);
    let tail = plugin_slot(UNKNOWN);
    let gate = builtin(BuiltinKind::Gate);
    let bus = track(vec![]);
    let fx = track(vec![]);
    let duck = track(vec![]);
    let gated = track(vec![]).with_devices(vec![gate.clone().into()]);
    let a = track(vec![]).with_devices(vec![head.clone().into()]);
    let end = track(vec![]).with_devices(vec![tail.clone().into()]);
    let mut route = Patch {
        output: Some(bus.id()),
        ..Patch::default()
    };
    p.add_track(route.apply(&a).unwrap());
    let group = Patch {
        role: Role::Group,
        sends: vec![
            // A missing imported first destination cannot hide a live second edge.
            Send {
                target: TrackId::new(),
                db: -3.,
                tap: Tap::PostFader,
            },
            Send {
                target: fx.id(),
                db: -6.,
                tap: Tap::PreFader,
            },
        ],
        ..Patch::default()
    };
    p.add_track(group.apply(&bus).unwrap());
    let ret = Patch {
        role: Role::Return,
        ..Patch::default()
    };
    p.add_track(ret.apply(&fx).unwrap());
    let side = Patch {
        duck_from: Some(fx.id()),
        ..Patch::default()
    };
    p.add_track(side.apply(&duck).unwrap());
    let builtin_key = Patch {
        device_keys: vec![key(&gate, duck.id(), Tap::PreFader)],
        ..Patch::default()
    };
    p.add_track(builtin_key.apply(&gated).unwrap());
    p.add_track(end.clone());
    route.device_keys.push(key(&head, end.id(), Tap::PostFader));
    p.replace_track(route.apply(&a).unwrap());
    validate_graph(&p.doc).unwrap();
    let last = Patch {
        device_keys: vec![key(&tail, gated.id(), Tap::PreFader)],
        ..Patch::default()
    };
    p.replace_track(last.apply(&end).unwrap());
    assert!(validate_graph(&p.doc).unwrap_err().contains("cycle"));
    let Err(report) = build(&p.doc) else {
        panic!("compiled mixed-edge feedback")
    };
    assert!(
        report
            .errors
            .iter()
            .any(|issue| issue.kind == CompileIssueKind::Validation
                && issue.message.contains("cycle"))
    );
    route.disconnect_key(head.id());
    p.replace_track(route.apply(&a).unwrap());
    validate_graph(&p.doc).unwrap();
}

#[test]
fn key_permission_does_not_extend_to_arbitrary_hosted_inserts() {
    for id in ["test.latency64", "test.vst3:effect"] {
        let slot = plugin_slot(id);
        let patch = Patch {
            device_keys: vec![key(&slot, TrackId::new(), Tap::PreFader)],
            ..Patch::default()
        };
        let owner = track(vec![]).with_devices(vec![slot.into()]);
        assert!(patch.apply(&owner).is_err());
    }
}

#[test]
fn clap_keys_bind_class_and_instance_and_survive_offline_retirement() {
    use rizz_engine::mix::v2::ClapKeyBinding;
    let mut p = Proj::new();
    let src = p.add_track(track(vec![]));
    let slot = plugin_slot("org.example.detector");
    let DeviceKind::Clap {
        instance,
        plugin_id,
        ..
    } = slot.kind()
    else {
        unreachable!()
    };
    let binding = ClapKeyBinding {
        device: slot.id(),
        instance: *instance,
        plugin_id: plugin_id.clone(),
    };
    let owner = track(vec![]).with_devices(vec![slot.clone().into()]);
    let mut patch = Patch {
        device_keys: vec![key(&slot, src, Tap::PostFader)],
        clap_keys: vec![binding.clone()],
        ..Patch::default()
    };
    let id = p.add_track(patch.apply(&owner).unwrap());
    let bytes = project::encode_rizz(&p.doc, &Extensions::default(), &NoCodec).unwrap();
    let saved = project::decode_rizz(&bytes, &NoCodec).unwrap();
    let doc = &saved.document;
    assert_eq!(Patch::read(doc.track(id).unwrap()).unwrap(), patch);
    let plan = build(doc).unwrap();
    assert_eq!(plan.device_available(slot.id()), Some(false));
    assert_eq!(plan.device_key_peak(slot.id()), Some((src, 0.)));
    let retiring = without_plugin_instances(doc, [*instance]);
    assert_eq!(
        Patch::read(retiring.track(id).unwrap()).unwrap(),
        Patch::default()
    );
    assert_eq!(Patch::read(doc.track(id).unwrap()).unwrap(), patch);
    let mut wrong = patch.clone();
    wrong.clap_keys[0].plugin_id.push_str(".replacement");
    assert!(wrong.apply(&owner).is_err());
    wrong.clap_keys[0] = binding.clone();
    wrong.clap_keys[0].instance = rizz_core::PluginInstanceId::new();
    assert!(wrong.apply(&owner).is_err());
    wrong.clap_keys = vec![binding.clone(), binding];
    assert!(wrong.apply(&owner).is_err());
    patch.disconnect_key(slot.id());
    let repaired = patch.apply(doc.track(id).unwrap()).unwrap();
    assert_eq!(Patch::read(&repaired).unwrap(), Patch::default());
    assert!(
        !repaired
            .passthrough()
            .as_json()
            .unwrap()
            .contains("clap_keys")
    );
}

#[test]
fn missing_source_disables_the_edge_but_only_disconnect_erases_the_saved_key() {
    let mut p = Proj::new();
    let source = p.add_track(track(vec![]));
    let slot = plugin_slot(UNKNOWN);
    let binding = key(&slot, source, Tap::PreFader);
    let patch = Patch {
        device_keys: vec![binding],
        ..Patch::default()
    };
    let owner = track(vec![]).with_devices(vec![slot.clone().into()]);
    let id = p.add_track(patch.apply(&owner).unwrap());
    let bytes = project::encode_rizz(&p.doc, &Extensions::default(), &NoCodec).unwrap();
    let saved = project::decode_rizz(&bytes, &NoCodec).unwrap();
    let track = saved.document.track(id).unwrap();
    assert_eq!(track.devices()[0].as_ref(), &slot);
    assert_eq!(Patch::read(track).unwrap(), patch);
    assert_eq!(
        build(&saved.document).unwrap().device_key_peak(slot.id()),
        Some((source, 0.))
    );

    let missing = saved
        .document
        .as_ref()
        .clone()
        .with_tracks(vec![track.clone()]);
    validate_graph(&missing).unwrap();
    let plan = build(&missing).unwrap();
    assert_eq!(plan.device_key_peak(slot.id()), None);
    assert!(plan.nodes()[0].deps.is_empty());
    assert!(plan.report().warnings.iter().any(|w| {
        w.kind == CompileIssueKind::Validation
            && w.message.contains("device key source")
            && w.message.contains(&source.to_string())
    }));
    assert_eq!(Patch::read(missing.track(id).unwrap()).unwrap(), patch);

    // Save with the original extensions still present. They must not revive
    // the disconnected edge when the original source exists at reopen.
    let disconnected = Patch::default().apply(track).unwrap();
    let edited = saved.document.as_ref().clone().with_tracks(vec![
        saved.document.track(source).unwrap().clone(),
        disconnected.into(),
    ]);
    let bytes = project::encode_rizz(&edited, &saved.extensions, &NoCodec).unwrap();
    let reopened = project::decode_rizz(&bytes, &NoCodec).unwrap().document;
    assert!(
        Patch::read(reopened.track(id).unwrap())
            .unwrap()
            .device_keys
            .is_empty()
    );
    let plan = build(&reopened).unwrap();
    assert_eq!(plan.device_available(slot.id()), Some(false));
    assert_eq!(plan.device_key_peak(slot.id()), None);
    assert!(plan.nodes()[1].deps.is_empty());
    assert!(
        !plan
            .report()
            .warnings
            .iter()
            .any(|w| w.kind == CompileIssueKind::Validation)
    );
}

#[test]
fn restart_removes_only_the_retiring_key_and_preserves_the_saved_document() {
    let mut p = Proj::new();
    let first = p.add_track(track(vec![]));
    let second = p.add_track(track(vec![]));
    let retire = plugin_slot(UNKNOWN);
    let keep = plugin_slot(UNKNOWN);
    let gate = builtin(BuiltinKind::Gate);
    let DeviceKind::Clap { instance, .. } = retire.kind() else {
        unreachable!()
    };
    let instance = *instance;
    let removed = key(&retire, first, Tap::PostFader);
    let retained = key(&keep, second, Tap::PreFader);
    let native = key(&gate, second, Tap::PostFader);
    let patch = Patch {
        device_keys: vec![retained, removed, native],
        position: Some([27., 14.]),
        ..Patch::default()
    };
    let owner = track(vec![]).with_devices(vec![keep.into(), retire.into(), gate.into()]);
    let id = p.add_track(patch.apply(&owner).unwrap());
    let original = p.doc.clone();
    let transient = without_plugin_instances(&p.doc, [instance]);
    let track = transient.track(id).unwrap();
    assert_eq!(
        track.devices().iter().map(|d| d.id()).collect::<Vec<_>>(),
        [retained.device, native.device]
    );
    assert_eq!(
        Patch::read(track).unwrap(),
        Patch {
            device_keys: vec![retained, native],
            ..patch.clone()
        }
    );
    validate_graph(&transient).unwrap();
    let plan = build(&transient).unwrap();
    assert_eq!(plan.device_available(removed.device), None);
    assert_eq!(plan.device_key_peak(retained.device), Some((second, 0.)));
    assert_eq!(plan.device_key_peak(native.device), Some((second, 0.)));
    assert_eq!(p.doc, original);
    assert_eq!(Patch::read(p.doc.track(id).unwrap()).unwrap(), patch);
    assert_eq!(
        build(&p.doc).unwrap().device_key_peak(removed.device),
        Some((first, 0.))
    );
}
