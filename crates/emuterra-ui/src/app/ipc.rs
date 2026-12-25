use super::*;

impl TerminalApp {
    /// Closes **tab** `index` and asks for the window to close if it was the last one.
    ///
    /// **One function, two callers.** The close cross and a **middle-button release**
    /// over the tab both go through it, and they are the same act: close this tab, and
    /// if nothing is left the window has no terminal to show. Two copies of those three
    /// lines is two places for "closing the last tab throws the window away" to be right
    /// in only one of.
    ///
    /// ## Why the index is translated here
    ///
    /// Both callers hand over a **tab** index — that is what the hit map produces — and
    /// the tab's own **panes** are what is closed. With the Home tab on, the two are
    /// different numbers, so the translation is this function's job and it is where the
    /// Home tab is refused: a middle click on Home closes nothing at all, rather than
    /// closing whatever session happened to be tab 0 before Home existed.
    ///
    /// ## A tab is closed **whole**
    ///
    /// Because a tab holds a **tree** of panes, and the cross on a tab entry means "this
    /// tab", not "this pane". The panes go one by one, and the tab goes with its last
    /// one.
    pub(super) fn close_tab(&mut self, tab: usize) {
        // A tab with a **live remote session** asks first, when the setting
        // says so — the same question and the same setting as the quit.
        if let Some(crate::tabs::TabKind::Session(session)) =
            crate::tabs::tab_at(self.home_tab(), self.tabs.len(), self.pages(), tab)
        {
            if self.tab_close_needs_confirm(session) {
                let id = self.tabs[session].id;
                self.ask_close_confirm(CloseScope::Tab(id));
                return;
            }
        }
        self.close_tab_now(tab);
    }
}

// ── The IPC commands ─────────────────────────────────────

/// The most matching lines `SearchOutput` answers.
///
/// A **bound and not a setting**: it is the size of one IPC frame's content
/// and of one model's context, and it is the window's own resource rule —
/// the same kind of number [`DEFAULT_WORKERS`](emuterra_ipc::DEFAULT_WORKERS)
/// is in the transport.
pub const SEARCH_OUTPUT_MAX_LINES: usize = 200;

/// The most **bytes** `SearchOutput` answers.
///
/// The **line** count alone does not bound the answer: one line of a log can be
/// a megabyte long. This is the same kind of bound as
/// [`SEARCH_OUTPUT_MAX_LINES`] — the window's own resource rule — and it is
/// checked **before** the JSON is built, so a frame that would not fit is never
/// written. `truncated` says that the bound was reached.
pub const SEARCH_OUTPUT_MAX_BYTES: usize = 64 * 1024;

/// The most lines the IPC search **examines**.
///
/// The bound on the **answer** is not a bound on the **work**: a query that
/// matches nothing walks the whole history, line by line, and the walk is the
/// window's frame time. The scan therefore stops after this many lines — and
/// `truncated` says that it did.
pub const SEARCH_OUTPUT_MAX_SCAN_LINES: usize = 20_000;

/// The most **bytes** the IPC search examines.
///
/// The same reasoning as [`SEARCH_OUTPUT_MAX_SCAN_LINES`]: a history of a few
/// very long lines is as much work as a history of many short ones.
pub const SEARCH_OUTPUT_MAX_SCAN_BYTES: usize = 4 * 1024 * 1024;

/// The most lines `ReadOutput` answers.
///
/// The number of lines a caller asks for is the caller's number, and a caller
/// that asks for a million lines must not make the window read a million
/// lines: the read is bounded, and `truncated` says that it was.
pub const READ_OUTPUT_MAX_LINES: usize = 10_000;

/// The most **bytes** `ReadOutput` answers.
///
/// The same reasoning as [`READ_OUTPUT_MAX_LINES`], and the bound is checked
/// **before** the JSON is built.
pub const READ_OUTPUT_MAX_BYTES: usize = 1024 * 1024;

/// The most entries `ListFiles` answers.
///
/// Same reasoning as [`SEARCH_OUTPUT_MAX_LINES`]: a directory with a million
/// names is not an answer, and the frame has a bound
/// (`cli.ipc_max_message_bytes`) that a listing must not be able to reach.
pub const LIST_FILES_MAX_ENTRIES: usize = 1000;

/// The most **bytes** one `ListFiles` answer's entry list may carry.
///
/// The **count** of the entries is not the size of the answer: a folder of a
/// thousand names that are each two hundred bytes is already two hundred
/// kilobytes, and a frame the peer will not take is worse than a cut answer —
/// it is a **refused** one. This is the same kind of bound as
/// [`SEARCH_OUTPUT_MAX_BYTES`], and it is applied **before** the JSON is handed
/// over, so the answer that goes out is one the socket will take. A folder of
/// ordinary names never reaches it: it is the long names that do.
pub const LIST_FILES_MAX_BYTES: usize = 64 * 1024;

/// The longest an MCP wait may wait (`ai.mcp.run_timeout_ms` maximum).
pub const MCP_WAIT_TIMEOUT_MAX_MS: u64 = 600_000;

/// The longest an MCP wait's quiet window may be (`ai.mcp.quiet_ms` maximum).
pub const MCP_QUIET_MAX_MS: u64 = 60_000;

/// What an MCP **pending wait** is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum WaitKind {
    /// `wait_output`: a literal, case-insensitive pattern (already lowercased).
    WaitOutput { pattern: Option<String> },
    /// `run_in_session`: completion is the next OSC 133 finish/prompt mark.
    RunInSession {
        /// How many finished commands the grid held before the command.
        base_finished: usize,
        /// The prompt lines the grid held before the command.
        base_prompts: Vec<u64>,
    },
}

/// One pane's output lines, row count and (for `RunInSession`) OSC 133 marks.
type PaneSnapshot = (Vec<String>, usize, Option<PaneMarks>);

/// What a pane's OSC 133 marks say at one tick.
#[derive(Debug, Default)]
struct PaneMarks {
    /// How many commands have an exit status.
    finished: usize,
    /// The prompt lines, by id.
    prompts: Vec<u64>,
    /// The newest finished command's exit status.
    newest_exit: Option<i32>,
}

/// Reads a pane's OSC 133 marks from the grid.
fn pane_marks_of(app: &TerminalApp, pane: usize) -> PaneMarks {
    let Some(pane) = app.panes.get(pane) else {
        return PaneMarks::default();
    };
    let grid = pane.session.terminal().grid();
    let commands = grid.commands();
    PaneMarks {
        finished: commands
            .iter()
            .filter(|command| command.exit.is_some())
            .count(),
        prompts: grid.prompt_lines().into_iter().map(|line| line.0).collect(),
        newest_exit: commands.iter().find_map(|command| command.exit),
    }
}

/// One **pending MCP wait** in the window.
///
/// The request's connection is held by the IPC thread; the window holds the
/// reply sender and answers it from its tick, so the frame loop never sleeps
/// for output.
#[derive(Debug)]
pub(crate) struct PendingMcpWait {
    /// The request id the answer carries.
    id: u64,
    /// Where the answer goes.
    reply: std::sync::mpsc::Sender<emuterra_ipc::Answer>,
    /// The pane whose output is read.
    pane: usize,
    /// What condition completes the wait.
    kind: WaitKind,
    /// When the wait started.
    started: std::time::Instant,
    /// The longest the wait may take.
    timeout: std::time::Duration,
    /// How long the output must stay quiet.
    quiet: std::time::Duration,
    /// The pane's output lines when the wait started.
    baseline: Vec<String>,
    /// How many rows the pane held when the wait started (history + screen).
    base_total: usize,
    /// The output lines at the last tick that changed.
    last_lines: Vec<String>,
    /// When the output last changed (or the wait started).
    last_change: std::time::Instant,
}

