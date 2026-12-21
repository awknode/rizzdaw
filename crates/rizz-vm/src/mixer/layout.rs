//! W2: detached mixer bank ordering and scroll geometry, in logical points.
use rizz_core::TrackId;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

impl Size {
    pub fn width(self) -> f32 {
        match self {
            Self::Small => 90.,
            Self::Medium => 148.,
            Self::Large => 228.,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Source,
    Group,
    Return,
}

pub struct Channel {
    pub id: TrackId,
    pub kind: Kind,
    pub output: Option<TrackId>,
    pub width: f32,
}

pub const GRIP: f32 = 8.;
pub const MASTER: f32 = 144.;
pub const GAP: f32 = 12.;

#[derive(Debug, Default)]
pub struct Bank {
    pub indices: Vec<usize>,
    pub content: f32,
    pub viewport: f32,
}

impl Bank {
    pub fn overflow(&self) -> f32 {
        (self.content - self.viewport).max(0.)
    }

    /// The minimap is proportional to the actual strip widths, including grips.
    pub fn thumb(&self, offset: f32) -> (f32, f32) {
        if self.overflow() == 0. {
            return (0., 1.);
        }
        let start = offset.clamp(0., self.overflow());
        (start / self.content, (start + self.viewport) / self.content)
    }

    pub fn center_on(&self, fraction: f32) -> f32 {
        (fraction * self.content - self.viewport * 0.5).clamp(0., self.overflow())
    }

    fn push(&mut self, index: usize, channel: &Channel) {
        self.indices.push(index);
        self.content += channel.width + GRIP;
    }
}

#[derive(Debug, Default)]
pub struct Layout {
    pub tracks: Bank,
    pub returns: Bank,
}

impl Layout {
    pub fn enabled(detached: bool, width: f32, height: f32) -> bool {
        detached && width >= 800. && height >= 400.
    }

    /// A group precedes its children, preserving sibling order. Traverse
    /// collapsed subtrees without displaying them, so a nested group keeps
    /// its own fold state and a bad parent reference cannot hide a channel.
    pub fn arrange(channels: &[Channel], folded: &HashSet<TrackId>, width: f32) -> Self {
        let mut layout = Self::default();
        let groups: HashSet<_> = channels
            .iter()
            .filter(|c| c.kind == Kind::Group)
            .map(|c| c.id)
            .collect();
        let mut children: HashMap<TrackId, Vec<usize>> = HashMap::new();
        let mut roots = Vec::new();
        let mut seen = vec![false; channels.len()];
        for (i, c) in channels.iter().enumerate() {
            if c.kind == Kind::Return {
                layout.returns.push(i, c);
                seen[i] = true;
            } else if let Some(parent) = c.output.filter(|id| groups.contains(id)) {
                children.entry(parent).or_default().push(i);
            } else {
                roots.push(i);
            }
        }
        let mut stack = Vec::new();
        // The second pass also handles a quarantined cyclic component. Never
        // recurse on untrusted project depth or display a strip twice.
        for root in roots.into_iter().chain(0..channels.len()) {
            stack.push((root, true));
            while let Some((i, visible)) = stack.pop() {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                let c = &channels[i];
                if visible {
                    layout.tracks.push(i, c);
                }
                if let Some(items) = children.get(&c.id) {
                    let show = visible && !folded.contains(&c.id);
                    stack.extend(items.iter().rev().map(|&child| (child, show)));
                }
            }
        }
        let gap_count = if layout.returns.indices.is_empty() {
            3.
        } else {
            4.
        };
        let space = (width - MASTER - gap_count * GAP).max(0.);
        // Returns scroll independently if their pinned section fills up.
        let cap = if layout.tracks.indices.is_empty() {
            space
        } else {
            space * 0.4
        };
        layout.returns.viewport = layout.returns.content.min(cap);
        layout.tracks.viewport = space - layout.returns.viewport;
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(kind: Kind, output: Option<TrackId>) -> Channel {
        Channel {
            id: TrackId::new(),
            kind,
            output,
            width: Size::Medium.width(),
        }
    }

    #[test]
    fn nested_folds_are_identity_based_and_returns_stay_pinned() {
        let outer = channel(Kind::Group, None);
        let inner = channel(Kind::Group, Some(outer.id));
        let (a, b) = (outer.id, inner.id);
        let channels = [
            channel(Kind::Source, Some(b)),
            channel(Kind::Return, Some(a)),
            inner,
            channel(Kind::Source, Some(a)),
            outer,
            channel(Kind::Source, Some(TrackId::new())),
        ];
        let arrange = |folded| Layout::arrange(&channels, &folded, 1920.);
        let open = arrange(HashSet::new());
        assert_eq!(open.tracks.indices, [4, 2, 0, 3, 5]);
        assert_eq!(open.returns.indices, [1]);
        assert_eq!(open.returns.viewport, 156.);
        assert_eq!(arrange(HashSet::from([b])).tracks.indices, [4, 2, 3, 5]);
        let closed = arrange(HashSet::from([a, b]));
        assert_eq!(closed.tracks.indices, [4, 5]);
        assert_eq!(closed.returns.indices, [1]);
    }

    #[test]
    fn width_overflow_and_minimap_preserve_the_master() {
        assert!(!Layout::enabled(false, 1280., 720.));
        assert!(Layout::enabled(true, 1920., 1080.));
        assert!(!Layout::enabled(true, 640., 360.));
        assert_eq!(
            [Size::Small, Size::Medium, Size::Large].map(Size::width),
            [90., 148., 228.]
        );
        let channels: Vec<_> = (0..24)
            .map(|i| channel(if i < 16 { Kind::Source } else { Kind::Return }, None))
            .collect();
        let layout = Layout::arrange(&channels, &HashSet::new(), 1192.);
        assert_eq!(layout.returns.viewport, 400.);
        assert_eq!(layout.tracks.viewport, 600.);
        assert_eq!(layout.tracks.overflow(), 1896.);
        assert_eq!(layout.returns.overflow(), 848.);
        assert_eq!(layout.tracks.thumb(0.).0, 0.);
        assert_eq!(layout.tracks.center_on(0.5), 948.);
        assert_eq!(layout.tracks.center_on(1.), 1896.);
        assert_eq!(layout.tracks.thumb(1896.).1, 1.);
        assert_eq!(Bank::default().thumb(0.), (0., 1.));
    }
}
