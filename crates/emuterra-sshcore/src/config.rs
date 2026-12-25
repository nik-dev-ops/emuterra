//! The settings of a connection, the window size, the terminal modes and the signals.
//!
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use crate::error::SshError;
use crate::policy::AlgorithmProfile;

/// The largest packet that the SSH protocol allows. It may be smaller,
/// never larger.
pub const SSH_PACKET_MAX: u32 = 256 * 1024;

/// The default port from the design.
pub const SSH_PORT: u16 = 22;

/// The size of the terminal in characters and, where needed, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowSize {
    pub cols: u32,
    pub rows: u32,
    /// The width in pixels; `None` means "the known font and DPI give nothing" and
    /// a `0` goes into the packet.
    pub width_px: Option<u32>,
    pub height_px: Option<u32>,
}

impl WindowSize {
    pub fn new(cols: u32, rows: u32) -> Self {
        Self {
            cols,
            rows,
            width_px: None,
            height_px: None,
        }
    }

    pub fn with_pixels(mut self, width_px: u32, height_px: u32) -> Self {
        self.width_px = Some(width_px);
        self.height_px = Some(height_px);
        self
    }

    /// The four numbers for `pty-req` and `window-change`. A `None` in pixels
    /// becomes `0`, because the protocol has no "no data": either the width is
    /// known or it is not.
    pub fn pty_fields(&self) -> (u32, u32, u32, u32) {
        (
            self.cols,
            self.rows,
            self.width_px.unwrap_or(0),
            self.height_px.unwrap_or(0),
        )
    }
}

/// A terminal mode that is sent in `pty-req` (RFC 4254 §8).
///
/// The subset that `emuterra` really sends. The value is read from
/// `settings.toml` through the core; here are only the opcodes and the names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermMode {
    Vintr,
    Vquit,
    Verase,
    Vkill,
    Veof,
    Vstart,
    Vsusp,
    Icrnl,
    Ixon,
    Isig,
    Icanon,
    Echo,
    Echoctl,
    Echoke,
    Iutf8,
    Opost,
    Onlcr,
    Cs8,
    Ispeed,
    Ospeed,
}

impl TermMode {
    /// The opcode from RFC 4254 §8 (the same numbers as in `russh::Pty`).
    pub fn opcode(self) -> u8 {
        match self {
            Self::Vintr => 1,
            Self::Vquit => 2,
            Self::Verase => 3,
            Self::Vkill => 4,
            Self::Veof => 5,
            Self::Vstart => 8,
            Self::Vsusp => 10,
            Self::Icrnl => 36,
            Self::Ixon => 38,
            Self::Isig => 50,
            Self::Icanon => 51,
            Self::Echo => 53,
            Self::Echoctl => 60,
            Self::Echoke => 61,
            Self::Iutf8 => 42,
            Self::Opost => 70,
            Self::Onlcr => 72,
            Self::Cs8 => 91,
            Self::Ispeed => 128,
            Self::Ospeed => 129,
        }
    }

    /// The mode as a russh type, for `request_pty`.
    pub fn to_russh(self) -> russh::Pty {
        use russh::Pty;
        match self {
            Self::Vintr => Pty::VINTR,
            Self::Vquit => Pty::VQUIT,
            Self::Verase => Pty::VERASE,
            Self::Vkill => Pty::VKILL,
            Self::Veof => Pty::VEOF,
            Self::Vstart => Pty::VSTART,
            Self::Vsusp => Pty::VSUSP,
            Self::Icrnl => Pty::ICRNL,
            Self::Ixon => Pty::IXON,
            Self::Isig => Pty::ISIG,
            Self::Icanon => Pty::ICANON,
            Self::Echo => Pty::ECHO,
            Self::Echoctl => Pty::ECHOCTL,
            Self::Echoke => Pty::ECHOKE,
            Self::Iutf8 => Pty::IUTF8,
            Self::Opost => Pty::OPOST,
            Self::Onlcr => Pty::ONLCR,
            Self::Cs8 => Pty::CS8,
            Self::Ispeed => Pty::TTY_OP_ISPEED,
            Self::Ospeed => Pty::TTY_OP_OSPEED,
        }
    }

