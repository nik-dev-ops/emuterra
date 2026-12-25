use super::*;
use crate::drop_upload::{DropPlan, DropRegion};

/// What a **pane** can do with a drop, in the mode the person chose.
///
/// The two facts the rules need about a pane, read once and handed to the
/// pure functions: `drop_upload` stays free of the pane types.
pub(crate) struct PaneFacts {
    /// The directory the program reported (`OSC 7`).
    pub cwd: Option<String>,
    /// The quoting of the program whose input line a terminal drop writes
    /// into — already the answer to "is this a remote pane", because the
    /// quoting is chosen from it.
    pub quoting: crate::drop_upload::Quoting,
}

impl TerminalApp {
    // ── The drop of a file on the window ──
    //
    // Where the drop **lands** decides what it **means**:
    //
    // * on the **terminal** — the dropped paths are written into the shell's input
    //   line, each quoted for the shell that will read it, with **no Enter**;
    // * on the **Files page's remote pane** or the **SFTP sidebar** — the file is
    //   uploaded into the folder under the pointer;
    // * on the Files page's **local** pane — ignored with a sentence;
    // * Anywhere else, or with no position at all.
    //
    // `terminal.drop_action = upload` puts the old rule back on the terminal arm
    // alone: an upload to the `OSC 7` directory, and no byte to the shell.

    /// A file was **dropped on the window** and the drop is **this file alone**
    /// — the door a caller uses when it has no drag to report and no position.
    ///
    /// The window itself uses [`TerminalApp::on_drag_dropped`], which flushes
    /// the whole set of one drag at once.
    pub fn on_dropped_file(&mut self, path: std::path::PathBuf) {
        self.on_dropped_file_at(path, DropRegion::Other);
    }

    /// A file of a drag that the window **watched** entered and left: the drop
    /// of the whole set, routed by where the pointer is.
    pub fn on_drag_dropped(&mut self, path: std::path::PathBuf, region: DropRegion) {
        let Some(paths) = self.drag_files.drop(path) else {
            // The second and third `DroppedFile` of the same drag: winit sends
            // one per file, and the set was already carried out on the first.
            return;
        };
        self.apply_drag(&paths, region);
        // The drag is over: its label goes with it.
        self.drag_files.set_preview(None);
    }

    /// The door a `HoveredFile` comes through: one more file of the set the
    /// drag is carrying.
    pub fn drag_hover(&mut self, path: std::path::PathBuf) {
        self.drag_files.hover(path);
    }

    /// The door a `HoveredFileCancelled` comes through: the drag left, and
    /// nothing is coming.
    pub fn drag_cancelled(&mut self) {
        self.drag_files.cancel();
        // The drag is gone: the anchor it left behind would draw a label
        // beside a pointer that is no longer over the window.
        self.drop_anchor = None;
    }

    /// The **preview** under the pointer, read from the platform.
    ///
    /// `winit` sends no `CursorMoved` during an OLE drag, so the pointer's
    /// place is read from the operating system — the same answer the release
    /// reads. `true` when the preview **changed**, so the window asks for a
    /// frame only when there is something new to draw.
    pub fn refresh_drop_preview(&mut self) -> bool {
        let point = self.live_drop_point();
        self.refresh_drop_preview_at(point)
    }

    /// The **live** pointer position, in the window's logical client
    /// coordinates — the answer the platform gives **right now**.
    ///
    /// `winit` sends no `CursorMoved` during an OLE drag, so the window's
    /// remembered `self.cursor` is the place the pointer was **before** the
    /// drag began. The operating system is asked instead, and the answer is
    /// the one the frame's own hit map is written in.
    pub fn live_drop_point(&self) -> Option<(f32, f32)> {
        crate::drop_point::drop_point(self.window.as_ref().map(|w| w.window()), self.cursor)
    }

