//! RizzDAW headless command-line tools (T-24).
//!
//! Rendering, validation, plugin scanning and recipe commands. The command
//! line parser is intentionally hand-rolled so this small surface does not
//! need a new argument-parsing dependency.

mod agent;
mod alignment;
mod analyze;
mod args;
mod critique;
mod intents;
mod new_song;
mod project;
mod rack;
mod render;
mod review;
mod scan;
mod studio;
mod style;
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
    rizzdaw-cli style list
    rizzdaw-cli style --check DIR
    rizzdaw-cli style --generate DIR --seed N
    rizzdaw-cli beat <pulse|breaks|house|empty|rack.json|-> <new.wav> [--bpm N] [--sample audio] [--pad N]
        [--euclid PAD:K/N/ROT:VEL] [--fill snare|tom|kick:1|2] [--build 4|8] [--half-time]
    rizzdaw-cli chains ["Factory name" ["Track name"]]
    rizzdaw-cli analyze <audio.wav>
    rizzdaw-cli listen <project.rizz|audio.wav> [--range FIRST:LAST] [--track NAME | --bpm BPM]
    rizzdaw-cli critique <project.rizz> --style STYLE [--range FIRST:LAST]
    rizzdaw-cli review <project> --revision HASH --start TICKS --end TICKS [--track ID ...] [--cancel-file PATH]
    rizzdaw-cli align <reference.wav> <recorded.wav>
    rizzdaw-cli new-song <new-folder> [--bars N] [--bpm N] [--root N] [--scale major|minor] [--swing N]
    rizzdaw-cli new-song --style ID [--key KEY] [--bars N] [--seed N] --out <new-folder>
    rizzdaw-cli style dubstep --out <new-folder> [--key Fm|Em|Gm] [--seed N]
    rizzdaw-cli render <project.rizz> <out.wav> [--block N] [--rate R] [--range BARS] [--pcm24] [--plugin-cache FILE]
    rizzdaw-cli validate <project.rizz>
    rizzdaw-cli info <project.rizz>
    rizzdaw-cli inspect <project.rizz>
    rizzdaw-cli overview <project.rizz>
    rizzdaw-cli actions
    rizzdaw-cli intents
    rizzdaw-cli intents apply <id> <project.rizz> [--revision HASH] [--param NAME=VALUE]...
    rizzdaw-cli plan <project.rizz> <recipe.json|->
    rizzdaw-cli apply <project.rizz> <recipe.json|-> <new-project.rizz>
    rizzdaw-cli scan-plugins [--one <plugin.clap> --out <report.json>]
    rizzdaw-cli --help
    rizzdaw-cli --version

RHYTHM AND ANALYSIS:
    style checks a directory containing style.json or prints a seeded recipe as JSON.
    beat prints the complete Studio drum rack. Use - for a rack on stdin.
    An eight-bar build uses two four-bar rack patterns in one audio file.
    chains lists native settings or emits a plan/apply recipe (default: master).
    analyze reads a WAV and reports measured audio levels as JSON.
    listen measures spectrum, rhythm, wobble, ducking, levels and key. Bars are
    inclusive from 1. --track selects a post-fader project track; --bpm sets a WAV grid.
    align compares the first two seconds of same-rate WAVs (8–192 kHz).
    Use one distinct hit and a common start. Positive lag means late;
    correction_ms is a proposed offset for future takes (within ±1000 ms).
    JSON on stdout, including errors. Neither file is changed.

REVIEW (local, read-only; JSON on stdout, errors on stderr):
    Use the revision and track UUIDs from inspect. Absolute ticks [start,end),
    960 per beat. Renders linearly from zero at the project rate, block 512.
    Master plus up to 8 independent dry clip tracks (no mixer, FX or routing;
    not stems). Native only: no external slots, even disabled, or layered racks.
    Requires project-relative mono/stereo WAVs. End <= 300 s including pre-roll;
    additional byte, frame and work limits apply. Create PATH to cancel.

NEW SONG:
    Creates Song.rizz with editable Chords, Bass and Lead plus their WAVs.
    Choose a new folder, 1-64 bars, MIDI root 24-84 and swing 0-60 percent.

RENDER:
    Opens the project with rizz-persist, blocking-imports all referenced
    media, compiles the real built-in DSP engine plan, and renders through
    OfflineRenderer/process_block. Unused media is skipped. Live MIDI clips
    still require their current backing WAV.

    --block N   Processing block size in frames (default: 512)
    --rate R    Engine sample rate in Hz (default: project sample-rate hint,
                or 48000 if the project has no usable hint)
    --range BARS
                Render length in 4/4 bars (default: end of the last clip)
    --pcm24     Write 24-bit PCM with deterministic TPDF dither instead of
                32-bit float WAV

    --trust-instruments
                Allow native CLAP instruments from the local scan cache for this render
    --plugin-cache FILE
                Use this trusted scan cache (absolute path) instead of the default one.
                CLAP effects run native code. Only use a cache you trust.
    Run scan-plugins first for CLAP projects. Missing, changed or faulty
    plugins stop the export. Use a new filename: existing files are never
    overwritten. The destination filesystem must support hard links.

