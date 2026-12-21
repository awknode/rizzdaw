//! Each source retains its own slice editor. Only the active layer lives in
//! the editor fields; `others` is in play order with that slot omitted.
use super::{Audio, ClipSource, Loaded, Patch, Request, Sampler, Target, source};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

pub(super) const LIMIT: usize = 8;
const FRAME_LIMIT: usize = 12_000_000;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Zone {
    pub keys: [u8; 2],
    pub velocity: [u8; 2],
    pub group: u8,
    /// Percentages of each played slice, in playback direction.
    pub window: [u8; 2],
    pub bounce: bool,
}

impl Default for Zone {
    fn default() -> Self {
        Self {
            keys: [0, 127],
            velocity: [1, 127],
            group: 0,
            window: [0, 100],
            bounce: false,
        }
    }
}

impl Zone {
    pub fn plain(&self) -> bool {
        *self == Self::default()
    }

    pub fn valid(&self) -> bool {
        self.keys[0] <= self.keys[1]
            && self.keys[1] <= 127
            && self.velocity[0] > 0
            && self.velocity[0] <= self.velocity[1]
            && self.velocity[1] <= 127
            && self.group <= 4
            && self.window[0] < self.window[1]
            && self.window[1] <= 100
    }

    pub fn accepts(&self, key: u8, velocity: u8) -> bool {
        (self.keys[0]..=self.keys[1]).contains(&key)
            && (self.velocity[0]..=self.velocity[1]).contains(&velocity)
    }
}

pub(super) struct Layer {
    pub patch: Patch,
    pub audio: Option<Audio>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bank {
    version: u8,
    pub active: usize,
    pub layers: Vec<Patch>,
}

impl Bank {
    pub fn parse(data: &Value) -> Result<Self, String> {
        let invalid = |e| format!("Invalid sampler data: {e}");
        let bank = if data["version"] == 1 {
            Self {
                version: 2,
                active: 0,
                layers: vec![Patch::deserialize(data).map_err(invalid)?],
            }
        } else {
            Self::deserialize(data).map_err(invalid)?
        };
        if bank.version != 2
            || bank.active >= bank.layers.len()
            || bank.layers.len() > LIMIT
            || !bank.layers.iter().all(Patch::valid)
            || bank.layers.iter().map(|p| p.source.frames()).sum::<usize>() > FRAME_LIMIT
        {
            return Err("Invalid sampler version, source, layer budget or controls".into());
        }
        Ok(bank)
    }

    pub fn offline(self) -> Loaded {
        Loaded {
            layers: self
                .layers
                .into_iter()
                .map(|patch| Layer { patch, audio: None })
                .collect(),
            active: self.active,
            append: false,
        }
    }

    /// Nothing becomes playable until *all* identities have been verified.
    pub fn decode(self) -> Result<Loaded, String> {
        let mut loaded = self.offline();
        for (i, layer) in loaded.layers.iter_mut().enumerate() {
            let saved = &layer.patch.source;
            layer.audio = Some(if let Some(path) = saved.path() {
                source::decode(path, Some(saved))
                    .map_err(|e| format!("Layer {} · {} · {e}", i + 1, path.display()))?
                    .1
            } else {
                Audio::demo()
            });
        }
        Ok(loaded)
    }
}

impl Sampler {
    pub(super) fn layer(&self, index: usize) -> (&Patch, Option<&Audio>) {
        if index == self.active {
            return (&self.patch, self.audio.as_ref());
        }
        let layer = &self.others[index - usize::from(index > self.active)];
        (&layer.patch, layer.audio.as_ref())
    }

    pub(super) fn bank(&self) -> Bank {
        Bank {
            version: 2,
            active: self.active,
            layers: (0..=self.others.len())
                .map(|i| self.layer(i).0.clone())
                .collect(),
        }
    }

    pub(super) fn install_layers(&mut self, mut loaded: Loaded) {
        if loaded.append {
            let new = loaded.layers.remove(0);
            let total = self
                .others
                .iter()
                .map(|l| l.patch.source.frames())
                .sum::<usize>()
                + self.patch.source.frames()
                + new.patch.source.frames();
            if total > FRAME_LIMIT || self.others.len() + 1 >= LIMIT || self.audio.is_none() {
                self.message = "Keep the bank within 8 layers and 12 million frames".into();
                return;
            }
            self.others.push(new);
            self.select_layer(self.others.len());
            self.keys = true;
        } else {
            let editing = loaded.layers.remove(loaded.active);
            self.install(editing.patch, editing.audio);
            self.active = loaded.active;
            self.others = loaded.layers;
            self.keys = !self.others.is_empty();
        }
    }

    pub(super) fn select_layer(&mut self, index: usize) {
        if index == self.active || index > self.others.len() {
            return;
        }
        let mut layers = std::mem::take(&mut self.others);
        layers.insert(
            self.active,
            Layer {
                patch: self.patch.clone(),
                audio: self.audio.take(),
            },
        );
        let next = layers.remove(index);
        self.install(next.patch, next.audio);
        self.active = index;
        self.others = layers;
    }

    pub(super) fn remove_layer(&mut self) {
        if self.others.is_empty() {
            return;
        }
        let mut layers = std::mem::take(&mut self.others);
        let index = self.active.min(layers.len() - 1);
        let next = layers.remove(index);
        self.install(next.patch, next.audio);
        self.active = index;
        self.others = layers;
    }

    pub(crate) fn add_layer(
        &mut self,
        path: PathBuf,
        clip: Option<ClipSource>,
    ) -> Result<(), String> {
        if self.loading() || self.audio.is_none() {
            return Err("Wait for sampler sources to be ready".into());
        }
        if self.others.len() + 1 >= LIMIT {
            return Err("Remove a layer first · 8 maximum".into());
        }
        self.request(Request {
            browser: false,
            path,
            target: Target::Add(clip),
        });
        Ok(())
    }
}
