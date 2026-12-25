//! Password capture state for a local shell's interactive SSH attempt.

use emuterra_secrets::{Secret, SecretBuffer};
use emuterra_session::tr;

pub const SAVE_OFFER: &str = "typed-ssh-save";
pub const NOT_NOW: &str = "typed-ssh-not-now";
pub const NEVER: &str = "typed-ssh-never";

/// The ceiling of the Windows row scan, in history rows.
///
/// **Why a ceiling at all**: the scan is a bounded fallback after interactive
/// output settles, and a pane whose remote prompt simply never follows an `ssh`
/// must not walk a
/// [`emuterra_termcore::DEFAULT_SCROLLBACK_LINES`]-row history sixty times a
/// second. **Why this number**: an interactive `ssh` login is the command's echo,
/// `ssh.exe`'s own three lines, the server's banner and its last-login line —
/// tens of rows on a host that prints a lot. Four hundred rows is an order of
/// magnitude past the longest login anybody has, and it is a few hundred row
/// reads, which is what the frame can afford.
pub const WINDOWS_COMMAND_SCAN_ROWS: usize = 400;

pub(crate) const TYPED_SSH_QUIET_PERIOD: std::time::Duration = std::time::Duration::from_millis(50);

pub(crate) fn typed_ssh_scan_due(
    pending: bool,
    last_output_at: Option<std::time::Instant>,
    now: std::time::Instant,
) -> bool {
    pending
        && last_output_at
            .is_some_and(|last| now.saturating_duration_since(last) >= TYPED_SSH_QUIET_PERIOD)
}

/// The three-answer popup for one successfully used local SSH command.
pub fn offer_modal(host: &str, captured_password: bool) -> crate::modal::Modal {
    use crate::modal::{Modal, ModalButton, ModalRow};

    Modal::new(
        tr!("typed-ssh-offer.title", "host" => host),
        vec![
            ModalRow::Text(if captured_password {
                tr!("typed-ssh-offer.password-explanation")
            } else {
                tr!("typed-ssh-offer.explanation")
            }),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(SAVE_OFFER, tr!("typed-ssh-offer.save")).primary(),
                    ModalButton::new(NOT_NOW, tr!("typed-ssh-offer.not-now")),
                    ModalButton::new(NEVER, tr!("typed-ssh-offer.never")),
                ],
                selected: 0,
            },
        ],
    )
    .with_purpose(crate::modal::ModalPurpose::TypedSshOffer)
}

/// The prompt-detection rules exposed by the local terminal platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapturePlatform {
    Linux,
    Windows,
}

/// A password is buffered only while the local `ssh` process asks for it.
pub struct PasswordCapture {
    platform: CapturePlatform,
    buffer: SecretBuffer,
    active: bool,
    submitted: bool,
    prompt_advanced: bool,
}

impl PasswordCapture {
    pub fn new(platform: CapturePlatform) -> Self {
        Self {
            platform,
            buffer: SecretBuffer::new(),
            active: false,
            submitted: false,
            prompt_advanced: false,
        }
    }

    /// Updates the state from the terminal's last line and the PTY echo flag.
    pub fn observe_prompt(&mut self, line: &str, echo_off: Option<bool>, enabled: bool) -> bool {
        if !enabled || line.to_ascii_lowercase().contains("permission denied") {
            self.discard();
            return false;
        }
        if !ssh_password_prompt(line) {
            if self.submitted {
                self.prompt_advanced = true;
            }
            return false;
        }
        if self.submitted && !self.prompt_advanced {
            // Enter can arrive before the PTY has replaced the prompt on screen.
            // Keep the submitted answer until output advances or auth succeeds.
            return false;
        }
        if self.active {
            return true;
        }
        let can_capture = match self.platform {
            CapturePlatform::Linux => echo_off == Some(true),
            CapturePlatform::Windows => true,
        };
        self.discard();
        self.active = can_capture;
        self.active
    }

    /// Receives terminal input before it is written to the PTY.
    pub fn input(&mut self, bytes: &[u8]) {
        if !self.active {
            return;
        }
        for byte in bytes {
            match byte {
                b'\r' | b'\n' => {
                    self.active = false;
                    self.submitted = true;
                    break;
                }
                0x08 | 0x7f => {
                    self.buffer.pop();
                }
                0x20..=0x7e => self.buffer.push_char(char::from(*byte)),
                _ => {}
            }
        }
    }

    pub fn is_capturing(&self) -> bool {
        self.active
    }

    /// An authentication refusal destroys every previous answer immediately.
    pub fn authentication_failed(&mut self) {
        self.discard();
    }

    /// Keeps the submitted password only after the caller established success.
    pub fn login_succeeded(&mut self) -> Option<Secret> {
        if !self.submitted || self.buffer.is_empty() {
            self.discard();
            return None;
        }
        self.submitted = false;
        self.prompt_advanced = false;
        Some(std::mem::take(&mut self.buffer).into_secret())
    }

