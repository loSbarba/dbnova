//! Start-up arguments. Besides Dbnova's own options (`--screenshot`, `--demo`, `--size`), it accepts the
//! options of the Eclipse launcher, so the same shortcuts and `.ini` files keep
//! working (see MECHANICS.md):
//! - extra arguments come from `<exe name>.ini` next to the program (or `--launcher.ini <file>`),
//!   one per line, and go *before* the command-line ones;
//! - the program name is the exe file name without extension with its first letter upper-cased,
//!   unless `-name <title>` is given;
//! - `--launcher.suppressErrors` prints start-up errors instead of showing a dialog;
//! - everything after `-vmargs` is meant for a Java VM and is ignored.
//!
//! `.sql` and `.dbnova` files given on the command line (not in the `.ini`) are opened.

use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    pub name: String,
    pub suppress_errors: bool,
    pub screenshot: Option<PathBuf>,
    pub ini_used: Option<PathBuf>,
    /// Test aid: start with a screen open (`wizard`, `data`, `props`, `diagram`).
    pub demo: Option<String>,
    /// `--lang it|en|pseudo`: the language of this run only, never saved
    pub lang: Option<crate::i18n::Lang>,
    /// Test aid: the window's starting size in points (`--size 900x560`).
    pub size: Option<[f32; 2]>,
    /// `.sql` / `.dbnova` files to open (absolute paths).
    pub files: Vec<PathBuf>,
}

fn exe_path() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

fn default_name() -> String {
    let stem = exe_path()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| "dbnova".into());
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Dbnova".into(),
    }
}

fn read_ini(path: &PathBuf) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(
        text.lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .filter(|l| !l.trim().is_empty())
            .collect(),
    )
}

pub fn parse() -> LaunchOptions {
    let cli: Vec<String> = std::env::args().skip(1).collect();

    // --launcher.ini <file> overrides the default <exe>.ini
    let mut ini_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < cli.len() {
        if cli[i].eq_ignore_ascii_case("--launcher.ini") && i + 1 < cli.len() {
            ini_path = Some(PathBuf::from(&cli[i + 1]));
        }
        i += 1;
    }
    if ini_path.is_none() {
        ini_path = exe_path().map(|p| p.with_extension("ini"));
    }

    let mut args: Vec<String> = Vec::new();
    let mut opts = LaunchOptions { name: default_name(), ..Default::default() };
    if let Some(p) = &ini_path {
        if let Some(lines) = read_ini(p) {
            args.extend(lines);
            opts.ini_used = Some(p.clone());
        }
    }
    let cli_files = crate::instance::files_from_args(cli.split(|a| a.eq_ignore_ascii_case("-vmargs")).next().unwrap_or_default());
    args.extend(cli);

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a.eq_ignore_ascii_case("-vmargs") {
            break;
        } else if a.eq_ignore_ascii_case("-name") && i + 1 < args.len() {
            opts.name = args[i + 1].clone();
            i += 1;
        } else if a.eq_ignore_ascii_case("--launcher.suppressErrors") {
            opts.suppress_errors = true;
        } else if a == "--demo" && i + 1 < args.len() {
            opts.demo = Some(args[i + 1].clone());
            i += 1;
        } else if a == "--lang" && i + 1 < args.len() {
            opts.lang = crate::i18n::Lang::from_arg(&args[i + 1]);
            i += 1;
        } else if a == "--size" && i + 1 < args.len() {
            opts.size = parse_size(&args[i + 1]);
            i += 1;
        } else if a == "--screenshot" && i + 1 < args.len() {
            opts.screenshot = Some(PathBuf::from(&args[i + 1]));
            i += 1;
        } else if (a.eq_ignore_ascii_case("--launcher.ini")
            || a.eq_ignore_ascii_case("--launcher.library")
            || a.eq_ignore_ascii_case("-protect"))
            && i + 1 < args.len()
        {
            i += 1;
        }
        i += 1;
    }
    opts.files = cli_files;
    opts
}

impl LaunchOptions {
    /// Screenshot and demo runs only look: nothing is written in the data folder.
    pub fn look_only(&self) -> bool {
        self.screenshot.is_some() || self.demo.is_some()
    }
}

/// "900x560" → [900, 560] (sizes below the window's minimum are left to the minimum).
fn parse_size(s: &str) -> Option<[f32; 2]> {
    let (w, h) = s.split_once(['x', 'X'])?;
    let (w, h) = (w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?);
    (w > 0.0 && h > 0.0).then_some([w, h])
}

/// Reports a start-up failure: a message box, or stderr with `--launcher.suppressErrors`.
pub fn report_error(opts: &LaunchOptions, message: &str) {
    if opts.suppress_errors {
        eprintln!("{}: {}", opts.name, message);
    } else {
        let _ = rfd::MessageDialog::new()
            .set_title(&opts.name)
            .set_description(message)
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_size, LaunchOptions};

    #[test]
    fn screenshot_and_demo_runs_only_look() {
        let o = |screenshot: Option<&str>, demo: Option<&str>| LaunchOptions { screenshot: screenshot.map(Into::into), demo: demo.map(Into::into), ..Default::default() };
        assert!(!o(None, None).look_only());
        assert!(o(Some("a.png"), None).look_only());
        assert!(o(None, Some("wizard")).look_only());
        assert!(o(Some("a.png"), Some("prod")).look_only());
    }

    #[test]
    fn window_size_from_the_command_line() {
        assert_eq!(parse_size("900x560"), Some([900.0, 560.0]));
        assert_eq!(parse_size("1600X900"), Some([1600.0, 900.0]));
        assert_eq!(parse_size("900"), None);
        assert_eq!(parse_size("0x560"), None);
        assert_eq!(parse_size("ax560"), None);
    }
}
