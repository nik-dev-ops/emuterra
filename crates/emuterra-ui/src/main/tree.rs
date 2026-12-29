use super::*;

/// Print the layout file and exit.
///
/// The file is read through the window's **own** reader, so the print and the
/// file are one thing: a file of another schema is refused with its number
/// rather than guessed at, and a file that does not parse is **set aside** —
/// the bytes are still there, under a new name, and the reason is on stderr.
pub(super) fn dump_layout(paths: &emuterra_session::paths::Paths) -> ExitCode {
    let path = paths.layout_file();
    match emuterra_session::layout::load(&path) {
        // No file: there is no layout, and that is not a fault.
        Ok(None) => ExitCode::SUCCESS,
        Ok(Some(file)) => match emuterra_session::layout::to_toml(&file) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("the layout file cannot be printed: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// The **first-frame marker** — the rollback the updater is waiting for, if
/// there is one.
///
/// ## What it is
///
/// The updater's staging swapped a new build into place **before** this
/// process started and kept the one it replaced in `previous/`, and the
/// rollback is armed: the new build has to prove itself within this start. The
/// **marker** is the file that says it did.
///
/// ## Why the window writes it and not the updater
///
/// Because the case the rollback exists for is a build that **never comes up**
/// — and a process that never comes up cannot write a file that says "I am
/// fine". The marker is therefore written by the **window**, and the thing
/// that reads it is somebody outside the program: the launcher, which starts
/// the program and outlives it.
///
/// ## Why it is `None` when nothing is waiting
///
/// A program that was never swapped into place has nothing to prove, and a
/// marker nobody asked for is a file nobody has to look at. The **setting**
/// `update.keep_previous` is read here and handed to the updater's own crate,
/// which knows nothing about `settings.toml`.
pub(super) fn first_frame_marker(
    paths: &emuterra_session::paths::Paths,
    settings: &emuterra_session::Settings,
) -> Option<emuterra_update::rollback::Rollback> {
    let program = std::env::current_exe().ok()?;
    let staging = emuterra_update::stage::Staging::new(paths.updates_dir(), program);
    let rollback = emuterra_update::rollback::Rollback::new(
        staging,
        settings.bool_or_default("update.keep_previous"),
    );
    rollback.pending()?;
    Some(rollback)
}

/// The **runner** of a parallel run, built when the first task asks for it.
///
/// ## Why it is lazy
///
/// The core crate's runner owns **one** tokio runtime, and a runtime's
/// workers are **threads of this process**: a window that built one at
/// start-up would carry them for the whole session, for a feature that most
/// windows never use. So the runtime is built on the **first task** — on the
/// worker thread, where a few milliseconds of start-up cost nobody waits for.
///
/// ## Why it is here and not in the window
///
/// The window owns no credential store and opens no socket of its own, so the
/// **provider** — the store, the session cache and **nobody** — is built by
/// the caller and handed over. This type is the **adapter** between that
/// provider and the window's own seam
/// ([`emuterra_ui::parallel_dialog::HostRunner`]), and it is the same adapter
/// the command line's runner is behind: the core crate's `SshRunner` and
/// nothing else.
pub(super) struct LazySshRunner {
    /// The ssh config the runner resolves its hosts in.
    pub(super) config: std::path::PathBuf,
    /// The bookmarks file: a saved host is dialled at its own address.
    pub(super) bookmarks: std::path::PathBuf,
    /// The provider of the run — the store, the session cache and nobody.
    pub(super) provider: std::sync::Arc<dyn emuterra_core::parallel::RunProvider>,
    /// Which hosts are offered the **weak (legacy) algorithms**.
    pub(super) legacy: emuterra_core::connect::LegacyRule,
    /// The runner itself, once it is built — and the fault, once it is not.
    ///
    /// The **adapter** is the window's own (`SshHostRunner`), so the window's
    /// seam has **one** adapter over the core crate's runner and not two.
    pub(super) runner: std::sync::OnceLock<
        Result<emuterra_ui::parallel_dialog::SshHostRunner, emuterra_core::parallel::RunnerError>,
    >,
}

impl emuterra_ui::parallel_dialog::HostRunner for LazySshRunner {
    // Runs the task on a host through a lazily created SSH connection.
    fn run(
        &self,
        request: emuterra_parallel::TaskRequest,
        sink: &mut dyn emuterra_parallel::OutputSink,
        cancel: &dyn emuterra_parallel::CancelSignal,
    ) -> Result<u32, emuterra_parallel::RunError> {
        let runner = match self.runner.get_or_init(|| {
            emuterra_core::parallel::SshRunner::over_hosts(
                &self.config,
                Some(self.bookmarks.clone()),
                self.provider.clone(),
            )
            .map(|runner| {
                emuterra_ui::parallel_dialog::SshHostRunner::new(
                    runner.with_legacy_rule(self.legacy.clone()),
                )
            })
        }) {
            Ok(runner) => runner,
            // The runtime could not be built: the **row** says so, and the
            // other rows keep running — a run that reached no host says
            // nothing about the hosts it did not reach.
            Err(error) => {
                return Err(emuterra_parallel::RunError::new(
                    emuterra_parallel::RunErrorKind::Other,
                    format!("the parallel runner could not be built: {error}"),
                ));
            }
        };
        runner.run(request, sink, cancel)
    }
}

/// The credential store's keys, listed **once** for the whole tree.
///
/// ## Why the **keyring** and not the vault
///
/// Because listing a **vault** means **asking** for its master password, and a
/// window that opens with a question nobody asked is a window that cannot be
/// opened in a hurry. So the vault's keys are unknown at start-up, and the
/// saved-password badge is absent while the vault is locked — the safe
/// direction, and the same answer the shell gives.
///
/// ## Why the store is the one the program already built
///
/// Because `secrets.backend` decides and the **one** function that knows about
/// both backends is `emuterra_core::password::selected_store` — a store that is
/// built in two places is two stores, and `crates/emuterra-cli/tests/password.rs`
/// says so in a test.
pub(super) fn store_keys(
    store: &std::sync::Arc<dyn emuterra_secrets::SecretStore>,
    backend: emuterra_secrets::backend::Backend,
) -> Vec<String> {
    if backend != emuterra_secrets::backend::Backend::Keyring {
        return Vec::new();
    }
    match store.list() {
        Ok(keys) => keys.into_iter().map(|k| k.user).collect(),
        Err(e) => {
            tracing::warn!("the credential store could not be listed: {e}");
            Vec::new()
        }
    }
}

/// The credential store, as the **badges** see it.
pub(super) struct Store {
    pub(super) keys: Vec<String>,
}

impl emuterra_session::hosts::StoreKeys for Store {
    fn keys(&self) -> Vec<String> {
        self.keys.clone()
    }

    fn password_key(&self, user: &str, host: &str, port: u16) -> String {
        // The format is the **store's**, so the store's own function builds
        // the key and this crate carries no second copy of it.
        emuterra_secrets::SecretKey::ssh(host, port, user).user
    }
}

/// The sidebar's rows, whatever the user should be told about them, and the
/// **bookmarks'** own syntax definitions.
///
/// The **source** is the third argument and not a setting read here, for the
/// same reason: the caller resolves the key and hands the value over.
pub(super) fn the_tree(
    ssh_config: &std::path::Path,
    bookmarks: &std::path::Path,
    source: emuterra_session::hosts::SidebarSource,
    store_keys: &[String],
    order: (emuterra_session::tree_order::TreeSort, bool),
) -> (
    Vec<emuterra_ui::chrome::TreeRow>,
    Vec<String>,
    std::collections::BTreeMap<String, String>,
    Vec<emuterra_session::filter::HostFacts>,
) {
    use emuterra_ui::chrome::{RowKind, TreeRow};

    let browser = emuterra_session::hosts::host_browser(ssh_config, bookmarks, source);

    let mut notes = Vec::new();
    for d in browser.diagnostics.iter().take(MAX_NOTES) {
        notes.push(emuterra_session::tr!("status.config-problem", "detail" => &d.to_string()));
    }
    if browser.diagnostics.len() > MAX_NOTES {
        let more = (browser.diagnostics.len() - MAX_NOTES).to_string();
        notes.push(emuterra_session::tr!("status.config-problem-more", "count" => &more));
    }

    let mut rows = Vec::new();
    let mut bookmark_syntax = std::collections::BTreeMap::new();
    // The **badges** of every host, with the credential store listed **once**
    // for the whole tree.
    let badges = emuterra_session::hosts::tree_badges(
        &browser,
        &Store {
            keys: store_keys.to_vec(),
        },
    );
    // The **facts** of every host, for the filter's field prefixes: `user:`,
    // `group:`, `port:` and `host:` are matched against the **resolved**
    // values — the ones `emt show` prints. They are built **here**, where
    // the hosts are read, and the window is handed them: a tree row says its
    // label and nothing else, and a window that copied the values into its
    // rows would carry a thousand copies of the same string.
    let mut host_facts = Vec::new();
    // The rows in the order the sidebar draws them: manual or sorted, and a
    // folder's sub-folders above its hosts (`ui.sidebar_sort`,
    // `ui.sidebar_folders_first`).
    for item in emuterra_session::tree_order::layout(&browser, order.0, order.1) {
        let g = &browser.groups[item.group];
        if let Some(hi) = item.host {
            let h = &g.hosts[hi];
            push_host(
                g,
                h,
                &badges,
                &mut notes,
                &mut bookmark_syntax,
                &mut host_facts,
                &mut rows,
            );
            continue;
        }
        rows.push(TreeRow {
            depth: g.depth,
            label: g.label.clone(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        });
    }
    if rows.is_empty() {
        // The empty sidebar says **what it is for** and **what fills it**. The
        // two sources say different things, because they are filled by different
        // actions: the config's hosts appear by themselves, the bookmarks do
        // not.
        //
        // The **sentence itself** is drawn by the sidebar, and it carries the
        // action that fills the panel — the import checklist. So the tree here
        // is **empty** rather than carrying a placeholder row: a row that says
        // "no bookmarks yet" and a sentence that says the same thing are two
        // answers to one question, and the sidebar draws the one that can be
        // pressed.
        let note = match source {
            emuterra_session::hosts::SidebarSource::Bookmarks => {
                emuterra_session::tr!("status.no-bookmarks-yet")
            }
            emuterra_session::hosts::SidebarSource::BookmarksAndConfig => {
                emuterra_session::tr!("status.no-hosts-yet", "path" => &ssh_config.display().to_string())
            }
        };
        notes.push(note);
    }
    (rows, notes, bookmark_syntax, host_facts)
}

/// One host row of the tree, with its syntax, icon, facts and badges.
#[allow(
    clippy::too_many_arguments,
    reason = "the five lists the tree's walk fills; a struct would only rename them"
)]
fn push_host(
    g: &emuterra_session::hosts::HostGroup,
    h: &emuterra_session::hosts::HostEntry,
    badges: &std::collections::BTreeMap<String, Vec<emuterra_session::hosts::Badge>>,
    notes: &mut Vec<String>,
    bookmark_syntax: &mut std::collections::BTreeMap<String, String>,
    host_facts: &mut Vec<emuterra_session::filter::HostFacts>,
    rows: &mut Vec<emuterra_ui::chrome::TreeRow>,
) {
    use emuterra_ui::chrome::{RowKind, TreeRow};
    // The bookmark's own `syntax`, if it has one. The **name** and not
    // a compiled definition: a window that compiled every bookmark's
    // word lists at start-up would pay for all of them to highlight the
    // one pane a person opened.
    if let Some(name) = &h.syntax {
        bookmark_syntax.insert(h.alias.clone(), name.clone());
    }
    // The bookmark's own **icon**, and the sentence for a name this build
    // has not. The fallback is the **default** icon and not a broken
    // picture: a bookmark a person edited by hand may name an icon a later
    // version brings, and a sidebar that drew nothing for it would look
    // broken rather than old.
    let icon = match h.icon.as_deref() {
        None => None,
        Some(name) => match emuterra_ui::icons::use_by_name(name) {
            Some(id) => Some(id),
            None => {
                notes.push(emuterra_session::tr!(
                    "status.unknown-icon",
                    "name" => name,
                    "alias" => &h.alias
                ));
                None
            }
        },
    };
    host_facts.push(emuterra_session::filter::HostFacts {
        alias: h.alias.clone(),
        user: h
            .layers
            .effective(emuterra_session::hosts::Attribute::User)
            .unwrap_or_default()
            .to_string(),
        group: g.path.clone(),
        port: h
            .layers
            .effective(emuterra_session::hosts::Attribute::Port)
            .unwrap_or_default()
            .to_string(),
        hostname: h
            .layers
            .effective(emuterra_session::hosts::Attribute::Hostname)
            .unwrap_or_default()
            .to_string(),
        tags: h.tags.clone(),
    });
    // The **names of the hosts** are given to the crash reporter: a crash
    // report is a file a person sends to somebody else, and the name of the
    // machine they were connecting to is not part of the crash.
    emuterra_core::crash::note_host(&h.alias);
    if let Some(hostname) = h
        .layers
        .effective(emuterra_session::hosts::Attribute::Hostname)
    {
        emuterra_core::crash::note_host(hostname);
    }
    rows.push(TreeRow {
        depth: g.depth + 1,
        label: h.alias.clone(),
        kind: RowKind::Session,
        // Nothing is connected at start-up, so this is false — and it is here rather
        // than omitted because the field is what a later tab model fills.
        connected: false,
        icon,
        badges: badges.get(&h.alias).cloned().unwrap_or_default(),
        tags: h.tags.clone(),
    });
}

/// How many diagnostics the window prints before it defers to the CLI.
pub(super) const MAX_NOTES: usize = 5;

/// Open `name` and return the opened channel.
///
/// ## The host-key policy is the product's, and it is not a parameter here
///
/// The sidebar's **Serial** section — the devices and the rows that open them.
///
/// The **profiles** (`serial_profiles.toml`) and the **enumeration** are read
/// here: the window owns no file and reads no device list of its own, and the
/// command line reads the same two in the same way.
///
/// Two things come back: the **rows** the tree shows and the **targets** the
/// window opens. They are one list — a row the window cannot open is a row
/// that lies — so they are built here, together.
///
/// The section is **empty** when the machine has no ports and no profiles:
/// an empty section is a section that says nothing, and the tree says
/// "no hosts" instead of naming a device that is not there.
pub(super) fn serial_section(
    settings: &emuterra_session::Settings,
    profiles_path: &std::path::Path,
) -> (
    Vec<emuterra_ui::chrome::TreeRow>,
    Vec<emuterra_ui::serial_transport::SerialTarget>,
) {
    let profiles =
        match emuterra_session::SerialProfileStore::new(profiles_path.to_path_buf()).profiles() {
            Ok(profiles) => profiles,
            Err(error) => {
                // A damaged preferences file must not take the **devices** away:
                // the enumeration is still the answer, and the fault is said.
                eprintln!("the serial profiles could not be read: {error}");
                Vec::new()
            }
        };
    let ports = emuterra_serial::list_ports(settings, &emuterra_serial::platform_listing());
    let devices: Vec<emuterra_session::hosts::SerialDevice> = ports
        .iter()
        .map(|port| emuterra_session::hosts::SerialDevice {
            name: port.name.clone(),
            path: port.path.clone(),
        })
        .collect();
    let rows = emuterra_session::hosts::serial_rows(&profiles, &devices);
    if rows.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let tree_rows = emuterra_ui::serial_transport::serial_tree_rows(&rows);
    let mut targets = Vec::with_capacity(rows.len());
    for row in rows {
        // The **line** is the profile's own where the row is a profile's, and
        // the settings' where it is a port's — the same rule the shell's
        // `emt serial open` follows, so a device opened in the window and
        // a device opened in the shell have the same line.
        let line = match profiles.iter().find(|profile| profile.name == row.label) {
            Some(profile) => {
                let effective = profile.effective(settings);
                emuterra_serial::LineSettings {
                    baud: effective.baud,
                    parity: emuterra_serial::Parity::from_word(&effective.parity),
                    data_bits: effective.data_bits,
                    stop_bits: effective.stop_bits,
                    flow: emuterra_serial::FlowControl::from_word(&effective.flow),
                }
            }
            None => emuterra_serial::LineSettings::from_settings(settings),
        };
        targets.push(emuterra_ui::serial_transport::SerialTarget {
            label: row.label.clone(),
            port: row.port.clone(),
            line,
        });
    }
    (tree_rows, targets)
}
