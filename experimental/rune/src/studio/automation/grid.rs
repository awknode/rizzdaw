//! Absolute song grid. As in the arrangement, bars contain four quarter notes.
use super::{Drag, Graph, PPQ, Shape};

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Snap {
    #[default]
    Free,
    Sixteenth,
    Eighth,
    Quarter,
}

impl Snap {
    pub(super) fn next(self) -> Self {
        match self {
            Self::Free => Self::Sixteenth,
            Self::Sixteenth => Self::Eighth,
            Self::Eighth => Self::Quarter,
            Self::Quarter => Self::Free,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Free => "Snap off",
            Self::Sixteenth => "Snap 1/16",
            Self::Eighth => "Snap 1/8",
            Self::Quarter => "Snap 1/4",
        }
    }

    fn step(self) -> i64 {
        match self {
            Self::Free => 1,
            Self::Sixteenth => PPQ / 4,
            Self::Eighth => PPQ / 2,
            Self::Quarter => PPQ,
        }
    }

    fn nearest(self, tick: i64, start: i64, end: i64) -> i64 {
        let step = self.step();
        let lower = tick - tick % step;
        match lower.checked_add(step) {
            Some(upper) if upper <= end && (lower < start || tick - lower >= upper - tick) => upper,
            _ => lower.max(start),
        }
    }
}

pub(super) fn position(tick: i64) -> String {
    let bar = tick / (4 * PPQ) + 1;
    let beat = tick / PPQ % 4 + 1;
    match tick % PPQ {
        0 => format!("{bar}.{beat}"),
        sub => format!("{bar}.{beat}+{sub}"),
    }
}

impl Graph {
    // Use the same lines for the canvas and ruler. Show all active snap
    // divisions, but avoid filling the zoomed-out graph with free-tick lines.
    pub(super) fn lines(self) -> impl Iterator<Item = i64> {
        let mut step = self.span / 16;
        if self.snap != Snap::Free {
            step = step.min(self.snap.step());
        }
        let first = (step - self.start % step) % step;
        (first..=self.span)
            .step_by(step as usize)
            .map(move |offset| self.start + offset)
    }

    pub(super) fn strength(self, tick: i64) -> f32 {
        if tick % (4 * PPQ) == 0 {
            0.54
        } else if tick % PPQ == 0 {
            0.34
        } else if self.snap != Snap::Free && tick % self.snap.step() == 0 {
            0.22
        } else {
            0.11
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Axis {
    Both,
    Pending,
    Time,
    Value,
}

impl Drag {
    pub(super) fn feedback(&self) -> &'static str {
        match self.axis {
            Axis::Both => self.snap.label(),
            Axis::Pending => "Shift · choose axis",
            Axis::Time => "Time only",
            Axis::Value => "Value only",
        }
    }

    pub(super) fn update(&mut self, x: f32, y: f32, u: f32) {
        let g = self.graph;
        let [ox, oy] = self.origin;
        let (dx, dy) = (x - ox, y - oy);
        let threshold = 2. * u;
        // Decide once, after jitter. A diagonal turn never changes axes.
        if self.axis == Axis::Pending && dx.abs().max(dy.abs()) >= threshold {
            self.axis = if dx.abs() >= dy.abs() {
                Axis::Time
            } else {
                Axis::Value
            };
        }
        let anchor = self.old.unwrap_or_else(|| g.point(ox, oy, Shape::Linear));
        let [ax, ay] = self.old.map_or([ox, oy], |p| g.xy(p.tick, p.value));
        let mut moved = g.point(ax + dx, ay + dy, anchor.shape);
        let fixed_time = matches!(self.axis, Axis::Pending | Axis::Value) || dx.abs() < threshold;
        if fixed_time && self.old.is_some() {
            // Selecting or moving vertically must not quantize an off-grid point.
            moved.tick = anchor.tick;
        } else {
            let tick = if fixed_time { anchor.tick } else { moved.tick };
            moved.tick = self.snap.nearest(tick, g.start, g.start + g.span);
        }
        if matches!(self.axis, Axis::Pending | Axis::Time) || dy.abs() < threshold {
            // Retain the exact f64 (also on logarithmic parameter axes).
            moved.value = anchor.value;
        }
        self.point = moved;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_grid_rounds_ties_forward_and_stays_inside_the_viewport() {
        assert_eq!(position(0), "1.1");
        assert_eq!(position(3840), "2.1");
        assert_eq!(position(5040), "2.2+240");
        assert_eq!(Snap::Sixteenth.nearest(1079, 600, 1560), 960);
        assert_eq!(Snap::Sixteenth.nearest(1080, 600, 1560), 1200);
        assert_eq!(Snap::Eighth.nearest(1250, 600, 1560), 1440);
        assert_eq!(Snap::Quarter.nearest(600, 600, 1560), 960);
        assert_eq!(Snap::Quarter.nearest(1560, 600, 1560), 960);
        assert_eq!(
            Snap::Free.nearest(i64::MAX, i64::MAX - 960, i64::MAX),
            i64::MAX
        );
        let near_limit = Snap::Quarter.nearest(i64::MAX, i64::MAX - 960, i64::MAX);
        assert_eq!(near_limit % 960, 0);
        assert!(near_limit > i64::MAX - 960);
    }
}