    fn discard(&mut self) {
        self.buffer.clear();
        self.active = false;
        self.submitted = false;
        self.prompt_advanced = false;
    }
}

/// A submitted answer **and the target of the attempt whose prompt took it**.
///
/// The window holds one of these while the save offer waits for the person, and
/// the answer now outlives the frame it was taken in — so the slot itself must
/// answer "which attempt is this from", or an offer the person never got (blocked
/// by another panel), followed by a second `ssh` that authenticates with a key
/// and never refills the capture, would present and store the **first** host's
/// password as the second host's. The vault keys a credential by `user@host:port`
/// alone, so that triple is the whole of what an answer belongs to: every door
/// that reads the slot — the offer's question and the form's save — asks it
/// first, and an answer that does not belong to the target in front of the person
/// is dropped, never renamed. Pane identity is not part of the binding because
/// the offer and the save are both built from the live `ssh` command of the pane
/// the window reads: the target already names the attempt's credential, and an
/// answer typed at `root@192.0.2.10`'s prompt is that host's password whoever
/// typed it.
#[derive(Debug)]
pub struct CapturedSshPassword {
    /// The answer, in the zeroizing secret it was captured into.
    pub secret: Secret,
    /// The user the attempt named — empty when the command did not name one.
    pub user: String,
    /// The host the attempt dialled, as the command spelled it.
    pub host: String,
    /// The port the attempt dialled, the protocol's default when unset.
    pub port: u16,
}

impl CapturedSshPassword {
    /// Binds the answer to the parsed command of the attempt that produced it.
    pub fn new(secret: Secret, command: &emuterra_session::typed_ssh::ParsedSshCommand) -> Self {
        Self {
            secret,
            user: command.user.clone().unwrap_or_default(),
            host: command.host.clone(),
            port: command
                .port
                .unwrap_or(emuterra_sshconf::defaults::DEFAULT_SSH_PORT),
        }
    }

    /// Whether this answer was typed at **this** target's password prompt.
    ///
    /// The host is a name and case does not change it; the user and the port
    /// are values, and a different value is a different credential.
    pub fn belongs_to(&self, user: &str, host: &str, port: u16) -> bool {
        self.user == user && self.host.eq_ignore_ascii_case(host) && self.port == port
    }
}

pub fn ssh_password_prompt(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let trimmed = lower.trim_end();
    trimmed.ends_with("'s password:")
        || (trimmed.contains("password for ") && trimmed.ends_with(':'))
        || trimmed.ends_with("password:")
        || (trimmed.contains("passphrase for key") && trimmed.ends_with(':'))
}

/// Whether the terminal's cursor row looks like a remote shell prompt after authentication.
pub fn remote_shell_prompt(line: &str) -> bool {
    emuterra_session::typed_ssh::remote_shell_prompt(line)
}

/// Recovers the echoed local `ssh` command from the rows of a ConPTY screen.
///
/// **The Windows route**, and on Windows it is the *only* route that works out of
/// the box: `cmd.exe` and PowerShell print no `OSC 133` shell marks, and the
/// ConPTY child tree is not read (`crates/emuterra-ptyx/src/windows.rs` answers
/// neither `foreground_command_line` nor `echo_is_off`), so the command has to be
/// found in the rows the pane is holding.
///
/// ## The reach, and why it is not a number of screen rows
///
/// The command is **not near the cursor**. A real login is the echoed command,
/// `ssh.exe`'s own two lines, the server's banner and its last-login line, and
/// then the remote prompt. So the walk goes on past the top row of the viewport
/// and into the scrollback, newest first, and stops at the first row that parses.
/// [`WINDOWS_COMMAND_SCAN_ROWS`] is its ceiling, because the walk runs on every
/// frame.
pub fn windows_command_from_grid(grid: &emuterra_termcore::Grid) -> Option<String> {
    // **The rows on the screen**, above the cursor, in the order the screen holds
    // them — the **oldest row first**. The cursor's own row is the offer's success
    // gate and is never a command.
    //
    // The order is the wrapper's contract and it is the whole finding:
    // [`windows_command_from_prompt_rows`] walks its rows `rev()`ed, newest-first,
    // and stops at the first row that parses. Reversing **here** as well made the
    // scan walk the viewport **oldest-first**, and a pane that had held an earlier
    // `ssh` — the ordinary shape of a session in which somebody tried one host,
    // left it, and typed another — offered the **stale** command's host while the
    // one that had just logged in sat below it. The history walk below is
    // newest-first because it uses `iter_rev_from` directly; the viewport is
    // newest-first because the helper reverses it. One rule, one reversal.
    windows_command_from_grid_since(grid, None)
}

