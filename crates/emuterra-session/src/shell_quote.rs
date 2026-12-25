//! Shell selection and safe quoting for local paths written into a terminal.

use std::path::{Path, PathBuf};

/// The shell dialect used for a path inserted into a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quoting {
    /// POSIX shells such as bash, zsh, sh, and remote SSH shells.
    Posix,
    /// Windows PowerShell 5.1 and PowerShell 7.
    PowerShell,
    /// Windows `cmd.exe`.
    Cmd,
}

impl Quoting {
    /// Quote one path for the selected shell dialect.
    pub fn quote(self, path: &str) -> String {
        match self {
            Self::Posix => format!("'{}'", path.replace('\'', "'\\''")),
            Self::PowerShell => format!("'{}'", path.replace('\'', "''")),
            Self::Cmd => format!("\"{path}\""),
        }
    }

    /// Select quoting from the shell actually running in the pane.
    /// Remote panes use POSIX quoting regardless of the local host shell.
    pub fn for_pane(remote: bool, program: Option<&std::ffi::OsStr>) -> Self {
        if remote {
            return Self::Posix;
        }
        let Some(program) = program else {
            return Self::default_for_platform();
        };
        use crate::shell_integration::Integration;
        match Integration::of_program(program) {
            Some(Integration::Posix(_)) => return Self::Posix,
            Some(Integration::PowerShell) => return Self::PowerShell,
            Some(Integration::Cmd) => return Self::Cmd,
            None => {}
        }
        let Some(stem) = Path::new(program)
            .file_stem()
            .and_then(|stem| stem.to_str())
        else {
            return Self::default_for_platform();
        };
        if matches!(
            stem.to_ascii_lowercase().as_str(),
            "sh" | "dash" | "ksh" | "csh" | "tcsh" | "ash" | "wsl"
        ) {
            return Self::Posix;
        }
        Self::default_for_platform()
    }

    /// The host platform's own shell: `cmd.exe` on Windows, `sh` elsewhere.
    pub fn default_for_platform() -> Self {
        if cfg!(windows) {
            Self::Cmd
        } else {
            Self::Posix
        }
    }
}

/// Quote a set of paths in input order, with spaces between and after them.
///
/// A control character makes the entire operation unsafe (it could inject a
/// line into the shell), so such a set is refused. This function never adds an
/// Enter or other shell-activation key.
pub fn paths_for_input(paths: &[PathBuf], quoting: Quoting) -> Option<String> {
    let mut text = String::new();
    for path in paths {
        let raw = path.to_string_lossy();
        if raw.chars().any(char::is_control) {
            return None;
        }
        text.push_str(&quoting.quote(&raw));
        text.push(' ');
    }
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::{paths_for_input, Quoting};
    use std::ffi::OsStr;
    use std::path::PathBuf;

    #[test]
    fn quotes_cmd_special_characters_as_one_argument() {
        assert_eq!(
            Quoting::Cmd.quote(r"C:\drop\a &^%25.txt"),
            r#""C:\drop\a &^%25.txt""#
        );
    }

    #[test]
    fn quotes_powershell_apostrophe_and_expansion_markers_literally() {
        assert_eq!(
            Quoting::PowerShell.quote(r"C:\drop\it's $env:USER.txt"),
            r"'C:\drop\it''s $env:USER.txt'"
        );
    }

    #[test]
    fn quotes_posix_apostrophe_and_expansion_markers_literally() {
        assert_eq!(
            Quoting::Posix.quote("/tmp/it's $HOME.txt"),
            "'/tmp/it'\\''s $HOME.txt'"
        );
    }

    #[test]
    fn selects_shell_from_program_and_remote_is_posix() {
        assert_eq!(
            Quoting::for_pane(true, Some(OsStr::new("cmd.exe"))),
            Quoting::Posix
        );
        assert_eq!(
            Quoting::for_pane(false, Some(OsStr::new("pwsh.exe"))),
            Quoting::PowerShell
        );
        assert_eq!(
            Quoting::for_pane(false, Some(OsStr::new("cmd.exe"))),
            Quoting::Cmd
        );
        assert_eq!(
            Quoting::for_pane(false, Some(OsStr::new("wsl.exe"))),
            Quoting::Posix
        );
    }

    #[test]
    fn multiple_paths_are_quoted_in_order_with_trailing_space_and_no_enter() {
        let paths = [
            PathBuf::from(r"C:\drop\a one.txt"),
            PathBuf::from(r"C:\drop\b two.txt"),
        ];
        assert_eq!(
            paths_for_input(&paths, Quoting::Cmd).as_deref(),
            Some(r#""C:\drop\a one.txt" "C:\drop\b two.txt" "#)
        );
    }

    #[test]
    fn refuses_control_characters_without_changing_ordinary_paths() {
        assert!(paths_for_input(&[PathBuf::from("/tmp/bad\nname")], Quoting::Posix).is_none());
        assert!(paths_for_input(&[PathBuf::from("/tmp/good name.txt")], Quoting::Posix).is_some());
    }
}
