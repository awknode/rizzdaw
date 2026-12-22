//! Read-only channel projection. Indices are document order, followed by Final Mix.
//! Keep control dependencies distinct from audio paths even when they share endpoints.

use std::collections::{BTreeMap, VecDeque};

use rizz_core::{DeviceKind, Document};
use rizz_engine::mix::v2::{Patch, Role, Tap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Main,
    Send,
    Cue,
}

pub(super) struct Link {
    pub from: usize,
    pub to: usize,
    pub kind: Kind,
    pub label: String,
}

pub(super) struct Graph {
    pub roles: Vec<Role>,
    pub links: Vec<Link>,
    /// Incident link indices in display order, including control edges.
    pub incident: Vec<Vec<usize>>,
    pub warnings: Vec<String>,
    pub columns: Vec<Vec<usize>>,
}

fn tap(t: Tap) -> &'static str {
    match t {
        Tap::PreFader => "pre",
        Tap::PostFader => "post",
    }
}

pub(super) fn device_name(kind: &DeviceKind) -> &str {
    match kind {
        DeviceKind::Builtin(kind) => kind.label(),
        DeviceKind::Clap { plugin_name, .. } => plugin_name.as_str(),
    }
}

impl Graph {
    pub fn read(doc: &Document) -> Result<Self, String> {
        let tracks = doc.tracks();
        let master = tracks.len();
        let ids: BTreeMap<_, _> = tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id(), i))
            .collect();
        if ids.len() != master {
            return Err("Duplicate channel ID".into());
        }
        let patches = tracks
            .iter()
            .map(|t| Patch::read(t).map_err(|e| format!("{}: {e}", t.name())))
            .collect::<Result<Vec<_>, _>>()?;
        let roles: Vec<_> = patches.iter().map(|p| p.role).collect();
        let mut warnings = Vec::new();
        let mut links = Vec::new();
        for (i, patch) in patches.iter().enumerate() {
            let track = &tracks[i];
            let name = track.name();
            patch
                .validate_targets(|id| ids.get(&id).map(|&j| roles[j]))
                .map_err(|e| format!("{name}: {e}"))?;
            // Match the engine's recoverable deleted-target behavior. Only
            // a missing main output falls back to Final Mix.
            let to = match patch.output {
                Some(id) => ids.get(&id).copied().unwrap_or_else(|| {
                    warnings.push(format!("{name}: missing output, using Final Mix"));
                    master
                }),
                None => master,
            };
            links.push(Link {
                from: i,
                to,
                kind: Kind::Main,
                label: "Output".into(),
            });
            for (slot, send) in patch.sends.iter().enumerate() {
                let Some(&to) = ids.get(&send.target) else {
                    warnings.push(format!("{name}: send {} unavailable", slot + 1));
                    continue;
                };
                links.push(Link {
                    from: i,
                    to,
                    kind: Kind::Send,
                    label: format!("Send {} · {:+.1} dB · {}", slot + 1, send.db, tap(send.tap)),
                });
            }
            if let Some(id) = patch.duck_from {
                if let Some(&from) = ids.get(&id) {
                    links.push(Link {
                        from,
                        to: i,
                        kind: Kind::Cue,
                        label: format!(
                            "Duck · {:.1} dB · {}",
                            patch.duck.amount_db,
                            tap(patch.duck.key_tap)
                        ),
                    });
                } else {
                    warnings.push(format!("{name}: duck source unavailable"));
                }
            }
            for key in &patch.device_keys {
                let Some(&from) = ids.get(&key.source) else {
                    warnings.push(format!("{name}: key source unavailable"));
                    continue;
                };
                let Some((index, device)) = track
                    .devices()
                    .iter()
                    .enumerate()
                    .find(|(_, d)| d.id() == key.device)
                else {
                    return Err(format!("{name}: missing key destination"));
                };
                let kind = device_name(device.kind());
                let state = if device.enabled() { "" } else { " · bypassed" };
                links.push(Link {
                    from,
                    to: i,
                    kind: Kind::Cue,
                    label: format!("Key {:02} {kind} · {}{state}", index + 1, tap(key.tap)),
                });
            }
        }
        let columns = columns(master + 1, &links)?;
        let mut incident = vec![Vec::new(); master + 1];
        for (index, link) in links.iter().enumerate() {
            incident[link.from].push(index);
            incident[link.to].push(index);
        }
        Ok(Self {
            roles,
            links,
            incident,
            warnings,
            columns,
        })
    }

    /// Follow audio in each direction independently. Sharing a downstream
    /// bus doesn't put the other inputs on the selected channel's path.
    /// Direct key and duck dependencies stop at the detector.
    pub fn trace(&self, focus: usize) -> Vec<bool> {
        let mut active = vec![false; self.links.len()];
        for reverse in [false, true] {
            let mut visited = vec![false; self.incident.len()];
            let mut stack = vec![focus];
            while let Some(node) = stack.pop() {
                if visited[node] {
                    continue;
                }
                visited[node] = true;
                for &i in &self.incident[node] {
                    let link = &self.links[i];
                    if link.kind == Kind::Cue {
                        active[i] |= node == focus;
                    } else if reverse && link.to == node {
                        active[i] = true;
                        stack.push(link.from);
                    } else if !reverse && link.from == node {
                        active[i] = true;
                        stack.push(link.to);
                    }
                }
            }
        }
        active
    }
}

/// Rank by longest dependency distance to Final Mix, then pack each
/// column in document order. Iterative even for deeply nested groups.
fn columns(n: usize, links: &[Link]) -> Result<Vec<Vec<usize>>, String> {
    let mut incoming = vec![Vec::new(); n];
    let mut remaining = vec![0; n];
    for link in links {
        incoming[link.to].push(link.from);
        remaining[link.from] += 1;
    }
    let mut depth = vec![0; n];
    let mut ready: VecDeque<_> = (0..n).filter(|&i| remaining[i] == 0).collect();
    while let Some(to) = ready.pop_front() {
        for &from in &incoming[to] {
            depth[from] = depth[from].max(depth[to] + 1);
            remaining[from] -= 1;
            if remaining[from] == 0 {
                ready.push_back(from);
            }
        }
    }
    if remaining.iter().any(|&count| count != 0) {
        return Err("Routing cycle · check outputs, sends and key sources".into());
    }
    let last = depth.iter().copied().max().unwrap_or(0);
    let mut columns = vec![Vec::new(); last + 1];
    for (i, rank) in depth.into_iter().enumerate() {
        columns[last - rank].push(i);
    }
    Ok(columns)
}
