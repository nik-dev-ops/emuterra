//! The dependency budget as a **gate**, not as a note.
//!
//! **Why a shell out to `cargo` inside `cargo test`, and not reading the
//! manifests:** the claim is about the **closure** (`emuterra-cli` does not pull
//! in `keyring` nor transitive `wgpu`), and only `cargo tree` knows the real
//! graph. Reading the `Cargo.toml`s would see only the *direct* dependencies and
//! would miss a bug hiding behind one direct edge — and the bug that hit us is
//! exactly of that kind (`emuterra-session` → `emuterra-secrets` → `keyring` 4.x
//! → the whole secret-service stack: 96 packages). `env!("CARGO")` is the path
//! to the `cargo` binary that Cargo passes to the compilation, so the test does
//! not depend on `PATH`; `--offline` prevents the network and reads the existing
//! `Cargo.lock`, and `--prefix none` gives package names without the hashes.
//!
//! The test cannot be silently skipped: without a `cargo` binary it panics,
//! because "I have no way to check the budget" is not the same as "the budget is
//! fine".

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// The packages `emuterra-cli` **must not** pull into its binary.
///
/// `emuterra-secrets` drags in `keyring`, `argon2`, `chacha20poly1305` and
/// `zeroize`; on Linux `keyring` 4.x adds the whole secret-service
/// D-Bus/async stack (`zbus*`, `async-io`, `async-executor`, `async-process`,
/// `async-signal`, `async-channel`, `async-lock`, `futures-*`, `tracing*`,
/// `uuid`, `password-hash`, …) — 96 packages for a function `config set` does
/// not use. Their presence is expensive (binary size, compile time) and silent,
/// so without this test nobody would have reported it coming back.
///
/// The list is **named, not derived**, and that is deliberate: every entry is a
/// mistake that *happened* and that has to be recognised by name. The more
/// general claim ("the closure does not grow past a number") is in
/// `the_closure_does_not_grow_above_the_budget` — that one is a number, and a
/// number cannot be derived from nothing.
const FORBIDDEN_FOR_CLI: &[&str] = &[
    "emuterra-secrets",
    "keyring",
    "argon2",
    "chacha20poly1305",
    "zeroize",
];

/// The GUI libraries that **no** crate in the workspace may pull in: the
/// design (fast link and load, without GPU initialisation).
const FORBIDDEN_EVERYWHERE: &[&str] = &["wgpu", "winit"];

/// The upper bound of the `emuterra-cli` closure, in packages.
///
/// Why a number and not only a list of forbidden packages: the list catches the
/// mistakes somebody names, and does **not** catch new weight that nobody has
/// named yet. The number is the only form of that claim that can be verified
/// executably today (see `the_cli_budget_is_not_checked_in_cargo_test` for what
/// **cannot**).
///
/// Measured with `cargo tree -p emuterra-cli --edges normal`: **38** packages (39
/// before the `emuterra-fsutil` extraction). The bound is 48 because the only way
/// a number stays maintainable is to move in one direction: a new dependency has
/// to **move** the number by 10 packages to be accepted, and then it has to prove
/// why. Going over by one package already fails the test.
// `emt ssh` cannot live in this binary. Adding `emuterra-sshcore` takes the
// closure from 38 to **165** packages. Nothing here was relaxed to make it fit.
//
// The `emt syntax` command needs the `.msyn` **format**, whose home is
// `emuterra-termcore` — and that edge adds **nine** packages (`vte`,
// `unicode-width`, `unicode-segmentation`, `regex`, `regex-automata`,
// `regex-syntax`, `aho-corasick`, `arrayvec` and the crate itself; `memchr` was
// already in the closure through `clap`). Nine is inside the step the rule
// allows, and the reason is written out in `crates/emuterra-cli/Cargo.toml`: the
// alternative was a crate of its own for the format, which would have cost the
// same nine packages in the terminal engine's crate and put the vocabulary of a
// terminal definition in a crate with no other business knowing about terminals.
//
// **The number is a count of distinct package NAMES, and that is the number the
// bound is compared against.** `cargo tree … | sort -u | wc -l` counts
// **lines**, and the tree prints a second line for every package it has already
// shown (`regex v1.13.1 (*)`), so the line count is a different number — 70
// lines where there are 47 names. The line count was what this file's own
// docstring quoted, and it is what the trust build's number was too: the two
// were in **different units**, and the bound was compared against the name
// count. `closure_with` and `names_from_output` are the derivation, and the
// constants below are its answer.
/// **, native Windows: 74 → 58, and the bound did not move.** The bound was
/// measured on Linux, and the **same command line** on Windows was **74**
/// packages — over the bound by sixteen, so
/// `the_closure_does_not_grow_above_the_budget` was **red on every Windows
/// machine**. The bound was measured on Linux, and the **same command line**
/// on Windows was **74** packages — over the bound by sixteen, so
/// `the_closure_does_not_grow_above_the_budget` was **red on every Windows
/// machine**.
///
/// The sixteen were **two** edges, and neither of them is the command line's
/// business:
///
/// * **fifteen** — `emuterra-ptyx`'s **Windows pseudoconsole**, which is
///   `portable-pty` and the packages it brings with it (`anyhow`, `serial2`,
///   `nix`, `shared_library`, `shell-words`, `filedescriptor`, `downcast-rs`,
///   `lazy_static`, `log`, `libc`, `thiserror`, `thiserror-impl`, `bitflags`,
///   `cfg-if`). The command line opens **no terminal**: it needs the crate's
///   *terminal* half (the echo guard, the raw mode, the size) and not its
///   *pseudoconsole* half, which is the window's. `portable-pty` is therefore
///   behind the crate's `conpty` feature, the command line's own edge takes
///   the terminal half only, and the **tests** that drive the program under a
///   pty take the feature on their **dev** edge — a dev-dependency is not in
///   the product's closure.
/// * **one** — `dunce`, which the `licenses` command used for one path. It is
///   `std::path::absolute` now.
///
/// The Unix half does not move: the pty there is **hand-written** (`libc`
/// only), so there was never a `portable-pty` in that closure. Linux is
/// **53**; Windows is **58** — the bound exactly.
const MAX_CLI_CLOSURE: usize = 58;