/// A pane's output lines, oldest first, bounded like `ReadOutput`.
fn pane_output_lines_of(app: &TerminalApp, pane: usize) -> Option<Vec<String>> {
    if pane >= app.panes.len() {
        return None;
    }
    let (text, _inspected, _truncated) = app.output_tail_of_pane(pane, READ_OUTPUT_MAX_LINES);
    if text.is_empty() {
        Some(Vec::new())
    } else {
        Some(text.split('\n').map(str::to_string).collect())
    }
}

/// The lines written since `baseline`: the lines matched against `current`
/// past the common prefix. A changed final baseline line is new output too
/// (the shell echoed the command on the prompt line).
fn new_output_lines(baseline: &[String], current: &[String]) -> Vec<String> {
    let common = baseline
        .iter()
        .zip(current.iter())
        .take_while(|(a, b)| a == b)
        .count();
    current[common.min(current.len())..].to_vec()
}

/// The output bounded by `READ_OUTPUT_MAX_LINES` and `READ_OUTPUT_MAX_BYTES`.
/// The pane's total row count (history + screen), for the line bound.
fn pane_total_rows(app: &TerminalApp, pane: usize) -> usize {
    app.panes.get(pane).map_or(0, |pane| {
        let grid = pane.session.terminal().grid();
        grid.scrollback_len() + grid.rows() as usize
    })
}

fn bounded_mcp_output(lines: &[String]) -> (String, bool) {
    let mut truncated = lines.len() > READ_OUTPUT_MAX_LINES;
    let start = lines.len().saturating_sub(READ_OUTPUT_MAX_LINES);
    let mut text = lines[start..].join("\n");
    if text.len() > READ_OUTPUT_MAX_BYTES {
        truncated = true;
        let mut cut = text.len() - READ_OUTPUT_MAX_BYTES;
        while cut < text.len() && !text.is_char_boundary(cut) {
            cut += 1;
        }
        text = text[cut..].to_string();
    }
    (text, truncated)
}

/// The listing's answer: the entries in **name order**, cut to the window's
/// two bounds, and the `truncated` flag that says whether what is here is the
/// **whole** folder.
///
/// ## Why the flag is the union of three things
///
/// A caller that is told a listing is whole concludes that a name it does not
/// see is **not there**. A listing is not whole in three ways, and all three
/// are one flag:
///
/// * the **server** cut it — the browser's own row limit
///   (`transfer.file_list_limit`), which is the caller's `upstream_cut`;
/// * the **entry bound** cut it — and the caller proves that by handing over
///   **one entry more** than the bound, the entry that says there was more;
/// * the **byte bound** cut it — long names reach [`LIST_FILES_MAX_BYTES`]
///   long before they reach a thousand entries.
///
/// ## The order is what makes a cut listing continuable
///
/// The names are sorted **before** the bounds are applied, so a cut answer is
/// the folder's first names in a fixed order and not a prefix of the server's
/// readdir order, which is a different thousand each time. A caller that needs
/// **every** name narrows the path and walks it a folder at a time: the listing
/// has no resume token, and `truncated` is what tells it that the folder did
/// not fit. The **local** half reads its names off the window's tick, so it
/// stops after the bound's worth of them — the same bounded-work rule the
/// search and the tail read answer to — and says so just the same.
pub fn listing_answer(
    session: &str,
    path: &str,
    mut entries: Vec<serde_json::Value>,
    upstream_cut: bool,
) -> serde_json::Value {
    entries.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or_default()
            .cmp(b["name"].as_str().unwrap_or_default())
    });
    let mut kept: Vec<serde_json::Value> = Vec::new();
    let mut bytes = 0usize;
    let mut cut = upstream_cut;
    let handed = entries.len();
    for entry in entries {
        if kept.len() == LIST_FILES_MAX_ENTRIES {
            cut = true;
            break;
        }
        // The entry's own size, measured the way the frame measures it.
        let size = serde_json::to_string(&entry)
            .map(|text| text.len())
            .unwrap_or_default();
        if !kept.is_empty() && bytes + size > LIST_FILES_MAX_BYTES {
            cut = true;
            break;
        }
        bytes += size;
        kept.push(entry);
    }
    if kept.len() < handed {
        cut = true;
    }
    serde_json::json!({
        "session": session,
        "path": path,
        "entries": kept,
        "truncated": cut,
    })
}
impl crate::ipc_server::WindowPort for TerminalApp {
    fn transfer(&mut self, op: &str, args: &[String]) -> Result<serde_json::Value, String> {
        match op {
            "ls" => Ok(self.ipc_transfer_rows()),
            "pause" | "resume" | "cancel" => {
                let Some(raw) = args.first() else {
                    return Err(tr!("status.transfer-needs-id", "op" => op));
                };
                let id: u64 = raw
                    .trim()
                    .parse()
                    .map_err(|_| tr!("status.no-transfer-with-id", "id" => raw))?;
                let selected = self
                    .files
                    .as_ref()
                    .and_then(|tab| tab.queue.rows().iter().position(|row| row.id == id));
                let Some(selected) = selected else {
                    return Err(tr!("status.no-transfer-with-id", "id" => &id.to_string()));
                };
                // The **same rules** the queue's buttons follow: a transition
                // the state machine forbids (resume of a cancelled row) is a
                // refusal, and the worker is not asked.
                let allowed = {
                    let tab = self.files.as_ref().expect("the row was found in the tab");
                    match op {
                        "pause" => tab.can_pause_chosen(Some(selected)),
                        "resume" => tab.can_resume_chosen(Some(selected)),
                        _ => true,
                    }
                };
                // The **same calls** the queue's buttons make.
                let note = {
                    let tab = self.files.as_mut().expect("the row was found in the tab");
                    match op {
                        "pause" => tab.pause_chosen(Some(selected)),
                        "resume" => tab.resume_chosen(Some(selected)),
                        _ => tab.cancel_chosen(Some(selected)),
                    }
                };
                self.note = note.clone();
                if !allowed {
                    return Err(note);
                }
                match op {
                    "pause" => {
                        self.queue_worker_ask(Some(id), crate::queue_worker::QueueRequest::Pause)
                    }
                    "resume" => {
                        self.queue_worker_ask(Some(id), crate::queue_worker::QueueRequest::Resume)
                    }
                    _ => self.queue_worker_ask(Some(id), crate::queue_worker::QueueRequest::Cancel),
                }
                self.refresh_files_panel();
                Ok(serde_json::json!({ "id": id, "op": op, "note": note }))
            }
            "put" | "get" => self.ipc_transfer_enqueue(op, args),
            other => Err(tr!("status.transfer-unknown-op", "op" => other)),
        }
    }

    fn tunnel(&mut self, op: &str, args: &[String]) -> Result<serde_json::Value, String> {
        match op {
            "ls" => Ok(self.ipc_tunnel_rows()),
            "start" | "stop" => {
                let Some(name) = args.first() else {
                    return Err(tr!("status.tunnel-needs-target", "op" => op));
                };
                let found = self
                    .tunnel_panel
                    .ordered()
                    .into_iter()
                    .find(|view| view.id.0.to_string() == *name || view.name == *name)
                    .map(|view| (view.id, view.bind.clone()));
                let Some((id, bind)) = found else {
                    return Err(tr!("status.no-tunnel-named", "name" => name));
                };
                let Some(worker) = &self.tunnels else {
                    return Err(tr!("tunnels.no-driver"));
                };
                if op == "start" {
                    // The **expose confirmation** is a person's: the IPC opens
                    // no page, so it refuses rather than asks.
                    if emuterra_tunnels::bind_ok(&bind, false).is_err() {
                        return Err(tr!("status.tunnel-expose-needs-person"));
                    }
                    worker.send(TunnelCommand::Start(id, false));
                } else {
                    worker.send(TunnelCommand::Stop(id));
                }
                Ok(serde_json::json!({ "id": id.0, "op": op }))
            }
            other => Err(tr!("status.tunnel-unknown-op", "op" => other)),
        }
    }

    fn new_window(&mut self) -> Result<serde_json::Value, String> {
        self.request_new_window();
        Ok(serde_json::json!({ "opening": "window" }))
    }

