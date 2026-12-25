//! Proof that a secret cannot be printed in any of the ways a program can print:
//! `Debug`, `Display`, `format!`, `panic!`, the faults of the store and of the
//! vault, and the `tracing` output.
//!
//! The marker `MARKER-SECRET-123` appears only in this file — every occurrence
//! of it in an output means a leak.
//!
//! The scope: it covers every path this workspace has, the `tracing` output
//! included (the last three tests). The only deliberate way out is
//! `Secret::expose()`, and a call of it is explicitly required.
//!
//! The last three tests also carry their own harness (`Collector`, below
//! `assert_clean`), because the `tracing` output does not exist until somebody
//! catches it.

use emuterra_secrets::{Secret, SecretKey, SecretStore, Vault};
use std::fmt::{Arguments, Write as FmtWrite};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tracing::span::{Attributes, Id, Record as SpanRecord};
use tracing::{Event, Metadata, Subscriber};

/// A marker that must not appear in any output.
const MARKER: &str = "MARKER-SECRET-123";

fn assert_clean(what: &str, out: &str) {
    assert!(
        !out.contains(MARKER),
        "THE SECRET LEAKED through {what}:\n---\n{out}\n---"
    );
}

#[test]
fn debug_display_and_format_never_leak() {
    let s = Secret::new(MARKER);

    assert_clean("Debug", &format!("{s:?}"));
    assert_clean("Display", &format!("{s}"));
    assert_clean("format! with {{}}", &format!("the password is {s}"));
    assert_clean("format! with {{:?}}", &format!("the password is {s:?}"));
    assert_clean("to_string()", &s.to_string());
    assert_clean("format_args with several values", &format!("{}{}", s, s));

    // `Debug` has to be the same for two different secrets — otherwise the output
    // itself reveals the length or a variation, which is a leak through a
    // channel.
    assert_eq!(
        format!("{:?}", Secret::new(MARKER)),
        format!("{:?}", Secret::new("another-password")),
        "Debug must not depend on the value of the secret"
    );

    // `panic!` — the panic message is printed on stderr and into the logs.
    let caught = std::panic::catch_unwind(|| panic!("critical: {s}"));
    let msg = caught
        .err()
        .map(|e| e.downcast_ref::<String>().cloned().unwrap_or_default())
        .unwrap_or_default();
    assert_clean("panic!", &msg);

    // The path that `anyhow`/`error_chain` use: the boxed type.
    let boxed: Box<dyn std::fmt::Debug> = Box::new(Secret::new(MARKER));
    assert_clean("Box<dyn Debug>", &format!("{boxed:?}"));
    let printed: &dyn std::fmt::Display = &Secret::new(MARKER);
    assert_clean("&dyn Display", &format!("{printed}"));
}

#[test]
fn debug_of_derived_struct_does_not_leak_nested_secret() {
    #[derive(Debug)]
    #[allow(
        dead_code,
        reason = "the fields exist to be printed by Debug, never read by hand"
    )]
    struct Session {
        alias: String,
        password: Secret,
    }

    let s = Session {
        alias: "legacy-1".into(),
        password: Secret::new(MARKER),
    };
    assert_clean("a derived struct", &format!("{s:?}"));
    assert_clean("a field of the struct", &format!("{:?}", s.password));
}

#[test]
fn zeroize_clears_the_buffer() {
    let mut s = Secret::new(MARKER);
    assert_eq!(s.expose(), MARKER, "before the zeroing the value is there");
    s.zeroize_now();
    assert!(
        s.expose().is_empty(),
        "after `zeroize_now()` the buffer is empty, not only \"unknown\""
    );
}