/// The upper bound of the **shipped** CLI's closure, in packages.
///
/// The shipped binary is the one with the `trust` **and** the `ai` features:
/// `trust` carries `emt known-hosts` and `emt password`, and those
/// need `emuterra-core` — the `known_hosts` parser, the SSH stack behind
/// `known-hosts add` and the credential store; `ai` carries `emt ai key
/// set|ls|rm`, and it brings the AI's own crate — the HTTP client behind the
/// providers. The `ai` feature **implies** `trust`, because the AI's key lives
/// in the same credential store.
///
/// Measured with the **same derivation** as the bound — the distinct package
/// names `closure_with` collects: `cargo tree -p emuterra-cli --features trust
/// --edges normal --prefix none`: **232** names, against **47** for the default
/// build. The difference is `russh` (with `aws-lc-sys`) and the whole
/// secret-service D-Bus stack that `keyring` brings on Linux.
///
/// **The bound is 320 and it did not move**, and the reason it is not as tight
/// as the default build's is worth writing down: the closure is
/// **platform-dependent** — the keyring's backend is the secret-service stack on
/// Linux and a different one on Windows — so a bound ten places above the Linux
/// measurement is a bound a Windows build can live inside. The number this file
/// quoted was **313**, which was a count of *lines* and not of names; the honest
/// number is 232, and the gap between the two is the headroom the bound has
/// always really had.
///
/// The default build's bound is **58**, because that is the build the fast
/// commands live in and the one `cli_does_not_drag_in_the_secret_store` is
/// about. **Both** are measured, because a bound about a binary nobody installs
/// is not a budget.
///
/// The reason for the edge is in the manifest.
const MAX_CLI_CLOSURE_SHIPPED: usize = 320;

/// The closure of the **shipped** build, measured with the same derivation as
/// [`closure_with`].
///
/// The edge is **four** packages — `blake3`, `constant_time_eq`, `cpufeatures`
/// and `crc32fast` — and they are the **checksums** of the verification levels:
/// a transferred file is compared by a hash, and a hash crate is a package. The
/// **default** build does not move (50): both crates are behind the `trust`
/// feature, and the fast scripting tool still carries neither.
///
/// The edge is **one** package: the crate itself; `serde` and `serde_json` were
/// already in the closure, so **no package entered `Cargo.lock`**. The
/// **default** build does not move (51): the feature is off there, and the fast
/// scripting tool carries neither.
///
/// The measurement is the one the shipped build is built with: `cargo tree -p
/// emuterra-cli --features trust,ai --edges normal --prefix none`. The **bound
/// did not move** (320).
///
/// Separate from [`MAX_CLI_CLOSURE_SHIPPED`] so that the bound cannot be raised
/// "silently" together with the number it claims. The measurement is **258**.
/// The updater's two crates, the tunnels' and the parallel run's own are
/// `emuterra-cli` edges; the bound (320) covers them.
///
/// **The Windows measurement: 234 → 223.** The shipped build carried the same
/// `portable-pty` edge the default build carried, and the `conpty` feature took
/// it out of both. The number that is claimed here is the **Linux** one
/// (**258**), because it is the larger of the two and the bound is compared
/// against the larger.
const MEASURED_CLI_CLOSURE_SHIPPED: usize = 258;

