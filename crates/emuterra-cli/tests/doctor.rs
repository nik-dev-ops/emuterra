//! The **doctor**, the **version** and the **diagnostics bundle**.
//!
//! The four claims of the task, one test each:
//!
//! * `version_names_the_commit` — the version names the commit the tree is
//!   at, and it is never an empty string;
//! * `build_date_comes_from_source_date_epoch` — the date is
//!   `SOURCE_DATE_EPOCH` and **nothing else** (a build that read the clock
//!   would fail this test);
//! * `doctor_names_every_path` — the doctor names every path the program
//!   knows **and says which one is missing**;
//! * `the_bundle_holds_no_secret_and_no_home_path` — the bundle a person
//!   attaches to a support request holds neither.

use emuterra_cli::build_info;
use emuterra_cli::cmd_doctor;
use emuterra_cli::Ctx;
use emuterra_session::Paths;
use std::path::{Path, PathBuf};

/// The repository root — two levels above this crate.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The commit of the checkout, or `None` when there is none.
///
/// `None` is a real answer: a release tarball has no `.git`, and a machine
/// without `git` cannot ask. The test then checks the **other** half of the
/// claim — that the value is the word `unknown` and not an empty string.
///
/// `git` is asked first, and the `HEAD` file itself is read when it cannot
/// be: a build on Windows has no `git` guaranteed on `PATH`, and the tree
/// the Windows suite runs against is a **mirror** of the checkout with its
/// `.git` reduced to `HEAD` (the object database is a gigabyte and no test
/// reads it). Without the second half, a mirror of a git checkout reads as a
/// release tarball and the test would demand `unknown` from a binary that
/// legitimately names its commit.
fn git_head() -> Option<String> {
    if let Some(head) = ask_git() {
        return Some(head);
    }
    read_head_file(&repo_root())
}

/// `git rev-parse HEAD`, when git is there and the directory is a checkout.
fn ask_git() -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo_root())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    commit_of(text.trim())
}

/// The commit `HEAD` names, read out of the checkout **without git**.
///
/// `HEAD` is either a commit (a detached checkout) or `ref: <ref>`, and the
/// ref is either a file under the git directory or one line of `packed-refs`.
/// That is all `rev-parse HEAD` needs, and it is what a mirror can carry.
fn read_head_file(repo: &Path) -> Option<String> {
    let dot = repo.join(".git");
    let dir = if dot.is_dir() {
        dot
    } else {
        // A worktree's `.git` is a **file** naming the real directory.
        let text = std::fs::read_to_string(&dot).ok()?;
        let relative = text.trim().strip_prefix("gitdir: ")?;
        repo.join(relative)
    };
    let head = std::fs::read_to_string(dir.join("HEAD")).ok()?;
    let head = head.trim();
    let Some(reference) = head.strip_prefix("ref: ") else {
        return commit_of(head);
    };
    if let Ok(text) = std::fs::read_to_string(dir.join(reference)) {
        return commit_of(text.trim());
    }
    let packed = std::fs::read_to_string(dir.join("packed-refs")).ok()?;
    for line in packed.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.starts_with('^') {
            continue;
        }
        if let Some((sha, name)) = line.split_once(' ') {
            if name == reference {
                return commit_of(sha);
            }
        }
    }
    None
}

/// A 40-character commit, or `None` for anything else.
fn commit_of(text: &str) -> Option<String> {
    if text.len() == 40 && text.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(text.to_string())
    } else {
        None
    }
}

/// The civil date of an epoch second — computed **here**.
///
/// The test is an **independent oracle**: it does not call the build script's
/// arithmetic, so a build that computed the date differently (or read the
/// clock) is caught rather than agreed with.
fn civil_date(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    } as u32;
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02}")
}

/// The paths the program knows — the list the doctor must name.
///
/// Written out here on purpose: a test that asked the doctor for its own
/// list would pass for a doctor that named nothing.
const KNOWN_PATHS: [&str; 19] = [
    "config directory",
    "data directory",
    "cache directory",
    "settings",
    "bookmarks",
    "session presets",
    "vault",
    "ai profiles",
    "syntax definitions",
    "override catalogues",
    "shell integration",
    "scrollback",
    "layout",
    "runtime directory",
    "logs",
    "transfers journal",
    "ipc socket",
    "instance lock",
    "ssh config",
];

