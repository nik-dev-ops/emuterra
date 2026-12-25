use std::path::{Path, PathBuf};

use crate::macros::MACROS_DIR_NAME;
use crate::{FileLock, Settings};

/// The syntax directory **beside** a given `settings.toml`.
///
/// A free function and not a second place the answer lives: [`Paths::syntax_dir`]
/// is this one with the default path, and a window that was given a settings
/// file by hand asks **this**, so the directory is beside the file the person
/// actually has and not beside the one the platform would choose.
///
/// A `settings.toml` with **no** directory part (`settings.toml` in the
/// current directory) puts the syntax directory in `./syntax` — beside the
/// file, which is the rule.
pub fn syntax_dir_beside(settings_file: &Path) -> PathBuf {
    settings_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("syntax")
}

/// The **shell-integration directory** beside a given `settings.toml`.
///
/// The same rule as [`syntax_dir_beside`] and for the same reason: the
/// scripts are written **beside the settings file**, and a command that was
/// given a settings file by hand must ask **this** — beside the file the
/// person actually has and not beside the one the platform would choose.
pub fn shell_integration_dir_beside(settings_file: &Path) -> PathBuf {
    settings_file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("shell_integration")
}

/// The name of the file that makes a copy of the program **portable**.
///
/// ## Why a file and not a setting
///
/// Because a portable copy is a copy of the **program**: a person who puts the
/// program on a USB stick has to be able to make it portable **without** a
/// settings file — and without writing anything into the machine they are on.
/// A setting would have to be written into the very file a portable copy is
/// not allowed to write, so the switch cannot be one.
pub const PORTABLE_FLAG: &str = "portable.flag";

/// The name of the directory a portable copy keeps **every** file in.
pub const PORTABLE_DATA: &str = "data";

/// The directory the running **executable** is in.
///
/// The executable's own directory and **not** the working directory: a portable
/// copy on a USB stick is started from wherever the person happens to be, and
/// the file that makes it portable is beside the **program**, not beside the
/// place it was started from.
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}

/// The base directory of the portable copy whose executable is in `exe_dir`.
///
/// `None` when there is no `portable.flag` beside it — the ordinary case, and
/// the one that changes nothing.
pub fn portable_base_in(exe_dir: &Path) -> Option<PathBuf> {
    if exe_dir.join(PORTABLE_FLAG).is_file() {
        Some(exe_dir.join(PORTABLE_DATA))
    } else {
        None
    }
}

/// The base directory of **this** program, when it is a portable copy.
///
/// `None` for an installed program. It is the **program's** answer and not a
/// setting's: the flag is a file beside the executable, so the window
/// and the command line cannot disagree about it — they both ask
/// this.
pub fn portable_base() -> Option<PathBuf> {
    exe_dir().and_then(|dir| portable_base_in(&dir))
}

/// The name of the **third-party notices** file — the name the installer
/// (`packaging/windows/emuterra.nsi`) and the packaging script
/// (`ci/package-linux.sh`) put beside the program.
///
/// It lives here, with the finder below, and **not** in the command line's
/// crate: the window's *Help → Licences* panel and `emt licenses` answer
/// the same question, and a name written out twice is a second answer to
/// *"which file holds the notices"*.
pub const NOTICES_NAME: &str = "THIRD-PARTY-NOTICES.txt";

/// What a notices file holds — **where it is** and **how many entries**.
///
/// ## Why the file is counted and not printed
///
/// Because the file is long — five hundred crates and their licence texts —
/// and a person who wants to read it wants to **open** it. The count is the
/// fact that says whether the file is the one the build shipped: a file with
/// three entries in it is a file from another program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notices {
    /// The file the notices are in.
    pub path: PathBuf,
    /// How many crates it lists.
    pub crates: usize,
    /// How many vendored assets it lists.
    pub assets: usize,
}

impl Notices {
    /// How many entries the file holds in all.
    pub fn total(&self) -> usize {
        self.crates + self.assets
    }
}