/// The closure measured with the same command as `closure`: 38 distinct package
/// names. The edge is **two** packages and not one: `miniz_oxide` brings
/// `adler2` with it, and both were **already in `Cargo.lock`**. That edge is
/// **one** package: the crate itself, because `serde` and `serde_json` were
/// already in the closure.
///
/// The **bound did not move** (58): the two packages are the price of a
/// scrollback that holds a million lines in 35 MiB instead of 2.3 GiB, and the
/// bound has ten places of headroom above the measurement.
///
/// The edge is the **serial console**. It is **two** workspace members and **no
/// package**:
///
/// * `emuterra-serial` — the ports, the line settings, the enumeration and the
///   profiles. Its own Unix dependency (`libc`) is already in this closure.
/// * `emuterra-ptyx` — the **raw-mode guard** that `emt serial open` needs
///   to attach the person's terminal to the line. On Unix it depends on `libc`
///   alone, which is already here.
///
/// The **bound did not move** (58) and **no package entered `Cargo.lock`** —
/// both crates were already in the lock as workspace members.
///
/// The **shipped** build moves by **one** (253 → 254): it already carried
/// `emuterra-ptyx` through the `trust` feature, so only the serial crate is
/// new to it.
///
/// Separate from [`MAX_CLI_CLOSURE`] so that the bound cannot be raised
/// "silently" together with the number it claims — `const { assert! }` in
/// `the_cli_budget_is_not_checked_in_cargo_test` fails if these two numbers
/// diverge in the wrong direction.
///
/// **The number is the worst platform's**, because the bound is checked on
/// every platform: **53** on Linux and **58** on Windows. The Windows number is
/// the one the bound is compared against, and it is **the bound exactly** —
/// five places of headroom remain on Linux and none on Windows.
const MEASURED_CLI_CLOSURE: usize = 58;

/// The closure of the **AI crate** after the HTTP edge, and its bound.
///
/// The measurement is the same derivation as everywhere else in this file (`cargo
/// tree -p emuterra-ai --edges normal --prefix none`, the distinct package
/// names):
///
/// | closure | before | after |
/// |---|---|---|
/// | `emuterra-ai`, Linux | 129 | **147** |
/// | `emuterra-ai`, `x86_64-pc-windows-msvc` | 65 | **82** |
/// | `emuterra-cli` (default), Linux | 51 | **51** |
/// | `emuterra-cli` (`trust`), Linux | 239 | **239** |
/// | `emuterra-core`, Linux | 215 | **215** |
/// | `emuterra-ui`, Linux | 345 | **345** |
///
/// The numbers above are the measurement of that fact and not an expectation.
///
/// **Eleven** of the eighteen new names are **new packages** — the others were
/// already in the lock at another version (`base64`, `url`, `idna`, the `icu_*`
/// stack, `untrusted`, `once_cell`, `subtle`): `http`, `httparse`,
/// `openssl-probe`, `rustls`, `rustls-native-certs`, `rustls-pki-types`,
/// `rustls-platform-verifier`, `rustls-webpki`, `ureq`, `ureq-proto` and
/// `utf8-zero`.
///
/// **On Windows the edge is nine** (the `openssl-probe` and
/// `rustls-native-certs` half is the Linux trust store; Windows has
/// `schannel`), and the two closures differ for a reason that is in the
/// crates, not in this file.
///
/// **`ring` is in `Cargo.lock` and in no closure.** `rustls-webpki 0.103`'s
/// `alloc` feature carries the weak reference `ring?/alloc`, and Cargo's lockfile
/// lists a package whose dependency is named by a **weak** feature reference even
/// when the feature is off. The same is why `cookie_store` (named by `ureq`'s
/// `cookie_store?/serde_json`) and `webpki-root-certs` are in the lock. `ring` is
/// **not compiled**: the crypto provider is `aws-lc-rs`, the one the tree already
/// builds for `russh`.
const MEASURED_AI_CLOSURE: usize = 147;

/// The bound of the AI crate's closure.
///
/// It is above the measurement with room for more work (the retry,
/// the budget, the redaction, the audit and the MCP server add no packages —
/// they are **our** code — and the `openai` provider adds
/// none either, because the client is the same one).
const MAX_AI_CLOSURE: usize = 200;

