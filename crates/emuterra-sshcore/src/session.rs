//! The session channel: PTY, `window-change`, signals, reading and writing.
//!

use crate::config::{Signal, TermMode, WindowSize};
use std::fmt;

/// The identifier of a channel within one connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChannelId(u32);

impl ChannelId {
    /// The channel number as the server sees it.
    pub fn number(self) -> u32 {
        self.0
    }

    /// The constructor is only for the engine: the number comes from the server, not from the caller.
    pub(crate) fn new(number: u32) -> Self {
        Self(number)
    }
}

impl fmt::Display for ChannelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "channel {}", self.0)
    }
}

/// An event from the channel.
///
/// `Debug` is **written by hand** and deliberately does not print the content of
/// `Data`: the output of a remote machine may contain a secret the user entered
/// there (the answer to `sudo`, the printout of a variable holding a password),
/// and `derive(Debug)` would write it into the log as readable text. The length
/// stays visible because it is useful for diagnostics.
#[derive(Clone, PartialEq, Eq)]
pub enum ChannelEvent {
    /// The data from the standard output.
    Data(Vec<u8>),
    /// The data from an extended stream (`stream_id != 0`).
    ExtendedData { stream: u32, data: Vec<u8> },
    /// The server sent EOF: it stopped writing, but the channel stays open.
    Eof,
    /// The server closed the channel.
    Close,
    /// The exit status of a command.
    ExitStatus(u32),
    /// The remote command was **killed by a signal** (RFC 4254 §6.10
    /// `exit-signal`). `name` is the signal without `SIG` (`KILL`, `TERM`),
    /// `message` is the error text the server sent, possibly empty.
    ExitSignal { name: String, message: String },
    /// The server sent a signal or a request for a size change.
    Signal(Signal),
    /// The server decreased our window (`window-change` in the other direction).
    WindowAdjusted(u32),
    /// The server **accepted** a request — the `env` request of the parallel
    /// runner, or the answer to any other request that asked for one.
    ///
    /// ## Why it is not `Eof`
    ///
    /// Because it is not: a server that accepts an `env` request has said
    /// "yes, and the channel goes on". A runner that read it as the end of the
    /// channel would stop reading the output of a command that is still
    /// running.
    RequestAccepted,
    /// The server **refused** a request.
    ///
    /// A refusal is not an error by itself.
    RequestRefused,
}

impl fmt::Debug for ChannelEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Data(data) => write!(f, "Data({} bytes)", data.len()),
            Self::ExtendedData { stream, data } => {
                write!(
                    f,
                    "ExtendedData {{ stream: {stream}, len: {} }}",
                    data.len()
                )
            }
            Self::Eof => f.write_str("Eof"),
            Self::Close => f.write_str("Close"),
            Self::ExitStatus(code) => write!(f, "ExitStatus({code})"),
            Self::ExitSignal { name, .. } => write!(f, "ExitSignal({name})"),
            Self::Signal(signal) => write!(f, "Signal({})", signal.name()),
            Self::WindowAdjusted(size) => write!(f, "WindowAdjusted({size})"),
            Self::RequestAccepted => f.write_str("RequestAccepted"),
            Self::RequestRefused => f.write_str("RequestRefused"),
        }
    }
}

/// The exit status OpenSSH reports for a command killed by the signal `name`
/// (`KILL` becomes 137, `TERM` 143): 128 plus the signal number. A signal this
/// table does not know is 255, the code OpenSSH uses for its own failures.
pub fn exit_code_of_signal(name: &str) -> u32 {
    let name = name.strip_prefix("SIG").unwrap_or(name);
    let number = match name {
        "HUP" => 1,
        "INT" => 2,
        "QUIT" => 3,
        "ILL" => 4,
        "ABRT" => 6,
        "FPE" => 8,
        "KILL" => 9,
        "USR1" => 10,
        "SEGV" => 11,
        "USR2" => 12,
        "PIPE" => 13,
        "ALRM" => 14,
        "TERM" => 15,
        _ => return 255,
    };
    128 + number
}

/// The sentence for a command killed by a signal, as the commands print it.
pub fn describe_exit_signal(name: &str, message: &str) -> String {
    if message.is_empty() {
        format!("remote command killed by signal {name}")
    } else {
        format!("remote command killed by signal {name}: {message}")
    }
}

/// The PTY request: the terminal name, the size and the modes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PtyRequest {
    pub term: String,
    pub size: WindowSize,
    pub modes: Vec<(TermMode, u32)>,
}

impl PtyRequest {
    /// The smallest request a legacy OpenSSH 4.3 server understands.
    pub fn new(term: impl Into<String>, size: WindowSize) -> Self {
        Self {
            term: term.into(),
            size,
            modes: Vec::new(),
        }
    }

    pub fn with_mode(mut self, mode: TermMode, value: u32) -> Self {
        self.modes.push((mode, value));
        self
    }

    /// The four numbers that go into `pty-req` and into `window-change`: `cols`, `rows`,
    /// `width_px`, `height_px`.
    pub fn fields(&self) -> (u32, u32, u32, u32) {
        self.size.pty_fields()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::SshError;

    const SECRET: &str = "MARKER-SECRET-123";

    #[test]
    fn the_pty_request_carries_all_four_fields() {
        let req = PtyRequest::new(
            "xterm-256color",
            WindowSize::new(120, 40).with_pixels(1000, 800),
        );
        assert_eq!(req.fields(), (120, 40, 1000, 800));
    }

    #[test]
    fn without_pixels_the_values_are_zero() {
        let req = PtyRequest::new("xterm", WindowSize::new(80, 24));
        assert_eq!(req.fields(), (80, 24, 0, 0));
    }

    #[test]
    fn a_mode_is_appended_to_the_list() {
        let req = PtyRequest::new("xterm", WindowSize::new(80, 24))
            .with_mode(TermMode::Ispeed, 115200)
            .with_mode(TermMode::Ospeed, 115200);
        assert_eq!(
            req.modes,
            vec![(TermMode::Ispeed, 115200), (TermMode::Ospeed, 115200)]
        );
    }

    #[test]
    fn the_channel_name_is_readable() {
        assert_eq!(ChannelId(3).to_string(), "channel 3");
    }

    #[test]
    fn an_event_does_not_contain_a_secret() {
        let event = ChannelEvent::Data(SECRET.as_bytes().to_vec());
        // The data from the server is not a secret in the sense of a password,
        // but `Debug` has to stay useful without writing readable text into the
        // log.
        let text = format!("{event:?}");
        assert!(
            !text.contains(SECRET),
            "the channel Debug leaks data: {text}"
        );
    }

    #[test]
    fn the_channel_error_carries_the_channel_name() {
        let err = SshError::Channel {
            channel: 7,
            detail: "server refused the pty".to_string(),
        };
        assert!(err.to_string().contains('7'), "{}", err.to_string());
    }
}
