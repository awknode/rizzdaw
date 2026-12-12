//! Test helper standing in for `rizzdaw-cli scan-plugins --one <path> --out <json>`
//! until the CLI exists (Wave 2). It is the child process of crash-isolated
//! scanning (R-PLUG-01): it probes one CLAP file with
//! [`rizz_plugin_clap::scan_one`] and writes a JSON report.
//!
//! Usage: `rizz-scan-helper scan-plugins --one <plugin.clap> --out <report.json>`

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(rizz_plugin::scan::SCAN_SUBCOMMAND)) {
        eprintln!("usage: rizz-scan-helper scan-plugins --one <plugin.clap> --out <report.json>");
        return exit(rizz_plugin::scan::EXIT_USAGE);
    }
    let Some((plugin, out)) = rizz_plugin::scan::parse_child_args(args) else {
        eprintln!("usage: rizz-scan-helper scan-plugins --one <plugin.clap> --out <report.json>");
        return exit(rizz_plugin::scan::EXIT_USAGE);
    };
    exit(rizz_plugin::scan::run_child(
        &plugin,
        &out,
        rizz_plugin_clap::scan_one,
    ))
}

fn exit(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
