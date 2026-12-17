// In a private checkout only, appended to the host's live_instrument test.
#[test]
fn forge_actual_dense_seek_manual() {
    const UID: &str = "vst3:52495a5a464f52474553594e00000001";
    const BEND: u32 = 0x46470103;
    const CUTOFF: u32 = 0x46470001;
    let path = std::path::PathBuf::from(std::env::var_os("FORGE_PROBE_BINARY").unwrap());
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok {
            plugins: scan_one(&path).unwrap(),
        },
    });
    let play = |block: usize, mode: &str| {
        let mut host = PluginHostService::new_with_clap(cache.clone());
        let id = PluginInstanceId::new();
        host.authorize_instrument(id, UID).unwrap();
        host.instantiate_with_id(UID, id).unwrap();
        let p = project_with_note(id, 8, 3600);
        let slot = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Clap {
                plugin_id: UID.into(),
                plugin_name: "Forge".into(),
                instance: id,
                state: None,
            },
        );
        let mut points = Vec::new();
        let mut point = |tick: u32, param: u32, value: f64| {
            points.push(json!({"tick":tick, "id":param, "value":value}));
        };
        if mode == "dense" {
            for t in 0..160 {
                point(t, CUTOFF, if t % 2 == 0 { 0.875 } else { 0.25 });
                point(t, BEND, if t % 3 == 0 { 0.75 } else { 0.5 });
            }
        } else {
            point(0, BEND, 0.5);
            if mode == "authored" {
                point(24, BEND, 0.875);
            }
            point(48, BEND, 0.25);
        }
        let steps = json!({"org.rizzdaw.live-params":{"version":1,"instance":id,"points":points}});
        let track = p.doc.tracks()[0]
            .as_ref()
            .clone()
            .with_devices(vec![Arc::new(slot)])
            .with_passthrough(Passthrough::from_json(steps.to_string()));
        let doc = p.doc.with_tracks(vec![Arc::new(track)]);
        let plan = compile(
            &doc,
            &p.media,
            &TestFactory::default(),
            &ClapPluginProvider::new(&host),
            cfg(block),
        )
        .unwrap();
        assert!(plan.report().is_clean());
        let mut renderer = rizz_engine::OfflineRenderer::new(Arc::new(plan), block).unwrap();
        let (mut left, mut right) = ([0.; 8192], [0.; 8192]);
        if mode == "dense" {
            assert_no_alloc(|| renderer.render_into(&mut left[..4096], &mut right[..4096]));
        } else {
            assert_no_alloc(|| renderer.render_into(&mut left[..600], &mut right[..600]));
            if mode == "manual" {
                host.set_param(id, BEND, 0.875).unwrap();
            }
            assert_no_alloc(|| renderer.render_into(&mut left[600..4096], &mut right[600..4096]));
        }
        renderer
            .handle_mut()
            .transport(TransportCmd::Seek(Ticks(8)))
            .unwrap();
        assert_no_alloc(|| renderer.render_into(&mut left[4096..], &mut right[4096..]));
        assert!(left.iter().chain(&right).all(|v| v.is_finite()));
        for half in left.chunks(4096) {
            assert!(half.iter().any(|v| v.abs() > 0.001));
        }
        left.iter()
            .zip(right)
            .map(|(l, r)| [l.to_bits(), r.to_bits()])
            .collect::<Vec<_>>()
    };
    let mismatch = |a: &Vec<[u32; 2]>, b: &Vec<[u32; 2]>| a.iter().zip(b).position(|(x, y)| x != y);
    let dense = play(25, "dense");
    let authored = play(25, "authored");
    let plain = play(25, "plain");
    assert_eq!(mismatch(&authored, &plain), Some(600));
    // Match the pre-seek DSP history. With an aligned manual edit, the
    // difference from an authored step can begin only on the second crossing
    // of tick 24, exactly 400 frames after seeking to tick 8.
    let expected = play(25, "manual");
    assert_eq!(mismatch(&expected, &plain), Some(600));
    assert_eq!(mismatch(&expected, &authored), Some(4096 + 400));
    let mut errors = vec![];
    for block in [64, 127, 256, 480, 512, 1024, 4096] {
        let d = play(block, "dense");
        let m = play(block, "manual");
        let dd = mismatch(&dense, &d);
        let md = mismatch(&expected, &m);
        println!(
            "block={block} dense={dd:?} manual={md:?} onset={:?}",
            mismatch(&plain, &m)
        );
        if dd.is_some() || md.is_some() {
            errors.push(block);
        }
    }
    assert!(errors.is_empty(), "mismatched partitions {errors:?}");
}