    /// The preview for **one known** client point — the seam the region, the
    /// plan and the **anchor** all read.
    ///
    /// ## Why the point is one value and not three
    ///
    /// The region under the pointer, the plan the preview names and the
    /// place the label is **drawn** must be one answer: a label that says
    /// "upload into *folder X*" while it is drawn beside a pointer that is
    /// over *folder Y* is a label nobody can act on. The **anchor** — the
    /// point the label is drawn at — is kept here as well, so the drawing
    /// follows the pointer even when the pointer has left the window
    /// (`CursorLeft` clears `self.cursor`).
    ///
    /// `true` when something **changed**: the preview's text, or the place
    /// the label is drawn at. A label that moved and a label that changed
    /// are two reasons for a frame.
    pub fn refresh_drop_preview_at(&mut self, point: Option<(f32, f32)>) -> bool {
        let region = point.map_or(DropRegion::Other, |at| self.drop_region_at(at));
        let preview = self.drop_preview(region);
        let moved = point != self.drop_anchor;
        let changed = self.drag_files.preview() != preview.as_ref() || moved;
        self.drop_anchor = point;
        self.drag_files.set_preview(preview);
        changed
    }

    /// Where the drop preview's label is **drawn** — the live pointer
    /// position the last refresh read.
    ///
    /// `None` when no drag is over the window, or when the platform could
    /// not say where the pointer is.
    pub fn drop_preview_anchor(&self) -> Option<(f32, f32)> {
        self.drop_anchor
    }

    /// The preview's **label**, as the chrome's floating panel.
    ///
    /// The plate is drawn beside the pointer — the label is where the pointer
    /// is, because the pointer is what the person is about to release the drag
    /// over. `None` when no drag is over the window.
    pub(crate) fn drop_preview_tooltip(&self) -> Option<crate::chrome::Tooltip> {
        let preview = self.drag_files.preview()?;
        // The **anchor**, not the remembered cursor: during an OLE drag the
        // remembered cursor is the place the pointer was before the drag
        // began, and `CursorLeft` clears it altogether.
        let at = self.drop_anchor?;
        Some(crate::chrome::Tooltip {
            text: preview.text.clone(),
            at,
            anchor: None,
        })
    }

    /// The preview's own tick: while a drag is over the window, the pointer's
    /// place is read from the platform.
    ///
    /// `winit` sends no `CursorMoved` during an OLE drag, so the label would
    /// otherwise name the place the pointer was **before** the drag began.
    pub(crate) fn tick_drop_preview(&mut self) -> bool {
        if self.drag_files.hovered().is_empty() {
            return false;
        }
        self.refresh_drop_preview()
    }

    /// The drop of **one** path at a named region — the door the model tests
    /// use, and what [`TerminalApp::on_dropped_file`] is a call of.
    pub fn on_dropped_file_at(&mut self, path: std::path::PathBuf, region: DropRegion) {
        self.apply_drag(&[path], region);
    }

    /// The rules of the whole drag, and the plans that come out of them.
    ///
    /// The plans are read through **one** function — [`Self::drag_plans`] —
    /// and the **preview** the pointer shows is derived from the very same
    /// plans. A preview that said one thing and an action that did another
    /// would be worse than no preview at all.
    fn apply_drag(&mut self, paths: &[std::path::PathBuf], region: DropRegion) {
        if paths.is_empty() {
            return;
        }
        let plans = self.drag_plans(paths, region);
        self.apply_drop_plans(plans);
    }

