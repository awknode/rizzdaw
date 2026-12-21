//! User sounds are read on a worker, then applied from the checked snapshot.
//! A path is never a replacement instruction: the musician chooses a row and
//! a target explicitly. No writes to the originating bank.
use super::{Palette, Studio, stop_preview};
use rizz_engine::forge_live::RecipeStateClass;
use rizzdaw_rune::controller::forge::user_bank::{UserBank, UserPreset};
use rune::{El, FileDialogOptions, TextEdit, TextStyle, Tx, col, row, text_input};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
};

struct Sound {
    preset: UserPreset,
    search: String,
}

struct Bank {
    sounds: Vec<Sound>,
    issues: Vec<String>,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) open: bool,
    path: TextEdit,
    search: TextEdit,
    favourites: bool,
    page: usize,
    status: String,
    choosing: bool,
    scan: Option<mpsc::Receiver<Result<UserBank, String>>>,
    issue: usize,
    bank: Option<Arc<Bank>>,
}

impl State {
    pub(super) fn busy(&self) -> bool {
        self.scan.is_some()
    }
}

pub(super) fn open(s: &mut Studio) {
    stop_preview(s);
    s.browser.user_presets.open = true;
}

fn load(s: &mut Studio, folder: PathBuf) {
    let state = &mut s.browser.user_presets;
    if !state.open || state.busy() || state.choosing {
        return;
    }
    state.bank = None;
    state.page = 0;
    state.favourites = false;
    state.search = TextEdit::default();
    if !folder.is_absolute() {
        state.status = "Enter the full path of a preset folder".into();
        return;
    }
    match UserBank::scan(folder) {
        Ok(job) => {
            state.scan = Some(job);
            state.status = "Reading user presets…".into();
        }
        Err(e) => state.status = format!("Cannot start preset import: {e}"),
    }
}

fn load_path(s: &mut Studio) {
    let path = PathBuf::from(&s.browser.user_presets.path.text);
    load(s, path);
}

fn browse(s: &mut Studio, tx: &mut Tx) {
    let session = s.session_id;
    let state = &mut s.browser.user_presets;
    if state.choosing || state.busy() {
        return;
    }
    state.choosing = true;
    tx.open_folder(
        FileDialogOptions {
            title: "Choose a Forge preset folder".into(),
            ..Default::default()
        },
        move |s: &mut Studio, result, tx| {
            if session != s.session_id {
                return;
            }
            let state = &mut s.browser.user_presets;
            state.choosing = false;
            if !state.open {
                return;
            }
            match result {
                Ok(Some(path)) => {
                    // Keep native spelling through the scan; never use lossy
                    // display text to reconstitute an OS-provided path.
                    state.path = TextEdit::new(path.to_str().unwrap_or_default());
                    load(s, path);
                }
                Ok(None) => (),
                Err(e) => {
                    state.status = format!("Enter a folder path and choose Import · {e}");
                    tx.focus("user-preset-path", false);
                }
            }
        },
    );
}

pub(super) fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    let state = &mut s.browser.user_presets;
    let Some(job) = state.scan.as_ref() else {
        return false;
    };
    match job.try_recv() {
        Err(mpsc::TryRecvError::Empty) => {
            tx.wake_after(std::time::Duration::from_millis(60));
            return false;
        }
        Ok(Ok(bank)) => {
            let sounds: Vec<_> = bank
                .presets()
                .iter()
                .map(|preset| Sound {
                    search: format!(
                        "{} {}",
                        preset.name(),
                        preset
                            .path()
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                    )
                    .to_lowercase(),
                    preset: preset.clone(),
                })
                .collect();
            state.issue = 0;
            state.status = if let Some(issue) = bank.issues().first() {
                format!(
                    "{} loaded · skipped 1/{}: {issue}",
                    sounds.len(),
                    bank.issues().len()
                )
            } else if sounds.is_empty() {
                "No .json files found · choose a folder of portable Forge sessions or v1 patches"
                    .into()
            } else {
                format!(
                    "{} presets ready · Apply embeds the sound with your MIDI",
                    sounds.len()
                )
            };
            state.bank = Some(Arc::new(Bank {
                sounds,
                issues: bank.issues().to_vec(),
            }));
        }
        Ok(Err(e)) => state.status = format!("Import failed: {e:#}"),
        Err(_) => state.status = "Preset reader stopped · try another folder".into(),
    }
    state.scan = None;
    true
}

