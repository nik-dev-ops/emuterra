// The **build information** two crates share — `GIT_SHA`, `BUILD_DATE` and the
// `russh` version.
//
// ## Why this file is at the root of the repository
//
// It is **`include!`d** by the two build scripts
// (`crates/emuterra-cli/build.rs` and `crates/emuterra-ui/build.rs`), and
// `include!` takes a path relative to the file that holds the macro — so a
// file **inside** one of the two crates could not be reached by the other.
// A file at the root can be reached by both, and there is **one** implementation
// of the rules below instead of two copies that drift.
//
// The price is that the file is outside both packages, so `cargo package` would
// not carry it. The crates are `publish = false`, and the release is built from
// the repository — the reason is written down here so that it is a decision and
// not an accident.
//
// ## The three rules
//
// 1. **The clock is never read.** The build date is `SOURCE_DATE_EPOCH`
//    (the reproducible-builds.org convention) and **nothing else**. A build
//    that reads the wall clock produces a different binary on every build, and
//    a shipped program whose build date changes cannot answer "what is this
//    build".
// 2. **The commit degrades to `unknown`.** `git rev-parse HEAD` is not
//    available in a release tarball (there is no `.git` there), so the answer
//    is the word `unknown` — and never an empty string, and never a hash that
//    is not the commit.
// 3. **The `russh` version comes from the lock file.** The SSH stack's
//    version is a fact a person needs when they report a problem, and the
//    lock file is where the *resolved* version is written down.
//
// **No package enters `Cargo.lock`**: a build script is not a dependency, and
// this file uses the standard library only.
//
// The comments are `//` and not `//!` on purpose: the file is `include!`d
// **inside** a build script, and an inner doc comment may only appear before
// every other item of a crate.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The value a build uses when it cannot name the thing it was built from.
pub const UNKNOWN: &str = "unknown";

/// The environment variable the **commit** is compiled in under.
pub const GIT_SHA_ENV: &str = "EMUTERRA_GIT_SHA";
/// The environment variable the **build date** is compiled in under.
pub const BUILD_DATE_ENV: &str = "EMUTERRA_BUILD_DATE";
/// The environment variable the **`russh` version** is compiled in under.
pub const RUSSH_VERSION_ENV: &str = "EMUTERRA_RUSSH_VERSION";
/// The environment variable the **settings schema's version** is compiled in
/// under.
pub const SCHEMA_VERSION_ENV: &str = "EMUTERRA_SCHEMA_VERSION";
/// The environment variable the **one line** of the version is compiled in
/// under.
pub const VERSION_DETAIL_ENV: &str = "EMUTERRA_VERSION_DETAIL";

/// The **date** of the epoch, as `YYYY-MM-DD`.
///
/// The calendar arithmetic is written out here (and not taken from a crate):
/// a build script that pulled a date library in would add a package to the
/// build of every crate, and the arithmetic is twenty lines.
///
/// The conversion is the one the "days from the civil epoch" algorithm gives:
/// the epoch is day `0` of the civil calendar's own count, and the leap year
/// is the one the Gregorian calendar has had since 1582 — which is the one
/// every date after 1900 is written in.
pub fn epoch_to_date(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The civil date of a count of days since **1970-01-01**.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // The civil calendar's day count starts on 0000-03-01, so the days are
    // shifted by 719 468 to line the two up.
    let z = days + 719_468;
    // The 400-year era the leap years repeat in. The subtraction for a
    // negative `z` is what makes the division truncate towards minus infinity
    // (Rust truncates towards zero).
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // March is the first month of the shifted year, so the months are counted
    // from it and the January and February are the last two.
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    let year = year + i64::from(month <= 2);
    (year, month, day)
}

/// The commit of the checkout at `repo` — `None` when there is no checkout.
///
/// The answer is `None` and not a guess: a release tarball has no `.git`, a
/// machine without `git` cannot answer, and a repository whose `HEAD` is not a
/// commit (an empty one, a detached one being built) has no hash to give.
pub fn git_head(repo: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let head = text.trim();
    if head.len() == 40 && head.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(head.to_string())
    } else {
        None
    }
}