    /// The **plan** of a whole drag, for the region the pointer is over.
    ///
    /// The same function reads the rules for the **release** and for the
    /// **preview**, so the two can never disagree: the folder under the
    /// pointer, the pane's own folder, the quoting of the shell and the
    /// refusal of a local pane are all decided here, once.
    pub fn drag_plans(&self, paths: &[std::path::PathBuf], region: DropRegion) -> Vec<DropPlan> {
        match region {
            DropRegion::Terminal if self.drop_writes_paths() => {
                let facts = self.terminal_facts();
                match crate::drop_upload::paths_for_input(paths, facts.quoting) {
                    Some(text) => vec![DropPlan::WritePaths {
                        text,
                        count: paths.len(),
                    }],
                    // A name with a control character in it is not inlined:
                    // nothing is sent, and the strip says why.
                    None => vec![DropPlan::Refused {
                        reason: tr!("drop.control-name"),
                    }],
                }
            }
            // The Files page's own remote side: the folder **under the
            // pointer**, which is the row when the row is a folder.
            DropRegion::FilesRemote(index) => {
                let directory = self.files_folder_under(index);
                if directory.is_empty() {
                    return vec![DropPlan::Ignored {
                        reason: tr!("drop.no-remote"),
                    }];
                }
                self.upload_plans(paths, &directory)
            }
            DropRegion::SftpSidebar(index) => {
                let Some(directory) = self.sftp_folder_under(index) else {
                    return vec![DropPlan::Ignored {
                        reason: tr!("drop.no-remote"),
                    }];
                };
                self.upload_plans(paths, &directory)
            }
            DropRegion::FilesLocal => vec![DropPlan::Ignored {
                reason: tr!("drop.local-pane"),
            }],
            _ => paths.iter().map(|path| self.drop_plan(path)).collect(),
        }
    }

    /// The **preview** of the drag that is under the pointer.
    ///
    /// The sentence and the destination row come from **the plan the release
    /// carries out** — the plans of [`Self::drag_plans`] — so the label and
    /// the action are one answer and not two.
    ///
    /// `None` when no drag is over the window, or when the drag carries
    /// nothing: there is nothing to preview, and a preview of nothing would
    /// be a label nobody can act on.
    pub fn drop_preview(&self, region: DropRegion) -> Option<crate::drop_upload::DropPreview> {
        let paths = self.drag_files.hovered();
        if paths.is_empty() {
            return None;
        }
        let plans = self.drag_plans(paths, region);
        let mut preview = crate::drop_upload::preview_of(&plans, self.drop_alias().as_deref())?;
        // The **row** the drop would land in: the folder row under the
        // pointer, and only when that row really is a folder — a file row is
        // not a destination.
        preview.row = self.preview_row(region);
        preview.region = region;
        Some(preview)
    }

    /// The **destination row** of a drop on a remote list.
    fn preview_row(&self, region: DropRegion) -> Option<usize> {
        match region {
            DropRegion::FilesRemote(Some(index)) => {
                let row = self.files.as_ref()?.remote.rows().get(index)?;
                row.entry.kind.is_dir().then_some(index)
            }
            DropRegion::SftpSidebar(Some(index)) => {
                let pane = self.sftp.as_ref()?;
                let rows = pane.rows(crate::sftp_pane::SFTP_VIEW_ROWS);
                let row = rows.get(index)?;
                row.kind.is_dir().then_some(index)
            }
            _ => None,
        }
    }

    /// The **name** of the host a drop would go to, when the window knows it.
    ///
    /// The browser's own alias first — the pane names the session it belongs
    /// to — and the active pane's title after it, for a drop on a terminal in
    /// `upload` mode.
    fn drop_alias(&self) -> Option<String> {
        if let Some(alias) = self.sftp.as_ref().and_then(|pane| pane.alias()) {
            let alias = alias.trim();
            if !alias.is_empty() {
                return Some(alias.to_string());
            }
        }
        let pane = self.active_pane()?;
        if !pane.session.is_remote() {
            return None;
        }
        let title = pane.tab.title.trim();
        (!title.is_empty()).then(|| title.to_string())
    }

