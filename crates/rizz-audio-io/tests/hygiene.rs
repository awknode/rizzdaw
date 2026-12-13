//! Run the same offline integrity checks under both native workspace gates.
use std::path::Path;
use std::process::Command;

#[test]
fn reviewed_vendor_and_git_objects() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for script in ["tools/check-cpal.py", "tools/check-assets.py"] {
        let mut python = if cfg!(windows) {
            let mut py = Command::new("py");
            py.arg("-3");
            py
        } else {
            Command::new("python3")
        };
        let status = python
            .current_dir(&root)
            .arg(script)
            .status()
            .unwrap_or_else(|e| panic!("{script}: Python 3 required: {e}"));
        assert!(status.success(), "{script}: {status}");
    }
}
