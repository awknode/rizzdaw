use super::Studio;
use rune::{FileDialogOptions, Tx};
use std::path::Path;

#[cfg(test)]
#[path = "collect/tests.rs"]
mod tests;

pub fn start(s: &mut Studio, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Collect project and media in a new subfolder".into(),
        directory: s.song.ctl.source().parent().map(Into::into),
        ..Default::default()
    };
    s.choose_collect_folder(tx, Some(options));
}

/// Available even when the native picker never replies or reports Cancel.
pub fn start_path(s: &mut Studio, tx: &mut Tx) {
    s.choose_collect_folder(tx, None);
}

/// Both routes copy the live snapshot without saving or switching projects.
pub(crate) fn collect_into(s: &mut Studio, parent: &Path) -> bool {
    match s.song.ctl.collect_copy(parent) {
        Ok(path) => {
            s.notice = format!(
                "Collected copy · Current session stays open. Move the whole folder with {}",
                path.display()
            );
            true
        }
        Err(e) => {
            s.notice = format!("Collect failed: {e:#}");
            false
        }
    }
}