    /// The opcode as text, for the dialog and the log (it is not a secret).
    pub fn name(self) -> &'static str {
        match self {
            Self::Vintr => "VINTR",
            Self::Vquit => "VQUIT",
            Self::Verase => "VERASE",
            Self::Vkill => "VKILL",
            Self::Veof => "VEOF",
            Self::Vstart => "VSTART",
            Self::Vsusp => "VSUSP",
            Self::Icrnl => "ICRNL",
            Self::Ixon => "IXON",
            Self::Isig => "ISIG",
            Self::Icanon => "ICANON",
            Self::Echo => "ECHO",
            Self::Echoctl => "ECHOCTL",
            Self::Echoke => "ECHOKE",
            Self::Iutf8 => "IUTF8",
            Self::Opost => "OPOST",
            Self::Onlcr => "ONLCR",
            Self::Cs8 => "CS8",
            Self::Ispeed => "TTY_OP_ISPEED",
            Self::Ospeed => "TTY_OP_OSPEED",
        }
    }
}

impl fmt::Display for TermMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A signal that is sent to the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    Interrupt,
    Quit,
    Suspend,
    Terminate,
    Hangup,
    Abort,
    Kill,
    /// A signal outside the RFC 4254 table (OpenSSH `sig N`).
    Custom(String),
}

impl Signal {
    /// The signal as a russh type; the one place that knows the names.
    pub fn to_russh(&self) -> russh::Sig {
        match self {
            Self::Interrupt => russh::Sig::INT,
            Self::Quit => russh::Sig::QUIT,
            Self::Suspend => russh::Sig::Custom("TSTP".to_string()),
            Self::Terminate => russh::Sig::TERM,
            Self::Hangup => russh::Sig::HUP,
            Self::Abort => russh::Sig::ABRT,
            Self::Kill => russh::Sig::KILL,
            Self::Custom(name) => russh::Sig::Custom(name.clone()),
        }
    }

    /// The signal name as SSH sends it (`SIGINT`, `ABRT`, …).
    pub fn name(&self) -> &str {
        match self {
            Self::Interrupt => "INT",
            Self::Quit => "QUIT",
            Self::Suspend => "TSTP",
            Self::Terminate => "TERM",
            Self::Hangup => "HUP",
            Self::Abort => "ABRT",
            Self::Kill => "KILL",
            Self::Custom(name) => name,
        }
    }
}

/// The time limit for a connection. There is no `Default`: the default values
/// live in `emuterra-session/src/defaults/`, so any `Default` here would be a
/// second source of the same value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectLimits {
    pub connect_timeout: Duration,
    pub handshake_timeout: Option<Duration>,
    pub keepalive_interval: Option<Duration>,
    pub keepalive_max: usize,
    pub inactivity_timeout: Option<Duration>,
    /// The initial `window-size` of the channel (flow control, RFC 4254 §5.2).
    pub channel_window: u32,
    pub maximum_packet_size: u32,
}

impl ConnectLimits {
    /// Rejects the values that `russh` must not receive.
    pub fn validate(&self) -> Result<(), SshError> {
        if self.maximum_packet_size == 0 || self.maximum_packet_size > SSH_PACKET_MAX {
            return Err(SshError::Config(format!(
                "maximum_packet_size must be 1..={SSH_PACKET_MAX} bytes (got {})",
                self.maximum_packet_size
            )));
        }
        if self.channel_window == 0 {
            return Err(SshError::Config(
                "channel_window must be greater than zero".to_string(),
            ));
        }
        if self.keepalive_max == 0 {
            return Err(SshError::Config(
                "keepalive_max must be greater than zero".to_string(),
            ));
        }
        Ok(())
    }
}

/// Everything that is needed to open a connection. The caller fills it in from
/// the profile that `emuterra-session` has already resolved; this crate knows
/// nothing about `ssh_config`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectConfig {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub profile: AlgorithmProfile,
    pub compression: bool,
    pub limits: ConnectLimits,
}

impl ConnectConfig {
    /// The check before connecting: nothing opens until the fault has been shown.
    pub fn validate(&self) -> Result<(), SshError> {
        if self.host.trim().is_empty() {
            return Err(SshError::Config("host must not be empty".to_string()));
        }
        if self.user.trim().is_empty() {
            return Err(SshError::Config("user must not be empty".to_string()));
        }
        if self.port == 0 {
            return Err(SshError::Config("port must not be zero".to_string()));
        }
        self.limits.validate()
    }
}

