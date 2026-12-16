//! Worker-side slide projection across a destructive layer/FX boundary.
//! Tags never enter the score, seed or playback sort key.
use super::{k4, resolve};
use rizz_core::{ClipId, TrackId};
use serde_json::{Value, json};

const FIXTURE: &[u8] = include_bytes!("../../../../docs/schema/pattern-v2-slide.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Scope {
    track: TrackId,
    clip: ClipId,
    layer: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tag {
    scope: Scope,
    parent: usize,
    emission: usize,
}

#[derive(Clone, Copy)]
struct Gate {
    tag: Tag,
    on: i64,
    off: i64,
}

#[derive(Debug, PartialEq, Eq)]
enum Slide {
    Active(Tag, Tag, i64),
    Inactive(usize, usize),
}

struct Source {
    scope: Scope,
    gates: Vec<Gate>,
    pairs: Vec<(usize, usize, i64)>,
    end: i64,
}

impl Source {
    fn bind(scope: Scope, bytes: &[u8]) -> Option<Self> {
        let k4::Status::Checked { midi, .. } = k4::outer(bytes, resolve).ok()? else {
            return None;
        };
        let doc: Value = serde_json::from_str(midi).ok()?;
        let notes = doc["notes"].as_array()?;
        let mut gates = Vec::with_capacity(notes.len());
        for (parent, note) in notes.iter().enumerate() {
            let on = note["start"].as_i64()?;
            gates.push(Gate {
                tag: Tag {
                    scope,
                    parent,
                    emission: parent,
                },
                on,
                off: on + note["duration"].as_i64()?,
            });
        }
        // The validated wire guarantees a unique overlapping destination.
        let mut order: Vec<_> = (0..gates.len()).collect();
        order.sort_by_key(|&i| gates[i].on);
        let pairs = order
            .windows(2)
            .filter_map(|p| {
                let ms = notes[p[0]]["slide"]["time_ms"].as_i64()?;
                Some((p[0], p[1], ms))
            })
            .collect();
        Some(Self {
            scope,
            gates,
            pairs,
            end: doc["bars"].as_i64()? * 3840,
        })
    }

    // Input is the final untrimmed layer. Only surviving emissions count.
    fn project(&self, emitted: &[Gate]) -> Option<Vec<Slide>> {
        if emitted.len() > 4096 {
            return None;
        }
        let mut used = [false; 4096];
        let mut positions = vec![(0usize, 0usize); self.gates.len()];
        let mut order = emitted.to_vec();
        order.sort_by_key(|g| g.on);
        for (i, g) in order.iter().enumerate() {
            if g.tag.scope != self.scope
                || g.on < 0
                || g.off <= g.on
                || g.off > self.end
                || std::mem::replace(used.get_mut(g.tag.emission)?, true)
            {
                return None;
            }
            let (count, pos) = positions.get_mut(g.tag.parent)?;
            *count += 1;
            *pos = i;
        }
        let mut result = Vec::with_capacity(self.pairs.len());
        for &(a, b, ms) in &self.pairs {
            let (na, i) = positions[a];
            let (nb, j) = positions[b];
            if na == 1
                && nb == 1
                && j == i + 1
                && (i == 0 || order[i - 1].on < order[i].on)
                && order[i].on < order[j].on
                && order[j].on < order[i].off
                && order.get(j + 1).is_none_or(|next| next.on > order[j].on)
            {
                result.push(Slide::Active(order[i].tag, order[j].tag, ms));
            } else {
                result.push(Slide::Inactive(a, b));
            }
        }
        Some(result)
    }
}

fn instance() -> Scope {
    Scope {
        track: TrackId::new(),
        clip: ClipId::new(),
        layer: 0,
    }
}

#[test]
fn filtered_target_never_rebinds_to_a_surviving_overlap() {
    let scope = instance();
    let mut doc: Value = serde_json::from_slice(FIXTURE).unwrap();
    // Wire order C,A,B. Even the same key as B cannot stand in for it.
    doc["midi"]["notes"].as_array_mut().unwrap().insert(
        0,
        json!({"start":1080,"duration":240,"key":31,"velocity":100}),
    );
    let wire = serde_json::to_vec(&doc).unwrap();
    let source = Source::bind(scope, &wire).unwrap();
    let [c, a, b] = source.gates[..] else {
        panic!()
    };
    assert_eq!(source.pairs, [(1, 2, 200)]);
    assert_eq!(
        source.project(&[c, a, b]).unwrap(),
        [Slide::Active(a.tag, b.tag, 200)]
    );
    for layer in [
        vec![a, c],
        vec![b, c],
        vec![a],
        vec![],
        vec![a, b, Gate { on: 960, ..c }],
        vec![a, b, Gate { on: 0, ..c }],
        vec![a, b, Gate { on: 840, ..c }],
    ] {
        assert_eq!(source.project(&layer).unwrap(), [Slide::Inactive(1, 2)]);
    }
    assert_eq!(
        source.project(&[a, b]).unwrap(),
        [Slide::Active(a.tag, b.tag, 200)]
    );
    assert_eq!(source.pairs, [(1, 2, 200)]);
}

#[test]
fn projection_counts_only_final_survivors_and_uses_pre_sort_tags() {
    let source = Source::bind(instance(), FIXTURE).unwrap();
    let [a, b] = source.gates[..] else { panic!() };
    let mut copy = b;
    copy.tag.emission = 2;
    copy.on = 1440;
    assert_eq!(
        source.project(&[a, b, copy]).unwrap(),
        [Slide::Inactive(0, 1)]
    );
    assert_eq!(source.project(&[a, copy]).unwrap(), [Slide::Inactive(0, 1)]);
    copy.on = 960;
    assert_eq!(
        source.project(&[copy, a]).unwrap(),
        [Slide::Active(a.tag, copy.tag, 200)]
    );
    for changed in [Gate { off: 960, ..a }, Gate { on: 1000, ..a }] {
        assert_eq!(
            source.project(&[changed, b]).unwrap(),
            [Slide::Inactive(0, 1)]
        );
    }
}

#[test]
fn mixed_layers_linked_clips_and_invalid_emission_tags_fail_closed() {
    let scope = instance();
    let source = Source::bind(scope, FIXTURE).unwrap();
    let [a, b] = source.gates[..] else { panic!() };
    for foreign in [
        Scope { layer: 1, ..scope },
        Scope {
            clip: ClipId::new(),
            ..scope
        },
        Scope {
            track: TrackId::new(),
            ..scope
        },
    ] {
        let repeat = Source::bind(foreign, FIXTURE).unwrap();
        assert_eq!(source.project(&[a, repeat.gates[1]]), None);
        assert_eq!(repeat.project(&[a, b]), None);
    }
    assert_eq!(source.project(&[a, b, b]), None);
    for tag in [
        Tag { parent: 2, ..b.tag },
        Tag {
            emission: 4096,
            ..b.tag
        },
    ] {
        assert_eq!(source.project(&[a, Gate { tag, ..b }]), None);
    }
    assert_eq!(source.project(&vec![b; 4097]), None);
}