    /// The plans of a **whole drag**, carried out as one request.
    ///
    /// One drag is one ask: the files that share a folder they already have go
    /// to the engine as **one** plan, and the files that share a folder the pane
    /// has not named share **one** question. The window used to run each file's
    /// plan on its own, and because there is one `drop_prompt` slot and one
    /// panel, the second file's question replaced the first's — a person who
    /// dropped two files was asked about one of them and the other was gone with
    /// no word that it had been forgotten.
    pub(crate) fn apply_drop_plans(&mut self, plans: Vec<crate::drop_upload::DropPlan>) {
        use crate::drop_upload::DropPlan;
        let mut uploads = Vec::new();
        let mut questions = Vec::new();
        let mut sentence = None;
        for plan in plans {
            match plan {
                DropPlan::Upload {
                    local,
                    remote,
                    name,
                    is_folder,
                } => uploads.push(crate::drop_upload::Upload {
                    local,
                    remote,
                    name,
                    is_folder,
                }),
                DropPlan::AskForFolder {
                    local,
                    name,
                    is_folder,
                } => questions.push(crate::drop_upload::FolderQuestion {
                    local,
                    name,
                    is_folder,
                }),
                // An ignored or refused file says why in the strip, and a path
                // write is the pane's own — neither waits for the other files of
                // the drag.
                DropPlan::Ignored { reason } | DropPlan::Refused { reason } => {
                    sentence = Some(reason)
                }
                plan => self.apply_drop_plan(plan),
            }
        }
        if let Some(reason) = sentence {
            // The **details** keep the refusal and the host it would have
            // gone to: a refused drop is a transfer that
            // could not start, and the reason has to be readable after the
            // strip has moved on.
            let subject = self.drop_alias();
            self.say_failure(crate::status_details::StatusEvent::new(
                crate::status_details::StatusEventKind::Transfer,
                subject,
                reason,
            ));
        }
        if !uploads.is_empty() {
            self.start_drop_uploads(uploads);
        }
        // The question comes **last**: it takes the keyboard, and the strip's
        // sentence is then the one about the folder the person is being asked for.
        if !questions.is_empty() {
            self.open_drop_prompt(questions);
        }
    }

    /// The region of the window a **client point** names.
    ///
    /// The frame's **own** hit map answers "what is at this pixel" — the same
    /// map the painter drew from, so a drop cannot land on a region the person
    /// was not pointing at. Where the map names no target of its own, the
    /// Files page's two **bands** still say which pane the point is in.
    pub fn drop_region_at(&self, at: (f32, f32)) -> DropRegion {
        use crate::chrome::Hit;
        use crate::transfer_queue::PaneSide;
        match self.hit_at(at.0, at.1) {
            Hit::Terminal => DropRegion::Terminal,
            Hit::FilesRow(PaneSide::Remote, index) => DropRegion::FilesRemote(Some(index)),
            Hit::FilesRow(PaneSide::Local, _) => DropRegion::FilesLocal,
            Hit::FilesPath(PaneSide::Remote) => DropRegion::FilesRemote(None),
            Hit::FilesPath(PaneSide::Local) => DropRegion::FilesLocal,
            Hit::SftpRow(index) => DropRegion::SftpSidebar(Some(index)),
            Hit::SftpPath | Hit::SftpEmpty => DropRegion::SftpSidebar(None),
            Hit::Nothing => match self.files_pane_at(at) {
                // The page's two **bands** still say which pane an empty space
                // belongs to, and a drop on the remote pane's empty space is a
                // drop into the folder the pane is in.
                Some(PaneSide::Remote) => DropRegion::FilesRemote(None),
                Some(PaneSide::Local) => DropRegion::FilesLocal,
                None => DropRegion::Other,
            },
            _ => DropRegion::Other,
        }
    }

