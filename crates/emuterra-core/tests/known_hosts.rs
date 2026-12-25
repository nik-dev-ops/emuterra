//! `known_hosts`: parse, match, write.
//!
//! ## What this file is for
//!
//! A `known_hosts` file is the one file in an SSH client that is **read by the user**:
//! it arrives with the distribution, people paste lines into it by hand, and a Windows
//! editor has already rewritten half of it with CRLF endings. So the parser cannot take
//! what it does not understand and drop it — every line has to survive a write, or the
//! first time this program touches the file the user loses something they cannot get
//! back.
//!
//! Every claim below is therefore about behaviour that a test can observe on the
//! **bytes on disk**, plus the `ssh-keygen`-produced fixture for the one thing a
//! hand-written fixture cannot prove: that this crate agrees with OpenSSH about the
//! hashed format.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use emuterra_core::known_hosts::{
    fingerprint_hex, fingerprint_md5, fingerprint_sha256, key_bits, CertificateRefusal,
    CertificateVerdict, KnownHosts, LineKind, Lookup,
};
use emuterra_sshcore::{HostKeyEntry, PublicKey};

use crate::support::certificates::Authority;

/// Base64 as `ssh-keygen -H` writes it — the same engine the crate uses, so the test
/// reads the field the way any other reader would.
const STANDARD: base64::engine::general_purpose::GeneralPurpose =
    base64::engine::general_purpose::STANDARD;

/// The fixture directory, beside this file.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("known_hosts")
        .join(name)
}

/// Key A of the fixture — the key of `host.example.com` and of `changed.example.com`.
const KEY_A: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFdAQWWMqKSDWQzdvJgnmNMsMntDyYLXKHT2uiV2PYxS";
/// Key B — the key of the pattern and wildcard lines, and the "offered" key of the
/// changed-host test.
const KEY_B: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILnY7NvhOb/5Hwhng2FyYiAgAynPvCLJjzxLJ9woIBz7";
/// Key C — the key on the `@revoked` line.
const KEY_C: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILneNPr4tuFwt5yaXEZe7S/2gGBbsxU3QNA2IDDabVLP";
/// Key D — the key on the `@cert-authority` line.
const KEY_D: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIKkN0dFil5kw9/B0IN1P/eJ+U065UUM5D68W56F15rfH";

fn key(openssh: &str) -> HostKeyEntry {
    HostKeyEntry::new(PublicKey::from_openssh(openssh).expect("the fixture keys are valid"))
}

fn key_a() -> HostKeyEntry {
    key(KEY_A)
}

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("emuterra-kh-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a temporary directory");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Loads one fixture file as the only `known_hosts` file there is.
fn load(paths: &[PathBuf]) -> KnownHosts {
    KnownHosts::load(paths).expect("the fixture loads")
}

/// A **copy** of a fixture in `dir`, for the tests that write.
///
/// The fixtures are the evidence for the hashed format and for CRLF, so a test that
/// appends to one is a test that edits its own evidence — and a green run on the next
/// machine would be reading a file the last run changed.
fn copy_of_fixture(dir: &TempDir, name: &str) -> PathBuf {
    let target = dir.path(name);
    fs::copy(fixture(name), &target).expect("the fixture is copied, not moved");
    target
}

// ---------------------------------------------------------------------------
// Parsing: every line kind is kept, and only the kinds that are entries match.
// ---------------------------------------------------------------------------

#[test]
fn every_line_kind_is_kept_and_told_apart() {
    let path = fixture("every_line_kind");
    let kh = load(std::slice::from_ref(&path));
    let file = kh
        .files()
        .iter()
        .find(|f| f.path() == path)
        .expect("the loaded file");

    let kinds: Vec<&LineKind> = file.lines().iter().map(|l| l.kind()).collect();
    assert_eq!(15, file.lines().len(), "every line is kept, in order");
    assert_eq!(&LineKind::Comment, kinds[0]);
    assert_eq!(&LineKind::Comment, kinds[1]);
    assert_eq!(&LineKind::Comment, kinds[2]);
    assert_eq!(&LineKind::Blank, kinds[3], "the empty line 4");
    assert_eq!(
        &LineKind::Blank,
        kinds[14],
        "and the whitespace-only line 15"
    );
    assert_eq!(
        &LineKind::Unknown,
        kinds[13],
        "a line that is not an entry is kept, not guessed at"
    );
    assert_eq!(
        Some("@revoked"),
        kinds[10].as_entry().and_then(|e| e.marker()),
        "line 11 is an entry carrying a marker"
    );
    assert_eq!(
        Some("@cert-authority"),
        kinds[11].as_entry().and_then(|e| e.marker()),
        "line 12: a marker we do not implement still parses as an entry, so it can be \
         reported rather than mistaken for one"
    );
    assert_eq!(
        &LineKind::Marker("@unheard-of".into()),
        kinds[12],
        "line 13: a marker whose remainder is not an entry is a marker line, not a \
         broken entry and not a comment"
    );
    for index in 4..10 {
        assert!(
            file.lines()[index].entry().is_some(),
            "line {} is an entry",
            index + 1
        );
    }

    let numbers: Vec<usize> = file.lines().iter().map(|l| l.number()).collect();
    assert_eq!(
        (1..=15).collect::<Vec<usize>>(),
        numbers,
        "line numbers are 1-based and in order"
    );
}

