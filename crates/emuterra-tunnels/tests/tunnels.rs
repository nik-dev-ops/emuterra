//! The tunnels crate: the model, the state machine and the three settings it
//! reads.
//!
//! Every test here is a **claim a person can make** about the tunnels:
//!
//! * a tunnel starts pending and becomes running;
//! * a tunnel that cannot bind is **failed with the reason**;
//! * a bind outside the loopback is refused without a confirmation;
//! * the default bind is the loopback;
//! * the manager refuses more tunnels than the maximum;
//! * the settings are read out of the schema;
//! * and the crate depends on the settings schema and on **nothing else**.
//!
//! And the rules the **guards** keep, which are the rules a session depends
//! on: a tunnel that is up is not reset by a second `start`, a refusal is not
//! a failure, an event that cannot happen is refused, and a failure that
//! arrives after a stop closes nothing.
//!
//! Nothing here opens a socket, spawns a thread or reads a clock: the state
//! machine is **sans-IO**, so every rule below is reachable with no network,
//! no server and no waiting.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use emuterra_session::Settings;
use emuterra_tunnels::{
    bind_kind, bind_ok, is_loopback, BindKind, Exposure, FailureKind, TunnelError, TunnelKind,
    TunnelManager, TunnelSettings, TunnelSpec, TunnelState,
};

/// A manager with the schema's own defaults.
fn manager() -> TunnelManager {
    TunnelManager::new(TunnelSettings::from_settings(&Settings::default()))
}

/// A local tunnel on `web-1`, named `logs`.
fn logs_tunnel() -> TunnelSpec {
    TunnelSpec::new("logs", TunnelKind::Local, "web-1").with_port(8080)
}

/// The tunnel goes up: pending → starting → running.
///
/// The three states are three separate facts, and the test says all three:
/// a manager that jumped from *pending* straight to *running* would be a
/// manager that reported a tunnel open before anything was opened.
#[test]
fn a_tunnel_starts_pending_and_becomes_running() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m.add(logs_tunnel()).expect("the tunnel is added");

    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Pending),
        "a tunnel that was only added is pending"
    );

    m.start(id, false)
        .expect("the default bind is the loopback");
    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Starting),
        "a started tunnel is starting — it is not running until the listener is up"
    );

    let now = Instant::now();
    m.on_connected(id, now).expect("the tunnel is starting");
    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Running),
        "a tunnel whose listener is up is running"
    );

    let view = m.view(id).expect("the tunnel exists");
    assert_eq!(view.name, "logs");
    assert_eq!(view.kind, TunnelKind::Local);
    assert_eq!(view.session, "web-1");
    assert_eq!(view.port, 8080);
    assert_eq!(view.running_since, Some(now));
    assert_eq!(m.snapshot().len(), 1);
}

/// A tunnel that cannot bind is **failed with the reason**.
///
/// The two halves are the claim: *failed* and *with the reason*. A tunnel
/// that stayed pending after it failed would leave the person waiting for
/// something that will never happen, and a failure without a reason sends
/// them to the wrong place.
#[test]
fn a_tunnel_that_cannot_bind_is_failed_with_the_reason() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m.add(logs_tunnel()).expect("the tunnel is added");

    m.start(id, false)
        .expect("the default bind is the loopback");
    m.on_failure(
        id,
        Instant::now(),
        FailureKind::Permanent,
        "the port 8080 was taken",
    )
    .expect("the tunnel is starting");

    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Failed),
        "a tunnel that cannot bind is failed, not pending"
    );
    let view = m.view(id).expect("the tunnel exists");
    let reason = view.reason.expect("a failed tunnel carries its reason");
    assert!(
        reason.contains("8080"),
        "the panel's reason names the port: {reason}"
    );
}

/// A bind outside the loopback is refused **without the confirmation**.
///
/// The three cases are the three answers: the loopback needs nothing, the
/// outside-the-loopback needs a confirmation, and the confirmation is what
/// turns the refusal into an allowance.
#[test]
fn a_bind_outside_the_loopback_is_refused_without_the_confirmation() {
    let _watch = emuterra_tunnels::stall::watch();
    assert!(
        bind_ok("127.0.0.1", false).is_ok(),
        "the loopback needs no confirmation"
    );
    assert!(
        bind_ok("0.0.0.0", true).is_ok(),
        "a confirmed bind outside the loopback is allowed"
    );
    let refused = bind_ok("0.0.0.0", false).expect_err("without a confirmation it is refused");
    assert!(
        refused.contains("loopback"),
        "the reason says what is wrong: {refused}"
    );
    assert!(
        refused.contains("0.0.0.0"),
        "the reason names the bind: {refused}"
    );
}

