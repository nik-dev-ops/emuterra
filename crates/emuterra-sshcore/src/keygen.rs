//! Generating a key pair, and the date a key's name carries.
//!
//! ## Why the generation is here
//!
//! `ssh-key` is in `Cargo.lock` through `russh`, and `russh` is **not** a
//! dependency of `emuterra-core`. The engine that already speaks the key
//! formats is `emuterra-sshcore`, so the generation is here and
//! `emuterra-core` asks for a key rather than making one.
//!
//! ## The features the generation needs are already on
//!
//! `ssh-key`'s `encryption` feature. **No package enters any closure** for
//! this module.
//!
//! ## The date
//!
//! A key's file name carries the day it was made, and the old key's file name
//! carries the day it was retired. `chrono` is in `Cargo.lock` but in no
//! closure, and it would bring `iana-time-zone` and `num-traits` with it for
//! one date; the arithmetic is therefore written out — about twenty lines, and
//! a test that checks it against dates anybody can look up.

use std::path::{Path, PathBuf};

use crate::authorized_keys;
use crate::PublicKey;

/// The kinds of key a rotation can generate — the values of `ssh.keygen_type`.
///
/// The list is **one** list: the schema's `allowed` names are checked against
/// it by a test (`tests/keygen_names.rs`), because `emuterra-session` must not
/// depend on this crate and the two lists are therefore written out twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KeyType {
    /// Ed25519 — the default, and the one the usual own `ssh-keygen` writes.
    #[default]
    Ed25519,
    /// RSA with 4096 bits.
    Rsa4096,
    /// ECDSA over NIST P-256.
    EcdsaP256,
}

impl KeyType {
    /// The three names the setting accepts, in the order the setting lists them.
    pub const ALL: &'static [&'static str] = &["ed25519", "rsa-4096", "ecdsa-p256"];

    /// The name this type is written as in `settings.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            KeyType::Ed25519 => "ed25519",
            KeyType::Rsa4096 => "rsa-4096",
            KeyType::EcdsaP256 => "ecdsa-p256",
        }
    }

    /// The name → the type. `None` for a name the setting does not accept.
    pub fn parse(name: &str) -> Option<KeyType> {
        match name.trim() {
            "ed25519" => Some(KeyType::Ed25519),
            "rsa-4096" => Some(KeyType::Rsa4096),
            "ecdsa-p256" => Some(KeyType::EcdsaP256),
            _ => None,
        }
    }

    /// The algorithm `ssh-key` generates this type with.
    ///
    /// `ssh-key`'s own default RSA size is 4096 bits, which is the size the
    /// name promises; `rsa-4096` is therefore the same call as "RSA".
    fn algorithm(self) -> russh::keys::Algorithm {
        match self {
            KeyType::Ed25519 => russh::keys::Algorithm::Ed25519,
            KeyType::Rsa4096 => russh::keys::Algorithm::Rsa { hash: None },
            KeyType::EcdsaP256 => russh::keys::Algorithm::Ecdsa {
                curve: russh::keys::EcdsaCurve::NistP256,
            },
        }
    }
}

/// A key pair that was written to disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedKey {
    /// The private key — `0600`, written atomically.
    pub private_path: PathBuf,
    /// The public key beside it.
    pub public_path: PathBuf,
    /// The public key itself.
    pub public_key: PublicKey,
    /// The `authorized_keys` line: `<type> <base64>`.
    pub public_line: String,
    /// The `SHA256:` fingerprint, the form `ssh-keygen -l` prints.
    pub fingerprint_sha256: String,
}

/// Why a key could not be generated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeygenError {
    /// The key could not be generated.
    Generation(String),
    /// The key could not be encrypted with the passphrase.
    Encryption(String),
    /// The key could not be written to disk.
    Write(String),
    /// The public key could not be written in OpenSSH's form.
    NoPublicLine,
}