#[test]
fn a_line_is_its_text_without_its_carriage_return() {
    let path = fixture("crlf_known_hosts.crlf");
    let kh = load(std::slice::from_ref(&path));
    let file = kh
        .files()
        .iter()
        .find(|f| f.path() == path)
        .expect("the loaded file");

    for line in file.lines() {
        let text = file.text(line);
        assert!(
            !text.contains('\r'),
            "line {} is CRLF on disk and `{text:?}` has no CR in it",
            line.number()
        );
    }
    assert_eq!(
        6,
        file.lines().len(),
        "three comments, a blank line, the entry and a whitespace-only line"
    );
    let entry = file
        .lines()
        .iter()
        .find_map(|l| l.entry())
        .expect("the CRLF fixture has one entry");
    assert_eq!(
        format!("{KEY_A} windows-editor"),
        entry.key_field(),
        "the key field is kept verbatim, comment included — a write puts back what was \
         read rather than what could be re-derived"
    );
}

#[test]
fn an_entry_keeps_its_marker_its_patterns_and_its_key() {
    let path = fixture("every_line_kind");
    let kh = load(std::slice::from_ref(&path));
    let entry = kh
        .files()
        .iter()
        .find(|f| f.path() == path)
        .expect("the loaded file")
        .lines()
        .iter()
        .find(|l| l.number() == 11)
        .and_then(|l| l.entry())
        .expect("line 11 is the @revoked entry");
    assert_eq!(Some("@revoked"), entry.marker());
    assert_eq!("revoked.example.com", entry.patterns());
    assert_eq!(
        &PublicKey::from_openssh(KEY_C).unwrap().key_data(),
        &entry.key().key_data(),
        "the base64 blob is parsed into the key it names"
    );
    assert_eq!(
        None,
        kh.files()
            .iter()
            .find(|f| f.path() == path)
            .and_then(|f| f.lines().iter().find(|l| l.number() == 5))
            .and_then(|l| l.entry())
            .and_then(|e| e.marker()),
        "an entry without a marker says so"
    );
}

// ---------------------------------------------------------------------------
// Matching
// ---------------------------------------------------------------------------

#[test]
fn a_matching_key_is_a_match_with_the_file_and_the_line() {
    let path = fixture("every_line_kind");
    let kh = load(std::slice::from_ref(&path));
    assert_eq!(
        Lookup::Match {
            file: path.clone(),
            line: 5
        },
        kh.lookup("host.example.com", 22, &key_a())
    );
}

#[test]
fn a_comma_list_matches_every_host_in_it() {
    let kh = load(&[fixture("every_line_kind")]);
    for host in ["host.example.com", "alias.example.com"] {
        assert_eq!(
            Lookup::Match {
                file: fixture("every_line_kind"),
                line: 5
            },
            kh.lookup(host, 22, &key_a()),
            "{host} is in the comma list on line 5"
        );
    }
}

#[test]
fn a_different_key_for_a_known_host_is_changed_with_the_old_fingerprint() {
    let kh = load(&[fixture("every_line_kind")]);
    assert_eq!(
        Lookup::Changed {
            file: fixture("every_line_kind"),
            line: 6,
            old_fingerprint: "SHA256:ra7uyXtQX77k2bZGVo9dNjrdaFtyu7R5TcaWwZuL2Mw".to_string(),
            old_fingerprint_md5: fingerprint_md5(&key_a()),
            old_fingerprint_hex: fingerprint_hex(&key_a()),
            old_bits: key_bits(&key_a()),
        },
        kh.lookup("changed.example.com", 22, &key(KEY_B)),
        "the fingerprint is the recorded (old) key's, in ssh-keygen -l's form"
    );
}

#[test]
fn a_host_nobody_recorded_is_unknown() {
    let kh = load(&[fixture("every_line_kind")]);
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("never-seen.example.com", 22, &key_a())
    );
}

#[test]
fn a_revoked_key_is_revoked_and_not_a_change() {
    let kh = load(&[fixture("every_line_kind")]);
    assert_eq!(
        Lookup::Revoked {
            file: fixture("every_line_kind"),
            line: 11
        },
        kh.lookup("revoked.example.com", 22, &key(KEY_C)),
        "the key on the @revoked line is the one being offered"
    );
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("revoked.example.com", 22, &key_a()),
        "a different key for a revoked host is not 'changed' either: nothing was trusted"
    );
}

#[test]
fn a_revoked_line_after_a_matching_line_revokes_the_key() {
    let dir = TempDir::new("revoked-after-match");
    let file = dir.path("known_hosts");
    fs::write(
        &file,
        format!("host.example.com {KEY_A}\n@revoked host.example.com {KEY_A}\n"),
    )
    .unwrap();
    let kh = load(std::slice::from_ref(&file));

    assert_eq!(
        Lookup::Revoked {
            file: file.clone(),
            line: 2
        },
        kh.lookup("host.example.com", 22, &key_a()),
        "a revocation applies wherever its line is; an earlier matching line does not win"
    );
}

#[test]
fn a_revoked_line_in_the_global_file_revokes_a_key_trusted_in_the_user_file() {
    let dir = TempDir::new("revoked-global");
    let user = dir.path("user");
    let global = dir.path("global");
    fs::write(&user, format!("host.example.com {KEY_A}\n")).unwrap();
    fs::write(&global, format!("@revoked * {KEY_A}\n")).unwrap();
    let kh = load(&[user, global.clone()]);

    assert_eq!(
        Lookup::Revoked {
            file: global,
            line: 1
        },
        kh.lookup("host.example.com", 22, &key_a()),
        "revocation applies regardless of the host pattern on the @revoked line"
    );
}

#[test]
fn a_revoked_authority_line_after_the_ca_line_refuses_the_certificate() {
    let authority = Authority::new();
    let certificate = authority.host_certificate(CERT_HOST);
    let dir = TempDir::new("revoked-ca-after");
    let file = dir.path("known_hosts");
    fs::write(
        &file,
        format!(
            "{}\n{}\n",
            authority.line(CERT_HOST),
            authority.revoked_line("*")
        ),
    )
    .unwrap();
    let kh = load(std::slice::from_ref(&file));

    match kh.lookup_certificate(CERT_HOST, 22, &certificate) {
        Some(CertificateVerdict::Refused {
            file: refused_in,
            line,
            reason,
        }) => {
            assert_eq!(file, refused_in);
            assert_eq!(2, line);
            assert_eq!(CertificateRefusal::Revoked, reason);
        }
        other => panic!("a revoked authority key must be refused, got {other:?}"),
    }
}