/// The source of the public key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentitySource {
    /// The path to the `IdentityFile`.
    File(PathBuf),
    /// A key from the SSH agent (`SSH_AUTH_SOCK`), without the identity number in advance.
    Agent,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pty_fields_take_the_pixels_when_there_are_them() {
        let size = WindowSize::new(120, 40).with_pixels(960, 640);
        assert_eq!(size.pty_fields(), (120, 40, 960, 640));
    }

    #[test]
    fn the_pty_fields_write_zeros_when_there_are_no_pixels() {
        let size = WindowSize::new(80, 25);
        assert_eq!(size.pty_fields(), (80, 25, 0, 0));
    }

    #[test]
    fn a_fractional_pixel_is_an_empty_zero_and_not_nothing() {
        // A fractional pixel is not a real case, but a zero has to be a zero, not `None`.
        let size = WindowSize::new(1, 1).with_pixels(0, 0);
        assert_eq!(size.pty_fields(), (1, 1, 0, 0));
    }

    #[test]
    fn the_mode_opcodes_match_rfc4254() {
        assert_eq!(TermMode::Vintr.opcode(), 1);
        assert_eq!(TermMode::Veof.opcode(), 5);
        assert_eq!(TermMode::Isig.opcode(), 50);
        assert_eq!(TermMode::Icanon.opcode(), 51);
        assert_eq!(TermMode::Echo.opcode(), 53);
        assert_eq!(TermMode::Iutf8.opcode(), 42);
        assert_eq!(TermMode::Onlcr.opcode(), 72);
        assert_eq!(TermMode::Cs8.opcode(), 91);
        assert_eq!(TermMode::Ispeed.opcode(), 128);
        assert_eq!(TermMode::Ospeed.opcode(), 129);
    }

    #[test]
    fn the_mode_names_are_stable_for_the_ui() {
        assert_eq!(TermMode::Ispeed.to_string(), "TTY_OP_ISPEED");
        assert_eq!(TermMode::Echo.to_string(), "ECHO");
    }

    #[test]
    fn the_signal_names_go_into_the_packet_as_such() {
        assert_eq!(Signal::Interrupt.name(), "INT");
        assert_eq!(Signal::Suspend.name(), "TSTP");
        assert_eq!(Signal::Abort.name(), "ABRT");
        assert_eq!(Signal::Custom("WINCH".to_string()).name(), "WINCH");
    }

    fn limits() -> ConnectLimits {
        ConnectLimits {
            connect_timeout: Duration::from_secs(5),
            handshake_timeout: None,
            keepalive_interval: Some(Duration::from_secs(15)),
            keepalive_max: 3,
            inactivity_timeout: None,
            channel_window: 2_097_152,
            maximum_packet_size: 32_768,
        }
    }

    fn config() -> ConnectConfig {
        ConnectConfig {
            host: "192.0.2.10".to_string(),
            port: SSH_PORT,
            user: "root".to_string(),
            profile: AlgorithmProfile::Modern,
            compression: false,
            limits: limits(),
        }
    }

    #[test]
    fn a_valid_configuration_passes() {
        assert!(config().validate().is_ok());
    }

    #[test]
    fn a_packet_larger_than_rfc4253_is_refused() {
        let mut cfg = config();
        cfg.limits.maximum_packet_size = SSH_PACKET_MAX + 1;
        let err = cfg.validate().expect_err("it must be refused");
        assert!(err.to_string().contains("maximum_packet_size"), "{}", err);
    }

    #[test]
    fn a_packet_exactly_at_the_limit_is_accepted() {
        let mut cfg = config();
        cfg.limits.maximum_packet_size = SSH_PACKET_MAX;
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn an_empty_host_and_a_zero_port_are_refused() {
        let mut cfg = config();
        cfg.host = "  ".to_string();
        assert!(cfg.validate().is_err());
        cfg.host = "192.0.2.10".to_string();
        cfg.port = 0;
        assert!(cfg.validate().is_err());
        cfg.port = 2222;
        cfg.user = String::new();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn a_zero_channel_window_is_refused() {
        let mut cfg = config();
        cfg.limits.channel_window = 0;
        assert!(cfg.validate().is_err());
        cfg.limits.channel_window = 1;
        cfg.limits.keepalive_max = 0;
        assert!(cfg.validate().is_err());
    }
}
