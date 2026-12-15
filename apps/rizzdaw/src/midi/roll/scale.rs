use super::{Color32, Pattern, Scale};
use rizz_engine::music::scale::{Scale as Key, SnapDirection, snap};

pub(super) const OUTSIDE: Color32 = Color32::from_rgb(255, 99, 105);

pub(super) fn place(p: &Pattern, key: u8, locked: bool) -> u8 {
    if !locked {
        return key;
    }
    let scale = match p.scale {
        Scale::Chromatic => Key::Chromatic,
        Scale::Major => Key::Major,
        Scale::Minor => Key::NaturalMinor,
        Scale::Dorian => Key::Dorian,
        Scale::Pentatonic => Key::MajorPentatonic,
    };
    snap(key, p.root, scale, SnapDirection::Nearest)
}

// A single bottom-up map drives labels, rectangles and pointer hit testing.
pub(super) fn rows(p: &Pattern, low: u8, count: u8, fold: bool) -> Vec<u8> {
    let keys: Vec<_> = (0..128).filter(|&k| !fold || p.in_scale(k)).collect();
    let count = usize::from(count).min(keys.len());
    let first = keys.partition_point(|&k| k < low).min(keys.len() - count);
    keys[first..first + count].to_vec()
}

pub(super) fn transpose(p: &mut Pattern, delta: isize) -> Result<(), &'static str> {
    let keys = rows(p, 0, 128, true);
    let shifted = p
        .notes
        .iter()
        .map(|n| {
            let i = keys
                .binary_search(&n.key)
                .map_err(|_| "Fit notes to the scale first")?;
            i.checked_add_signed(delta)
                .and_then(|j| keys.get(j))
                .copied()
                .ok_or("Degree outside MIDI range")
        })
        .collect::<Result<Vec<_>, _>>()?;
    for (n, k) in p.notes.iter_mut().zip(shifted) {
        n.key = k;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{Grid, MidiStudio};
    use super::*;
    use egui::{Rect, pos2, vec2};
    #[test]
    fn locked_draw_move_fold_and_undo() {
        let mut s = MidiStudio::default();
        s.pattern.scale = Scale::Major;
        s.view.lock = true;
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(480., 120.));
        let mut g = Grid {
            rect,
            lane: rect,
            start: 0,
            ticks: 3840,
            pitches: rows(&s.pattern, 60, 12, false),
        };
        let origin = pos2(5., 105.);
        s.begin(&g, origin);
        s.finish_drag();
        assert_eq!(s.pattern.notes[0].key, 60);
        s.begin(&g, pos2(5., 115.));
        s.update_drag(&g, pos2(65., 85.));
        s.finish_drag();
        assert_eq!(
            (s.pattern.notes[0].key, s.pattern.notes[0].start),
            (62, 480)
        );
        s.history(false);
        assert_eq!(s.pattern.notes[0].key, 60);
        let mut outside = s.pattern.notes[0];
        outside.key = 61;
        s.pattern.notes.push(outside);
        assert!(!s.pattern.in_scale(61));
        g.pitches = rows(&s.pattern, 60, 6, true);
        assert_eq!(g.pitches, [60, 62, 64, 65, 67, 69]);
        assert_eq!(g.key(90.), 62);
        assert_eq!(g.hit(pos2(5., 110.), &s.pattern.notes), Some(0));
        assert_eq!(g.hit(pos2(5., 90.), &s.pattern.notes), None);
        let prior = s.pattern.clone();
        assert!(transpose(&mut s.pattern, 1).is_err());
        assert_eq!(s.pattern, prior);
    }
    #[test]
    fn degree_edges_are_atomic() {
        let mut p = Pattern {
            scale: Scale::Major,
            ..Default::default()
        };
        for key in [59, 64, 125] {
            p.notes.push(super::super::Note {
                start: 0,
                duration: 120,
                velocity: 100,
                key,
            });
        }
        transpose(&mut p, 1).unwrap();
        assert_eq!(
            p.notes.iter().map(|n| n.key).collect::<Vec<_>>(),
            [60, 65, 127]
        );
        let before = p.clone();
        assert!(transpose(&mut p, 1).is_err());
        assert_eq!(p, before);
        p.notes[0].key = 0;
        assert!(transpose(&mut p, -1).is_err());
        p.root = 2;
        assert_eq!(place(&p, 0, true), 1);
        p.root = 1;
        assert!(p.in_scale(place(&p, 127, true)));
    }
}