#[test]
fn store_roundtrip_keeps_the_value_but_never_prints_it() {
    let store = emuterra_secrets::MemoryStore::new();
    let key = SecretKey::ssh("192.0.2.82", 22, "root");

    store
        .set(&key, &Secret::new(MARKER))
        .expect("the write into the store");
    let got = store.get(&key).expect("the read").expect("the key exists");
    assert_eq!(got.expose(), MARKER, "the value comes back exact");
    assert_clean("Debug of the taken secret", &format!("{got:?}"));

    // The name of the key is data, not a secret — it may be shown.
    let debug_key = format!("{key:?}");
    assert!(
        debug_key.contains("192.0.2.82"),
        "the key of the store is readable: {debug_key}"
    );
    assert_clean("Debug of the key", &debug_key);
}

#[test]
fn store_errors_do_not_echo_the_stored_value() {
    let store = emuterra_secrets::MemoryStore::new();
    let key = SecretKey::ssh("10.0.0.1", 22, "root");
    store.set(&key, &Secret::new(MARKER)).expect("the write");

    // `list()` returns the keys; not one of them may contain the secret value.
    let keys = store.list().expect("list");
    let rendered = format!("{keys:?}");
    assert_clean("Debug of the list of keys", &rendered);
    assert!(
        rendered.contains("10.0.0.1"),
        "the keys are readable for the management: {rendered}"
    );

    // The deletion leaves no value in the output.
    store.delete(&key).expect("the deletion");
    assert_clean(
        "the fault after the deletion",
        &store.get(&key).unwrap_err_or_ok(),
    );
}

/// A helper: `get` returns a `Result`, and in this test we know it succeeded.
trait UnwrapOrOk {
    fn unwrap_err_or_ok(self) -> String;
}
impl UnwrapOrOk for Result<Option<Secret>, emuterra_secrets::SecretError> {
    fn unwrap_err_or_ok(self) -> String {
        match self {
            Ok(v) => format!("{v:?}"),
            Err(e) => format!("{e}"),
        }
    }
}

#[test]
fn vault_errors_do_not_echo_the_master_password() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("v.bin");
    let master = "real-master-password";

    let mut v = Vault::create(path.clone(), master).expect("the creation of the vault");
    let key = SecretKey::ssh("192.0.2.82", 22, "root");
    v.set(&key, &Secret::new(MARKER))
        .expect("the write of the secret");
    v.save().expect("the saving");

    // A wrong master password: the message says *how*, not *what* — and it repeats
    // neither the master nor the stored secrets.
    let w = Vault::open(&path, Some("wrong-master")).unwrap_err();
    let msg = w.to_string();
    assert_clean("the vault Unauthenticated", &msg);
    assert!(
        !msg.contains("real-master"),
        "the message does not repeat the master password: {msg}"
    );
    assert!(!msg.is_empty(), "the message has to say something useful");

    // And a successful open: the Debug of the opened vault has not one value.
    let ok = Vault::open(&path, Some(master)).expect("the opening of the vault");
    assert_clean("Debug of the opened vault", &format!("{ok:?}"));
    assert_clean("Debug of the vault path", &format!("{:?}", ok.path()));

    let value = ok
        .get(&key)
        .expect("the read from the vault")
        .expect("the secret exists");
    assert_eq!(value.expose(), MARKER, "the value comes back exact");
    assert_clean(
        "Debug of the secret taken from the vault",
        &format!("{value:?}"),
    );

    // The ciphertext on disk contains neither of the two passwords.
    let bytes = std::fs::read(&path).expect("the read of the file");
    let raw = String::from_utf8_lossy(&bytes).into_owned();
    assert_clean("the raw bytes of the vault file", &raw);
    assert!(
        !raw.contains(master),
        "the master password is in the file neither in clear text nor in raw form"
    );
}

#[test]
fn vault_without_master_says_how_to_recover() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("v.bin");
    let mut v = Vault::create(path.clone(), "master").expect("the creation");
    v.set(
        &SecretKey::ssh("10.0.0.2", 22, "root"),
        &Secret::new(MARKER),
    )
    .expect("the write");
    v.save().expect("the saving");

    let e = Vault::open(&path, None).unwrap_err();
    let msg = e.to_string();
    assert_clean("the vault without a master password", &msg);
    assert!(
        msg.contains("Emuterra") || msg.to_lowercase().contains("master"),
        "the message says how to get the master password: {msg}"
    );
    assert_clean("Debug of the fault", &format!("{e:?}"));
}