    /// The upload plans of a set of files into one directory.
    ///
    /// The plans are **made**, not carried out: the release and the preview
    /// read the same plans, and neither of them moves a byte.
    fn upload_plans(&self, paths: &[std::path::PathBuf], directory: &str) -> Vec<DropPlan> {
        let mut plans = Vec::with_capacity(paths.len());
        for path in paths {
            let what = match std::fs::metadata(path) {
                Ok(metadata) if metadata.is_dir() => crate::drop_upload::Dropped::Folder,
                Ok(_) => crate::drop_upload::Dropped::File,
                Err(_) => crate::drop_upload::Dropped::Missing,
            };
            // The pane is the **server's** own by construction here: a drop on
            // a remote pane is an upload, and `plan_drop` still sanitises the
            // name and checks the directory.
            plans.push(crate::drop_upload::plan_drop(
                true,
                Some(directory),
                path,
                what,
            ));
        }
        // One drag, one plan: the whole set goes to the engine together, so no
        // file of it can be left behind.
        plans
    }

    /// Whether a terminal drop **writes the path** rather than uploading it.
    fn drop_writes_paths(&self) -> bool {
        self.settings
            .get("terminal.drop_action")
            .and_then(|value| value.as_str())
            != Some("upload")
    }

    /// The facts of the **active pane** a terminal drop is planned with.
    ///
    /// `pub(crate)` because the **folder question** asks it too: the panel
    /// offers the same directory the rules would have used, and a second
    /// answer to "where is this pane" is two answers to one question.
    pub(crate) fn terminal_facts(&self) -> PaneFacts {
        let Some(pane) = self.active_pane() else {
            return PaneFacts {
                cwd: None,
                quoting: crate::drop_upload::Quoting::default_for_platform(),
            };
        };
        let remote = pane.session.is_remote();
        let cwd = pane
            .session
            .terminal()
            .cwd()
            .filter(|cwd| !remote || self.is_own_cwd(cwd))
            .map(|cwd| cwd.path.clone());
        // A **local** pane is quoted for the program the pane is actually
        // running, so a `pwsh` inside a `cmd` start is quoted for `pwsh`.
        let program = pane
            .session
            .foreground_command_line()
            .and_then(|line| line.first().map(std::ffi::OsString::from));
        PaneFacts {
            cwd,
            quoting: crate::drop_upload::Quoting::for_pane(remote, program.as_deref()),
        }
    }

    /// The folder a drop on the **Files page's remote pane** means: the row
    /// when the row is a folder, and the pane's current folder otherwise.
    fn files_folder_under(&self, index: Option<usize>) -> String {
        let Some(tab) = self.files.as_ref() else {
            return String::new();
        };
        let row = index.and_then(|index| tab.remote.rows().get(index));
        let entry = row.map(|row| (row.entry.name.as_str(), row.entry.kind.is_dir()));
        crate::drop_upload::folder_under(&tab.remote_path, entry)
    }

    /// The folder a drop on the **SFTP sidebar** means.
    fn sftp_folder_under(&self, index: Option<usize>) -> Option<String> {
        let pane = self.sftp.as_ref()?;
        // The sidebar's **drawn** rows, in the order the painter names them:
        // the hit map's index is an index into the rows it draws, and a
        // folder row that was found by a different order would put the file
        // in another directory than the one under the pointer.
        let rows = pane.rows(crate::sftp_pane::SFTP_VIEW_ROWS);
        let entry = index
            .and_then(|index| rows.get(index))
            .map(|row| (row.name.clone(), row.kind.is_dir()));
        Some(crate::drop_upload::folder_under(
            pane.path(),
            entry.as_ref().map(|(name, dir)| (name.as_str(), *dir)),
        ))
    }

