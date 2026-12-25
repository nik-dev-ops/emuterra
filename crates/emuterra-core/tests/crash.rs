//! The **crash file** and the **telemetry position**.
//!
//! ## What is proved here
//!
//! Four claims:
//!
//! 1. **`a_report_holds_no_home_path_and_no_host`** — the report is a file a
//!    person sends to somebody else, so the person's directory and the names
//!    of their machines must not be in it. The claim is made **over the
//!    bytes** of the written file and not over a function's return value.
//! 2. **`nothing_is_sent_by_default`** — the position is `off`, and the
//!    module holds **no network code at all** (a source scan, so the claim is
//!    about the shipped module and not about a promise).
//! 3. **`a_report_is_shown_before_it_is_sent`** — the plan for `ask` carries
//!    the report itself, and the enum has **no** arm that means "sent": the
//!    exhaustive match in this file is what proves it.
//! 4. **a panic writes a file** — the hook, over a real panic.
//!
//! Every fixture here is written by the test: an example host name
//! (`web-1`) and an address from RFC 5737's documentation range
//! (`192.0.2.10`). **No real host and no real home directory** is read.

use std::path::{Path, PathBuf};

use emuterra_core::crash::{
    install, list, plan_send, BuildInfo, CrashError, CrashReport, CrashReports, Redactor, SendPlan,
    TelemetrySettings, REDACTED,
};
use emuterra_session::Settings;

/// The build a report names.
fn build() -> BuildInfo {
    BuildInfo::new("0.1.0", "abc1234")
}

/// A report whose message, place and backtrace all carry what must not leave
/// the machine.
fn report_with_secrets(home: &Path, backtrace: &str) -> CrashReport {
    CrashReport::new(
        "the host web-1 refused the connection to 192.0.2.10",
        Some(format!("{}:42", home.join("src").join("main.rs").display())),
        backtrace.to_string(),
        build(),
    )
}

/// The ssh config of the fixture: one host, one address.
fn write_config(home: &Path) -> PathBuf {
    let config = home.join(".ssh").join("config");
    std::fs::create_dir_all(config.parent().expect("the config has a parent")).expect("the dir");
    std::fs::write(
        &config,
        "Host web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 22\n",
    )
    .expect("the config is written");
    config
}

/// The home directory of the fixture, with the config in it.
fn fixture_home(dir: &tempfile::TempDir) -> PathBuf {
    let home = dir.path().join("home").join("tester");
    std::fs::create_dir_all(&home).expect("the home is made");
    write_config(&home);
    home
}

/// The report is a file a person sends to somebody else, so the person's
/// directory and the names of their machines must not be in it. The claim is
/// made over the **bytes of the written file**, because that is what leaves
/// the machine.
#[test]
fn a_report_holds_no_home_path_and_no_host() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let home = fixture_home(&dir);
    let config = home.join(".ssh").join("config");

    let mut redactor = Redactor::with_home(&home);
    // The names the program knows: the ones the ssh config names.
    redactor.hide_configured_hosts(&config);

    let backtrace = format!(
        "0: {}/crates/emuterra-core/src/crash.rs:120\n1: {}/crates/emuterra-ui/src/main.rs:9",
        home.display(),
        home.display()
    );
    let report = report_with_secrets(&home, &backtrace);

    let crashes = dir.path().join("crashes");
    let path = report
        .write(&crashes, &redactor)
        .expect("the report is written");
    let bytes = std::fs::read_to_string(&path).expect("the report is read back");

    assert!(
        !bytes.contains(&home.to_string_lossy().to_string()),
        "the report holds the home path:\n{bytes}"
    );
    assert!(
        !bytes.contains("web-1"),
        "the report holds the host name:\n{bytes}"
    );
    assert!(
        !bytes.contains("192.0.2.10"),
        "the report holds the address:\n{bytes}"
    );
    // And it says that something was there: a report with the name simply
    // missing reads like a report about a machine with no hosts.
    assert!(
        bytes.contains(REDACTED),
        "the report does not say that a name was there:\n{bytes}"
    );
    // The facts about the crash are still in it — a report that hid
    // everything would be useless.
    assert!(bytes.contains("emt crash report"), "{bytes}");
    assert!(bytes.contains("0.1.0"), "the version is in it: {bytes}");
    assert!(bytes.contains("abc1234"), "the commit is in it: {bytes}");
    assert!(bytes.contains("the host"), "the panic is in it: {bytes}");
}