/// Why a notices file could not be read, or is not one.
///
/// A type and not a sentence: the command line and the window say the refusal
/// in their own words, and both get the **same** facts from the same place.
#[derive(Debug)]
pub enum NoticesError {
    /// The file could not be read — it is not there, or not readable.
    Unreadable {
        /// The file that was tried.
        path: PathBuf,
        /// Why the read failed.
        source: std::io::Error,
    },
    /// The file was read and holds **no** `crate: ` and no `asset: ` line — it
    /// is some other file.
    NoEntries {
        /// The file that was read.
        path: PathBuf,
    },
}

impl std::fmt::Display for NoticesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoticesError::Unreadable { path, source } => write!(
                f,
                "the notices file cannot be read: {}: {source}",
                path.display()
            ),
            NoticesError::NoEntries { path } => write!(
                f,
                "{} holds no entries — it is not the notices file",
                path.display()
            ),
        }
    }
}

impl std::error::Error for NoticesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NoticesError::Unreadable { source, .. } => Some(source),
            NoticesError::NoEntries { .. } => None,
        }
    }
}

/// The notices file **beside the program in `dir`** — where the installer puts
/// it.
///
/// `None` when there is none. It is a free function and not a second answer:
/// [`notices_beside_program`] is this one with the executable's own directory,
/// and a test that has no installer can ask **this**.
pub fn notices_beside_in(dir: &Path) -> Option<PathBuf> {
    let beside = dir.join(NOTICES_NAME);
    if beside.is_file() {
        return Some(beside);
    }
    // A macOS bundle keeps its programs in `Contents/MacOS` and every other
    // file in `Contents/Resources`.
    if !dir.ends_with("Contents/MacOS") {
        return None;
    }
    let in_bundle = dir.parent()?.join("Resources").join(NOTICES_NAME);
    in_bundle.is_file().then_some(in_bundle)
}

/// The notices file **beside this program** — where the installer puts it.
///
/// The executable's own directory through [`exe_dir`], and `None` when the
/// file is not there: a program that searched the whole disk for it would be a
/// program that reads the machine's directory layout for no reason.
pub fn notices_beside_program() -> Option<PathBuf> {
    exe_dir().and_then(|dir| notices_beside_in(&dir))
}

/// Finds the notices file and counts what is in it.
///
/// ## Where it is looked for, in this order
///
/// 1. the path the person named (`--notices`, and the window's own path);
/// 2. **beside this program** — where the installer puts it;
/// 3. **in the current directory** — where it is in a checkout.
///
/// The file is never searched for on the whole disk. The order is the command
/// line's documented behaviour and it is answered **once**, here, so that the
/// window cannot say a different place than the shell does.
pub fn find_notices(named: Option<&Path>) -> Result<Notices, NoticesError> {
    // An empty `here` is the current directory **as a relative path**: the
    // fallback names `THIRD-PARTY-NOTICES.txt` and not the absolute place the
    // person happened to be standing in.
    find_notices_in(named, exe_dir().as_deref(), Path::new(""))
}

/// [`find_notices`] for the **window**: the same answer, plus — in a build
/// with debug assertions only — the checkout the program was built in.
///
/// An unpackaged build runs from `target/debug/`, with no installer to put the
/// file beside it, so the window would otherwise show a fault on every Help
/// page. The walk goes up from the executable's directory (at most four
/// levels) and takes the first directory that holds both the notices file and
/// a `Cargo.lock`. A release build never walks: its file is the installer's.
pub fn find_notices_for_window() -> Result<Notices, NoticesError> {
    let exe_dir = exe_dir();
    find_notices_for_window_in(exe_dir.as_deref(), Path::new(""), cfg!(debug_assertions))
}

/// [`find_notices_for_window`] with the executable directory, current directory,
/// and build mode named, for deterministic callers and tests.
///
/// The window uses the process paths and build mode above. Naming them here
/// keeps tests from depending on where the test executable was staged.
pub fn find_notices_for_window_in(
    exe_dir: Option<&Path>,
    here: &Path,
    debug_build: bool,
) -> Result<Notices, NoticesError> {
    let first = find_notices_in(None, exe_dir, here);
    if first.is_ok() || !debug_build {
        return first;
    }
    let Some(dir) = exe_dir else { return first };
    match dev_checkout_notices(dir) {
        Some(path) => find_notices(Some(&path)),
        None => first,
    }
}