    /// The **plan** of a drop on the active pane — the rules, without the
    /// side effect.
    ///
    /// The door the rules are read through, so that a test may ask what a
    /// drop **means** without a server and without a network.
    pub fn drop_plan(&self, path: &std::path::Path) -> crate::drop_upload::DropPlan {
        let Some(pane) = self.active_pane() else {
            return crate::drop_upload::DropPlan::Ignored {
                reason: tr!("drop.no-pane"),
            };
        };
        let remote = pane.session.is_remote();
        let cwd = pane
            .session
            .terminal()
            .cwd()
            .filter(|cwd| !remote || self.is_own_cwd(cwd))
            .map(|cwd| cwd.path.clone());
        let what = match std::fs::metadata(path) {
            Ok(metadata) if metadata.is_dir() => crate::drop_upload::Dropped::Folder,
            Ok(_) => crate::drop_upload::Dropped::File,
            Err(_) => crate::drop_upload::Dropped::Missing,
        };
        crate::drop_upload::plan_drop(remote, cwd.as_deref(), path, what)
    }

    /// The plan of a drop, and what the window does with it.
    pub(crate) fn apply_drop_plan(&mut self, plan: crate::drop_upload::DropPlan) {
        use crate::drop_upload::DropPlan;
        match plan {
            DropPlan::Ignored { reason } | DropPlan::Refused { reason } => {
                self.note = reason;
            }
            DropPlan::AskForFolder {
                local,
                name,
                is_folder,
            } => {
                self.open_drop_prompt(vec![crate::drop_upload::FolderQuestion {
                    local,
                    name,
                    is_folder,
                }]);
            }
            DropPlan::Upload {
                local,
                remote,
                name,
                is_folder,
            } => {
                self.start_drop_uploads(vec![crate::drop_upload::Upload {
                    local,
                    remote,
                    name,
                    is_folder,
                }]);
            } // The paths go to the pane's input line as **bytes**, on the one
            // path the window already has for bytes-to-a-shell — the paste's —
            // so the bracketed-paste rule, the recorder's door and the
            // broadcast are not written twice.
            DropPlan::WritePaths { text, count } => {
                // The paste's door, because it is the one door that already
                // decides the bracket, feeds the recorder and honours a
                // broadcast — but the sentence is the **drop's own**: the
                // person dropped files, they did not press *paste*.
                if self.active_pane().is_none() || self.grid_hidden_by_page() {
                    self.note = tr!("status.paste-no-session");
                    return;
                }
                self.send_paste(&text, false);
                self.note = tr!(
                    counted_key(DROP_PATHS_WRITTEN_KEYS, count),
                    "count" => &count.to_string()
                );
            }
        }
    }

    /// Starts the upload of the dropped files — as **one plan** on the window's
    /// one engine.
    ///
    /// The drop is the same queue the Files tab uses: its row is a projection
    /// of the engine's task, it can be paused and cancelled with the other
    /// transfers, and the journal carries it for `emt transfer ls`.
    pub(crate) fn start_drop_uploads(&mut self, uploads: Vec<crate::drop_upload::Upload>) {
        // The pane's session is asked **first**: a drop on a pane that has no
        // remote side gets the sentence and **no row**, because there is no
        // transfer the person asked for — the file was never given a server.
        if !self.start_queue_worker() {
            self.note = tr!("drop.no-remote");
            return;
        }
        let count = uploads.len();
        // The strip names the file the person dropped when there is one, and the
        // **number** when the drag carried a set: one sentence about one plan.
        if count == 1 {
            let name = uploads[0].name.clone();
            self.drop_name = Some(name.clone());
            self.note = tr!("drop.uploading", "name" => &name);
        } else {
            self.drop_name = None;
            self.note = tr!(
                counted_key(DROP_UPLOADING_SET_KEYS, count),
                "count" => &count.to_string()
            );
        }
        let plan: Vec<crate::transfer_queue::PlannedTransfer> = uploads
            .into_iter()
            .map(|upload| crate::transfer_queue::PlannedTransfer {
                source: upload.local.to_string_lossy().into_owned(),
                destination: upload.remote,
                is_folder: upload.is_folder,
                files: None,
            })
            .collect();
        if !self.enqueue_plan(plan, emuterra_core::transfer::Direction::Upload) {
            self.drop_name = None;
            self.note = tr!("drop.no-remote");
        }
    }
}
