//! Exercise the note-only codec on Lantern's ensemble and each individual part.
//! Stage the original decode/encode functions in the adjacent codec.rs.
use rizz_core::PPQ;
use rizz_engine::music::{
    MAX_PATTERN_BARS as MAX_BARS,
    pattern::{MAX_NOTES, Note, Pattern},
};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::Path,
};

const BAR: u32 = rizz_core::time::TICKS_PER_BAR as u32;
include!("codec.rs");

fn compare(path: &Path, mut expected: Vec<Note>) {
    let bytes = fs::read(path).unwrap();
    let (bars, mut actual) = decode(&bytes).unwrap();
    assert_eq!(bars, 33);
    let order = |n: &Note| (n.start, n.key, n.duration, n.velocity);
    actual.sort_by_key(order);
    expected.sort_by_key(order);
    assert_eq!(actual, expected);
    let pattern = Pattern {
        bars,
        notes: actual,
        ..Default::default()
    };
    let saved = encode(&pattern, 100.).unwrap();
    let (length, mut restored) = decode(&saved).unwrap();
    assert_eq!(length, bars);
    restored.sort_by_key(order);
    assert_eq!(restored, expected);
    assert!(decode(&bytes[..bytes.len() - 3]).is_err());
    println!(
        "{}: {} exact notes, {} bars",
        path.display(),
        expected.len(),
        bars
    );
}

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    let score = Path::new(&args[1]);
    let files = Path::new(&args[2]);
    let mut all = Vec::new();
    for (i, name) in [
        "Keel", "Haze", "Arcwire", "Beacon", "Thump", "Brush", "Fleck",
    ]
    .iter()
    .enumerate()
    {
        let bytes = fs::read(score.join(format!("{name}.score.json"))).unwrap();
        let (end, rows): (u32, Vec<[u32; 5]>) = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(end, 33 * BAR);
        let notes: Vec<_> = rows
            .into_iter()
            .map(|[start, off, key, vel, _]| Note {
                start,
                duration: off - start,
                key: u8::try_from(key).unwrap(),
                velocity: u8::try_from(vel).unwrap(),
            })
            .collect();
        all.extend_from_slice(&notes);
        compare(&files.join(format!("Parts/{:02}.mid", i + 1)), notes);
    }
    assert_eq!(all.len(), 821);
    compare(&files.join("ensemble.mid"), all);
}