/// `VaultError::CorruptEntry` carries `service` and `user`, so that the caller
/// knows **which** password to enter again. That is an identifier, not a value —
/// and this test is the boundary of that claim for both formats in which the fault
/// travels to the user (`Display`) and to the log (`Debug`).
///
/// **What this test covers, and what it does not, and why that way:** it covers
/// both outputs of the variant through `tracing` (`%error` and `?error` — the
/// same shapes as in
/// `the_tracing_output_stays_clean_through_vault_faults`), that is exactly the
/// channel through which the value would leak. It does *not* cover the product
/// of the fault itself: `Vault::get` on a damaged entry can return one only
/// outside the `vault` module (`entries` is private), so a real damaged item
/// cannot be made from here. That is why the **producer** of the end of the chain
/// is proven in `vault.rs`, by the test
/// `the_error_about_a_damaged_entry_does_not_repeat_the_secret_value` — it does not
/// assemble an
/// example by hand, but damages a real entry and reads both formats of a real
/// fault. What is proven here is the other half of the claim: the **formats bring
/// nothing beyond what they are given**.
#[test]
fn an_error_about_an_entry_goes_into_the_log_without_the_secret_value() {
    let key = SecretKey::ssh("192.0.2.82", 22, "root");
    // The fields are **exactly** the ones that `Vault::get` fills in: the name of
    // the service, the name of the key and a static reason. Not one of them comes
    // from a `Secret`.
    let error = emuterra_secrets::VaultError::CorruptEntry {
        service: key.service.clone(),
        user: key.user.clone(),
        reason: "its encrypted bytes do not authenticate (the entry was altered or \
                 truncated)"
            .into(),
    };

    let (collector, output) = Collector::new();
    tracing::subscriber::with_default(collector, || {
        tracing::error!(
            message = %error,
            details = ?error,
            "reading a damaged entry failed"
        );
    });

    let captured = read_buffer(&output);
    assert_clean("CorruptEntry through Display into the log", &captured);
    // A positive control: the fields **are** printed. Without this the claim
    // "the marker is not in the buffer" would hold for a variant that was never
    // written at all.
    assert!(
        captured.contains("v1/root@192.0.2.82:22"),
        "the `Display` `CorruptEntry` was not caught through `tracing` — only this \
         was caught:\n{captured}"
    );
    assert!(
        captured.contains("details=CorruptEntry"),
        "the `Debug` `CorruptEntry` was not caught through `tracing` — only this was \
         caught:\n{captured}"
    );
    // And the other fields of the fault go into the log too, so not even the
    // reason is skipped.
    assert!(
        captured.contains("do not authenticate"),
        "the reason of the damage was not caught, so the claim about the cleanliness \
         of the buffer covers nothing from the message — only this was caught:\n{captured}"
    );
}

// ---------------------------------------------------------------------------
// `tracing`
//
// Why this is a separate subspace and not one more line in the test above:
// `tracing` is the only framework in which `Debug` is called **late**, away from
// the place where it is written. `tracing::debug!(?s, …)` formats nothing at the
// place of the macro — `?value` becomes only a reference, and `Debug` is called
// only when the subscriber visits the field (`Visit::record_debug`). That is why
// `?s` looks harmless in the source and is exactly the path through which a
// secret spills into the log file.
// ---------------------------------------------------------------------------

/// The buffer in which the subscriber writes: a `String` is a `Vec<u8>` with the
/// UTF-8 invariant, so there is no conversion that could lose bytes or let
/// something vacuum through.
type Buffer = Arc<Mutex<String>>;

/// A subscriber that **formats** every field and writes it into the in-memory
/// buffer.
///
/// Why without `tracing-subscriber`: the property proven here does not belong to
/// the output of some formatter, but to the **catching of the fields** —
/// `?value` always ends up in `Visit::record_debug`, and that is the point at
/// which the `Debug` of a `Secret` type becomes `«redacted»`. This subscriber
/// goes through the same `record_debug` as the production `fmt` subscriber, and
/// it does not bring a new framework into the dependencies.
struct Collector {
    output: Buffer,
    /// The identifiers of the spans; `tracing` asks for a unique `Id` per span,
    /// and their value is arbitrary here.
    next_span: AtomicU64,
}

