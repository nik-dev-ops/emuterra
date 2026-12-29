//! The real connection behind the remote-keys operations: one SSH session with
//! the host's normal resolution, host-key verifier and credentials, the keys
//! of this machine, and the **second connection** that proves a key works.
//!
//! The CLI and the windows both come through [`Connection::open`], so the two
//! cannot disagree about how a host is reached.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::sync_session::SyncSession;
use emuterra_sshcore::{HostKeyVerifier, PasswordSource};

use crate::connect::{connect, connect_exec, ConnectOptions, WindowSize};
use crate::remote_keys::edit::PublicKeyLine;
use crate::remote_keys::group::HostSession;
use crate::remote_keys::lockout::{LockoutContext, SecondConnection};
use crate::remote_keys::remote::RemoteShell;
use crate::remote_keys::{ErrorKind, RemoteKeysError, ServerFileState, Step};

/// A verifier per connect: the policy is the caller's.
pub type VerifierFactory = dyn Fn(&ResolvedHost) -> Arc<dyn HostKeyVerifier> + Send + Sync;

/// A key of this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalKey {
    /// A short name: the file name without `.pub`.
    pub name: String,
    /// `SHA256:...`
    pub fingerprint: String,
    /// The public key line.
    pub public_line: String,
    /// The private key file, when it is on this machine.
    pub private_path: Option<PathBuf>,
}

/// The most `.pub` files looked at.
const MAX_LOCAL_KEYS: usize = 200;

/// The keys of this machine: every `*.pub` in `key_dir`, and the host's
/// identity files (their public half is read or derived). Only fingerprints
/// and public lines are kept; a private key is never read into this value.
pub fn scan_local_keys(key_dir: &Path, identity_files: &[String]) -> Vec<LocalKey> {
    let mut keys: Vec<LocalKey> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(key_dir) {
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "pub") && p.is_file())
            .collect();
        paths.sort();
        for path in paths.into_iter().take(MAX_LOCAL_KEYS) {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Some(line) = text.lines().next() else {
                continue;
            };
            let Ok(key) = PublicKeyLine::parse(line) else {
                continue;
            };
            let private = path.with_extension("");
            keys.push(LocalKey {
                name: private
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                fingerprint: key.fingerprint().to_string(),
                public_line: key.line().to_string(),
                private_path: private.is_file().then_some(private),
            });
        }
    }
    for private in crate::connect::existing_identity_files(identity_files) {
        if keys
            .iter()
            .any(|k| k.private_path.as_deref() == Some(private.as_path()))
        {
            continue;
        }
        let Ok(public) = emuterra_sshcore::keygen::public_key_of(&private) else {
            continue;
        };
        let Some(line) = emuterra_sshcore::authorized_keys::line_of(&public) else {
            continue;
        };
        let Ok(key) = PublicKeyLine::parse(&line) else {
            continue;
        };
        keys.push(LocalKey {
            name: private
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            fingerprint: key.fingerprint().to_string(),
            public_line: key.line().to_string(),
            private_path: Some(private),
        });
    }
    keys
}

/// The fingerprints of the keys of this machine that may have authenticated
/// `session`.
///
/// **Exact** when the connection knows how it authenticated: a key file gives
/// that one key, a password or keyboard-interactive login gives none. When the
/// method is unknown (an agent does not say which identity signed, and a
/// session without a connection says nothing) it falls back to the
/// conservative answer: every key of this machine the host would have tried.
pub fn session_key_candidates(
    session: &SyncSession,
    keys: &[LocalKey],
    identity_files: &[String],
) -> Vec<String> {
    use emuterra_sshcore::AuthMethodUsed;
    match session.link().auth_method() {
        Some(AuthMethodUsed::PublicKeyFile(path)) => {
            let same = |a: &Path, b: &Path| {
                a == b
                    || match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
                        (Ok(a), Ok(b)) => a == b,
                        _ => false,
                    }
            };
            if let Some(key) = keys
                .iter()
                .find(|k| k.private_path.as_deref().is_some_and(|p| same(p, &path)))
            {
                return vec![key.fingerprint.clone()];
            }
        }
        Some(AuthMethodUsed::Password | AuthMethodUsed::KeyboardInteractive) => {
            return Vec::new();
        }
        Some(AuthMethodUsed::PublicKeyAgent) | None => {}
    }
    let used = crate::connect::existing_identity_files(identity_files);
    keys.iter()
        .filter(|k| k.private_path.as_ref().is_some_and(|p| used.contains(p)))
        .map(|k| k.fingerprint.clone())
        .collect()
}

/// Whether [`session_key_candidates`] answers exactly for `session`.
pub fn session_key_is_exact(session: &SyncSession, keys: &[LocalKey]) -> bool {
    use emuterra_sshcore::AuthMethodUsed;
    match session.link().auth_method() {
        Some(AuthMethodUsed::Password | AuthMethodUsed::KeyboardInteractive) => true,
        Some(AuthMethodUsed::PublicKeyFile(path)) => keys
            .iter()
            .any(|k| k.private_path.as_deref().is_some_and(|p| p == path)),
        _ => false,
    }
}