impl std::fmt::Display for KeygenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeygenError::Generation(detail) => write!(f, "the key cannot be generated: {detail}"),
            KeygenError::Encryption(detail) => {
                write!(
                    f,
                    "the key cannot be encrypted with the passphrase: {detail}"
                )
            }
            KeygenError::Write(detail) => write!(f, "the key cannot be written: {detail}"),
            KeygenError::NoPublicLine => {
                f.write_str("the public key of the generated key cannot be written")
            }
        }
    }
}

impl std::error::Error for KeygenError {}

/// A key pair that has been **made** and not yet written.
///
/// ## Why the generation and the writing are two steps
///
/// Because the generation is the **slow** half — an RSA-4096 key takes
/// seconds — and the writing is the half that must not happen when the
/// person says no. A caller that has to be able to **stop** between the two
/// needs them apart: [`make`] is the slow half and [`write_made`] is the one
/// that puts bytes on the disk.
#[derive(Clone, PartialEq, Eq)]
pub struct MadeKey {
    /// The private key in OpenSSH's form — the PEM the file holds. Zeroized
    /// when the value is dropped, and never printed by `Debug`.
    pub pem: zeroize::Zeroizing<String>,
    /// The `authorized_keys` line: `<type> <base64>`.
    pub public_line: String,
    /// The `SHA256:` fingerprint, the form `ssh-keygen -l` prints.
    pub fingerprint_sha256: String,
}

impl std::fmt::Debug for MadeKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MadeKey")
            .field("pem", &"«redacted»")
            .field("public_line", &self.public_line)
            .field("fingerprint_sha256", &self.fingerprint_sha256)
            .finish()
    }
}

/// Generates a key pair and writes it into `dir`.
///
/// The private key is written with `0600` through `emuterra-fsutil`'s atomic
/// write (a temporary file with the PID in its name, `fsync`, `rename`), and
/// the public key beside it as `<stem>.pub`.
///
/// `stem` is the file name **without** an extension: the caller owns the name
/// (the rotation builds `<alias>_<type>_<date>`), because the name is a
/// product decision and not the generator's.
///
/// A `passphrase` of `None` writes the key unencrypted — the OpenSSH default
/// for a key `ssh-keygen` made without `-N`.
pub fn generate(
    dir: &Path,
    stem: &str,
    key_type: KeyType,
    passphrase: Option<&str>,
) -> Result<GeneratedKey, KeygenError> {
    let made = make(key_type, passphrase)?;
    write_made(dir, stem, &made)
}

/// **Makes** a key pair — the slow half, and the one that writes nothing.
///
/// The key is made in memory: the private key in OpenSSH's form, the public
/// line and the fingerprint. Nothing is on the disk until [`write_made`] is
/// called, so a caller that has to be able to stop — a person who pressed
/// *Cancel* — can stop between the two and leave nothing behind.
pub fn make(key_type: KeyType, passphrase: Option<&str>) -> Result<MadeKey, KeygenError> {
    let mut rng = russh::keys::key::safe_rng();
    let mut key = russh::keys::PrivateKey::random(&mut rng, key_type.algorithm())
        .map_err(|e| KeygenError::Generation(e.to_string()))?;
    if let Some(passphrase) = passphrase {
        key = key
            .encrypt(&mut rng, passphrase)
            .map_err(|e| KeygenError::Encryption(e.to_string()))?;
    }
    let pem = key
        .to_openssh(russh::keys::ssh_key::LineEnding::LF)
        .map_err(|e| KeygenError::Generation(e.to_string()))?;
    let public_key = key.public_key().clone();
    let public_line = authorized_keys::line_of(&public_key).ok_or(KeygenError::NoPublicLine)?;
    let fingerprint_sha256 = public_key
        .fingerprint(russh::keys::ssh_key::HashAlg::Sha256)
        .to_string();
    Ok(MadeKey {
        pem: zeroize::Zeroizing::new(pem.to_string()),
        public_line,
        fingerprint_sha256,
    })
}