VALIDATE:
    Prints validation/load issues to stderr. Prints "valid" to stdout when no
    validation errors are present.

INFO:
    Prints a JSON summary containing title, tempo, tracks, clips, devices,
    and media to stdout.

RECIPES (v1 JSON on stdout, errors on stderr; no media or plugin access):
    actions   List operations, fields, limits and examples.
    intents   List musician phrases. The apply subcommand returns a dry-run
              plan and a revision-bound recipe for separate review.
    inspect   Show revision, IDs, routing, automation, clips and MIDI.
    overview  Show arrangement, note ranges and drum hits without event lists.
    plan      Preview a batch without writing. Use - to read stdin.
    apply     Write a new .rizz or .rizz.json beside the source (requires
              hard links). Never replaces an existing file.
    Recipe: {"version":1,"actions":[{"op":"master","volume_db":-3}]}
    Add "revision" from inspect to guard against a changed source.

SCAN-PLUGINS:
    Without arguments, scans the standard CLAP search paths using the scan
    cache and prints a summary. The --one/--out form is the crash-isolated
    child probe protocol and normally is launched by the parent scanner.
    --isolated-file ABSOLUTE_MODULE --cache ABSOLUTE_PRIVATE_CACHE.json
    scans only that binary. Use a separate cache: unrelated entries are pruned.

EXIT CODES:
    0   success
    2   invalid/damaged project for project commands; probe error for
        scan-plugins --one (the JSON report contains the reason)
    3   one or more referenced media files are missing (render/review)
    4   operational error (I/O, media decode, render setup, WAV or cache write)
    64  command-line usage error
"##;

fn print_usage_error(message: &str) {
    eprintln!("error: {message}");
    eprintln!("try 'rizzdaw-cli --help'");
}

fn run() -> u8 {
    let argv: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    match argv.first().and_then(|s| s.to_str()) {
        Some("beat") => return rack::run(&argv[1..]),
        Some("chains") => {
            if argv.len() == 1 {
                let items: Vec<_> = rizz_dsp::chains::FACTORY
                    .iter()
                    .map(|(group, name, _)| serde_json::json!({"group":group,"name":name}))
                    .collect();
                println!("{}", serde_json::json!({"version":1,"chains":items}));
                return EXIT_OK;
            }
            if argv.len() <= 3
                && argv.iter().all(|v| v.to_str().is_some())
                && let Some(name) = argv[1].to_str()
                && let Ok(recipe) = rizzdaw_cli::chains::Chain::factory(name)
                    .and_then(|chain| chain.recipe(argv.get(2).and_then(|v| v.to_str())))
            {
                println!("{recipe}");
                return EXIT_OK;
            }
            eprintln!("Use chains to list available factory names");
            return EXIT_USAGE;
        }
        Some("analyze") => return analyze::run(&argv[1..]),
        Some("listen") => return review::listen::run(&argv[1..]),
        Some("workshop-report") => return review::workshop::run(&argv[1..]),
        Some("critique") => return critique::run(&argv[1..]),
        Some("review") => return review::run(&argv[1..]),
        Some("style") => return style::run(&argv[1..]),
        Some("align") => return alignment::run(&argv[1..]),
        _ => {}
    }
    if argv.first().is_some_and(|s| s == "new-song") {
        return new_song::run(&argv[1..]);
    }
    if let Some(code) = agent::run(&argv) {
        return code;
    }
    match args::parse(&argv) {
        Ok(CommandLine::Help) => {
            print!("{HELP}");
            EXIT_OK
        }
        Ok(CommandLine::Version) => {
            println!("rizzdaw-cli {}", env!("CARGO_PKG_VERSION"));
            EXIT_OK
        }
        Ok(CommandLine::Render(render)) => {
            let result = std::env::current_exe()
                .map_err(rizzdaw_cli::Failure::from)
                .and_then(|cli| render.render(&cli, &Default::default()));
            match result {
                Ok(done) => {
                    if !done.warnings.is_empty() {
                        eprintln!("{}", done.warnings);
                    }
                    println!(
                        "rendered {} frames at {} Hz to {}",
                        done.frames,
                        done.rate,
                        render.output.display()
                    );
                    EXIT_OK
                }
                Err(e) => {
                    eprintln!("Cannot render {}: {}", render.output.display(), e.message);
                    e.code
                }
            }
        }
        Ok(CommandLine::Worker(render)) => project::render_command(&render),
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
