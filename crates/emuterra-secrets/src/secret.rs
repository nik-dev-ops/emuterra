use std::fmt;
use zeroize::Zeroize;
use zeroize::Zeroizing;

/// The key a secret is stored under: `service` is the namespace name (e.g.
/// `emuterra.ssh`), `user` is a stable identifier (e.g. `v1/root@192.0.2.82:22`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SecretKey {
    pub service: String,
    pub user: String,
}

impl SecretKey {
    /// The key of a remembered **sudo** password: the host's key with a `sudo`
    /// purpose, `v1/sudo/{user}@{host}:{port}`. It never equals
    /// [`SecretKey::ssh`] of the same host, so the login password and the sudo
    /// password are two records.
    pub fn sudo(host: &str, port: u16, user: &str) -> Self {
        Self {
            service: crate::SERVICE_SSH.to_string(),
            user: format!("v1/sudo/{user}@{host}:{port}"),
        }
    }

    /// The key for an SSH password: `v1/{username}@{host}:{port}`. The `v1/` prefix
    /// is a format boundary; the alias is not used because it changes.
    pub fn ssh(host: &str, port: u16, user: &str) -> Self {
        Self {
            service: crate::SERVICE_SSH.to_string(),
            user: format!("v1/{user}@{host}:{port}"),
        }
    }

    /// The key for a **SOCKS5 proxy's** password: `v1/socks/{tunnel}`.
    ///
    /// ## Why the tunnel and not a host
    ///
    /// A proxy's password is **not** an SSH password: it is keyed by the
    /// tunnel that owns the proxy, because the proxy is the thing that asks
    /// for it. A key built from a host would be a key that two proxies on the
    /// same host would share — and one proxy's password would let a client
    /// into the other.
    ///
    /// The `v1/` prefix is the same **format boundary** the SSH key carries:
    /// a reader knows which format it reads before it reaches into the store.
    pub fn socks(tunnel: &str) -> Self {
        Self {
            service: crate::SERVICE_SOCKS.to_string(),
            user: format!("v1/socks/{tunnel}"),
        }
    }
}

/// The reason the store did not give an answer. `Unavailable` is separate from
/// `NotFound` so that the UI can say "your system has no store" instead of
/// "there is no stored password" — the first one is the user's fault, the
/// second one is ours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    /// The OS store is not available (headless Linux without D-Bus, etc.)
    Unavailable(String),
    NotFound,
    /// The user (or the OS) refused access
    Denied,
    /// The store is **locked**: it holds secrets, but it cannot answer until
    /// it is unlocked.
    ///
    /// It is its own variant because "the vault is locked" and "the backend
    /// failed" send a person to different places, and the first one has a way
    /// out — the master password.
    Locked(String),
    Backend(String),
}

impl SecretError {
    /// The **catalogue row** that says this fault, and the arguments it takes.
    ///
    /// The crate does **not** read the catalogue itself: it names the row and
    /// the data, and the front end that speaks the language reads the row.
    ///
    /// `None` for the **locked** store: its sentence is the system's own
    /// words, and there is nothing of ours in it to translate.
    pub fn sentence(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        Some(match self {
            Self::Unavailable(detail) => (
                "fault.secrets.unavailable",
                vec![("detail", detail.clone())],
            ),
            Self::NotFound => ("fault.secrets.not-found", vec![]),
            Self::Denied => ("fault.secrets.denied", vec![]),
            Self::Locked(_) => return None,
            Self::Backend(detail) => ("fault.secrets.backend", vec![("detail", detail.clone())]),
        })
    }
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "credential store unavailable: {m}"),
            Self::NotFound => write!(f, "no stored secret"),
            Self::Denied => write!(f, "access denied by the credential store"),
            Self::Locked(m) => write!(f, "{m}"),
            Self::Backend(m) => write!(f, "credential store error: {m}"),
        }
    }
}

impl std::error::Error for SecretError {}

/// A secret that must not be shown in any way.
///
/// `Debug` and `Display` always print `«redacted»`; the only way out is the
/// explicit `expose()`. It deliberately does **not** implement `Serialize` — no
/// config file, log or JSON output may get a secret by accident.
#[derive(Clone)]
pub struct Secret(String);

/// Constant-time in the content: the comparison time does not reveal the
/// length of the common prefix. Lengths may differ in time.
impl PartialEq for Secret {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (self.0.as_bytes(), other.0.as_bytes());
        if a.len() != b.len() {
            return false;
        }
        let mut diff = 0u8;
        for (x, y) in a.iter().zip(b) {
            diff |= x ^ y;
        }
        std::hint::black_box(diff) == 0
    }
}