/// A **temporary** installation — nothing here is the developer's own.
fn installation(dir: &Path) -> Paths {
    Paths {
        config: dir.join("config"),
        data: dir.join("data"),
        cache: dir.join("cache"),
        portable_base: None,
    }
}

/// The version names the **commit** the tree is at.
///
/// The claim has two halves and both are checked: the value is a commit (or
/// the word `unknown`, which is what a release tarball gets), and it is
/// **never** an empty string — an empty string is a version that names
/// nothing and looks like an answer.
#[test]
fn version_names_the_commit() {
    let sha = build_info::GIT_SHA;
    assert!(
        !sha.is_empty(),
        "the version must name the commit or say `unknown` — never nothing"
    );
    match git_head() {
        Some(head) => {
            assert_eq!(
                sha, head,
                "the compiled-in commit must be the commit the tree is at"
            );
        }
        // The test cannot see the checkout (a Windows run of a WSL worktree,
        // whose `.git` file points at a Linux path), but the build could: the
        // value is then a full commit hash or `unknown`, never anything else.
        None => assert!(
            sha == "unknown" || (sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())),
            "a build that cannot ask git must say `unknown`, else a full commit: {sha:?}"
        ),
    }
    // The version **line** carries it — a fact that is compiled in and not
    // printed is a fact the person never sees.
    let line = build_info::version_line();
    assert!(
        line.contains(sha),
        "the version line must carry the commit: {line}"
    );
    assert!(line.contains(build_info::VERSION));
    assert!(line.contains(build_info::RUSSH_VERSION));
}

/// The build date is **`SOURCE_DATE_EPOCH`** and nothing else.
///
/// The clock is never read: a build that read it would give a different
/// binary on every build, and a shipped program whose build date changes
/// cannot answer "what is this build".
#[test]
fn build_date_comes_from_source_date_epoch() {
    let expected = match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(raw) => match raw.trim().parse::<u64>() {
            Ok(seconds) => Some(civil_date(seconds)),
            Err(_) => None,
        },
        Err(_) => None,
    };
    match expected {
        Some(date) => assert_eq!(
            build_info::BUILD_DATE,
            date,
            "the build date must be the epoch's date and not the clock's"
        ),
        None => assert_eq!(
            build_info::BUILD_DATE,
            "unknown",
            "without `SOURCE_DATE_EPOCH` there is no date — and the clock is not one"
        ),
    }
}

/// The doctor names **every** path the program knows, and says which one is
/// missing.
///
/// A doctor that lists what is there and says nothing about what is absent is
/// half a doctor.
#[test]
fn doctor_names_every_path() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = installation(dir.path());
    std::fs::create_dir_all(&paths.config).expect("the config directory");
    std::fs::write(paths.settings_file(), "ui.renderer = \"cpu\"\n").expect("the settings file");

    let ctx = Ctx::default();
    let report = cmd_doctor::report(&ctx, &paths, Some(dir.path()));

    let names: Vec<&str> = report.paths.iter().map(|f| f.name).collect();
    for expected in KNOWN_PATHS {
        assert!(
            names.contains(&expected),
            "the doctor must name `{expected}`: {names:?}"
        );
    }
    assert_eq!(
        report.paths.len(),
        KNOWN_PATHS.len(),
        "the doctor must name every path the program knows and no other: {names:?}"
    );

    // The settings file is there; the vault is not. Both are said.
    let settings = report
        .paths
        .iter()
        .find(|f| f.name == "settings")
        .expect("the settings");
    assert!(settings.present, "the settings file was created");
    let vault = report
        .paths
        .iter()
        .find(|f| f.name == "vault")
        .expect("the vault");
    assert!(
        !vault.present,
        "there is no vault file in a fresh installation"
    );

    // The paths are shown relative to the home — the rule that keeps a
    // person's user name out of a file they send to somebody else. A path
    // that is **not** under the home is shown as its last two segments.
    for fact in &report.paths {
        let relative = fact.shown.starts_with("~/")
            || fact.shown.starts_with("%APPDATA%")
            || fact.shown.starts_with("%LOCALAPPDATA%")
            || fact.shown.starts_with("%USERPROFILE%");
        assert!(
            relative || fact.shown.split(['/', '\\']).count() <= 2,
            "a path is shown relative to the home or as its last two segments: {}",
            fact.shown
        );
    }
    assert!(
        !report_text(&report).contains(&dir.path().to_string_lossy().to_string()),
        "the report must not carry the home path"
    );
}