/// The default bind is the loopback.
///
/// The claim is about the **schema's** default and not about a copy of it: the
/// test reads the settings and asks the program's own `is_loopback`, so a
/// change of the default in `defaults.rs` is seen by this test.
#[test]
fn the_default_bind_is_the_loopback() {
    let _watch = emuterra_tunnels::stall::watch();
    let settings = TunnelSettings::from_settings(&Settings::default());
    assert_eq!(
        settings.default_bind(),
        "127.0.0.1",
        "the schema's own default for `tunnels.default_bind`"
    );
    assert!(
        is_loopback(settings.default_bind()),
        "the default bind is the loopback, so a tunnel is not a service on the network"
    );

    // And the default is what a spec that names no bind uses.
    let mut m = manager();
    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    let view = m.view(id).expect("the tunnel exists");
    assert_eq!(view.bind, settings.default_bind());
    assert_eq!(
        view.exposure,
        Exposure::Local,
        "a tunnel with the default bind is not exposed"
    );
    assert!(
        view.warning.is_none(),
        "a tunnel with the default bind has nothing to warn about"
    );
}

/// The manager refuses more tunnels than the maximum.
///
/// The limit is on the tunnels that are **up** (`tunnels.max_parallel` is
/// "how many tunnels at the same time"), so the test brings two of them up
/// and asks for a third.
///
/// The refusal is **not** a failure of the third tunnel: the tunnel stays
/// pending, because it was the limit that was full and not the tunnel.
#[test]
fn the_manager_refuses_more_tunnels_than_the_maximum() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut settings = Settings::default();
    settings
        .set("tunnels.max_parallel", "2")
        .expect("the key is in the schema");
    let mut m = TunnelManager::new(TunnelSettings::from_settings(&settings));
    assert_eq!(m.settings().max_parallel(), 2);

    let first = m.add(logs_tunnel()).expect("the tunnel is added");
    let second = m
        .add(TunnelSpec::new("db", TunnelKind::Local, "db-1"))
        .expect("the tunnel is added");
    let third = m
        .add(TunnelSpec::new("proxy", TunnelKind::Dynamic, "db-1"))
        .expect("the tunnel is added");

    m.start(first, false).expect("there is room");
    m.on_connected(first, Instant::now())
        .expect("the tunnel is starting");
    m.start(second, false).expect("there is still room");
    m.on_connected(second, Instant::now())
        .expect("the tunnel is starting");

    let refused = m
        .start(third, false)
        .expect_err("the parallel limit is full");
    assert_eq!(
        refused,
        TunnelError::TooManyRunning { max: 2 },
        "the refusal names the limit"
    );
    assert_eq!(
        m.state_of(third),
        Some(TunnelState::Pending),
        "a tunnel refused by the limit is pending, not failed"
    );
}

/// The settings are read out of the schema.
///
/// All three keys, and the values are the ones a person wrote — not the
/// schema's defaults, and not copies of them.
#[test]
fn the_settings_are_read_from_the_schema() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut settings = Settings::default();
    settings
        .set("tunnels.default_bind", "0.0.0.0")
        .expect("the key is in the schema");
    settings
        .set("tunnels.max_parallel", "3")
        .expect("the key is in the schema");
    settings
        .set("tunnels.expose_bind_warning", "false")
        .expect("the key is in the schema");

    let read = TunnelSettings::from_settings(&settings);
    assert_eq!(read.default_bind(), "0.0.0.0");
    assert_eq!(read.max_parallel(), 3);
    assert!(!read.expose_bind_warning());

    // And the warning follows the setting: with the warning off, an exposed
    // bind is still refused without a confirmation (the refusal is not the
    // warning), but the panel does not carry the warning sentence.
    let mut m = TunnelManager::new(read);
    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    let view = m.view(id).expect("the tunnel exists");
    assert_eq!(
        view.exposure,
        Exposure::OnTheNetwork,
        "the bind is outside the loopback and the view says so"
    );
    assert!(
        view.warning.is_none(),
        "the warning is off, so the view carries no warning sentence"
    );
}

