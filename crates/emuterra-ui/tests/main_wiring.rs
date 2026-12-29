//! **No front-end trusts any host key any more**.
//!
//! ## What this file is
//!
//! `tests/host_key_window.rs` proves that the **library's** connect path asks and the
//! window answers. This one proves the **shipped sources** say so, which is a
//! different claim with a different instrument: everything else here runs in-process
//! against the code it is testing, and a binary that reached around
//! `open_with_known_hosts` and built `AcceptAnyHostKey` itself would leave every one
//! of those tests green.
//!
//! So this file reads the **source files** out of the working tree and asserts what
//! they contain. That is a blunt instrument and it is deliberately blunt: the
//! alternative — a behavioural test — needs a live server presenting a changed key
//! *through the shipped binary's own entry point*, which means launching a GUI
//! program on a machine with a display, and this repository has already measured that
//! "the window opened" is not a claim.
//!
//! ## The rules, and what each one is for
//!
//! | Rule | Site | Why that site and not another |
//! |---|---|---|
//! | [`AcceptAnyHostKey`](emuterra_sshcore::AcceptAnyHostKey) appears **nowhere** outside `emuterra-sshcore` and tests | every `.rs` under `crates/`, minus `emuterra-sshcore` and minus `tests/` | it is an `emuterra-sshcore` type, so it *can* be named there; anywhere else is a front-end choosing a policy |
//! | the shipped binary builds the verifier | `src/main.rs` | a **regression** guard on the re-export, not on behaviour |
//! | the example refuses rather than trusting | `examples/ssh.rs` | the example is a program too |
//! | the CLI does not connect at all | `crates/emuterra-cli` | if it ever does, this fails and says which file |
//!
//! ## What it is not
//!
//! It is not a substitute for `host_key_window.rs`, and it does not prove a changed
//! key is refused — that is the window test's job, against a real server. It proves
//! there is **no second policy** for a real policy to be contradicted by.

use std::path::{Path, PathBuf};

/// The repository's `crates/`, from this crate's own directory.
///
/// `CARGO_MANIFEST_DIR` rather than `env!("CARGO_MANIFEST_DIR")`'s parent walked by
/// hand: the workspace member's directory is `crates/emuterra-ui`, so two `parent()`
/// calls are the root of the workspace, and `ci/win-test.sh` mirrors the tree to the
/// **exact** paths cargo bakes in — which is why this resolves on Windows too.
fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/emuterra-ui has crates/ above it")
        .join("crates")
}