/// The notices file of the checkout an unpackaged build runs from — see
/// [`find_notices_for_window`].
pub fn dev_checkout_notices(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir.ancestors().take(5).find_map(|dir| {
        let file = dir.join(NOTICES_NAME);
        (file.is_file() && dir.join("Cargo.lock").is_file()).then_some(file)
    })
}

/// [`find_notices`] with its two places named — the shape a test asks.
///
/// `exe_dir` is the directory the file is looked for **beside the program**
/// in, and `here` is the directory it is looked for in last. A test has no
/// installer and must not write into the build's own target directory, so the
/// two are arguments here and the environment's answer in [`find_notices`] —
/// the same seam [`Paths::select`] has.
pub fn find_notices_in(
    named: Option<&Path>,
    exe_dir: Option<&Path>,
    here: &Path,
) -> Result<Notices, NoticesError> {
    let path = match named {
        Some(path) => path.to_path_buf(),
        None => exe_dir
            .and_then(notices_beside_in)
            .unwrap_or_else(|| here.join(NOTICES_NAME)),
    };
    let text = std::fs::read_to_string(&path).map_err(|source| NoticesError::Unreadable {
        path: path.clone(),
        source,
    })?;
    let crates = text
        .lines()
        .filter(|line| line.starts_with("crate: "))
        .count();
    let assets = text
        .lines()
        .filter(|line| line.starts_with("asset: "))
        .count();
    if crates == 0 && assets == 0 {
        return Err(NoticesError::NoEntries { path });
    }
    Ok(Notices {
        path,
        crates,
        assets,
    })
}

/// File locations. All derived from `dirs`, no hardcoded path in the code —
/// unless the program is a **portable copy**, and then they are derived from
/// the executable's own directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    /// The base directory of a **portable** copy — `None` for an installed
    /// program.
    ///
    /// It is a field and not a question asked of the environment because the
    /// **runtime** directory is derived from it: the IPC socket and the
    /// single-instance lock belong to the machine, and a portable copy must not
    /// write into it — nor collide with an installed program that happens to be
    /// running at the same time. A field keeps that answer with the paths it
    /// belongs to, and a test can build a portable copy's paths and ask.
    pub portable_base: Option<PathBuf>,
}

impl Paths {
    /// `<home>/.ssh/config`, through `emuterra_sshconf::home_dir`.
    ///
    /// **Not** `std::env::var("HOME")`: `HOME` does not exist on Windows. The two
    /// places in this repository that read it were both defects found —
    /// `examples/ssh.rs`'s `known_aliases` and `Session::spawn_local`'s `/bin/sh`.
    ///
    /// It is a **method** rather than a field because `resolve()` builds the three
    /// `dirs` directories eagerly and this one is a different shape (a file inside
    /// the *user's* home, not inside the application's config directory).
    ///
    /// **`EMUTERRA_SSH_CONFIG` wins** when it is set and not empty. The test guard
    /// `no_real_hosts.rs`, the gallery and test runs set it to keep a run
    /// away from the person's real `~/.ssh/config` — and until this line the
    /// **program** never read it: only the guard did, so an `emt hosts` run
    /// under the variable still read the real file. One rule here covers both
    /// binaries; `--ssh-config` still wins over it.
    pub fn ssh_config_file(&self) -> PathBuf {
        if let Some(path) = std::env::var_os("EMUTERRA_SSH_CONFIG").filter(|p| !p.is_empty()) {
            return PathBuf::from(path);
        }
        emuterra_sshconf::home_dir()
            .unwrap_or_default()
            .join(".ssh")
            .join("config")
    }

    /// The **absolute** fallback for one of the three directories, for the
    /// environments where the platform's known-folder API answers `None`.
    ///
    /// Home first (`dirs::home_dir` — `USERPROFILE` on Windows, `HOME`
    /// elsewhere), the temporary directory when even the home is unknown.
    /// **Never a relative path**: a relative answer is an answer about
    /// whatever directory the person happened to start the program from, and
    /// that is how a transfer journal naming a real host ended up inside a
    /// source tree. `crates/emuterra-cli/tests/doctor.rs` runs the real
    /// binary with the known-folder environment pointed at a sandbox and an
    /// empty working directory, and asserts the working directory stays
    /// empty.
    pub fn fallback_dir(parts: &[&str]) -> PathBuf {
        let base = dirs::home_dir().unwrap_or_else(std::env::temp_dir);
        parts
            .iter()
            .fold(base, |p, part| p.join(part))
            .join("emuterra")
    }