/// The crate depends on the settings schema and on **nothing else**.
///
/// The rule is the crate's own and it is checked on the **real manifest**, so
/// it is a check and not a comment: a `russh` dependency written into the
/// manifest tomorrow would be caught here.
///
/// The one allowed `emuterra-*` crate is the settings schema. The SSH stack
/// is **allowed** and not **required** — the rule is a ceiling and not
/// a floor — and it is not there today, because nothing in this crate opens a
/// channel yet and a dependency nothing uses multiplies every consumer's
/// closure by seven for nothing.
///
/// `tokio` is not there either, and it is the same rule: a state machine that
/// awaits is a state machine whose decisions can only be tested with real
/// timing.
///
/// **The rule is about the product's closure, and a dev-dependency is not
/// part of it.** `tokio` is a **dev-dependency** of this crate since the
/// pump: the pump's **tests** run over `tokio::io::duplex`, and a
/// dev-dependency is used by the tests and by nothing that ships. So the
/// reader below looks at the **`[dependencies]`** section (and the
/// target-specific ones) and **not** at the dev-dependencies — a guard that
/// could not tell the two apart would fail a crate that is correct.
#[test]
fn the_crate_depends_on_the_settings_schema_and_on_nothing_else() {
    let _watch = emuterra_tunnels::stall::watch();
    let manifest = manifest_path();
    let text = std::fs::read_to_string(&manifest)
        .unwrap_or_else(|e| panic!("the manifest is readable: {e}"));
    let deps = dependency_names(&text);

    assert!(
        !deps.contains("russh"),
        "the SSH protocol is the stack's business and this crate's business is the model \
         of a tunnel: the manifest names `russh` directly. Dependencies: {deps:?}"
    );
    assert!(
        !deps.contains("tokio"),
        "the model is sans-IO: the time is an argument and the decisions are made without \
         waiting. Dependencies: {deps:?}"
    );

    let ours: BTreeSet<String> = deps
        .iter()
        .filter(|d| d.starts_with("emuterra-"))
        .cloned()
        .collect();
    let allowed: BTreeSet<&str> = ["emuterra-session"].into_iter().collect();
    for name in &ours {
        assert!(
            allowed.contains(name.as_str()),
            "`{name}` is not one of the crates this crate may depend on \
             ({allowed:?}). Dependencies: {deps:?}"
        );
    }
    assert!(
        ours.contains("emuterra-session"),
        "the crate depends on the settings schema — every number it uses comes from \
         `settings.toml`. Dependencies: {deps:?}"
    );
}

/// The path of this crate's own manifest.
fn manifest_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")
}

/// The names of the packages the manifest depends on **for the product**.
///
/// The reader is a **line scanner** and not a TOML parser: `toml` is a
/// dependency of `emuterra-session` and not of this crate, and a test that
/// added a dependency to read a manifest would be a test that changed the
/// closure it measures.
///
/// **Only the sections that enter the product's closure are read** — the
/// `[dependencies]` table and the target-specific ones. The
/// `[dev-dependencies]` and `[build-dependencies]` tables are **not** read:
/// neither of them is linked into what ships, so a crate that names `tokio`
/// for its **tests** is correct and a guard that could not tell the two apart
/// would fail it. A rule that looked at one section and not the others would
/// be a rule with a hole in it — so the *product's* sections are all of them.
///
/// A name written `russh.workspace = true` is the **same** dependency, so the
/// suffix is stripped: the scanner reads the text before the `=`, and a rule
/// that a one-word suffix slipped past would be a rule with a hole in it.
fn dependency_names(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut in_deps = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_deps = section_is_dependencies(line);
            continue;
        }
        if !in_deps {
            continue;
        }
        let Some((name, _)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim().trim_matches('"');
        let name = name.split('.').next().unwrap_or(name);
        if name.is_empty() {
            continue;
        }
        out.insert(name.to_string());
    }
    out
}

/// Whether a section header names a table of dependencies that enter the
/// **product's** closure.
///
/// The dev- and build-dependencies are **not** part of it: neither of them is
/// linked into what ships. The target-specific tables are — `[target.'…'.
/// dependencies]` is a product dependency, and `[target.'…'.dev-dependencies]`
/// is not.
fn section_is_dependencies(header: &str) -> bool {
    let header = header.trim_matches(|c| c == '[' || c == ']');
    if header.ends_with("dev-dependencies") || header.ends_with("build-dependencies") {
        return false;
    }
    header.ends_with("dependencies")
}

