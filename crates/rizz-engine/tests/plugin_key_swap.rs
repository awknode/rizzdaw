//! B4: a live VST3 checkout can carry across plans only for the same key intent.
#![cfg(any(windows, target_os = "linux"))]

mod common;
#[path = "../../rizz-plugin-clap/tests/common/vst_fixture.rs"]
mod vst_fixture;

use common::*;
use rizz_core::engine_api::EngineCommandSink;
use rizz_core::{DeviceId, DeviceKind, DeviceSlot, Document, PluginInstanceId};
use rizz_engine::mix::v2::{DeviceKey, Patch, Tap};
use rizz_engine::plugin_node::ClapPluginProvider;
use rizz_engine::{CompileIssueKind, Engine, RenderPlan, compile, recompile};
use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
use rizz_plugin_clap::host_service::{PluginHostEvent, PluginHostService};
use rizz_plugin_clap::scan_one;
use std::sync::Arc;
use vst_fixture::{AUXES, SIDECHAIN, fixture};

const BLOCK: usize = 128;

fn project(
    plugin: &str,
) -> (
    PluginHostService,
    PluginInstanceId,
    Proj,
    Document,
    Document,
) {
    let path = fixture();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(path).unwrap(),
        status: EntryStatus::Ok {
            plugins: scan_one(path).unwrap(),
        },
    });
    let mut host = PluginHostService::new_with_clap(cache);
    let instance = host.instantiate(plugin).unwrap();
    let device = DeviceId::new();
    let slot = DeviceSlot::new(
        device,
        DeviceKind::Clap {
            plugin_id: plugin.into(),
            plugin_name: plugin.into(),
            instance,
            state: None,
        },
    );
    let mut p = Proj::new();
    let key = p.add_media(vec![dc(0.25, 24_000), dc(0., 24_000)]);
    let source = p.add_track(track(vec![clip(key, 0, BEAT)]).with_mute(true));
    let main = p.mono(dc(0.25, 24_000));
    let bare = hard_left(track(vec![clip(main, 0, BEAT)]));
    p.add_track(bare.clone());
    let removal = p.doc.clone();
    let wet = bare.with_devices(vec![Arc::new(slot)]);
    p.replace_track(wet.clone());
    let ordinary = p.doc.clone();
    let patch = Patch {
        device_keys: vec![DeviceKey {
            device,
            source,
            tap: Tap::PreFader,
        }],
        ..Default::default()
    };
    p.replace_track(patch.apply(&wet).unwrap());
    (host, instance, p, ordinary, removal)
}

fn process(engine: &mut Engine) -> f32 {
    let (mut left, mut right) = ([0.; BLOCK], [0.; BLOCK]);
    assert_no_alloc(|| engine.process_block(&mut [&mut left, &mut right], BLOCK));
    left[BLOCK - 1]
}

#[test]
fn sidechain_layout_changes_require_retirement_in_both_directions() {
    let (mut host, instance, p, ordinary, removal) = project(SIDECHAIN);
    let device = p.doc.tracks()[1].devices()[0].id();
    let config = cfg(BLOCK);
    let factory = TestFactory::default();
    let rebuild = |host: &PluginHostService, doc: &Document, previous: &RenderPlan| {
        recompile(
            doc,
            &p.media,
            &factory,
            &ClapPluginProvider::new(host),
            config,
            previous,
        )
    };
    let parts = Engine::create(config).unwrap();
    let (mut engine, mut handle, mut retired) = (parts.engine, parts.handle, parts.retired);
    let mut plan = Arc::new(
        compile(
            &p.doc,
            &p.media,
            &factory,
            &ClapPluginProvider::new(&host),
            config,
        )
        .unwrap(),
    );
    handle.submit_plan(plan.clone()).unwrap();
    engine.start_without_fade();
    // Main × 0.5, plus key × 0.25 only while input 1 is enabled.
    // Both differ from the dry removal plan (0.25).
    assert_eq!(process(&mut engine), 0.1875);
    for (current, next, expected, after) in [
        (&p.doc, &ordinary, 0.1875, 0.125),
        (&ordinary, &p.doc, 0.125, 0.1875),
    ] {
        assert!(plan.report().is_clean(), "{}", plan.report());
        let carried = Arc::new(rebuild(&host, current, &plan).unwrap());
        assert!(carried.report().is_clean(), "{}", carried.report());
        assert_eq!(plan.device_key_refusal(device), None);
        assert_eq!(carried.device_key_refusal(device), None);
        handle.submit_plan(carried.clone()).unwrap();
        drop(plan);
        assert_eq!(process(&mut engine), expected);
        assert_eq!(retired.drain(), 1);
        let released = PluginHostEvent::ProcessorReleased { instance };
        assert!(!host.poll().contains(&released));
        assert_eq!(host.checked_out_instances(), [instance]);

        let busy = |host: &PluginHostService, previous: &RenderPlan| {
            let err = rebuild(host, next, previous).expect_err("cannot change a live bus layout");
            assert_eq!(
                err.errors[0].kind,
                CompileIssueKind::ProcessorBusy(instance)
            );
        };
        busy(&host, &carried);
        assert_eq!(
            process(&mut engine),
            expected,
            "failed compile disturbed live layout"
        );
        let bare = Arc::new(rebuild(&host, &removal, &carried).unwrap());
        handle.submit_plan(bare.clone()).unwrap();
        drop(carried);
        assert_eq!(process(&mut engine), 0.25);
        busy(&host, &bare); // Installed removal still leaves the old plan in retirement.
        assert_eq!(retired.drain(), 1);
        assert!(host.poll().contains(&released));
        assert!(!host.is_active(instance));

        plan = Arc::new(rebuild(&host, next, &bare).unwrap());
        assert!(plan.report().is_clean(), "{}", plan.report());
        assert!(host.is_active(instance));
        handle.submit_plan(plan.clone()).unwrap();
        assert_eq!(process(&mut engine), after);
        assert_eq!(retired.drain(), 1);
    }
    drop(plan);
    drop(engine);
    assert!(
        host.poll()
            .contains(&PluginHostEvent::ProcessorReleased { instance })
    );
}

