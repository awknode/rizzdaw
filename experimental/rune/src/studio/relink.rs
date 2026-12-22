//! Recovery workspace for a project that could not become the active song.
use super::{Page, Palette, Studio, Transition, session};
use rizz_core::ProjectId;
use rizzdaw_rune::controller::relink::Repair;
use rune::{El, FileDialogOptions, Tx, el};
use std::path::{Path, PathBuf};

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
            s.relink.message = "Cannot open repaired copy. Check the file before retrying.".into();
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
    let Some(draft) = &s.relink.draft else { return };
    let index = s.relink.selected;
    let dialog = ProjectId::new();
    s.relink.dialog = Some(dialog);
    let options = FileDialogOptions {
        title: "Locate original audio".into(),
        directory: draft.source().parent().map(PathBuf::from),
        ..Default::default()
    };
    tx.open_file(options, move |s: &mut Studio, answer, _| {
        if s.relink.dialog != Some(dialog) || s.page != Page::Relink || s.prompt.is_some() {
            return;
        }
        s.relink.dialog = None;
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
                    "Exact match verified.".into()
                }
                Err(e) => format!("{e:#}"),
            },
            Ok(None) => return,
            Err(e) => format!("Locate: {e}"),
        };
    });
}

fn publish(s: &mut Studio, tx: &mut Tx) {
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
                s.relink.message = format!("Saved {}", path.display());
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

fn tail(text: &str, max: usize) -> String {
    let n = text.chars().count();
    if n <= max {
        text.to_owned()
    } else {
        format!("…{}", text.chars().skip(n - max + 1).collect::<String>())
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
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
    let item = &issues[selected];
    let matched = issues.iter().filter(|i| i.replacement.is_some()).count();
    let done = matched == issues.len();
    let rows = ((h / u - 175.) / 35.).max(1.) as usize;
    let first = selected / rows * rows;
    let x = 375. * u;
    tree = tree
        .child(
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
            p.label(tail(&s.relink.message, 78), 13., 600., p.accent)
                .absolute(x, 300. * u),
        )
        .child(
            p.label(
                "The repaired project is saved beside the original as a new .rizz file.",
                13.,
                500.,
                p.dim,
            )
            .absolute(x, h - 88. * u),
        );
    for (index, issue) in issues.iter().enumerate().skip(first).take(rows) {
        let path = issue
            .media
            .path_relative()
            .unwrap_or(issue.media.path_absolute());
        let label = format!(
            "{}   {}",
            if issue.replacement.is_some() {
                "OK"
            } else {
                "—"
            },
            tail(path, 30)
        );
        tree = tree.child(
            p.control(
                &format!("relink-item-{index}"),
                &label,
                315.,
                index == selected,
                move |s| s.relink.selected = index,
            )
            .absolute(24. * u, (129. + 35. * (index - first) as f32) * u),
        );
    }
    if issues.len() > rows {
        let last = issues.len() - 1;
        tree = tree
            .child(
                p.control("relink-prev", "Previous", 100., false, move |s| {
                    s.relink.selected = selected.saturating_sub(rows)
                })
                .absolute(24. * u, h - 42. * u),
            )
            .child(
                p.control("relink-next", "Next", 100., false, move |s| {
                    s.relink.selected = (selected + rows).min(last)
                })
                .absolute(132. * u, h - 42. * u),
            );
    }
    let published = s.relink.published.is_some();
    if !published {
        tree = tree.child(
            p.control("relink-locate", "Locate audio…", 154., !done, |_| {})
                .on_press(locate)
                .absolute(x, 252. * u),
        );
    }
    if done {
        tree = tree.child(
            p.control(
                "relink-publish",
                if published {
                    "Open repaired copy"
                } else {
                    "Save copy and open"
                },
                180.,
                true,
                |_| {},
            )
            .on_press(publish)
            .absolute(x, h - 55. * u),
        );
    }
    tree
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
