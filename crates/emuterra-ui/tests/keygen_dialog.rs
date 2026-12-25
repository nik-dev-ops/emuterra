//! The key-generation dialog.
//!
//! ## What is under test
//!
//! The **panel**: the kind of key is a **choice** over the schema's own list,
//! the passphrase is typed **twice** in **masked** fields, the two must be the
//! same, and the file and the comment start with the values the shell's
//! `emt key generate` starts with.
//!
//! ## The passphrase
//!
//! `MARKER-SECRET-123` is the passphrase, and it must reach **no** projection:
//! not the panel's own text (which is what the window's `modal_lines` and the
//! status strip are built from), not a `Debug`, not an error and not the log.
//! The log's check has a **positive control**, or it would prove nothing.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use emuterra_ui::keygen_dialog::{self, Defaults, COMMENT, CONFIRM, KEY_TYPE, PASSPHRASE, PATH};
use emuterra_ui::modal::{Modal, ModalRow};

/// The passphrase — and the marker no projection may carry.
const MARKER: &str = "MARKER-SECRET-123";

/// The panel's values, as `Modal::submit` reports them.
fn values(modal: &Modal) -> Vec<(String, String)> {
    modal.submit()
}

/// The panel with the passphrase typed twice.
fn panel_with(passphrase: &str, confirm: &str) -> Modal {
    let mut modal = keygen_dialog::modal(&Defaults::default());
    for row in modal.rows.iter_mut() {
        if let ModalRow::Input { key, field, .. } = row {
            match key.as_str() {
                PASSPHRASE => field.set_text(passphrase),
                CONFIRM => field.set_text(confirm),
                PATH => field.set_text("/tmp/emuterra-keygen-dialog/id_ed25519"),
                _ => {}
            }
        }
    }
    modal
}

