//! The **redaction** — the credentials that never leave the machine — as
//! tests.
//!
//! - the redaction masks **credentials, not addresses** — and the
//!   address is the case that is proved **not** to be masked;
//! - the switch is `ai.redact`, the default is **on**, and a key that is
//!   absent falls back to the schema's own default;
//! - an ordinary text is **unchanged** — a rule that cries wolf is switched
//!   off within a week;
//! - the marker is **`«redacted»`**, the shape `emuterra-secrets`'s `Secret`
//!   prints.

use emuterra_ai::redact::{redact, Redactor, MARKER};
use emuterra_session::defaults;
use emuterra_session::settings::Settings;

/// The **fixture** — a text with the two key shapes and a
/// password in it.
const FIXTURE: &str = "\
export OPENAI_API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz0123456789
aws_access_key_id = AKIAIOSFODNN7EXAMPLE
connect with --password=hunter2 to web-1 (192.0.2.10)
";

/// A fixture with an OpenAI key and an AWS key id is **clean** in the
/// request.
///
/// The markers are absent from the redacted text and the **context** is
/// still there: the host, the address and the command are the point of the
/// feature.
#[test]
fn a_fixture_with_sk_and_akia_is_clean_in_the_request() {
    let out = redact(FIXTURE);

    assert!(
        !out.contains("sk-proj-abcdefghijklmnopqrstuvwxyz0123456789"),
        "the OpenAI key is not in the text: {out}"
    );
    assert!(
        !out.contains("AKIAIOSFODNN7EXAMPLE"),
        "the AWS key id is not in the text: {out}"
    );
    assert!(
        !out.contains("hunter2"),
        "the password is not in the text: {out}"
    );
    assert!(out.contains(MARKER), "the marker is there: {out}");

    // The **context** is still there — that is what the assistant is for.
    assert!(out.contains("web-1"), "the host is still there: {out}");
    assert!(
        out.contains("192.0.2.10"),
        "the address is still there: {out}"
    );
}

/// A `password=` assignment is masked — and the **key** is still there, so a
/// reader of a redacted log sees what was there.
#[test]
fn a_password_assignment_is_masked() {
    let out = redact("psql --password=hunter2 -h web-1");
    assert!(!out.contains("hunter2"), "the value is gone: {out}");
    assert!(out.contains("password="), "the key is still there: {out}");
    assert!(out.contains(MARKER), "the marker is there: {out}");
}

/// Every assignment of the rule is masked — `passwd=`, `token=` and
/// `api_key=` beside `password=`.
#[test]
fn every_assignment_of_the_rule_is_masked() {
    for (text, secret) in [
        ("password=hunter2", "hunter2"),
        ("passwd=hunter2", "hunter2"),
        ("token=hunter2", "hunter2"),
        ("api_key=hunter2", "hunter2"),
        ("PASSWORD=hunter2", "hunter2"),
    ] {
        let out = redact(text);
        assert!(!out.contains(secret), "{text} is masked: {out}");
        assert!(out.contains(MARKER), "{text} carries the marker: {out}");
    }
}

/// A `Bearer` header is masked — and the **word** stays, so the reader still
/// sees that a header was there.
#[test]
fn a_bearer_header_is_masked() {
    let out = redact("Authorization: Bearer abcdefghijklmnopqrstuvwxyz012345");
    assert!(
        !out.contains("abcdefghijklmnopqrstuvwxyz012345"),
        "the token is gone: {out}"
    );
    assert!(out.contains("Bearer"), "the word is still there: {out}");
    assert!(out.contains(MARKER), "the marker is there: {out}");
}

/// A **PEM private-key block** is masked — the whole block, body and markers.
#[test]
fn a_private_key_block_is_masked() {
    let text = "\
before
-----BEGIN RSA PRIVATE KEY-----
MIIEowIBAAKCAQEAx0000000000000000000000000000000000000000000000
0000000000000000000000000000000000000000000000000000000000000000
-----END RSA PRIVATE KEY-----
after";
    let out = redact(text);

    assert!(
        !out.contains("BEGIN RSA PRIVATE KEY"),
        "the header is gone: {out}"
    );
    assert!(
        !out.contains("END RSA PRIVATE KEY"),
        "the footer is gone: {out}"
    );
    assert!(!out.contains("MIIEowIBAAKCAQEA"), "the body is gone: {out}");
    assert!(
        out.contains("before") && out.contains("after"),
        "the rest is there: {out}"
    );
    assert!(out.contains(MARKER), "the marker is there: {out}");
}

