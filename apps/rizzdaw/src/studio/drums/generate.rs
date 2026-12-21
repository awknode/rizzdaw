//! Deterministic drum-rack generators shared by Studio and the CLI.
//!
//! Every generator validates the rack first, works on sixteenth-note steps and
//! promotes v1 recipes to v2 when it writes extended data.

#![allow(dead_code)] // The lead wires the Studio controls; the CLI uses the same module.

use rizz_engine::rack::{Expression, Rack};

/// Which lane and figure a fill writes into its final steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillKind {
    /// Snare hits every step: 1/16 in the first half, 1/32 ratchets in the second.
    SnareRoll,
    /// A descending pitched run on the first `perc` pad.
    TomRun,
    /// Clear kick hits inside the fill span.
    KickDrop,
}

/// Euclidean rhythm E(k, n) as one bool per step. Positive `rotation` shifts
/// onsets later (to the right); negative rotation shifts them earlier.
pub fn euclidean(k: u8, n: u8, rotation: i32) -> Result<Vec<bool>, String> {
    let (k, n) = (usize::from(k), usize::from(n));
    if !(1..=64).contains(&n) {
        return Err("Expected Euclidean length n 1–64".into());
    }
    if k > n {
        return Err("Expected Euclidean pulses k 0–n".into());
    }
    let rotation = rotation.rem_euclid(n as i32) as usize;
    Ok((0..n)
        .map(|step| (((step + n - rotation) % n) * k) % n < k)
        .collect())
}

/// Replace one lane with E(k, n), tiled across the rack, using `velocity`.
pub fn apply_euclidean(
    rack: &mut Rack,
    pad: usize,
    k: u8,
    n: u8,
    rotation: i32,
    velocity: u8,
) -> Result<(), String> {
    rack.validate()?;
    if !(1..=127).contains(&velocity) {
        return Err("Expected step velocity 1–127".into());
    }
    let pattern = euclidean(k, n, rotation)?;
    if pad >= rack.pads.len() {
        return Err("Pad index outside this rack".into());
    }
    let steps = rack.steps();
    rack.version = 2;
    rack.length = steps as u8;
    let lane = &mut rack.pads[pad];
    lane.clear();
    lane.cycle = 0;
    for step in 0..steps {
        if pattern[step % pattern.len()] {
            let (page, col) = page_col(step);
            lane.page_mut(page)[col] = velocity;
        }
    }
    Ok(())
}

/// Write one of the fill figures into the final 1 or 2 beats (4 or 8 steps).
/// The edited lane drops any shorter cycle so the figure actually plays.
pub fn fill(rack: &mut Rack, beats: u8, kind: FillKind) -> Result<(), String> {
    rack.validate()?;
    if !(1..=2).contains(&beats) {
        return Err("Expected fill length of 1 or 2 beats".into());
    }
    let steps = rack.steps();
    let length = usize::from(beats) * 4;
    let start = steps - length;
    let sound = match kind {
        FillKind::SnareRoll => "snare",
        FillKind::TomRun => "perc",
        FillKind::KickDrop => "kick",
    };
    let index = rack
        .pads
        .iter()
        .position(|p| p.sound == sound)
        .ok_or_else(|| format!("Add a {sound} pad for this fill"))?;
    rack.version = 2;
    rack.length = steps as u8;
    let lane = &mut rack.pads[index];
    lane.cycle = 0;
    for offset in 0..length {
        let step = start + offset;
        let (page, col) = page_col(step);
        match kind {
            FillKind::SnareRoll => {
                lane.page_mut(page)[col] = lerp(offset, length, 84, 124) as u8;
                reset_cell(&mut lane.expression[page], col);
                lane.expression[page].ratchets[col] = if offset < length / 2 { 1 } else { 2 };
            }
            FillKind::TomRun => {
                lane.page_mut(page)[col] = lerp(offset, length, 118, 90) as u8;
                reset_cell(&mut lane.expression[page], col);
                lane.expression[page].pitch[col] = lerp(offset, length, 5, -5) as i8;
            }
            FillKind::KickDrop => {
                lane.page_mut(page)[col] = 0;
                reset_cell(&mut lane.expression[page], col);
            }
        }
    }
    Ok(())
}