/// The **git directory** of the checkout at `repo` — where its `HEAD` lives.
///
/// It is a **different path** in a worktree (`.git` is a *file* there that
/// names the real directory), so the build script asks git where the `HEAD`
/// is instead of guessing `<repo>/.git/HEAD`.
pub fn git_dir(repo: &Path) -> Option<PathBuf> {
    let out = Command::new("git")
        .args(["rev-parse", "--absolute-git-dir"])
        .current_dir(repo)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let dir = PathBuf::from(text.trim());
    if dir.as_os_str().is_empty() {
        None
    } else {
        Some(dir)
    }
}

/// The file that holds the checkout's **branch** — the ref a commit moves.
///
/// `HEAD` names the branch and a commit moves the **ref**, not `HEAD`: a
/// build that watched only `HEAD` would keep the commit it was built from, and
/// `emt --version` would name yesterday's commit. The path comes from git
/// itself, because it differs between a checkout (`.git/refs/heads/…`) and a
/// worktree (the real directory's `refs/heads/…`).
pub fn git_ref(repo: &Path) -> Option<PathBuf> {
    let out = Command::new("git")
        .args(["symbolic-ref", "HEAD"])
        .current_dir(repo)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let name = String::from_utf8(out.stdout).ok()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let out = Command::new("git")
        .args(["rev-parse", "--git-path", &name])
        .current_dir(repo)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let path = PathBuf::from(text.trim());
    if path.is_absolute() {
        Some(path)
    } else {
        Some(repo.join(path))
    }
}

/// The version of the package `name` in the lock file at `lock`.
///
/// The lock file is the **resolved** version — the one the build actually
/// links — and not the requirement in a manifest. A package that is not in the
/// lock file has no version to report (`None`).
pub fn lock_version(lock: &Path, name: &str) -> Option<String> {
    let text = std::fs::read_to_string(lock).ok()?;
    let wanted = format!("name = \"{name}\"");
    for block in text.split("[[package]]") {
        let mut is_the_package = false;
        for line in block.lines() {
            let line = line.trim();
            if line == wanted {
                is_the_package = true;
                break;
            }
        }
        if !is_the_package {
            continue;
        }
        for line in block.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("version = \"") {
                let version = rest.strip_suffix('"')?;
                if !version.is_empty() {
                    return Some(version.to_string());
                }
            }
        }
    }
    None
}

/// The **build date** — `SOURCE_DATE_EPOCH` and nothing else.
///
/// The variable is the reproducible-builds.org convention: a build that is
/// given it produces the same bytes every time, and the date it names is the
/// date the *source* was fixed, not the date the build ran.
///
/// A missing or unreadable variable gives `unknown` — **not** the wall clock
/// and **not** an empty string.
pub fn build_date() -> String {
    match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(raw) => match raw.trim().parse::<u64>() {
            Ok(seconds) => epoch_to_date(seconds),
            Err(_) => UNKNOWN.to_string(),
        },
        Err(_) => UNKNOWN.to_string(),
    }
}

/// The version of the settings schema, read out of the **session crate's own
/// source**.
///
/// The settings schema's version is a constant of `emuterra-session`
/// (`SETTINGS_SCHEMA_VERSION`), and the build script cannot ask a crate for a
/// value — so it reads the one line the constant is written in. It is **that**
/// constant and not `SCHEMA_VERSION`, which is the bookmarks file's version:
/// this read took the bookmarks line, and the version line of the program
/// printed it under a field documented as the settings schema. The read is
/// deterministic (a source file, not a clock) and it is **checked**: the command
/// line program's own tests say that the number the build compiled in, the
/// number the session crate holds and the number a `settings.toml` this build
/// writes all agree, so a change of the line that breaks this read is a **red
/// test** and not a wrong version.
pub fn schema_version(session_crate: &Path) -> String {
    let file = session_crate.join("src").join("defaults").join("mod.rs");
    let Ok(text) = std::fs::read_to_string(&file) else {
        return UNKNOWN.to_string();
    };
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("pub const SETTINGS_SCHEMA_VERSION: u32 = ") else {
            continue;
        };
        let Some(value) = rest.strip_suffix(';') else {
            continue;
        };
        let value = value.trim();
        if !value.is_empty() {
            return value.to_string();
        }
    }
    UNKNOWN.to_string()
}

