//! RizzDAW GUI application entrypoint (SPEC §2.3).

use rizz_ui::keymap::CommandId;
use rizzdaw::{AppOptions, AppPaths, RizzApp};
mod welcome;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new(rizzdaw::instrument::CHILD))
    {
        let dir = std::env::args_os()
            .nth(2)
            .ok_or("Missing print staging directory")?;
        return rizzdaw::instrument::run_child(std::path::Path::new(&dir)).map_err(Into::into);
    }
    // Standalone builds may lack the sibling CLI. Still use an isolated
    // subprocess with the exact same one-candidate protocol in that case.
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new(rizz_plugin::scan::SCAN_SUBCOMMAND))
    {
        let (plugin, out) = rizz_plugin::scan::parse_child_args(std::env::args_os().skip(2))
            .ok_or("Expected --one <plugin.clap> --out <report.json>")?;
        std::process::exit(rizz_plugin::scan::run_child(
            &plugin,
            &out,
            rizz_plugin_clap::scan_one,
        ));
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--soak")) {
        return rizzdaw::soak::run(std::env::args_os().skip(2));
    }
    let mut options = AppOptions::default();
    let mut mix_map = false;
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--no-start-dialog") => options.no_start_dialog = true,
            Some(s) if s.starts_with("--recovery=") => {
                use rizzdaw::RecoveryPolicy::*;
                options.recovery = match &s[11..] {
                    "ask" => Ask,
                    "restore" => Restore,
                    "defer" => Defer,
                    "discard" => Discard,
                    _ => return Err("Use --recovery=ask|restore|defer|discard".into()),
                };
            }
            Some("--null-audio") => options.null_audio = true,
            Some("--dev-gallery") => options.dev_gallery = true,
            Some("--mix-map") => mix_map = true,
            Some("--help" | "-h") => {
                println!(
                    "rizzdaw --soak PROJECT (--report-to NEW.json | --report NEW.json) [--minutes 10] [--rate 48000] [--buffer 256] [--device default | --null-audio]"
                );
                println!(
                    "rizzdaw [--null-audio] [--dev-gallery] [--mix-map] [--no-start-dialog] [--recovery=ask|restore|defer|discard] [project.rizz]"
                );
                println!(
                    "restore/discard act on the newest recovery offer, even if unrelated to the project argument. Use defer for automation."
                );
                return Ok(());
            }
            Some(s) if s.starts_with('-') => return Err(format!("Unknown option: {s}").into()),
            _ if options.project.is_none() => options.project = Some(arg.into()),
            _ => return Err("Please open one project at a time".into()),
        }
    }
    let paths = AppPaths::system()?;
    let dir = paths.local.join("logs");
    if std::fs::create_dir_all(&dir).is_ok() {
        let mut logs: Vec<_> = std::fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.strip_prefix("rizzdaw-"))
                    .and_then(|s| s.strip_suffix(".log"))
                    .is_some_and(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()))
            })
            .collect();
        logs.sort();
        for path in logs.into_iter().rev().skip(6) {
            let _ = std::fs::remove_file(path);
        }
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || {
                let now = rizz_persist::autosave::format_utc_compact(std::time::SystemTime::now());
                let name = format!("rizzdaw-{}.log", &now[..8]);
                match std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join(name))
                {
                    Ok(file) => Box::new(file) as Box<dyn std::io::Write>,
                    Err(_) => Box::new(std::io::sink()),
                }
            })
            .try_init();
    }
    options.paths = Some(paths);
    let exe = std::env::current_exe()?;
    if !exe
        .with_file_name(format!("rizzdaw-cli{}", std::env::consts::EXE_SUFFIX))
        .is_file()
    {
        options.scanner = Some(exe);
    }
    let native = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_icon(rizz_ui::app_shell::detached::app_icon())
            .with_inner_size([1440., 900.])
            .with_min_inner_size([1280., 720.]),
        ..Default::default()
    };
    eframe::run_native(
        "RizzDAW",
        native,
        Box::new(move |cc| {
            if let Some(rs) = &cc.wgpu_render_state {
                rizz_ui::widgets::waveform::install(rs);
                rizz_ui::views::visualizer::install(rs);
            }
            let welcome = welcome::Welcome::new(&options, mix_map);
            let mut app = RizzApp::new(&cc.egui_ctx, options)?;
            welcome.connect_browser(&mut app);
            if mix_map {
                app.command(CommandId::MixMap);
            }
            Ok(Box::new(welcome::Desktop { app, welcome }))
        }),
    )?;
    Ok(())
}