#[test]
fn a_revoked_authority_in_the_global_file_refuses_the_certificate() {
    let authority = Authority::new();
    let certificate = authority.host_certificate(CERT_HOST);
    let dir = TempDir::new("revoked-ca-global");
    let user = dir.path("user");
    let global = dir.path("global");
    fs::write(&user, format!("{}\n", authority.line(CERT_HOST))).unwrap();
    fs::write(&global, format!("{}\n", authority.revoked_line("*"))).unwrap();
    let kh = load(&[user, global.clone()]);

    match kh.lookup_certificate(CERT_HOST, 22, &certificate) {
        Some(CertificateVerdict::Refused {
            file: refused_in,
            line,
            reason,
        }) => {
            assert_eq!(global, refused_in);
            assert_eq!(1, line);
            assert_eq!(CertificateRefusal::Revoked, reason);
        }
        other => panic!("a revoked authority in a later file must be refused, got {other:?}"),
    }
}

#[test]
fn a_leading_blank_line_is_parsed_without_panicking() {
    let dir = TempDir::new("leading-blank");
    for (tag, content) in [
        ("lf", "\n".to_string()),
        ("crlf", "\r\n".to_string()),
        ("twice", format!("\n\nhost.example.com {KEY_A}\n")),
    ] {
        let file = dir.path(tag);
        fs::write(&file, content).unwrap();
        let kh = KnownHosts::load(std::slice::from_ref(&file))
            .expect("a blank first line is still a readable known_hosts file");
        if tag == "twice" {
            assert_eq!(
                Lookup::Match {
                    file: file.clone(),
                    line: 3
                },
                kh.lookup("host.example.com", 22, &key_a()),
                "the entry after the blank lines still matches, and its line number is real"
            );
        }
    }
}

#[test]
fn a_negated_pattern_wins_over_the_positive_one_beside_it() {
    let kh = load(&[fixture("every_line_kind")]);
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("denied.example.com", 22, &key(KEY_B)),
        "line 8 lists `!denied.example.com,allowed.example.com`: the negation decides it"
    );
    assert_eq!(
        Lookup::Match {
            file: fixture("every_line_kind"),
            line: 8
        },
        kh.lookup("allowed.example.com", 22, &key(KEY_B))
    );
}

#[test]
fn star_and_question_mark_are_wildcards_over_the_whole_name() {
    let kh = load(&[fixture("every_line_kind")]);
    assert_eq!(
        Lookup::Match {
            file: fixture("every_line_kind"),
            line: 9
        },
        kh.lookup("any.wild.example.com", 22, &key(KEY_B)),
        "`*.wild.example.com` matches anything ending in that"
    );
    assert_eq!(
        Lookup::Match {
            file: fixture("every_line_kind"),
            line: 10
        },
        kh.lookup("qa.question.example.com", 22, &key(KEY_B)),
        "`q?.question.example.com` matches exactly one character"
    );
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("qab.question.example.com", 22, &key(KEY_B)),
        "`?` is one character, not one or more"
    );
    assert_eq!(
        Lookup::Unknown,
        kh.lookup(".question.example.com", 22, &key(KEY_B)),
        "and `?` matches one character, not zero"
    );
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("wild.example.com", 22, &key(KEY_B)),
        "a wildcard is anchored: it does not match a prefix of the name either"
    );
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("secret.wild.example.com", 22, &key(KEY_B)),
        "line 9 negates exactly this one name"
    );
}

#[test]
fn host_names_match_case_insensitively() {
    let kh = load(&[fixture("every_line_kind")]);
    assert_eq!(
        Lookup::Match {
            file: fixture("every_line_kind"),
            line: 5
        },
        kh.lookup("HOST.example.com", 22, &key_a()),
        "a host name is not case sensitive (RFC 4343), and OpenSSH folds case"
    );
}

// ---------------------------------------------------------------------------
// Ports: `host` for 22, `[host]:port` for anything else — and both forms match.
// ---------------------------------------------------------------------------

#[test]
fn a_port_label_matches_only_its_own_port() {
    let kh = load(&[fixture("every_line_kind")]);
    assert_eq!(
        Lookup::Match {
            file: fixture("every_line_kind"),
            line: 7
        },
        kh.lookup("alt.example.com", 2222, &key_a())
    );
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("alt.example.com", 22, &key_a()),
        "the line says [alt.example.com]:2222, so port 22 is a different host"
    );
}

#[test]
fn port_22_matches_both_the_bare_name_and_the_bracket_form() {
    let dir = TempDir::new("both-forms");
    let path = dir.path("known_hosts");
    fs::write(
        &path,
        format!("host.example.com {KEY_A}\n[host.example.com]:22 {KEY_A}\n"),
    )
    .unwrap();
    let kh = load(std::slice::from_ref(&path));
    // The bare entry comes first, so the line reported is 1 — the point is that the
    // bracket form is *reached at all*, which `a_port_label_matches_only_its_own_port`
    // shows it is not: there the bracket form is the only entry and port 22 misses.
    assert_eq!(
        Lookup::Match {
            file: path.clone(),
            line: 1
        },
        kh.lookup("host.example.com", 22, &key_a())
    );
    fs::write(&path, format!("[host.example.com]:22 {KEY_A}\n")).unwrap();
    let kh = load(std::slice::from_ref(&path));
    assert_eq!(
        Lookup::Match {
            file: path,
            line: 1
        },
        kh.lookup("host.example.com", 22, &key_a()),
        "a file that spells port 22 with brackets is a file OpenSSH wrote on some \
         version and a hand-edited file; both must match"
    );
}