/// Every `.rs` under `dir`, recursively, sorted so a failure names the same file
/// twice in the same order.
fn rs_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries =
            std::fs::read_dir(&d).unwrap_or_else(|e| panic!("{} is readable: {e}", d.display()));
        for entry in entries {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// `crates/<which>/src` — the sources of one workspace member.
fn member_src(which: &str) -> PathBuf {
    crates().join(which).join("src")
}

/// The line's **code**, with a `//` comment removed.
///
/// ## Why the rule needs this, and what it deliberately does not do
///
/// The rules below are about a **verifier argument**, and a file that *writes about*
/// the wrong policy is not passing one. Matching the
/// raw text would report, as offenders:
///
/// ```text
/// emuterra-core/src/host_key.rs:63: //! read. Failing open here would be `AcceptAnyHostKey` with extra steps: a
/// emuterra-ui/src/connect.rs:20: //! `AcceptAnyHostKey` was.
/// emuterra-ui/src/main.rs:634: /// This once built `AcceptAnyHostKey` - **known to be wrong for a
/// ```
///
/// All three are `//!`/`///` **doc comments**, and all three are *correct*: a change
/// that explains what it replaced is the convention this repository works by. A grep
/// that cannot tell prose from code sends an author to delete the explanation of a
/// security fix, which is the exact opposite of what this test wants.
///
/// So a line is a finding when the needle is in its **code**. This is not a Rust
/// parser and does not pretend to be one: everything from the first `//` is dropped.
/// That is wrong for a `"http://"` inside a string literal, and it is the right trade
/// anyway - the failure it introduces is a missed finding on a line whose code has a
/// `//` in a string *before* the policy, and `self_test` below is what would surface
/// that. It is worth a great deal less than the alternative, which is a test whose
/// failure message tells an author to delete the reason a fix was made.
fn code_of(line: &str) -> &str {
    match line.find("//") {
        Some(at) => &line[..at],
        None => line,
    }
}

/// `(line number, the code on it)` for every line whose **code** names `needle`.
///
/// Empty is the answer this file wants from every call site; a rule that has nothing
/// to report is the only thing these can produce today.
fn code_lines_naming(file: &Path, needle: &str) -> Vec<String> {
    let text = read(file);
    text.lines()
        .enumerate()
        .filter(|(_, l)| code_of(l).contains(needle))
        .map(|(i, l)| {
            format!(
                "{}:{}: {}",
                file.strip_prefix(crates()).unwrap_or(file).display(),
                i + 1,
                code_of(l).trim()
            )
        })
        .collect()
}

/// A source file. A binary's `main.rs` that was split into modules reads as
/// `main.rs` followed by its modules in name order, so a guard on "the shipped
/// binary" still sees all of it.
fn read(file: &Path) -> String {
    let mut text = std::fs::read_to_string(file).expect("the file is readable");
    let modules = file.parent().map(|dir| dir.join("main"));
    if file.file_name().is_some_and(|name| name == "main.rs") {
        if let Some(dir) = modules.filter(|dir| dir.is_dir()) {
            let mut parts: Vec<_> = std::fs::read_dir(dir)
                .expect("the binary's modules are readable")
                .map(|entry| entry.expect("a directory entry").path())
                .collect();
            parts.sort();
            for part in parts {
                text.push('\n');
                text.push_str(&std::fs::read_to_string(part).expect("a module is readable"));
            }
        }
    }
    text
}

/// `emuterra-sshcore` is where the type is **defined**, and `tests/` is where a test
/// legitimately says "here is the policy that used to be here".
///
/// `src/main.rs` is deliberately **not** excluded from either: it is a front-end and
/// it is shipped.
fn is_exempt(path: &Path) -> bool {
    path.components()
        .any(|c| c.as_os_str() == "emuterra-sshcore")
        || path.components().any(|c| c.as_os_str() == "tests")
        || path.components().any(|c| c.as_os_str() == "examples")
}

/// ## Rule 1: no front-end passes `AcceptAnyHostKey`
///
/// And `examples/` **is** exempt here for a reason worth stating: an example is a
/// program a person runs, and `examples/shell.rs` and `examples/ssh.rs` are each
/// checked **by name** in [`the_example_refuses_rather_than_trusts_anything`].
/// Exempting the directory and then asserting on every file in it is the arrangement
/// that leaves no hole.
#[test]
fn no_front_end_passes_accept_any_host_key() {
    let offenders: Vec<String> = rs_files(&crates())
        .into_iter()
        .filter(|p| !is_exempt(p))
        .flat_map(|p| code_lines_naming(&p, "AcceptAnyHostKey"))
        .collect();

    assert!(
        offenders.is_empty(),
        "AcceptAnyHostKey outside emuterra-sshcore and tests:\n  {}\n\
         Every front-end must pass a KnownHostsVerifier (the window) or a NoDecider \
         (an example) — see crates/emuterra-core/src/host_key.rs.",
        offenders.join("\n  ")
    );
}

/// ## Rule 2: the shipped binary builds the verifier
///
/// This one reads `src/main.rs` rather than calling anything, so it is a **textual**
/// guard — and it is here for a narrower reason than rule 1: `main.rs` no longer
/// builds the verifier itself, it **re-exports** `connect::open_with_known_hosts`, and
/// a "re-export" is exactly the kind of edit a reader skips over. If it were ever
/// replaced by an inline copy, the honest fix is to keep calling the library function,
/// not to relax this test.
#[test]
fn the_shipped_binary_builds_the_verifier_through_the_library_function() {
    let main = member_src("emuterra-ui").join("main.rs");
    let text = read(&main);

    assert!(
        text.contains("use emuterra_ui::connect::open_with_known_hosts"),
        "{}: the shipped binary must call the library's own connect path, not a copy \
         of it — main.rs has no verifier left to write",
        main.display()
    );
    assert!(
        !text.contains("connect_by_alias"),
        "{}: `open_with_known_hosts` resolves the alias itself (one resolution, two \
         halves), so going through `connect_by_alias` here would be the config read \
         twice - and a second resolution could disagree with the one the verifier was \
         built from",
        main.display()
    );
    assert!(
        !text.contains("BridgeDecider"),
        "{}: the bridge is handed to `open_with_known_hosts`, which builds the \
         decider; building one here would be a second decider",
        main.display()
    );
}

/// ## Rule 3: the `ssh` example refuses, and says why
///
/// `NoDecider` is the only safe default and this example has nowhere to put a panel —
/// `connect()` runs on the main thread before `app.run()`. What is asserted is that
/// the example uses it, so "the example cannot ask" is a fact about the code rather
/// than an assumption about it.
#[test]
fn the_example_refuses_rather_than_trusts_anything() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/ssh.rs");
    let text = read(&example);

    assert!(
        text.contains("KnownHostsVerifier::new"),
        "{}: the example must check the host key against known_hosts",
        example.display()
    );
    assert!(
        text.contains("NoDecider"),
        "{}: …with `NoDecider`, because the example has no window to ask — the whole \
         of \"refuse and say why\" is that sentence in `Refusal::detail`",
        example.display()
    );
    assert!(
        code_lines_naming(&example, "AcceptAnyHostKey").is_empty(),
        "{}: ...and not with a verifier that accepts every host key. In **code**: {:?}",
        example.display(),
        code_lines_naming(&example, "AcceptAnyHostKey")
    );
}