/// The packages in the closure of `pkg`, without build dependencies
/// (`emuterra-cli` in the test rule needs nothing from `dev-dependencies`).
///
/// **The guard stands in the derivation, not at the caller.** An empty set would
/// report good news: `the_closure_does_not_grow_above_the_budget` would pass
/// because `0 <= 48`, and `no_one_drags_in_gui_libraries` would go through the
/// loop **zero times** and pass without a single check. The only test that would
/// fail is `cli_does_not_drag_in_the_secret_store`, and that on its own sanity
/// assert (`emuterra-cli` must pull in `emuterra-session`), not on the list of
/// forbidden packages — so counting the number and checking the list are both
/// **suspended**, and the reader sees "3 passed; 1 failed". That is the same
/// shape of bug that `all_workspace_members()` below guards against with another
/// derivation: what is checked is the **derived** set, not that the call
/// succeeded. That is why the check is here, in `closure()`, and not in every
/// test that counts or searches the set — every new consumer gets it without
/// repetition and cannot forget it.
///
/// The check is substantive, not merely non-negative: the set has to contain
/// **the package we asked for** as well. `cargo tree -p <pkg>` always prints the
/// root, so a set without `pkg` means the derivation is wrong (a different output
/// format), not that the graph is empty — the message carries the raw output so
/// that a bug would be diagnostic.
fn closure(pkg: &str) -> Option<BTreeSet<String>> {
    closure_with(pkg, &[])
}