/// The report's text — the **one** rendering the bundle holds.
fn report_text(report: &cmd_doctor::Report) -> String {
    cmd_doctor::report_text(report)
}

/// The **binary's own size** is measured against `log.max_binary_mb`.
///
/// The bound is the settings' own — the schema's default **is** the bound the
/// budget table's `cli_binary_size` row uses — and the doctor says when the
/// program is over it.
///
/// The test sets the bound to its **smallest** value, so the program is over
/// it whatever the machine's build produced.
#[test]
fn the_doctor_says_when_the_binary_is_over_the_bound() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = installation(dir.path());
    std::fs::create_dir_all(&paths.config).expect("the config directory");
    std::fs::write(paths.settings_file(), "log.max_binary_mb = \"1\"\n")
        .expect("the settings file");

    let ctx = Ctx::default();
    let report = cmd_doctor::report(&ctx, &paths, Some(dir.path()));
    let text = report_text(&report);
    assert!(
        text.contains("log.max_binary_mb"),
        "the doctor says the bound and names the key: {text}"
    );
}

/// **The doctor spells a Windows path the Windows way**.
///
/// The doctor used to print `~/AppData/Roaming/emuterra` on Windows: a tilde
/// over a Unix-shaped path, which is neither the `~` of the rule nor a path
/// Windows shows anywhere. On Windows the home-relative path is spelled with
/// the shell folder Windows names — `%APPDATA%`, `%LOCALAPPDATA%` or
/// `%USERPROFILE%` — and the separator is the Windows one.
///
/// The **user name is still not printed**: the folder is named, not the
/// person, so the bundle still holds no home path.
#[test]
fn a_windows_path_is_spelled_the_windows_way() {
    if cfg!(windows) {
        let home = Path::new(r"C:\Users\tester");
        assert_eq!(
            cmd_doctor::redact_path(
                Path::new(r"C:\Users\tester\AppData\Roaming\emuterra\settings.toml"),
                Some(home)
            ),
            r"%APPDATA%\emuterra\settings.toml",
            "the roaming folder is the one Windows names"
        );
        assert_eq!(
            cmd_doctor::redact_path(
                Path::new(r"C:\Users\tester\AppData\Local\emuterra\cache"),
                Some(home)
            ),
            r"%LOCALAPPDATA%\emuterra\cache",
            "the local folder is the one Windows names"
        );
        assert_eq!(
            cmd_doctor::redact_path(Path::new(r"C:\Users\tester\.ssh\config"), Some(home)),
            r"%USERPROFILE%\.ssh\config",
            "a path under the profile is the profile"
        );
        assert!(
            !cmd_doctor::redact_path(
                Path::new(r"C:\Users\tester\AppData\Roaming\emuterra\settings.toml"),
                Some(home)
            )
            .contains("tester"),
            "the user name is never printed"
        );
    } else {
        let home = Path::new("/home/tester");
        assert_eq!(
            cmd_doctor::redact_path(
                Path::new("/home/tester/AppData/Roaming/emuterra/settings.toml"),
                Some(home)
            ),
            "~/AppData/Roaming/emuterra/settings.toml",
            "the Unix spelling keeps the tilde"
        );
    }
}