    /// The **work** of an `Exec`: one command on one host, off the window's
    /// tick.
    ///
    /// The path is the **parallel runner's own** — the same runner the
    /// "Run on many hosts…" dialog uses — so a command the assistant runs and
    /// a command the person runs are the same command, on the same rules and
    /// with the same trust decision (the runner's provider asks **nobody**:
    /// an unknown host key is refused, never accepted).
    ///
    /// `None` when the window has no runner (a window that was told nothing)
    /// or when the host is not one of the window's hosts — the answer is then
    /// a refusal with a sentence, and not a hang.
    fn exec_task(&mut self, host: &str, cmd: &str) -> Option<crate::ipc_server::ExecTask> {
        let runner = self.parallel_runner.clone()?;
        let facts = self
            .host_facts
            .iter()
            .find(|facts| facts.alias == host)
            .cloned()?;
        let options = self.parallel_setup.options;
        let command = cmd.to_string();
        Some(crate::ipc_server::ExecTask::new(move || {
            // The **tokens** of the parallel run are the product's own
            // (`%h`, `%u`, `%p`, `%n`, `%d`): a command that names one the
            // host does not have is refused, and not run with the token in
            // it.
            let (command, missing) = emuterra_parallel::substitute(&command, &facts);
            if !missing.is_empty() {
                let names: Vec<String> = missing.iter().map(|token| token.as_str()).collect();
                return Err(format!(
                    "the command names a token the host does not have: {}",
                    names.join(", ")
                ));
            }
            let request = emuterra_parallel::TaskRequest {
                target: emuterra_parallel::Target { facts },
                command,
                missing_tokens: Vec::new(),
            };
            let mut sink = ExecSink::new(options.output_limit_bytes);
            let cancel = Deadline::new(options.timeout);
            match runner.run(request, &mut sink, &cancel) {
                Ok(code) => Ok(serde_json::json!({
                    "stdout": sink.stdout(),
                    "stderr": sink.stderr(),
                    "code": code,
                })),
                Err(error) => Err(format!("{error}")),
            }
        }))
    }

    fn open_tab(
        &mut self,
        hosts: &[String],
        layout: Option<&str>,
        focus: bool,
        title: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        if hosts.is_empty() {
            return Err(tr!("status.no-host-named").to_string());
        }
        // The **layout is checked first**: a refusal that acts is a refusal
        // that is not one.
        if let Some(layout) = layout {
            self.check_ipc_layout(layout)?;
        }
        let mut opened = 0usize;
        for host in hosts {
            // **The quick-connect row's own path** — see
            // [`TerminalApp::open_host_by_name`].
            self.open_host_by_name(host)?;
            // The **layout** and the **title** of the tab this host will
            // open. The tab is not there yet (the connection is only
            // **started** here), so they wait for it — see
            // [`TerminalApp::pending_ipc_tabs`].
            self.pending_ipc_tabs.push(PendingTab {
                host: host.clone(),
                layout: layout.map(str::to_string),
                title: None,
                focus,
            });
            opened += 1;
        }
        // The **title** of the tab this host will open: like the layout, it
        // belongs to the **new** tab, and the new tab is not there yet.
        for host in hosts {
            if let Some(title) = title {
                if let Some(pending) = self
                    .pending_ipc_tabs
                    .iter_mut()
                    .find(|pending| pending.host == *host)
                {
                    pending.title = Some(title.to_string());
                }
            }
        }
        if focus {
            // The tab that was opened is the active one already — the window
            // shows what was just opened — so there is nothing to do here but
            // to draw it.
            self.request_redraw();
        }
        Ok(serde_json::json!({ "opened": opened }))
    }