// Each edit must install its own graph while retaining the one live checkout.
fn check_carries(
    host: &mut PluginHostService,
    instance: PluginInstanceId,
    p: &Proj,
    edits: &[(&Document, f32)],
) {
    let config = cfg(BLOCK);
    let factory = TestFactory::default();
    let parts = Engine::create(config).unwrap();
    let (mut engine, mut handle, mut retired) = (parts.engine, parts.handle, parts.retired);
    let first = compile(
        &p.doc,
        &p.media,
        &factory,
        &ClapPluginProvider::new(host),
        config,
    )
    .unwrap();
    assert!(first.report().is_clean(), "{}", first.report());
    handle.submit_plan(Arc::new(first)).unwrap();
    engine.start_without_fade();
    assert_eq!(process(&mut engine), 0.1875);
    let released = PluginHostEvent::ProcessorReleased { instance };
    for &(doc, expected) in edits {
        let next = recompile(
            doc,
            &p.media,
            &factory,
            &ClapPluginProvider::new(host),
            config,
            engine.active_plan().unwrap(),
        )
        .unwrap();
        assert!(next.report().is_clean(), "{}", next.report());
        let generation = next.generation();
        handle.submit_plan(Arc::new(next)).unwrap();
        assert_eq!(process(&mut engine), expected);
        assert_eq!(engine.active_plan().unwrap().generation(), generation);
        assert_eq!(retired.drain(), 1);
        assert!(!host.poll().contains(&released));
        assert_eq!(host.checked_out_instances(), [instance]);
        assert!(host.is_active(instance));
    }
    drop(engine);
    assert!(host.poll().contains(&released));
    assert!(host.checked_out_instances().is_empty());
}

#[test]
fn source_and_tap_edits_reroute_the_same_sidechain_checkout() {
    let (mut host, instance, mut p, _, _) = project(SIDECHAIN);
    let main = p.doc.tracks()[1].clone();
    let media = p.add_media(vec![dc(-0.25, 24_000), dc(0., 24_000)]);
    let alternate = p.add_track(track(vec![clip(media, 0, BEAT)]).with_mute(true));
    let initial = p.doc.clone();
    let mut patch = Patch::read(&main).unwrap();
    patch.device_keys[0].source = alternate;
    p.replace_track(patch.apply(&main).unwrap());
    let changed_source = p.doc.clone();
    patch.device_keys[0].tap = Tap::PostFader;
    p.replace_track(patch.apply(&main).unwrap());
    let changed_tap = std::mem::replace(&mut p.doc, initial);
    // The negative pre-fader signal subtracts 1/16. Post-fader sees the mute.
    check_carries(
        &mut host,
        instance,
        &p,
        &[
            (&changed_source, 0.0625),
            (&changed_tap, 0.125),
            (&changed_source, 0.0625),
            (&p.doc, 0.1875),
        ],
    );
}

fn bypassed(p: &Proj) -> Document {
    let mut tracks = p.doc.tracks().to_vec();
    let slot = tracks[1].devices()[0].as_ref().clone().with_enabled(false);
    tracks[1] = Arc::new(
        tracks[1]
            .as_ref()
            .clone()
            .with_devices(vec![Arc::new(slot)]),
    );
    p.doc.clone().with_tracks(tracks)
}

