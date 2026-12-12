//! RizzDAW headless command-line tools (T-24).
//!
//! Commands: `render`, `validate`, `info`, and `scan-plugins`. The command
//! line parser is intentionally hand-rolled so this small surface does not
//! need a new argument-parsing dependency.

mod args;
mod project;
mod scan;
mod wav;

use std::process::ExitCode;

use args::CommandLine;

/// Successful command.
pub(crate) const EXIT_OK: u8 = 0;
/// Invalid or damaged project; also the scan-child probe error code required
/// by the T-16 protocol.
pub(crate) const EXIT_INVALID_PROJECT: u8 = 2;
/// Referenced media is missing.
pub(crate) const EXIT_MISSING_MEDIA: u8 = 3;
/// Operational failure (I/O, media decode, render setup, scan-cache save).
pub(crate) const EXIT_IO_ERROR: u8 = 4;
/// Command-line usage error. This matches the scan child protocol's code.
pub(crate) const EXIT_USAGE: u8 = 64;

const HELP: &str = r##"RizzDAW headless tools

USAGE:
    rizzdaw-cli render <project.rizz> <out.wav> [--block N] [--rate R] [--range BARS] [--pcm24]
    rizzdaw-cli validate <project.rizz>
    rizzdaw-cli info <project.rizz>
    rizzdaw-cli scan-plugins [--one <plugin.clap> --out <report.json>]
    rizzdaw-cli --help
    rizzdaw-cli --version

RENDER:
    Opens the project with rizz-persist, blocking-imports all referenced
    media, compiles the real built-in DSP engine plan, and renders through
    OfflineRenderer/process_block.

    --block N   Processing block size in frames (default: 512)
    --rate R    Engine sample rate in Hz (default: project sample-rate hint,
                or 48000 if the project has no usable hint)
    --range BARS
                Render length in 4/4 bars (default: end of the last clip)
    --pcm24     Write 24-bit PCM with deterministic TPDF dither instead of
                32-bit float WAV

    CLAP devices currently pass audio through; the CLI prints:
    "plugins not rendered in CLI yet".

VALIDATE:
    Prints validation/load issues to stderr. Prints "valid" to stdout when no
    validation errors are present.

INFO:
    Prints a JSON summary containing title, tempo, tracks, clips, devices,
    and media to stdout.

SCAN-PLUGINS:
    Without arguments, scans the standard CLAP search paths using the scan
    cache and prints a summary. The --one/--out form is the crash-isolated
    child probe protocol and normally is launched by the parent scanner.

EXIT CODES:
    0   success
    2   invalid/damaged project for project commands; probe error for
        scan-plugins --one (the JSON report contains the reason)
    3   one or more referenced media files are missing (render)
    4   operational error (I/O, media decode, render setup, WAV or cache write)
    64  command-line usage error
"##;

fn print_usage_error(message: &str) {
    eprintln!("error: {message}");
    eprintln!("try 'rizzdaw-cli --help'");
}

fn run() -> u8 {
    let argv: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    match args::parse(&argv) {
        Ok(CommandLine::Help) => {
            print!("{HELP}");
            EXIT_OK
        }
        Ok(CommandLine::Version) => {
            println!("rizzdaw-cli {}", env!("CARGO_PKG_VERSION"));
            EXIT_OK
        }
        Ok(CommandLine::Render(render)) => project::render_command(&render),
        Ok(CommandLine::Validate { project }) => project::validate_command(&project),
        Ok(CommandLine::Info { project }) => project::info_command(&project),
        Ok(CommandLine::ScanPlugins { args }) => scan::scan_plugins_command(&args),
        Err(message) => {
            print_usage_error(&message);
            EXIT_USAGE
        }
    }
}

fn main() -> ExitCode {
    ExitCode::from(run())
}