    fn close_tab(&mut self, id: u64) -> Result<serde_json::Value, String> {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Err(tr!("status.no-tab-with-id", "id" => &id.to_string()));
        };
        // The panes of the tab, **highest index first**: closing a pane
        // renumbers the ones above it, and the indices were collected before
        // anything was closed.
        let mut panes: Vec<usize> = self.tabs[index]
            .tree
            .leaves()
            .into_iter()
            .filter_map(|pane| self.pane_index_of(pane))
            .collect();
        panes.sort_unstable();
        panes.reverse();
        for pane in panes {
            self.close_pane(pane);
        }
        Ok(serde_json::json!({ "closed": id }))
    }

    fn list_tabs(&mut self) -> serde_json::Value {
        let tabs: Vec<serde_json::Value> = self
            .tabs
            .iter()
            .map(|tab| {
                // The title is the **focused pane's** title: the tab shows the
                // pane the keyboard is in, and the strip draws the same one.
                let (title, host) = self
                    .pane_index_of(tab.focused)
                    .and_then(|index| self.panes.get(index))
                    .map(|pane| {
                        (
                            pane.tab.title.clone(),
                            // The **host** of the pane, from the pane's own
                            // origin: the confirmation panel has to name
                            // where the text would go, and the title may
                            // have been renamed by the person. A local pane
                            // has no host and says so with an empty string.
                            pane.origin.host_name().unwrap_or_default().to_string(),
                        )
                    })
                    .unwrap_or_default();
                serde_json::json!({
                    "id": tab.id,
                    "title": title,
                    "host": host,
                    "panes": tab.pane_count(),
                })
            })
            .collect();
        // The hosts an agent may open another session on without a question:
        // those of the panes whose connection is up **now**. A pane that ended
        // or is waiting to reconnect is not an open connection.
        let mut connected: Vec<&str> = self
            .panes
            .iter()
            .filter(|pane| pane.session.is_remote() && !pane.session.is_eof())
            .filter_map(|pane| pane.origin.host_name())
            .collect();
        connected.sort_unstable();
        connected.dedup();
        serde_json::json!({ "tabs": tabs, "connected_hosts": connected })
    }

    fn broadcast(&mut self, target: Option<&str>, text: &str) -> Result<serde_json::Value, String> {
        let bytes = text.as_bytes();
        let panes = match target {
            // **Every pane of the window**: the command says "every pane", and
            // the window's panes are the ones a person can see.
            None => (0..self.panes.len()).collect::<Vec<usize>>(),
            Some(name) => {
                let wanted: u64 = name
                    .trim()
                    .parse()
                    .map_err(|_| tr!("status.not-a-tab-or-pane", "name" => name))?;
                // A **tab** id names the tab's panes; a **pane** id names that
                // pane. The two are different numbers, and a client that named
                // one of them gets the panes it meant.
                let in_tab: Vec<usize> = self
                    .tabs
                    .iter()
                    .find(|tab| tab.id == wanted)
                    .map(|tab| {
                        tab.tree
                            .leaves()
                            .into_iter()
                            .filter_map(|pane| self.pane_index_of(pane))
                            .collect()
                    })
                    .unwrap_or_default();
                if !in_tab.is_empty() {
                    in_tab
                } else {
                    let Some(index) = self.panes.iter().position(|pane| pane.id.get() == wanted)
                    else {
                        return Err(
                            tr!("status.no-tab-or-pane-id", "wanted" => &wanted.to_string()),
                        );
                    };
                    vec![index]
                }
            }
        };
        // **The interrupt never reaches everybody**: `Ctrl+C` asks the
        // program in **one** pane to stop, and the same rule the keyboard
        // follows is the rule this command follows.
        let targets: Vec<usize> = if is_interrupt(bytes) {
            self.active_pane_index().into_iter().collect()
        } else {
            panes
        };
        for pane in &targets {
            self.remember_output_before_input(*pane);
            self.write_to_pane(*pane, bytes);
        }
        Ok(serde_json::json!({ "panes": targets.len() }))
    }

    /// The screen of a session **as it is now**: every row, the cursor and
    /// whether a full-screen program owns the screen.
    ///
    /// The rows are the grid's and not the view's: a person who scrolled back
    /// does not change what the program drew.
    fn read_screen(&mut self, session: &str) -> Result<serde_json::Value, String> {
        let pane = self.pane_index_for_session(session)?;
        let terminal = self.panes[pane].session.terminal();
        let grid = terminal.grid();
        let rows: Vec<String> = (0..grid.rows())
            .map(|row| terminal.row_text(row).trim_end().to_string())
            .collect();
        let cursor = grid.cursor();
        Ok(serde_json::json!({
            "session": session,
            "rows": rows,
            "cols": grid.cols(),
            "cursor": { "row": cursor.row, "col": cursor.col },
        }))
    }

    /// Presses one **named key** in a session's pane, encoded for the mode the
    /// program put the cursor keys in — the bytes the keyboard would send.
    fn send_key(&mut self, session: &str, key: &str) -> Result<serde_json::Value, String> {
        let pane = self.pane_index_for_session(session)?;
        let application_cursor = self.panes[pane]
            .session
            .terminal()
            .grid()
            .modes()
            .cursor_keys;
        let bytes = emuterra_termcore::Key::from_name(key)
            .and_then(|key| emuterra_termcore::encode_with_cursor_mode(key, application_cursor))
            .ok_or_else(|| tr!("status.unknown-key-name", "key" => key))?;
        self.remember_output_before_input(pane);
        self.write_to_pane(pane, &bytes);
        Ok(serde_json::json!({ "session": session, "key": key }))
    }

    /// The last `lines` lines of a session's output.
    ///
    /// "Output" is the history **and** the live screen, in the order a person
    /// reads them: the scrollback first and then the rows that are on screen.
    /// A session named by a **tab** id reads the tab's focused pane — the one
    /// the keyboard is in and the strip shows — and a **pane** id reads that
    /// pane.
    fn read_output(&mut self, session: &str, lines: i64) -> Result<serde_json::Value, String> {
        if lines <= 0 {
            return Err(tr!("status.lines-must-be-more", "lines" => &lines.to_string()));
        }
        let pane = self.pane_index_for_session(session)?;
        let (text, _inspected, truncated) = self.output_tail_of_pane(pane, lines as usize);
        Ok(serde_json::json!({
            "session": session,
            "text": text,
            "truncated": truncated,
        }))
    }

    /// The lines of a session's output that match a query.
    ///
    /// A **literal, case-insensitive substring** — the tool's argument is a
    /// query and not the window's search grammar (see the protocol's own
    /// comment on `SearchOutput`). The answer is **bounded**: at most
    /// [`SEARCH_OUTPUT_MAX_LINES`] lines, and `truncated` says when the bound
    /// was reached, so a match in a log with ten thousand hits does not fill
    /// the IPC frame or the model's context.
    fn search_output(&mut self, session: &str, query: &str) -> Result<serde_json::Value, String> {
        let needle = query.trim();
        if needle.is_empty() {
            return Err(tr!("status.search-no-query").to_string());
        }
        let needle = needle.to_lowercase();
        let pane = self.pane_index_for_session(session)?;
        let (matches, truncated) = self.search_output_of_pane(pane, &needle);
        Ok(serde_json::json!({
            "session": session,
            "matches": matches,
            "truncated": truncated,
        }))
    }

    /// The files of a session at a path.
    ///
    /// A **local** session's directory is read from the filesystem. A
    /// **remote** session's listing belongs to the **server**, and it is
    /// answered by [`Self::list_files_task`] — off the window's tick, because
    /// a listing that waited for the network would freeze the window. This
    /// function is the local half; the remote half never comes here.
    fn list_files(&mut self, session: &str, path: &str) -> Result<serde_json::Value, String> {
        let pane = self.pane_index_for_session(session)?;
        if self.panes[pane].session.is_remote() {
            return Err(tr!("status.remote-file-list-not-asked").to_string());
        }
        let path = if path.trim().is_empty() { "." } else { path };
        let entries = std::fs::read_dir(path).map_err(
            |e| tr!("status.directory-not-readable", "path" => path, "e" => &e.to_string()),
        )?;
        // One entry **more** than the bound is what says the folder was not
        // finished: the answer is cut by the window, and it says so.
        let mut found: Vec<serde_json::Value> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(
                |e| tr!("status.directory-changed", "path" => path, "e" => &e.to_string()),
            )?;
            let is_dir = entry
                .metadata()
                .map(|metadata| metadata.is_dir())
                .unwrap_or(false);
            found.push(serde_json::json!({
                "name": entry.file_name().to_string_lossy(),
                "dir": is_dir,
            }));
            if found.len() > LIST_FILES_MAX_ENTRIES {
                break;
            }
        }
        Ok(listing_answer(session, path, found, false))
    }

    /// The **listing of a remote session**, off the window's tick.
    ///
    /// ## The **same SFTP path** the window uses
    ///
    /// Because the listing is the **file browser's** listing: the same client
    /// over the same session's own connection, and the same bounds — the
    /// server's own row limit and this window's own
    /// [`LIST_FILES_MAX_ENTRIES`]. A **second channel** on the session's
    /// connection is not a second authentication, and the browser's own
    /// channel — when one is open — is not taken away from it.
    ///
    /// ## Why it is not the window's tick
    ///
    /// Because a listing is a **network round trip** and a frame that waits
    /// for a server is a frozen window. The work is handed over as a closure,
    /// a thread of this process runs it, and the answer comes back with the
    /// **request's own id** — the caller cannot tell which of two listings it
    /// is reading.
    ///
    /// `None` for a **local** session: its directory is a filesystem read and
    /// the ordinary path answers it on the tick.
    fn list_files_task(
        &mut self,
        session: &str,
        path: &str,
    ) -> Option<crate::ipc_server::ListFilesTask> {
        let pane = self.pane_index_for_session(session).ok()?;
        let target = &self.panes[pane];
        if !target.session.is_remote() {
            return None;
        }
        let path = if path.trim().is_empty() {
            ".".to_string()
        } else {
            path.to_string()
        };
        let session = session.to_string();
        let scp = target.session.is_scp();
        let channels = target.session.sync_channels();
        let subsystem = self.settings.bool_or_default("ssh.sftp_subsystem");
        let client = self.sftp_settings.client;
        Some(crate::ipc_server::ListFilesTask::new(move || {
            let listing = remote_listing(channels, scp, subsystem, client, &path)?;
            // The **window's** bound, not the server's: the names are handed to
            // `listing_answer` in the server's own order, and the answer is cut
            // and says so — which is the contract: without it a
            // folder of 1 001 names would answer a thousand of them with the
            // server's `truncated: false` and a caller would read that as "the file
            // is not there".
            let total = listing.entries.len();
            // The **name order** first, and only then the bound: the server's
            // own order is its directory's, and the first thousand of it are a
            // different thousand each time.
            let mut order: Vec<usize> = (0..total).collect();
            order.sort_by(|a, b| listing.entries[*a].name.cmp(&listing.entries[*b].name));
            let mut found: Vec<serde_json::Value> = Vec::new();
            for place in order
                .into_iter()
                .take(LIST_FILES_MAX_ENTRIES + 1)
                .map(|place| &listing.entries[place])
            {
                found.push(serde_json::json!({
                    "name": place.name,
                    "dir": place.kind == emuterra_core::sftp::RemoteEntryKind::Directory,
                    "size": place.size,
                }));
            }
            Ok(listing_answer(&session, &path, found, listing.truncated))
        }))
    }

    fn play_macro_named(
        &mut self,
        name: &str,
        tab: Option<u64>,
    ) -> Result<serde_json::Value, String> {
        let pane = match tab {
            None => self.active_pane_index(),
            Some(id) => {
                let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) else {
                    return Err(tr!("status.macro-play-no-tab", "id" => &id.to_string()));
                };
                self.pane_index_of(tab.focused)
            }
        };
        let Some(pane) = pane else {
            return Err(tr!("status.no-session-for-macro"));
        };
        // The socket's caller **names** the pane: `emt macro play NAME
        // --tab ID` is an order, and the macro's own pane does not overrule
        // it.
        self.play_macro_into(name, Some(pane))?;
        Ok(serde_json::json!({ "started": name, "pane": self.panes[pane].id.get() }))
    }

    fn mcp_activity(
        &mut self,
        tool: &str,
        session: Option<&str>,
        host: Option<&str>,
        phase: &str,
        outcome: Option<&str>,
        text: Option<&str>,
        note: Option<&str>,
    ) {
        let linger_ms = self
            .settings
            .int_or_default("ai.mcp.badge_linger_ms")
            .clamp(0, 60_000) as u64;
        let linger = std::time::Duration::from_millis(linger_ms);
        let now = std::time::Instant::now();
        if phase == "start" {
            self.mcp_activity.started(now, tool, session, host, linger);
        } else {
            let outcome = outcome
                .and_then(crate::mcp_activity::Outcome::parse)
                .unwrap_or(crate::mcp_activity::Outcome::Error);
            let time_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|since| since.as_secs())
                .unwrap_or(0);
            self.mcp_activity.finished_with_note(
                time_secs, now, tool, session, host, outcome, text, note, linger,
            );
        }
    }

    fn start_run_in_session(
        &mut self,
        session: &str,
        command: &str,
        timeout_ms: Option<u64>,
        reply: std::sync::mpsc::Sender<emuterra_ipc::Answer>,
        id: u64,
    ) -> Result<(), String> {
        self.start_mcp_run_in_session(session, command, timeout_ms, reply, id)
    }

    fn start_wait_output(
        &mut self,
        session: &str,
        pattern: Option<&str>,
        quiet_ms: Option<u64>,
        timeout_ms: Option<u64>,
        reply: std::sync::mpsc::Sender<emuterra_ipc::Answer>,
        id: u64,
    ) -> Result<(), String> {
        self.start_mcp_wait_output(session, pattern, quiet_ms, timeout_ms, reply, id)
    }

    fn status(&mut self) -> serde_json::Value {
        serde_json::json!({
            "pid": std::process::id(),
            "tabs": self.tabs.len(),
            "panes": self.panes.len(),
            "protocol": emuterra_ipc::PROTOCOL_VERSION,
        })
    }

    fn quit(&mut self) {
        // The window's own way of closing — the same one the menu's *Quit*
        // takes, so the prompt workers are answered before the process goes.
        self.request_close();
    }
}
impl TerminalApp {
    /// The quiet window and timeout of one MCP wait, resolved from the
    /// arguments or the settings and clamped to the schema's bounds.
    fn resolve_mcp_wait_times(
        &self,
        quiet_ms: Option<u64>,
        timeout_ms: Option<u64>,
    ) -> (std::time::Duration, std::time::Duration) {
        let default_quiet = self.settings.int_or_default("ai.mcp.quiet_ms").max(0) as u64;
        let default_timeout = self.settings.int_or_default("ai.mcp.run_timeout_ms").max(1) as u64;
        let quiet = quiet_ms.unwrap_or(default_quiet).min(MCP_QUIET_MAX_MS);
        let timeout = timeout_ms
            .unwrap_or(default_timeout)
            .clamp(1, MCP_WAIT_TIMEOUT_MAX_MS);
        (
            std::time::Duration::from_millis(quiet),
            std::time::Duration::from_millis(timeout),
        )
    }