    /// The paths of an installed program, using `EMUTERRA_PROFILE_DIR` when
    /// set and otherwise the platform's own directories.
    ///
    /// The three come from `dirs`, so they follow each platform's convention
    /// rather than a hardcoded string. The override names the configuration
    /// directory; data and cache are subdirectories beside it.
    ///
    /// **The fallback is absolute, and it is never the working directory.**
    /// `dirs` answers through the platform API (`SHGetKnownFolderPath` on
    /// Windows), and that API answers `None` in real environments — measured
    /// on this Windows machine, under a harness that set `USERPROFILE`,
    /// `APPDATA` and `LOCALAPPDATA` to their own directories: every one of the
    /// three fell back, and the fallback the code carried then was the
    /// *relative* `.config/emuterra` — so the program wrote its settings, its
    /// vault and its transfer journal **into whatever directory the person
    /// happened to start it from**, and a journal naming a real host appeared
    /// as an untracked file inside a source tree. When `dirs` answers `None`
    /// the answer is now the platform-independent XDG names under the **home**
    /// directory (`dirs::home_dir`, which reads `USERPROFILE` on Windows and
    /// `HOME` elsewhere), and under the temporary directory when even the home
    /// is unknown — a machine with no home and no known folders is a
    /// container, and a container's temp is still a better answer than
    /// "wherever the shell was standing".
    pub fn installed() -> Paths {
        if let Some(profile) = std::env::var_os("EMUTERRA_PROFILE_DIR")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
        {
            return Paths {
                config: profile.clone(),
                data: profile.join("data"),
                cache: profile.join("cache"),
                portable_base: None,
            };
        }
        // The **config** directory, and — on Windows — the **data** directory
        // as well: `dirs`'s own Windows answer for both is the same known
        // folder (`FOLDERID_RoamingAppData`), so the shell is asked **once**.
        //
        // The call is not free: it is a system call into the shell, and it
        // costs about **two thirds of a millisecond** on this machine. The
        // program asks for its paths on every start — the catalogue's
        // overrides, the settings file, the crash reports — so a second call
        // for the same folder is a millisecond of the row `cli_show_warm`
        // measures.
        let config_home = dirs::config_dir();
        let config = config_home
            .as_ref()
            .map(|p| p.join("emuterra"))
            .unwrap_or_else(|| Self::fallback_dir(&[".config"]));
        #[cfg(windows)]
        let data = config_home
            .clone()
            .map(|p| p.join("emuterra"))
            .unwrap_or_else(|| Self::fallback_dir(&[".local", "share"]));
        #[cfg(not(windows))]
        let data = dirs::data_dir()
            .map(|p| p.join("emuterra"))
            .unwrap_or_else(|| Self::fallback_dir(&[".local", "share"]));
        let cache = dirs::cache_dir()
            .map(|p| p.join("emuterra"))
            .unwrap_or_else(|| Self::fallback_dir(&[".cache"]));
        Paths {
            config,
            data,
            cache,
            portable_base: None,
        }
    }

    /// The paths of a **portable** copy: every file under `base`.
    ///
    /// `base` is `<the executable's directory>/data`, and the three directories
    /// are its `config`, `data` and `cache` — the same three roles the installed
    /// program has, so **every** path the program builds from them (the settings
    /// file, the bookmarks, the vault, the layout, the journal, the logs, the
    /// syntax definitions) moves with them.
    pub fn portable(base: &Path) -> Paths {
        Paths {
            config: base.join("config"),
            data: base.join("data"),
            cache: base.join("cache"),
            portable_base: Some(base.to_path_buf()),
        }
    }

    /// The paths of the program whose executable is in `exe_dir`.
    ///
    /// **The one function that decides** between an installed program and a
    /// portable copy, and every other path comes from its answer — the CLI and
    /// the window cannot disagree about where a file goes, because there is
    /// only one place that answers.
    ///
    /// The rule is the **flag beside the executable**: `portable.flag` in
    /// `exe_dir` makes the program a portable copy, and nothing else does.
    pub fn select(exe_dir: &Path) -> Paths {
        match portable_base_in(exe_dir) {
            Some(base) => Paths::portable(&base),
            None => Paths::installed(),
        }
    }