/// Writes the three environment variables into the crate being built.
///
/// `manifest_dir` is the crate's own directory: the workspace root is two
/// levels above it, and the lock file and the checkout are both there.
pub fn emit(manifest_dir: &Path) {
    // The build script of a crate is re-run when a file it names changes, and
    // the default (any file in the package) stops at the package's own
    // directory — so the shared file, the lock file and the checkout's `HEAD`
    // are named here.
    println!("cargo:rerun-if-changed=build.rs");
    let root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| manifest_dir.to_path_buf());
    println!(
        "cargo:rerun-if-changed={}",
        root.join("build_support.rs").display()
    );
    println!("cargo:rerun-if-changed={}", root.join("Cargo.lock").display());

    let repo = root;
    let session_crate = repo.join("crates").join("emuterra-session");
    if session_crate.is_dir() {
        println!(
            "cargo:rerun-if-changed={}",
            session_crate.join("src").join("defaults").join("mod.rs").display()
        );
    }
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");

    let head = git_head(&repo);
    if let Some(dir) = git_dir(&repo) {
        println!("cargo:rerun-if-changed={}", dir.join("HEAD").display());
    }
    // The **ref** as well: a commit moves `refs/heads/<branch>`, and `HEAD`
    // only names it. Without this the compiled-in commit is the one the build
    // started at, and `emt --version` names a commit the tree is not at.
    if let Some(path) = git_ref(&repo) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let sha = head.unwrap_or_else(|| UNKNOWN.to_string());
    println!("cargo:rustc-env={GIT_SHA_ENV}={sha}");

    let date = build_date();
    println!("cargo:rustc-env={BUILD_DATE_ENV}={date}");

    let lock = repo.join("Cargo.lock");
    let russh = lock_version(&lock, "russh").unwrap_or_else(|| UNKNOWN.to_string());
    println!("cargo:rustc-env={RUSSH_VERSION_ENV}={russh}");

    let schema = schema_version(&session_crate);
    println!("cargo:rustc-env={SCHEMA_VERSION_ENV}={schema}");

    // The one line `--version` prints, composed **here** so that it is a
    // `&'static str` — which is what clap's `version` takes.
    let version = env!("CARGO_PKG_VERSION");
    let detail = format!(
        "{version} (sha {sha}, built {date}, russh {russh}, schema {schema})"
    );
    println!("cargo:rustc-env={VERSION_DETAIL_ENV}={detail}");

    // ## The Windows stack
    //
    // A Windows executable reserves **1 MiB** of stack unless it asks for
    // another; Linux gives **8 MiB**. `ci/win-test.sh` measured what that
    // costs the command line program: the `debug` `emt.exe` answered
    // `thread 'main' has overflowed its stack` (exit `-1073741571`) for
    // `--version` and for most commands, because clap's debug-build command
    // tree for this program does not fit in 1 MiB. The window's own `debug`
    // binary answered the same thing on `ci/win-test.sh`, so the same
    // reserve is asked for here, once, for **both** binaries: `/STACK`
    // restores the platform parity (8 MiB, the reserve Linux gives) and
    // changes nothing else — unlike moving the work onto a thread with an
    // explicit `stack_size`, which would make it run somewhere other than
    // the main thread. Checked in the PE header with `llvm-readobj
    // --file-headers`: `SizeOfStackReserve: 8388608`.
    //
    // Only the **MSVC** target gets the argument: the GNU Windows linker
    // spells it `--stack`, and this workspace builds and tests the MSVC one.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        println!("cargo:rustc-link-arg=/STACK:8388608");
    }
}
