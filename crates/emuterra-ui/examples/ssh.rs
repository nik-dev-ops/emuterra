//! The application over **SSH**: a window with a remote shell in it.
//!
//! `cargo run -p emuterra-ui --example ssh -- <alias>`
//!
//! The alias is resolved through `~/.ssh/config` by the same code the CLI's `show`
//! uses, so the two agree about the host, the port, the user and the identity file.
//!
//! Everything after the connection is the **same** `Session` the local `shell`
//! example uses: the same grid, the same key handling, the same renderer. Only
//! the transport differs (`transport::SshTransport` instead of `PtyTransport`),
//! which is the entire reason the transport is a trait.
//!
//! ## The host key is **checked**, and this example cannot ask
//!
//! The decider is `NoDecider`, because this example connects on the main thread
//! before `app.run()` and has nowhere to put a panel; the product's own path is
//! `emuterra_ui::connect::open_with_known_hosts`, which asks through the prompt
//! bridge. So `cargo run --example ssh -- somehost` against a host you have never
//! connected to now **fails and says why**, and that is the intended behaviour.
//!
//! ## The one thing that is easy to get wrong
//!
//! `russh` services the connection with tasks on the runtime that opened it. If
//! that runtime is dropped — which is what returning from a `block_on` inside a
//! helper function does — the window keeps opening, the session keeps answering,
//! and **nothing ever appears**. That mistake
//! shows an empty window while every test of the bridge passes, because
//! `#[tokio::test]` keeps its runtime for the whole test. So the runtime here
//! lives on a thread of its own and parks for the life of the session.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let alias = match args.iter().find(|a| !a.starts_with("--")) {
        Some(a) => a.clone(),
        None => {
            eprintln!("usage: emt ssh <alias>");
            eprintln!("`emt hosts` lists the aliases in ~/.ssh/config");
            return ExitCode::FAILURE;
        }
    };

    let settings = emuterra_session::Settings::default();
    let metrics = emuterra_termgpu::RenderMetrics::from_settings(&settings);
    let max_fps = settings.num_or_default("terminal.max_fps") as u16;

    // The same one-liner the binary uses. The fallback is
    // `Bindings::schema_defaults`, which asks `SPECS` for every chord; it used to be a
    // twelve-field block here with eight chords copied from `app.rs` constants and four
    // written inline.
    let bindings = emuterra_ui::app::Bindings::from_settings(&settings)
        .unwrap_or_else(emuterra_ui::app::Bindings::schema_defaults);

    let font_bytes = match std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    )) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("the bundled font could not be read: {e}");
            return ExitCode::FAILURE;
        }
    };
    let font = match emuterra_termgpu::atlas::load_font(&font_bytes) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("the bundled font could not be loaded: {e}");
            return ExitCode::FAILURE;
        }
    };

    println!("connecting to {alias} …");
    let channel = match connect(&alias, settings.bool_or_default("ssh.store_known_hosts")) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("could not connect to {alias}: {e}");
            return ExitCode::FAILURE;
        }
    };

    let session = match emuterra_ui::session::Session::from_ssh(channel, 80, 24) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("the session could not be built: {e}");
            return ExitCode::FAILURE;
        }
    };

    // The session tree comes from the **real** `~/.ssh/config`, through the same
    // parser the CLI's `hosts` uses, so the window and `emt hosts` can never
    // disagree about what exists.
    //
    // `emuterra-ui` must not depend on the config parser (see `Cargo.toml`), so the
    // aliases are read by a caller that does. The example used to carry its own
    // `known_aliases()`, which was the **fourth** hand-rolled lister in this
    // repository, read `HOME` again, and threw the groups away.
    let tree = emuterra_ui::chrome::session_tree(&aliases_from_the_browser(), Some(&alias));

    println!("connected. Ctrl+Q closes the window.");
    let chrome = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);
    let app = emuterra_ui::TerminalApp::with_session(
        format!("emuterra — {alias}"),
        session,
        metrics,
        emuterra_termgpu::Faces::single(font),
        bindings,
        max_fps,
        chrome,
    )
    .with_tree(tree, alias.clone())
    // The caret's shape, blink and period, from the schema — the same three values
    // a remote session gets, because a caret that behaves differently over SSH
    // than over a local shell is not a feature.
    .with_cursor(emuterra_ui::cursor::CursorConfig::from_settings(&settings))
    // The connector runs on a **worker thread**, so an SSH handshake does not freeze
    // the window; the tab appears when it is ready, and the status strip says
    // "connecting" until then.
    .on_open_session({
        let settings = settings.clone();
        move |target, bridge| {
            // This example's **connector** has a window behind it by the time it runs
            // (unlike the connect at start-up, which has not), so it could ask through
            // `bridge` — but the example's own policy is `NoDecider` on both paths,
            // because a second host-key policy in the same binary would be a second
            // answer to "what does this program do with a host it has never seen".
            let _ = bridge;
            connect(
                &target.name,
                settings.bool_or_default("ssh.store_known_hosts"),
            )
            .and_then(|channel| {
                emuterra_ui::session::Session::from_ssh(channel, 80, 24)
                    .map_err(|e| format!("the session could not be built: {e}"))
            })
        }
    })
    .on_click(|hit, session, clicks| {
        // The window **reports** the click; opening the session is not done yet,
        // and saying so here is better than a button that silently does nothing.
        //
        // What is *not* a gap: the hit is correct, the row is the one under the
        // mouse, and the label is what `~/.ssh/config` calls it. The next slice —
        // a session per tab — changes only this closure.
        // The window has **already** started connecting by the time this runs —
        // `on_open_session` is called first, on its own thread. So this is only the
        // log line.
        match (hit, session, clicks) {
            (
                emuterra_ui::chrome::Hit::TreeRow(i),
                Some(name),
                emuterra_ui::app::Clicks::Double,
            ) => {
                println!("double-clicked tree row {i}: {name}");
            }
            (
                emuterra_ui::chrome::Hit::TreeRow(i),
                Some(name),
                emuterra_ui::app::Clicks::Single,
            ) => {
                println!("clicked tree row {i}: {name} — connecting");
            }
            (emuterra_ui::chrome::Hit::TreeRow(i), None, _) => {
                println!("clicked tree row {i}, which has no session name");
            }
            (emuterra_ui::chrome::Hit::Tab(i), _, _) => println!("switched to tab {i}"),
            (other, _, _) => println!("clicked {other:?}"),
        }
    });
    match app.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("the window failed: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The aliases, from `emuterra_session::hosts::host_browser` — the same list the
/// window shows, from the same place.
///
/// **The `bookmarks+config` source**, because the example is a *demonstration*
/// of connecting: it offers every host of the config, and the sidebar of the
/// product lists the bookmarks instead. The list is the config's here for the
/// same reason the window's is not: this example has to show something a person
/// can connect to.
///
/// **Empty rather than an error** when the config cannot be read: a window that
/// refuses to open because a config file is missing is worse than a window whose
/// session tree is empty, and by the time this is called the connection has
/// already been made.
fn aliases_from_the_browser() -> Vec<String> {
    let home = emuterra_sshconf::home_dir().unwrap_or_default();
    let ssh = home.join(".ssh");
    emuterra_session::hosts::host_browser(
        &ssh.join("config"),
        &ssh.join("bookmarks.toml"),
        emuterra_session::hosts::SidebarSource::BookmarksAndConfig,
    )
    .groups
    .iter()
    .flat_map(|g| g.hosts.iter())
    .map(|h| h.alias.clone())
    .collect()
}

/// Resolve `alias`, connect, open a shell, and return the synchronous session.
///
/// This used to be ~166 lines of tokio, `ConnectRequest` assembly and `ResolveOpts`
/// handling, in an **example**. It is now one call, and the difference is the point:
/// a second caller that opened a session its own way would disagree with this one
/// in ways nobody notices until a user does.
///
/// It was `AcceptAnyHostKey` — **known to be wrong for a product**, and written down
/// as such. Now:
///
/// * a host **already recorded and matching** connects, because the store answered
///   the question and there was nothing to ask;
/// * an **unknown** host and a **changed** key are **refused**, with the verifier's
///   own sentence naming the host, the reason and — for a changed key — the
///   `file:line` of the recorded line.
///
/// And they are refused **without a dialog**, because `NoDecider` is the only safe
/// default and this example has nowhere to put a panel before `app.run()` starts:
/// `connect()` runs on the main thread, above it. That is why the product's own path
/// is [`emuterra_ui::connect::open_with_known_hosts`] instead — it *can* ask, through
/// the bridge, because the window is already running when a person double-clicks a
/// host. So an example that connects to an untrusted host now **fails and says why**,
/// where it used to connect silently.
///
/// `NoDecider` answers `Cancel` to both questions, and `host_key.rs` maps a refusal
/// to a `ConnectError::HostKey` whose `Display` names the host — which is why the
/// `could not connect to {alias}: {e}` above now reads as a sentence about a trust
/// decision rather than a bare refusal.
fn connect(
    alias: &str,
    store_known_hosts: bool,
) -> Result<emuterra_sshcore::sync_session::SyncSession, String> {
    let resolved = resolve(alias);
    // One resolution, two halves — the same rule `main.rs` follows, and the reason
    // `emuterra_core::resolve_alias` is public. The verifier reads the policy out of
    // it, so it and the connect must be about the same resolution rather than two
    // reads of a file a person can edit between them.
    let verifier = std::sync::Arc::new(emuterra_core::host_key::KnownHostsVerifier::new(
        &resolved,
        store_known_hosts,
        std::sync::Arc::new(emuterra_core::host_key::NoDecider),
    ));
    emuterra_core::connect(
        &resolved,
        emuterra_core::WindowSize::default(),
        Box::new(NoPassword),
        verifier,
        // The example has nobody to ask a keyboard-interactive question, so
        // the method is not offered at all.
        None,
        emuterra_core::connect::ConnectOptions::default(),
    )
    .map_err(|e| e.to_string())
}

/// The host, through `emuterra-sshconf`, the same way every other front-end does.
///
/// Reading the file by hand — `std::env::var("HOME")`,
/// `read_to_string`, `parse`, `resolve` — would be a second implementation of
/// "read the config" and one that reads **`HOME`, which does not exist on
/// Windows**. It is `emuterra_sshconf::IncludeLoader` now, which knows that.
fn resolve(alias: &str) -> emuterra_sshconf::ResolvedHost {
    let home = emuterra_sshconf::home_dir().unwrap_or_default();
    let path = home.join(".ssh/config");
    let (parsed, _) = emuterra_sshconf::IncludeLoader::parse(&path);
    emuterra_sshconf::resolve_with(
        &parsed,
        alias,
        &emuterra_sshconf::ResolveOpts::new(path.parent().unwrap()),
    )
}

/// A password prompt is not possible in this example, so it cancels rather than
/// hanging on a terminal nobody is watching.
struct NoPassword;

impl emuterra_sshcore::PasswordSource for NoPassword {
    fn request(
        &mut self,
        _request: emuterra_sshcore::PasswordRequest<'_>,
    ) -> emuterra_sshcore::BoxFuture<'_, emuterra_sshcore::PasswordResponse<'_>> {
        Box::pin(async move { emuterra_sshcore::PasswordResponse::Cancelled })
    }
}
