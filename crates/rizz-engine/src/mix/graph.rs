//! Control-thread resolution, scheduling and solo isolation.
use std::collections::{BTreeMap, BTreeSet};

use rizz_core::Document;

use super::v2::{DeviceKey, Patch, Send};

pub(crate) struct Graph {
    /// Topological order. All edge indices refer to this array, not the document.
    pub routes: Vec<Route>,
    pub warnings: Vec<String>,
}

pub(crate) struct Route {
    pub document_index: usize,
    pub patch: super::Patch,
    pub duck: super::v2::Duck,
    // The serial scheduler's test fixture models one classic send.
    #[cfg(test)]
    pub send: Option<usize>,
    pub output: Option<usize>,
    pub sends: Vec<(usize, Send)>,
    pub keys: Vec<(usize, DeviceKey)>,
    pub side: Option<usize>,
    /// The channel is on or after a solo point; all its outputs are live.
    pub through: bool,
    /// The channel feeds a solo point or supplies required control audio.
    pub needed: bool,
}

impl Route {
    pub fn destinations(&self) -> impl Iterator<Item = usize> + '_ {
        self.output
            .into_iter()
            .chain(self.sends.iter().map(|s| s.0))
    }
}

impl Graph {
    pub fn build(doc: &Document) -> Result<Self, String> {
        let tracks = doc.tracks();
        let n = tracks.len();
        let ids: BTreeMap<_, _> = tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id(), i))
            .collect();
        if ids.len() != n {
            return Err("Duplicate track ID in routing graph".into());
        }
        let patches = tracks
            .iter()
            .map(|t| Patch::read(t).map_err(|e| format!("{}: {e}", t.name())))
            .collect::<Result<Vec<_>, _>>()?;
        let mut warnings = vec![];
        let mut routes = Vec::with_capacity(n);
        let mut outgoing = vec![vec![]; n];
        let mut degree = vec![0usize; n];
        let solo = tracks.iter().any(|t| t.solo());
        let roles: Vec<_> = patches.iter().map(|p| p.role).collect();
        for (i, p) in patches.into_iter().enumerate() {
            let name = tracks[i].name();
            p.validate_targets(|id| ids.get(&id).map(|&j| roles[j]))
                .map_err(|e| format!("{name}: {e}"))?;
            let mut resolve = |id, label, fallback| {
                let target = ids.get(&id).copied();
                if target.is_none() {
                    warnings.push(format!("{name}: missing {label} {id}; {fallback}"));
                }
                target
            };
            let output = p
                .output
                .and_then(|id| resolve(id, "output", "using Final Mix"));
            let sends: Vec<_> = p
                .sends
                .iter()
                .filter_map(|&s| resolve(s.target, "send target", "send disabled").map(|j| (j, s)))
                .collect();
            let keys: Vec<_> = p
                .device_keys
                .iter()
                .filter_map(|&k| {
                    resolve(k.source, "device key source", "key disabled").map(|j| (j, k))
                })
                .collect();
            let side = p
                .duck_from
                .and_then(|id| resolve(id, "sidechain source", "ducking disabled"));
            for j in output.into_iter().chain(sends.iter().map(|s| s.0)) {
                outgoing[i].push(j);
                degree[j] += 1;
            }
            for j in side.into_iter().chain(keys.iter().map(|k| k.0)) {
                outgoing[j].push(i);
                degree[i] += 1;
            }
            routes.push(Route {
                document_index: i,
                duck: p.duck,
                #[cfg(test)]
                send: sends.first().map(|s| s.0),
                // Channel consumes the classic stage settings; Return has
                // the same dry stage as Group. Routing uses resolved edges.
                patch: super::Patch {
                    role: match p.role {
                        super::v2::Role::Track => super::Role::Track,
                        super::v2::Role::Group | super::v2::Role::Return => super::Role::Group,
                        super::v2::Role::Room => super::Role::Room,
                        super::v2::Role::Echo => super::Role::Echo,
                    },
                    send_db: sends.first().map_or(p.idle_send_db, |s| s.1.db),
                    duck_from: p.duck_from,
                    duck_db: p.duck.amount_db,
                    volume: p.volume,
                    pan: p.pan,
                    cutoff: p.cutoff,
                    ..Default::default()
                },
                output,
                sends,
                keys,
                side,
                through: !solo || tracks[i].solo(),
                needed: tracks[i].solo(),
            });
        }

        // Kahn with document-order ties preserves the exact sum order of a
        // flat project. Iterative even for very deeply nested groups.
        let mut ready: BTreeSet<_> = (0..n).filter(|&i| degree[i] == 0).collect();
        let mut rank = vec![0; n];
        let mut count = 0;
        while let Some(i) = ready.pop_first() {
            rank[i] = count;
            count += 1;
            for &j in &outgoing[i] {
                degree[j] -= 1;
                if degree[j] == 0 {
                    ready.insert(j);
                }
            }
        }
        if count != n {
            return Err("Routing cycle: check outputs, sends and duck sources".into());
        }
        for route in &mut routes {
            #[cfg(test)]
            if let Some(j) = &mut route.send {
                *j = rank[*j];
            }
            for edge in [&mut route.output, &mut route.side]
                .into_iter()
                .flatten()
                .chain(route.sends.iter_mut().map(|s| &mut s.0))
                .chain(route.keys.iter_mut().map(|k| &mut k.0))
            {
                *edge = rank[*edge];
            }
        }
        routes.sort_unstable_by_key(|r| rank[r.document_index]);
        if solo {
            // Only audio edges carry solo downstream. A reverse pass opens
            // inputs to soloed buses and sidechains, not their other outputs.
            for i in 0..n {
                if routes[i].through {
                    let (done, later) = routes.split_at_mut(i + 1);
                    for j in done[i].destinations() {
                        later[j - i - 1].through = true;
                    }
                }
            }
            for i in (0..n).rev() {
                let feeds_solo = routes[i].destinations().any(|j| routes[j].needed);
                routes[i].needed |= feeds_solo;
                // A key already on a solo path must tap that isolated mix.
                // Requesting its full inputs would also unmute them at master.
                // Only off-path keys need their upstream audio opened here.
                let (earlier, rest) = routes.split_at_mut(i);
                let route = &rest[0];
                if route.through || route.needed {
                    for j in route.side.into_iter().chain(route.keys.iter().map(|k| k.0)) {
                        if !earlier[j].through {
                            earlier[j].needed = true;
                        }
                    }
                }
            }
        }
        Ok(Self { routes, warnings })
    }
}