    /// Drops expired MCP badges and keeps the status strip's in-flight line
    /// in step with the activity log.
    pub fn tick_mcp_activity_at(&mut self, now: std::time::Instant) -> bool {
        self.mcp_activity.prune(now)
    }

    /// The activity log, for a test seam.
    pub fn mcp_activity(&self) -> &crate::mcp_activity::ActivityLog {
        &self.mcp_activity
    }

    /// Registers a pending `wait_output` request in the window.
    fn start_mcp_wait_output(
        &mut self,
        session: &str,
        pattern: Option<&str>,
        quiet_ms: Option<u64>,
        timeout_ms: Option<u64>,
        reply: std::sync::mpsc::Sender<emuterra_ipc::Answer>,
        id: u64,
    ) -> Result<(), String> {
        let pane = self.pane_index_for_session(session)?;
        let pattern = match pattern {
            Some(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return Err(tr!("status.search-no-query").to_string());
                }
                Some(trimmed.to_lowercase())
            }
            None => None,
        };
        let (quiet, timeout) = self.resolve_mcp_wait_times(quiet_ms, timeout_ms);
        // The first wait after an input starts **at that input**: an answer
        // that came before the wait was asked for is not lost.
        let current = pane_output_lines_of(self, pane).unwrap_or_default();
        let (baseline, base_total) = self
            .panes
            .get(pane)
            .and_then(|p| self.mcp_input_marks.remove(&p.id.get()))
            .unwrap_or_else(|| (current.clone(), pane_total_rows(self, pane)));
        let now = std::time::Instant::now();
        self.mcp_waits.push(PendingMcpWait {
            id,
            reply,
            pane,
            kind: WaitKind::WaitOutput { pattern },
            started: now,
            timeout,
            quiet,
            last_lines: current,
            baseline,
            base_total,
            last_change: now,
        });
        Ok(())
    }

    /// Remembers what a pane showed **before** an input, for the wait that
    /// follows it. A pane that is gone leaves nothing behind.
    fn remember_output_before_input(&mut self, pane: usize) {
        let Some(id) = self.panes.get(pane).map(|p| p.id.get()) else {
            return;
        };
        let lines = pane_output_lines_of(self, pane).unwrap_or_default();
        let total = pane_total_rows(self, pane);
        let open: Vec<u64> = self.panes.iter().map(|p| p.id.get()).collect();
        self.mcp_input_marks.retain(|id, _| open.contains(id));
        self.mcp_input_marks.insert(id, (lines, total));
    }

    /// Types a command + Enter into a session and registers its pending wait.
    fn start_mcp_run_in_session(
        &mut self,
        session: &str,
        command: &str,
        timeout_ms: Option<u64>,
        reply: std::sync::mpsc::Sender<emuterra_ipc::Answer>,
        id: u64,
    ) -> Result<(), String> {
        let pane = self.pane_index_for_session(session)?;
        let baseline = pane_output_lines_of(self, pane).unwrap_or_default();
        let base_total = pane_total_rows(self, pane);
        if let Some(id) = self.panes.get(pane).map(|p| p.id.get()) {
            self.mcp_input_marks.remove(&id);
        }
        let marks = pane_marks_of(self, pane);
        let (quiet, timeout) = self.resolve_mcp_wait_times(None, timeout_ms);
        // The command's own bytes plus Enter: no normalisation, no line ending
        // added beyond the carriage return Enter sends.
        let mut bytes = Vec::with_capacity(command.len() + 1);
        bytes.extend_from_slice(command.as_bytes());
        bytes.push(b'\r');
        self.write_to_pane(pane, &bytes);
        let now = std::time::Instant::now();
        self.mcp_waits.push(PendingMcpWait {
            id,
            reply,
            pane,
            kind: WaitKind::RunInSession {
                base_finished: marks.finished,
                base_prompts: marks.prompts,
            },
            started: now,
            timeout,
            quiet,
            last_lines: baseline.clone(),
            baseline,
            base_total,
            last_change: now,
        });
        Ok(())
    }

    /// Polls the pending MCP waits at `now`, answering the ones that ended.
    ///
    /// Public so a test can advance the clock without sleeping; the tick
    /// calls it with `Instant::now()`.
    pub fn tick_mcp_waits_at(&mut self, now: std::time::Instant) -> bool {
        if self.mcp_waits.is_empty() {
            return false;
        }
        let need_marks = self
            .mcp_waits
            .iter()
            .any(|wait| matches!(wait.kind, WaitKind::RunInSession { .. }));
        let currents: Vec<Option<PaneSnapshot>> = (0..self.mcp_waits.len())
            .map(|i| {
                let pane = self.mcp_waits[i].pane;
                pane_output_lines_of(self, pane).map(|lines| {
                    (
                        lines,
                        pane_total_rows(self, pane),
                        need_marks.then(|| pane_marks_of(self, pane)),
                    )
                })
            })
            .collect();
        let mut finished: Vec<(usize, emuterra_ipc::Answer)> = Vec::new();
        for (i, current_slot) in currents.iter().enumerate() {
            let (current, total_rows, marks) = match current_slot {
                Some((lines, total, marks)) => (lines, *total, marks.as_ref()),
                None => {
                    let id = self.mcp_waits[i].id;
                    finished.push((
                        i,
                        emuterra_ipc::Answer::err(
                            id,
                            emuterra_ipc::ErrorCode::NotFound,
                            tr!("status.no-tab-or-pane-id", "wanted" => &self.mcp_waits[i].pane.to_string()),
                        ),
                    ));
                    continue;
                }
            };
            let wait = &mut self.mcp_waits[i];
            if current != &wait.last_lines {
                wait.last_lines = current.clone();
                wait.last_change = now;
            }
            let new_lines = new_output_lines(&wait.baseline, current);
            let new_text = new_lines.join("\n");
            let (text, mut truncated) = bounded_mcp_output(&new_lines);
            if total_rows > wait.base_total.saturating_add(READ_OUTPUT_MAX_LINES) {
                truncated = true;
            }
            let elapsed = now.checked_duration_since(wait.started).unwrap_or_default();
            let quiet_for = now
                .checked_duration_since(wait.last_change)
                .unwrap_or_default();
            #[derive(Clone, Copy, PartialEq, Eq)]
            enum Ended {
                Pattern,
                Quiet,
                Timeout,
                Osc133,
            }
            let ended = match &wait.kind {
                WaitKind::WaitOutput { pattern } => {
                    if pattern
                        .as_ref()
                        .is_some_and(|needle| new_text.to_lowercase().contains(needle))
                    {
                        Some(Ended::Pattern)
                    } else if elapsed >= wait.timeout {
                        Some(Ended::Timeout)
                    } else if quiet_for >= wait.quiet {
                        Some(Ended::Quiet)
                    } else {
                        None
                    }
                }
                WaitKind::RunInSession {
                    base_finished,
                    base_prompts,
                } => {
                    let osc_done = marks.is_some_and(|marks| {
                        marks.finished > *base_finished
                            || marks.prompts.iter().any(|id| !base_prompts.contains(id))
                    });
                    if osc_done {
                        Some(Ended::Osc133)
                    } else if elapsed >= wait.timeout {
                        Some(Ended::Timeout)
                    } else if quiet_for >= wait.quiet {
                        Some(Ended::Quiet)
                    } else {
                        None
                    }
                }
            };
            if let Some(ended) = ended {
                let answer = match &wait.kind {
                    WaitKind::WaitOutput { .. } => {
                        let reason = match ended {
                            Ended::Pattern => "pattern",
                            Ended::Quiet => "quiet",
                            _ => "timeout",
                        };
                        emuterra_ipc::Answer::ok_value(
                            wait.id,
                            serde_json::json!({
                                "output": text,
                                "reason": reason,
                                "truncated": truncated,
                            }),
                        )
                    }
                    WaitKind::RunInSession { .. } => {
                        let completed = ended != Ended::Timeout;
                        let exit_code = if ended == Ended::Osc133 {
                            marks.and_then(|marks| marks.newest_exit)
                        } else {
                            None
                        };
                        let mut value = serde_json::json!({
                            "output": text,
                            "completed": completed,
                            "truncated": truncated,
                        });
                        if let Some(code) = exit_code {
                            value["exit_code"] = serde_json::json!(code);
                        }
                        emuterra_ipc::Answer::ok_value(wait.id, value)
                    }
                };
                finished.push((i, answer));
            }
        }
        if finished.is_empty() {
            return false;
        }
        let mut indexes: Vec<usize> = finished.iter().map(|(i, _)| *i).collect();
        indexes.sort_unstable();
        indexes.reverse();
        // Remove highest index first so the earlier ones stay valid; send the
        // answers from the removed waits.
        let mut by_index: std::collections::BTreeMap<usize, emuterra_ipc::Answer> =
            finished.into_iter().collect();
        for i in indexes {
            let wait = self.mcp_waits.remove(i);
            if let Some(answer) = by_index.remove(&i) {
                let _ = wait.reply.send(answer);
            }
        }
        true
    }

    /// The number of pending MCP waits (a test seam).
    pub fn pending_mcp_waits(&self) -> usize {
        self.mcp_waits.len()
    }

    /// Whether a client named a layout this build **knows**.
    ///
    /// The check is separate from the application because a refusal has to
    /// come **before** the request acts: a layout that is applied to the
    /// wrong tab is worse than a layout that is refused.
    pub(super) fn check_ipc_layout(&self, layout: &str) -> Result<(), String> {
        match layout.trim().to_ascii_lowercase().as_str() {
            "v" | "vertical" | "h" | "horizontal" | "quad" => Ok(()),
            other => Err(tr!("status.unknown-layout", "other" => other)),
        }
    }

    /// The **layout** a client named, applied to the tab that was just opened.
    ///
    /// The three shapes are the window's own: *Split vertically*, *Split
    /// horizontally* and *Quad*. A name that is not one of them is a
    /// **refusal**, and not a silent "nothing happened": a client that asked
    /// for a layout and got none cannot tell it apart from a window that
    /// ignored it.
    pub(super) fn apply_ipc_layout(&mut self, layout: &str) -> Result<(), String> {
        match layout.trim().to_ascii_lowercase().as_str() {
            "v" | "vertical" => {
                self.split_pane(crate::split::SplitAxis::Vertical);
            }
            "h" | "horizontal" => {
                self.split_pane(crate::split::SplitAxis::Horizontal);
            }
            "quad" => {
                self.split_into_four();
            }
            other => return Err(tr!("status.unknown-layout", "other" => other)),
        }
        Ok(())
    }

    /// Applies what the IPC asked for, to the tab that **just opened** for
    /// this host.
    ///
    /// The request waits for the tab (see [`TerminalApp::pending_ipc_tabs`])
    /// and is applied here, where the tab is: the new pane is the **active**
    /// one (see [`TerminalApp::add_pane`]), and the tab and the title are the
    /// ones of the tab the active pane is in.
    pub(super) fn apply_pending_ipc_tab(&mut self, host: &str) {
        let Some(position) = self
            .pending_ipc_tabs
            .iter()
            .position(|pending| pending.host == host)
        else {
            return;
        };
        let pending = self.pending_ipc_tabs.remove(position);
        if let Some(layout) = pending.layout {
            // A layout that cannot be applied is a **note**, not a fault: the
            // tab is open, and the client is not there to be told.
            if let Err(why) = self.apply_ipc_layout(&layout) {
                self.note = why;
                self.session_failed = true;
            }
        }
        if let Some(title) = pending.title {
            self.retitle_active(&title);
        }
    }

    /// The **pane** a session id names.
    ///
    /// A **tab** id names the tab's focused pane — the one the keyboard is in
    /// and the strip shows — and a **pane** id names that pane. It is the
    /// same two-number rule `Broadcast` follows, narrowed from "the tab's
    /// panes" to "the tab's focused pane", because reading and searching are
    /// questions about **one** screen.
    pub(super) fn pane_index_for_session(&self, session: &str) -> Result<usize, String> {
        let wanted: u64 = session
            .trim()
            .parse()
            .map_err(|_| tr!("status.session-not-a-tab-or-pane", "session" => session))?;
        if let Some(tab) = self.tabs.iter().find(|tab| tab.id == wanted) {
            if let Some(index) = self.pane_index_of(tab.focused) {
                return Ok(index);
            }
        }
        self.panes
            .iter()
            .position(|pane| pane.id.get() == wanted)
            .ok_or_else(|| tr!("status.no-tab-or-pane-id", "wanted" => &wanted.to_string()))
    }

    /// The **tail** of a pane's output — the last `lines` lines — and the
    /// number of **history** lines the read had to look at.
    ///
    /// ## Why the read walks **backwards**
    ///
    /// The old read built the **whole** history into one string, split it into
    /// another collection of lines and kept the tail of that — so "the last
    /// line" of a session with fifty thousand lines of scrollback copied all
    /// fifty thousand. The IPC path runs on the **window's tick**, so that copy
    /// was the window's frame time.
    ///
    /// The tail is therefore read the way a person reads it: the screen's rows
    /// from the bottom up, then the history's **newest** lines, and the walk
    /// stops as soon as the tail is full. The count is what makes the bound
    /// measurable: it is the number of history lines the read looked at, and
    /// `tests/ipc_server.rs` asserts it stays small on a large history.
    ///
    /// ## The answer is the same one as before
    ///
    /// The order (the history first, then the screen), the dropped trailing
    /// blank rows and the blank lines inside the tail are all as they were:
    /// this is the same text, found without the copy.
    pub(super) fn output_tail_of_pane(&self, pane: usize, lines: usize) -> (String, usize, bool) {
        let terminal = self.panes[pane].session.terminal();
        let cols = terminal.grid().cols();
        let rows = terminal.grid().rows();
        // The **number of lines** a caller asks for is the caller's number,
        // and the read is bounded anyway: a caller that asks for a million
        // lines must not make the window read a million lines.
        let wanted = lines.min(READ_OUTPUT_MAX_LINES);
        let mut truncated = lines > READ_OUTPUT_MAX_LINES;
        let mut bytes = 0usize;
        let mut tail: Vec<String> = Vec::new();
        // The screen, from its last row backwards. The trailing blank rows are
        // dropped — "the last two lines" is not "the last line and the empty
        // screen" — and every row after the first nonblank one counts.
        let mut trailing = true;
        for row in (0..rows).rev() {
            let text = terminal.row_text(row);
            let text = text.trim_end();
            if trailing && text.trim().is_empty() {
                continue;
            }
            trailing = false;
            if bytes + text.len() > READ_OUTPUT_MAX_BYTES {
                truncated = true;
                break;
            }
            bytes += text.len();
            tail.push(text.to_string());
            if tail.len() >= wanted {
                break;
            }
        }
        // The history, from its newest line backwards, until the tail is full.
        let mut inspected = 0usize;
        if tail.len() < wanted && !truncated {
            let scrollback = terminal.scrollback();
            let total = scrollback.len();
            for line in scrollback.iter_rev_from(total.saturating_sub(1)) {
                inspected += 1;
                let text = line.text(line.visible(cols));
                let text = text.trim_end();
                if trailing && text.trim().is_empty() {
                    continue;
                }
                trailing = false;
                if bytes + text.len() > READ_OUTPUT_MAX_BYTES {
                    truncated = true;
                    break;
                }
                bytes += text.len();
                tail.push(text.to_string());
                if tail.len() >= wanted {
                    break;
                }
            }
        }
        tail.reverse();
        (tail.join("\n"), inspected, truncated)
    }

    /// The lines of a pane's output that match `needle`, and whether the answer
    /// was cut short.
    ///
    /// The search walks the history **line by line** and never builds the whole
    /// output as one string: the old search built the entire history, split it,
    /// and only then applied the cap — so the cap bounded the *answer* and not
    /// the *work*. The answer is bounded twice, by
    /// [`SEARCH_OUTPUT_MAX_LINES`] and by [`SEARCH_OUTPUT_MAX_BYTES`], and the
    /// bound is checked **before** the JSON is built.
    ///
    /// The **order** is unchanged: the history's lines first, then the screen's,
    /// oldest first — the same matches the old search answered with.
    pub(super) fn search_output_of_pane(&self, pane: usize, needle: &str) -> (Vec<String>, bool) {
        let terminal = self.panes[pane].session.terminal();
        let cols = terminal.grid().cols();
        let rows = terminal.grid().rows();
        let mut matches: Vec<String> = Vec::new();
        let mut bytes = 0usize;
        let mut truncated = false;
        // The **examined** lines and bytes are bounded as well: a query
        // that matches **nothing** used to walk the whole history, and the
        // walk was the window's frame time. The answer's own bounds say
        // nothing about the work.
        let mut examined_bytes = 0usize;
        let take = |line: &str, matches: &mut Vec<String>, bytes: &mut usize| -> bool {
            if !line.to_lowercase().contains(needle) {
                return true;
            }
            if matches.len() >= SEARCH_OUTPUT_MAX_LINES
                || *bytes + line.len() > SEARCH_OUTPUT_MAX_BYTES
            {
                return false;
            }
            *bytes += line.len();
            matches.push(line.to_string());
            true
        };
        for (index, line) in terminal.scrollback().iter().enumerate() {
            if index >= SEARCH_OUTPUT_MAX_SCAN_LINES
                || examined_bytes >= SEARCH_OUTPUT_MAX_SCAN_BYTES
            {
                // The scan bound was reached: the answer is **cut short** and
                // says so.
                truncated = true;
                break;
            }
            let text = line.text(line.visible(cols));
            examined_bytes += text.len();
            let text = text.trim_end();
            if !take(text, &mut matches, &mut bytes) {
                truncated = true;
                break;
            }
        }
        if !truncated {
            for row in 0..rows {
                let text = terminal.row_text(row);
                let text = text.trim_end();
                if !take(text, &mut matches, &mut bytes) {
                    truncated = true;
                    break;
                }
            }
        }
        (matches, truncated)
    }
}
impl TerminalApp {
    /// The **tail** of a session's output — the last `lines` lines — and the
    /// number of **history** lines the read had to look at.
    ///
    /// ## The measurement seam
    ///
    /// The second number is what makes the bound **measurable**: a small read
    /// of a session with a huge history must not look at the whole history,
    /// and a test asserts that it does not. It is a **read** of the window's
    /// own state and changes nothing.
    pub fn output_tail_of(&self, session: &str, lines: usize) -> Result<(String, usize), String> {
        let pane = self.pane_index_for_session(session)?;
        let (text, inspected, _truncated) = self.output_tail_of_pane(pane, lines);
        Ok((text, inspected))
    }

