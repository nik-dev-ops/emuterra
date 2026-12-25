//! `sftp.mode`: which protocol reaches the remote side.
//!
//! * `sftp` opens the SFTP subsystem and **never** falls back;
//! * `scp` **never** asks for SFTP;
//! * `auto` opens SFTP and falls back to SCP **only** when the server refused
//!   the subsystem request ([`SftpOpenError::SubsystemRefused`]). Any other
//!   error (a dead driver, a broken handshake, a refused channel) is an error,
//!   not a reason to change protocol.

use crate::sftp::SftpOpenError;

/// The three values of `sftp.mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SftpMode {
    /// SFTP, with SCP when the subsystem is refused.
    #[default]
    Auto,
    /// SFTP only.
    Sftp,
    /// SCP only.
    Scp,
}

impl SftpMode {
    /// The mode a setting value names; a name this build does not know is
    /// `auto` (the schema refuses such a value, a hand-edited file may hold
    /// one).
    pub fn parse(text: &str) -> Self {
        match text.trim() {
            "sftp" => SftpMode::Sftp,
            "scp" => SftpMode::Scp,
            _ => SftpMode::Auto,
        }
    }

    /// The setting's value for it.
    pub fn name(self) -> &'static str {
        match self {
            SftpMode::Auto => "auto",
            SftpMode::Sftp => "sftp",
            SftpMode::Scp => "scp",
        }
    }

    /// The mode in force: the bookmark's pin when it has one, else the
    /// setting.
    pub fn resolve(setting: &str, pin: Option<&str>) -> Self {
        match pin.map(str::trim).filter(|pin| !pin.is_empty()) {
            Some(pin) => SftpMode::parse(pin),
            None => SftpMode::parse(setting),
        }
    }
}

/// What opening the remote side came to.
#[derive(Debug)]
pub enum Way<T> {
    /// The SFTP side, opened.
    Sftp(T),
    /// The SCP side is used; `fell_back` says whether SFTP was asked first
    /// and refused.
    Scp {
        /// `true` when `auto` asked for SFTP and the server refused.
        fell_back: bool,
    },
}

/// Opens the remote side by the mode. `open` asks for the SFTP side and is
/// **not** called in `scp` mode.
pub fn choose<T>(
    mode: SftpMode,
    open: impl FnOnce() -> Result<T, SftpOpenError>,
) -> Result<Way<T>, SftpOpenError> {
    match mode {
        SftpMode::Scp => Ok(Way::Scp { fell_back: false }),
        SftpMode::Sftp => open().map(Way::Sftp),
        SftpMode::Auto => match open() {
            Ok(side) => Ok(Way::Sftp(side)),
            Err(error) if error.is_subsystem_refused() => Ok(Way::Scp { fell_back: true }),
            Err(error) => Err(error),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused() -> SftpOpenError {
        SftpOpenError::SubsystemRefused("no".into())
    }

    #[test]
    fn parse_and_resolve() {
        assert_eq!(SftpMode::parse("scp"), SftpMode::Scp);
        assert_eq!(SftpMode::parse("sftp"), SftpMode::Sftp);
        assert_eq!(SftpMode::parse("whatever"), SftpMode::Auto);
        assert_eq!(SftpMode::resolve("auto", Some("scp")), SftpMode::Scp);
        assert_eq!(SftpMode::resolve("scp", None), SftpMode::Scp);
        assert_eq!(SftpMode::resolve("scp", Some("")), SftpMode::Scp);
    }

    #[test]
    fn scp_never_asks_for_sftp() {
        let mut asked = false;
        let way = choose(SftpMode::Scp, || {
            asked = true;
            Ok(())
        })
        .unwrap();
        assert!(!asked);
        assert!(matches!(way, Way::Scp { fell_back: false }));
    }

    #[test]
    fn auto_falls_back_only_on_a_refused_subsystem() {
        let way = choose::<()>(SftpMode::Auto, || Err(refused())).unwrap();
        assert!(matches!(way, Way::Scp { fell_back: true }));
        let error = choose::<()>(SftpMode::Auto, || {
            Err(SftpOpenError::Channel("the driver has gone".into()))
        })
        .unwrap_err();
        assert!(!error.is_subsystem_refused());
        assert!(matches!(
            choose(SftpMode::Auto, || Ok(1)).unwrap(),
            Way::Sftp(1)
        ));
    }

    #[test]
    fn sftp_never_falls_back() {
        let error = choose::<()>(SftpMode::Sftp, || Err(refused())).unwrap_err();
        assert!(error.is_subsystem_refused());
    }
}
