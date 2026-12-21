//! Registry projection; browsing never opens a module or probes a file.
use super::*;
use rizz_plugin::cache::{LayoutStatus, layout_status};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Builtin(BuiltinKind),
    Plugin(&'a PluginDescriptor),
}

pub(super) fn supported(d: &PluginDescriptor) -> bool {
    d.is_effect
        && !d.is_instrument
        && matches!(
            layout_status(d),
            LayoutStatus::FullyRouted | LayoutStatus::MainOnly
        )
}

pub(super) fn verdict(d: &PluginDescriptor) -> String {
    match layout_status(d) {
        LayoutStatus::FullyRouted => "Fully routed".into(),
        LayoutStatus::MainOnly => "Main only · Extra ports not routed".into(),
        LayoutStatus::Unsupported(reason) => format!("Unsupported · {reason}"),
        LayoutStatus::ProbeFailed(reason) => format!("Probe failed · {reason}"),
    }
}

impl<'a> Source<'a> {
    pub(super) fn name(self) -> &'a str {
        match self {
            Self::Builtin(k) => k.label(),
            Self::Plugin(d) => &d.name,
        }
    }

    fn vendor(self) -> &'a str {
        match self {
            Self::Builtin(_) => "RizzDAW",
            Self::Plugin(d) if d.vendor.trim().is_empty() => "Unknown vendor",
            Self::Plugin(d) => d.vendor.trim(),
        }
    }

    fn format(self) -> &'static str {
        match self {
            Self::Builtin(_) => "Built-in",
            Self::Plugin(d) if d.id.starts_with("vst3:") => "VST3",
            Self::Plugin(_) => "CLAP",
        }
    }

    fn key(self) -> String {
        match self {
            Self::Builtin(k) => k.type_str().into(),
            Self::Plugin(d) => format!("plugin:{}", d.id),
        }
    }

    fn categories(self) -> Vec<&'a str> {
        use BuiltinKind::*;
        match self {
            Self::Builtin(k) => vec![
                "Effects",
                match k {
                    GainPan | Imager => "utility",
                    Filter | AutoFilter | Formant => "filter",
                    Compressor | Multiband | Gate | DeEsser | Limiter | Squash | Pump
                    | Transient => "dynamics",
                    Equalizer => "equalizer",
                    Delay => "delay",
                    Reverb => "reverb",
                    Chorus | Flanger | Phaser | FreqShift => "modulation",
                    Saturation | Distortion | Shaper | Crush => "distortion",
                },
            ],
            Self::Plugin(d) => {
                let mut tags = vec![if d.is_instrument {
                    "Instruments"
                } else if d.is_effect {
                    "Effects"
                } else {
                    "Other"
                }];
                for f in &d.features {
                    match f.as_str() {
                        tag if tag.starts_with("rizz:") => continue,
                        "" | "audio-effect" | "instrument" | "stereo" | "mono" | "vst3" => continue,
                        "compressor" | "gate" | "limiter" | "expander" | "de-esser"
                        | "transient-shaper" => tags.push("dynamics"),
                        "chorus" | "flanger" | "phaser" | "tremolo" => tags.push("modulation"),
                        _ => (),
                    }
                    tags.push(f);
                }
                tags
            }
        }
    }
}

const PREF_LIMIT: usize = 256 * 1024;

#[derive(Default)]
pub(super) struct Favourites {
    ids: BTreeSet<String>,
    loaded: bool,
}

impl Favourites {
    fn path(s: &Session) -> PathBuf {
        s.paths.local.join("plugins/favourites-v1.json")
    }

    pub(super) fn load(&mut self, s: &Session) -> Result<(), String> {
        let path = Self::path(s);
        if path.try_exists().map_err(|e| e.to_string())? {
            self.ids = serde_json::from_slice(&state::read_limited(&path, PREF_LIMIT)?)
                .map_err(|_| "Invalid favourites file · Left unchanged")?;
        } else {
            self.ids.clear();
        }
        self.loaded = true;
        Ok(())
    }

