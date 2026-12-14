//! Native VST3 modules. See Steinberg's VST 3 Developer Portal, “Plug-in
//! Locations” and “Plug-in Format Structure”. A bundle is a leaf: never
//! enumerate its resources, dependencies or binaries for other platforms.

use std::path::{Path, PathBuf};

use crate::paths::{has_extension, same_path};

pub(crate) fn defaults() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(any(windows, target_os = "linux"))]
    let absolute = |var| {
        std::env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    #[cfg(windows)]
    {
        if let Some(local) = absolute("LOCALAPPDATA") {
            roots.push(local.join("Programs/Common/VST3"));
        }
        if let Some(common) = absolute("COMMONPROGRAMFILES") {
            roots.push(common.join("VST3"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = absolute("HOME") {
            roots.push(home.join(".vst3"));
        }
        roots.extend(
            [
                "/usr/lib64/vst3",
                "/usr/lib/vst3",
                "/usr/local/lib64/vst3",
                "/usr/local/lib/vst3",
            ]
            .map(PathBuf::from),
        );
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.is_absolute()
    {
        roots.push(dir.join(if cfg!(windows) { "VST3" } else { "vst3" }));
    }
    roots
}

/// Construct exactly the expected module name, including any dots in the stem.
pub(crate) fn module(bundle: &Path) -> Option<PathBuf> {
    if !has_extension(bundle, "vst3") {
        return None;
    }
    let arch = match std::env::consts::ARCH {
        "aarch64" if cfg!(windows) => "arm64",
        "x86" if cfg!(target_os = "linux") => "i386",
        "arm" if cfg!(target_os = "linux") => "armv7l",
        other => other,
    };
    let contents = bundle.join("Contents");
    if cfg!(windows) {
        Some(
            contents
                .join(format!("{arch}-win"))
                .join(bundle.file_name()?),
        )
    } else if cfg!(target_os = "linux") {
        let mut name = bundle.file_stem()?.to_owned();
        name.push(".so");
        Some(contents.join(format!("{arch}-linux")).join(name))
    } else {
        None
    }
}

/// Path-only check for cache records, including those currently offline.
pub(crate) fn binary_path(path: &Path) -> bool {
    let standalone = has_extension(path, "vst3");
    if !standalone && !has_extension(path, "so") {
        return false;
    }
    match path.ancestors().skip(1).find(|p| has_extension(p, "vst3")) {
        Some(bundle) => module(bundle).is_some_and(|p| same_path(&p, path)),
        None => standalone,
    }
}

/// True for a single-file `.vst3` or the native module in a `.vst3` bundle.
/// Dispatch only on the file returned by discovery, never the bundle directory.
/// This checks the layout and file type; the isolated probe validates the ABI.
#[must_use]
pub fn is_vst3_binary(path: &Path) -> bool {
    binary_path(path) && path.is_file()
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use crate::paths::tests::temp_dir;
    use crate::{SearchPaths, find_hosted_plugin_files, find_plugin_files};
    use std::fs;

    #[test]
    fn native_defaults_precede_explicit_folders() {
        let exe = std::env::current_exe().unwrap();
        let dir = exe.parent().unwrap();
        if std::env::var_os("RIZZ_VST3_PATH_TEST").is_none() {
            let status = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "vst3::tests::native_defaults_precede_explicit_folders",
                ])
                .env("RIZZ_VST3_PATH_TEST", "1")
                .env("HOME", dir.join("home"))
                .env("LOCALAPPDATA", dir.join("local"))
                .env("COMMONPROGRAMFILES", dir.join("common"))
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let paths = SearchPaths::new()
            .with_vst3_defaults()
            .user_folders([dir.join("custom"), dir.join("custom")])
            .build();
        #[cfg(target_os = "linux")]
        assert_eq!(
            paths,
            [
                dir.join("home/.vst3"),
                "/usr/lib64/vst3".into(),
                "/usr/lib/vst3".into(),
                "/usr/local/lib64/vst3".into(),
                "/usr/local/lib/vst3".into(),
                dir.join("vst3"),
                dir.join("custom")
            ]
        );
        #[cfg(windows)]
        {
            // Windows does not allow child-process overrides of system
            // variables like COMMONPROGRAMFILES, so the second entry is
            // the real system folder, not the test redirect.
            let common = std::env::var_os("COMMONPROGRAMFILES")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| dir.join("common"));
            assert_eq!(
                paths,
                [
                    dir.join("local/Programs/Common/VST3"),
                    common.join("VST3"),
                    dir.join("VST3"),
                    dir.join("custom")
                ]
            );
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn merged_bundle_is_a_leaf_even_as_an_explicit_root() {
        let root = temp_dir("merged");
        let bundle = root.join("Vendor/My.Unit.vst3");
        let linux = bundle.join("Contents/x86_64-linux/My.Unit.so");
        let windows = bundle.join("Contents/x86_64-win/My.Unit.vst3");
        let native = if cfg!(windows) { &windows } else { &linux };
        let clap = root.join("Effect.clap");
        let standalone = root.join("Single.VST3");
        let arbitrary = root.join("ordinary.so");
        for p in [
            &linux,
            &windows,
            &clap,
            &standalone,
            &arbitrary,
            &bundle.join("Contents/x86_64-linux/dependency.so"),
            &bundle.join("Contents/Resources/Hidden.clap"),
            &bundle.join("Contents/Resources/Decoy.vst3"),
            &root.join("Broken.vst3/Contents/x86_64-linux/Wrong.so"),
        ] {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"module").unwrap();
        }
        #[cfg(target_os = "linux")]
        std::os::unix::fs::symlink(&root, root.join("cycle")).unwrap();
        assert!(is_vst3_binary(native));
        assert!(is_vst3_binary(&standalone));
        assert!(!is_vst3_binary(&bundle));
        assert!(!is_vst3_binary(&arbitrary));
        assert!(!is_vst3_binary(
            &bundle.join("Contents/x86_64-linux/dependency.so")
        ));
        assert_eq!(
            find_hosted_plugin_files(std::slice::from_ref(&bundle)),
            std::slice::from_ref(native)
        );
        let roots = [bundle, root.clone(), native.clone(), arbitrary];
        assert_eq!(
            find_plugin_files(&roots, "clap"),
            std::slice::from_ref(&clap)
        );
        assert_eq!(
            find_plugin_files(&roots, "vst3"),
            [native.clone(), standalone.clone()]
        );
        assert_eq!(
            find_hosted_plugin_files(&roots),
            [native.clone(), clap, standalone]
        );
        fs::remove_dir_all(root).unwrap();
    }
}