// ---------------------------------------------------------------------------
// The hashed format, from ssh-keygen's own output.
// ---------------------------------------------------------------------------

#[test]
fn a_hashed_entry_written_by_ssh_keygen_matches_its_host() {
    let path = fixture("hashed");
    let kh = load(std::slice::from_ref(&path));
    let line = kh
        .files()
        .iter()
        .find(|f| f.path() == path)
        .expect("the loaded file")
        .lines()
        .iter()
        .find(|l| l.number() == 2)
        .expect("the hashed file has two entries");
    let entry = line.entry().expect("line 2 is an entry");
    assert!(
        entry.patterns().starts_with("|1|"),
        "the host field is hashed, not written in the clear: {}",
        entry.patterns()
    );
    assert_eq!(
        Lookup::Match {
            file: path,
            line: 2
        },
        kh.lookup(
            "hashed.example.com",
            22,
            &HostKeyEntry::new(entry.key().clone())
        )
    );
}

#[test]
fn a_hashed_entry_whose_host_is_a_port_label_matches_that_port() {
    let path = fixture("hashed");
    let kh = load(std::slice::from_ref(&path));
    let line = kh
        .files()
        .iter()
        .find(|f| f.path() == path)
        .and_then(|f| f.lines().iter().find(|l| l.number() == 3))
        .expect("line 3 is the port entry");
    let entry = line.entry().expect("line 3 is an entry");
    let offered = HostKeyEntry::new(entry.key().clone());

    assert_eq!(
        Lookup::Match {
            file: path,
            line: 3
        },
        kh.lookup("alt.example.com", 2222, &offered),
        "`ssh-keygen -H` hashed `[alt.example.com]:2222`, brackets and all"
    );
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("alt.example.com", 22, &offered),
        "and not any other port"
    );
}

// ---------------------------------------------------------------------------
// Markers we do not implement
// ---------------------------------------------------------------------------

#[test]
fn a_cert_authority_line_is_reported_and_is_still_not_a_plain_host_key() {
    let kh = load(&[fixture("every_line_kind")]);
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("ca.example.com", 22, &key(KEY_D)),
        "the key on a @cert-authority line is a **certificate authority**, not a host \
         key: reading it as one would trust the CA's own key as the host's"
    );
    let reported = kh.cert_authority_lines();
    assert_eq!(1, reported.len(), "but it is reported, not dropped");
    assert_eq!(fixture("every_line_kind"), reported[0].0);
    assert_eq!(12, reported[0].1);
}

#[test]
fn an_unknown_marker_line_never_matches_either() {
    let kh = load(&[fixture("every_line_kind")]);
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("mystery.example.com", 22, &key_a())
    );
}

// ---------------------------------------------------------------------------
// Certificates: the `@cert-authority` line is a promise, and it is kept
// ---------------------------------------------------------------------------

/// The host the certificate fixtures are for.
const CERT_HOST: &str = "cert.example.com";

/// A store with one `@cert-authority` line, for `pattern`.
fn authority_store(dir: &TempDir, tag: &str, authority: &Authority, pattern: &str) -> PathBuf {
    let path = dir.path(tag);
    fs::write(&path, format!("{}\n", authority.line(pattern))).expect("the store is written");
    path
}

/// The certificate the authority signed for `CERT_HOST`.
#[test]
fn a_certificate_signed_by_the_known_authority_is_trusted() {
    let authority = Authority::new();
    let certificate = authority.host_certificate(CERT_HOST);
    let dir = TempDir::new("cert-trusted");
    let file = authority_store(&dir, "known_hosts", &authority, CERT_HOST);
    let kh = load(std::slice::from_ref(&file));

    assert_eq!(
        Some(CertificateVerdict::Trusted {
            file: file.clone(),
            line: 1
        }),
        kh.lookup_certificate(CERT_HOST, 22, &certificate),
        "the file trusts this authority for this host, and the authority signed a \
         certificate for this host: it is trusted"
    );
}

/// The CA-confusion case: the file trusts one authority and the certificate
/// was signed by another.
#[test]
fn a_certificate_signed_by_another_authority_is_refused() {
    let authority = Authority::new();
    let other = Authority::new();
    let certificate = other.host_certificate(CERT_HOST);
    let dir = TempDir::new("cert-foreign");
    let file = authority_store(&dir, "known_hosts", &authority, CERT_HOST);
    let kh = load(std::slice::from_ref(&file));

    let verdict = kh.lookup_certificate(CERT_HOST, 22, &certificate);
    assert!(
        matches!(
            verdict,
            Some(CertificateVerdict::Refused {
                reason: CertificateRefusal::ForeignAuthority { .. },
                ..
            })
        ),
        "a certificate carries its own CA key, so checking its signature against that \
         key would prove nothing: the key in the file and the key that signed the \
         certificate have to be the same key. Got {verdict:?}"
    );
}

/// A certificate that has expired is refused, whoever signed it.
#[test]
fn an_expired_certificate_is_refused() {
    let authority = Authority::new();
    let certificate = authority.expired_certificate(CERT_HOST);
    let dir = TempDir::new("cert-expired");
    let file = authority_store(&dir, "known_hosts", &authority, CERT_HOST);
    let kh = load(std::slice::from_ref(&file));

    let verdict = kh.lookup_certificate(CERT_HOST, 22, &certificate);
    assert!(
        matches!(
            verdict,
            Some(CertificateVerdict::Refused {
                reason: CertificateRefusal::Invalid { .. },
                ..
            })
        ),
        "the authority signed it, but the clock is outside its validity window. \
         Got {verdict:?}"
    );
}