    pub(super) fn toggle(&mut self, s: &Session, id: &str) -> Result<(), String> {
        // Re-read before writing; never replace an unknown or broken file.
        self.load(s)?;
        let mut ids = self.ids.clone();
        if !ids.remove(id) {
            ids.insert(id.into());
        }
        let data = serde_json::to_vec(&ids).map_err(|e| e.to_string())?;
        if data.len() > PREF_LIMIT {
            return Err("Favourites file full".into());
        }
        let path = Self::path(s);
        std::fs::create_dir_all(s.paths.local.join("plugins")).map_err(|e| e.to_string())?;
        let tmp = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
        state::write_new(&tmp, &data)?;
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(tmp);
            e.to_string()
        })?;
        self.ids = ids;
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Filter {
    pub(super) search: String,
    pub(super) format: String,
    pub(super) category: String,
    pub(super) vendor: String,
    pub(super) favourites: bool,
    pub(super) insertable: bool,
    pub(super) sort: &'static str,
}

pub(super) struct Row<'a> {
    pub(super) source: Source<'a>,
    key: String,
    saved: bool,
    pub(super) blocked: Option<&'static str>,
}

impl Filter {
    pub(super) fn rows<'a>(
        &self,
        plugins: &'a [PluginDescriptor],
        fav: &Favourites,
    ) -> Vec<Row<'a>> {
        let mut counts = BTreeMap::new();
        for d in plugins {
            *counts.entry(&d.id).or_insert(0) += 1;
        }
        let search = self.search.to_lowercase();
        let mut rows = Vec::new();
        for source in rizz_dsp::available_builtins()
            .map(Source::Builtin)
            .chain(plugins.iter().map(Source::Plugin))
        {
            let key = source.key();
            let saved = fav.ids.contains(&key);
            let blocked = match source {
                Source::Plugin(d) if counts[&d.id] > 1 => {
                    Some("Duplicate ID · Remove duplicates and rescan")
                }
                Source::Plugin(d) => match layout_status(d) {
                    LayoutStatus::ProbeFailed(_) => Some("Class probe failed"),
                    LayoutStatus::Unsupported(_) => Some("Unsupported layout"),
                    _ if d.is_instrument => Some("Use Live plugins in the piano roll"),
                    _ => None,
                },
                _ => None,
            };
            if (self.favourites && !saved)
                || (self.insertable && blocked.is_some())
                || (!self.format.is_empty() && self.format != source.format())
                || (!self.vendor.is_empty() && self.vendor != source.vendor())
                || (!self.category.is_empty()
                    && !source.categories().contains(&self.category.as_str()))
            {
                continue;
            }
            if !search.is_empty() {
                let text = format!(
                    "{} {} {} {key} {}",
                    source.name(),
                    source.vendor(),
                    source.format(),
                    source.categories().join(" ")
                )
                .to_lowercase();
                if !search.split_whitespace().all(|w| text.contains(w)) {
                    continue;
                }
            }
            rows.push(Row {
                source,
                key,
                saved,
                blocked,
            });
        }
        rows.sort_by_cached_key(|row| {
            let src = row.source;
            let group = match self.sort {
                "Vendor" => src.vendor(),
                "Format" => src.format(),
                "Favourites first" if !row.saved => "1",
                _ => "",
            };
            (
                group.to_lowercase(),
                src.name().to_lowercase(),
                row.key.clone(),
            )
        });
        rows
    }

    fn controls(&mut self, ui: &mut egui::Ui, plugins: &[PluginDescriptor]) {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Name, vendor, tag or ID")
                    .desired_width(205.),
            );
            ui.checkbox(&mut self.favourites, "Favourites");
            ui.checkbox(&mut self.insertable, "Stereo effects");
            if ui.button("Clear").clicked() {
                *self = Self::default();
            }
        });
        ui.horizontal_wrapped(|ui| {
            let all = || {
                rizz_dsp::available_builtins()
                    .map(Source::Builtin)
                    .chain(plugins.iter().map(Source::Plugin))
            };
            for (title, choice, values) in [
                (
                    "All formats",
                    &mut self.format,
                    BTreeSet::from(["Built-in", "CLAP", "VST3"]),
                ),
                (
                    "All vendors",
                    &mut self.vendor,
                    all().map(Source::vendor).collect(),
                ),
                (
                    "All categories",
                    &mut self.category,
                    all().flat_map(Source::categories).collect(),
                ),
            ] {
                egui::ComboBox::from_id_salt(title)
                    .width(112.)
                    .selected_text(if choice.is_empty() {
                        title
                    } else {
                        choice.as_str()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(choice, String::new(), title);
                        for value in values {
                            ui.selectable_value(choice, value.to_owned(), value);
                        }
                    });
            }
            egui::ComboBox::from_id_salt("order")
                .selected_text(if self.sort.is_empty() {
                    "Sort: Name"
                } else {
                    self.sort
                })
                .show_ui(ui, |ui| {
                    for sort in ["Name", "Vendor", "Format", "Favourites first"] {
                        ui.selectable_value(&mut self.sort, sort, sort);
                    }
                });
        });
    }
}

