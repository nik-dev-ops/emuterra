//! The audit record of one edit of a server account's keys: the host, the
//! account edited, the account connected as, the operation and the
//! fingerprint — and never the key material or a secret.
//!
//! The record is a `tracing` event at the info level, the same channel as the
//! other facts the product writes to its log. The fields are sanitised before
//! they are recorded because the host and the account names come from text
//! the person or the server supplied.

use crate::remote_keys::parse::sanitise_for_display;

/// Records one finished edit.
///
/// `operation` is `add` or `remove`; `fingerprints` are the `SHA256:...` of
/// the key added (one) or the keys removed (one per line that went).
pub fn record_edit(
    host: &str,
    account: &str,
    connected_as: &str,
    operation: &str,
    fingerprints: &[String],
) {
    let host = sanitise_for_display(host, 200);
    let account = sanitise_for_display(account, 64);
    let connected_as = sanitise_for_display(connected_as, 64);
    let fingerprints = fingerprints
        .iter()
        .take(100)
        .map(|fp| sanitise_for_display(fp, 120))
        .collect::<Vec<_>>()
        .join(",");
    tracing::info!(
        target: "emuterra::server_keys",
        host = %host,
        account = %account,
        connected_as = %connected_as,
        operation = %operation,
        fingerprint = %fingerprints,
        "server keys edit"
    );
}

#[cfg(test)]
pub(crate) mod capture {
    use std::fmt::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    use tracing::field::{Field, Visit};
    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Metadata, Subscriber};

    struct Collector {
        output: Arc<Mutex<String>>,
        next_span: AtomicU64,
    }

    struct Fields<'a>(&'a mut String);

    impl Visit for Fields<'_> {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            let _ = write!(self.0, "{}={:?} ", field.name(), value);
        }
    }

    impl Subscriber for Collector {
        fn enabled(&self, _meta: &Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _attrs: &Attributes<'_>) -> Id {
            Id::from_u64(self.next_span.fetch_add(1, Ordering::Relaxed))
        }

        fn record(&self, _span: &Id, _values: &Record<'_>) {}

        fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

        fn event(&self, event: &Event<'_>) {
            let meta = event.metadata();
            let mut out = self.output.lock().unwrap_or_else(|e| e.into_inner());
            let _ = write!(out, "{} {}: ", meta.level(), meta.target());
            event.record(&mut Fields(&mut out));
            out.push('\n');
        }

        fn enter(&self, _span: &Id) {}

        fn exit(&self, _span: &Id) {}
    }

    /// Runs `work` under a per-thread subscriber and returns what it logged.
    pub(crate) fn capture(work: impl FnOnce()) -> String {
        let output = Arc::new(Mutex::new(String::new()));
        let collector = Collector {
            output: Arc::clone(&output),
            next_span: AtomicU64::new(1),
        };
        tracing::subscriber::with_default(collector, work);
        let text = output.lock().unwrap_or_else(|e| e.into_inner()).clone();
        text
    }
}

#[cfg(test)]
mod tests {
    use super::capture::capture;

    #[test]
    fn an_edit_records_the_host_accounts_operation_and_fingerprint() {
        let fingerprint = "SHA256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string();
        let captured = capture(|| {
            super::record_edit(
                "web-01",
                "deploy",
                "root",
                "add",
                std::slice::from_ref(&fingerprint),
            );
            super::record_edit(
                "web-02",
                "deploy",
                "deploy",
                "remove",
                std::slice::from_ref(&fingerprint),
            );
        });
        assert!(
            captured.contains("emuterra::server_keys") && captured.contains("server keys edit"),
            "{captured}"
        );
        assert!(
            captured.contains("host=web-01")
                && captured.contains("account=deploy")
                && captured.contains("connected_as=root")
                && captured.contains("operation=add")
                && captured.contains(&format!("fingerprint={fingerprint}")),
            "{captured}"
        );
        assert!(
            captured.contains("host=web-02")
                && captured.contains("connected_as=deploy")
                && captured.contains("operation=remove"),
            "{captured}"
        );
        assert!(
            !captured.contains("PRIVATE KEY") && !captured.contains("ssh-ed25519"),
            "never key material: {captured}"
        );
    }

    #[test]
    fn control_characters_in_a_name_are_sanitised_out() {
        let captured = capture(|| {
            super::record_edit(
                "web\r\n\u{202e}01",
                "deploy",
                "root",
                "add",
                &["SHA256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string()],
            );
        });
        assert!(
            !captured.contains('\r') && !captured.contains('\u{202e}'),
            "{captured}"
        );
        assert!(captured.contains("host=web"), "{captured}");
    }
}
