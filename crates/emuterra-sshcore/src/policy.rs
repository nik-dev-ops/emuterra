//! The choice of algorithms offered to the server: the safe default (`Modern`)
//! and the `Legacy` profile for old servers.

use std::borrow::Cow;

use russh::cipher;
use russh::kex;
use russh::keys::Algorithm;
use russh::mac;
use russh::Preferred;

/// The algorithm profile that is offered to the server.
///
/// `Modern` is the default and safe one; `Legacy` **adds** the SHA-1 variants
/// (`3des-cbc`, `diffie-hellman-group14-sha1`, `hmac-sha1`, `ssh-rsa`) for
/// servers such as a legacy CentOS 5 host (OpenSSH 4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlgorithmProfile {
    Modern,
    Legacy,
}

/// The list that is sent to the server, in russh types.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub kex: Vec<kex::Name>,
    pub key: Vec<Algorithm>,
    pub cipher: Vec<cipher::Name>,
    pub mac: Vec<mac::Name>,
}

impl Offer {
    /// The algorithm names as strings — for the UI, the dialog and the tests.
    pub fn names(&self) -> OfferNames {
        OfferNames {
            kex: self.kex.iter().map(|n| n.as_ref().to_string()).collect(),
            key: self.key.iter().map(|a| a.as_str().to_string()).collect(),
            cipher: self.cipher.iter().map(|n| n.as_ref().to_string()).collect(),
            mac: self.mac.iter().map(|n| n.as_ref().to_string()).collect(),
        }
    }

    /// The list in the shape that `client::Config` accepts.
    pub fn to_preferred(&self) -> Preferred {
        Preferred {
            kex: Cow::Owned(self.kex.clone()),
            key: Cow::Owned(self.key.clone()),
            cipher: Cow::Owned(self.cipher.clone()),
            mac: Cow::Owned(self.mac.clone()),
            ..Preferred::DEFAULT
        }
    }
}

/// The names from `Offer`, for the display and the tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfferNames {
    pub kex: Vec<String>,
    pub key: Vec<String>,
    pub cipher: Vec<String>,
    pub mac: Vec<String>,
}

impl OfferNames {
    pub fn has_kex(&self, name: &str) -> bool {
        self.kex.iter().any(|n| n == name)
    }

    pub fn has_key(&self, name: &str) -> bool {
        self.key.iter().any(|n| n == name)
    }

    pub fn has_cipher(&self, name: &str) -> bool {
        self.cipher.iter().any(|n| n == name)
    }

    pub fn has_mac(&self, name: &str) -> bool {
        self.mac.iter().any(|n| n == name)
    }

    /// The names by which the profile differs from the safe default — the list
    /// for the warning tooltip.
    pub fn sha1_algorithms(&self) -> Vec<&str> {
        let mut found = Vec::new();
        for (name, listed) in [
            (kex::DH_G14_SHA1.as_ref(), &self.kex),
            (kex::DH_GEX_SHA1.as_ref(), &self.kex),
            (cipher::TRIPLE_DES_CBC.as_ref(), &self.cipher),
            (cipher::AES_128_CBC.as_ref(), &self.cipher),
            (mac::HMAC_SHA1.as_ref(), &self.mac),
            (SHA1_RSA_HOST_KEY.as_str(), &self.key),
        ] {
            if listed.iter().any(|n| n == name) {
                found.push(name);
            }
        }
        found
    }
}

/// The KEX that the legacy profile adds at the end of the default list.
pub const LEGACY_KEX: &[kex::Name] = &[kex::DH_G14_SHA1, kex::DH_GEX_SHA1];

/// The ciphers that the legacy profile adds. `TRIPLE_DES_CBC` exists **only**
/// with the `des` feature of `russh`, so mentioning this constant is a
/// compiler proof that the feature is enabled and not only a row in
/// `Cargo.toml`. Without it such a host would silently stay without the cipher the
/// server offers — a fault the build does not see.
pub const LEGACY_CIPHER: &[cipher::Name] = &[cipher::AES_128_CBC, cipher::TRIPLE_DES_CBC];

/// The MACs that the legacy profile adds.
pub const LEGACY_MAC: &[mac::Name] = &[mac::HMAC_SHA1];

/// The host key that the legacy profile adds.
pub const LEGACY_HOST_KEY: &[Algorithm] = &[Algorithm::Rsa { hash: None }];

/// The KEX that the design places in the safe default profile and that russh's
/// `Preferred::DEFAULT` does not send (its `SAFE_KEX_ORDER` has only ML-KEM,
/// curve25519 and the Diffie-Hellman groups). They are part of the safe base, so
/// `Legacy` offers them too; only `ssh-rsa` is what `Legacy` adds and `Modern`
/// does not.
pub const SAFE_KEX_EXTRA: &[kex::Name] = &[
    kex::ECDH_SHA2_NISTP256,
    kex::ECDH_SHA2_NISTP384,
    kex::ECDH_SHA2_NISTP521,
];