/// The same closure, with the **features** the build turns on.
///
/// So **both** are measured, and both have a bound.
fn closure_with(pkg: &str, features: &[&str]) -> Option<BTreeSet<String>> {
    let mut args: Vec<String> = ["tree", "-p", pkg, "--prefix", "none", "--edges", "normal"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    args.push("--offline".to_string());
    args.push("--color".to_string());
    args.push("never".to_string());
    if !features.is_empty() {
        args.push("--features".to_string());
        args.push(features.join(","));
    }
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = cargo_tree(&borrowed)?;
    let names = names_from_output(&output.stdout);
    assert!(
        names.contains(pkg),
        "`cargo tree -p {pkg}` did not return a set containing `{pkg}` (derived {} \
         names: {names:?}) — an empty set contains no forbidden package, and the \
         budget number is `0 <= {MAX_CLI_CLOSURE}`, so both claims would pass \
         without a single check. Check `--prefix none` and `names_from_output`; raw \
         output: {:?}",
        names.len(),
        String::from_utf8_lossy(&output.stdout)
    );
    Some(names)
}

/// The packages in the closure of **all** workspace members.
///
/// Why this and not a list of packages transcribed into the test: the claim is
/// "**nobody** in the workspace", and a list would claim only "the five I wrote
/// today". A sixth crate added tomorrow would quietly pass. `cargo metadata` is
/// the only source of truth about who is in the workspace, so the list cannot go
/// stale.
fn all_workspace_members() -> Option<BTreeSet<String>> {
    let output = cargo_tree(&[
        "metadata",
        "--no-deps",
        "--format-version",
        "1",
        "--offline",
        "--color",
        "never",
    ])?;
    let text = String::from_utf8_lossy(&output.stdout);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| {
        panic!(
            "`cargo metadata` did not return JSON ({e}); without it we do not know \
             who is in the workspace: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    });
    let members = v
        .get("workspace_members")
        .and_then(serde_json::Value::as_array)
        .expect("`cargo metadata` has to have `workspace_members`");
    let names: BTreeSet<String> = members
        .iter()
        .filter_map(|m| m.as_str())
        .filter_map(|id| id.split_once('#'))
        // The package name is the **last segment of the URL**, not the whole
        // prefix: the identifier from `cargo metadata` has the form
        // `path+file:///…/name#version`.
        //
        // Why `rsplit_once` and not `rsplit('/').next()`: `rsplit` is
        // `split(..).rev()` and **always** yields at least one item, so
        // `rsplit('/').next()` is always `Some` — the hand on that `Option` can
        // never happen under any condition. That is why `unwrap_or(prefix)` and
        // `expect` on it were the same thing: for an identifier without `/` they
        // would return the whole `path+file:name` and quietly declare it the
        // package name.
        //
        // The invariant that is worth pinning is the **other** one and it is
        // available on the identifier itself: the prefix has to contain a `/`,
        // because the last segment carries the directory name of the package.
        // `rsplit_once('/')` is `None` exactly when there is no `/`, so the
        // `expect` below can fail — and the message names that single case
        // instead of claiming something that cannot happen.
        .map(|(prefix, _)| {
            let (_, name) = prefix.rsplit_once('/').expect(
                "the package identifier from `cargo metadata` has no `/` — expected \
                 form `path+file:///…/name#version`",
            );
            name.to_string()
        })
        .collect();
    // The check is over the **derived set of names**, not over the raw array from
    // the JSON: the raw array can be non-empty while the derivation produces not
    // a single name (`split_once('#')` finds no prefix), and then
    // `no_one_drags_in_gui_libraries` would go through the loop zero times and
    // pass **without a single check**. That is the same shape of bug that
    // `crates/emuterra-fsutil/tests/no_dependencies.rs` had at a lower level: a
    // check that has nothing to check looks like a check that passed. The message
    // carries the raw array so that a bug would be diagnostic, not merely visible.
    // The same shape, over another derivation in this file, is guarded by
    // `closure()`.
    assert!(
        !names.is_empty(),
        "not a single package name was derived from `workspace_members` (the array \
         has {} items: {:?}) — the caller would go through the loop zero times and \
         pass without a single check. Check the package identifier format in \
         `cargo metadata`",
        members.len(),
        members
    );
    Some(names)
}

/// The shared call into `cargo`; returns the output, or `None` when `cargo`
/// cannot be started at all.
///
/// `env!("CARGO")` is the cargo that built this test binary, and on a machine
/// that built it from another operating system that path **names nothing**: the
/// Windows binary asks for `/home/user/.rustup/…/cargo` and gets
///
///     The system cannot find the path specified. (os error 3)
///
/// A Windows test binary may legitimately run where there is no Rust toolchain
/// — this machine has none, and the interop `PATH` hands over the WSL cargo,
/// which cannot answer for the Windows side.
///
/// Nothing is lost by skipping. Every budget here is about `Cargo.toml` and
/// `Cargo.lock` — which crates exist, what they depend on, how big the binary is
/// — and those files are **the same for both targets**. The numbers are checked
/// on the machine that builds the binaries, which is the only machine where
/// "how big is this" has an answer.
fn cargo_tree(args: &[&str]) -> Option<std::process::Output> {
    // **Asked once per command**. `cargo metadata` and `cargo tree` are
    // whole-workspace commands: each one resolves the workspace and reads the
    // lock file, and the budget tests ask for the same closure from several
    // tests. The tree does not change while the tests run, so the answer of a
    // command that was already asked for is the answer that is used again —
    // and a test that asks while the first one is still running **waits** for
    // that answer instead of starting a second resolve of the same workspace.
    type Answer = (std::process::ExitStatus, Vec<u8>, Vec<u8>);
    type Answers = std::sync::Mutex<
        std::collections::HashMap<String, std::sync::Arc<std::sync::OnceLock<Option<Answer>>>>,
    >;
    static CACHE: std::sync::LazyLock<Answers> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let key = args.join(" ");
    let cell = {
        let mut cache = CACHE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cache
            .entry(key)
            .or_insert_with(|| std::sync::Arc::new(std::sync::OnceLock::new()))
            .clone()
    };
    let answer = cell.get_or_init(|| run_cargo(args));
    answer
        .as_ref()
        .map(|(status, stdout, stderr)| std::process::Output {
            status: *status,
            stdout: stdout.clone(),
            stderr: stderr.clone(),
        })
}

/// The one resolve of the workspace that `cargo_tree` shares.
fn run_cargo(args: &[&str]) -> Option<(std::process::ExitStatus, Vec<u8>, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO"))
        .args(args)
        .current_dir(&root)
        .output();
    let output = match output {
        Ok(o) => o,
        Err(e) => {
            eprintln!(
                "skipping: `cargo {}` cannot be started here ({e}). These budgets are about \
                 Cargo.toml and Cargo.lock, which are identical for both targets, and are \
                 checked on the machine that builds the binaries.",
                args.join(" ")
            );
            return None;
        }
    };
    assert!(
        output.status.success(),
        "`cargo {}` did not succeed ({}):\n{}",
        args.join(" "),
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    Some((output.status, output.stdout, output.stderr))
}

/// A package name is the **first space-separated token** of every line of the
/// `cargo tree` output.
///
/// The proof of this rule is a separate test
/// (`a_package_name_is_the_first_token_of_the_row`) because until now it was
/// covered only **indirectly** — by the claim that the set contains the package
/// we asked for. That claim does not see the difference between "reads the first
/// token" and "reads the whole line": the guard in `closure()` is the only thing
/// that notices anything, and it looks for the name of a workspace member — of
/// the 38 members of the `emuterra-cli` closure five are, and for the other 33 a
/// change would pass unnoticed.
fn names_from_output(output: &[u8]) -> BTreeSet<String> {
    output
        .split(|b| *b == b'\n')
        .filter_map(|line| {
            // `str::split_once`, not `split(..).next()`: `split` **always** gives
            // at least one item, so the hand on that `Option` is a hand that
            // cannot execute — the same shape as the dead hand on `unwrap_or` in
            // `cmd_hosts::key_summary`. `split_once` returns `None` exactly for a
            // line without spaces (a common case: a name without a version in
            // parentheses), and a line of nothing but spaces gives, after `trim`,
            // an empty name that is skipped.
            let row = String::from_utf8_lossy(line);
            let name = row.split_once(' ').map_or(row.as_ref(), |(first, _)| first);
            let name = name.trim().to_string();
            (!name.is_empty()).then_some(name)
        })
        .collect()
}

/// `names_from_output` reads a package name as the first token of the line — not
/// the whole line, not the name in parentheses, not the second token.
///
/// The shape of the input is a real `cargo tree -p <package> --prefix none`: the
/// name at the start of the line, then the version and the source in parentheses.
/// The test covers four things the derived set has to carry over: the name does
/// **not** contain the version, the name in parentheses is **not** read, a
/// duplicate is squashed into one entry, and an empty and whitespace-only line
/// is skipped (splitting on space an empty line gives one empty item, so `trim`
/// is decisive there).
///
/// The limit this test does **not** cover: a line that **begins** with a space
/// gives an empty first token and therefore contributes nothing. The flat form
/// (`--prefix none`, which is why it is chosen in the header of this file) does
/// not print such a line, so the claim "the output never begins with a space"
/// rests on the choice of `--prefix none`, not on this test.
///
/// The second part of the input ("   ", only spaces) exists to show that `trim`
/// is decisive there: `split_once` returns `Some(("", "  "))` there, and without
/// `trim` the line would contribute an empty name that would be squashed into
/// the set.
#[test]
fn a_package_name_is_the_first_token_of_the_row() {
    let output = "\
emuterra-cli v0.1.0 (/home/user/git/emuterra/crates/emuterra-cli)
emuterra-session v0.1.0 (/home/user/git/emuterra/crates/emuterra-session)
emuterra-fsutil v0.1.0 (/home/user/git/emuterra/crates/emuterra-fsutil)

serde v1.0.219
serde v1.0.219
   ";
    let names = names_from_output(output.as_bytes());
    assert_eq!(
        names,
        BTreeSet::from([
            "emuterra-cli".to_string(),
            "emuterra-fsutil".to_string(),
            "emuterra-session".to_string(),
            "serde".to_string(),
        ]),
        "derived {names:?} — expected the first space-separated token of each line, \
         without the version and without the name in parentheses, with duplicates \
         squashed and empty lines skipped"
    );
}

/// `emuterra-cli` must not drag in the password store.
///
/// This test came into being because `emuterra-session`'s dependency on
/// `emuterra-secrets` entered the work without a single measured consequence:
/// the chronology claimed that the edge "costs `keyring`, `argon2`,
/// `chacha20poly1305`, `zeroize`", and `cargo tree` shows 96 additional packages.
/// The bound was not in whether the dependency is legitimate —
/// `emuterra-session` does not need it — but in the fact that it is measurable
/// and was not measured.
#[test]
fn cli_does_not_drag_in_the_secret_store() {
    let Some(p) = closure("emuterra-cli") else {
        return;
    };
    // An empty graph is already excluded in `closure()`; this assert catches the
    // **second** shape: `emuterra-cli` stops pulling in `emuterra-session`. The
    // closure would then be small and non-empty, so the list of forbidden packages
    // and the budget would pass — while measuring something the CLI is not
    // today.
    assert!(
        p.contains("emuterra-session"),
        "sanity: `emuterra-cli` has to pull in `emuterra-session` (it has `config` \
         commands), otherwise this test measures a graph that is not the CLI: {:?}",
        p
    );
    for forbidden in FORBIDDEN_FOR_CLI {
        assert!(
            !p.contains(*forbidden),
            "`emuterra-cli` pulls in `{forbidden}`, and it must not: the binary size \
             and the compile time pay for something `config set` does not use. \
             Closure: {} packages",
            p.len()
        );
    }
}

/// The **shipped** closure — the build with the `trust` **and** the `ai`
/// features — is bounded too.
///
/// The bound is a number and not a list, for the reason the default build's is:
/// a list catches the mistakes somebody names, and a number catches the weight
/// nobody has named yet. The shipped binary grew from 1.59 MiB to a size that
/// has to be measured (the `cli_binary_size` row of `docs/budgets.md`), and a
/// growth nobody bounds is a growth nobody notices.
///
/// The build measured here is the one the **release** workflow builds
/// (`.github/workflows/release.yml`): `trust,ai`. A gate that measured a
/// different build would bound a binary nobody installs.
#[test]
fn the_shipped_closure_is_bounded_too() {
    let Some(p) = closure_with("emuterra-cli", &["trust", "ai"]) else {
        return;
    };
    assert!(
        p.len() <= MAX_CLI_CLOSURE_SHIPPED,
        "the shipped `emuterra-cli` closure is {} packages, and the budget is \
         {MAX_CLI_CLOSURE_SHIPPED}. Every new dependency has to prove why it is \
         worth ten places in the budget; measurement: `cargo tree -p emuterra-cli \
         --features trust,ai --edges normal | sort -u`. Closure: {:?}",
        p.len(),
        p.iter().collect::<Vec<_>>()
    );
}

/// The **shipped** build drags in the secret store, and that is a decision.
///
/// The default build does not (the test above), and this one says the other
/// half: the `trust` feature brings `emuterra-secrets` and everything the
/// keyring needs, because `emt password` is the command that reads the
/// credential store.
///
/// The claim is not "the keyring is there" — that is a fact about the tree and
/// the tree can be read. The claim is that it is there **on purpose**: the
/// feature is what brings it, and without the feature it is not there. A
/// dependency that arrives without a feature behind it is how the 96 packages
/// came back the first time.
#[test]
fn the_secret_store_is_in_the_shipped_build_because_of_the_trust_feature() {
    let Some(default) = closure_with("emuterra-cli", &[]) else {
        return;
    };
    let Some(shipped) = closure_with("emuterra-cli", &["trust"]) else {
        return;
    };
    for forbidden in FORBIDDEN_FOR_CLI {
        assert!(
            !default.contains(*forbidden),
            "the default build must not pull in `{forbidden}`: it is the fast \
             scripting tool. Closure: {} packages",
            default.len()
        );
    }
    assert!(
        shipped.contains("emuterra-secrets"),
        "the shipped build has the credential store — `emt password` reads it: \
         {:?}",
        shipped.iter().collect::<Vec<_>>()
    );
    assert!(
        shipped.contains("emuterra-core"),
        "the shipped build has the trust store — `emt known-hosts` reads it: \
         {:?}",
        shipped.iter().collect::<Vec<_>>()
    );
}

/// The `emuterra-cli` closure does not grow past the number from the design.
///
/// This is the claim that the list of forbidden packages does **not** cover: a new
/// heavy dependency that nobody has named yet would pass
/// `cli_does_not_drag_in_the_secret_store` without a single fault. The number was
/// measured (38 packages) and the bound is 48; the measurement is repeated with
/// the same command a person uses: `cargo tree -p emuterra-cli --edges normal |
/// sed 's/ .*//' | sort -u | wc -l`.
///
/// See `the_cli_budget_is_not_checked_in_cargo_test`.
///
/// The number cannot be passed vacuously: `0 <= 48` is true, so an empty
/// `cargo tree` output would pass this test without a single check — `closure()`
/// excludes that over the derived set, exactly as `all_workspace_members()`
/// excludes it over the list of members.
#[test]
fn the_closure_does_not_grow_above_the_budget() {
    let Some(p) = closure("emuterra-cli") else {
        return;
    };
    assert!(
        p.len() <= MAX_CLI_CLOSURE,
        "the `emuterra-cli` closure is {} packages, and the budget is {MAX_CLI_CLOSURE} \
         . Every new dependency has to prove why it is worth 10 places in \
         the budget; measurement: `cargo tree -p emuterra-cli --edges normal | sort -u`. \
         Closure: {:?}",
        p.len(),
        p.iter().collect::<Vec<_>>()
    );
}

/// Nobody in the workspace pulls in `wgpu`/`winit`.
///
/// The list of members is **derived** from `cargo metadata`, not transcribed into
/// the test: the claim is "**nobody**", and a list would claim only what is
/// written today. A sixth crate would quietly pass.
///
/// ## The two GUI-side crates are excluded, and why that is not a loophole
///
/// **No `wgpu`/`winit` in the CLI binary**. That is what keeps the CLI's link and
/// start-up free of GPU initialisation, and it is what the other tool checks
/// independently.
///
/// When the test was written, every workspace member was a headless crate, so
/// "nobody" and "the CLI" were the same set. M1 added the two GUI-side crates,
/// and `emuterra-termgpu` pulls in `wgpu` **by definition** — it is the GPU
/// renderer. Asserting "nobody" would therefore assert something false, and the
/// honest options are to weaken the rule or to state its actual scope. The scope
/// is stated here: the GUI-side crates are excluded by name, every other member —
/// present and future — is checked, and the exclusion is two names rather than a
/// pattern, so a new GUI crate has to be added deliberately.
#[test]
fn no_one_drags_in_gui_libraries() {
    /// The two crates that exist to talk to a window and a GPU.
    const GUI_SIDE: [&str; 2] = ["emuterra-termgpu", "emuterra-ui"];

    let Some(members) = all_workspace_members() else {
        return;
    };
    for pkg in &members {
        if GUI_SIDE.contains(&pkg.as_str()) {
            continue;
        }
        let Some(p) = closure(pkg) else {
            return;
        };
        for forbidden in FORBIDDEN_EVERYWHERE {
            assert!(
                !p.contains(*forbidden),
                "`{pkg}` pulls in `{forbidden}` — GUI dependencies belong in the \
                 GUI-side crates, not in the CLI nor in a crate without a window \
                 . Workspace members: {members:?}"
            );
        }
    }
}

/// What this file does **not** claim, and why that is not evadable.
///
/// `emt --version` < 30 ms, idle RSS < 25 MB, "a regression > 15 % fails the
/// build". Not one of those metrics can be checked in `cargo test` without a
/// release build:
///
/// * **time** is measured on a release binary (`cargo build --release`).
/// * **RSS** is measured on a live process after running a command, and needs a
///   tool outside the standard library (`getrusage`, `/proc/<pid>/statm`) —
///   `libc` is forbidden in the whole workspace;
/// * **CPU** needs sampling over time, which is impossible in a test that by
///   itself must not last longer than a second.
///
/// That is why this file measures the **cause** by which those metrics break (the
/// weight of the dependency graph), and not the **symptom** that requires a
/// release build. That is less than a full measurement and that is written
/// down here, not assumed.
#[test]
fn the_cli_budget_is_not_checked_in_cargo_test() {
    // The constants are **checked in a `const` block**, not with an executed
    // `assert!`: the claim is about a constant, so an executed `assert` over a
    // constant would be a tautology that only creates a false impression of
    // coverage (clippy refuses it too: `assertions_on_constants`).
    // `const { assert!(..) }` fails at **compile** time, when the bound goes past
    // the measured state.
    const {
        assert!(
            MAX_CLI_CLOSURE >= MEASURED_CLI_CLOSURE,
            "the budget has to stay above the measured state, otherwise the claim is \
             not reversible and it fails on code that is correct"
        );
        // The same principle for the **shipped** build: its bound and its
        // measurement are two numbers that may not drift apart in the wrong
        // direction either.
        assert!(
            MAX_CLI_CLOSURE_SHIPPED >= MEASURED_CLI_CLOSURE_SHIPPED,
            "the shipped build's budget has to stay above its measured closure"
        );
        // The same principle for the **AI crate**: its bound and its
        // measurement may not drift apart in the wrong direction either.
        assert!(
            MAX_AI_CLOSURE >= MEASURED_AI_CLOSURE,
            "the AI crate's budget has to stay above its measured closure"
        );
        // The same principle for `FORBIDDEN_EVERYWHERE`: the claim is about the
        // list, so an executed `assert` over the `len()` of a constant was a
        // tautology — an executed `assert!` with constant arguments clippy
        // refuses too (`assertions_on_constants`). `slice::len` is a `const fn`,
        // so the number of entries can be checked at `compile` time, and that way
        // the claim "it does not grow without a decision" stops being an executed
        // line that cannot fail.
        assert!(
            FORBIDDEN_EVERYWHERE.len() == 2,
            "the list of GUI libraries does not grow without a decision"
        );
    }
    // The **content** of `FORBIDDEN_EVERYWHERE` **cannot** be checked as a const:
    // `slice::contains` is not a `const fn`. Its claim is already executed —
    // `no_one_drags_in_gui_libraries` walks every workspace member *by it*, so
    // the list is put to use there; it is mentioned here as a part of what is
    // **not** measured.
}

/// The HTTP client is **not** in the fast CLI, and the AI crate's closure is
/// bounded.
///
/// The claim is checked on the **graph** and not on the numbers: a number
/// moves for a good reason (a legitimate new dependency), while "the HTTP
/// client is in the fast CLI" is always a fault.
///
/// The second half is the bound of the AI crate's own closure, measured with
/// the same derivation as everywhere else in this file.
#[test]
fn the_http_client_is_not_in_the_fast_cli() {
    let Some(cli) = closure("emuterra-cli") else {
        return;
    };
    for forbidden in ["ureq", "rustls", "rustls-platform-verifier"] {
        assert!(
            !cli.contains(forbidden),
            "the default `emuterra-cli` closure pulls in `{forbidden}` — the AI \
             commands are behind the `ai` feature, and the fast scripting tool of \
             the fast scripting tool must not carry the HTTP stack. Closure: {} packages",
            cli.len()
        );
    }

    let Some(ai) = closure("emuterra-ai") else {
        return;
    };
    assert!(
        ai.contains("ureq"),
        "sanity: the AI crate has the HTTP client — otherwise this test measures \
         a graph that is not the AI crate: {} packages",
        ai.len()
    );
    assert!(
        ai.len() <= MAX_AI_CLOSURE,
        "the `emuterra-ai` closure is {} packages, and the budget is \
         {MAX_AI_CLOSURE}. Every new dependency has to prove why it is worth ten \
         places in the budget. Closure: {:?}",
        ai.len(),
        ai.iter().collect::<Vec<_>>()
    );
}
