//! Recovery workspace for a project that could not become the active song.
use super::{Page, Palette, Studio, Transition, session};
use rizz_core::ProjectId;
use rizzdaw_rune::controller::relink::Repair;
use rune::{El, FileDialogOptions, Tx, el};
use std::path::{Path, PathBuf};

#[cfg(feature = "workspace-experimental")]
#[path = "relink/portability.rs"]
mod portability;

#[derive(Default)]
pub struct State {
    draft: Option<Repair>,
    selected: usize,
    dialog: Option<ProjectId>,
    published: Option<(PathBuf, blake3::Hash)>,
    message: String,
}

pub fn offer(s: &mut Studio, path: &Path) -> bool {
    offer_generation(s, path, None)
}

pub(super) fn offer_generation(
    s: &mut Studio,
    path: &Path,
    reviewed: Option<blake3::Hash>,
) -> bool {
    let Ok(Some(draft)) = Repair::inspect_generation(path, reviewed) else {
        // A refused deferred Open leaves this panel mounted. Retain the
        // publication for retry, but don't leave its old success message up.
        if let Some((copy, hash)) = &s.relink.published
            && copy == path
            && reviewed == Some(*hash)
        {
            s.relink.message =
                "Cannot open repaired copy. Check its audio and restore the saved version.".into();
        }
        return false;
    };
    s.relink = State {
        draft: Some(draft),
        ..Default::default()
    };
    s.switch(Page::Relink);
    s.notice = "Locate the original audio to open a repaired copy".into();
    true
}

fn locate(s: &mut Studio, tx: &mut Tx) {
    if s.page != Page::Relink || s.prompt.is_some() || s.relink.published.is_some() {
        return;
    }
    let Some(draft) = &s.relink.draft else { return };
    let index = s.relink.selected;
    let session = s.session_id;
    let dialog = ProjectId::new();
    s.relink.dialog = Some(dialog);
    let options = FileDialogOptions {
        title: "Locate original audio".into(),
        directory: draft.source().parent().map(PathBuf::from),
        ..Default::default()
    };
    tx.open_file(options, move |s: &mut Studio, answer, _| {
        if s.relink.dialog != Some(dialog) || s.session_id != session {
            return;
        }
        s.relink.dialog = None;
        if s.page != Page::Relink || s.prompt.is_some() || s.relink.published.is_some() {
            return;
        }
        if s.relink.selected != index {
            s.relink.message =
                "Selection changed. Use Locate audio again for the selected row.".into();
            return;
        }
        let Some(draft) = &mut s.relink.draft else {
            return;
        };
        s.relink.message = match answer {
            Ok(Some(path)) => match draft.locate(index, &path) {
                Ok(()) => {
                    if let Some(next) = draft.issues().iter().position(|i| i.replacement.is_none())
                    {
                        s.relink.selected = next;
                    }
                    format!("Row {} matched the original bytes.", index + 1)
                }
                Err(e) => format!("Row {}: {e:#}", index + 1),
            },
            Ok(None) => return,
            Err(e) => format!("Locate: {e}"),
        };
    });
}

fn publish(s: &mut Studio, tx: &mut Tx) {
    if s.page != Page::Relink || s.project_path.active() {
        return;
    }
    if s.output.busy() || s.prompt.is_some() {
        s.notice = "Finish the current operation first".into();
        return;
    }
    let Some(draft) = &s.relink.draft else { return };
    s.relink.dialog = None;
    // A cancelled dirty-session prompt must not cause another publication.
    if s.relink.published.is_none() {
        match draft.publish_reviewed(s.song.ctl.render_rate()) {
            Ok((path, generation)) => {
                s.relink.message.clear();
                s.notice =
                    "Repaired copy saved · Current session stays open until Open succeeds".into();
                s.relink.published = Some((path, generation));
            }
            Err(e) => {
                s.relink.message = format!("Repair failed: {e:#}");
                return;
            }
        }
    }
    if let Some((path, generation)) = &s.relink.published {
        s.request(Transition::Reviewed(path.clone(), *generation), tx);
    }
}