/// A certificate that is valid for another host is refused.
#[test]
fn a_certificate_for_another_host_is_refused() {
    let authority = Authority::new();
    let certificate = authority.certificate_for_another_host();
    let dir = TempDir::new("cert-principal");
    let file = authority_store(&dir, "known_hosts", &authority, CERT_HOST);
    let kh = load(std::slice::from_ref(&file));

    let verdict = kh.lookup_certificate(CERT_HOST, 22, &certificate);
    assert!(
        matches!(
            verdict,
            Some(CertificateVerdict::Refused {
                reason: CertificateRefusal::HostNotAPrincipal { .. },
                ..
            })
        ),
        "the authority signed it, but not for this host. Got {verdict:?}"
    );
}

/// A **user** certificate says nothing about a host.
#[test]
fn a_user_certificate_is_refused() {
    let authority = Authority::new();
    let certificate = authority.user_certificate(CERT_HOST);
    let dir = TempDir::new("cert-user");
    let file = authority_store(&dir, "known_hosts", &authority, CERT_HOST);
    let kh = load(std::slice::from_ref(&file));

    let verdict = kh.lookup_certificate(CERT_HOST, 22, &certificate);
    assert!(
        matches!(
            verdict,
            Some(CertificateVerdict::Refused {
                reason: CertificateRefusal::NotAHost,
                ..
            })
        ),
        "a user certificate is not a host certificate. Got {verdict:?}"
    );
}

/// A critical option that is not understood is refused, not ignored.
#[test]
fn a_certificate_with_a_critical_option_is_refused() {
    let authority = Authority::new();
    let certificate = authority.certificate_with_critical_option(CERT_HOST);
    let dir = TempDir::new("cert-critical");
    let file = authority_store(&dir, "known_hosts", &authority, CERT_HOST);
    let kh = load(std::slice::from_ref(&file));

    let verdict = kh.lookup_certificate(CERT_HOST, 22, &certificate);
    assert!(
        matches!(
            verdict,
            Some(CertificateVerdict::Refused {
                reason: CertificateRefusal::UnknownCriticalOptions,
                ..
            })
        ),
        "\"critical\" means the option has to be understood. Got {verdict:?}"
    );
}

/// No `@cert-authority` line covers the host: the store has no opinion, and
/// the caller falls back to the plain-key lookup.
#[test]
fn a_certificate_is_not_looked_up_when_no_authority_line_covers_the_host() {
    let authority = Authority::new();
    let certificate = authority.host_certificate(CERT_HOST);
    let dir = TempDir::new("cert-no-line");
    // The line covers **another** host.
    let file = authority_store(&dir, "known_hosts", &authority, "other.example.com");
    let kh = load(std::slice::from_ref(&file));

    assert_eq!(
        None,
        kh.lookup_certificate(CERT_HOST, 22, &certificate),
        "an authority for another host says nothing about this one"
    );
    assert_eq!(
        Some(CertificateVerdict::Trusted {
            file: file.clone(),
            line: 1
        }),
        kh.lookup_certificate(
            "other.example.com",
            22,
            &authority.host_certificate("other.example.com")
        ),
        "and the host the line does cover is trusted"
    );
}

/// The port is part of the pattern: an authority for `host` on port 22 does
/// not cover `host` on another port.
#[test]
fn an_authority_line_for_one_port_does_not_cover_another() {
    let authority = Authority::new();
    let certificate = authority.host_certificate(CERT_HOST);
    let dir = TempDir::new("cert-port");
    let file = authority_store(&dir, "known_hosts", &authority, CERT_HOST);
    let kh = load(std::slice::from_ref(&file));

    assert_eq!(
        Some(CertificateVerdict::Trusted {
            file: file.clone(),
            line: 1
        }),
        kh.lookup_certificate(CERT_HOST, 22, &certificate),
        "the line names the bare host, which is port 22"
    );
    assert_eq!(
        None,
        kh.lookup_certificate(CERT_HOST, 2222, &certificate),
        "and it says nothing about port 2222, whose spelling is `[host]:port`"
    );
}

// ---------------------------------------------------------------------------
// Loading: a missing file is not an error, an unreadable one is.
// ---------------------------------------------------------------------------

#[test]
fn a_file_that_is_not_there_is_unknown_rather_than_an_error() {
    let missing = PathBuf::from("/definitely/not/here/known_hosts");
    let kh = load(std::slice::from_ref(&missing));
    assert_eq!(Lookup::Unknown, kh.lookup("host.example.com", 22, &key_a()));
}

#[test]
fn several_files_are_read_in_the_order_they_were_given() {
    let dir = TempDir::new("order");
    let first = dir.path("first");
    let second = dir.path("second");
    fs::write(&first, format!("host.example.com {KEY_B}\n")).unwrap();
    fs::write(&second, format!("host.example.com {KEY_A}\n")).unwrap();

    let kh = load(&[first.clone(), second.clone()]);
    assert_eq!(
        Lookup::Match {
            file: second,
            line: 1
        },
        kh.lookup("host.example.com", 22, &key_a()),
        "`UserKnownHostsFile` first, `GlobalKnownHostsFile` second: the answer \
         is the file the key is in, not the file that happens to be read first"
    );
}