// ── the guards ───────────────────────────────────────────────────────────────

/// A tunnel that is up is **not** reset by a second `start`.
///
/// The second `start` of a running tunnel used to be accepted: the state went
/// back to *starting*, the uptime was lost, and the caller opened a **second**
/// listener on the same port — that listener failed, and the tunnel was marked
/// *failed* while the first one was still running.
///
/// The refusal is the answer, and not an explicit `restart`: the panel's
/// *Start* button and the autostart path must not be able to reset a tunnel
/// that is carrying traffic. A **restart** is two calls — `stop`, then
/// `start` — so that the caller closes the old listener in between.
#[test]
fn a_running_tunnel_is_not_restarted_by_a_second_start() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    m.start(id, false)
        .expect("the default bind is the loopback");
    let now = Instant::now();
    m.on_connected(id, now).expect("the tunnel is starting");

    let refused = m
        .start(id, false)
        .expect_err("a tunnel that is up is not started again");
    match &refused {
        TunnelError::NotAllowed { state, event, .. } => {
            assert_eq!(*state, TunnelState::Running);
            assert_eq!(*event, "be started");
        }
        other => panic!("the refusal names the state, and it was {other:?}"),
    }

    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Running),
        "the tunnel is still running"
    );
    let view = m.view(id).expect("the tunnel exists");
    assert_eq!(
        view.running_since,
        Some(now),
        "the uptime of a tunnel that is up is not lost"
    );
}

/// The answer does not depend on the limit.
///
/// The parallel limit counts the tunnels that are **up**, and the tunnel that
/// is being started is not one of them — it is one that *will* be. The count
/// used to include it, so the same operation gave two different answers: with
/// the limit 1 the only tunnel there is could not be started again, and with
/// the limit 2 it could.
#[test]
fn the_answer_does_not_depend_on_the_limit() {
    let _watch = emuterra_tunnels::stall::watch();
    for limit in ["1", "2", "8"] {
        let mut settings = Settings::default();
        settings
            .set("tunnels.max_parallel", limit)
            .expect("the key is in the schema");
        let mut m = TunnelManager::new(TunnelSettings::from_settings(&settings));
        let id = m.add(logs_tunnel()).expect("the tunnel is added");
        m.start(id, false).expect("there is room");
        m.on_connected(id, Instant::now())
            .expect("the tunnel is starting");

        let refused = m
            .start(id, false)
            .expect_err("a tunnel that is up is not started again");
        assert!(
            matches!(refused, TunnelError::NotAllowed { .. }),
            "with the limit {limit} the refusal is the same one: {refused:?}"
        );
    }
}

/// A refused bind is **not** a failure, and it changes nothing.
///
/// The person was asked "may this tunnel listen on the network?" and declined.
/// That is not a tunnel that failed, and it must not close the session — the
/// opposite of what `exit_on_failure` is for.
///
/// The **query** must not mutate the state either: `start(id, false)` is how
/// a caller asks "may I?", and a caller that asks must not change the
/// answer.
#[test]
fn a_refused_bind_leaves_the_tunnel_pending_and_closes_no_session() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m
        .add(
            logs_tunnel()
                .with_bind("0.0.0.0")
                .with_exit_on_failure(true),
        )
        .expect("the tunnel is added");

    let refused = m
        .start(id, false)
        .expect_err("the bind is outside the loopback");
    match &refused {
        TunnelError::BindRefused { bind, reason } => {
            assert_eq!(bind, "0.0.0.0");
            assert!(
                reason.contains("0.0.0.0"),
                "the reason names the bind that was refused: {reason}"
            );
        }
        other => panic!("a refused bind is a BindRefused, and it was {other:?}"),
    }

    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Pending),
        "a tunnel that was never started is pending, not failed"
    );
    assert!(
        m.sessions_to_close().is_empty(),
        "a person who declined to expose a tunnel closes no session"
    );
    assert!(
        m.take_sessions_to_close().is_empty(),
        "and there is nothing to take either"
    );
}

