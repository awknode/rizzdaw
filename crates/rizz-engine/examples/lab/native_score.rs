//! Studio score backend for the portable Lab fixture. No live runtime import.
use crate::portable::{self, END, NOTES, frame};
use rizz_engine::{forge_node::ForgeNode, forge_score::CompiledNote};

pub fn schedule(hz: u32, _: &str) -> String {
    portable::schedule(hz)
}

pub fn compiled(hz: u32, fixture: &str) -> Result<Vec<CompiledNote>, String> {
    if fixture != "portable" {
        return Err("native score accepts --fixture portable only".into());
    }
    let mut until = [0; 32];
    Ok(NOTES
        .into_iter()
        .map(|(on, off, key, velocity)| {
            // Match the adapter's first-free lane policy, including off before on.
            let lane = until.iter().position(|&stop| stop <= on).unwrap();
            until[lane] = off;
            CompiledNote {
                start: frame(hz, on),
                off: frame(hz, off),
                note_tick: i64::from(on) * 240,
                lane: lane as u8,
                key,
                velocity,
            }
        })
        .collect())
}

pub fn performance(
    node: &mut ForgeNode,
    hz: u32,
    block: usize,
    _: &str,
    trace: &mut crate::Trace,
) -> (Vec<f32>, Vec<f32>) {
    let positions: Vec<_> = (0..frame(hz, END)).collect();
    let mut l = vec![0.; positions.len()];
    let mut r = vec![0.; positions.len()];
    for ((t, left), right) in positions
        .chunks(block)
        .zip(l.chunks_mut(block))
        .zip(r.chunks_mut(block))
    {
        trace.measure(t.len(), || node.render(t, left, right));
    }
    (l, r)
}