/// **Writes** a made key pair into `dir` — the fast half.
///
/// The private key is written with `0600` through `emuterra-fsutil`'s atomic
/// write, and the public key beside it as `<stem>.pub` — the same two files
/// [`generate`] writes, and by the same code.
pub fn write_made(dir: &Path, stem: &str, made: &MadeKey) -> Result<GeneratedKey, KeygenError> {
    std::fs::create_dir_all(dir)
        .map_err(|e| KeygenError::Write(format!("{}: {e}", dir.display())))?;
    let private_path = dir.join(stem);
    emuterra_fsutil::write_atomic_detailed(&private_path, made.pem.as_bytes())
        .map_err(|e| KeygenError::Write(e.to_string()))?;

    let public_key = PublicKey::from_openssh(&made.public_line)
        .map_err(|e| KeygenError::Generation(e.to_string()))?;
    let public_path = dir.join(format!("{stem}.pub"));
    emuterra_fsutil::write_atomic_detailed(
        &public_path,
        format!("{}\n", made.public_line).as_bytes(),
    )
    .map_err(|e| KeygenError::Write(e.to_string()))?;

    Ok(GeneratedKey {
        private_path,
        public_path,
        public_key,
        public_line: made.public_line.clone(),
        fingerprint_sha256: made.fingerprint_sha256.clone(),
    })
}

/// The public key of an identity file.
///
/// The `.pub` beside it is read first — it is the unencrypted half and the
/// one every tool writes — and the private key itself is the fallback, for
/// the files that have no `.pub` beside them.
///
/// An **encrypted** private key without a `.pub` beside it cannot be read: the
/// passphrase is not asked for here, because a rotation must not need a
/// passphrase for the key it is about to replace.
pub fn public_key_of(identity: &Path) -> Result<PublicKey, KeygenError> {
    // `<name>.pub` — the name **appended**, not the extension replaced: a key
    // called `id_ed25519.key` has `id_ed25519.key.pub` beside it.
    let mut name = identity.file_name().unwrap_or_default().to_os_string();
    name.push(".pub");
    let public_path = identity.with_file_name(name);
    if public_path.exists() {
        let text = std::fs::read_to_string(&public_path)
            .map_err(|e| KeygenError::Write(format!("{}: {e}", public_path.display())))?;
        return PublicKey::from_openssh(text.trim())
            .map_err(|e| KeygenError::Write(format!("{}: {e}", public_path.display())));
    }
    let text = std::fs::read_to_string(identity)
        .map_err(|e| KeygenError::Write(format!("{}: {e}", identity.display())))?;
    let key = russh::keys::PrivateKey::from_openssh(text.trim())
        .map_err(|e| KeygenError::Write(format!("{}: {e}", identity.display())))?;
    Ok(key.public_key().clone())
}