/// Four- or eight-bar snare build: hit density doubles each stage and the
/// final bar uses 1/32 ratchets.
pub fn build_plan(bars: u8) -> Result<Vec<[u8; 16]>, String> {
    if !matches!(bars, 4 | 8) {
        return Err("Expected a 4- or 8-bar build".into());
    }
    let count = usize::from(bars);
    let mut plan = vec![[0u8; 16]; count];
    for (bar, row) in plan.iter_mut().enumerate() {
        let interval = [8usize, 4, 2, 1][bar * 4 / count];
        let velocity = lerp(bar, count, 48, 124) as u8;
        for step in (0..16).step_by(interval) {
            row[step] = velocity;
        }
    }
    Ok(plan)
}

/// Apply a snare build. Four bars mutates the rack and returns that single
/// snapshot; eight bars returns the ordered pair of legal 64-step four-bar
/// snapshots without changing the source rack. The two snapshots are
/// independent four-bar prints: each has its own release at the four-bar
/// seam rather than sharing one continuous tail.
pub fn apply_build(rack: &mut Rack, bars: u8) -> Result<Vec<Rack>, String> {
    rack.validate()?;
    let plan = build_plan(bars)?;
    let index = rack
        .pads
        .iter()
        .position(|p| p.sound == "snare")
        .ok_or("Add a snare pad for builds")?;
    let chunks: Vec<_> = plan.chunks(4).collect();
    let mut snapshots = Vec::with_capacity(chunks.len());
    for (chunk_index, chunk) in chunks.iter().enumerate() {
        let mut snapshot = rack.clone();
        snapshot.version = 2;
        snapshot.length = (chunk.len() * 16) as u8;
        let lane = &mut snapshot.pads[index];
        lane.clear();
        lane.cycle = 0;
        for (page, row) in chunk.iter().enumerate() {
            lane.page_mut(page).copy_from_slice(row);
            if chunk_index + 1 == chunks.len() && page + 1 == chunk.len() {
                for col in 0..16 {
                    if row[col] > 0 {
                        lane.expression[page].ratchets[col] = 2;
                    }
                }
            }
        }
        snapshot.validate()?;
        snapshots.push(snapshot);
    }
    if snapshots.len() == 1 {
        *rack = snapshots[0].clone();
    }
    Ok(snapshots)
}

/// Half-time feel: collapse each bar's snare hits onto beat 3 (step 8) and
/// keep kick hits only on beats 1 and 3. Other lanes are unchanged. The snare
/// and kick lanes drop shorter cycles so their moved hits play.
pub fn half_time(rack: &mut Rack) -> Result<(), String> {
    rack.validate()?;
    let snare = rack
        .pads
        .iter()
        .position(|p| p.sound == "snare")
        .ok_or("Add a snare pad for half-time")?;
    let kick = rack
        .pads
        .iter()
        .position(|p| p.sound == "kick")
        .ok_or("Add a kick pad for half-time")?;
    let steps = rack.steps();
    let bars = rack.bars() as usize;
    let lane = &mut rack.pads[snare];
    lane.cycle = 0;
    for bar in 0..bars {
        let old = *lane.page(bar);
        let expr = lane.expression[bar];
        let mut best: Option<(u8, usize)> = None;
        for (col, &velocity) in old.iter().enumerate() {
            if velocity > 0 && best.is_none_or(|(v, _)| velocity > v) {
                best = Some((velocity, col));
            }
        }
        lane.page_mut(bar).fill(0);
        lane.expression[bar] = Expression::default();
        if let Some((velocity, col)) = best {
            lane.page_mut(bar)[8] = velocity;
            let target = &mut lane.expression[bar];
            target.probability[8] = expr.probability[col];
            target.ratchets[8] = expr.ratchets[col];
            target.shift[8] = expr.shift[col];
            target.pitch[8] = expr.pitch[col];
            target.pan[8] = expr.pan[col];
        }
    }
    let lane = &mut rack.pads[kick];
    lane.cycle = 0;
    for bar in 0..bars {
        for col in 0..16 {
            if col != 0 && col != 8 {
                lane.page_mut(bar)[col] = 0;
                reset_cell(&mut lane.expression[bar], col);
            }
        }
    }
    rack.version = 2;
    rack.length = steps as u8;
    Ok(())
}

fn page_col(step: usize) -> (usize, usize) {
    (step / 16, step % 16)
}