/// The `ext-info-*` and `kex-strict-*` pseudo-algorithms that russh sends at the
/// end of the KEX list; their order is not ours.
pub const KEX_EXTENSIONS: &[kex::Name] = &[
    kex::EXTENSION_SUPPORT_AS_CLIENT,
    kex::EXTENSION_SUPPORT_AS_SERVER,
    kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
    kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER,
];

/// `ssh-rsa`: RSA signed with SHA-1. That is why `Modern` drops it and `Legacy`
/// brings it back — without that difference the legacy profile would change
/// nothing about the host keys and the warning would be false.
pub const SHA1_RSA_HOST_KEY: Algorithm = Algorithm::Rsa { hash: None };

/// Appends everything that is not already offered. The legacy profile **adds**
/// and never replaces.
fn extend_missing<T: Clone + PartialEq>(target: &mut Vec<T>, extra: &[T]) {
    for item in extra {
        if !target.contains(item) {
            target.push(item.clone());
        }
    }
}

impl AlgorithmProfile {
    /// The list that is sent to the server.
    ///
    /// `Legacy` starts from the same safe base and appends the SHA-1 variants
    /// at the end — it never replaces the whole list, because a server that
    /// supports both the new and the old has to get the best it can.
    pub fn offer(self) -> Offer {
        let base = Preferred::DEFAULT;
        let mut offer = Offer {
            kex: base
                .kex
                .iter()
                .copied()
                .filter(|name| !KEX_EXTENSIONS.contains(name))
                .collect(),
            key: base.key.to_vec(),
            cipher: base.cipher.to_vec(),
            mac: base.mac.to_vec(),
        };
        match self {
            Self::Modern => {
                offer.key.retain(|algo| *algo != SHA1_RSA_HOST_KEY);
            }
            Self::Legacy => {
                extend_missing(&mut offer.key, LEGACY_HOST_KEY);
                extend_missing(&mut offer.kex, LEGACY_KEX);
                extend_missing(&mut offer.cipher, LEGACY_CIPHER);
                extend_missing(&mut offer.mac, LEGACY_MAC);
            }
        }
        extend_missing(&mut offer.kex, SAFE_KEX_EXTRA);
        for extension in KEX_EXTENSIONS {
            if base.kex.contains(extension) && !offer.kex.contains(extension) {
                offer.kex.push(*extension);
            }
        }
        offer
    }

    /// The warning that the UI has to show when the profile is legacy. `None`
    /// for `Modern` — there is nothing to warn about.
    pub fn notice(self) -> Option<LegacyNotice> {
        match self {
            Self::Modern => None,
            Self::Legacy => Some(LegacyNotice {
                headline: "legacy algorithms enabled (ssh-rsa/SHA-1)",
                algorithms: LEGACY_ALGORITHM_NAMES,
            }),
        }
    }
}

/// Everything that the legacy profile adds, in the order it is sent. The user
/// sees this list in a tooltip; it is not decorative.
pub const LEGACY_ALGORITHM_NAMES: &[&str] = &[
    "diffie-hellman-group14-sha1",
    "diffie-hellman-group-exchange-sha1",
    "3des-cbc",
    "aes128-cbc",
    "hmac-sha1",
    "ssh-rsa",
];

/// The text that the UI shows next to a session on a legacy server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LegacyNotice {
    /// The headline of the warning (status bar).
    pub headline: &'static str,
    /// Exactly what is included and why (tooltip).
    pub algorithms: &'static [&'static str],
}

