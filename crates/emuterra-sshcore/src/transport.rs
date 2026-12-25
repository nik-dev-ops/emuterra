//! The boundary between `sshcore` and everything else: what a connection is,
//! what has been agreed and who decides whether a host key is accepted.

use std::fmt;

use russh::keys::ssh_key::Certificate;
use russh::keys::PublicKey;

use crate::error::HostKeyRejection;
use crate::policy::AlgorithmProfile;
use crate::secret::BoxFuture;

/// What the server accepted during the negotiation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Negotiated {
    pub kex: String,
    pub host_key: String,
    pub cipher: String,
    pub mac: String,
    pub compression: String,
}

impl Negotiated {
    /// Whether any SHA-1 algorithm was used. The UI shows it in the status bar
    /// next to the legacy profile.
    pub fn uses_sha1(&self) -> bool {
        [
            self.kex.as_str(),
            self.host_key.as_str(),
            self.cipher.as_str(),
            self.mac.as_str(),
        ]
        .iter()
        .any(|name| name.contains("sha1"))
    }

    /// The first negotiated algorithm that is in the **legacy profile's** list
    /// ([`crate::LEGACY_ALGORITHM_NAMES`]), if any.
    ///
    /// The status strip's `legacy` segment is this: one definition of "legacy"
    /// (what the profile adds), asked of what was actually agreed.
    pub fn legacy_algorithm(&self) -> Option<&str> {
        [
            self.kex.as_str(),
            self.host_key.as_str(),
            self.cipher.as_str(),
            self.mac.as_str(),
        ]
        .into_iter()
        .find(|name| crate::policy::LEGACY_ALGORITHM_NAMES.contains(name))
    }
}

/// The host key the server showed, with a fingerprint in the OpenSSH format.
#[derive(Clone, Debug)]
pub struct HostKeyEntry {
    pub algorithm: String,
    pub public_key: PublicKey,
    /// The fingerprint in the format that `ssh-keygen -l` prints: `SHA256:base64`.
    pub fingerprint_sha256: String,
    /// The certificate the server presented, if it presented one.
    ///
    /// `russh` hands the **whole** certificate to the verifier, and the
    /// certificate is not the same thing as the key inside it: a certificate
    /// carries the key that signed it, the principals it is valid for and its
    /// validity window, and a `known_hosts` `@cert-authority` line is about
    /// **those**. Throwing the certificate away and keeping only the inner key
    /// is what made a CA-signed host look unknown every time.
    ///
    /// It is `None` for a plain key, and the whole certificate is carried — not
    /// a summary of it — because the decision is the verifier's and the
    /// verifier must be able to check the signature itself.
    pub certificate: Option<Certificate>,
}

impl HostKeyEntry {
    /// Builds the entry from a public key. The fingerprint is computed through
    /// `ssh_key::Fingerprint`, which is part of russh's `ssh-key` dependency — so
    /// this crate does not need its own `sha2` dependency.
    pub fn new(public_key: PublicKey) -> Self {
        Self::with_certificate(public_key, None)
    }

    /// Builds the entry from a public key and the certificate it arrived in.
    ///
    /// `certificate` is `None` for a plain key: a server that presents a key
    /// presents no certificate, and one that presents a certificate presents
    /// both (the certificate and the key it carries).
    pub fn with_certificate(public_key: PublicKey, certificate: Option<Certificate>) -> Self {
        let fingerprint_sha256 = public_key
            .key_data()
            .fingerprint(russh::keys::HashAlg::Sha256)
            .to_string();
        Self {
            algorithm: public_key.algorithm().as_str().to_string(),
            public_key,
            fingerprint_sha256,
            certificate,
        }
    }

    /// Builds the entry from a **certificate**.
    ///
    /// The entry's key is the key the certificate carries, and the
    /// certificate is kept whole beside it: the key alone says nothing about
    /// who signed it, and the certificate alone says nothing about the key
    /// the server will use.
    pub fn from_certificate(certificate: Certificate) -> Self {
        let public_key = PublicKey::new(certificate.public_key().clone(), "");
        Self::with_certificate(public_key, Some(certificate))
    }
}

/// The context that `HostKeyVerifier` receives besides the key itself.
#[derive(Clone, Copy, Debug)]
pub struct HostKeyContext<'a> {
    pub host: &'a str,
    pub port: u16,
    pub profile: AlgorithmProfile,
}

impl fmt::Display for HostKeyContext<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

/// The decision about a host key. The implementation is given by the core; this
/// crate does not parse `known_hosts` because it must not depend on `sshconf`.
pub trait HostKeyVerifier: Send + Sync {
    fn verify(
        &self,
        context: HostKeyContext<'_>,
        key: &HostKeyEntry,
    ) -> BoxFuture<'_, Result<(), HostKeyRejection>>;

