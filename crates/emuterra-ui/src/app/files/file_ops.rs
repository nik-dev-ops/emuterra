use super::edit;
use super::*;

impl TerminalApp {
    // ── The file-operation panels ─────────────────────
    //
    // The **rename**, the **new folder**, the **delete**, the **properties**
    // and the **permission editor**.
    //
    // The rule that ties them together: every operation goes through the
    // **worker**, and the worker holds the **client** the command line's own
    // `emt sftp` operations use — one operation for both.

    /// Whether a **file-operation panel** is open.
    pub fn file_ops_is_open(&self) -> bool {
        self.file_ops.is_some()
    }

    /// The remote pane's **directory** — where a new folder is made and where
    /// a rename happens.
    pub(crate) fn files_remote_directory(&self) -> Option<String> {
        let tab = self.files.as_ref()?;
        let path = tab.remote_path.trim().to_string();
        if path.is_empty() {
            None
        } else {
            Some(path)
        }
    }

    /// The names that are in the remote pane's directory.
    pub(crate) fn files_remote_names(&self) -> Vec<String> {
        self.files
            .as_ref()
            .map(|tab| {
                tab.remote
                    .rows()
                    .iter()
                    .map(|row| row.entry.name.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The entry under the cursor of the remote pane — its name and whether
    /// it is a directory.
    pub(crate) fn files_remote_cursor(&self) -> Option<(String, bool)> {
        let tab = self.files.as_ref()?;
        let row = tab.remote.cursor()?;
        Some((
            row.entry.name.clone(),
            row.entry.kind == crate::file_pane::EntryKind::Directory,
        ))
    }

    /// The remote entries the delete is about: the **selection**, or the entry
    /// under the cursor when nothing is selected.
    pub(crate) fn files_remote_targets(&self) -> Vec<(String, bool)> {
        let Some(tab) = self.files.as_ref() else {
            return Vec::new();
        };
        let mut out: Vec<(String, bool)> = tab
            .remote
            .rows()
            .iter()
            .filter(|row| tab.remote.is_selected(row.id))
            .map(|row| {
                (
                    row.entry.name.clone(),
                    row.entry.kind == crate::file_pane::EntryKind::Directory,
                )
            })
            .collect();
        if out.is_empty() {
            if let Some(row) = tab.remote.cursor() {
                out.push((
                    row.entry.name.clone(),
                    row.entry.kind == crate::file_pane::EntryKind::Directory,
                ));
            }
        }
        out
    }

    /// `F2` — the entry under the cursor is **renamed**, in the pane the
    /// keyboard is in.
    ///
    /// The **local** pane renames with this machine's own `rename`; the
    /// **remote** pane renames over the SFTP connection. The name is checked
    /// by the **same** rules on both sides — the catalogue's sentences and not
    /// a second set of rules — so a name the remote pane refuses is a name the
    /// local pane refuses too.
    pub fn files_rename(&mut self) {
        let side = self.files_focus_side();
        let (local, directory, current, existing) =
            if side == crate::transfer_queue::PaneSide::Remote {
                let Some((current, _)) = self.files_remote_cursor() else {
                    self.note = tr!("file-ops.no-entry");
                    return;
                };
                let Some(directory) = self.files_remote_directory() else {
                    self.note = tr!("file-ops.no-remote");
                    return;
                };
                (false, directory, current, self.files_remote_names())
            } else {
                let Some((directory, current, existing)) = self.files_local_target() else {
                    self.note = tr!("file-ops.no-entry");
                    return;
                };
                (true, directory, current, existing)
            };
        self.file_ops_from_sftp = false;
        self.open_file_ops(crate::file_ops_dialog::FileOp::Rename {
            local,
            directory,
            current,
            existing,
        });
    }

    /// The **local** pane's folder, the entry under the cursor and the names
    /// that are in it — the three facts a **local** rename needs.
    pub(crate) fn files_local_target(&self) -> Option<(String, String, Vec<String>)> {
        let (directory, current, _, existing) = self.files_local_entry()?;
        Some((directory, current, existing))
    }

    /// The **local** pane's folder, the entry under the cursor, whether it is a
    /// directory and the names that are in it — the facts a **local** rename
    /// and a **local** delete need.
    pub(crate) fn files_local_entry(&self) -> Option<(String, String, bool, Vec<String>)> {
        let tab = self.files.as_ref()?;
        let row = tab.local.cursor()?;
        Some((
            tab.local_path.to_string_lossy().into_owned(),
            row.entry.name.clone(),
            row.entry.kind == crate::file_pane::EntryKind::Directory,
            tab.local
                .rows()
                .iter()
                .map(|row| row.entry.name.clone())
                .collect(),
        ))
    }

    /// `Ctrl+Shift+N` — a **new folder** is made in the remote pane's
    /// directory.
    pub fn files_new_folder(&mut self) {
        let local = self.files_focus_side() == crate::transfer_queue::PaneSide::Local;
        let directory = if local {
            self.files
                .as_ref()
                .map(|tab| tab.local_path.to_string_lossy().into_owned())
        } else {
            self.files_remote_directory()
        };
        let Some(directory) = directory else {
            self.note = tr!("file-ops.no-remote");
            return;
        };
        self.file_ops_from_sftp = false;
        self.open_file_ops(crate::file_ops_dialog::FileOp::NewFolder { local, directory });
    }

    /// `Delete` — the entry under the cursor is **removed**, after the panel
    /// asked.
    ///
    /// The **local** pane removes with this machine's own `remove`; the
    /// **remote** pane removes over the SFTP connection — the same split the
    /// **rename** has, because a rename that only worked on one side left
    /// the other side's files unrenameable.
    pub fn files_delete(&mut self) {
        let side = self.files_focus_side();
        let (local, directory, targets) = if side == crate::transfer_queue::PaneSide::Remote {
            let Some(directory) = self.files_remote_directory() else {
                self.note = tr!("file-ops.no-remote");
                return;
            };
            let targets: Vec<crate::file_ops_dialog::DeleteTarget> = self
                .files_remote_targets()
                .into_iter()
                .map(
                    |(name, is_directory)| crate::file_ops_dialog::DeleteTarget {
                        path: crate::file_ops_dialog::join_remote(&directory, &name),
                        directory: is_directory,
                    },
                )
                .collect();
            (false, directory, targets)
        } else {
            let Some((directory, current, is_directory, _)) = self.files_local_entry() else {
                self.note = tr!("file-ops.no-entry");
                return;
            };
            let path = crate::file_ops_dialog::join_local(&directory, &current);
            (
                true,
                directory,
                vec![crate::file_ops_dialog::DeleteTarget {
                    path,
                    directory: is_directory,
                }],
            )
        };
        if targets.is_empty() {
            self.note = tr!("file-ops.no-entry");
            return;
        }
        self.file_ops_from_sftp = false;
        self.open_file_ops(crate::file_ops_dialog::FileOp::Delete {
            local,
            directory,
            targets,
        });
    }

    /// The **properties** of the entry under the cursor.
    ///
    /// The attributes are **asked for** — the pane's model has no field for
    /// a mode — and the panel opens when the answer arrives.
    pub fn files_properties(&mut self) {
        if self.files_focus_side() == crate::transfer_queue::PaneSide::Local {
            self.files_local_properties();
            return;
        }
        self.files_stat_request(crate::file_ops_dialog::StatPurpose::Properties);
    }

    /// The properties of the entry under the cursor of the local pane.
    fn files_local_properties(&mut self) {
        let Some((directory, name, _, _)) = self.files_local_entry() else {
            self.note = tr!("file-ops.no-entry");
            return;
        };
        let path = std::path::Path::new(&directory).join(&name);
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) => {
                let properties = crate::file_ops_dialog::Properties::local(name, &metadata);
                self.open_file_ops(crate::file_ops_dialog::FileOp::Properties { properties });
            }
            Err(why) => {
                self.note = tr!(
                    "file-ops.refused",
                    "operation" => tr!("file-ops.operation.stat").as_str(),
                    "path" => path.to_string_lossy().as_ref(),
                    "reason" => why.to_string().as_str()
                );
            }
        }
    }

    /// The **permissions** of the entry under the cursor.
    pub fn files_permissions(&mut self) {
        self.files_stat_request(crate::file_ops_dialog::StatPurpose::Permissions);
    }

    // ── The edit of a remote file ─────────────────────
    //
    // The **Edit** row and the **double click** of the Files tab's remote
    // pane. Both go through the **edit worker**: the fetch, the editor and
    // every save happen on its own thread, and the frame never waits for the
    // network.

    /// The path on the server of the entry in the **row** — the row that was
    /// activated, and not the one under the cursor.
    pub(crate) fn files_remote_path_at(&self, index: usize) -> Option<String> {
        let tab = self.files.as_ref()?;
        let row = tab.remote.rows().get(index)?;
        let directory = self.files_remote_directory()?;
        Some(crate::file_ops_dialog::join_remote(
            &directory,
            &row.entry.name,
        ))
    }

    /// The path on the server of the entry **under the cursor**.
    pub(crate) fn files_remote_cursor_path(&self) -> Option<String> {
        let (name, _) = self.files_remote_cursor()?;
        let directory = self.files_remote_directory()?;
        Some(crate::file_ops_dialog::join_remote(&directory, &name))
    }
}
impl TerminalApp {
    /// Puts a **file-operation panel** up.
    pub(crate) fn open_file_ops(&mut self, op: crate::file_ops_dialog::FileOp) {
        let Some(mut panel) = self.file_ops_panel(&op) else {
            return;
        };
        // The dialog is about the folder on screen **now**: it keeps that
        // host, and names it, however the window changes before the answer.
        let owner = if op.is_remote() {
            self.browser_connection()
        } else {
            None
        };
        if let Some(host) = owner
            .as_ref()
            .and_then(|owner| self.connection_index(owner))
            .and_then(|index| self.panes.get(index))
            .filter(|pane| pane.session.is_remote())
            .map(|pane| pane.tab.title.clone())
        {
            panel.rows.insert(
                0,
                crate::modal::ModalRow::Text(tr!("file-ops.on-host", "host" => host.as_str())),
            );
        }
        self.file_ops_owner = owner;
        self.file_ops = Some(op);
        self.open_modal(panel, crate::icons::dialog_icon("dialog.file-ops"));
    }

    /// The panel of an operation — the drawing of the question.
    pub(crate) fn file_ops_panel(
        &self,
        op: &crate::file_ops_dialog::FileOp,
    ) -> Option<crate::modal::Modal> {
        Some(match op {
            crate::file_ops_dialog::FileOp::Rename { current, .. } => {
                crate::file_ops_dialog::rename_panel(current)
            }
            crate::file_ops_dialog::FileOp::Move {
                local,
                directory,
                current,
            } => {
                let full = if *local {
                    std::path::Path::new(directory)
                        .join(current)
                        .to_string_lossy()
                        .into_owned()
                } else {
                    crate::file_ops_dialog::join_remote(directory, current)
                };
                crate::file_ops_dialog::move_panel(&full)
            }
            crate::file_ops_dialog::FileOp::Duplicate {
                current, existing, ..
            } => crate::file_ops_dialog::duplicate_panel(&crate::file_ops_dialog::duplicate_name(
                current, existing,
            )),
            crate::file_ops_dialog::FileOp::NewFolder { .. } => {
                crate::file_ops_dialog::new_folder_panel()
            }
            crate::file_ops_dialog::FileOp::NewFile { .. } => {
                crate::file_ops_dialog::new_file_panel()
            }
            crate::file_ops_dialog::FileOp::Delete { targets, .. } => {
                let names: Vec<String> = targets.iter().map(|target| target.path.clone()).collect();
                crate::file_ops_dialog::delete_panel(&names)
            }
            crate::file_ops_dialog::FileOp::Properties { properties } => {
                crate::file_ops_dialog::properties_panel(properties)
            }
            crate::file_ops_dialog::FileOp::Chmod { path, state } => {
                crate::file_ops_dialog::chmod_panel(path, state)
            }
            crate::file_ops_dialog::FileOp::Filter { current, .. } => {
                crate::file_ops_dialog::filter_panel(current)
            }
        })
    }

    /// A **file-operation panel**'s button was pressed.
    ///
    /// The **key** is the promise and the label is the drawing, and a panel
    /// that **refuses** stays open — the person is told why and may fix it.
    pub fn file_ops_button(&mut self, button: &str, values: &[(String, String)]) -> bool {
        let Some(op) = self.file_ops.clone() else {
            return false;
        };
        let owner = self.file_ops_owner.clone();
        match button {
            crate::file_ops_dialog::CANCEL => {
                self.close_file_ops();
                true
            }
            crate::file_ops_dialog::RENAME => {
                let crate::file_ops_dialog::FileOp::Rename {
                    local,
                    directory,
                    current,
                    existing,
                } = op
                else {
                    return false;
                };
                let name = value_of(values, crate::file_ops_dialog::NAME).to_string();
                match crate::file_ops_dialog::rename_target(&directory, &current, &name, &existing)
                {
                    Ok(new_path) => {
                        if local {
                            self.files_do_rename(&directory, &current, &name);
                        } else {
                            let old_path =
                                crate::file_ops_dialog::join_remote(&directory, &current);
                            self.close_file_ops();
                            self.ask_worker(owner.as_ref(), |worker| {
                                worker.rename(&old_path, &new_path)
                            });
                        }
                    }
                    Err(reason) => {
                        self.note = reason.to_string();
                    }
                }
                true
            }
            crate::file_ops_dialog::MOVE => {
                let crate::file_ops_dialog::FileOp::Move {
                    local,
                    directory,
                    current,
                } = op
                else {
                    return false;
                };
                let answer = value_of(values, crate::file_ops_dialog::MOVE_PATH).to_string();
                self.files_do_move(local, &directory, &current, &answer);
                true
            }
            crate::file_ops_dialog::DUPLICATE => {
                let crate::file_ops_dialog::FileOp::Duplicate {
                    directory,
                    current,
                    existing,
                } = op
                else {
                    return false;
                };
                let name = value_of(values, crate::file_ops_dialog::NAME).to_string();
                match crate::file_ops_dialog::rename_target(&directory, &current, &name, &existing)
                {
                    Ok(new_path) => {
                        let old_path = crate::file_ops_dialog::join_remote(&directory, &current);
                        self.close_file_ops();
                        self.ask_worker(owner.as_ref(), |worker| worker.copy(&old_path, &new_path));
                    }
                    Err(reason) => {
                        self.note = reason.to_string();
                    }
                }
                true
            }
            crate::file_ops_dialog::CREATE => {
                let (local, directory, file) = match op {
                    crate::file_ops_dialog::FileOp::NewFolder { local, directory } => {
                        (local, directory, false)
                    }
                    crate::file_ops_dialog::FileOp::NewFile { directory } => {
                        (false, directory, true)
                    }
                    _ => return false,
                };
                let name = value_of(values, crate::file_ops_dialog::NAME).to_string();
                let existing = if local {
                    self.files_local_entry()
                        .map(|(_, _, _, names)| names)
                        .unwrap_or_default()
                } else if self.file_ops_from_sftp {
                    owner
                        .as_ref()
                        .and_then(|owner| self.sftp_stash.get(&owner.pane))
                        .or(self.sftp.as_ref())
                        .map(crate::sftp_pane::SftpPane::names)
                        .unwrap_or_default()
                } else {
                    self.files_remote_names()
                };
                match crate::file_ops_dialog::new_folder_target(&directory, &name, &existing) {
                    Ok(path) => {
                        self.close_file_ops();
                        if local {
                            if let Err(why) = std::fs::create_dir(&path) {
                                self.note =
                                    tr!("file-ops.local-mkdir-failed", "why" => &why.to_string());
                            }
                            if let Some(path) =
                                self.files.as_ref().map(|tab| tab.local_path.clone())
                            {
                                self.files_read_local(path);
                            }
                        } else if file {
                            self.ask_worker(owner.as_ref(), |worker| worker.create_file(&path));
                        } else {
                            self.ask_worker(owner.as_ref(), |worker| worker.mkdir(&path));
                        }
                    }
                    Err(reason) => {
                        self.note = reason.to_string();
                    }
                }
                true
            }
            crate::file_ops_dialog::DELETE => {
                let crate::file_ops_dialog::FileOp::Delete { local, targets, .. } = op else {
                    return false;
                };
                self.close_file_ops();
                if local {
                    // This machine's removal runs on the local files worker: a
                    // large folder or a network share takes long.
                    let paths = targets
                        .iter()
                        .map(|target| std::path::PathBuf::from(&target.path))
                        .collect();
                    if !self.local_files.remove(paths) {
                        self.note = tr!("status.local-files-gone");
                    }
                } else {
                    for target in targets {
                        self.ask_worker(owner.as_ref(), |worker| {
                            worker.remove(&target.path, target.directory)
                        });
                    }
                }
                true
            }
            crate::file_ops_dialog::APPLY => {
                let crate::file_ops_dialog::FileOp::Chmod { path, mut state } = op else {
                    return false;
                };
                // The panel's rows are folded **again**: the octal field may
                // hold a text that is not a mode, and the panel must not
                // write a mode nobody asked for.
                let folded = match self.modal.as_mut() {
                    Some(panel) => crate::file_ops_dialog::fold(&mut state, panel),
                    None => Ok(()),
                };
                if let Err(reason) = folded {
                    self.note = reason.to_string();
                    return true;
                }
                self.close_file_ops();
                self.ask_worker(owner.as_ref(), |worker| {
                    worker.set_permissions(&path, state.mode())
                });
                true
            }
            crate::file_ops_dialog::FILTER => {
                let crate::file_ops_dialog::FileOp::Filter { local, .. } = op else {
                    return false;
                };
                let needle = value_of(values, crate::file_ops_dialog::NEEDLE)
                    .trim()
                    .to_string();
                self.close_file_ops();
                let side = if local {
                    crate::transfer_queue::PaneSide::Local
                } else {
                    crate::transfer_queue::PaneSide::Remote
                };
                if let Some(tab) = self.files.as_mut() {
                    tab.pane_mut(side).set_filter(&needle);
                }
                self.request_redraw();
                true
            }
            _ => false,
        }
    }

    /// Closes a **file-operation panel** and puts the Files tab's panel back.
    ///
    /// The file-operation panel was **in** the Files tab, and the tab's own
    /// panel — with its queue — is where the person goes back to.
    pub(crate) fn close_file_ops(&mut self) {
        self.file_ops = None;
        self.file_ops_owner = None;
        self.file_ops_stat = None;
        let from_sftp = std::mem::take(&mut self.file_ops_from_sftp);
        self.close_modal();
        // The panel was **in** the Files tab, or over the SFTP side tab: only
        // the first has a tab panel to return to. A browser operation that
        // reopened the Files tab would move the person to a different view.
        if !from_sftp && self.files.is_some() {
            self.show_files_page();
        }
    }

    /// Folds the **permission editor**'s rows back into its one value.
    ///
    /// The boxes and the octal field are one value, and the panel is told
    /// which of the two the person touched.
    pub(crate) fn refresh_file_ops(&mut self) {
        let Some(crate::file_ops_dialog::FileOp::Chmod { path, mut state }) = self.file_ops.clone()
        else {
            return;
        };
        let Some(panel) = self.modal.as_mut() else {
            return;
        };
        if let Err(reason) = crate::file_ops_dialog::fold(&mut state, panel) {
            self.note = reason.to_string();
            return;
        }
        self.file_ops = Some(crate::file_ops_dialog::FileOp::Chmod { path, state });
    }

    /// Asks the worker of the browser that belongs to `owner` to do
    /// something, and says whether it accepted. A session that is gone is
    /// said, and nothing is done; no other host's browser takes its place.
    pub(crate) fn ask_worker(
        &mut self,
        owner: Option<&edit::Connection>,
        ask: impl FnOnce(&mut crate::sftp_worker::SftpWorker) -> bool,
    ) -> bool {
        let pane = match owner {
            // No session at all: the browser a caller gave the window.
            None => self.sftp.as_mut(),
            Some(owner) => {
                if self.connection_index(owner).is_none() {
                    self.note = tr!("file-ops.session-gone");
                    return false;
                }
                if self.sftp_owner == Some(owner.pane) {
                    self.sftp.as_mut()
                } else {
                    self.sftp_stash.get_mut(&owner.pane)
                }
            }
        };
        let Some(worker) = pane.and_then(|pane| pane.worker_mut()) else {
            self.note = tr!("file-ops.no-remote");
            return false;
        };
        ask(worker)
    }

    /// The **answer** of a file operation.
    ///
    /// The worker's answer is the **named** fault and not a sentence, and the
    /// window turns it into the one sentence the person reads.
    pub fn file_ops_event(&mut self, event: crate::sftp_worker::SftpEvent) {
        use crate::sftp_worker::SftpEvent;
        match event {
            SftpEvent::Done { operation, path } => {
                self.note = tr!(
                    "file-ops.done",
                    "operation" => operation.name().as_str(),
                    "path" => path.as_str()
                );
                self.after_file_operation();
                // A new empty file is offered for editing at once: the
                // editor is the one the double click uses, and a name an
                // editor cannot sensibly open is only created.
                if operation == crate::sftp_worker::SftpOperation::CreateFile {
                    let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                    if crate::sftp_pane::is_editable(&name) {
                        self.files_edit_start(path);
                    }
                }
            }
            SftpEvent::Copied { path, way } => {
                let key = match way {
                    emuterra_core::sftp::CopyWay::OnServer => "file-ops.duplicate.on-server",
                    emuterra_core::sftp::CopyWay::ThroughClient => {
                        "file-ops.duplicate.through-client"
                    }
                };
                self.note = tr!(key, "path" => path.as_str());
                self.after_file_operation();
            }
            SftpEvent::Refused {
                operation,
                path,
                fault,
            } => {
                self.note = tr!(
                    "file-ops.refused",
                    "operation" => operation.name().as_str(),
                    "path" => path.as_str(),
                    "reason" => crate::sftp_pane::operation_fault_sentence(&fault).as_str()
                );
                // The strip is one line: the whole sentence is kept for the
                // Details panel and its Copy.
                self.remember_failure(crate::status_details::StatusEvent::new(
                    crate::status_details::StatusEventKind::FileOperation,
                    None,
                    self.note.clone(),
                ));
            }
            SftpEvent::RemoveIncomplete {
                path,
                removed,
                failures,
            } => {
                self.remove_incomplete(&path, removed, &failures);
                self.after_file_operation();
            }
            SftpEvent::Stat { path, entry } => {
                let Some(purpose) = self.file_ops_stat.take() else {
                    return;
                };
                match purpose {
                    crate::file_ops_dialog::StatPurpose::Properties => {
                        let properties = crate::file_ops_dialog::Properties::of(&entry);
                        self.open_file_ops(crate::file_ops_dialog::FileOp::Properties {
                            properties,
                        });
                    }
                    crate::file_ops_dialog::StatPurpose::Permissions => {
                        let state = crate::file_ops_dialog::ChmodState::from_whole_mode(
                            entry.permissions.unwrap_or(0),
                        );
                        self.open_file_ops(crate::file_ops_dialog::FileOp::Chmod { path, state });
                    }
                }
            }
            SftpEvent::StatFailed { path, fault } => {
                self.file_ops_stat = None;
                self.note = tr!(
                    "file-ops.refused",
                    "operation" => tr!("file-ops.operation.stat").as_str(),
                    "path" => path.as_str(),
                    "reason" => crate::sftp_pane::operation_fault_sentence(&fault).as_str()
                );
            }
            SftpEvent::Listing { .. } | SftpEvent::Failed { .. } | SftpEvent::Completed { .. } => {}
        }
    }

    /// A delete that removed part of a folder: the strip says the counts, and
    /// the Details keep **one line per entry** that stayed, with its path, the
    /// step that failed and the server's reason (never truncated).
    fn remove_incomplete(
        &mut self,
        path: &str,
        removed: usize,
        failures: &[emuterra_core::sftp::RemoveFailure],
    ) {
        use crate::status_details::{StatusEvent, StatusEventKind};
        use emuterra_core::sftp::RemoveStep;
        /// How many failures the Details list one by one.
        const LISTED: usize = 15;
        // The newest note is read first, so the lines go in **backwards**:
        // the summary last, the first failure right under it.
        if failures.len() > LISTED {
            let more = (failures.len() - LISTED).to_string();
            self.remember_failure(StatusEvent::new(
                StatusEventKind::FileOperation,
                None,
                tr!("file-ops.remove-more", "count" => more.as_str()),
            ));
        }
        for failure in failures.iter().take(LISTED).rev() {
            let reason = crate::sftp_pane::operation_fault_sentence(&failure.fault);
            let key = match failure.step {
                RemoveStep::List => "file-ops.remove-failed-list",
                RemoveStep::Remove => "file-ops.remove-failed-remove",
            };
            self.remember_failure(StatusEvent::new(
                StatusEventKind::FileOperation,
                None,
                tr!(key, "path" => failure.path.as_str(), "reason" => reason.as_str()),
            ));
        }
        let (removed, failed) = (removed.to_string(), failures.len().to_string());
        let summary = tr!(
            "file-ops.remove-incomplete",
            "path" => path,
            "removed" => removed.as_str(),
            "failed" => failed.as_str()
        );
        self.say_failure(StatusEvent::new(
            StatusEventKind::FileOperation,
            None,
            summary,
        ));
    }

    /// The listing is asked for again — the operation changed it.
    pub(crate) fn after_file_operation(&mut self) {
        self.sftp_refresh();
        self.files_fill_remote();
        self.refresh_files_panel();
    }
}
