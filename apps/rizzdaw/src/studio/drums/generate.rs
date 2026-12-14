//! Deterministic drum-rack generators shared by Studio and the CLI.
//!
//! Every generator validates the rack first, works on sixteenth-note steps and
//! promotes v1 recipes to v2 when it writes extended data.

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_engine::rack::Rack;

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
        assert_eq!(euclidean(3, 8, 1).unwrap(), euclidean(3, 8, 0).unwrap().rotate_right(1));
        assert_eq!(euclidean(3, 8, -1).unwrap(), euclidean(3, 8, 0).unwrap().rotate_left(1));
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
            let count = rack.pads[1]
                .page(page)
                .iter()
                .filter(|&&v| v > 0)
                .count();
            assert_eq!(count, [2, 4, 8, 16][page]);
        }
        assert_eq!(rack.pads[1].expression[3].ratchets[0], 2);
        assert!(apply_build(&mut rack, 8).is_err());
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