/// The **home path** alone is enough — a report that hides the host but keeps
/// the directory is a report that names the person's machine.
#[test]
fn the_home_path_alone_is_hidden() {
    let redactor = Redactor::with_home("/home/tester");
    let out = redactor.redact("at /home/tester/.ssh/config and /home/tester/notes.txt");
    assert!(!out.contains("/home/tester"), "{out}");
    assert!(out.contains("~/.ssh/config"), "{out}");
    assert!(out.contains("~/notes.txt"), "{out}");
}

/// The names the program is **told** are hidden, and a name that is a prefix
/// of another one does not leave the rest of it behind.
#[test]
fn the_names_the_program_knows_are_hidden() {
    let mut redactor = Redactor::with_home("/home/tester");
    redactor.hide("web-1");
    redactor.hide("web-1.example.com");
    let out = redactor.redact("web-1.example.com and web-1 and webby");
    assert!(!out.contains("example.com"), "{out}");
    assert!(!out.contains("web-1"), "{out}");
    // A name that is only a **prefix** of another word is not a name.
    assert!(out.contains("webby"), "{out}");
}

/// An **address** is a host, and the program redacts it even when nobody told
/// it the name.
#[test]
fn an_address_is_hidden_even_when_nobody_named_it() {
    let redactor = Redactor::with_home("/home/tester");
    let out = redactor.redact("connected to 192.0.2.10 and 2001:db8::1 today.");
    assert!(!out.contains("192.0.2.10"), "{out}");
    assert!(!out.contains("2001:db8::1"), "{out}");
    assert!(out.contains(REDACTED), "{out}");
    // A version and a time are **not** addresses, and a report that lost them
    // would be a worse report.
    let kept = redactor.redact("version 0.1.0 at 12:34:56");
    assert!(kept.contains("0.1.0"), "{kept}");
    assert!(kept.contains("12:34:56"), "{kept}");
}

/// **Nothing is sent by default** — and the module has no network code at all.
#[test]
fn nothing_is_sent_by_default() {
    let settings = Settings::default();
    let position = TelemetrySettings::from_settings(&settings);
    assert!(
        !position.enabled,
        "the default position is that nothing is sent"
    );
    assert_eq!(
        position.crash_reports,
        CrashReports::Off,
        "the default reporter is off"
    );

    let report = CrashReport::new("a panic", None, "a backtrace", build());
    let plan = plan_send(&position, &report, &Redactor::default());
    match plan {
        SendPlan::Keep { reason } => {
            assert!(!reason.is_empty(), "the refusal says why: {reason}");
        }
        SendPlan::Show { .. } => {
            panic!("the report would be shown with the reporter off")
        }
    }

    // And the **module** holds no network code: the claim is about the
    // shipped module and not about a promise in a document.
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/crash.rs"))
        .expect("the module's own source is readable");
    for needle in [
        "TcpStream",
        "UdpSocket",
        "std::net",
        "ureq",
        "reqwest",
        "hyper",
        "http://",
        "https://",
    ] {
        assert!(
            !source.contains(needle),
            "the crash module holds `{needle}`: it must not be able to send anything"
        );
    }
}

/// **A report is shown before it is sent** — and there is no "sent" to speak
/// of: the plan has two arms, and this match is exhaustive, so a third arm
/// would have to be answered for here.
#[test]
fn a_report_is_shown_before_it_is_sent() {
    let position = TelemetrySettings {
        enabled: true,
        crash_reports: CrashReports::Ask,
    };
    let report = CrashReport::new("the panic", None, "the backtrace", build());
    let plan = plan_send(&position, &report, &Redactor::default());
    match plan {
        SendPlan::Show { report, note } => {
            assert!(
                report.contains("emt crash report"),
                "the report that is shown is the report:\n{report}"
            );
            assert!(!note.is_empty(), "the note says what happens next");
        }
        SendPlan::Keep { reason } => {
            panic!("the report was kept and not shown: {reason}")
        }
    }

    // And with the telemetry **off**, the reporter's own setting does not
    // matter: the position is the master switch.
    let off = TelemetrySettings {
        enabled: false,
        crash_reports: CrashReports::Ask,
    };
    let plan = plan_send(&off, &report, &Redactor::default());
    assert!(
        matches!(plan, SendPlan::Keep { .. }),
        "nothing is sent while the telemetry is off"
    );
}