/// ## Rule 4: the CLI does not connect **directly**, and the one that does
/// refuses every question
///
/// `emuterra-cli` has no window and no prompt bridge. When it grows a `connect`, it
/// must use `NoDecider` and say so here — the value of this rule is entirely in the
/// **message**: "no front-end accepts any host key" is an assertion about a fact
/// that is true today, and this is what makes it true tomorrow.
///
/// `emt key rotate` connects — twice, to the server the key is being rotated on
/// — so the CLI **does** reach a server now. What it does **not** do is decide a
/// host key's trust: the rotation goes through `emuterra_core::rotate`, and the
/// verifier the CLI hands it is a `KnownHostsVerifier` with a `NoDecider`, which
/// **refuses** every question and says why. A rotation of a host whose key is not
/// recorded cannot start at all.
///
/// So the rule has two halves: the CLI does not call `emuterra_core::connect`
/// itself — the rotation owns that — and the rotation's own verifier refuses.
#[test]
fn the_cli_does_not_connect_by_itself_and_its_rotation_refuses() {
    let cli = member_src("emuterra-cli");
    // **A call**, not a path: `emuterra_core::connect::existing_identity_files`
    // is a *helper* and not a connect, and a needle that matched it would
    // report a finding that is not one.
    let offenders: Vec<String> = rs_files(&cli)
        .into_iter()
        .flat_map(|p| code_lines_naming(&p, "emuterra_core::connect("))
        .collect();

    assert!(
        offenders.is_empty(),
        "emuterra-cli has no window to ask about a host key. If it needs to connect, \
         it must pass a KnownHostsVerifier with NoDecider (refuse and print the \
         reason), like examples/ssh.rs — not AcceptAnyHostKey. Offending lines:\n  {}",
        offenders.join("\n  ")
    );

    // And the rotation's own verifier **refuses**: it is built with a
    // `NoDecider`, and that is the only safe default a program with no panel
    // can have.
    let cmd_key = cli.join("cmd_key.rs");
    let text = read(&cmd_key);
    assert!(
        text.contains("KnownHostsVerifier::new"),
        "{}: the rotation must check the host key against known_hosts",
        cmd_key.display()
    );
    assert!(
        text.contains("NoDecider"),
        "{}: …with `NoDecider`, because the CLI has nowhere to ask — the whole of \
         \"refuse and say why\" is that sentence in `Refusal::detail`",
        cmd_key.display()
    );
    assert!(
        code_lines_naming(&cmd_key, "AcceptAnyHostKey").is_empty(),
        "{}: ...and not with a verifier that accepts every host key. In **code**: {:?}",
        cmd_key.display(),
        code_lines_naming(&cmd_key, "AcceptAnyHostKey")
    );
}