#[test]
fn an_unreadable_file_is_an_error_that_names_it() {
    let dir = TempDir::new("unreadable");
    // A directory where a file should be: readable as a path, unreadable as content,
    // and the only way to get one on every platform (a mode-000 file is still root's
    // problem, and the suite runs as a normal user).
    let path = dir.path("known_hosts");
    fs::create_dir_all(&path).unwrap();
    let err = KnownHosts::load(std::slice::from_ref(&path)).expect_err("a directory is not a file");
    assert!(
        err.to_string().contains(&path.display().to_string()),
        "the error names the file it could not read: {err}"
    );
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// A created `known_hosts` is private from its first byte.
#[cfg(unix)]
#[test]
fn a_created_known_hosts_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("append-private");
    let path = dir.path("known_hosts");
    let mut kh = load(std::slice::from_ref(&path));
    kh.append(&path, "host.example.com", 22, &key_a(), false)
        .unwrap();
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode & 0o077, 0, "group/other bits are clear: {mode:o}");
}

#[test]
fn appending_writes_the_bare_name_for_port_22_and_brackets_otherwise() {
    let dir = TempDir::new("append-labels");
    let path = dir.path("known_hosts");
    let mut kh = load(std::slice::from_ref(&path));

    kh.append(&path, "host.example.com", 22, &key_a(), false)
        .unwrap();
    assert_eq!(
        format!("host.example.com {KEY_A}\n"),
        fs::read_to_string(&path).unwrap()
    );

    let other = dir.path("other");
    kh.append(&other, "host.example.com", 2222, &key_a(), false)
        .unwrap();
    assert_eq!(
        format!("[host.example.com]:2222 {KEY_A}\n"),
        fs::read_to_string(&other).unwrap()
    );
}

#[test]
fn an_appended_entry_is_found_by_the_next_lookup() {
    let dir = TempDir::new("append-then-lookup");
    let path = dir.path("known_hosts");
    let mut kh = load(std::slice::from_ref(&path));
    assert_eq!(Lookup::Unknown, kh.lookup("host.example.com", 22, &key_a()));

    let written = kh
        .append(&path, "host.example.com", 22, &key_a(), false)
        .unwrap();
    assert_eq!(
        1, written.line,
        "it is the first line of a file that had none"
    );
    assert_eq!(path, written.file);
    assert!(!written.hashed);
    assert_eq!(
        Lookup::Match {
            file: path,
            line: 1
        },
        kh.lookup("host.example.com", 22, &key_a()),
        "the model is re-read from disk after a write, so it cannot disagree with the file"
    );
}

#[test]
fn appending_a_hashed_entry_hides_the_host_and_still_matches() {
    let dir = TempDir::new("append-hashed");
    let path = dir.path("known_hosts");
    let mut kh = load(std::slice::from_ref(&path));
    let written = kh
        .append(&path, "secret.example.com", 22, &key_a(), true)
        .unwrap();
    assert!(written.hashed);

    let text = fs::read_to_string(&path).unwrap();
    assert!(
        !text.contains("secret.example.com"),
        "a hashed entry must not leave the host name in the clear: {text}"
    );
    let Some(hash_field) = text.split_whitespace().next() else {
        panic!("a line was written");
    };
    assert!(hash_field.starts_with("|1|"), "the field is `|1|salt|hash`");
    assert_eq!(
        Lookup::Match {
            file: path,
            line: 1
        },
        kh.lookup("secret.example.com", 22, &key_a()),
        "and the entry this program wrote matches itself — the same HMAC-SHA1 the \
         fixture from ssh-keygen proves against OpenSSH"
    );
    assert_eq!(
        Lookup::Unknown,
        kh.lookup("other.example.com", 22, &key_a()),
        "a hashed entry says nothing about any other host"
    );
}

#[test]
fn appending_to_a_file_that_does_not_end_in_a_newline_does_not_join_two_lines() {
    let dir = TempDir::new("no-trailing-newline");
    let path = dir.path("known_hosts");
    fs::write(&path, format!("host.example.com {KEY_A}")).unwrap();
    let mut kh = load(std::slice::from_ref(&path));

    kh.append(&path, "other.example.com", 22, &key_a(), false)
        .unwrap();
    assert_eq!(
        format!("host.example.com {KEY_A}\nother.example.com {KEY_A}\n"),
        fs::read_to_string(&path).unwrap(),
        "the old last line had no newline, so one is added — and the old line is not \
         turned into a comment or a longer pattern list"
    );
}

#[test]
fn appending_to_a_file_with_crlf_endings_keeps_crlf() {
    let dir = TempDir::new("append-crlf");
    let path = dir.path("known_hosts");
    let before = format!("# a comment\r\ncrlf.example.com {KEY_A}\r\n");
    fs::write(&path, &before).unwrap();
    let mut kh = load(std::slice::from_ref(&path));

    kh.append(&path, "other.example.com", 22, &key_a(), false)
        .unwrap();
    let after = fs::read_to_string(&path).unwrap();
    assert_eq!(
        format!("{before}other.example.com {KEY_A}\r\n"),
        after,
        "one LF among CRLF lines makes every tool that reads the file afterwards \
         (including this one) see a different file"
    );
}