/// A **JSON web token** is masked.
#[test]
fn a_json_web_token_is_masked() {
    let token = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
    let out = redact(&format!("the token is {token}"));

    assert!(!out.contains(token), "the token is gone: {out}");
    assert!(out.contains(MARKER), "the marker is there: {out}");
}

/// An **ordinary text is unchanged** — the rule that keeps the redaction
/// usable.
#[test]
fn an_ordinary_text_is_unchanged() {
    let text = "\
user@web-1:~$ tail -n 20 /var/log/nginx/access.log
192.0.2.10 - - [22/Oct/2026:10:11:12 +0000] \"GET / HTTP/1.1\" 200 612
the password is wrong
token= is not a value
sk- is not a key
AKIA is not a key id
";
    assert_eq!(redact(text), text, "an ordinary text is unchanged");
}

/// **An address is not a secret** — and masking one would make the
/// assistant useless for a terminal product.
#[test]
fn an_address_is_not_masked() {
    let text = "connection refused to 192.0.2.10:22 (web-1.example.com)";
    assert_eq!(redact(text), text, "the address is still there");
}

/// The redaction **can be turned off** — `ai.redact = false` gives the text
/// back as it is.
#[test]
fn the_redaction_can_be_turned_off() {
    let mut settings = Settings::default();
    settings.set("ai.redact", "false").expect("the setting");

    let redactor = Redactor::from_settings(&settings);
    assert!(!redactor.is_enabled(), "the switch is off");
    assert_eq!(
        redactor.redact(FIXTURE),
        FIXTURE,
        "the text comes back as it is"
    );
}

/// The switch is **on by default** — and the default is the **schema's**
/// own, not a copy of it.
#[test]
fn the_redaction_is_on_by_default() {
    let schema_default = defaults::spec_for("ai.redact")
        .expect("the schema has the key")
        .default
        .to_string();
    assert_eq!(schema_default, "true", "the schema's default is on");

    let redactor = Redactor::from_settings(&Settings::default());
    assert!(redactor.is_enabled(), "the redactor is on");
    assert!(
        !redactor.redact(FIXTURE).contains("hunter2"),
        "the password is masked"
    );
}

/// The switch is read out of the **settings file** — a person who wrote
/// `ai.redact = false` gets the text as it is.
#[test]
fn the_switch_is_read_out_of_the_settings_file() {
    let mut settings = Settings::default();
    settings.set("ai.redact", "true").expect("the setting");
    assert!(Redactor::from_settings(&settings).is_enabled());
}

/// The marker is the **one shape** the program uses for a secret.
#[test]
fn the_marker_is_the_shape_the_program_uses() {
    assert_eq!(MARKER, "«redacted»");
}

/// The credential shapes a terminal shows besides `sk-` and `AKIA`.
#[test]
fn other_provider_tokens_are_masked() {
    for (text, secret) in [
        (
            "git push https://x:ghp_abcdefghijklmnopqrstuvwxyz0123456789@example.com/r.git",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
        ),
        (
            "token github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
            "github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
        ),
        (
            "slack xoxb-123456789012-abcdefghijkl",
            "xoxb-123456789012-abcdefghijkl",
        ),
        (
            "key AIzaSyA-1234567890abcdefghijklmnopqrstuv",
            "AIzaSyA-1234567890abcdefghijklmnopqrstuv",
        ),
        (
            "stripe sk_live_abcdefghijklmnop1234",
            "sk_live_abcdefghijklmnop1234",
        ),
    ] {
        let out = redact(text);
        assert!(!out.contains(secret), "{secret} survived: {out}");
        assert!(out.contains(MARKER), "no marker: {out}");
    }
}

/// An environment-variable assignment (`DB_PASSWORD=`, `GITHUB_TOKEN=`) and a
/// quoted value are credentials too; a word that merely ends in one is not.
#[test]
fn env_style_and_quoted_assignments_are_masked() {
    for (text, secret) in [
        ("export DB_PASSWORD=hunter2", "hunter2"),
        ("GITHUB_TOKEN=abc123def456 make", "abc123def456"),
        (
            "AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG",
            "wJalrXUtnFEMI/K7MDENG",
        ),
        ("client_secret=s3cr3tvalue", "s3cr3tvalue"),
        (
            r#"password="correct horse battery""#,
            "correct horse battery",
        ),
        ("passphrase='open sesame'", "open sesame"),
        ("mysql --password=pw1 --api-key=k3y999", "k3y999"),
    ] {
        let out = redact(text);
        assert!(!out.contains(secret), "{secret} survived: {out}");
    }
    for plain in [
        "mypassword=1 is a variable",
        "tokens=3",
        "the secret is out",
        "DB_PASSWORD_FILE=/run/x",
    ] {
        assert_eq!(redact(plain), plain, "prose must not change");
    }
}