/// A report that a tunnel is up is refused unless it is **starting**.
///
/// A tunnel that was stopped, or one that was never started, cannot become
/// running: the report is about a tunnel that is not there, and it would hold
/// a slot of the parallel limit for it.
#[test]
fn a_report_that_a_tunnel_is_up_is_refused_unless_it_is_starting() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m.add(logs_tunnel()).expect("the tunnel is added");

    let refused = m
        .on_connected(id, Instant::now())
        .expect_err("the tunnel was never started");
    assert!(
        matches!(refused, TunnelError::NotAllowed { .. }),
        "the report is refused: {refused:?}"
    );
    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Pending),
        "the tunnel is still pending"
    );

    // And a report that arrives after the stop is refused too.
    m.start(id, false)
        .expect("the default bind is the loopback");
    m.on_connected(id, Instant::now())
        .expect("the tunnel is starting");
    m.stop(id).expect("the tunnel is running");
    let refused = m
        .on_connected(id, Instant::now())
        .expect_err("the tunnel was stopped");
    assert!(
        matches!(refused, TunnelError::NotAllowed { .. }),
        "the late report is refused: {refused:?}"
    );
    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Stopped),
        "a stopped tunnel does not come back to life"
    );
}

/// A failure that arrives after the stop closes no session.
///
/// The old listener dies when the tunnel is stopped, and that death is not a
/// failure of the tunnel — it is the tunnel being shut down on purpose. With
/// `exit_on_failure` it would close the session of a tunnel the person
/// stopped.
#[test]
fn a_failure_after_a_stop_is_refused() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m
        .add(logs_tunnel().with_exit_on_failure(true))
        .expect("the tunnel is added");
    m.start(id, false)
        .expect("the default bind is the loopback");
    m.on_connected(id, Instant::now())
        .expect("the tunnel is starting");
    m.stop(id).expect("the tunnel is running");

    let refused = m
        .on_failure(
            id,
            Instant::now(),
            FailureKind::Transient,
            "the channel died",
        )
        .expect_err("the tunnel was stopped on purpose");
    assert!(
        matches!(refused, TunnelError::NotAllowed { .. }),
        "the late failure is refused: {refused:?}"
    );
    assert_eq!(m.state_of(id), Some(TunnelState::Stopped));
    assert!(
        m.sessions_to_close().is_empty(),
        "a tunnel the person stopped closes no session"
    );
}

// ── the addresses ────────────────────────────────────────────────────────────

/// The **empty** bind is not the loopback.
///
/// It is the one string a socket layer reads as *every interface*, and the
/// model has no way to say "unspecified" — the empty string was silently the
/// safest-looking one.
#[test]
fn the_empty_bind_is_not_the_loopback() {
    let _watch = emuterra_tunnels::stall::watch();
    assert_eq!(bind_kind(""), BindKind::Unspecified);
    assert!(!is_loopback(""));
    assert!(
        bind_ok("", false).is_err(),
        "an unspecified bind is refused without a confirmation"
    );

    // And a default bind that is empty is refused the same way, with the
    // tunnel left pending.
    let mut settings = Settings::default();
    settings
        .set("tunnels.default_bind", "")
        .expect("the key is in the schema");
    let mut m = TunnelManager::new(TunnelSettings::from_settings(&settings));
    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    let refused = m
        .start(id, false)
        .expect_err("the default bind is unspecified");
    assert!(
        matches!(refused, TunnelError::BindRefused { .. }),
        "the refusal names the bind: {refused:?}"
    );
    assert_eq!(m.state_of(id), Some(TunnelState::Pending));
}

/// The whole of `127.0.0.0/8` is the loopback.
///
/// The rule is about the **address** and not about three spellings in a
/// table: a rule that refused `127.0.0.2` with a sentence about *a service on
/// the network* would be wrong about it.
#[test]
fn the_whole_of_the_loopback_range_is_the_loopback() {
    let _watch = emuterra_tunnels::stall::watch();
    for bind in [
        "127.0.0.1",
        "127.0.0.2",
        "127.1.2.3",
        "127.1",
        "::1",
        "::ffff:127.0.0.1",
        "localhost",
    ] {
        assert!(is_loopback(bind), "`{bind}` is the loopback");
    }
    for bind in ["0.0.0.0", "::", "192.0.2.10", "10.0.0.1", "1270.0.0.1"] {
        assert!(!is_loopback(bind), "`{bind}` is not the loopback");
    }
}

