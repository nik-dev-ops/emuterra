//! The errors of `sshcore`. They never contain a secret — and that is why `Display`
//! is written by hand, not derived from `Debug`.
//!

use std::fmt;

/// Why the server's host key was not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKeyRejection {
    /// The key does not match the recorded one (`known_hosts`).
    Changed,
    /// There is no recorded key and `StrictHostKeyChecking` asks for a confirmation
    /// that the core did not give.
    Untrusted,
    /// `UserKnownHostsFile /dev/null`: the host is not identified at all.
    HostIdentificationDisabled,
    /// The verifier refused without a reason that may be shown.
    Policy,
}

/// The one sentence per rejection.
///
/// It lives here and not only in [`SshError`]'s `Display` because `emuterra-core`
/// reports the same rejection **without** an `SshError` — its
/// `ConnectError::HostKey` carries the enum directly — and two spellings of one
/// message is how a status bar ends up saying two different things about one
/// refusal.
impl fmt::Display for HostKeyRejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Changed => "Host key changed since it was last accepted",
            Self::Untrusted => "Host key is unknown and was not confirmed",
            Self::HostIdentificationDisabled => "Host identification is disabled for this profile",
            Self::Policy => "Host key rejected by the trust policy",
        })
    }
}

/// Which kind of algorithm did not match with the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlgorithmKind {
    Kex,
    HostKey,
    Cipher,
    Mac,
}

impl fmt::Display for AlgorithmKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Kex => "key exchange",
            Self::HostKey => "host key",
            Self::Cipher => "cipher",
            Self::Mac => "MAC",
        };
        f.write_str(text)
    }
}

/// An error of `sshcore`.
#[derive(Debug)]
#[non_exhaustive]
pub enum SshError {
    /// The TCP connection or the version handshake failed; `source` carries the reason without a single secret.
    Connect { detail: String },
    /// The server and the client have no algorithm in common.
    NoCommonAlgorithm {
        kind: AlgorithmKind,
        offered: Vec<String>,
        server: Vec<String>,
    },
    /// The host key was not accepted.
    HostKeyRejected(HostKeyRejection),
    /// The authentication did not succeed after `attempts` attempts.
    AuthFailed {
        attempts: u8,
        methods_left: Vec<String>,
    },
    /// The server refused the password.
    PasswordRefused,
    /// Nobody gave a password (cancelled or the attempts are used up).
    PasswordUnavailable,
    /// The design: a keyboard-interactive exchange was refused by one of
    /// the five protections. The refusal **names itself** — the sentence
    /// says which protection fired and what the number was.
    KbdInt(crate::kbdint::KbdIntRefusal),
    /// Nobody answered the keyboard-interactive exchange.
    KbdIntUnavailable,
    /// All the methods from the plan are exhausted.
    AuthExhausted,
    /// The channel: `channel` is the identifier, `detail` is the reason.
    Channel { channel: u32, detail: String },
    /// The server answered a channel request for the **subsystem** `name`
    /// with `SSH_MSG_CHANNEL_FAILURE`. Its own variant because it is the one
    /// fact the SCP fallback (`sftp.mode = auto`) acts on; every other channel
    /// trouble is not a reason to change protocol.
    SubsystemRefused { channel: u32, name: String },
    /// The server broke the connection.
    Disconnected(String),
    /// The SSH agent is not available or refused to sign.
    Agent(String),
    /// The key on disk could not be read. `path` is the **path**, never the content.
    KeyFile { path: String, detail: String },
    /// The key is encrypted and its passphrase was not given, or was refused.
    ///
    /// Its own variant and not a `KeyFile`: the two send the reader to two
    /// different places. A key that cannot be read is a **file** problem; a
    /// refused passphrase is a **question** that has to be answered again, and
    /// the person needs to know which one they are looking at.
    Passphrase { path: String, detail: String },
    /// The time limit was exceeded.
    Timeout { what: &'static str },
    /// The call could not be sent (the connection was broken).
    Send,
    /// A wrong configuration (unrelated to the network).
    Config(String),
}

impl fmt::Display for SshError {
    /// The messages are in English (what the user reads) and deliberately are not
    /// derived from `Debug`: `Debug` carries both the structure and the values the
    /// UI does not need, while a message has to be one sentence that can be
    /// displayed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect { detail } => write!(f, "Connection failed: {detail}"),
            Self::NoCommonAlgorithm {
                kind,
                offered,
                server,
            } => write!(
                f,
                "No common {kind} algorithm: client offered {}, server offered {}",
                offered.join(", "),
                server.join(", ")
            ),
            Self::HostKeyRejected(reason) => write!(f, "{reason}"),
            Self::AuthFailed {
                attempts,
                methods_left,
            } => {
                if methods_left.is_empty() {
                    write!(f, "Authentication failed after {attempts} attempt(s)")
                } else {
                    write!(
                        f,
                        "Authentication failed after {attempts} attempt(s); server still accepts: {}",
                        methods_left.join(", ")
                    )
                }
            }
            Self::PasswordRefused => f.write_str("Password rejected by the server"),
            Self::PasswordUnavailable => f.write_str("No password was provided for this session"),
            Self::KbdInt(refusal) => write!(f, "Keyboard-interactive refused: {refusal}"),
            Self::KbdIntUnavailable => {
                f.write_str("The keyboard-interactive question was not answered")
            }
            Self::AuthExhausted => f.write_str("All authentication methods were exhausted"),
            Self::Channel { channel, detail } => write!(f, "Channel {channel}: {detail}"),
            Self::SubsystemRefused { channel, name } => {
                write!(
                    f,
                    "Channel {channel}: the server refused the {name} subsystem"
                )
            }
            Self::Disconnected(reason) => write!(f, "Disconnected by the server: {reason}"),
            Self::Agent(detail) => write!(f, "SSH agent error: {detail}"),
            Self::KeyFile { path, detail } => write!(f, "Key file {path}: {detail}"),
            Self::Passphrase { path, detail } => write!(f, "Passphrase for {path}: {detail}"),
            Self::Timeout { what } => write!(f, "Timeout while {what}"),
            Self::Send => f.write_str("Could not send on the connection (it is closing)"),
            Self::Config(detail) => write!(f, "Configuration error: {detail}"),
        }
    }
}