fn reset_cell(expr: &mut Expression, col: usize) {
    expr.probability[col] = 100;
    expr.ratchets[col] = 1;
    expr.shift[col] = 0;
    expr.pitch[col] = 0;
    expr.pan[col] = 0;
}

fn lerp(index: usize, length: usize, first: i32, last: i32) -> i32 {
    first + (last - first) * index as i32 / (length as i32 - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rack() -> Rack {
        let mut rack = Rack::preset("pulse").unwrap();
        for pad in &mut rack.pads {
            pad.clear();
        }
        rack
    }

    fn active(rack: &Rack, pad: usize) -> Vec<usize> {
        let pad = &rack.pads[pad];
        (0..rack.steps())
            .filter(|&step| pad.page(step / 16)[step % 16] != 0)
            .collect()
    }

    #[test]
    fn euclidean_three_of_eight_is_exact() {
        let pattern = euclidean(3, 8, 0).unwrap();
        let text: String = pattern
            .iter()
            .map(|&hit| if hit { 'x' } else { '.' })
            .collect();
        assert_eq!(text, "x..x..x.");
        let mut rotated = euclidean(3, 8, 0).unwrap();
        rotated.rotate_right(1);
        assert_eq!(euclidean(3, 8, 1).unwrap(), rotated);
        let mut rotated = euclidean(3, 8, 0).unwrap();
        rotated.rotate_left(1);
        assert_eq!(euclidean(3, 8, -1).unwrap(), rotated);
        assert!(euclidean(9, 8, 0).is_err());
        assert!(euclidean(0, 0, 0).is_err());
    }

    #[test]
    fn euclidean_lane_tiles_and_validates_velocity() {
        let mut rack = rack();
        apply_euclidean(&mut rack, 0, 3, 8, 0, 100).unwrap();
        rack.validate().unwrap();
        assert_eq!(rack.version, 2);
        assert_eq!(active(&rack, 0), vec![0, 3, 6, 8, 11, 14]);
        assert_eq!(rack.pads[0].steps[6], 100);
        assert!(apply_euclidean(&mut rack, 0, 3, 8, 0, 0).is_err());
        assert!(apply_euclidean(&mut rack, 4, 3, 8, 0, 100).is_err());
    }

    #[test]
    fn fill_occupies_exact_one_and_two_beat_bounds() {
        for (beats, start) in [(1u8, 12usize), (2, 8)] {
            let mut rack = rack();
            rack.pads[1].steps[0] = 90;
            rack.validate().unwrap();
            fill(&mut rack, beats, FillKind::SnareRoll).unwrap();
            rack.validate().unwrap();
            assert_eq!(rack.version, 2);
            let mut expected = vec![0];
            expected.extend(start..16);
            assert_eq!(active(&rack, 1), expected);
            let length = usize::from(beats) * 4;
            for offset in 0..length {
                let col = (start + offset) % 16;
                assert_eq!(rack.pads[1].expression[0].probability[col], 100);
                let ratchets = rack.pads[1].expression[0].ratchets[col];
                assert_eq!(ratchets, if offset < length / 2 { 1 } else { 2 });
            }
        }
        for (kind, pad) in [(FillKind::SnareRoll, 1), (FillKind::TomRun, 3)] {
            for (beats, start) in [(1u8, 12usize), (2, 8)] {
                let mut rack = rack();
                fill(&mut rack, beats, kind).unwrap();
                rack.validate().unwrap();
                assert_eq!(active(&rack, pad), (start..16).collect::<Vec<_>>());
            }
        }
        let mut rack = rack();
        rack.pads[0].steps = [100; 16];
        rack.validate().unwrap();
        fill(&mut rack, 2, FillKind::KickDrop).unwrap();
        assert_eq!(active(&rack, 0), (0..8).collect::<Vec<_>>());
    }

    #[test]
    fn fill_and_half_time_clear_shorter_cycles_so_written_hits_play() {
        let mut filled = rack();
        filled.resize(4, 32).unwrap();
        filled.pads[1].cycle = 4;
        filled.validate().unwrap();
        fill(&mut filled, 1, FillKind::SnareRoll).unwrap();
        filled.validate().unwrap();
        assert_eq!(filled.pads[1].cycle, 0);
        assert_eq!(active(&filled, 1), (28..32).collect::<Vec<_>>());
        assert!(filled.active(1));

        let mut halved = rack();
        halved.resize(4, 32).unwrap();
        halved.pads[0].cycle = 4;
        halved.pads[1].cycle = 4;
        halved.pads[0].steps[8] = 100;
        halved.pads[1].steps[4] = 110;
        halved.validate().unwrap();
        half_time(&mut halved).unwrap();
        halved.validate().unwrap();
        assert_eq!(halved.pads[0].cycle, 0);
        assert_eq!(halved.pads[1].cycle, 0);
        assert_eq!(active(&halved, 1), vec![8]);
        assert!(halved.active(0));
        assert!(halved.active(1));
    }

    #[test]
    fn builds_ramp_snare_density_over_four_or_eight_bars() {
        for (bars, counts) in [
            (4u8, vec![2usize, 4, 8, 16]),
            (8, vec![2, 2, 4, 4, 8, 8, 16, 16]),
        ] {
            let plan = build_plan(bars).unwrap();
            assert_eq!(plan.len(), counts.len());
            for (row, &count) in plan.iter().zip(&counts) {
                assert_eq!(row.iter().filter(|&&v| v > 0).count(), count);
            }
        }
        let mut rack = rack();
        apply_build(&mut rack, 4).unwrap();
        rack.validate().unwrap();
        assert_eq!(rack.length, 64);
        for page in 0..4 {
            let count = rack.pads[1].page(page).iter().filter(|&&v| v > 0).count();
            assert_eq!(count, [2, 4, 8, 16][page]);
        }
        assert_eq!(rack.pads[1].expression[3].ratchets[0], 2);
        assert_eq!(apply_build(&mut rack, 8).unwrap().len(), 2);
    }

    #[test]
    fn eight_bar_build_splits_into_ordered_legal_snapshots() {
        let mut rack = rack();
        rack.pads[0].steps[0] = 111;
        rack.pads[0].steps[8] = 99;
        rack.pads[2].steps[1] = 88;
        rack.pads[2].gain_db = -3.0;
        rack.pads[3].steps[15] = 77;
        rack.validate().unwrap();
        let before = rack.clone();
        let plan = build_plan(8).unwrap();
        let pair = apply_build(&mut rack, 8).unwrap();
        assert_eq!(rack, before);
        assert_eq!(pair.len(), 2);
        for (half, snapshot) in pair.iter().enumerate() {
            snapshot.validate().unwrap();
            assert_eq!(
                (snapshot.version, snapshot.length, snapshot.steps()),
                (2, 64, 64)
            );
            for page in 0..4 {
                assert_eq!(snapshot.pads[1].page(page), &plan[half * 4 + page]);
                for col in 0..16 {
                    let expected = if half == 1 && page == 3 && plan[7][col] > 0 {
                        2
                    } else {
                        1
                    };
                    assert_eq!(snapshot.pads[1].expression[page].ratchets[col], expected);
                }
            }
            for i in [0, 2, 3] {
                assert_eq!(snapshot.pads[i], before.pads[i]);
            }
        }
        let counts: Vec<Vec<usize>> = pair
            .iter()
            .map(|snapshot| {
                (0..4)
                    .map(|page| {
                        snapshot.pads[1]
                            .page(page)
                            .iter()
                            .filter(|&&v| v > 0)
                            .count()
                    })
                    .collect()
            })
            .collect();
        assert_eq!(counts, vec![vec![2, 2, 4, 4], vec![8, 8, 16, 16]]);
    }

    #[test]
    fn half_time_moves_the_backbeat_snare_to_beat_three_and_thins_the_kick() {
        let mut rack = rack();
        rack.pads[0].steps[0] = 120;
        rack.pads[0].steps[3] = 70;
        rack.pads[0].steps[8] = 115;
        rack.pads[0].steps[11] = 65;
        rack.pads[1].steps[4] = 118;
        rack.pads[1].steps[12] = 106;
        rack.validate().unwrap();
        half_time(&mut rack).unwrap();
        rack.validate().unwrap();
        assert_eq!(active(&rack, 1), vec![8]);
        assert_eq!(rack.pads[1].steps[8], 118);
        assert_eq!(active(&rack, 0), vec![0, 8]);
        assert_eq!(rack.pads[0].steps[0], 120);
        assert_eq!(rack.pads[0].steps[8], 115);
    }
}