    /// The paths of **this** program.
    ///
    /// A portable copy (a `portable.flag` beside the executable) keeps every
    /// file under `<the executable's directory>/data`; an installed program uses
    /// the platform's directories. The executable's own directory and **not**
    /// the working directory: a copy on a USB stick is started from wherever
    /// the person happens to be.
    pub fn resolve() -> Paths {
        match exe_dir() {
            Some(dir) => Paths::select(&dir),
            None => Paths::installed(),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.toml")
    }

    /// The user's own themes — `themes.toml`, beside `settings.toml` (format:
    /// [`crate::themes::write_themes_toml`]; read by
    /// [`crate::themes::refresh_user_themes`]).
    pub fn themes_file(&self) -> PathBuf {
        self.config.join("themes.toml")
    }

    /// The directory the **user's own** syntax definitions live in, **beside**
    /// `settings.toml`.
    ///
    /// ## Why "beside" and not somewhere else
    ///
    /// Because it is where a person looks. The definitions are `.msyn` files. A second
    /// directory somewhere under `~/.local/share` would be the right thing for a cache
    /// and the wrong thing for something a person edits.
    ///
    /// One `.msyn` file per definition, named after the slot it fills
    /// (`custom-3.msyn`).
    pub fn syntax_dir(&self) -> PathBuf {
        syntax_dir_beside(&self.settings_file())
    }

    /// The directory a person's **own** catalogues live in, **beside**
    /// `settings.toml`.
    ///
    /// One `.ftl` file per language, named after the language (`sr-Latn.ftl`).
    /// A file here **overrides** the built-in catalogue of the same name — it
    /// replaces the sentences it holds and leaves the rest alone — so a person
    /// can correct a translation without rebuilding the program.
    ///
    /// It is **beside** `settings.toml` for the reason the syntax directory is:
    /// it is where a person looks for the files of the program.
    pub fn i18n_dir(&self) -> PathBuf {
        self.config.join("i18n")
    }

    pub fn bookmarks_file(&self) -> PathBuf {
        self.config.join("bookmarks.toml")
    }

    /// The directory the **shell-integration scripts** are written into.
    ///
    /// **Beside `settings.toml`** — in the configuration directory, next to
    /// `bookmarks.toml` — and not under the data or the cache directory: a
    /// person who wants to see what the program put on their machine looks
    /// in the configuration directory, and the scripts are files a person
    /// may want to read.
    ///
    /// It is a **method** and not a free function because the answer is one
    /// path beside the others, and the settings file's own directory is
    /// where the file lives: `settings.toml` is in `self.config`.
    pub fn shell_integration_dir(&self) -> PathBuf {
        shell_integration_dir_beside(&self.settings_file())
    }

    /// The **session presets** — `presets.toml`, beside `bookmarks.toml`.
    ///
    /// ## Why a separate file and not a table in `bookmarks.toml`
    ///
    /// Because a preset **changes new bookmarks only**, and the separation is
    /// what makes that a property of the program: the two files are written by
    /// different code and there is no path from the presets to the bookmarks,
    /// so saving a preset *cannot* change a bookmark. The argument is in
    /// `crates/emuterra-session/src/presets.rs`.
    pub fn presets_file(&self) -> PathBuf {
        self.config.join("presets.toml")
    }

    /// The **ad-hoc tunnels** — `tunnels.toml`, beside `bookmarks.toml`.
    ///
    /// ## Why beside `bookmarks.toml`
    ///
    /// Because the two files hold the **same shape** — a
    /// [`crate::bookmarks::TunnelSpec`] — and a person who opens the
    /// configuration directory to find one of them finds the other beside it.
    /// It is **not** a table in `bookmarks.toml` because an ad-hoc tunnel has
    /// no bookmark: a forward the person wants *now* has no session of its own
    /// to hang from, and giving it a name in the sidebar would be a session
    /// that does not exist.
    ///
    /// The argument is in [`crate::tunnels_file`].
    pub fn tunnels_file(&self) -> PathBuf {
        self.config.join("tunnels.toml")
    }

    /// The **serial profiles** — `serial_profiles.toml`, beside
    /// `bookmarks.toml`.
    ///
    /// ## Why beside `bookmarks.toml`
    ///
    /// Because a serial device is a **session the person opens**, like a
    /// bookmark, and a person who opens the configuration directory to find
    /// their sessions finds the profiles beside them. It is **not** a table in
    /// `bookmarks.toml` because a serial device has no hostname, user, key or
    /// tunnels — it would be a bookmark with every bookmark field empty.
    ///
    /// The argument is in [`crate::serial_profiles`], and the file's name
    /// lives there as [`crate::serial_profiles::FILE_NAME`] — never a second
    /// literal here.
    pub fn serial_profiles_file(&self) -> PathBuf {
        self.config.join(crate::serial_profiles::FILE_NAME)
    }

    /// The directory the **macro files** live in — `macro.directory`, or
    /// `<config>/macros` when that setting is empty.
    ///
    /// ## Why the setting and not a fixed place
    ///
    /// A macro is a file **a person may want to keep elsewhere** — on another
    /// disk, in a directory a backup takes, in a directory a sync tool
    /// watches. `macro.directory` is that place, and an **empty** value means
    /// the default: `<config>/macros`, beside `bookmarks.toml` and
    /// `presets.toml`, which is where a person looks for the program's own
    /// files.
    ///
    /// It is a **method** and not a free function because the answer is one
    /// path beside the others, and the setting is read **here** so that the
    /// window and the command line cannot disagree about where a macro is.
    pub fn macros_dir(&self, settings: &Settings) -> PathBuf {
        let configured = settings.str_or_default("macro.directory");
        let configured = configured.trim();
        if configured.is_empty() {
            self.config.join(MACROS_DIR_NAME)
        } else {
            PathBuf::from(configured)
        }
    }

    pub fn vault_file(&self) -> PathBuf {
        self.config.join("vault.dat")
    }

    pub fn ai_file(&self) -> PathBuf {
        self.config.join("ai.toml")
    }

    /// The directory the **scrollback file** goes into.
    ///
    /// It is under the **data** directory and not under the cache: the file is
    /// the session's history and it is removed when the session closes, but a
    /// machine that was killed leaves it behind, and the next session cleans
    /// it up. The cache directory is the wrong place for a file whose whole
    /// purpose is to be there when the program starts again.
    pub fn scrollback_dir(&self) -> PathBuf {
        self.data.join("scrollback")
    }

    /// The **journal** of the transfers — `transfers.json`.
    ///
    /// `transfer.journal_path` names the file; an **empty** value means
    /// `<cache>/transfers.json`. The setting is read here and not in the
    /// transfer crate, because a path belongs to the crate that owns the paths
    /// — and because the default is the cache directory's, which this struct
    /// holds.
    ///
    /// The **cache** directory and not the data directory: the journal is a
    /// record of work in progress, not a setting, and a machine that was
    /// killed leaves it behind for the next start to read. The journal holds
    /// **no secret** (it names a host by its alias and its store key), and it
    /// is written with the owner's permission only.
    pub fn transfers_journal(&self, settings: &Settings) -> PathBuf {
        let configured = settings.str_or_default("transfer.journal_path");
        let configured = configured.trim();
        if configured.is_empty() {
            self.cache.join("transfers.json")
        } else {
            PathBuf::from(configured)
        }
    }

    /// The **layout file** — `layout.toml`.
    ///
    /// It is in the **data** directory and not in the configuration one: the
    /// layout is what the program wrote about itself, not a setting the person
    /// wrote. It holds **no secret** — where a pane came from and nothing else
    /// — but it says which hosts this machine connects to, so it is written
    /// `0600` like every other file this program writes.
    pub fn layout_file(&self) -> PathBuf {
        self.data.join("layout.toml")
    }

    /// The **window geometry file** — `window.toml`.
    ///
    /// It is in the **data** directory, beside the layout file and the SFTP
    /// state file and for the same reason: it is what the program wrote about
    /// itself — the window's size, its place and whether it was maximised — and
    /// not a setting the person wrote.
    ///
    /// It is a file of its own and **not** `layout.toml`: the layout holds the
    /// tabs and the panes, and the geometry is the **window's**, so a window
    /// that cannot save its place must not cost the person their tabs.
    pub fn window_geometry_file(&self) -> PathBuf {
        self.data.join("window.toml")
    }

    /// The **SFTP state file** — `sftp_state.toml`.
    ///
    /// It is in the **data** directory, beside the layout file and for the same
    /// reason: it is what the program wrote about itself — the folder the
    /// browser was last in, per alias, and the column widths of each pane —
    /// and not a setting the person wrote.
    ///
    /// It is a file of its own and **not** `bookmarks.toml`: a `cd` is not an
    /// edit of a bookmark, and a file written on every `cd` must not be the one
    /// the person's bookmarks live in.
    pub fn sftp_state_file(&self) -> PathBuf {
        self.data.join("sftp_state.toml")
    }

    /// The **sessions tree's state file** — `tree_state.toml`: the folders
    /// the person left closed. In the data directory for the reason the SFTP
    /// state file is: it is what the program wrote about itself.
    pub fn tree_state_file(&self) -> PathBuf {
        self.data.join("tree_state.toml")
    }

    /// The directory the **runtime** files live in.
    ///
    /// `$XDG_RUNTIME_DIR/emuterra` where there is one — the directory the
    /// XDG specification gives for files that belong to a running session and
    /// that nobody else may see — and the **cache** directory everywhere
    /// else. The fallback is not a preference: a machine without a runtime
    /// directory has nowhere better to put a socket, and the cache directory
    /// is already `0700` on the platforms that have one.
    ///
    /// A **portable copy** keeps the socket and the lock **beside itself**:
    /// the runtime directory belongs to the machine, and a copy on a stick must
    /// not write into it — and must not collide with an installed program that
    /// is running at the same time, which would refuse to start because the
    /// lock is taken.
    pub fn runtime_dir(&self) -> PathBuf {
        if let Some(base) = &self.portable_base {
            return base.join("runtime");
        }
        #[cfg(unix)]
        {
            if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
                if !runtime.is_empty() {
                    return PathBuf::from(runtime).join("emuterra");
                }
            }
        }
        self.cache.clone()
    }