impl Collector {
    /// Returns the subscriber and the buffer separately: after `with_default` the
    /// subscriber is no longer available to the caller, and the buffer is — and
    /// the buffer is what gets read.
    fn new() -> (Self, Buffer) {
        let output: Buffer = Arc::new(Mutex::new(String::new()));
        let collector = Self {
            output: Arc::clone(&output),
            next_span: AtomicU64::new(1),
        };
        (collector, output)
    }

    /// Writes one line into the buffer. `Collector` is a `Subscriber`, and its
    /// methods do not have `&mut self`, so the buffer is locked per line.
    fn line(&self, compose: impl FnOnce(&mut String)) {
        let mut buffer = self
            .output
            .lock()
            .expect("THE BUFFER IS LOCKED BY ANOTHER THREAD");
        compose(&mut buffer);
        buffer.push('\n');
    }
}

impl Subscriber for Collector {
    /// All the levels: the claim of these tests is the redaction, not which level
    /// is printed.
    fn enabled(&self, _meta: &Metadata<'_>) -> bool {
        true
    }

    /// A span is written into the same buffer as an event. `info_span!("connection", ?s)`
    /// is also a path through which a secret can get out, and it is not a separate
    /// format.
    fn new_span(&self, attrs: &Attributes<'_>) -> Id {
        self.line(|output| {
            write_parts(output, format_args!("span {} {{", attrs.metadata().name()));
            attrs.record(&mut field_visitor(output));
            output.push('}');
        });
        Id::from_u64(self.next_span.fetch_add(1, Ordering::Relaxed))
    }

    /// The values appended to the span afterwards (`span.record("field", …)`) —
    /// the same path to `Debug` as all the other fields.
    fn record(&self, _span: &Id, values: &SpanRecord<'_>) {
        self.line(|output| {
            write_parts(output, format_args!("span.record {{"));
            values.record(&mut field_visitor(output));
            output.push('}');
        });
    }

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        self.line(|output| {
            write_parts(output, format_args!("{} {}: ", meta.level(), meta.target()));
            event.record(&mut field_visitor(output));
        });
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

/// Writes the formatted part of a line. `fmt::Write` for a `String` cannot refuse
/// a write except on a lack of memory, and that is not a return value a test
/// could tell apart — which is what the `expect` message says too.
fn write_parts(output: &mut String, parts: Arguments<'_>) {
    output
        .write_fmt(parts)
        .expect("a write into a `String` in memory fails only on a lack of memory")
}

/// The visitor of the fields: every field is written as `name=value`, where the
/// value is formatted through `Debug` — the same format as the production `fmt`
/// subscriber. The remaining methods of `Visit` (numbers, `bool`, `str`,
/// `error`) all reduce to `record_debug`, so they are not there separately.
fn field_visitor(output: &mut String) -> impl tracing::field::Visit + '_ {
    |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
        write_parts(output, format_args!("{}={:?} ", field.name(), value));
    }
}

/// Reads the buffer after `with_default`.
fn read_buffer(output: &Mutex<String>) -> String {
    output
        .lock()
        .expect("THE BUFFER IS LOCKED BY ANOTHER THREAD")
        .clone()
}