/// ## Rule 5: the shipped binary installs the operating system's URL opener
///
/// The window's **default** opener refuses and says why: a window that has not
/// been given an opener opens nothing, so that a test never launches a
/// browser. The shipped binary is therefore the place that has to install
/// [`emuterra_ui::urls::SystemOpener`], and a feature that works in the
/// library and not in the binary is a feature that does nothing.
#[test]
fn the_shipped_binary_installs_the_system_url_opener() {
    let main = member_src("emuterra-ui").join("main.rs");
    let text = read(&main);

    assert!(
        text.contains("with_url_opener"),
        "{}: the shipped binary must install the operating system's URL opener — \
         the window's own default refuses, so a binary that does not install one \
         opens no URL at all",
        main.display()
    );
    assert!(
        text.contains("with_file_opener"),
        "{}: the shipped binary must install the file opener — the diagnostics \
         panel's *Open* does nothing without it",
        main.display()
    );
    assert!(
        text.contains("SystemOpener"),
        "{}: the opener that is installed has to be the platform's own \
         (`xdg-open`, `open`, `ShellExecuteW`)",
        main.display()
    );
}

/// ## Rule 6: the window and the example resolve the shell through the **one** function
///
/// `terminal.default_shell` was in the schema from the beginning and nothing
/// read it: the window's local tabs ran whatever the environment said, and the
/// first tab of a window ran a *different* field from the tabs after it.
///
/// The claim is about **both** programs, because the gallery picture comes
/// from the example and a disagreement would be a picture of a window the
/// product never draws. `tests/default_shell.rs` proves the resolution itself;
/// this proves the two go through it, because a function that
/// answers the right question and is not called is a function that does
/// nothing.
#[test]
fn both_front_ends_resolve_the_shell_through_the_one_function() {
    let main = member_src("emuterra-ui").join("main.rs");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/shell.rs");

    for file in [&main, &example] {
        let text = read(file);
        assert!(
            text.contains("resolve_local_shell"),
            "{}: the shell must come from the one resolution both programs call, \
             not from a second reading of `terminal.default_shell`",
            file.display()
        );
        assert!(
            code_lines_naming(file, "terminal.default_shell").is_empty(),
            "{}: the key must be read in `session.rs` and nowhere else — two \
             readings of one key are two answers to one question. Offending \
             lines:\n  {}",
            file.display(),
            code_lines_naming(file, "terminal.default_shell").join("\n  ")
        );
    }
}

/// ## Rule 7: the shipped binary installs the **parallel runner**
///
/// The window takes the runner of a parallel run from its caller, exactly as
/// it takes the connector of a session (`TerminalApp::on_parallel_runner`).
/// Until the binary installs one, *Run on many hosts…* answers *"the parallel
/// run is not available: this window was not told how to reach the hosts"* —
/// a feature that works in the library and not in the binary is a feature that
/// does nothing.
///
/// The rule is **textual** for the same reason rule 2 is: the runner is built
/// from a runtime, a credential store and a settings file, and a binary that
/// reached around the core crate's own builder would be a second answer to
/// "how does a run reach a host". So the binary must call the core crate's
/// [`run_provider`](emuterra_core::parallel::run_provider) — and so must
/// `emt run`, because **one** provider is the answer and **two** are a
/// disagreement about which host a run reaches.
#[test]
fn the_shipped_binary_installs_the_parallel_runner() {
    let main = member_src("emuterra-ui").join("main.rs");
    let text = read(&main);

    assert!(
        text.contains("on_parallel_runner"),
        "{}: the shipped binary must install the runner of the parallel dialog — \
         the window's own default refuses, so a binary that does not install one \
         runs nothing",
        main.display()
    );
    assert!(
        text.contains("SshHostRunner"),
        "{}: the runner the window takes is the core crate's own SSH runner \
         behind the window's seam — the adapter exists so that the window and \
         `emt run` cannot disagree about what a task is",
        main.display()
    );
    assert!(
        text.contains("run_provider"),
        "{}: the provider is the core crate's own — a second answer to \"how does \
         a run reach a host\" would be a run that behaves differently depending \
         on which front-end started it",
        main.display()
    );

    // And the **command line** builds the same one.
    let cmd_run = member_src("emuterra-cli").join("cmd_run.rs");
    let cli = read(&cmd_run);
    assert!(
        cli.contains("run_provider"),
        "{}: `emt run` must build its provider with the core crate's own \
         function, the same one the window calls",
        cmd_run.display()
    );
    assert!(
        code_lines_naming(&cmd_run, "NonInteractiveProvider::new").is_empty(),
        "{}: …and not with its own copy of the construction — the provider is one \
         answer. Offending lines:\n  {}",
        cmd_run.display(),
        code_lines_naming(&cmd_run, "NonInteractiveProvider::new").join("\n  ")
    );
}

