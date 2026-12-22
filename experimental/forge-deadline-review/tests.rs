use super::*;

#[test]
fn adapters_keep_warmup_origin_and_variable_tails_without_guessing_heap() {
    use std::time::Duration;
    let times = [10_000_000, 1, 10_000_001].map(Duration::from_nanos);
    let blocks = review::forge_window(32, 480, &times).unwrap();
    let reports = analyze(48_000, &blocks).unwrap();
    let all = &reports["all"];
    assert_eq!(all.service_misses.start_frame, Some(15_360));
    assert_eq!(
        (all.service_misses.longest, all.heap_calls, all.scheduled),
        (1, 0, 0)
    );
    let lab = review::forge_lab(0, &[(127, 30_000), (1, 30_000)]).unwrap();
    assert_eq!(
        analyze(48_000, &lab).unwrap()["all"]
            .service_misses
            .start_frame,
        Some(127)
    );
    assert!(review::forge_window(usize::MAX, 2, &times).is_err());
    assert!(review::forge_window(0, 1, &[Duration::MAX]).is_err());
}

fn call(frame: u64, frames: u32, service_ns: u64) -> Block<'static> {
    Block {
        frame,
        frames,
        service_ns,
        segment: "held",
        heap: None,
        schedule: None,
    }
}

#[test]
fn nearest_rank_does_not_destroy_original_order() {
    let blocks: Vec<_> = (0..100).map(|i| call(i, 1, 100 - i)).collect();
    let rows = analyze(20_000_000, &blocks).unwrap();
    let all = &rows["all"];
    assert_eq!(all.ranks(), [50, 95, 99, 100]);
    assert_eq!(all.service_misses.count, 51); // 50 ns is exactly at budget
    assert_eq!(all.service_misses.start_frame, Some(0));
    assert_eq!(blocks[0].service_ns, 100);
    let one = analyze(48_000, &[call(0, 1, 5)]).unwrap();
    assert_eq!(one["all"].ranks(), [5; 4]);
    assert_eq!(one["all"].service_misses.start_frame, None);
}

#[test]
fn short_tail_and_fractional_period_use_actual_frames() {
    let rows = analyze(
        48_000,
        &[
            call(0, 128, 2_666_666),
            call(128, 128, 2_666_667),
            call(256, 1, 20_834),
        ],
    )
    .unwrap();
    assert_eq!(rows["all"].service_misses.longest, 2);
    assert_eq!(rows["all"].service_misses.start_frame, Some(128));
    assert_eq!(rows["frames:1"].service_misses.count, 1);
    assert_eq!(rows["frames:128"].service_misses.count, 1);
}

#[test]
fn filtering_must_not_stitch_bursts_and_first_tie_wins() {
    let mut blocks = [
        call(10, 1, 1000),
        call(11, 1, 1001),
        call(12, 2, 1),
        call(14, 1, 9999),
        call(15, 1, 1000),
    ];
    blocks[2].segment = "event";
    let rows = analyze(1_000_000, &blocks).unwrap();
    for key in ["all", "frames:1", "segment:held"] {
        let misses = &rows[key].service_misses;
        assert_eq!(
            (misses.count, misses.longest, misses.start_frame),
            (4, 2, Some(10))
        );
    }
    assert_eq!(rows["segment:event"].service_misses.count, 0);
}

#[test]
fn late_start_is_distinct_from_slow_service_and_missing_is_not_zero() {
    let input = "forge-deadline-v1 1000 4\n0 1 900000 0 0 0 100000 a\n1 1 1 - - - - b\n2 1 1000000 2 1 2000000 2000000 a\n3 1 1050000 - - 4000000 3900000 a";
    let (rate, blocks) = parse(input).unwrap();
    let rows = analyze(rate, &blocks).unwrap();
    let all = &rows["all"];
    assert_eq!(
        (all.scheduled, all.late_entries, all.max_late_ns),
        (3, 1, 100_000)
    );
    assert_eq!(
        (
            all.completion_misses.count,
            all.completion_misses.longest,
            all.late_only
        ),
        (2, 1, 1)
    );
    assert_eq!(all.service_misses.longest, 2);
    assert_eq!(
        (all.heap_calls, all.allocations, all.deallocations),
        (2, 2, 1)
    );
    let missing = line("b", &rows["segment:b"]);
    assert!(missing.contains("alloc=NA free=NA"));
    assert!(missing.contains("scheduling=NA"));
}

#[test]
fn large_counters_and_clock_additions_do_not_wrap() {
    let mut a = call(0, 1, u64::MAX);
    a.heap = Some((u64::MAX, 0));
    a.schedule = Some((u64::MAX - 1, u64::MAX - 1));
    let b = Block {
        frame: 1,
        schedule: Some((u64::MAX, u64::MAX)),
        ..a
    };
    let rows = analyze(u32::MAX, &[a, b]).unwrap();
    assert_eq!(rows["all"].allocations, 2 * u128::from(u64::MAX));
    assert_eq!(rows["all"].completion_misses.count, 2);
    assert!(analyze(1, &[call(u64::MAX, 1, 1)]).is_err());
}

#[test]
fn rejects_corrupt_partial_and_aggregate_evidence() {
    for bad in [
        "",
        "forge-tail case=heavy max=1ms",
        "forge-deadline-v1 48000 2\n0 480 1 - - - - a",
        "forge-deadline-v1 1 1\n0 1 2 0 - - - a",
        "forge-deadline-v1 1 1\n0 1 2 - - - 1 a",
        "forge-deadline-v1 1 1\n0 1 -1 - - - - a",
    ] {
        assert!(parse(bad).is_err());
    }
    assert!(analyze(1, &[]).is_err());
    let mut a = call(0, 2, 3);
    assert!(analyze(0, &[a]).is_err());
    for b in [call(1, 1, 1), call(3, 1, 1), call(2, 0, 1), call(2, 1, 0)] {
        assert!(analyze(1, &[a, b]).is_err());
    }
    a.schedule = Some((1, 10));
    let b = Block {
        frame: 2,
        schedule: Some((2, 9)),
        ..a
    };
    assert!(analyze(1, &[a, b]).is_err());
}
