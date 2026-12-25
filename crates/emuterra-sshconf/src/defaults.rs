//! The default values. The only place in the code where they live — `resolve`
//! reads them, the documentation is generated from them, and each is reachable
//! through `settings.toml`.

/// The port when `ssh_config` says nothing (`ssh_config(5)`).
pub const DEFAULT_SSH_PORT: u16 = 22;
/// The user when `User` is not given.
///
/// **A placeholder, not a user.** OpenSSH in that case sends the local user name,
/// and this crate **cannot** read it: `TokenCtx::local_user` (`include.rs`) reads
/// `$USER`/`$USERNAME`, which is the *runtime* and not the *account* — under
/// `sudo`, in a container and through `su` it gives a different user than the one
/// who actually logged in. So here stands a word that cannot pass as a user name,
/// and not a name that would be silently wrong.
///
/// Nobody overwrites this in the environment: an earlier comment claimed that
/// "`resolve` overwrites this value, see `resolve::default_user`", and that
/// function does not exist (`grep -rn default_user crates/` → only this row).
/// For `emt show` that is visible as `user default ← default`, where the
/// second "default" means "there is no `User` directive"; the message about the
/// origin (`← …`) is in `crates/emuterra-cli`, not here.
///
/// A known boundary: `ResolvedHost.user` is sent to the engine as "read with this
/// user". For a host without a `User` row that means the engine reports `default`
/// and gets "no such user" instead of asking. The fix requires a decision of the
/// plan, not a local replacement of the constant.
pub const DEFAULT_USER: &str = "default";

/// The user a host gets when no `User` directive names one: **the local user**,
/// as OpenSSH does (`USER`, `LOGNAME`, or `USERNAME` on Windows). Only when
/// none of them is set does it fall back to the [`DEFAULT_USER`] sentinel.
pub fn default_user() -> String {
    ["USER", "LOGNAME", "USERNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()))
        .unwrap_or_else(|| DEFAULT_USER.to_string())
}
/// How many times the password entry is repeated before the connection is
/// broken.
pub const DEFAULT_PASSWORD_PROMPTS: u8 = 3;
/// The default `~/.ssh` location.
pub const DEFAULT_SSH_DIR: &str = "~/.ssh";
/// The name of the fallback directory when the home directory is unknown
/// (`home::fallback_home`).
///
/// It is never created. If it ever appears in a path, that path is by itself the
/// message: "the home was not known", instead of being a silently wrong
/// place.
pub const NO_HOME_DIR_NAME: &str = "emuterra-home-unknown";
/// The depth limit of a recursive `Include`.
pub const MAX_INCLUDE_DEPTH: usize = 5;

/// The safe kex order (RFC 8308 / OpenSSH 9.x practice).
pub const DEFAULT_KEX: &[&str] = &[
    "sntrup761x25519-sha512@openssh.com",
    "curve25519-sha256",
    "curve25519-sha256@libssh.org",
    "ecdh-sha2-nistp256",
    "ecdh-sha2-nistp384",
    "ecdh-sha2-nistp521",
    "diffie-hellman-group-exchange-sha256",
    "diffie-hellman-group16-sha512",
    "diffie-hellman-group18-sha512",
    "diffie-hellman-group14-sha256",
];

pub const DEFAULT_HOST_KEYS: &[&str] = &[
    "ssh-ed25519",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "rsa-sha2-512",
    "rsa-sha2-256",
];

pub const DEFAULT_CIPHERS: &[&str] = &[
    "chacha20-poly1305@openssh.com",
    "aes256-gcm@openssh.com",
    "aes128-gcm@openssh.com",
    "aes256-ctr",
    "aes192-ctr",
    "aes128-ctr",
];

pub const DEFAULT_MACS: &[&str] = &[
    "hmac-sha2-512-etm@openssh.com",
    "hmac-sha2-256-etm@openssh.com",
    "hmac-sha2-512",
    "hmac-sha2-256",
];

/// The directives that **accumulate** instead of being replaced (a
/// first-obtained value must not destroy another `IdentityFile`).
///
/// `GlobalKnownHostsFile` is here for the same reason `UserKnownHostsFile` is: both
/// name **several** files (`ssh_config(5)`.
pub const LIST_DIRECTIVES: &[&str] = &[
    "IdentityFile",
    "UserKnownHostsFile",
    "GlobalKnownHostsFile",
    "CertificateFile",
];

/// The directives that carry an algorithm list and therefore understand the
/// `+`/`-` prefix.
pub const ALGO_DIRECTIVES: &[&str] = &[
    "KexAlgorithms",
    "HostKeyAlgorithms",
    "PubkeyAcceptedAlgorithms",
    "Ciphers",
    "MACs",
];
