use super::Studio;
use rune::{FileDialogOptions, Tx};

pub fn start(s: &mut Studio, tx: &mut Tx) {
    super::link::before_chooser(s);
    let session_id = s.session_id;
    let options = FileDialogOptions {
        title: "Collect project and media in a new subfolder".into(),
        directory: s.song.ctl.source().parent().map(Into::into),
        ..Default::default()
    };
    tx.open_folder(options, move |s: &mut Studio, answer, _| {
        if session_id != s.session_id || s.prompt.is_some() {
            return;
        }
        s.notice = match answer {
            Ok(Some(parent)) => match s.song.ctl.collect_copy(&parent) {
                Ok(path) => format!("Collected copy · {}", path.display()),
                Err(e) => format!("Collect failed: {e:#}"),
            },
            Ok(None) => return,
            Err(e) => format!("Collect: {e}"),
        };
    });
}