/// Proves a key works by logging in with only that key.
pub struct Prover {
    resolved: ResolvedHost,
    legacy_algorithms: bool,
    verifier: Arc<VerifierFactory>,
    keys: Vec<LocalKey>,
}

impl SecondConnection for Prover {
    fn verify(&mut self, fingerprint: &str) -> Result<(), String> {
        let Some(path) = self
            .keys
            .iter()
            .find(|k| k.fingerprint == fingerprint)
            .and_then(|k| k.private_path.clone())
        else {
            return Err("the private key is not on this machine".to_string());
        };
        let mut only = self.resolved.clone();
        only.identity_files = vec![path.to_string_lossy().into_owned()];
        only.identities_only = true;
        only.pubkey_auth = true;
        only.auth = emuterra_sshconf::AuthPolicy::KeyOnly;
        match connect(
            &only,
            WindowSize::default(),
            Box::new(emuterra_sshcore::NoPassword),
            (self.verifier)(&only),
            None,
            ConnectOptions {
                legacy_algorithms: self.legacy_algorithms,
                ..Default::default()
            },
        ) {
            Ok(session) => {
                drop(session);
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    }
}

/// What a connection needs from its caller.
pub struct ConnectInput {
    /// The host, resolved once.
    pub resolved: ResolvedHost,
    /// The credentials of the connection.
    pub passwords: Box<dyn PasswordSource>,
    /// The design: the passphrase source for encrypted keys; `None` means
    /// nobody is asked.
    pub passphrases: Option<Box<dyn emuterra_sshcore::PassphraseSource>>,
    /// The host-key verifier per connect.
    pub verifier: Arc<VerifierFactory>,
    /// Where this machine's keys are (`~/.ssh`).
    pub key_dir: PathBuf,
    /// Whether the host is offered the legacy algorithms
    /// ([`crate::connect::LegacyRule`]).
    pub legacy_algorithms: bool,
}

/// An open connection to one host.
pub struct Connection {
    session: SyncSession,
    prover: Prover,
    session_candidates: Vec<String>,
    session_exact: bool,
}

impl Connection {
    /// Connects with the host's normal resolution and credentials.
    pub fn open(input: ConnectInput) -> Result<Self, RemoteKeysError> {
        let ConnectInput {
            resolved,
            passwords,
            passphrases,
            verifier,
            key_dir,
            legacy_algorithms,
        } = input;
        let session = connect_exec(
            &resolved,
            passwords,
            verifier(&resolved),
            None,
            ConnectOptions {
                passphrases,
                legacy_algorithms,
                ..Default::default()
            },
        )
        .map_err(|e| {
            RemoteKeysError::new(
                Step::Connect,
                ErrorKind::Connect,
                e.to_string(),
                ServerFileState::Unchanged,
            )
        })?;
        let keys = scan_local_keys(&key_dir, &resolved.identity_files);
        let session_candidates = session_key_candidates(&session, &keys, &resolved.identity_files);
        let session_exact = session_key_is_exact(&session, &keys);
        Ok(Self {
            session,
            prover: Prover {
                resolved,
                legacy_algorithms,
                verifier,
                keys,
            },
            session_candidates,
            session_exact,
        })
    }

    /// Whether the session key is known exactly (not a guess over every
    /// identity the host would have tried).
    pub fn session_key_exact(&self) -> bool {
        self.session_exact
    }

    /// The keys of this machine.
    pub fn local_keys(&self) -> &[LocalKey] {
        &self.prover.keys
    }

    /// The command runner.
    pub fn shell(&mut self) -> &mut dyn RemoteShell {
        &mut self.session
    }

    /// The command runner and the prover, as two borrows.
    pub fn split(&mut self) -> (&mut dyn RemoteShell, &mut dyn SecondConnection) {
        (&mut self.session, &mut self.prover)
    }

    /// The lock-out inputs for an edit of the account this connection is
    /// logged in as (`connected_as_target`) or of another account.
    pub fn lockout_context(
        &self,
        connected_as_target: bool,
        allow_empty: bool,
        keys_elsewhere: Vec<String>,
    ) -> LockoutContext {
        LockoutContext {
            connected_as_target,
            possible_session_keys: self.session_candidates.clone(),
            // Only a key whose private half is here can prove itself.
            local_keys: self
                .prover
                .keys
                .iter()
                .filter(|k| k.private_path.is_some())
                .map(|k| k.fingerprint.clone())
                .collect(),
            keys_elsewhere,
            allow_empty,
        }
    }
}

impl HostSession for Connection {
    fn parts(&mut self) -> (&mut dyn RemoteShell, &mut dyn SecondConnection) {
        self.split()
    }

    fn lockout_context(&self) -> LockoutContext {
        Connection::lockout_context(self, true, false, Vec::new())
    }
}
