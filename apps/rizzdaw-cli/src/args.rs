//! Small hand-rolled command-line parser (T-24; no additional parser crate).

pub use rizzdaw_cli::RenderArgs;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// Parsed command line.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandLine {
    /// Print general help.
    Help,
    /// Print the version.
    Version,
    /// `render`.
    Render(RenderArgs),
    /// Private render subprocess. Its destination is a staging file.
    Worker(RenderArgs),
    /// `validate <project>`.
    Validate { project: PathBuf },
    /// `info <project>`.
    Info { project: PathBuf },
    /// `scan-plugins` plus its raw arguments (the child protocol is parsed by
    /// `rizz-plugin` exactly as T-16 specifies).
    ScanPlugins { args: Vec<OsString> },
}

fn is_flag(arg: &OsStr, flag: &str) -> bool {
    arg == OsStr::new(flag)
}

fn parse_positive_usize(value: &OsStr, flag: &str) -> Result<usize, String> {
    let text = value.to_string_lossy();
    let n = text
        .parse::<usize>()
        .map_err(|_| format!("{flag} expects a positive integer, got {text:?}"))?;
    if n == 0 {
        return Err(format!("{flag} expects a positive integer, got 0"));
    }
    Ok(n)
}

fn parse_positive_u32(value: &OsStr, flag: &str) -> Result<u32, String> {
    let n = parse_positive_usize(value, flag)?;
    u32::try_from(n).map_err(|_| format!("{flag} is too large"))
}

fn parse_positive_f64(value: &OsStr, flag: &str) -> Result<f64, String> {
    let text = value.to_string_lossy();
    let x = text
        .parse::<f64>()
        .map_err(|_| format!("{flag} expects a positive number of bars, got {text:?}"))?;
    if !x.is_finite() || x <= 0.0 {
        return Err(format!(
            "{flag} expects a positive finite number of bars, got {text:?}"
        ));
    }
    Ok(x)
}

fn take_value(args: &[OsString], index: &mut usize, flag: &str) -> Result<OsString, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("{flag} expects a value"))
}

fn parse_render(args: &[OsString]) -> Result<RenderArgs, String> {
    let mut positional = Vec::new();
    let mut block = 512usize;
    let mut rate = None;
    let mut range_bars = None;
    let mut pcm24 = false;
    let mut plugin_cache = None;
    let mut trust_instruments = false;
    let mut i = 0;
    let mut options = true;
    while i < args.len() {
        let arg = &args[i];
        if options && is_flag(arg, "--") {
            options = false;
        } else if options && is_flag(arg, "--block") {
            let value = take_value(args, &mut i, "--block")?;
            block = parse_positive_usize(&value, "--block")?;
        } else if options && is_flag(arg, "--rate") {
            let value = take_value(args, &mut i, "--rate")?;
            rate = Some(parse_positive_u32(&value, "--rate")?);
        } else if options && is_flag(arg, "--range") {
            let value = take_value(args, &mut i, "--range")?;
            range_bars = Some(parse_positive_f64(&value, "--range")?);
        } else if options && is_flag(arg, "--pcm24") {
            pcm24 = true;
        } else if options && is_flag(arg, "--trust-instruments") {
            trust_instruments = true;
        } else if options && is_flag(arg, "--plugin-cache") {
            plugin_cache = Some(take_value(args, &mut i, "--plugin-cache")?.into());
        } else if options && arg.to_string_lossy().starts_with('-') {
            return Err(format!("unknown render option {:?}", arg.to_string_lossy()));
        } else {
            positional.push(PathBuf::from(arg));
        }
        i += 1;
    }
    if positional.len() != 2 {
        return Err(format!(
            "render expects exactly <project.rizz> and <out.wav> (got {} positional arguments)",
            positional.len()
        ));
    }
    Ok(RenderArgs {
        project: positional.remove(0),
        output: positional.remove(0),
        block,
        rate,
        range_bars,
        pcm24,
        plugin_cache,
        trust_instruments,
    })
}

fn parse_one_project(args: &[OsString], command: &str) -> Result<PathBuf, String> {
    if args.len() == 1 {
        Ok(PathBuf::from(&args[0]))
    } else {
        Err(format!(
            "{command} expects exactly one project path (got {} arguments)",
            args.len()
        ))
    }
}

/// Parses arguments after the executable name.
pub fn parse(args: &[OsString]) -> Result<CommandLine, String> {
    if args.is_empty() {
        return Err("missing subcommand".into());
    }
    if args
        .iter()
        .any(|a| is_flag(a, "--help") || is_flag(a, "-h"))
    {
        return Ok(CommandLine::Help);
    }
    if args.len() == 1 && (is_flag(&args[0], "--version") || is_flag(&args[0], "-V")) {
        return Ok(CommandLine::Version);
    }
    let command = args[0].to_string_lossy();
    match command.as_ref() {
        "render" => parse_render(&args[1..]).map(CommandLine::Render),
        "render-worker" => parse_render(&args[1..]).map(CommandLine::Worker),
        "validate" => parse_one_project(&args[1..], "validate")
            .map(|project| CommandLine::Validate { project }),
        "info" => {
            parse_one_project(&args[1..], "info").map(|project| CommandLine::Info { project })
        }
        "scan-plugins" => Ok(CommandLine::ScanPlugins {
            args: args[1..].to_vec(),
        }),
        "--version" | "-V" => Err("--version does not take additional arguments".into()),
        other => Err(format!("unknown subcommand {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn render_defaults_and_options() {
        let parsed = parse(&os(&[
            "render",
            "song.rizz",
            "out.wav",
            "--block",
            "64",
            "--rate",
            "44100",
            "--range",
            "2.5",
            "--pcm24",
        ]))
        .unwrap();
        assert_eq!(
            parsed,
            CommandLine::Render(RenderArgs {
                project: "song.rizz".into(),
                output: "out.wav".into(),
                block: 64,
                rate: Some(44_100),
                range_bars: Some(2.5),
                pcm24: true,
                plugin_cache: None,
                trust_instruments: false,
            })
        );
        assert!(
            parse(&os(&["render", "song.rizz", "out.wav", "--block", "0"])).is_err(),
            "zero block sizes are rejected"
        );
    }
}