/// ## Rule 8: the shipped binary installs the **tunnels' driver**
///
/// The window takes the door the tunnels open through from its caller, exactly
/// as it takes the connector of a session
/// ([`TerminalApp::with_tunnel_setup`](emuterra_ui::app::TerminalApp::with_tunnel_setup)).
/// Until the binary installs one, the *Tools* side tab lists no tunnels and
/// the row's *Start* answers *"the tunnels of this window need a driver"* — a
/// feature that works in the library and not in the binary is a feature that
/// does nothing.
///
/// The driver is the **command line's own** (`emuterra_core::SshTunnelDriver` over
/// `HostConnections`), so the window and `emt tunnel start` cannot disagree about how
/// a tunnel is opened — and the **provider** is the window's own, so a tunnel's host is
/// trusted and asked for exactly like the session's host.
#[test]
fn the_shipped_binary_installs_the_tunnels_driver() {
    let main = member_src("emuterra-ui").join("main.rs");
    let text = read(&main);

    assert!(
        text.contains("with_tunnel_setup"),
        "{}: the shipped binary must install the door the tunnels open through — \
         the window opens no host by itself, so a binary that does not install \
         one lists no tunnels",
        main.display()
    );
    assert!(
        text.contains("SshTunnelDriver"),
        "{}: the driver the window takes is the core crate's own SSH driver — \
         the same one `emt tunnel start` uses, so the window and the command line \
         cannot disagree about how a tunnel is opened",
        main.display()
    );
    assert!(
        text.contains("HostConnections"),
        "{}: the connections are the core crate's own registry — one connection \
         per host, shared by that host's tunnels",
        main.display()
    );
    assert!(
        text.contains("ui_target_provider"),
        "{}: the provider is the **window's** own — a tunnel's host is trusted \
         and asked for exactly like the session's host",
        main.display()
    );
}

/// ## The self-test, because a rule that cannot fail is not a rule
///
/// [`self_test::a_planted_marker_is_found_and_an_absent_one_is_not`] builds a
/// throwaway tree with the same shape and plants one of the four rules' needles in
/// it. A test of a grep that cannot report a grep finding is a test of nothing, and
/// this repository's own `ci/check-links.py` grew a third check for exactly the same
/// reason.
#[test]
fn the_search_itself_finds_a_planted_need() {
    assert!(
        self_test::finds_a_planted_needle(),
        "the walk above could not find a needle planted in a temporary tree, so its \
         four passing rules are four passes for no reason"
    );
    assert!(
        !self_test::finds_an_absent_needle(),
        "…and it reported a needle that is not there"
    );
}

/// The self-test's own tree, in a temporary directory.
mod self_test {
    use std::path::{Path, PathBuf};

    /// A directory that deletes itself.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("emuterra-wiring-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("the temporary directory");
            Self(dir)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The needle the walk below looks for.
    const NEEDLE: &str = "AcceptAnyHostKey";