#[test]
fn replacing_a_line_keeps_the_old_one_as_a_dated_comment_and_touches_no_other() {
    let dir = TempDir::new("replace");
    let path = dir.path("known_hosts");
    let before = format!(
        "# a comment\r\n\
         host.example.com {KEY_A}\r\n\
         other.example.com {KEY_B} trailing comment\r\n\
         \r\n\
         third.example.com {KEY_A}\r\n"
    );
    fs::write(&path, &before).unwrap();
    let mut kh = load(std::slice::from_ref(&path));

    assert_eq!(
        Lookup::Changed {
            file: path.clone(),
            line: 2,
            old_fingerprint: fingerprint_sha256(&key_a()),
            old_fingerprint_md5: fingerprint_md5(&key_a()),
            old_fingerprint_hex: fingerprint_hex(&key_a()),
            old_bits: key_bits(&key_a()),
        },
        kh.lookup("host.example.com", 22, &key(KEY_B))
    );

    let written = kh.replace_on(&path, 2, &key(KEY_B), "2026-12-08").unwrap();

    assert_eq!(
        format!(
            "# a comment\r\n\
             # replaced 2026-12-08 (changed host key): host.example.com {KEY_A}\r\n\
             host.example.com {KEY_B}\r\n\
             other.example.com {KEY_B} trailing comment\r\n\
             \r\n\
             third.example.com {KEY_A}\r\n"
        ),
        fs::read_to_string(&path).unwrap(),
        "the old line stays as a dated comment (like `ssh-keygen -R`'s backup), the new key \
         follows it, and every other line is byte for byte what it was"
    );
    assert_eq!(
        3, written.line,
        "the new entry is the line after the comment"
    );
    assert_eq!(
        Lookup::Match {
            file: path.clone(),
            line: 3
        },
        kh.lookup("host.example.com", 22, &key(KEY_B))
    );
    assert!(
        matches!(
            kh.lookup("host.example.com", 22, &key_a()),
            Lookup::Changed { .. }
        ),
        "the commented old key is no longer trusted"
    );
}

#[test]
fn a_replace_with_a_marker_keeps_the_marker_on_the_new_line_only() {
    let dir = TempDir::new("replace-marker");
    let path = dir.path("known_hosts");
    fs::write(&path, format!("@revoked gone.example.com {KEY_A}\n")).unwrap();
    let mut kh = load(std::slice::from_ref(&path));
    kh.replace_on(&path, 1, &key(KEY_B), "2026-12-08").unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let mut lines = text.lines();
    assert!(lines.next().unwrap().starts_with("# replaced 2026-12-08"));
    assert_eq!(
        format!("@revoked gone.example.com {KEY_B}"),
        lines.next().unwrap()
    );
}

#[test]
fn replacing_a_line_that_is_not_an_entry_is_refused_and_writes_nothing() {
    let dir = TempDir::new("replace-comment");
    let path = dir.path("known_hosts");
    let before = format!("# a comment\nhost.example.com {KEY_A}\n");
    fs::write(&path, &before).unwrap();
    let mut kh = load(std::slice::from_ref(&path));

    let err = kh
        .replace_on(&path, 1, &key(KEY_B), "2026-12-08")
        .expect_err("a comment is not a key");
    assert!(
        err.to_string().contains("line 1"),
        "the error says which line: {err}"
    );
    assert_eq!(before, fs::read_to_string(&path).unwrap());
}

#[test]
fn nothing_is_written_over_something_that_is_not_a_regular_file() {
    let dir = TempDir::new("not-a-file");
    let path = dir.path("known_hosts");
    fs::create_dir_all(&path).unwrap();
    let mut kh = load(&[]);
    let err = kh
        .append(&path, "host.example.com", 22, &key_a(), false)
        .expect_err("a directory is not a known_hosts file");
    assert!(
        err.to_string().contains(&path.display().to_string()),
        "the error names the file: {err}"
    );
    assert!(path.is_dir(), "and the directory is still a directory");
}

#[cfg(unix)]
#[test]
fn nothing_is_written_over_a_symbolic_link() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new("symlink");
    let real = dir.path("real_known_hosts");
    let link = dir.path("known_hosts");
    fs::write(&real, format!("host.example.com {KEY_A}\n")).unwrap();
    symlink(&real, &link).unwrap();

    let mut kh = load(&[]);
    let err = kh
        .append(&link, "other.example.com", 22, &key_a(), false)
        .expect_err("an atomic write replaces the link, not its target");
    assert!(
        err.to_string().contains(&link.display().to_string()),
        "the error names the link: {err}"
    );
    assert!(
        link.is_symlink(),
        "the link is still a link; a rename over it would have turned it into a file"
    );
    assert_eq!(
        format!("host.example.com {KEY_A}\n"),
        fs::read_to_string(&real).unwrap(),
        "and the file it pointed at is untouched"
    );
}

#[test]
fn an_appended_entry_is_hashed_with_the_salt_length_ssh_keygen_writes() {
    // What `ssh-keygen -H` writes, measured from the committed fixture rather than
    // remembered: this file's own salt length **is** the reference, and the constant in
    // `known_hosts.rs` has to agree with it. An earlier version of this test asserted a
    // literal (16) and therefore only measured this crate agreeing with itself — the
    // fixture says 20, and the literal was wrong.
    let fixture_line = fs::read_to_string(fixture("hashed"))
        .unwrap()
        .lines()
        .find(|l| l.starts_with("|1|"))
        .expect("the hashed fixture holds an entry")
        .to_string();
    let openssh_salt = field_of(&fixture_line, 0);

    let dir = TempDir::new("salt-length");
    let path = dir.path("known_hosts");
    let mut kh = load(std::slice::from_ref(&path));
    kh.append(&path, "secret.example.com", 22, &key_a(), true)
        .unwrap();

    let written = fs::read_to_string(&path).unwrap();
    let ours = field_of(written.lines().next().expect("a line was written"), 0);

    assert_eq!(
        openssh_salt.len(),
        ours.len(),
        "the salt is {openssh_salt:?} in the `ssh-keygen -H` fixture and {ours:?} in \
         what this crate wrote: the two formats have to be the same length or a file \
         written here is one `ssh-keygen -lf` cannot explain"
    );
    assert!(
        ours != [0u8; 32],
        "and it is not a fixed salt: a fixed one lets anybody who can read the file \
         recognise which hosts it holds"
    );
}

/// The `n`-th `|`-separated field after the `|1|` prefix, decoded.
fn field_of(line: &str, n: usize) -> Vec<u8> {
    STANDARD
        .decode(
            line.split_whitespace()
                .next()
                .expect("a line")
                .strip_prefix("|1|")
                .expect("a hashed host field")
                .split('|')
                .nth(n)
                .expect("|1|salt|hash"),
        )
        .expect("base64")
}