/// The **position** the program states in its own words.
#[test]
fn the_position_is_stated_in_words() {
    let off = TelemetrySettings::from_settings(&Settings::default());
    assert!(
        off.position().contains("sends nothing"),
        "{}",
        off.position()
    );
    let on = TelemetrySettings {
        enabled: true,
        crash_reports: CrashReports::Ask,
    };
    assert!(on.position().contains("shown"), "{}", on.position());
}

/// A report holds **no terminal content and no setting's value**: it is a
/// fact about the crash, not a transcript of the session.
#[test]
fn the_report_holds_no_terminal_content_and_no_setting_value() {
    let mut settings = Settings::default();
    settings
        .set("terminal.font_family", "MARKER-FONT")
        .expect("the setting is written");
    let report = CrashReport::new("the panic", None, "a backtrace", build());
    let bytes = report.render(&Redactor::default());
    assert!(!bytes.contains("MARKER-FONT"), "{bytes}");
    // And the type has no field that could hold one: the report is built from
    // the panic's message, its place, its backtrace and the build — nothing
    // else, and nothing that anybody could add to it by accident.
    assert!(!bytes.contains("terminal"), "{bytes}");
}

/// The file is named after the **time** of the crash, is **owner-only**, and
/// two crashes in the same second do not overwrite one another.
#[test]
fn the_crash_file_is_named_after_the_time_and_is_owner_only() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let crashes = dir.path().join("crashes");
    let redactor = Redactor::with_home("/home/tester");

    let mut first = CrashReport::new("the first panic", None, "a backtrace", build());
    let mut second = CrashReport::new("the second panic", None, "a backtrace", build());
    // The same second, on purpose.
    first.at_unix = 1_700_000_000;
    second.at_unix = 1_700_000_000;

    let one = first.write(&crashes, &redactor).expect("written");
    let two = second.write(&crashes, &redactor).expect("written");
    assert_ne!(one, two, "the second crash overwrote the first");
    assert!(
        one.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("20231114-")),
        "the file is named after the time: {:?}",
        one.file_name()
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&one)
            .expect("the file is there")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "the report is not owner-only: {mode:o}"
        );
    }

    // And the directory holds both, oldest first.
    let files = list(&crashes);
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files[0].bytes > 0, "the file holds something");
}

/// A **panic** writes the file. The hook is the product's, over a real panic.
#[test]
fn a_panic_writes_a_crash_file() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let crashes = dir.path().join("crashes");
    let mut redactor = Redactor::with_home(dir.path().join("home").join("tester"));
    redactor.hide("web-1");
    install(&crashes, build(), redactor).expect("the hook is installed");

    let result = std::panic::catch_unwind(|| {
        panic!("a panic with the marker MARKER-PANIC in it");
    });
    assert!(result.is_err(), "the panic happened");

    let files = list(&crashes);
    assert_eq!(files.len(), 1, "the panic wrote one file: {files:?}");
    let bytes = std::fs::read_to_string(&files[0].path).expect("the report is read back");
    assert!(bytes.contains("MARKER-PANIC"), "{bytes}");
    assert!(bytes.contains("version: 0.1.0"), "{bytes}");

    // A second installation is refused: two hooks would write two files for
    // one crash.
    let again = install(&crashes, build(), Redactor::default());
    assert_eq!(again, Err(CrashError::AlreadyInstalled));
}

/// The **draft** names the file to attach and says that nothing was sent.
#[test]
fn the_draft_names_the_file_and_sends_nothing() {
    let report = CrashReport::new("the panic", None, "the backtrace", build());
    let text = report.render(&Redactor::default());
    let path = PathBuf::from("/tmp/crashes/20261022-134501.txt");
    let draft = emuterra_core::crash::draft(&path, &text, &build());
    assert!(draft.contains("Subject:"), "{draft}");
    assert!(draft.contains("20261022-134501.txt"), "{draft}");
    assert!(draft.contains("the panic"), "{draft}");
}

/// A credential in a panic message is removed by its shape.
#[test]
fn credentials_are_removed_by_shape() {
    let out = emuterra_core::crash::redact_credentials(
        "panic: Config { password: \"hunter22\", user: x } token=abcdef12 Bearer abcdefghij1 sk-abcdefghijkl",
    );
    for leak in ["hunter22", "abcdef12", "abcdefghij1", "sk-abcdefghijkl"] {
        assert!(!out.contains(leak), "{leak} leaked: {out}");
    }
    assert!(out.contains("user: x"));
}