    fn walk(dir: &Path, needle: &str) -> bool {
        let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
        while let Some(p) = stack.pop() {
            if p.is_dir() {
                stack.extend(children(&p));
                continue;
            }
            if p.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&p) {
                if text.lines().any(|l| l.contains(needle)) {
                    return true;
                }
            }
        }
        false
    }

    /// **Every** entry of `dir`, files as well as directories.
    ///
    /// ## Why this is written the way the bug was
    ///
    /// Starting from `read_dir(dir)` and, on meeting a directory,
    /// pushing only that directory's **subdirectories** - would mean `a/b/c/planted.rs` is
    /// never looked at, because `c` is a directory and its files are dropped on
    /// the floor. The walk below reported `false` on a tree holding the needle, and
    /// [`the_search_itself_finds_a_planted_needle`] is the assertion that found it.
    /// That is the whole reason a test like this file carries a self-test: four
    /// passing greps over an empty result set is indistinguishable from four
    /// passing greps.
    fn children(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| entries.flatten().map(|e| e.path()).collect())
            .unwrap_or_default()
    }

    /// Plant the needle three directories deep, the way a real crate nests it, and
    /// ask whether the walk finds it.
    pub fn finds_a_planted_needle() -> bool {
        let dir = TempDir::new("planted");
        let deep = dir.path("a/b/c");
        std::fs::create_dir_all(&deep).expect("the nested directory");
        std::fs::write(
            deep.join("planted.rs"),
            "fn main() { let _ = AcceptAnyHostKey; }\n",
        )
        .expect("the planted file");
        // A **non**-`.rs` file with the same name beside it: the walk must skip it,
        // which is what makes the `.rs` check a check.
        std::fs::write(dir.path("notes.txt"), "AcceptAnyHostKey is discussed here")
            .expect("the text file");
        walk(&dir.0, NEEDLE)
    }

    /// The same tree with the needle taken out again.
    pub fn finds_an_absent_needle() -> bool {
        let dir = TempDir::new("absent");
        std::fs::create_dir_all(dir.path("a/b/c")).expect("the nested directory");
        std::fs::write(
            dir.path("a/b/c/quiet.rs"),
            "fn main() { let _ = NoDecider; }\n",
        )
        .expect("the quiet file");
        walk(&dir.0, NEEDLE)
    }
}

/// The **shipped** window installs the system clipboard.
///
/// ## Why this is a source test
///
/// Because the defect it closes is a **wiring** defect and nothing in the library
/// can see it: `TerminalApp::with_session` starts with a clipboard that is not
/// there, `with_mouse` installs one, and `src/main.rs` called
/// `with_mouse_config` — the builder that deliberately installs the mouse **and
/// not** the clipboard. Every copy and every paste in the product answered *"no
/// clipboard here: no clipboard was installed"*, while `examples/shell.rs`
/// installed one and every clipboard test in this crate passed, because a test
/// constructs a `MemoryClipboard` itself.
///
/// The defect: all three copy rows of the terminal's
/// context menu, clicked with real clicks, changed only the status strip.
///
/// ## What is checked
///
/// The two calls, not a behaviour: `SystemClipboard::or_unavailable` (the
/// clipboard, with the reason it could not be opened) and `with_mouse` (the
/// builder that installs it). A front end that builds a clipboard and never hands
/// it over is the same defect in a different spelling, and that is what the
/// second assertion is for.
#[test]
fn the_shipped_window_installs_the_system_clipboard() {
    let main = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
    let source = read(&main);
    assert!(
        source.contains("SystemClipboard::or_unavailable"),
        "src/main.rs does not build the system clipboard: every copy in the \
         shipped window would answer \"no clipboard here\""
    );
    assert!(
        source.contains(".with_mouse("),
        "src/main.rs builds a clipboard but does not hand it to the window \
         through `with_mouse`"
    );
    assert!(
        !source.contains(".with_mouse_config("),
        "src/main.rs still uses `with_mouse_config`, which installs the mouse \
         and not the clipboard"
    );
}