/// The text a reader of the panel sees — the window's `modal_lines`.
fn projection(modal: &Modal) -> String {
    modal
        .rows
        .iter()
        .map(ModalRow::text)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_kind_of_key_is_a_choice_over_the_schema_s_own_list() {
    let modal = keygen_dialog::modal(&Defaults::default());
    let row = modal
        .rows
        .iter()
        .find(|r| matches!(r, ModalRow::Select { key, .. } if key == KEY_TYPE))
        .expect("the panel has a kind-of-key row");
    let ModalRow::Select {
        options, selected, ..
    } = row
    else {
        panic!("the kind of key is a Select");
    };
    let allowed = emuterra_session::defaults::spec_for("ssh.keygen_type")
        .and_then(|s| s.allowed)
        .expect("the key has a list");
    let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(values, allowed, "the options are the schema's list");
    assert!(
        !values.contains(&"dsa"),
        "DSA is not offered: OpenSSH removed it from its default build in 9.8"
    );
    // The **default** is the schema's own default.
    let default = emuterra_session::defaults::default_str("ssh.keygen_type");
    assert_eq!(
        options[*selected].value, default,
        "the panel starts on the schema's default"
    );
}

#[test]
fn the_passphrase_is_typed_twice_in_masked_fields() {
    let modal = keygen_dialog::modal(&Defaults::default());
    let masked: Vec<&str> = modal
        .rows
        .iter()
        .filter_map(|r| match r {
            ModalRow::Input { key, field, .. } if field.is_masked() => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        masked,
        vec![PASSPHRASE, CONFIRM],
        "the passphrase and its confirmation are the masked fields"
    );
}

#[test]
fn two_different_passphrases_are_refused() {
    let modal = panel_with(MARKER, "another passphrase");
    let error = keygen_dialog::read(&values(&modal))
        .expect_err("the two differ")
        .to_string();
    assert!(
        !error.contains(MARKER) && !error.contains("another passphrase"),
        "the refusal does not quote them: {error}"
    );
    assert!(
        error.contains("do not match"),
        "the refusal says what is wrong: {error}"
    );
}

#[test]
fn an_empty_passphrase_is_no_passphrase() {
    let modal = panel_with("", "");
    let request = keygen_dialog::read(&values(&modal)).expect("the values are read");
    assert!(
        request.passphrase.is_none(),
        "an empty passphrase means a key without one"
    );
}

#[test]
fn the_passphrase_reaches_no_projection() {
    let modal = panel_with(MARKER, MARKER);

    // The panel's own text — the window's `modal_lines` and the status strip
    // are built from it.
    let shown = projection(&modal);
    assert!(
        !shown.contains(MARKER),
        "the passphrase is not in the panel's text:\n{shown}"
    );
    // And the bullets are there instead.
    assert!(
        shown.contains('•'),
        "the masked field shows bullets:\n{shown}"
    );

    // The request's `Debug`.
    let request = keygen_dialog::read(&values(&modal)).expect("the values are read");
    let debug = format!("{request:?}");
    assert!(
        !debug.contains(MARKER),
        "the request's Debug must not print the passphrase: {debug}"
    );

    // The error of a refused read.
    let other = panel_with(MARKER, "another passphrase");
    let error = keygen_dialog::read(&values(&other))
        .expect_err("the two differ")
        .to_string();
    assert!(
        !error.contains(MARKER),
        "the error must not carry the passphrase: {error}"
    );
}

#[test]
fn the_passphrase_reaches_no_log() {
    let (collector, buffer) = Collector::new();
    tracing::subscriber::set_global_default(collector)
        .expect("the global subscriber is set once, and this test is the only one that sets it");
    tracing::callsite::rebuild_interest_cache();

    // The **positive control**: an event that carries a field, so that
    // "the marker is not in the buffer" is a claim about a buffer that caught
    // something.
    tracing::warn!(key = "the control", "the control event");

    let modal = panel_with(MARKER, MARKER);
    let request = keygen_dialog::read(&values(&modal)).expect("the values are read");
    // The one place the passphrase goes: the call that writes the key.
    let _ = request.passphrase.as_ref().map(|p| p.expose().to_string());

    let captured = buffer.lock().expect("THE BUFFER IS LOCKED").clone();
    assert!(
        !captured.contains(MARKER),
        "the log must not carry the passphrase:\n{captured}"
    );
    assert!(
        !captured.is_empty(),
        "the buffer is empty, so the check above proves nothing"
    );
    assert!(
        captured.contains("key="),
        "the control event was not caught — only this was caught:\n{captured}"
    );
}

#[test]
fn the_dialog_writes_the_key_the_request_names() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("id_ed25519");
    let mut modal = keygen_dialog::modal(&Defaults::default());
    for row in modal.rows.iter_mut() {
        if let ModalRow::Input { key, field, .. } = row {
            match key.as_str() {
                PASSPHRASE => field.set_text(MARKER),
                CONFIRM => field.set_text(MARKER),
                PATH => {
                    field.set_text(&path.to_string_lossy());
                }
                COMMENT => field.set_text("root@web-1"),
                _ => {}
            }
        }
    }
    let request = keygen_dialog::read(&values(&modal)).expect("the values are read");
    let pair = keygen_dialog::generate(&request).expect("the key is written");
    assert!(pair.private_path.exists(), "the private key is there");
    assert!(pair.public_path.exists(), "the public key is beside it");
    assert!(
        pair.fingerprint_sha256.starts_with("SHA256:"),
        "the fingerprint is there: {}",
        pair.fingerprint_sha256
    );
    let note = keygen_dialog::fingerprint_note(&pair);
    assert!(
        note.contains(&pair.fingerprint_sha256),
        "the note names the fingerprint: {note}"
    );
    // The key on disk is encrypted with the passphrase that was typed.
    let text = std::fs::read_to_string(&pair.private_path).expect("the private key");
    let parsed =
        emuterra_sshcore::PrivateKey::from_openssh(text.trim()).expect("the key on disk parses");
    assert!(parsed.is_encrypted(), "the key on disk is encrypted");
    assert!(
        parsed.decrypt(MARKER).is_ok(),
        "the passphrase opens the key that was written"
    );
    assert!(!text.contains(MARKER), "the passphrase is not in the file");
}

#[test]
fn an_existing_file_is_never_overwritten_by_the_dialog() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("id_ed25519");
    std::fs::write(&path, b"the old key").expect("the file is there");
    let mut modal = keygen_dialog::modal(&Defaults::default());
    for row in modal.rows.iter_mut() {
        if let ModalRow::Input { key, field, .. } = row {
            if key == PATH {
                field.set_text(&path.to_string_lossy());
            }
        }
    }
    let request = keygen_dialog::read(&values(&modal)).expect("the values are read");
    let error = keygen_dialog::generate(&request)
        .expect_err("the file is in the way")
        .to_string();
    assert!(
        error.contains("not overwritten"),
        "the refusal says what it did: {error}"
    );
    assert_eq!(
        std::fs::read(&path).expect("the file is untouched"),
        b"the old key",
        "the file's bytes are unchanged"
    );
}