impl LegacyNotice {
    /// The rows for the tooltip, ready to be displayed.
    pub fn detail_lines(&self) -> Vec<String> {
        self.algorithms
            .iter()
            .map(|name| format!("+ {name}"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G14_SHA1: &str = "diffie-hellman-group14-sha1";
    const GEX_SHA1: &str = "diffie-hellman-group-exchange-sha1";
    const CURVE: &str = "curve25519-sha256";
    const ECDH: &str = "ecdh-sha2-nistp256";
    const CHACHA: &str = "chacha20-poly1305@openssh.com";
    const TRIPLE_DES: &str = "3des-cbc";
    const AES128_CBC: &str = "aes128-cbc";
    const HMAC_SHA1: &str = "hmac-sha1";
    const HMAC_SHA2_256: &str = "hmac-sha2-256";
    const RSA_SHA2_512: &str = "rsa-sha2-512";
    const SSH_RSA: &str = "ssh-rsa";

    #[test]
    fn modern_offers_nothing_with_sha1() {
        let names = AlgorithmProfile::Modern.offer().names();
        assert!(names.has_kex(CURVE));
        assert!(names.has_kex(ECDH));
        assert!(!names.has_kex(G14_SHA1));
        assert!(!names.has_kex(GEX_SHA1));
        assert!(names.has_cipher(CHACHA));
        assert!(!names.has_cipher(TRIPLE_DES));
        assert!(!names.has_cipher(AES128_CBC));
        assert!(names.has_mac(HMAC_SHA2_256));
        assert!(!names.has_mac(HMAC_SHA1));
        assert!(names.has_key(RSA_SHA2_512));
        assert!(!names.has_key(SSH_RSA));
    }

    #[test]
    fn modern_offers_the_sha1_extensions_but_leaves_them_at_the_end() {
        let offer = AlgorithmProfile::Modern.offer();
        let last_extension = offer
            .kex
            .iter()
            .rposition(|name| KEX_EXTENSIONS.contains(name))
            .expect("russh offers the strict-kex extensions");
        let first_extension = offer
            .kex
            .iter()
            .position(|name| KEX_EXTENSIONS.contains(name))
            .expect("russh offers the strict-kex extensions");
        assert_eq!(
            last_extension,
            offer.kex.len() - 1,
            "the extensions are not at the end"
        );
        assert!(offer.kex[first_extension..]
            .iter()
            .all(|name| KEX_EXTENSIONS.contains(name)));
    }

    #[test]
    fn legacy_adds_everything_that_is_with_sha1() {
        let names = AlgorithmProfile::Legacy.offer().names();
        assert!(names.has_kex(G14_SHA1));
        assert!(names.has_kex(GEX_SHA1));
        assert!(names.has_cipher(TRIPLE_DES));
        assert!(names.has_cipher(AES128_CBC));
        assert!(names.has_mac(HMAC_SHA1));
        assert!(names.has_key(SSH_RSA));
    }

    #[test]
    fn legacy_adds_and_does_not_replace() {
        let modern = AlgorithmProfile::Modern.offer().names();
        let legacy = AlgorithmProfile::Legacy.offer().names();
        for name in &modern.cipher {
            assert!(
                legacy.cipher.contains(name),
                "legacy lost the cipher {name}"
            );
        }
        for name in &modern.kex {
            assert!(legacy.kex.contains(name), "legacy lost the kex {name}");
        }
        for name in &modern.mac {
            assert!(legacy.mac.contains(name), "legacy lost the mac {name}");
        }
        for name in &modern.key {
            assert!(legacy.key.contains(name), "legacy lost the host key {name}");
        }
        assert!(legacy.cipher.len() > modern.cipher.len());
    }

    #[test]
    fn no_algorithm_is_offered_twice() {
        for profile in [AlgorithmProfile::Modern, AlgorithmProfile::Legacy] {
            let names = profile.offer().names();
            for list in [&names.kex, &names.key, &names.cipher, &names.mac] {
                let mut sorted = list.clone();
                sorted.sort();
                sorted.dedup();
                assert_eq!(sorted.len(), list.len(), "a duplicate in {list:?}");
            }
        }
    }

    #[test]
    fn only_legacy_has_a_notice() {
        assert!(AlgorithmProfile::Modern.notice().is_none());
        let notice = AlgorithmProfile::Legacy
            .notice()
            .expect("the legacy profile must have a notice");
        assert!(notice.headline.contains("legacy"));
        let lines = notice.detail_lines();
        assert_eq!(lines.len(), LEGACY_ALGORITHM_NAMES.len());
        assert!(lines.iter().any(|l| l.contains("3des-cbc")));
        assert!(lines.iter().any(|l| l.contains("ssh-rsa")));
    }

    #[test]
    fn the_list_of_sha1_algorithms_matches_the_profile() {
        assert!(AlgorithmProfile::Modern
            .offer()
            .names()
            .sha1_algorithms()
            .is_empty());
        let legacy_names = AlgorithmProfile::Legacy.offer().names();
        let legacy = legacy_names.sha1_algorithms();
        assert_eq!(legacy.len(), LEGACY_ALGORITHM_NAMES.len());
    }

    #[test]
    fn the_list_for_preferred_goes_through_the_russh_conversions() {
        // `Cow::Owned` with our types: this test fails if russh changes
        // `Preferred` into something that cannot be built from `Vec<kex::Name>`.
        let preferred = AlgorithmProfile::Legacy.offer().to_preferred();
        assert_eq!(preferred.cipher.len(), LEGACY_CIPHER.len() + 5);
        assert_eq!(preferred.mac.len(), LEGACY_MAC.len() + 4);
    }
}