impl std::error::Error for SshError {}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "MARKER-SECRET-123";

    #[test]
    fn the_display_is_english_and_does_not_contain_a_secret() {
        let err = SshError::AuthFailed {
            attempts: 3,
            methods_left: vec!["publickey".to_string()],
        };
        let text = err.to_string();
        assert!(!text.contains(SECRET));
        assert!(
            text.contains("Authentication failed"),
            "the message is not understandable: {text}"
        );
    }

    #[test]
    fn no_variant_carries_an_error_with_text_from_a_secret_field() {
        let err = SshError::KeyFile {
            path: "/home/user/.ssh/id_ed25519".to_string(),
            detail: "decrypt failed".to_string(),
        };
        let text = err.to_string();
        assert!(
            text.contains("id_ed25519"),
            "the path must be visible: {text}"
        );
        assert!(
            text.contains("decrypt failed"),
            "the reason must be visible: {text}"
        );
        assert!(!text.contains("BEGIN OPENSSH PRIVATE KEY"));
    }

    #[test]
    fn no_common_algorithm_names_both_sides() {
        let err = SshError::NoCommonAlgorithm {
            kind: AlgorithmKind::Cipher,
            offered: vec!["chacha20-poly1305@openssh.com".to_string()],
            server: vec!["3des-cbc".to_string()],
        };
        let text = err.to_string();
        assert!(text.contains("chacha20-poly1305@openssh.com"), "{text}");
        assert!(text.contains("3des-cbc"), "{text}");
        assert!(text.contains("cipher"), "{text}");
    }

    #[test]
    fn the_algorithm_kinds_have_english_names() {
        assert_eq!(AlgorithmKind::Kex.to_string(), "key exchange");
        assert_eq!(AlgorithmKind::HostKey.to_string(), "host key");
        assert_eq!(AlgorithmKind::Cipher.to_string(), "cipher");
        assert_eq!(AlgorithmKind::Mac.to_string(), "MAC");
    }

    #[test]
    fn a_password_in_scope_does_not_leak_into_the_error() {
        // The password is alive in the scope while the error is made — the error
        // must not be made in a way that swallows it.
        let _pw = crate::secret::Password::new(SECRET);
        let err = SshError::PasswordRefused;
        assert!(!err.to_string().contains(SECRET));
        assert!(!format!("{err:?}").contains(SECRET));
        assert_eq!(err.to_string(), "Password rejected by the server");
    }
}