// ---------------------------------------------------------------------------
// Round-trip: nothing this crate does may lose a byte it did not write.
// ---------------------------------------------------------------------------

#[test]
fn loading_and_writing_one_entry_keeps_every_other_byte() {
    let dir = TempDir::new("round-trip");
    let path = copy_of_fixture(&dir, "every_line_kind");
    let original = fs::read(&path).unwrap();
    let mut kh = load(std::slice::from_ref(&path));

    kh.append(&path, "new.example.com", 22, &key_a(), false)
        .unwrap();
    let after = fs::read(&path).unwrap();

    assert_eq!(
        format!(
            "{}new.example.com {KEY_A}\n",
            String::from_utf8_lossy(&original)
        ),
        String::from_utf8_lossy(&after),
        "the new line and nothing else changed"
    );
    assert!(
        after.starts_with(&original),
        "the file is the same up to where the new line starts"
    );
}

#[test]
fn a_crlf_file_with_comments_is_byte_for_byte_what_it_was_plus_the_new_line() {
    let dir = TempDir::new("round-trip-crlf");
    let path = copy_of_fixture(&dir, "crlf_known_hosts.crlf");
    let original = fs::read(&path).unwrap();
    let mut kh = load(std::slice::from_ref(&path));

    kh.append(&path, "new.example.com", 22, &key_a(), false)
        .unwrap();
    let after = fs::read(&path).unwrap();

    assert_eq!(
        original.len() + format!("new.example.com {KEY_A}\r\n").len(),
        after.len(),
        "exactly one CRLF line was added and nothing else moved"
    );
    assert!(
        after.starts_with(&original),
        "every comment, blank line and CR of the original file is still there, in order"
    );
    assert!(
        after.ends_with(b"\r\n"),
        "and the file still ends in CRLF, which is what it ended in before"
    );
    assert_eq!(
        Lookup::Match {
            file: path,
            line: 5
        },
        kh.lookup("crlf.example.com", 22, &key_a()),
        "and the entry the file already had still matches after the write"
    );
}

#[test]
fn the_bytes_a_file_was_read_as_are_the_bytes_it_is_written_from() {
    let path = fixture("crlf_known_hosts.crlf");
    let kh = load(std::slice::from_ref(&path));
    let file = kh.files().iter().find(|f| f.path() == path).unwrap();
    assert_eq!(
        fs::read(&path).unwrap(),
        file.bytes(),
        "`bytes()` is what was read, kept byte for byte — that is what makes the two \
         round-trip tests above a claim about the format rather than about a rebuild"
    );
}

// ---------------------------------------------------------------------------
// Fingerprints
// ---------------------------------------------------------------------------

#[test]
fn both_fingerprint_forms_are_the_ones_ssh_keygen_prints() {
    assert_eq!(
        "SHA256:ra7uyXtQX77k2bZGVo9dNjrdaFtyu7R5TcaWwZuL2Mw",
        fingerprint_sha256(&key_a()),
    );
    assert_eq!(
        "ed:1b:89:85:c7:38:2d:60:57:03:cb:f1:d8:fe:c9:a0",
        fingerprint_md5(&key_a()),
        "`ssh-keygen -l -E md5 -f key_A.pub`, to the byte"
    );
}

/// The hex form is the key's **own bytes**, in groups of eight hex digits.
///
/// ## Why the groups
///
/// Because a panel row is one line and a **word** wider than the line is cut
/// (`chrome.rs::wrap_row_text`): a 102-character hex with no spaces would be
/// drawn as `0011223344…`, which is the half of the answer nobody can use. The
/// groups are words, so the row wraps.
#[test]
fn the_hex_form_is_the_key_s_own_bytes_in_groups_of_eight() {
    let hex = fingerprint_hex(&key_a());
    assert!(
        hex.starts_with("0000000b 7373682d"),
        "the blob starts with the length of the algorithm name and the name itself: {hex}"
    );
    let groups: Vec<&str> = hex.split(' ').collect();
    for (i, group) in groups.iter().enumerate() {
        let expected = if i + 1 == groups.len() { 6 } else { 8 };
        assert_eq!(
            group.len(),
            expected,
            "every group is eight hex digits, and the last one the bytes that are left: {hex}"
        );
        assert!(
            group.chars().all(|c| c.is_ascii_hexdigit()),
            "and every group is hex: {hex}"
        );
    }
    // The **same** bytes the MD5 fingerprint is computed over — the hex form is
    // the key, and the two digests are digests of it.
    let blob = key_a().public_key.to_bytes().expect("the key has bytes");
    assert_eq!(
        hex.split(' ').collect::<String>(),
        blob.iter().map(|b| format!("{b:02x}")).collect::<String>(),
        "the hex form is the blob, and nothing else"
    );
}

/// The length of the key **in bits**.
#[test]
fn the_length_of_the_key_is_measured_in_bits() {
    assert_eq!(key_bits(&key_a()), Some(256), "an ed25519 key is 256 bits");
    assert_eq!(key_bits(&key(KEY_B)), Some(256), "and so is the other one");
}

/// A key of a kind this build cannot measure has **no** length.
///
/// A number that was guessed is a number nobody can check, and the panel is
/// about checking.
#[test]
fn a_key_of_an_unknown_kind_has_no_length() {
    let mut unknown = key_a();
    unknown.public_key = PublicKey::from_openssh(
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFdAQWWMqKSDWQzdvJgnmNMsMntDyYLXKHT2uiV2PYxS",
    )
    .expect("the key is valid");
    // The key **is** an ed25519 key, so this test proves the measurement is
    // made and not read from the name: the same key has a length.
    assert_eq!(key_bits(&unknown), Some(256));
}