    /// The **IPC socket** — where the window and the command line meet.
    ///
    /// `cli.ipc_path` names it when it is not empty — that is how the tests
    /// put it in a temporary directory, and how a person may put it wherever
    /// they like.
    ///
    /// On **Windows** the endpoint is a named pipe and not a file, so this
    /// path is not the endpoint there: the pipe's name is
    /// `\\.\pipe\emuterra-<SID>`, and a configured `cli.ipc_path` becomes the
    /// **suffix** of that name. The path is still what the setting says, and
    /// the transport (`emuterra-ipc`) is what turns it into a pipe.
    pub fn ipc_socket(&self, settings: &Settings) -> PathBuf {
        let configured = settings.str_or_default("cli.ipc_path");
        let configured = configured.trim();
        if configured.is_empty() {
            self.runtime_dir().join("emuterra.sock")
        } else {
            PathBuf::from(configured)
        }
    }

    /// The **single-instance lock**.
    ///
    /// It is in the **runtime** directory and not beside the socket: the
    /// socket may be moved by `cli.ipc_path`, and the lock is about *this
    /// program* and not about *that socket*. Two windows with two sockets
    /// are two programs, and each of them wants its own lock.
    ///
    /// This is the file the lock is taken **for**.
    pub fn instance_lock(&self) -> PathBuf {
        self.runtime_dir().join("emuterra")
    }