impl Library {
    pub(super) fn browse(
        &mut self,
        s: &Session,
        ui: &mut egui::Ui,
    ) -> Result<Option<Plan>, String> {
        if !self.favourites.loaded {
            self.favourites.loaded = true;
            if let Err(e) = self.favourites.load(s) {
                self.message = e;
            }
        }
        let plugins = s.host().registry().plugins();
        self.filter.controls(ui, plugins);
        let rows = self.filter.rows(plugins, &self.favourites);
        ui.small(format!(
            "{} matches · {} scanned plugins · Manage folders in Settings",
            rows.len(),
            plugins.len()
        ));
        if rows.is_empty() {
            ui.label("No matches. Clear filters or rescan plugins.");
        }
        let mut pick = None;
        let mut star = None;
        let height = ui.spacing().interact_size.y.max(24.);
        egui::ScrollArea::vertical()
            .id_salt("catalog")
            .max_height(370.)
            .show_rows(ui, height, rows.len(), |ui, range| {
                for row in &rows[range] {
                    let src = row.source;
                    ui.horizontal(|ui| {
                        ui.set_min_height(height);
                        if ui
                            .selectable_label(row.saved, if row.saved { "Saved" } else { "+ Fav" })
                            .on_hover_text("Toggle favourite")
                            .clicked()
                        {
                            star = Some(&row.key);
                        }
                        let button = match src {
                            Source::Builtin(_) => "Insert",
                            Source::Plugin(_) => "Insert…",
                        };
                        if ui
                            .add_enabled(
                                row.blocked.is_none() && !s.read_only(),
                                egui::Button::new(button),
                            )
                            .on_disabled_hover_text(row.blocked.unwrap_or("Read-only project"))
                            .clicked()
                        {
                            pick = Some(src);
                        }
                        let category = src.categories();
                        let mut text = format!(
                            "{}  ·  {}  /  {}  ·  {}",
                            src.name(),
                            src.vendor(),
                            src.format(),
                            category.get(1).unwrap_or(&category[0])
                        );
                        if let Source::Plugin(d) = src {
                            text.push_str("  ·  ");
                            text.push_str(&verdict(d));
                        }
                        ui.add(egui::Label::new(text).truncate()).on_hover_ui(|ui| {
                            ui.strong(src.name());
                            ui.label(category.join(" · "));
                            if let Source::Plugin(d) = src {
                                ui.label(verdict(d));
                                ui.label(format!("{} {} · {}", d.vendor, d.version, d.id));
                                ui.label(d.path.display().to_string());
                            }
                            if let Some(reason) = row.blocked {
                                ui.label(reason);
                            }
                        });
                    });
                }
            });
        if let Some(key) = star {
            self.favourites.toggle(s, key)?;
        }
        pick.map(|source| Plan::insert(s, source)).transpose()
    }
}
