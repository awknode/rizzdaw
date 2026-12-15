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
    // Startup can fail before eframe constructs a window. Explorer launches
    // have no visible stderr. Keep automation and child protocols nonmodal.
    let result = match desktop_options(std::env::args_os().skip(1)) {
        Ok(Some((options, mix_map))) => launch(options, mix_map),
        Ok(None) => return Ok(()),
        Err(error) => Err(error.into()),
    };
    result.inspect_err(|error| {
        tracing::error!(%error, "RizzDAW could not start");
        #[cfg(windows)]
        if startup_dialog_allowed(std::env::args_os().skip(1)) {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("RizzDAW could not start")
                .set_description(error.to_string())
                .show();
        }
    })
}

// Check the complete argument list: option parsing may have failed before
// reaching the automation flag. This policy affects only the error dialog.
#[cfg(any(windows, test))]
fn startup_dialog_allowed(mut args: impl Iterator<Item = std::ffi::OsString>) -> bool {
    !args.any(|arg| {
        matches!(
            arg.to_str(),
            Some("--no-start-dialog" | "--recovery=defer" | "--null-audio")
        )
    })
}

fn desktop_options(
    args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<Option<(AppOptions, bool)>, String> {
    let mut options = AppOptions::default();
    let mut mix_map = false;
    for arg in args {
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
                    "rizzdaw [--null-audio] [--dev-gallery] [--mix-map] [--no-start-dialog] [--recovery=ask|restore|defer|discard] [project.rizz | project.rizz.json]"
                );
                println!(
                    "restore/discard act on the newest recovery offer, even if unrelated to the project argument. Use defer for automation."
                );
                return Ok(None);
            }
            Some(s) if s.starts_with('-') => return Err(format!("Unknown option: {s}")),
            _ if options.project.is_none() => options.project = Some(arg.into()),
            _ => {
                return Err(
                    "Open one project at a time. Put quotes around paths containing spaces.".into(),
                );
            }
        }
    }
    Ok(Some((options, mix_map)))
}

fn launch(mut options: AppOptions, mix_map: bool) -> Result<(), Box<dyn std::error::Error>> {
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

#[cfg(test)]
mod startup_tests {
    use super::*;
    use rizz_ui::model::UiModel;

    #[test]
    fn startup_errors_respect_automation_even_after_option_failure() {
        for flag in ["--no-start-dialog", "--recovery=defer", "--null-audio"] {
            for args in [[flag, "--bad"], ["--bad", flag]] {
                let args = args.map(std::ffi::OsString::from);
                assert!(desktop_options(args.clone().into_iter()).is_err());
                assert!(!startup_dialog_allowed(args.into_iter()));
            }
            let args = [flag, "Missing Project.rizz.json"].map(Into::into);
            assert!(desktop_options(args.clone().into_iter()).unwrap().is_some());
            assert!(!startup_dialog_allowed(args.into_iter()));
        }
        for arg in ["Missing Project.rizz.json", "--bad", "--recovery=ask"] {
            assert!(startup_dialog_allowed(std::iter::once(arg.into())));
        }
    }

    #[test]
    fn split_project_path_is_an_error_instead_of_opening_the_first_word() {
        let args = ["Night", "Market.rizz.json"].map(Into::into);
        assert!(
            desktop_options(args.into_iter())
                .unwrap_err()
                .contains("quotes")
        );
    }

    #[test]
    fn spaced_json_project_reaches_the_editor_and_bad_input_reports_the_path() {
        let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
        let path = dir.path().join("Afterglow Mix.rizz.json");
        let args = [
            "--null-audio".into(),
            "--recovery=defer".into(),
            path.clone().into_os_string(),
        ];
        let (mut options, _) = desktop_options(args.into_iter()).unwrap().unwrap();
        options.paths = Some(AppPaths::under(dir.path()));
        options.scanner = Some(std::env::current_exe().unwrap());
        options.isolated_clap_files = Some(vec![]);
        let open = || RizzApp::new(&egui::Context::default(), options.clone());
        for contents in [None, Some(b"{broken".as_slice())] {
            if let Some(bytes) = contents {
                std::fs::write(&path, bytes).unwrap();
            }
            let Err(message) = open() else {
                panic!("opened a missing or corrupt project")
            };
            assert!(message.contains("Afterglow Mix.rizz.json"), "{message}");
        }
        let json = include_str!("../../../examples/afterglow/Afterglow-Mix.rizz.json");
        let marked = format!("\u{feff}\r\n{json}");
        std::fs::write(&path, &marked).unwrap();
        let app = open().unwrap();
        assert_eq!(
            app.session.document().meta().id.to_string(),
            "f4837b1d-c232-51d0-a04b-e1a16b0427e8"
        );
        assert!(!app.session.is_dirty());
        assert_eq!(std::fs::read_to_string(path).unwrap(), marked);
    }
}