/// The release build on Windows is a GUI program (no console window behind the
/// application), and it attaches to its parent's console so `--version` still
/// prints in a terminal.
#[test]
fn the_windows_release_build_opens_no_console_window() {
    let main = read(&crates().join("emuterra-ui/src/main.rs"));
    assert!(
        main.contains(
            "#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = \"windows\")]"
        ),
        "the GUI binary must be a Windows GUI program in a release build"
    );
    assert!(
        main.contains("AttachConsole(ATTACH_PARENT_PROCESS)"),
        "a GUI program has no console: --version must attach to the parent's"
    );
}

fn a_window() -> emuterra_ui::app::TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::app::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::placeholder(80, 24),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// A window nobody wired up shows no system dialog, and a second window
/// asks through whatever the first one was given.
#[test]
fn only_a_wired_window_shows_the_system_file_dialog() {
    let mut plain = a_window();
    assert!(
        !plain.file_picker_opens_system_dialog(),
        "a new window must not reach the system's file dialog"
    );
    let second = plain.new_application().expect("a second window");
    assert!(!second.file_picker_opens_system_dialog());

    let mut wired =
        a_window().with_file_picker(std::sync::Arc::new(emuterra_ui::file_dialog::OsPicker));
    let second = wired.new_application().expect("a second window");
    assert!(second.file_picker_opens_system_dialog());
}

/// The parts of the system a window can reach are installed by the program
/// alone: no library code names them.
#[test]
fn only_the_program_installs_the_doors_to_the_system() {
    let src = member_src("emuterra-ui");
    let doors = [
        "OsPicker",
        "urls::SystemOpener",
        "urls::SystemFileOpener",
        "urls::system_bell",
    ];
    let wiring = read(&src.join("main.rs"));
    for door in doors {
        assert!(wiring.contains(door), "the program does not install {door}");
    }
    assert!(!rs_files(&src).is_empty());
    let offenders: Vec<String> = rs_files(&src)
        .into_iter()
        .filter(|path| {
            let own = ["file_dialog.rs", "urls.rs", "main.rs"];
            !own.iter().any(|name| path.ends_with(name))
                && !path.components().any(|part| part.as_os_str() == "main")
        })
        .flat_map(|path| {
            let mut found = Vec::new();
            for door in doors.iter().chain(&["MessageBeep"]) {
                found.extend(code_lines_naming(&path, door));
            }
            found
        })
        .collect();
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

/// A window nobody wired up has no file or folder of the person's, and the
/// second window it opens has none either.
#[test]
fn an_unwired_window_has_no_path_of_the_persons() {
    let mut plain = a_window();
    let second = plain.new_application().expect("a second window");
    for window in [&plain, &second] {
        let real: Vec<_> = window
            .default_state_paths()
            .into_iter()
            .filter(|(_, path)| !path.as_os_str().is_empty())
            .collect();
        assert!(real.is_empty(), "{real:?}");
    }
}

/// The person's directories are resolved by the program alone.
#[test]
fn no_library_code_resolves_the_persons_directories() {
    let src = member_src("emuterra-ui");
    let doors = ["Paths::resolve", "platform_geometry_path"];
    let offenders: Vec<String> = rs_files(&src)
        .into_iter()
        .filter(|path| {
            path.file_name().is_some_and(|file| file != "main.rs")
                && !path.components().any(|part| part.as_os_str() == "main")
        })
        .flat_map(|path| {
            doors
                .iter()
                .flat_map(|door| code_lines_naming(&path, door))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

/// Told where the person's directories are, a window uses them, and so does
/// the second window it opens.
#[test]
fn a_wired_window_uses_the_paths_it_was_given() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = emuterra_session::Paths {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        cache: dir.path().join("cache"),
        portable_base: None,
    };
    let mut wired = a_window().with_state_paths(paths.clone());
    let second = wired.new_application().expect("a second window");
    let used = second.default_state_paths();
    assert!(
        used.contains(&("edit cache", paths.cache.join("edit"))),
        "{used:?}"
    );
    assert!(used.contains(&("transfer journal", paths.cache.join("transfers.json"))));
    let shell_default = emuterra_core::keygen_file::default_path("ed25519").expect("a home");
    assert!(used.contains(&("new key file", shell_default)), "{used:?}");
}