fn apply(
    s: &mut Studio,
    bank: &Arc<Bank>,
    index: usize,
    target: Option<rizz_core::TrackId>,
    revision: u64,
) {
    let Some(id) = target else {
        s.notice = "Select a Forge instrument track first".into();
        return;
    };
    if !s.browser.user_presets.open
        || !s
            .browser
            .user_presets
            .bank
            .as_ref()
            .is_some_and(|b| Arc::ptr_eq(b, bank))
        || s.song.doc().tracks().get(s.track).map(|t| t.id()) != Some(id)
        || s.song.ctl.document_revision() != revision
    {
        s.notice = "Track or bank changed · choose the sound again".into();
        return;
    }
    if crate::forge::editing(s)
        || crate::forge::pending(s)
        || s.song.ctl.undo_stack().in_gesture()
        || s.record.active()
        || s.automation.active()
    {
        s.notice = "Finish the active take or edit before loading a sound".into();
        return;
    }
    let Some(sound) = bank.sounds.get(index) else {
        return;
    };
    stop_preview(s);
    s.run(|ctl| ctl.assign_user_preset(id, &sound.preset));
    if s.notice.is_empty() {
        s.forge.open = true;
        s.notice = format!(
            "Rack macros use 32-bit precision · {} · MIDI retained · Undo restores the previous sound",
            sound.preset.name()
        );
    }
    s.browser.user_presets.status.clone_from(&s.notice);
}