    /// The **lock file** of the single-instance lock — `emuterra.lock`.
    ///
    /// It is the target's name plus `.lock`: `emuterra-fsutil`'s rule, and
    /// the reason it is a function of the target and not a name written out
    /// twice.
    pub fn instance_lock_file(&self) -> PathBuf {
        FileLock::lock_path(&self.instance_lock())
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.config.join("logs")
    }

    /// The directory the **crash files** go into — `<data>/crashes`.
    ///
    /// The **data** directory and not the cache: a crash report is a record of
    /// something that happened, and the cache is the directory the program is
    /// allowed to empty. It is the program's own *state* directory, and the
    /// report's **name** carries the time of the crash, so the files sort by
    /// age on their own.
    ///
    /// The directory is **not** created here: a program that has never crashed
    /// has nothing to put in it, and a directory nobody writes into is a
    /// directory nobody has to look at.
    pub fn crashes_dir(&self) -> PathBuf {
        self.data.join("crashes")
    }

    /// The directory the **updater's** files go into — `<data>/updates`.
    ///
    /// The **data** directory and not the cache: the updater keeps the
    /// download it verified and the version the swap replaced, and the cache
    /// is the directory the program is allowed to empty — a cache that held
    /// the previous build would empty the rollback away.
    ///
    /// It is the program's own *state* directory, beside the crash files, and
    /// it is the root the updater's own crate is handed: the staging and the
    /// rollback take it as an argument and know nothing about where it is.
    pub fn updates_dir(&self) -> PathBuf {
        self.data.join("updates")
    }

