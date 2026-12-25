//! The **certificate** fixtures: an authority, a host certificate signed by it,
//! and the variants that have to be refused.
//!
//! They are built **at test time** — a CA key, a host key and
//! `ssh_key::certificate::Builder` — for two reasons. A committed certificate
//! would be a key in the repository, and most of these tests are about the
//! *shape* of a certificate (expired, another host, a user certificate), which
//! a committed file could show only once.
//!
//! Nothing here is a secret and nothing here is on disk: the authority's key
//! lives in memory for the length of one test.

use emuterra_sshcore::test_support::{ed25519_key, public_key_line};
use emuterra_sshcore::{CertType, Certificate, CertificateBuilder, PrivateKey, PublicKey};

/// The nonce the fixture's certificates carry.
///
/// A nonce is a random bitstring that keeps two certificates with the same
/// content from having the same bytes. It is **fixed** here on purpose: the
/// fixture is about the *shape* of a certificate, and a fixed nonce makes the
/// same fixture produce the same bytes every time.
const NONCE: [u8; 16] = [0x5a; 16];

/// An hour, in seconds — how far the fixture's valid certificates reach.
const HOUR: u64 = 3600;

/// A certificate authority: the key that signs, and the key a `known_hosts`
/// file holds for it.
pub struct Authority {
    key: PrivateKey,
}

impl Default for Authority {
    fn default() -> Self {
        Self::new()
    }
}

impl Authority {
    /// A fresh authority, with a fresh key.
    pub fn new() -> Self {
        Self { key: ed25519_key() }
    }

    /// The `@cert-authority` line for `pattern`, in the form a `known_hosts`
    /// file holds it.
    ///
    /// `pattern` is the **host-pattern field** — `host` for port 22 and
    /// `[host]:port` otherwise — because that is what the line says, and a
    /// line that names another port must not cover this one.
    pub fn line(&self, pattern: &str) -> String {
        format!(
            "@cert-authority {pattern} {}",
            public_key_line(&self.key).expect("the authority's public key is written")
        )
    }

    /// The `@revoked` line for this authority's key, in the form a
    /// `known_hosts` file holds it.
    pub fn revoked_line(&self, pattern: &str) -> String {
        format!(
            "@revoked {pattern} {}",
            public_key_line(&self.key).expect("the authority's public key is written")
        )
    }

    /// The authority's public key.
    pub fn public_key(&self) -> PublicKey {
        self.key.public_key().clone()
    }

    /// A **host** certificate for `host`: signed by this authority, valid from
    /// an hour ago until an hour from now, and naming `host` as its only
    /// principal.
    pub fn host_certificate(&self, host: &str) -> Certificate {
        self.certificate(
            CertType::Host,
            vec![host.to_string()],
            now() - HOUR,
            now() + HOUR,
            None,
        )
    }

    /// A **host** certificate for `host` that **expired** an hour ago.
    pub fn expired_certificate(&self, host: &str) -> Certificate {
        self.certificate(
            CertType::Host,
            vec![host.to_string()],
            now() - 2 * HOUR,
            now() - HOUR,
            None,
        )
    }

    /// A **host** certificate that is valid for **another** host.
    pub fn certificate_for_another_host(&self) -> Certificate {
        self.certificate(
            CertType::Host,
            vec!["somewhere.else.example.com".to_string()],
            now() - HOUR,
            now() + HOUR,
            None,
        )
    }

    /// A **user** certificate — it says nothing about any host.
    pub fn user_certificate(&self, host: &str) -> Certificate {
        self.certificate(
            CertType::User,
            vec![host.to_string()],
            now() - HOUR,
            now() + HOUR,
            None,
        )
    }

    /// A **host** certificate for `host` with a **critical option** — the kind
    /// of option a verifier that does not understand has to refuse.
    pub fn certificate_with_critical_option(&self, host: &str) -> Certificate {
        self.certificate(
            CertType::Host,
            vec![host.to_string()],
            now() - HOUR,
            now() + HOUR,
            Some(("force-command", "echo fixture")),
        )
    }

    /// The certificate itself, in the shape the test needs.
    fn certificate(
        &self,
        cert_type: CertType,
        principals: Vec<String>,
        valid_after: u64,
        valid_before: u64,
        critical_option: Option<(&str, &str)>,
    ) -> Certificate {
        // The subject: the key the certificate carries. It is a key of its
        // own, and it is **not** the authority's — that is the whole point of
        // a certificate.
        let subject = ed25519_key();
        let mut builder = CertificateBuilder::new(
            NONCE.to_vec(),
            subject.public_key().clone(),
            valid_after,
            valid_before,
        )
        .expect("the certificate's fields are valid");
        builder
            .cert_type(cert_type)
            .expect("the certificate type is set");
        for principal in principals {
            builder
                .valid_principal(principal)
                .expect("the principal is added");
        }
        if let Some((name, data)) = critical_option {
            builder
                .critical_option(name, data)
                .expect("the critical option is added");
        }
        builder.sign(&self.key).expect("the certificate is signed")
    }
}

/// The current time in Unix seconds — the unit `valid_after` and
/// `valid_before` are in.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}