/// Finds an SSH command among rows at or after the last position already
/// checked. The position is an absolute row count across scrollback and the
/// visible grid; including the previous cursor row catches a command that was
/// just moved into history by the output being processed.
pub fn windows_command_from_grid_since(
    grid: &emuterra_termcore::Grid,
    last_scanned_position: Option<usize>,
) -> Option<String> {
    let history = grid.scrollback();
    let history_len = history.len();
    let cursor_row = usize::from(grid.cursor().row);
    let end = history_len.saturating_add(cursor_row);
    let start = last_scanned_position
        .filter(|position| *position <= end)
        // The cursor can advance through the shell's prompt and command row
        // before output updates the grid. Keep a two-row overlap so an echoed
        // command that has just moved into scrollback is included.
        .map(|position| position.saturating_sub(2))
        .unwrap_or_else(|| end.saturating_sub(WINDOWS_COMMAND_SCAN_ROWS))
        .max(end.saturating_sub(WINDOWS_COMMAND_SCAN_ROWS));

    // The viewport is already in memory. Check only the rows between the last
    // cursor position and the current one, newest first.
    let viewport_start = start.saturating_sub(history_len);
    let viewport_rows = (viewport_start..=cursor_row)
        .map(|row| grid.viewport_row_text(row as u16))
        .collect::<Vec<_>>();
    if let Some(found) = windows_command_from_prompt_rows(viewport_rows.iter().map(String::as_str))
    {
        return Some(found);
    }

    // Walk only newly changed history rows. The reverse iterator decodes each
    // compressed block once per pass rather than looking up every row from the
    // beginning of the block index.
    if start < history_len {
        let history_end = end.min(history_len.saturating_sub(1));
        let rows = history_end.saturating_sub(start) + 1;
        let cols = grid.cols();
        for line in history.iter_rev_from(history_end).take(rows) {
            if let Some(found) = command_in_row(&line.text(line.visible(cols))) {
                return Some(found);
            }
        }
    }
    None
}

/// The command a row holds after its **prompt**, or nothing.
///
/// The cut is at the last prompt glyph of the row — the shell's own boundary, and
/// the reason unrelated output cannot become a command. It is found by
/// [`str::char_indices`] and not by an index arithmetic on a byte offset because
/// `❯`, the glyph the popular PowerShell themes print, is **three** bytes: cutting
/// one byte into it is a panic on the frame, over bytes a program wrote.
fn command_in_row(line: &str) -> Option<String> {
    let line = line.trim();
    let (at, glyph) = line
        .char_indices()
        .rev()
        .find(|(_, c)| matches!(c, '>' | '$' | '#' | '❯'))?;
    let candidate = line[at + glyph.len_utf8()..].trim();
    emuterra_session::typed_ssh::parse_typed_ssh(candidate)
        .ok()
        .map(|_| candidate.to_string())
}

/// Recovers an echoed local SSH command from ConPTY rows preceding the
/// authenticated remote prompt. The shell prompt boundary prevents unrelated
/// output from being treated as a command, and the parser rejects password
/// prompt text.
pub(crate) fn windows_command_from_prompt_rows<'a, I>(rows: I) -> Option<String>
where
    I: IntoIterator<Item = &'a str>,
    I::IntoIter: DoubleEndedIterator,
{
    rows.into_iter().rev().find_map(command_in_row)
}

#[cfg(test)]
mod windows_fallback_tests {
    use super::{typed_ssh_scan_due, windows_command_from_prompt_rows};

    /// ConPTY test double: output is the visible screen after SSH reaches its
    /// next prompt. It deliberately carries no process or echo metadata.
    struct FakeConptyTransport {
        rows: Vec<String>,
    }

    impl FakeConptyTransport {
        fn last_command_before_remote_prompt(&self) -> Option<String> {
            windows_command_from_prompt_rows(self.rows.iter().map(String::as_str))
        }
    }

    #[test]
    fn typed_ssh_scan_waits_for_a_quiet_output_window() {
        let started = std::time::Instant::now();
        assert!(!typed_ssh_scan_due(false, None, started));
        assert!(!typed_ssh_scan_due(
            true,
            Some(started),
            started + std::time::Duration::from_millis(49)
        ));
        assert!(typed_ssh_scan_due(
            true,
            Some(started),
            started + std::time::Duration::from_millis(50)
        ));
    }

    #[test]
    fn windows_fallback_uses_the_echoed_command_and_ignores_prompt_text() {
        let conpty = FakeConptyTransport {
            rows: vec![
                "PS C:\\Users\\demo> ssh -J deploy@jump.example:2222 app.example".into(),
                "Enter passphrase for key '/tmp/key':".into(),
                "deploy@app.example:~$".into(),
            ],
        };
        assert_eq!(
            conpty.last_command_before_remote_prompt().as_deref(),
            Some("ssh -J deploy@jump.example:2222 app.example")
        );
    }

    #[test]
    fn windows_fallback_does_not_treat_a_password_prompt_as_a_command() {
        let conpty = FakeConptyTransport {
            rows: vec!["alice@example.com's password:".into()],
        };
        assert!(conpty.last_command_before_remote_prompt().is_none());
    }

    #[test]
    fn windows_fallback_requires_a_shell_prompt_before_the_typed_command() {
        let conpty = FakeConptyTransport {
            rows: vec!["ssh app.example".into()],
        };
        assert!(conpty.last_command_before_remote_prompt().is_none());
    }
}
