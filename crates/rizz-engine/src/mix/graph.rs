//! Control-thread resolution, scheduling and solo isolation.
use std::collections::{BTreeMap, BTreeSet};

use rizz_core::Document;

use super::{Patch, Role};
use crate::arrangement::MainOutput;

pub(crate) struct Graph {
    /// Topological order. All edge indices refer to this array, not the document.
    pub routes: Vec<Route>,
    pub warnings: Vec<String>,
}

pub(crate) struct Route {
    pub document_index: usize,
    pub patch: Patch,
    pub output: Option<usize>,
    pub send: Option<usize>,
    pub side: Option<usize>,
    /// The channel is on or after a solo point; all its outputs are live.
    pub through: bool,
    /// The channel feeds a solo point or supplies required control audio.
    pub needed: bool,
}

impl Route {
    pub fn destinations(&self) -> impl Iterator<Item = usize> + use<> {
        self.output.into_iter().chain(self.send)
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
            let mut resolve = |id, label, fallback| {
                let target = ids.get(&id).copied();
                if target.is_none() {
                    warnings.push(format!("{name}: missing {label} {id}; {fallback}"));
                }
                target
            };
            let output = match p.main_output() {
                MainOutput::Master => None,
                MainOutput::Group(id) => resolve(id, "output", "using Final Mix"),
            };
            let send = p
                .post_fader()
                .and_then(|s| resolve(s.bus, "send target", "send disabled"));
            let side = p
                .sidechain()
                .and_then(|s| resolve(s.source, "sidechain source", "ducking disabled"));
            if output.is_some_and(|j| roles[j] != Role::Group) {
                return Err(format!("{name}: choose a group or Final Mix for output"));
            }
            if send.is_some_and(|j| roles[j] == Role::Track || output == Some(j)) {
                return Err(format!("{name}: send to a different group or effect bus"));
            }
            for j in output.into_iter().chain(send) {
                outgoing[i].push(j);
                degree[j] += 1;
            }
            if let Some(j) = side {
                outgoing[j].push(i);
                degree[i] += 1;
            }
            routes.push(Route {
                document_index: i,
                patch: p,
                output,
                send,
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
            for edge in [&mut route.output, &mut route.send, &mut route.side]
                .into_iter()
                .flatten()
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
                    for j in routes[i].destinations() {
                        routes[j].through = true;
                    }
                }
            }
            for i in (0..n).rev() {
                let feeds_solo = routes[i].destinations().any(|j| routes[j].needed);
                routes[i].needed |= feeds_solo;
                // A key already on a solo path must tap that isolated mix.
                // Requesting its full inputs would also unmute them at master.
                // Only off-path keys need their upstream audio opened here.
                if (routes[i].through || routes[i].needed)
                    && let Some(j) = routes[i].side
                    && !routes[j].through
                {
                    routes[j].needed = true;
                }
            }
        }
        Ok(Self { routes, warnings })
    }
}