pub(super) fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let state = &s.browser.user_presets;
    let u = p.scale;
    let width = (w - 40. * u).max(300. * u);
    let input_w = (width - 232. * u).max(90. * u);
    let blocked = state.choosing || state.busy();
    let message = if state.status.is_empty() {
        "Choose a folder of portable Forge sessions or v1 patches (.json). Apply embeds a copy."
    } else {
        state.status.as_str()
    };
    let mut panel = col()
        .key("user-presets")
        .size(w, h)
        .padding(20. * u)
        .gap(9. * u)
        .fill(p.panel)
        .child(
            row()
                .h(32. * u)
                .gap(14. * u)
                .child(
                    p.control("user-preset-back", "← Browser", 108., false, |s| {
                        s.browser.user_presets.open = false
                    }),
                )
                .child(p.label("Forge  /  User presets", 18., 700., p.accent)),
        )
        .child(
            row()
                .gap(8. * u)
                .h(32. * u)
                .child(
                    text_input(&state.path, TextStyle::new(14. * u, 500.))
                        .key("user-preset-path")
                        .label("Preset folder path")
                        .placeholder("Full path to a folder of Forge presets", p.dim)
                        .single_line()
                        .size(input_w, 30. * u)
                        .padding(6. * u)
                        .fill(p.bg)
                        .color(p.ink)
                        .disabled(blocked)
                        .on_edit(|s: &mut Studio| &mut s.browser.user_presets.path)
                        .on_submit(|s: &mut Studio, _| load_path(s)),
                )
                .child(
                    p.control("user-preset-import", "Import", 98., true, load_path)
                        .disabled(blocked),
                )
                .child(
                    p.control("user-preset-browse", "Browse…", 100., false, |_| {})
                        .on_press(browse)
                        .disabled(blocked),
                ),
        )
        .child(
            p.label(message, 13., 550., p.dim)
                .key("user-preset-status")
                .size(width, 36. * u)
                .max_lines(2),
        );
    let Some(bank) = &state.bank else {
        return panel;
    };
    let query = state.search.text.to_lowercase();
    let filtered: Vec<_> = bank
        .sounds
        .iter()
        .enumerate()
        .filter(|(_, sound)| {
            (!state.favourites || s.browser.core.is_favourite(sound.preset.path()))
                && sound.search.contains(&query)
        })
        .collect();
    let count = ((h / u - 236.) / 39.).floor().max(1.) as usize;
    let pages = filtered.len().div_ceil(count).max(1);
    let page = state.page.min(pages - 1);
    let track = s.song.doc().tracks().get(s.track);
    let target = track.map(|t| t.id());
    let revision = s.song.ctl.document_revision();
    panel = panel
        .child(
            row()
                .gap(8. * u)
                .h(30. * u)
                .child(
                    text_input(&state.search, TextStyle::new(14. * u, 500.))
                        .key("user-preset-search")
                        .label("Filter presets")
                        .placeholder("Filter by sound or filename", p.dim)
                        .single_line()
                        .size(input_w, 30. * u)
                        .padding(6. * u)
                        .fill(p.bg)
                        .color(p.ink)
                        .on_edit(|s: &mut Studio| {
                            let state = &mut s.browser.user_presets;
                            state.page = 0;
                            &mut state.search
                        }),
                )
                .child(p.control(
                    "user-preset-favourites",
                    "Favourites",
                    105.,
                    state.favourites,
                    |s| {
                        let state = &mut s.browser.user_presets;
                        state.page = 0;
                        state.favourites = !state.favourites;
                    },
                ))
                .child(
                    p.control("user-preset-issues", "Skipped", 94., false, |s| {
                        let state = &mut s.browser.user_presets;
                        if let Some(bank) = state.bank.as_ref().filter(|b| !b.issues.is_empty()) {
                            state.issue = (state.issue + 1) % bank.issues.len();
                            state.status = format!(
                                "Skipped {}/{}: {}",
                                state.issue + 1,
                                bank.issues.len(),
                                bank.issues[state.issue]
                            );
                        }
                    })
                    .disabled(bank.issues.is_empty()),
                ),
        )
        .child(
            row()
                .gap(8. * u)
                .h(30. * u)
                .child(
                    p.control("user-preset-prev", "Prev", 64., false, move |s| {
                        s.browser.user_presets.page = page.saturating_sub(1)
                    })
                    .disabled(page == 0),
                )
                .child(
                    p.control("user-preset-next", "Next", 64., false, move |s| {
                        s.browser.user_presets.page = page + 1
                    })
                    .disabled(page + 1 >= pages),
                )
                .child(
                    p.label(
                        format!(
                            "{} matches · {}/{}    /    Apply to: {}",
                            filtered.len(),
                            page + 1,
                            pages,
                            track.map_or("Select a track", |t| t.name())
                        ),
                        13.,
                        650.,
                        p.accent,
                    )
                    .w(input_w)
                    .max_lines(1),
                ),
        );
    for (index, sound) in filtered.into_iter().skip(page * count).take(count) {
        let sound = &sound.preset;
        let path = sound.path().to_owned();
        let filename = path.file_name().unwrap_or_default().to_string_lossy();
        let source = match sound.recipe_state() {
            RecipeStateClass::Exact => filename.into_owned(),
            RecipeStateClass::Legacy => format!("Patch / legacy · {filename}"),
        };
        let fav = s.browser.core.is_favourite(&path);
        let bank = bank.clone();
        panel = panel.child(
            row()
                .h(30. * u)
                .gap(8. * u)
                .child(
                    p.control(
                        &format!("user-preset-pin-{index}"),
                        if fav { "★" } else { "☆" },
                        44.,
                        fav,
                        move |s| s.browser.core.toggle_favourite(&path),
                    )
                    .label(format!("Favourite {}", sound.name())),
                )
                .child(
                    p.label(sound.name(), 14., 650., p.ink)
                        .w(input_w * 0.5)
                        .max_lines(1),
                )
                .child(
                    p.label(source, 12., 500., p.dim)
                        .w(input_w * 0.5)
                        .max_lines(1),
                )
                .child(
                    p.control(
                        &format!("user-preset-apply-{index}"),
                        "Apply",
                        108.,
                        true,
                        move |s| apply(s, &bank, index, target, revision),
                    )
                    .label(format!(
                        "Apply {} from {}",
                        sound.name(),
                        sound.path().display()
                    )),
                ),
        );
    }
    panel
}