/// The bundle holds **no secret and no home path**.
///
/// The bundle is a file a person attaches to a support request. It holds the
/// facts about the installation and **no file's contents** — and a note of the
/// settings file quotes the **value** the person wrote, which is redacted
/// before it is printed.
#[test]
fn the_bundle_holds_no_secret_and_no_home_path() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let paths = installation(dir.path());
    std::fs::create_dir_all(&paths.config).expect("the config directory");
    // A value the schema refuses: the settings file's own warning quotes it,
    // and the doctor must not carry it into a file that travels.
    const MARKER: &str = "MARKER-SECRET-123";
    std::fs::write(
        paths.settings_file(),
        format!("ui.renderer = \"{MARKER}\"\n"),
    )
    .expect("the settings file");
    // A key file, for the same reason: the bundle must not open it either.
    std::fs::write(
        dir.path().join("id_ed25519"),
        "-----BEGIN KEY-----\nMARKER\n",
    )
    .expect("the key file");

    let ctx = Ctx::default();
    let bundle = dir.path().join("emuterra-diagnostics.zip");
    let out = cmd_doctor::write_bundle(&ctx, &paths, Some(dir.path()), &bundle);
    assert_eq!(out.code, 0, "the bundle must be written: {out:?}");

    let bytes = std::fs::read(&bundle).expect("the bundle");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        !text.contains(MARKER),
        "the bundle must hold no secret: it still carries the marker"
    );
    assert!(
        !text.contains(&dir.path().to_string_lossy().to_string()),
        "the bundle must hold no home path"
    );
    // It is a zip, and it holds the report.
    assert!(
        bytes.starts_with(b"PK\x03\x04"),
        "the bundle must be a zip file"
    );
    assert!(
        text.contains("emuterra"),
        "the bundle must hold the report: {text}"
    );
    assert!(
        text.contains("paths"),
        "the bundle must hold the paths: {text}"
    );
    // The same rule on the **console** answer: the doctor's output is meant
    // to be pasted into a support request.
    let report = cmd_doctor::report(&ctx, &paths, Some(dir.path()));
    let printed = report_text(&report);
    assert!(
        !printed.contains(MARKER),
        "the doctor's own output must hold no secret either"
    );
}

/// # The known-folder fallback never writes into the working directory
///
/// Found by a measurement harness: a run whose environment pointed
/// `USERPROFILE`, `APPDATA`, `LOCALAPPDATA` and `HOME` at a temporary
/// directory made the platform's known-folder API answer `None` for all three
/// of the program's directories, and `Paths::installed()` fell back to the
/// **relative** `.config/emuterra` — so the settings, the vault and the
/// transfer journal were written into **whatever directory the person had
/// started the program from**, and a journal naming a real host appeared as
/// an untracked file inside a source tree. The fallback is absolute now
/// (home, then the temporary directory — `Paths::fallback_dir`), and this is
/// the proof, run against the **real binary** because the known-folder API of
/// a live process does not re-read variables a test sets (measured): the
/// child's own environment block is what produced the `None` answers on the
/// day.
#[test]
fn a_run_with_sandboxed_known_folders_writes_nothing_into_the_working_directory() {
    let root = std::env::temp_dir().join(format!(
        "emuterra-known-folder-child-{}",
        std::process::id()
    ));
    let home = root.join("home");
    let appdata = home.join("AppData").join("Roaming");
    let local = home.join("AppData").join("Local");
    let cwd = root.join("repo"); // the stand-in for the source tree
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&appdata).expect("roaming");
    std::fs::create_dir_all(&local).expect("local");
    std::fs::create_dir_all(&cwd).expect("repo");

    let out = crate::test_profile::cli()
        .current_dir(&cwd)
        .env("USERPROFILE", &home)
        .env("HOME", &home)
        .env("APPDATA", &appdata)
        .env("LOCALAPPDATA", &local)
        .args(["config", "set", "ui.theme", "emuterra-dark"])
        .output()
        .expect("the binary runs");
    let keep = std::fs::read_dir(&cwd)
        .expect("the working directory exists")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .collect::<Vec<_>>();
    let _ = std::fs::remove_dir_all(&root);

    assert!(
        out.status.success(),
        "config set failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        keep.is_empty(),
        "the run wrote into the working directory: {keep:?}"
    );
}

/// The fallback function is **absolute by construction**, whatever the
/// machine knows about homes — the rule the relative literal broke.
#[test]
fn the_fallback_is_absolute_and_belongs_to_the_program() {
    for parts in [&[".config"][..], &[".local", "share"][..], &[".cache"][..]] {
        let dir = Paths::fallback_dir(parts);
        assert!(
            dir.is_absolute(),
            "the fallback {parts:?} is relative: {dir:?}"
        );
        assert!(
            dir.ends_with(Path::new("emuterra")),
            "the fallback {parts:?} left the program's own name: {dir:?}"
        );
    }
}