// ── the states and the ids ───────────────────────────────────────────────────

/// `Backoff` is the reconnect rule's state, and **the classification** is
/// what puts a tunnel in it.
///
/// The two halves are the claim: a **permanent** failure ends in `Failed` and
/// is not retried, and a **transient** one ends in `Backoff` and waits for
/// the reconnect rule. A state that nothing produces would be a fact the
/// crate must not hide — and the state the reconnect rule uses is declared
/// here, in the same enum, so that the panel and the manager cannot disagree
/// about which states exist.
#[test]
fn the_backoff_state_belongs_to_the_reconnect_rule() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let permanent = m.add(logs_tunnel()).expect("the tunnel is added");
    m.start(permanent, false)
        .expect("the default bind is the loopback");
    m.on_failure(
        permanent,
        Instant::now(),
        FailureKind::Permanent,
        "the port was taken",
    )
    .expect("the tunnel is starting");

    assert_eq!(
        m.state_of(permanent),
        Some(TunnelState::Failed),
        "a permanent failure is not retried, so it ends in `Failed`"
    );

    let transient = m
        .add(TunnelSpec::new("db", TunnelKind::Local, "db-1").with_port(5432))
        .expect("the tunnel is added");
    m.start(transient, false)
        .expect("the default bind is the loopback");
    m.on_failure(
        transient,
        Instant::now(),
        FailureKind::Transient,
        "the connection dropped",
    )
    .expect("the tunnel is starting");

    assert_eq!(
        m.state_of(transient),
        Some(TunnelState::Backoff),
        "a transient failure waits for the reconnect rule"
    );
    assert_eq!(
        TunnelState::Backoff.as_str(),
        "backoff",
        "and the state the reconnect rule uses is declared and named"
    );
    assert!(
        !TunnelState::Backoff.occupies_a_slot(),
        "a tunnel waiting to retry holds no slot of the parallel limit"
    );
}

// ── the exposure ─────────────────────────────────────────────────────────────

/// A `-R` tunnel is exposed on the **server**.
///
/// The exposure of a remote forward is decided on the server, and the
/// server's `GatewayPorts` is a setting the program cannot see — so the view
/// says *on the server* instead of answering the question from the local
/// bind, which is not a listener at all.
#[test]
fn a_remote_tunnel_is_exposed_on_the_server() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m
        .add(
            TunnelSpec::new("db", TunnelKind::Remote, "web-1")
                .with_port(5432)
                .with_target("db-1", 5432)
                .with_gateway_ports(true),
        )
        .expect("the tunnel is added");

    let view = m.view(id).expect("the tunnel exists");
    assert_eq!(
        view.exposure,
        Exposure::OnTheServer,
        "the exposure of a `-R` tunnel is the server's, not this machine's"
    );
    assert!(
        view.gateway_ports,
        "the request to the server is in the view — the flag is not dead"
    );
    assert_eq!(
        view.target_host.as_deref(),
        Some("db-1"),
        "the panel can show where the server will connect"
    );
    assert_eq!(view.target_port, Some(5432));
    let warning = view.warning.expect("the panel is warned about it");
    assert!(
        warning.contains("GatewayPorts"),
        "the warning names the setting the program cannot see: {warning}"
    );
}

// ── the bookkeeping ──────────────────────────────────────────────────────────

/// A failure remembers **when** it happened.
///
/// The time is an argument of the call and it is kept: the failure's own
/// moment is a fact the panel shows, and the reconnect rule will measure
/// its backoff from it.
#[test]
fn a_failure_remembers_when_it_happened() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    m.start(id, false)
        .expect("the default bind is the loopback");
    let now = Instant::now();
    m.on_failure(id, now, FailureKind::Permanent, "the port was taken")
        .expect("the tunnel is starting");

    let view = m.view(id).expect("the tunnel exists");
    assert_eq!(
        view.failed_since,
        Some(now),
        "the view carries the moment of the failure"
    );
    assert_eq!(
        view.running_since, None,
        "and the tunnel is not running any more"
    );
}