    /// The **record of the last update check** — `updates/update-check`.
    ///
    /// It is in the updater's own directory and not in `settings.toml` for the
    /// reason the window's place is in `window.toml`: the moment the program
    /// last asked is what the **program did**, and not a setting the person
    /// wrote. It is a file of its own and not a key of the staging's `meta`
    /// record, because the staging's record is about a version that waits to be
    /// installed and this one is about a request that already happened — a swap
    /// that clears the first must not forget the second.
    ///
    /// The scheduled check reads it on the **start** and writes it on every
    /// check it makes, successful or not: a failed check is still a check that
    /// was made, and a program that asked again after one would be a program
    /// that retried on every frame.
    pub fn update_check_file(&self) -> PathBuf {
        self.updates_dir().join("update-check")
    }

    /// The **audit log** of the AI — `ai-audit.jsonl`.
    ///
    /// `ai.audit_path` names the file; an **empty** value means
    /// `<config>/logs/ai-audit.jsonl`. The setting is read here and not in
    /// the AI crate, because a path belongs to the crate that owns the paths
    /// — and because the default is the log directory's, which this struct
    /// holds.
    ///
    /// The **log directory** and not the data one: the audit is a record of
    /// what happened while the program ran, it is written `0600` and it is
    /// append-only, so it is a file of the person — and it sits beside the
    /// other logs of the program.
    pub fn ai_audit_file(&self, settings: &Settings) -> PathBuf {
        let configured = settings.str_or_default("ai.audit_path");
        let configured = configured.trim();
        if configured.is_empty() {
            self.logs_dir().join("ai-audit.jsonl")
        } else {
            PathBuf::from(configured)
        }
    }

    /// The **host-key audit log** — `host-key-audit.jsonl`.
    ///
    /// The record of every changed host key the program accepted **without
    /// asking** (`ssh.host_key_changed = "accept-and-log"`). It sits beside the
    /// AI's audit in the **log directory**: both are records of what the
    /// program did while it ran, both are append-only and both are written
    /// `0600`.
    pub fn host_key_audit_file(&self) -> PathBuf {
        self.logs_dir().join("host-key-audit.jsonl")
    }

    /// The **log file** — `emuterra.log`.
    ///
    /// It sits in the **log directory** beside the two audit logs: all three
    /// are records of what the program did while it ran, and all three are
    /// files of the person.
    ///
    /// There is **no setting** for the path: `log.file` is a **yes or no**
    /// ("whether the log is written to a file"), so the place is the
    /// program's own and not the person's choice. The rotated files beside it
    /// are `emuterra.log.1`, `emuterra.log.2` and so on — as many as
    /// `log.max_files` says.
    pub fn log_file(&self) -> PathBuf {
        self.logs_dir().join("emuterra.log")
    }
}

impl Settings {
    /// `emuterra.log` beside the settings, **appended** to rather than truncated: the
    /// sampler writes one line a minute and a second run that truncated the file would
    /// destroy the measurement the first run was taken for. `emuterra.log.1` is the
    /// previous one, which the CLI's own rotation already accounts for.
    ///
    /// A **`Result`, not a silent `Option`**.
    pub fn rss_log(&self) -> std::io::Result<std::fs::File> {
        let dir = Paths::resolve().logs_dir();
        std::fs::create_dir_all(&dir)?;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("emuterra.log"))
    }
}