#[test]
fn the_tracing_output_does_not_contain_the_secret() {
    let (collector, output) = Collector::new();
    let s = Secret::new(MARKER);

    // `with_default`, not `set_global_default`: a subscriber is **per thread**, so
    // every test in a parallel `cargo test` has its own buffer. A global
    // subscriber is set once per process, so only the first test could set it and
    // the others would write into its buffer (or into nothing at all).
    tracing::subscriber::with_default(collector, || {
        tracing::debug!(?s, "the state of the secret");
    });

    let captured = read_buffer(&output);
    assert_clean("tracing::debug!(?s)", &captured);
    // A positive control: the field has **really** gone through the catching and
    // `Debug`. Without this assert the check "the marker is not in the buffer"
    // would be meaningless on an empty buffer — that is, it would claim that
    // there is no leak from a catching that never even happened.
    //
    // The order is deliberate: `assert_clean` goes **before** the control. When
    // the secret leaks, the message that has to be seen is the message about the
    // leak; the control would fail first and report "the field did not go through
    // `Debug`", which would be **false** — the field did go through, it only
    // printed the raw value.
    assert!(
        captured.contains("s=«redacted»"),
        "`?s` did not go through `Visit::record_debug` — only this was caught:\n{captured}"
    );
    assert!(
        captured.contains("the state of the secret"),
        "the message of the event was not caught — only this was caught:\n{captured}"
    );
}

#[test]
fn a_tracing_event_with_a_nested_structure_does_not_contain_the_secret() {
    // A structure that holds a `Secret` — a realistic fault is not `?s`, but
    // `?s session` where `password` is one of the fields. The derived `Debug`
    // calls `Secret::Debug` for that field, so the line has to stay clean here
    // too.
    #[derive(Debug)]
    #[allow(dead_code, reason = "the fields are only read through Debug")]
    struct Session {
        alias: String,
        port: u16,
        password: Secret,
    }

    let (collector, output) = Collector::new();
    let session = Session {
        alias: "legacy-1".into(),
        port: 22,
        password: Secret::new(MARKER),
    };

    tracing::subscriber::with_default(collector, || {
        // A span and an event: both catch the same structure, and both are
        // printed.
        let span = tracing::info_span!("connection", ?session);
        span.in_scope(|| tracing::info!(?session, "the session is open"));
    });

    let captured = read_buffer(&output);
    assert_clean("tracing::info!(?session) in a span", &captured);
    assert!(
        captured.contains("password: «redacted»"),
        "the field `password` did not go through `Debug` neither in the span nor in \
         the event — only this was caught:\n{captured}"
    );
    // The non-secret fields have to be caught: otherwise the check "there is no
    // marker" would hold for a structure that was not printed at all.
    assert!(
        captured.contains("alias: \"legacy-1\""),
        "the remaining fields have to be caught (the output is broken or the \
         catching does not work):\n{captured}"
    );
    assert!(
        captured.contains("span connection"),
        "the span is not printed — the fields of the span go the same path as the \
         fields of the event:\n{captured}"
    );
}

#[test]
fn the_tracing_output_stays_clean_through_vault_faults() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("v.bin");
    let mut v = Vault::create(path.clone(), "master").expect("the creation of the vault");
    v.set(
        &SecretKey::ssh("192.0.2.82", 22, "root"),
        &Secret::new(MARKER),
    )
    .expect("the write of the secret");
    v.save().expect("the saving");

    let (collector, output) = Collector::new();
    let master = Secret::new(MARKER);
    tracing::subscriber::with_default(collector, || {
        // Both formats of the fault, as in the real code: `%` (Display, the
        // message) and `?` (Debug, the variant), with the master password that was
        // tried.
        match Vault::open(&path, Some("wrong-master")) {
            Ok(opened) => tracing::error!(?opened, ?master, "the vault is open"),
            Err(error) => tracing::error!(
                message = %error,
                details = ?error,
                ?master,
                "opening the vault failed"
            ),
        }
    });

    let captured = read_buffer(&output);
    assert_clean("a tracing fault of the vault", &captured);
    assert!(
        captured.contains("message=vault file did not authenticate"),
        "the message of the fault was not caught through `Display` — only this was \
         caught:\n{captured}"
    );
    assert!(
        captured.contains("details=Unauthenticated"),
        "the fault was not caught through `Debug` — only this was caught:\n{captured}"
    );
    assert!(
        captured.contains("master=«redacted»"),
        "the master password did not go through `Debug` — only this was caught:\n{captured}"
    );
}