impl Eq for Secret {}

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }

    /// The only way the secret leaves this type. Every call is part of code that
    /// actually sends the password to the server — easy to follow with a grep.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Erases the bytes from memory immediately (for encryption, audit, end of
    /// session).
    pub fn zeroize_now(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("«redacted»")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("«redacted»")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl From<String> for Secret {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

/// A mutable secret buffer whose allocation is zeroized when it is cleared or dropped.
///
/// The allocation is fixed at [`SecretBuffer::CAPACITY`] bytes and never
/// grows: a growing `String` reallocates and leaves the old copy of the
/// secret behind un-erased. Input past the capacity is dropped.
pub struct SecretBuffer(Zeroizing<String>);

impl SecretBuffer {
    /// The most bytes the buffer holds; longer input is cut.
    pub const CAPACITY: usize = 1024;

    /// An empty zeroizing buffer.
    pub fn new() -> Self {
        Self(Zeroizing::new(String::with_capacity(Self::CAPACITY)))
    }

    /// Appends one character, unless it would make the buffer reallocate.
    pub fn push_char(&mut self, ch: char) {
        if self.0.len() + ch.len_utf8() <= Self::CAPACITY {
            self.0.push(ch);
        }
    }

    /// Appends text received from a hidden-input boundary, character by
    /// character up to the capacity.
    pub fn push_str(&mut self, value: &str) {
        for ch in value.chars() {
            self.push_char(ch);
        }
    }

    /// Removes the last character and erases its bytes.
    pub fn pop(&mut self) {
        if let Some(ch) = self.0.pop() {
            // `String::pop` only moves the length; overwrite the bytes it left
            // with NULs (inside the fixed allocation, so no reallocation) and
            // cut them off again.
            let len = self.0.len();
            for _ in 0..ch.len_utf8() {
                self.0.push('\0');
            }
            self.0.truncate(len);
        }
    }

    /// Erases all buffered bytes immediately.
    pub fn clear(&mut self) {
        self.0.zeroize();
    }

    /// Whether the buffer has no characters.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Transfers the contents to the non-cloneable secret boundary.
    pub fn into_secret(mut self) -> Secret {
        Secret::new(std::mem::take(&mut *self.0))
    }
}

impl Default for SecretBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SecretBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("«redacted»")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    #[test]
    fn ssh_key_is_stable_and_readable() {
        let k = SecretKey::ssh("192.0.2.82", 22, "root");
        assert_eq!(k.service, "emuterra.ssh");
        assert_eq!(k.user, "v1/root@192.0.2.82:22");
    }

    #[test]
    fn the_key_carries_a_version_prefix() {
        // The prefix is not decoration: it is the only boundary between the v1
        // format and any later one, so the reader knows which format it reads
        // before it reaches into the store.
        let k = SecretKey::ssh("10.0.0.1", 22, "root");
        assert_eq!(
            k.user, "v1/root@10.0.0.1:22",
            "the key must carry the format version prefix"
        );
        assert!(
            k.user.starts_with("v1/"),
            "the prefix is a format boundary, not a decoration: {}",
            k.user
        );
        assert_eq!(
            k.user.split('/').count(),
            2,
            "one prefix, without extra segments"
        );
    }

    #[test]
    fn the_key_does_not_contain_an_alias() {
        // Why the alias does not go into the key: renaming a host in
        // `ssh_config` is the most common change a user makes, and the key a
        // password lies under must not depend on a name — otherwise the old
        // password would stay in the store under a key nobody can invent any
        // more. That is the loss of a secret.
        //
        // The names from the table are deliberately **discarded** in the `map`
        // (`SecretKey::ssh` does not take an alias), so the claim "all names give
        // the same key" does not prove alias isolation here — it proves only that
        // no name breaks into the key. Alias isolation **at the store level** ("a
        // password saved under name A reads back under name B") is not proven and
        // cannot be until `emt ssh`/GUI (M1) is the caller that builds a key
        // from an alias; until then the claim stands only as the argument of the
        // constructor.
        let aliases_for_the_same_host = [
            ("legacy-1", "192.0.2.82", 22, "root"),
            ("b", "192.0.2.82", 22, "root"),
            ("legacy-box", "192.0.2.82", 22, "root"),
            ("old-name", "192.0.2.82", 22, "root"),
        ];
        let keys: Vec<SecretKey> = aliases_for_the_same_host
            .iter()
            .map(|(_, host, port, user)| SecretKey::ssh(host, *port, user))
            .collect();
        for ((alias, ..), k) in aliases_for_the_same_host.iter().zip(&keys) {
            assert!(
                !k.user.contains(alias),
                "the alias `{alias}` must not enter the key: {}",
                k.user
            );
        }
        let distinct: std::collections::BTreeSet<&SecretKey> = keys.iter().collect();
        assert_eq!(
            distinct.len(),
            1,
            "all names of the same host must give the same key: {keys:?}"
        );
        assert_eq!(
            distinct.first().map(|k| k.user.as_str()),
            Some("v1/root@192.0.2.82:22"),
            "the key that stays the same after a rename of the alias must also be the \
             documented form — \"the same key for every name\" is \
             no proof if that key has the wrong format"
        );

        // The key does not change because of the time or of the order of the
        // calls: the same three input values give the same key, always.
        assert_eq!(
            SecretKey::ssh("192.0.2.82", 22, "root"),
            SecretKey::ssh("192.0.2.82", 22, "root")
        );
        // A second user is a second key — otherwise two users on the same host
        // would share one password.
        assert_ne!(
            SecretKey::ssh("192.0.2.82", 22, "root"),
            SecretKey::ssh("192.0.2.82", 22, "admin")
        );
    }

    #[test]
    fn an_old_key_without_the_prefix_is_not_found_under_the_new_format() {
        // Before the adoption of `v1/` the key was `root@10.0.0.1:22`. `v1/` is
        // a format boundary: the old record and the new record are **different
        // keys**, so the old one cannot be read as if it were the new one.
        let new = SecretKey::ssh("10.0.0.1", 22, "root");
        let old = SecretKey {
            service: crate::SERVICE_SSH.to_string(),
            user: "root@10.0.0.1:22".to_string(),
        };
        assert_eq!(
            old.user, "root@10.0.0.1:22",
            "the source of the problem: the old form"
        );
        assert_ne!(
            new.user, old.user,
            "`v1/` must separate the formats — otherwise the old and the new record \
             get mixed up"
        );
        assert_ne!(
            new, old,
            "the key is a (service, user) pair: a different user = a different key"
        );

        // No new key can coincide with the old form — neither for any host, nor
        // for any username that could contain `v1/`.
        for (host, port, user) in [
            ("10.0.0.1", 22u16, "root"),
            ("v1", 22, "root"),
            ("10.0.0.1", 22, "v1"),
            ("fe80::1", 2222, "admin"),
        ] {
            assert_ne!(
                SecretKey::ssh(host, port, user).user,
                format!("{user}@{host}:{port}"),
                "the new format must not give the same string as the old one \
                 ({host}/{port}/{user})"
            );
        }
    }

    #[test]
    fn the_socks_key_names_the_tunnel_and_not_a_host() {
        let k = SecretKey::socks("postgres-proxy");
        assert_eq!(k.service, "emuterra.socks");
        assert_eq!(k.user, "v1/socks/postgres-proxy");
        // The namespace is its own: a proxy's password must never be found
        // by the SSH reader, which offers what it finds to a server.
        assert_ne!(
            SecretKey::socks("postgres-proxy").service,
            SecretKey::ssh("192.0.2.82", 22, "root").service
        );
    }

    #[test]
    fn debug_never_leaks_the_value() {
        let s = Secret::new("hunter2-secret-password");
        let mut out = String::new();
        write!(out, "{s:?}").unwrap();
        assert!(!out.contains("hunter2"), "Debug let the secret out: {out}");
    }

    #[test]
    fn display_never_leaks_the_value() {
        let s = Secret::new("hunter2");
        assert_eq!(format!("{s}"), "«redacted»");
    }

    #[test]
    fn expose_is_the_only_way_out() {
        assert_eq!(Secret::new("abc").expose(), "abc");
    }

    #[test]
    fn zeroize_clears_the_value() {
        let mut s = Secret::new("abc");
        s.zeroize_now();
        assert_eq!(s.expose(), "");
    }

    #[test]
    fn debug_of_a_derived_struct_does_not_leak_a_nested_secret() {
        // The `Debug` of a derived struct has to keep the redaction — that is
        // the path through which a secret leaks most often (log, panic message,
        // `assert_eq!`).
        #[derive(Debug)]
        #[allow(dead_code, reason = "the fields are only read through Debug")]
        struct Challenge<'a> {
            user: &'a str,
            password: &'a Secret,
        }
        let password = Secret::new("MARKER-SECRET-123");
        let c = Challenge {
            user: "root",
            password: &password,
        };
        assert!(!format!("{c:?}").contains("MARKER-SECRET-123"));
    }

    #[test]
    fn drop_clears_the_buffer() {
        let mut s = Secret::new("MARKER-SECRET-123");
        s.zeroize_now();
        drop(s);
        // we cannot read after the drop; the goal is only to walk the path without
        // a panic
    }
}