/// A clone does not re-issue the ids.
///
/// The number a tunnel is known by never names two tunnels: the counter is
/// shared by the clones, so a clone cannot hand out the id the original is
/// about to hand out.
#[test]
fn a_clone_does_not_re_issue_the_ids() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let first = m.add(logs_tunnel()).expect("the tunnel is added");

    let mut clone = m.clone();
    let from_the_clone = clone
        .add(TunnelSpec::new("db", TunnelKind::Local, "db-1"))
        .expect("the tunnel is added");

    let second = m
        .add(TunnelSpec::new("proxy", TunnelKind::Dynamic, "db-1"))
        .expect("the tunnel is added");

    assert_ne!(
        first, from_the_clone,
        "the clone did not re-issue the first id"
    );
    assert_ne!(
        from_the_clone, second,
        "and the original did not re-issue the clone's id"
    );
    assert_ne!(first, second);
}

/// Two tunnels that are **the same** are refused.
///
/// The panel would show two rows with the same name, the same session and the
/// same port, and nothing else to tell them apart.
#[test]
fn two_tunnels_that_are_the_same_are_refused() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    m.add(logs_tunnel()).expect("the tunnel is added");

    let refused = m
        .add(logs_tunnel())
        .expect_err("the same tunnel twice is one tunnel");
    match &refused {
        TunnelError::Duplicate { name, session } => {
            assert_eq!(name, "logs");
            assert_eq!(session, "web-1");
        }
        other => panic!("a duplicate is a Duplicate, and it was {other:?}"),
    }
    assert_eq!(
        m.snapshot().len(),
        1,
        "and the manager holds one tunnel, not two"
    );
}

/// A failure that closes the session is **taken once**.
///
/// The list is a queue and not a sticky flag: a consumer that polls it must
/// not close the same session again — and after the person has reconnected,
/// the stale failure must not close the **new** session.
#[test]
fn the_sessions_to_close_are_taken_once() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m
        .add(logs_tunnel().with_exit_on_failure(true))
        .expect("the tunnel is added");
    m.start(id, false)
        .expect("the default bind is the loopback");
    m.on_failure(
        id,
        Instant::now(),
        FailureKind::Permanent,
        "the port was taken",
    )
    .expect("the tunnel is starting");

    assert_eq!(
        m.sessions_to_close(),
        vec!["web-1".to_string()],
        "the session of a failed tunnel is to be closed"
    );
    assert_eq!(
        m.take_sessions_to_close(),
        vec!["web-1".to_string()],
        "the consumer takes the list"
    );
    assert!(
        m.take_sessions_to_close().is_empty(),
        "and the list is empty the second time"
    );
    assert!(
        m.sessions_to_close().is_empty(),
        "and the query does not resurrect it"
    );
}

/// Two tunnels that failed on one session are **one** session to close.
#[test]
fn one_session_is_closed_once() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let first = m
        .add(logs_tunnel().with_exit_on_failure(true))
        .expect("the tunnel is added");
    let second = m
        .add(
            TunnelSpec::new("db", TunnelKind::Local, "web-1")
                .with_port(5432)
                .with_exit_on_failure(true),
        )
        .expect("the tunnel is added");

    m.start(first, false).expect("there is room");
    m.on_failure(
        first,
        Instant::now(),
        FailureKind::Permanent,
        "the port was taken",
    )
    .expect("the tunnel is starting");
    m.start(second, false).expect("there is room");
    m.on_failure(
        second,
        Instant::now(),
        FailureKind::Permanent,
        "the port was taken",
    )
    .expect("the tunnel is starting");

    assert_eq!(
        m.take_sessions_to_close(),
        vec!["web-1".to_string()],
        "the same session is closed once, not twice"
    );
}

/// The limit is never zero, and the crate holds no copy of the bound.
///
/// `tunnels.max_parallel`'s range starts at 1 and the schema clamps a value
/// outside it with a warning, so the value that reaches this crate is already
/// inside the range. A limit of zero would refuse every tunnel — a program
/// that cannot do its job — and the guard belongs to the schema, not here.
#[test]
fn the_manager_never_refuses_every_tunnel() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut settings = Settings::default();
    settings
        .set("tunnels.max_parallel", "0")
        .expect("the key is in the schema");
    let read = TunnelSettings::from_settings(&settings);
    assert_eq!(
        read.max_parallel(),
        1,
        "the schema clamps the limit to its own minimum, and this crate holds no copy of it"
    );

    let mut m = TunnelManager::new(read);
    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    m.start(id, false)
        .expect("a limit of one still lets a tunnel start");
    assert_eq!(m.state_of(id), Some(TunnelState::Starting));
}