#[cfg(not(feature = "workspace-experimental"))]
fn tail(text: &str, max: usize) -> String {
    let n = text.chars().count();
    if n <= max {
        text.to_owned()
    } else {
        format!("…{}", text.chars().skip(n - max + 1).collect::<String>())
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    #[cfg(feature = "workspace-experimental")]
    if w < 540. * p.scale || h < 216. * p.scale {
        let width = w.max(540. * p.scale);
        let height = h.max(216. * p.scale);
        return rune::col()
            .size(w, h)
            .scroll_xy()
            .child(panel(s, p, width, height).min_w(width).min_h(height));
    }
    panel(s, p, w, h)
}

fn panel(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let mut tree = el()
        .key("relink")
        .size(w, h)
        .fill(p.panel)
        .child(
            p.label("MEDIA RECOVERY", 12., 700., p.accent)
                .absolute(24. * u, 20. * u),
        )
        .child(
            p.control("relink-cancel", "Back to session", 136., false, |s| {
                s.relink = State::default();
                s.switch(Page::Arrange);
                s.notice.clear();
            })
            .absolute(w - 160. * u, 17. * u),
        );
    let Some(draft) = &s.relink.draft else {
        return tree
            .child(
                p.label(
                    "Open a project to check its audio references.",
                    16.,
                    600.,
                    p.dim,
                )
                .absolute(24. * u, 75. * u),
            )
            .child(
                p.control("relink-open", "Open project…", 140., true, |_| {})
                    .on_press(|s: &mut Studio, tx: &mut Tx| session::open(s, tx))
                    .absolute(24. * u, 124. * u),
            );
    };
    let issues = draft.issues();
    let selected = s.relink.selected;
    let matched = issues.iter().filter(|i| i.replacement.is_some()).count();
    let done = matched == issues.len();
    let published = s.relink.published.is_some();
    let compact = cfg!(feature = "workspace-experimental");
    let (list_width, list_top) = if compact {
        ((w / u * 0.32).clamp(164., 315.), 102.)
    } else {
        (315., 129.)
    };
    let rows = ((h / u - list_top - 46.) / 35.).max(1.) as usize;
    let first = selected / rows * rows;
    let x = (list_width + 60.) * u;
    #[cfg(feature = "workspace-experimental")]
    {
        tree = portability::details(tree, &s.relink, draft, p, (w, h), x, matched);
    }
    #[cfg(not(feature = "workspace-experimental"))]
    {
        tree = legacy_details(tree, &s.relink, draft, p, h, x, matched);
    }
    for (index, issue) in issues.iter().enumerate().skip(first).take(rows) {
        let path = issue
            .media
            .path_relative()
            .unwrap_or(issue.media.path_absolute());
        let status = if issue.replacement.is_some() {
            "OK"
        } else {
            "—"
        };
        #[cfg(feature = "workspace-experimental")]
        let label = format!(
            "{} · {status}  {}",
            index + 1,
            portability::short_path(path, (list_width / 8.) as usize - 9)
        );
        #[cfg(not(feature = "workspace-experimental"))]
        let label = format!("{status}   {}", tail(path, 30));
        tree = tree.child(
            p.control(
                &format!("relink-item-{index}"),
                &label,
                list_width,
                index == selected,
                move |s| s.relink.selected = index,
            )
            .help(path.to_owned())
            .absolute(24. * u, (list_top + 35. * (index - first) as f32) * u),
        );
    }
    if issues.len() > rows {
        let last = issues.len() - 1;
        let nav = ((list_width - 8.) / 2.).min(100.);
        tree = tree
            .child(
                p.control("relink-prev", "Previous", nav, false, move |s| {
                    s.relink.selected = selected.saturating_sub(rows)
                })
                .absolute(24. * u, h - 42. * u),
            )
            .child(
                p.control("relink-next", "Next", nav, false, move |s| {
                    s.relink.selected = (selected + rows).min(last)
                })
                .absolute((32. + nav) * u, h - 42. * u),
            );
    }
    let locate_width = if compact { 120. } else { 154. };
    if !published {
        tree = tree.child(
            p.control(
                "relink-locate",
                "Locate audio…",
                locate_width,
                !done,
                |_| {},
            )
            .on_press(locate)
            .absolute(x, if compact { h - 42. * u } else { 252. * u }),
        );
    }
    if done {
        let left = if compact && !published {
            x + (locate_width + 8.) * u
        } else {
            x
        };
        let bottom = if compact { 42. } else { 55. };
        tree = tree.child(
            p.control(
                "relink-publish",
                if published {
                    "Open repaired copy"
                } else {
                    "Save copy and open"
                },
                if compact { 152. } else { 180. },
                true,
                |_| {},
            )
            .on_press(publish)
            .absolute(left, h - bottom * u),
        );
    }
    tree
}

#[cfg(not(feature = "workspace-experimental"))]
fn legacy_details(
    tree: El,
    state: &State,
    draft: &Repair,
    p: &Palette,
    h: f32,
    x: f32,
    matched: usize,
) -> El {
    let u = p.scale;
    let issues = draft.issues();
    let selected = state.selected;
    let item = &issues[selected];
    tree.child(
        p.label(
            tail(&draft.source().to_string_lossy(), 76),
            16.,
            650.,
            p.dim,
        )
        .absolute(24. * u, 51. * u),
    )
    .child(
        p.label(
            format!("{matched} / {} VERIFIED", issues.len()),
            12.,
            700.,
            p.accent,
        )
        .absolute(24. * u, 102. * u),
    )
    .child(
        p.label(item.reason, 14., 700., p.accent)
            .absolute(x, 100. * u),
    )
    .child(
        p.label(tail(item.media.path_absolute(), 62), 16., 600., p.dim)
            .absolute(x, 126. * u),
    )
    .child(
        p.label(
            format!(
                "{} Hz    /    {} channels    /    {} frames",
                item.media.native_rate(),
                item.media.channels(),
                item.media.length_frames()
            ),
            13.,
            500.,
            p.dim,
        )
        .absolute(x, 156. * u),
    )
    .child(
        p.label(
            format!("BLAKE3    {}", item.media.content_hash().as_str()),
            12.,
            500.,
            p.dim,
        )
        .absolute(x, 181. * u),
    )
    .child(
        p.label(
            item.replacement.as_ref().map_or_else(
                || "Choose a byte-for-byte copy. Renamed files are fine.".into(),
                |path| tail(&path.to_string_lossy(), 76),
            ),
            13.,
            600.,
            p.accent,
        )
        .absolute(x, 219. * u),
    )
    .child(
        p.label(tail(&state.message, 78), 13., 600., p.accent)
            .absolute(x, 300. * u),
    )
    .child(
        p.label(
            if let Some((path, _)) = &state.published {
                format!("Saved separately · {}", tail(&path.to_string_lossy(), 60))
            } else {
                "The repaired project is saved beside the original as a new .rizz file.".into()
            },
            13.,
            500.,
            p.dim,
        )
        .absolute(x, h - 88. * u),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Score};
    use std::fs;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(feature = "workspace-experimental")]
    fn text(rt: &rune::Runtime<Studio>, key: &str) -> String {
        rt.elements()
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .and_then(|e| e.text.clone())
            .unwrap_or_else(|| panic!("missing {key}"))
    }

    #[cfg(feature = "workspace-experimental")]
    #[test]
    fn compact_repair_distinguishes_same_names_and_rechecks_matches() -> anyhow::Result<()> {
        let dir = Folder(std::env::temp_dir().join(format!("studio-names-{}", ProjectId::new())));
        fs::create_dir(&dir.0)?;
        let current = Controller::create(&dir.0.join("active.rizz"))?;
        let mut s = Studio::new(Score::load(&current, true)?);
        s.paths.local = dir.0.join("config");
        s.ui_zoom = 1.;
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow");
        let mut project: serde_json::Value =
            serde_json::from_slice(&fs::read(examples.join("Afterglow.rizz.json"))?)?;
        let mut choices = Vec::new();
        for (index, item) in project["project"]["media"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            let folder = dir.0.join(format!("choice-{index}"));
            fs::create_dir(&folder)?;
            let path = folder.join("take.wav");
            fs::copy(examples.join(item["rel_path"].as_str().unwrap()), &path)?;
            choices.push(path);
            item["abs_path"] = dir
                .0
                .join(format!(
                    r"Archive\{index}\{}\take.wav",
                    "long-folder".repeat(6)
                ))
                .to_string_lossy()
                .into_owned()
                .into();
            item["rel_path"] = format!("set-{index}/take.wav").into();
        }
        let source = dir.0.join("missing.rizz.json");
        let bytes = serde_json::to_vec(&project)?;
        fs::write(&source, &bytes)?;
        fs::create_dir(dir.0.join("set-0"))?;
        fs::write(dir.0.join("set-0/take.wav"), b"wrong bytes")?;
        assert!(offer(&mut s, &source));
        let mut rt = rune::Runtime::new(s, crate::view, (640., 400.), rune::Env::new(true, 1.));
        rt.frame(0.016);
        assert!(text(&rt, "relink-ambiguous").contains("4 rows"));
        assert!(text(&rt, "relink-reason").contains("Changed or unreadable"));
        let original = text(&rt, "relink-original");
        assert!(original.starts_with("Original: ") && original.ends_with("…/take.wav"));
        assert_eq!(text(&rt, "relink-relative"), "Project link: set-0/take.wav");
        let first = text(&rt, "relink-hash");

        rt.click("relink-locate");
        rt.update(|s, _| s.relink.selected = 1);
        rt.resolve_file_dialog(Some(choices[0].clone())).unwrap();
        rt.frame(0.016);
        assert!(text(&rt, "relink-message").contains("Selection changed"));
        assert!(text(&rt, "relink-reason").contains("Missing"));
        assert_ne!(text(&rt, "relink-hash"), first);
        assert!(
            rt.state
                .relink
                .draft
                .as_ref()
                .unwrap()
                .issues()
                .iter()
                .all(|i| i.replacement.is_none())
        );

        rt.click("relink-locate");
        rt.resolve_file_dialog(Some(choices[0].clone())).unwrap();
        rt.frame(0.016);
        assert!(text(&rt, "relink-message").contains("Hash mismatch"));
        assert!(rt.find("relink-publish").is_none());
        for _ in &choices {
            let selected = rt.state.relink.selected;
            rt.click("relink-locate");
            rt.resolve_file_dialog(Some(choices[selected].clone()))
                .unwrap();
            rt.frame(0.016);
        }
        let [x, _, width, _] = rt.presented("relink-locate").unwrap().0;
        let [left, y, w, h] = rt.presented("relink-publish").unwrap().0;
        assert!(x + width <= left && left + w <= 640. && y + h <= 400.);
        fs::write(&choices[0], b"stale after selection")?;
        rt.click("relink-publish");
        rt.frame(0.016);
        assert!(text(&rt, "relink-message").contains("Repair failed"));
        assert!(text(&rt, "relink-recheck").contains("locate the original bytes"));
        assert!(rt.state.relink.published.is_none() && rt.find("relink-locate").is_some());
        assert_eq!(rt.state.song.ctl.source(), current);
        assert_eq!(fs::read(source)?, bytes);
        Ok(())
    }

    #[test]
    fn multiple_missing_files_and_dirty_session_still_prompt() -> anyhow::Result<()> {
        use std::{env, process::Command};

        // Successful retry reconstructs Studio and immediately flushes recents.
        // Redirect the whole child, including the second Studio::new.
        const CHILD: &str = "RIZZ_TEST_RELINK_ROOT";
        if env::var_os(CHILD).is_none() {
            let dir = Folder(env::temp_dir().join(format!("studio-relink-{}", ProjectId::new())));
            fs::create_dir(&dir.0)?;
            let root = rizz_persist::paths::canonical_path(&dir.0)?;
            let status = Command::new(env::current_exe()?)
                .args([
                    "--exact",
                    "relink::tests::multiple_missing_files_and_dirty_session_still_prompt",
                ])
                .current_dir(&root)
                .env(CHILD, &root)
                .envs(
                    [
                        "HOME",
                        "USERPROFILE",
                        "LOCALAPPDATA",
                        "APPDATA",
                        "XDG_DATA_HOME",
                        "XDG_CONFIG_HOME",
                    ]
                    .map(|key| (key, &root)),
                )
                .status()?;
            anyhow::ensure!(status.success() && root.join("passed").is_file());
            return Ok(());
        }
        let root = env::current_dir()?;
        anyhow::ensure!(env::var_os(CHILD).as_deref() == Some(root.as_os_str()));
        anyhow::ensure!(crate::link::AppPaths::local().local == root.join("RizzDAW-Rune"));
        let current = Controller::create(&root.join("active.rizz"))?;
        let baseline = fs::read(&current)?;
        let mut s = Studio::new(Score::load(&current, true)?);
        let track = s.song.doc().tracks()[0].id();
        s.song.ctl.set_pan(track, 0.5)?;
        let edit = s.song.doc().clone();
        let session = s.session_id;
        assert!(!offer(&mut s, &current));
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/afterglow");
        let missing = root.join("missing.rizz.json");
        fs::copy(examples.join("Afterglow.rizz.json"), &missing)?;
        let original = fs::read(&missing)?;
        let mut rt = rune::Runtime::new(s, crate::view, (1280., 720.), rune::Env::new(true, 1.));
        rt.frame(0.);
        let request = Transition::Reviewed(missing.clone(), blake3::hash(&original));
        rt.update(|s, tx| s.request(request, tx));
        rt.frame(0.016);
        rt.click("discard");
        rt.frame(0.016);
        assert!(rt.state.page == Page::Relink && rt.state.prompt.is_none());
        assert_eq!(rt.state.relink.draft.as_ref().unwrap().issues().len(), 4);
        for _ in 0..4 {
            let state = &rt.state.relink;
            let issue = &state.draft.as_ref().unwrap().issues()[state.selected];
            let path = examples.join(issue.media.path_relative().unwrap());
            rt.click("relink-locate");
            rt.resolve_file_dialog(Some(path)).unwrap();
            rt.frame(0.016);
        }
        rt.click("relink-publish");
        rt.frame(0.016);
        let (copy, digest) = rt.state.relink.published.clone().unwrap();
        let bytes = fs::read(&copy)?;
        assert_ne!(copy, missing);
        assert_eq!(digest, blake3::hash(&bytes));
        let pending = Transition::Reviewed(copy.clone(), digest);
        assert!(rt.state.prompt.as_ref() == Some(&pending));
        rt.click("cancel-discard");
        rt.frame(0.016);
        assert!(rt.state.prompt.is_none() && rt.find("relink-locate").is_none());
        #[cfg(feature = "workspace-experimental")]
        {
            assert!(text(&rt, "relink-saved").contains("Copy saved, not opened"));
            assert!(rt.elements().iter().any(|e| !e.exiting
                && e.key.as_deref() == Some("relink-copy")
                && e.label.as_deref()
                    == Some(format!("Saved project: {}", copy.display()).as_str())));
            assert_eq!(rt.state.song.ctl.source(), current);
            assert_eq!(rt.state.session_id, session);
            assert!(rt.state.song.ctl.undo_stack().is_dirty());
        }

        // A repairable substitute must neither open nor replace the old draft.
        // Retry must use the publication digest, not re-read it from this path.
        fs::write(&copy, &original)?;
        assert!(Repair::inspect(&copy)?.is_some());
        rt.click("relink-publish");
        rt.frame(0.016);
        assert!(rt.state.prompt.as_ref() == Some(&pending));
        rt.click("discard");
        rt.frame(0.016);
        assert!(rt.state.notice.contains("changed since review"));
        assert!(rt.state.page == Page::Relink && rt.state.prompt.is_none());
        assert_eq!(rt.state.relink.draft.as_ref().unwrap().source(), missing);
        assert!(rt.elements().iter().any(|el| {
            el.text
                .as_deref()
                .is_some_and(|text| text.starts_with("Cannot open repaired copy"))
        }));
        assert_eq!(rt.state.session_id, session);
        assert_eq!(rt.state.song.ctl.source(), current);
        assert_eq!(rt.state.song.doc(), &edit);
        assert!(rt.state.song.ctl.undo_stack().is_dirty());
        assert_eq!(fs::read(&copy)?, original);

        fs::write(&copy, &bytes)?;
        rt.click("relink-publish");
        rt.frame(0.016);
        assert!(rt.state.prompt.as_ref() == Some(&pending));
        rt.click("discard");
        rt.frame(0.016);
        assert_eq!(rt.state.song.ctl.source(), copy);
        assert_ne!(rt.state.session_id, session);
        assert_eq!(fs::read(&copy)?, bytes);
        assert_eq!(fs::read(current)?, baseline);
        assert_eq!(fs::read(missing)?, original);
        for entry in fs::read_dir(&root)? {
            let file = entry?;
            let name = file.file_name();
            if name.to_string_lossy().starts_with("Rune Relinked ") {
                assert_eq!(file.path(), copy, "retry published a second copy");
            }
        }
        fs::write(root.join("passed"), [])?;
        Ok(())
    }
}