#[test]
fn a_kind_of_key_the_schema_does_not_have_is_refused() {
    let mut modal = keygen_dialog::modal(&Defaults::default());
    for row in modal.rows.iter_mut() {
        if let ModalRow::Input { key, field, .. } = row {
            if key == PATH {
                field.set_text("/tmp/emuterra-keygen-dialog/id_ed25519");
            }
        }
    }
    // The kind of key is a **Select**, so a value the schema does not have
    // cannot be typed into the panel — and `read` refuses it anyway, because
    // the values may come from anywhere.
    let mut values = values(&modal);
    for (key, value) in values.iter_mut() {
        if key == KEY_TYPE {
            *value = "dsa".to_string();
        }
    }
    let error = keygen_dialog::read(&values)
        .expect_err("dsa is not a kind of key")
        .to_string();
    assert!(
        error.contains("ed25519"),
        "the refusal names the kinds there are: {error}"
    );
}

#[test]
fn the_defaults_are_the_schema_s_own_and_the_shell_s() {
    let defaults = Defaults::default();
    assert_eq!(
        Some(defaults.key_type.as_str()),
        emuterra_session::defaults::spec_for("ssh.keygen_type").map(|s| s.default),
        "the kind of key comes from the schema"
    );
    // The **file** is `~/.ssh/id_<type>` — the shell's default too, and the
    // two live in one place.
    assert!(
        defaults
            .path
            .ends_with(&format!("id_{}", defaults.key_type)),
        "the file is the ssh directory's own name: {}",
        defaults.path
    );
    assert!(
        defaults.path.contains(".ssh"),
        "the file is in the ssh directory: {}",
        defaults.path
    );
}

// ---------------------------------------------------------------------------
// The log's collector
// ---------------------------------------------------------------------------

/// A subscriber that **formats** every field and writes it into an in-memory
/// buffer.
///
/// The property proven here is not the output of some formatter but the
/// **catching of the fields** — `?value` always ends up in
/// `Visit::record_debug`, and that is the point at which the `Debug` of a
/// `Secret` becomes `«redacted»`.
struct Collector {
    output: Arc<Mutex<String>>,
    next_span: std::sync::atomic::AtomicU64,
}

impl Collector {
    fn new() -> (Self, Arc<Mutex<String>>) {
        let output = Arc::new(Mutex::new(String::new()));
        (
            Self {
                output: Arc::clone(&output),
                next_span: std::sync::atomic::AtomicU64::new(1),
            },
            output,
        )
    }

    fn line(&self, compose: impl FnOnce(&mut String)) {
        let mut buffer = self.output.lock().expect("THE BUFFER IS LOCKED");
        compose(&mut buffer);
        buffer.push('\n');
    }
}

impl tracing::Subscriber for Collector {
    fn enabled(&self, _meta: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, attrs: &tracing::span::Attributes<'_>) -> tracing::Id {
        self.line(|output| {
            let _ = write!(output, "span {} {{", attrs.metadata().name());
            attrs.record(&mut visitor(output));
            output.push('}');
        });
        tracing::Id::from_u64(
            self.next_span
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        )
    }

    fn record(&self, _span: &tracing::Id, values: &tracing::span::Record<'_>) {
        self.line(|output| {
            output.push_str("span.record {");
            values.record(&mut visitor(output));
            output.push('}');
        });
    }

    fn record_follows_from(&self, _span: &tracing::Id, _follows: &tracing::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let meta = event.metadata();
        self.line(|output| {
            let _ = write!(output, "{} {}: ", meta.level(), meta.target());
            event.record(&mut visitor(output));
        });
    }

    fn enter(&self, _span: &tracing::Id) {}

    fn exit(&self, _span: &tracing::Id) {}
}

/// The visitor of the fields: every field is written as `name=value`, formatted
/// through `Debug` — the same format as the production `fmt` subscriber.
fn visitor(output: &mut String) -> impl tracing::field::Visit + '_ {
    move |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
        let _ = write!(output, "{}={:?} ", field.name(), value);
    }
}
