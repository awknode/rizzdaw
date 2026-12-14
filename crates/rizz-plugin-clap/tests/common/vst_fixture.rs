use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};
// Consumed by multiple crates' integration tests; not every crate uses every class.
#[allow(dead_code)]
pub const FX: &str = "vst3:52495a5a465854524741494e00000001";
#[allow(dead_code)]
pub const SYNTH: &str = "vst3:52495a5a4658545253594e5400000002";
#[allow(dead_code)]
pub const SIDECHAIN: &str = "vst3:52495a5a465854525343445500000003";
#[allow(dead_code)]
pub const MULTIOUT: &str = "vst3:52495a5a465854524d554c5400000004";
#[allow(dead_code)]
pub const MONO: &str = "vst3:52495a5a465854524d4f4e4f00000005";
#[allow(dead_code)]
pub const WIDE: &str = "vst3:52495a5a465854525749444500000006";
#[allow(dead_code)]
pub const AUXES: &str = "vst3:52495a5a465854524155584500000007";

pub fn fixture() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let target = root
            .join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()))
            .join("vst3-fixture-build");
        assert!(
            Command::new(env!("CARGO"))
                .current_dir(root.join("test-support/rizz-vst3-fixture"))
                .args(["build", "--locked", "--target-dir"])
                .arg(&target)
                .status()
                .unwrap()
                .success()
        );
        let bundle = target
            .join(format!("pid-{}", std::process::id()))
            .join("Fixture.vst3");
        let arch = std::env::consts::ARCH;
        let (lib, native) = if cfg!(windows) {
            let arch = if arch == "aarch64" { "arm64" } else { arch };
            ("rizz_vst3_fixture.dll", format!("{arch}-win/Fixture.vst3"))
        } else {
            (
                "librizz_vst3_fixture.so",
                format!("{arch}-linux/Fixture.so"),
            )
        };
        let binary = bundle.join("Contents").join(native);
        std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
        std::fs::copy(target.join("debug").join(lib), &binary).unwrap();
        assert_eq!(
            rizz_plugin::find_hosted_plugin_files(&[bundle]),
            std::slice::from_ref(&binary)
        );
        binary
    })
}