    /// One sentence about the **last** refusal, for the caller that has to show it.
    ///
    /// The verifier that read them can hand them back, and `emuterra-core`'s
    /// `connect` puts them in the error the window shows.
    ///
    /// `None` is the correct answer for a verifier with nothing to add — which
    /// includes both of the ones in this file, and every implementor written before
    /// this method existed.
    fn refusal_detail(&self) -> Option<String> {
        None
    }

    /// Whether this connect accepted a **changed** host key without the person
    /// confirming it (`accept-and-log`).
    ///
    /// OpenSSH disables password and keyboard-interactive authentication when it
    /// continues past a changed key, because the secret would go to a host that
    /// may be a man in the middle. The engine asks this **after** the key was
    /// verified and skips those two methods when it is `true`; public-key
    /// authentication proves possession without disclosing anything.
    fn unconfirmed_key_change(&self) -> bool {
        false
    }
}

/// A verifier that accepts every key.
///
/// It exists so that the tests and the profile with `UserKnownHostsFile
/// /dev/null` have a route to a connection. It is **not** the default: `connect`
/// requires an explicit verifier, so a connection cannot open without somebody
/// having decided.
#[derive(Clone, Copy, Debug, Default)]
pub struct AcceptAnyHostKey;

impl HostKeyVerifier for AcceptAnyHostKey {
    fn verify(
        &self,
        _context: HostKeyContext<'_>,
        _key: &HostKeyEntry,
    ) -> BoxFuture<'_, Result<(), HostKeyRejection>> {
        Box::pin(async { Ok(()) })
    }
}

/// A verifier that rejects everything — for `StrictHostKeyChecking=yes` without
/// confirmation and for the tests that prove a rejection stops the connection
/// before authentication.
#[derive(Clone, Copy, Debug, Default)]
pub struct RejectAllHostKeys;

impl HostKeyVerifier for RejectAllHostKeys {
    fn verify(
        &self,
        _context: HostKeyContext<'_>,
        _key: &HostKeyEntry,
    ) -> BoxFuture<'_, Result<(), HostKeyRejection>> {
        Box::pin(async { Err(HostKeyRejection::Untrusted) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_is_visible_in_the_negotiated_algorithms() {
        let legacy = Negotiated {
            kex: "diffie-hellman-group14-sha1".to_string(),
            host_key: "ssh-rsa".to_string(),
            cipher: "3des-cbc".to_string(),
            mac: "hmac-sha1".to_string(),
            compression: "None".to_string(),
        };
        assert!(legacy.uses_sha1());
        let modern = Negotiated {
            kex: "curve25519-sha256".to_string(),
            host_key: "ssh-ed25519".to_string(),
            cipher: "chacha20-poly1305@openssh.com".to_string(),
            mac: "hmac-sha2-256".to_string(),
            compression: "None".to_string(),
        };
        assert!(!modern.uses_sha1());
        assert_eq!(
            legacy.legacy_algorithm(),
            Some("diffie-hellman-group14-sha1")
        );
        assert_eq!(modern.legacy_algorithm(), None);
    }

    #[tokio::test]
    async fn the_verifier_rejects_before_anything_else_happens() {
        let verifier = RejectAllHostKeys;
        let result = verifier
            .verify(
                HostKeyContext {
                    host: "192.0.2.1",
                    port: 22,
                    profile: AlgorithmProfile::Modern,
                },
                &HostKeyEntry::new(
                    russh::keys::PrivateKey::random(
                        &mut russh::keys::key::safe_rng(),
                        russh::keys::Algorithm::Ed25519,
                    )
                    .expect("a key")
                    .public_key()
                    .clone(),
                ),
            )
            .await;
        assert_eq!(result, Err(HostKeyRejection::Untrusted));
    }

    #[test]
    fn the_fingerprint_is_in_the_openssh_format() {
        let entry = HostKeyEntry::new(
            russh::keys::PrivateKey::random(
                &mut russh::keys::key::safe_rng(),
                russh::keys::Algorithm::Ed25519,
            )
            .expect("a key")
            .public_key()
            .clone(),
        );
        assert!(
            entry.fingerprint_sha256.starts_with("SHA256:")
                && !entry.fingerprint_sha256.ends_with('='),
            "the fingerprint is not in the format ssh-keygen prints: {}",
            entry.fingerprint_sha256
        );
    }

    #[test]
    fn the_context_is_written_as_host_port() {
        let ctx = HostKeyContext {
            host: "10.0.0.1",
            port: 53520,
            profile: AlgorithmProfile::Legacy,
        };
        assert_eq!(ctx.to_string(), "10.0.0.1:53520");
    }
}
