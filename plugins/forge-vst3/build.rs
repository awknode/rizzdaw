use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=native/editor.m");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rerun-if-env-changed=FORGE_DARWIN_RUST_CHECK");
    if !env::var("HOST").unwrap().ends_with("-apple-darwin")
        && env::var("FORGE_DARWIN_RUST_CHECK").as_deref() == Ok("1")
    {
        // For Linux `cargo check` only. No stubs or target code are supplied:
        // linking still requires the real archive and macOS frameworks.
        println!("cargo:warning=Darwin Rust type-check only; no AppKit compilation");
        println!("cargo:rustc-link-lib=static=forge_editor");
        return;
    }
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    println!("cargo:rerun-if-env-changed=SDKROOT");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => panic!("Unsupported Mac architecture: {other}"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let object = out.join("editor.o");
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-arch",
            arch,
            "-fobjc-arc",
            "-fblocks",
            "-fvisibility=hidden",
            "-O2",
            "-Wall",
            "-c",
            "native/editor.m",
            "-o",
        ])
        .arg(&object)
        .status()
        .expect("Mac builds require Xcode command line tools");
    assert!(status.success(), "compiling Forge AppKit bridge");
    let status = Command::new("xcrun")
        .args(["--sdk", "macosx", "libtool", "-static", "-o"])
        .arg(out.join("libforge_editor.a"))
        .arg(object)
        .status()
        .expect("running Apple libtool");
    assert!(status.success(), "archiving Forge AppKit bridge");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=forge_editor");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=CoreGraphics");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=objc");
}
