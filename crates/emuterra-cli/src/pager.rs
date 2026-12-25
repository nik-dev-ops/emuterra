//! The **pager** — the long output that goes through one.
//!
//! ## Why this module exists
//!
//! Because `cli.pager` and `cli.pager_threshold_lines` were a promise without
//! a reader: the schema named them, the Settings page showed them, the
//! reference described them — "Whether long output goes through a pager" — and
//! nothing in the program read them.
//!
//! ## The rules
//!
//! * A pager is for a **person**: the output goes through one only when the
//!   standard output **is a terminal**. A pipe is a machine's business, and a
//!   machine gets the bytes.
//! * `auto` pages what is **long**: more lines than
//!   `cli.pager_threshold_lines`.
//! * `always` pages what there is, and `never` pages nothing.
//!
//! ## The pager itself
//!
//! `less` where there is one (`-R`, so the colours survive) and `more` on
//! Windows. When there is **no** pager — a container without `less` — the
//! text is printed as it is: a missing pager is not a reason to lose the
//! output.

use std::io::Write;
use std::process::{Command, Stdio};

use emuterra_session::settings::Settings;

/// The **modes** the pager knows — the schema's own three words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagerMode {
    /// `auto` — the long output goes through the pager.
    Auto,
    /// `always` — every output goes through the pager.
    Always,
    /// `never` — nothing goes through the pager.
    Never,
}

impl PagerMode {
    /// The mode a word names.
    ///
    /// An unknown word is the **default** and not an error: the schema drops
    /// an invalid enum value with a warning and the program carries on.
    pub fn parse(word: &str) -> PagerMode {
        match word.trim() {
            "always" => PagerMode::Always,
            "never" => PagerMode::Never,
            _ => PagerMode::Auto,
        }
    }
}

/// The **configuration** of the pager — the two settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagerConfig {
    /// The mode (`cli.pager`).
    pub mode: PagerMode,
    /// The number of lines above which the output is paged
    /// (`cli.pager_threshold_lines`).
    pub threshold_lines: usize,
}

impl PagerConfig {
    /// The configuration the settings describe.
    pub fn from_settings(settings: &Settings) -> PagerConfig {
        PagerConfig {
            mode: PagerMode::parse(settings.str_or_default("cli.pager")),
            threshold_lines: settings.int_or_default("cli.pager_threshold_lines").max(0) as usize,
        }
    }

    /// The schema's own defaults.
    pub fn defaults() -> PagerConfig {
        PagerConfig::from_settings(&Settings::default())
    }
}

/// Whether the output goes through the pager.
///
/// The three facts are the ones the decision needs: the mode, the number of
/// lines the output has, and whether the standard output is a terminal.
pub fn pages(config: &PagerConfig, lines: usize, stdout_is_a_terminal: bool) -> bool {
    if !stdout_is_a_terminal {
        // A **pipe** is a machine's business. A pager would swallow the bytes
        // the machine asked for.
        return false;
    }
    match config.mode {
        PagerMode::Never => false,
        PagerMode::Always => true,
        PagerMode::Auto => lines > config.threshold_lines,
    }
}

/// The pager this build runs.
///
/// `less` keeps the colours (`-R`) and is on every Unix machine that has a
/// pager at all; Windows has `more`.
fn pager_program() -> (&'static str, Vec<&'static str>) {
    #[cfg(windows)]
    {
        ("more", Vec::new())
    }
    #[cfg(not(windows))]
    {
        ("less", vec!["-R"])
    }
}

/// Writes the text — through the pager, or straight out.
///
/// The text is **never** lost: when there is no pager, or the pager could not
/// be started, the text is printed as it is.
pub fn write(text: &str, config: &PagerConfig) -> std::io::Result<()> {
    let stdout = std::io::stdout();
    if !pages(config, text.lines().count(), stdout_is_a_terminal()) {
        let mut handle = stdout.lock();
        handle.write_all(text.as_bytes())?;
        return handle.flush();
    }
    let (program, arguments) = pager_program();
    let started = Command::new(program)
        .args(&arguments)
        .stdin(Stdio::piped())
        .spawn();
    let mut child = match started {
        Ok(child) => child,
        Err(_) => {
            // There is **no pager** on this machine: the output is the
            // output.
            let mut handle = stdout.lock();
            handle.write_all(text.as_bytes())?;
            return handle.flush();
        }
    };
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(text.as_bytes());
    }
    let _ = child.wait();
    Ok(())
}

/// Whether the process's standard output is a terminal.
pub fn stdout_is_a_terminal() -> bool {
    use std::io::IsTerminal;
    std::io::stdout().is_terminal()
}

/// The **configuration** the next outputs use.
///
/// A process-wide value, because the output is written by a function that
/// holds the **text** and not the settings: the command line's own loader
/// hands the settings over once, and every output after that reads them from
/// here. `None` means "nobody set it", and the schema's own defaults apply —
/// so an output that nobody configured is paged the way the schema says.
static CONFIG: std::sync::Mutex<Option<PagerConfig>> = std::sync::Mutex::new(None);

/// Makes the outputs that follow use the pager these settings ask for.
pub fn set_from_settings(settings: &Settings) {
    if let Ok(mut slot) = CONFIG.lock() {
        *slot = Some(PagerConfig::from_settings(settings));
    }
}

/// The configuration an output is written with now.
pub fn pager_config() -> PagerConfig {
    let set = CONFIG.lock().ok().and_then(|slot| *slot);
    set.unwrap_or_else(PagerConfig::defaults)
}