    /// The **tail** of a session's output, and whether the read was **cut
    /// short**.
    ///
    /// The third number is the one the IPC answer carries: a read that was
    /// bounded says so, instead of letting the reader believe that it saw
    /// the whole tail.
    pub fn output_tail_read(
        &self,
        session: &str,
        lines: usize,
    ) -> Result<(String, usize, bool), String> {
        let pane = self.pane_index_for_session(session)?;
        Ok(self.output_tail_of_pane(pane, lines))
    }

    /// The lines of a session's output that match a query, and whether the
    /// answer was **cut short**.
    ///
    /// The scan itself is bounded: a query that matches **nothing** used to
    /// walk the whole history, and the walk was the window's frame time.
    pub fn search_output_read(
        &self,
        session: &str,
        query: &str,
    ) -> Result<(Vec<String>, bool), String> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Err(tr!("status.search-no-query").to_string());
        }
        let pane = self.pane_index_for_session(session)?;
        Ok(self.search_output_of_pane(pane, &needle))
    }
}
impl TerminalApp {
    /// The transfer queue's rows as JSON — the rows the Files page draws.
    pub(super) fn ipc_transfer_rows(&self) -> serde_json::Value {
        let rows: Vec<serde_json::Value> = self
            .files
            .as_ref()
            .map(|tab| {
                tab.queue
                    .rows()
                    .iter()
                    .map(|row| {
                        serde_json::json!({
                            "id": row.id,
                            "name": row.name,
                            "state": match row.state {
                                crate::transfer_queue::QueueState::Queued => "queued",
                                crate::transfer_queue::QueueState::Running => "transferring",
                                crate::transfer_queue::QueueState::Verifying => "verifying",
                                crate::transfer_queue::QueueState::Paused => "paused",
                                crate::transfer_queue::QueueState::Done => "done",
                                crate::transfer_queue::QueueState::Failed => "failed",
                                crate::transfer_queue::QueueState::Cancelled => "cancelled",
                            },
                            "done": row.done,
                            "total": row.total,
                            "phase_done": row.details.as_ref().map_or(0, |details| details.phase_done),
                            "phase_total": row.details.as_ref().map_or(row.total, |details| details.phase_total),
                            "speed_bps": row.details.as_ref().map_or(0, |details| details.speed_bps),
                            "transfer_speed_bps": row.details.as_ref().map_or(0, |details| details.transfer_speed_bps),
                            "verification_speed_bps": row.details.as_ref().map_or(0, |details| details.verification_speed_bps),
                            "ascii": row.ascii,
                            "note": row.note,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        serde_json::json!({ "transfers": rows })
    }

    /// The Tunnels panel's rows as JSON.
    pub(super) fn ipc_tunnel_rows(&self) -> serde_json::Value {
        let rows: Vec<serde_json::Value> = self
            .tunnel_panel
            .ordered()
            .iter()
            .map(|view| {
                let target = match (view.target_host.as_deref(), view.target_port) {
                    (Some(host), Some(port)) => format!("{host}:{port}"),
                    _ => view.session.clone(),
                };
                serde_json::json!({
                    "id": view.id.0,
                    "name": view.name,
                    "kind": view.kind.letter().to_string(),
                    "bind": format!("{}:{}", view.bind, view.port),
                    "target": target,
                    "state": view.state.as_str(),
                })
            })
            .collect();
        serde_json::json!({ "tunnels": rows })
    }

    /// `put <local>... <remote-dir>` / `get <remote>... <local-dir>` through the
    /// same [`TerminalApp::enqueue_plan`] the Files page uses.
    ///
    /// An optional first argument `@<tab-id>` picks the session's tab.
    pub(super) fn ipc_transfer_enqueue(
        &mut self,
        op: &str,
        args: &[String],
    ) -> Result<serde_json::Value, String> {
        let mut args = args;
        if let Some(first) = args.first() {
            if let Some(raw) = first.strip_prefix('@') {
                let wanted: u64 = raw
                    .parse()
                    .map_err(|_| tr!("status.no-tab-with-id", "id" => raw))?;
                let Some(index) = self.tabs.iter().position(|tab| tab.id == wanted) else {
                    return Err(tr!("status.no-tab-with-id", "id" => raw));
                };
                let offset = usize::from(self.home_tab());
                self.select_tab(offset + index);
                args = &args[1..];
            }
        }
        if args.len() < 2 {
            return Err(tr!("status.transfer-needs-paths", "op" => op));
        }
        let (sources, directory) = args.split_at(args.len() - 1);
        let directory = &directory[0];
        let upload = op == "put";
        let mut plan = Vec::new();
        for source in sources {
            let name = source
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default();
            let destination = emuterra_core::copy::destination_path(directory, name).map_err(
                |why| tr!("status.transfer-bad-path", "path" => source, "why" => &why.to_string()),
            )?;
            plan.push(crate::transfer_queue::PlannedTransfer {
                source: source.clone(),
                destination,
                is_folder: upload && std::path::Path::new(source).is_dir(),
                files: None,
            });
        }
        // No remote side: refused **before** any row is made.
        if !self.start_queue_worker() {
            return Err(tr!("status.transfer-no-remote"));
        }
        let before: Vec<u64> = self
            .files
            .as_ref()
            .map(|tab| tab.queue.rows().iter().map(|row| row.id).collect())
            .unwrap_or_default();
        let direction = if upload {
            emuterra_core::transfer::Direction::Upload
        } else {
            emuterra_core::transfer::Direction::Download
        };
        if !self.enqueue_plan(plan, direction) {
            return Err(tr!("status.transfer-no-remote"));
        }
        let ids: Vec<u64> = self
            .files
            .as_ref()
            .map(|tab| {
                tab.queue
                    .rows()
                    .iter()
                    .map(|row| row.id)
                    .filter(|id| !before.contains(id))
                    .collect()
            })
            .unwrap_or_default();
        Ok(serde_json::json!({ "queued": ids }))
    }
}

// ── The `Exec` command's own half ─────────────────────────────

/// The **output** of one command — the two streams, apart, and **bounded**.
///
/// The bound is the product's own (`parallel.output_limit_bytes`): a command
/// that prints a gigabyte is not an answer, and the frame that carries the
/// answer has a bound of its own.
struct ExecSink {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    limit: usize,
}

impl ExecSink {
    /// A sink that keeps at most `limit` bytes of each stream.
    ///
    /// A limit of zero means **no limit** — the same rule the parallel run's
    /// own options use.
    fn new(limit: usize) -> ExecSink {
        ExecSink {
            stdout: Vec::new(),
            stderr: Vec::new(),
            limit,
        }
    }

    /// What the command printed on its standard output.
    fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// What the command printed on its standard error.
    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// Appends to a stream, up to the limit.
fn push_bytes(stream: &mut Vec<u8>, bytes: &[u8], limit: usize) {
    if limit == 0 {
        stream.extend_from_slice(bytes);
        return;
    }
    let room = limit.saturating_sub(stream.len());
    if room == 0 {
        return;
    }
    stream.extend_from_slice(&bytes[..bytes.len().min(room)]);
}

impl emuterra_parallel::OutputSink for ExecSink {
    fn stdout(&mut self, bytes: &[u8]) {
        let limit = self.limit;
        push_bytes(&mut self.stdout, bytes, limit);
    }

    fn stderr(&mut self, bytes: &[u8]) {
        let limit = self.limit;
        push_bytes(&mut self.stderr, bytes, limit);
    }
}

/// The **deadline** of one command — the product's own
/// (`parallel.default_timeout_ms`).
///
/// A timeout of zero means **no timeout**, the same rule the parallel run's
/// own options use.
struct Deadline {
    at: Option<std::time::Instant>,
}

impl Deadline {
    /// The deadline, if there is one.
    fn new(timeout: std::time::Duration) -> Deadline {
        Deadline {
            at: if timeout.is_zero() {
                None
            } else {
                Some(std::time::Instant::now() + timeout)
            },
        }
    }
}

impl emuterra_parallel::CancelSignal for Deadline {
    fn is_cancelled(&self) -> bool {
        self.at.is_some_and(|at| std::time::Instant::now() >= at)
    }
}

/// The **listing of a remote directory**, over the session's own connection.
///
/// ## The same path the file browser takes
///
/// The browser's listing and this one are the **same operation**: the SFTP
/// client over the **session's own connection**, with the same client
/// configuration and the same bounds — or the SCP commands, when the session
/// fell back to SCP (`sftp.mode`). A second **channel** on that connection is
/// not a second authentication, and the browser's own channel is not taken
/// away from it.
///
/// The work runs on a **thread** of its own: opening the channel waits for the
/// driver, and the event loop must never wait for a driver.
fn remote_listing(
    channels: Option<std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>>,
    scp: bool,
    subsystem: bool,
    client: emuterra_core::sftp::SftpClientConfig,
    path: &str,
) -> Result<emuterra_core::sftp::RemoteListing, String> {
    use emuterra_core::sftp::DirectoryLister;
    let Some(channels) = channels else {
        return Err(tr!("status.remote-file-list-no-side").to_string());
    };
    if scp {
        let mut lister = emuterra_core::scp::ScpFiles::over((*channels).clone());
        return lister.list(path).map_err(|fault| fault.sentence());
    }
    let stream = emuterra_core::sftp::open_sftp_stream_over(&channels, subsystem)
        .map_err(|error| error.to_string())?;
    let mut lister = emuterra_core::sftp::lister_from_stream(stream, client)
        .map_err(|error| error.to_string())?;
    lister.list(path).map_err(|fault| fault.sentence())
}