#[test]
fn bypass_and_reenable_keep_the_keyed_checkout() {
    let (mut host, instance, p, _, _) = project(SIDECHAIN);
    check_carries(
        &mut host,
        instance,
        &p,
        &[(&bypassed(&p), 0.25), (&p.doc, 0.1875)],
    );
}

#[test]
fn skipped_bypassed_predecessor_transfers_its_checkout_to_the_winner() {
    let (mut host, instance, p, _, _) = project(SIDECHAIN);
    let factory = TestFactory::default();
    let provider = ClapPluginProvider::new(&host);
    let config = cfg(BLOCK);
    let parts = Engine::create(config).unwrap();
    let (mut engine, mut handle, mut retired) = (parts.engine, parts.handle, parts.retired);
    let first = compile(&bypassed(&p), &p.media, &factory, &provider, config).unwrap();
    assert!(first.report().is_clean(), "{}", first.report());
    assert_eq!(host.checked_out_instances(), [instance]);
    let winner = recompile(&p.doc, &p.media, &factory, &provider, config, &first).unwrap();
    assert!(winner.report().is_clean(), "{}", winner.report());
    let generation = winner.generation();
    // Neither plan has rendered. Only the skipped plan owns a native processor.
    handle.submit_plan(Arc::new(first)).unwrap();
    handle.submit_plan(Arc::new(winner)).unwrap();
    engine.start_without_fade();
    assert_eq!(process(&mut engine), 0.1875);
    assert_eq!(engine.active_plan().unwrap().generation(), generation);
    assert_eq!(retired.drain(), 1);
    let released = PluginHostEvent::ProcessorReleased { instance };
    assert!(!host.poll().contains(&released));
    assert_eq!(host.checked_out_instances(), [instance]);
    assert_eq!(process(&mut engine), 0.1875);
    drop(engine);
    assert!(host.poll().contains(&released));
    assert!(host.checked_out_instances().is_empty());
}

#[test]
fn refused_auxiliary_carries_unkeyed_processing_and_warning() {
    // AUXES advertises input 1 but rejects its activation on the real component.
    let (mut host, instance, p, _, _) = project(AUXES);
    let device = p.doc.tracks()[1].devices()[0].id();
    let source = p.doc.tracks()[0].id();
    let factory = TestFactory::default();
    let provider = ClapPluginProvider::new(&host);
    let config = cfg(BLOCK);
    let parts = Engine::create(config).unwrap();
    let (mut engine, mut handle, mut retired) = (parts.engine, parts.handle, parts.retired);
    let first = Arc::new(compile(&p.doc, &p.media, &factory, &provider, config).unwrap());
    handle.submit_plan(first.clone()).unwrap();
    engine.start_without_fade();
    let check_block = |engine: &mut Engine| {
        let (mut left, mut right) = ([0.; BLOCK], [0.; BLOCK]);
        assert_no_alloc(|| engine.process_block(&mut [&mut left, &mut right], BLOCK));
        assert_eq!(
            left, [0.125; BLOCK],
            "fallback must still process main audio"
        );
        assert_eq!(right, [0.; BLOCK]);
    };
    check_block(&mut engine);
    let reason = first.device_key_refusal(device).unwrap().to_owned();
    assert!(!reason.is_empty());
    assert_eq!(first.device_key_peak(device), Some((source, 0.25)));
    // A pre-linked plan needs the installed predecessor to supply its processor.
    let carried = recompile(&p.doc, &p.media, &factory, &provider, config, &first).unwrap();
    for plan in [first.as_ref(), &carried] {
        assert_eq!(plan.device_key_refusal(device), Some(reason.as_str()));
        assert!(
            plan.report().warnings.iter().any(|issue| {
                let message = issue.message.to_ascii_lowercase();
                message.contains("sidechain")
                    && message.contains("unkeyed")
                    && issue.message.contains(reason.as_str())
            }),
            "{}",
            plan.report()
        );
    }
    handle.submit_plan(Arc::new(carried)).unwrap();
    drop(first);
    check_block(&mut engine);
    let installed = engine.active_plan().unwrap();
    assert_eq!(installed.device_key_refusal(device), Some(reason.as_str()));
    assert_eq!(installed.device_key_peak(device), Some((source, 0.25)));
    assert_eq!(retired.drain(), 1);
    assert!(
        !host
            .poll()
            .contains(&PluginHostEvent::ProcessorReleased { instance })
    );
    assert_eq!(host.checked_out_instances(), [instance]);
    drop(engine);
    assert!(
        host.poll()
            .contains(&PluginHostEvent::ProcessorReleased { instance })
    );
}