/// Today's date in UTC, as `YYYY-MM-DD`.
///
/// The name of a generated key and the name a retired key is given both carry
/// it, so a person can see when a key was made and when it was retired by
/// looking at the file names.
pub fn date_stamp() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The civil date of a day count since 1970-01-01.
///
/// Howard Hinnant's `civil_from_days`, which is the arithmetic every calendar
/// does: shift the epoch to 0000-03-01, count the eras of 400 years, and
/// count the days inside one.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097; // [0, 146096]
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_position = (5 * day_of_year + 2) / 153; // [0, 11]
    let day = (day_of_year - (153 * month_position + 2) / 5 + 1) as u32; // [1, 31]
    let month = if month_position < 10 {
        month_position + 3
    } else {
        month_position - 9
    } as u32; // [1, 12]
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_made_key_does_not_print_its_private_key() {
        let made = make(KeyType::Ed25519, None).expect("a key is made");
        let printed = format!("{made:?}");
        assert!(
            !printed.contains(made.pem.as_str()),
            "the PEM is not printed"
        );
        assert!(!printed.contains("BEGIN OPENSSH PRIVATE KEY"), "{printed}");
        assert!(printed.contains("«redacted»"), "{printed}");
        assert!(printed.contains(&made.fingerprint_sha256));
    }

    #[test]
    fn the_epoch_is_the_epoch() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    #[test]
    fn a_leap_day_is_a_leap_day() {
        assert_eq!(civil_from_days(18_321), (2020, 2, 29));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(11_017), (2000, 3, 1));
        // 1900-03-01 — the century that is **not** one, so February had 28
        // days: 1900-02-28 is the day before, and there is no 1900-02-29.
        assert_eq!(civil_from_days(-25_509), (1900, 2, 28));
        assert_eq!(civil_from_days(-25_508), (1900, 3, 1));
        // 2100-03-01 — the same century rule sixty years later.
        assert_eq!(civil_from_days(47_540), (2100, 2, 28));
        assert_eq!(civil_from_days(47_541), (2100, 3, 1));
    }

    #[test]
    fn the_dates_around_the_epoch_are_right() {
        // `date -u -d 1969-12-31 +%s` → -86400, and `0000-01-01` → -61994419200.
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(-719_528), (0, 1, 1));
        // The algorithm's own epoch is 0000-03-01, sixty days later, because
        // the year 0 is a leap year.
        assert_eq!(civil_from_days(-719_468), (0, 3, 1));
    }

    #[test]
    fn the_stamp_has_the_shape_of_a_date() {
        let stamp = date_stamp();
        assert_eq!(stamp.len(), 10, "the stamp is `YYYY-MM-DD`: {stamp}");
        let parts: Vec<&str> = stamp.split('-').collect();
        assert_eq!(parts.len(), 3, "the stamp has three parts: {stamp}");
        assert_eq!(parts[0].len(), 4, "the year has four digits: {stamp}");
        assert!(
            parts[1].parse::<u32>().is_ok(),
            "the month is a number: {stamp}"
        );
        assert!(
            parts[2].parse::<u32>().is_ok(),
            "the day is a number: {stamp}"
        );
    }

    #[test]
    fn the_three_names_are_the_three_names() {
        assert_eq!(KeyType::ALL.len(), 3);
        for name in KeyType::ALL {
            let kind = KeyType::parse(name).expect("the name is one of ours");
            assert_eq!(kind.as_str(), *name);
        }
        assert_eq!(KeyType::parse("dsa"), None);
        assert_eq!(KeyType::default(), KeyType::Ed25519);
    }

    #[test]
    #[cfg(unix)]
    fn a_generated_key_is_written_with_the_owner_permission() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().expect("a temporary directory");
        let key = generate(dir.path(), "id_test", KeyType::Ed25519, None).expect("the key");
        let mode = std::fs::metadata(&key.private_path)
            .expect("the private key")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o600,
            "the private key is the owner's alone: {mode:o}"
        );
        assert!(key.public_path.exists(), "the public key is beside it");
        assert!(key.public_line.starts_with("ssh-ed25519 "));
    }

    #[test]
    fn a_passphrase_makes_the_key_unreadable_without_it() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let key = generate(
            dir.path(),
            "id_locked",
            KeyType::Ed25519,
            Some("a passphrase"),
        )
        .expect("the key");
        let text = std::fs::read_to_string(&key.private_path).expect("the private key");
        // The OpenSSH format has **no** marker word: the header carries the
        // cipher's name and the private half is a ciphertext, so a file that
        // says "ENCRYPTED" is a file in the old PEM format. The claim is
        // therefore checked by asking the key itself.
        let parsed = russh::keys::ssh_key::PrivateKey::from_openssh(text.trim())
            .expect("the key on disk parses");
        assert!(parsed.is_encrypted(), "the key on disk is encrypted");
        assert!(
            parsed.decrypt("the wrong passphrase").is_err(),
            "the key cannot be read with the wrong passphrase"
        );
        let opened = parsed
            .decrypt("a passphrase")
            .expect("the right passphrase opens the key");
        assert!(!opened.is_encrypted(), "the opened key is not encrypted");
        assert!(
            !text.contains("a passphrase"),
            "the passphrase is not in the file"
        );
    }

    #[test]
    fn the_public_key_of_an_identity_is_read_from_the_pub_beside_it() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let key = generate(dir.path(), "id_ed25519", KeyType::Ed25519, None).expect("the key");
        let read = public_key_of(&key.private_path).expect("the public key");
        assert_eq!(read, key.public_key);
    }
}
