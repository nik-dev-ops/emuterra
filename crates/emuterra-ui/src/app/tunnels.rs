use super::*;

/// What the window needs to run the **tunnels**.
///
/// The **driver** is the door the tunnels open through, and the window does
/// not own one: the binary hands over the SSH-backed driver and a test hands
/// over one that opens nothing. The window owns the **runtime**, and the
/// runtime owns the tunnels.
pub struct TunnelSetup {
    /// The settings the runtime reads — the `tunnels.*` keys.
    ///
    /// The window owns **no** settings: the binary reads them out of the
    /// schema and hands them over, and the defaults are the schema's own.
    pub settings: emuterra_session::Settings,
    /// The door the tunnels open through.
    pub driver: std::sync::Arc<dyn emuterra_core::TunnelDriver>,
    /// Where the tunnels the window **makes** are written.
    ///
    /// The **file** and the **settings file** beside it.
    ///
    /// `None` for a window nobody wired up: a window with no store can still
    /// show the tunnels it was given, and it cannot make a new one.
    pub store: Option<crate::tunnel_form::TunnelStorePaths>,
}

/// The **drag** of a tunnels-panel row.
///
/// The row the pointer pressed and the row it is **over**. The row is moved
/// when the button comes up, and only then: a row that moved while the
/// button was still down would move again under a pointer that has not
/// settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TunnelDrag {
    /// The row the drag started on.
    pub(super) from: usize,
    /// The row the pointer is over, when it is over one.
    pub(super) over: Option<usize>,
}

/// What the window asks the runtime to do.
pub(super) enum TunnelCommand {
    /// Raises the **tunnels of a bookmark** with the session that bookmark
    /// opens.
    ///
    /// The `owner` is the pane the session belongs to: the tunnels are the
    /// session's, and the pane is what stops them — the same rule the
    /// session's forwards keep.
    Autostart {
        /// The bookmark whose tunnels are raised — the core's own answer.
        ///
        /// **Boxed**: a bookmark is a big struct (the whole of a host's
        /// settings), and the command is one of many in an enum that the
        /// window sends on a channel — a big variant would make every
        /// command as big as the biggest one.
        bookmark: Box<emuterra_session::bookmarks::Bookmark>,
        /// The pane the session belongs to.
        owner: u64,
    },
    /// Adds a tunnel — **pending**, and nothing is opened until it is started.
    Add(emuterra_tunnels::TunnelSpec),
    /// Starts a tunnel.
    ///
    /// The `confirmed` flag is the person's answer to "this bind is outside
    /// the loopback" — and the window asks the question before it sends the
    /// command, so the flag is the answer and not a guess.
    Start(emuterra_tunnels::TunnelId, bool),
    /// Stops a tunnel.
    Stop(emuterra_tunnels::TunnelId),
    /// Removes a tunnel — stopped first when it is up (*Delete…*).
    Remove(emuterra_tunnels::TunnelId),
    /// Replaces a tunnel with a new spec (*Edit…* → *Save*): the old one is
    /// stopped and removed, the new one is added and — when `restart` — started
    /// again.
    Replace {
        old: emuterra_tunnels::TunnelId,
        spec: emuterra_tunnels::TunnelSpec,
        restart: bool,
    },
    /// Adds a **session's** configured forward and starts it.
    ///
    /// The `owner` is the pane the session belongs to: the forward is the
    /// session's, and the pane is what stops it.
    AddForward {
        /// What the forward is — the core's own specification.
        spec: emuterra_tunnels::TunnelSpec,
        /// The pane the session belongs to.
        owner: u64,
    },
}

/// The tunnel the edit form is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TunnelEdit {
    /// The tunnel's id in the running manager.
    pub(super) id: emuterra_tunnels::TunnelId,
    /// Its name before the edit — the key of the stored entry.
    pub(super) name: String,
    /// The bind, port and kind it had: an unchanged listener is not a conflict
    /// with itself.
    pub(super) bind: String,
    pub(super) port: u16,
    pub(super) kind: emuterra_tunnels::TunnelKind,
    /// Whether it is up now.
    pub(super) running: bool,
}

/// What the runtime says back.
pub(super) enum TunnelReply {
    /// What happened to the **tunnels of a bookmark**.
    ///
    /// The `owner` is the pane the session belongs to, and the refusals are
    /// the tunnels that were **not** raised — with the reason, because a
    /// tunnel that did not start and said nothing is a tunnel nobody can
    /// fix.
    Autostart {
        /// The pane the session belongs to.
        owner: u64,
        /// The **bookmark** whose tunnels were raised — its own name, and not
        /// the session's: the session may have been opened by an alias, and
        /// the strip's sentence names the bookmark.
        bookmark: String,
        /// The tunnels that were raised.
        started: Vec<emuterra_tunnels::TunnelId>,
        /// The tunnels that were not, and why.
        refused: Vec<(String, String)>,
    },
    /// Every tunnel, as the panel reads it.
    Rows(Vec<emuterra_tunnels::TunnelView>),
    /// The per-second buckets of every tunnel, sampled once a second from the
    /// driver's counters (the sparkline's data).
    Traffic(Vec<(emuterra_tunnels::TunnelId, Vec<u64>)>),
    /// The runtime would not do it, and this is why.
    Refused(String),
    /// What happened to a **session's** configured forward.
    ///
    /// The `owner` is the pane the session belongs to, and the `error` is the
    /// reason the forward did not run — `None` when it did.
    Forward {
        /// The pane the session belongs to.
        owner: u64,
        /// The tunnel the forward became.
        id: emuterra_tunnels::TunnelId,
        /// Why it did not run, when it did not.
        error: Option<String>,
    },
}

/// Replaces tunnel `old` with `spec`.
///
/// The new tunnel is **added first**: a spec the runtime rejects leaves the old
/// tunnel exactly as it was. Only when the new spec is the *same tunnel* as the
/// old one (so it cannot be added beside it) is the old one removed first, and
/// then it is **put back** if the add still fails. Every failure is returned
/// as text for the panel.
pub(super) async fn replace_tunnel(
    tunnels: &mut emuterra_core::TunnelRuntime,
    old: emuterra_tunnels::TunnelId,
    spec: emuterra_tunnels::TunnelSpec,
    restart: bool,
) -> Result<(), String> {
    let old_spec = tunnels.spec_of(old).cloned();
    let id = match tunnels.add(spec.clone()) {
        Ok(id) => {
            // The old tunnel goes only now that the new one is in.
            let _ = tunnels.remove(old);
            id
        }
        Err(emuterra_tunnels::TunnelError::Duplicate { .. })
            if old_spec
                .as_ref()
                .is_some_and(|o| o.is_the_same_tunnel_as(&spec)) =>
        {
            tunnels.remove(old).map_err(|e| e.to_string())?;
            match tunnels.add(spec) {
                Ok(id) => id,
                Err(error) => {
                    if let Some(previous) = old_spec {
                        let _ = tunnels.add(previous);
                    }
                    return Err(error.to_string());
                }
            }
        }
        Err(error) => return Err(error.to_string()),
    };
    if restart {
        // The old listener is aborted, not yet dropped: give the port back.
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        tunnels.start(id, false).await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// How many commands may wait for the tunnel thread.
const COMMAND_QUEUE: usize = 256;

/// The thread that owns the tunnel runtime.
///
/// ## Why a thread and not the window's own
///
/// Because the runtime's `start` is **async**: it opens a listener and waits
/// for the forward to be registered, and a window that waited for that would
/// stop drawing while a host answered. So the runtime lives here, on a thread
/// with its own tokio runtime, and the window sends it commands and reads the
/// rows back.
///
/// ## And why the rows come back as **replies**
///
/// Because the runtime's own snapshot is the truth and the panel is a copy of
/// it: a panel that guessed the state would show a tunnel as running before it
/// is.
pub(super) struct TunnelWorker {
    /// The commands, to the thread that owns the runtime.
    ///
    /// An `Option` and not a plain sender, for the reason the drop below
    /// gives: the sender has to go **before** the join, and a field that is
    /// dropped after `drop` has run cannot go first.
    pub(super) commands: Option<tokio::sync::mpsc::Sender<TunnelCommand>>,
    /// The replies, back to the window.
    pub(super) replies: std::sync::mpsc::Receiver<TunnelReply>,
    /// The thread itself, kept so it is **joined** when the window goes.
    pub(super) handle: Option<std::thread::JoinHandle<()>>,
    /// How many commands a full queue refused since the last `take_replies`: the window is told instead of the command vanishing.
    pub(super) refused: std::sync::atomic::AtomicUsize,
}
impl TunnelWorker {
    /// Starts the thread and the runtime it owns.
    pub(super) fn spawn(setup: TunnelSetup) -> Self {
        let (commands, mut inbox) = tokio::sync::mpsc::channel::<TunnelCommand>(COMMAND_QUEUE);
        let (outbox, replies) = std::sync::mpsc::channel::<TunnelReply>();
        let handle = std::thread::Builder::new()
            .name("emuterra-tunnels".to_string())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    let _ = outbox.send(TunnelReply::Refused(
                        tr!("status.tunnel-runtime-refused").to_string(),
                    ));
                    return;
                };
                let driver = std::sync::Arc::clone(&setup.driver);
                let window = usize::try_from(
                    emuterra_tunnels::TunnelSettings::from_settings(&setup.settings)
                        .metrics_window_s(),
                )
                .unwrap_or(60);
                let mut sampler = emuterra_core::TrafficSampler::new(window);
                let mut tunnels = emuterra_core::TunnelRuntime::new(
                    &setup.settings,
                    setup.driver,
                    std::sync::Arc::new(emuterra_core::SystemClock),
                );
                // The **step**, on its own clock: the runtime sleeps nowhere and
                // is asked, and the question is asked here — once a second, and
                // after every command.
                //
                // The interval is made **inside** the runtime: a timer is a
                // resource of the reactor, and one made outside it has no
                // reactor to run on.
                runtime.block_on(async {
                    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
                    loop {
                        tokio::select! {
                            command = inbox.recv() => {
                                let Some(command) = command else { break };
                                match command {
                                    TunnelCommand::Autostart { bookmark, owner } => {
                                        // The **bookmark's** tunnels: they
                                        // are added to the panel and the ones
                                        // marked to start with the session are
                                        // raised. The runtime's own answer says
                                        // which ones ran and which did not.
                                        let report = tunnels.autostart_for(&bookmark).await;
                                        let _ = outbox.send(TunnelReply::Autostart {
                                            owner,
                                            bookmark: bookmark.name.clone(),
                                            started: report.started,
                                            refused: report
                                                .refused
                                                .into_iter()
                                                .map(|refusal| (refusal.name, refusal.reason))
                                                .collect(),
                                        });
                                    }
                                    TunnelCommand::Add(spec) => {
                                        if let Err(error) = tunnels.add(spec) {
                                            let _ = outbox.send(TunnelReply::Refused(error.to_string()));
                                        }
                                    }
                                    TunnelCommand::Start(id, confirmed) => {
                                        if let Err(error) = tunnels.start(id, confirmed).await {
                                            let _ = outbox.send(TunnelReply::Refused(error.to_string()));
                                        }
                                    }
                                    TunnelCommand::Stop(id) => {
                                        if let Err(error) = tunnels.stop(id) {
                                            let _ = outbox.send(TunnelReply::Refused(error.to_string()));
                                        }
                                    }
                                    TunnelCommand::Remove(id) => {
                                        if let Err(error) = tunnels.remove(id) {
                                            let _ = outbox.send(TunnelReply::Refused(error.to_string()));
                                        }
                                    }
                                    TunnelCommand::Replace { old, spec, restart } => {
                                        if let Err(error) =
                                            replace_tunnel(&mut tunnels, old, spec, restart).await
                                        {
                                            let _ = outbox.send(TunnelReply::Refused(error));
                                        }
                                    }
                                    TunnelCommand::AddForward { spec, owner } => {
                                        // The **session's own forward**: it is
                                        // added and started at once, because the
                                        // person wrote it in their configuration
                                        // and asked for it with the session.
                                        match tunnels.add(spec) {
                                            Ok(id) => {
                                                let error = match tunnels.start(id, false).await {
                                                    Ok(()) => None,
                                                    Err(error) => Some(error.to_string()),
                                                };
                                                if error.is_some() {
                                                    // A forward that could not be
                                                    // opened is **failed**, not
                                                    // refused: the reason is kept
                                                    // and the panel says it.
                                                    let _ = tunnels.remove(id);
                                                }
                                                let _ = outbox.send(TunnelReply::Forward {
                                                    owner,
                                                    id,
                                                    error,
                                                });
                                            }
                                            Err(error) => {
                                                let _ = outbox.send(TunnelReply::Forward {
                                                    owner,
                                                    id: emuterra_tunnels::TunnelId::UNASSIGNED,
                                                    error: Some(error.to_string()),
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                            _ = ticker.tick() => {
                                let buckets = sampler
                                    .sample(std::time::Instant::now(), &driver.traffic_totals());
                                let _ = outbox.send(TunnelReply::Traffic(buckets));
                            }
                        }
                        tunnels.tick().await;
                        let _ = outbox.send(TunnelReply::Rows(tunnels.snapshot()));
                    }
                });
            })
            .ok();
        Self {
            commands: Some(commands),
            replies,
            handle,
            refused: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// Asks the runtime to do something.
    pub(super) fn send(&self, command: TunnelCommand) {
        if let Some(commands) = &self.commands {
            // Bounded: a full queue (the worker is busy starting a tunnel)
            // refuses the command instead of growing without limit — and the
            // refusal is counted, so `take_replies` tells the window.
            if commands.try_send(command).is_err() {
                self.refused
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    /// The replies that have arrived, without waiting for one.
    pub(super) fn take_replies(&self) -> Vec<TunnelReply> {
        let mut out = Vec::new();
        while let Ok(reply) = self.replies.try_recv() {
            out.push(reply);
        }
        let refused = self.refused.swap(0, std::sync::atomic::Ordering::Relaxed);
        if refused > 0 {
            out.push(TunnelReply::Refused(
                tr!("tunnels.queue-full", "count" => &refused.to_string()).to_string(),
            ));
        }
        out
    }
}
impl TunnelWorker {
    /// Ends the worker **without waiting**: the sender goes now, so the thread's
    /// loop ends and its runtime — and every listener in it — is dropped, and the
    /// join happens on a thread of its own (a window that is closing must not
    /// wait for it; CODE-A-6).
    pub(super) fn release(&mut self) {
        self.commands.take();
        if let Some(handle) = self.handle.take() {
            let _ = std::thread::Builder::new()
                .name("emuterra-tunnels-join".to_string())
                .spawn(move || {
                    let _ = handle.join();
                });
        }
    }
}
impl Drop for TunnelWorker {
    /// Stops the thread and **waits** for it.
    ///
    /// The commands channel is dropped with the worker, so the thread's loop
    /// ends and the runtime is dropped with it — and a runtime that is dropped
    /// while a tunnel is open closes the tunnel.
    fn drop(&mut self) {
        // The **sender goes first**: the thread's loop ends when the channel
        // has no sender left, and a join before that would wait for a thread
        // that is waiting for us.
        self.commands.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
impl TerminalApp {
    /// Installs the **door** the tunnels open through, and starts the runtime.
    ///
    /// The driver is the caller's: the binary hands over the SSH-backed one
    /// and a test hands over one that opens nothing. The window opens no host
    /// by itself — the same rule the SSH config has.
    pub fn with_tunnel_setup(mut self, setup: TunnelSetup) -> Self {
        // The **store** the tunnels this window makes are written to, and the
        // two values the form and the questions need — read **here**, where the
        // settings are, and not inside the window.
        self.tunnel_store = setup.store.as_ref().map(|paths| paths.store());
        self.tunnel_default_bind = setup
            .settings
            .str_or_default("tunnels.default_bind")
            .to_string();
        self.tunnel_expose_warning = setup
            .settings
            .bool_or_default("tunnels.expose_bind_warning");
        self.tunnel_driver = Some(std::sync::Arc::clone(&setup.driver));
        self.tunnels = Some(TunnelWorker::spawn(setup));
        // The **stored** tunnels are on the panel from the start: a tunnel
        // nobody raised is not a tunnel that is gone.
        self.load_the_stored_tunnels();
        self
    }

    /// **Loads the stored tunnels into the runtime.**
    ///
    /// The file holds the person's tunnels, and the panel shows every one of
    /// them — **stopped**, because a tunnel that opens on its own is a tunnel
    /// nobody asked for. The rows are the file's own order, and the file's
    /// order is the arrangement the person made.
    ///
    /// A tunnel the file holds that cannot be run is **said** on the strip:
    /// a tunnel that is quietly not there is a tunnel a person looks for.
    fn load_the_stored_tunnels(&mut self) {
        let stored = self.tunnel_store.as_ref().map(|store| store.tunnels());
        let stored = match stored {
            None => return,
            Some(Ok(stored)) => stored,
            Some(Err(error)) => {
                let reason = error.to_string();
                self.note = tr!("tunnels.stored-not-read", "reason" => &reason);
                return;
            }
        };
        let bind = self.tunnel_default_bind.clone();
        for entry in stored {
            let form = crate::tunnel_form::TunnelForm::editing(&entry, &bind);
            match form.spec() {
                Ok(spec) => {
                    self.add_tunnel(spec);
                }
                Err(reason) => {
                    let reason = reason.to_string();
                    self.note = tr!(
                        "tunnels.stored-not-loaded",
                        "name" => &entry.name,
                        "reason" => &reason
                    );
                }
            }
        }
    }

    /// Says what the design did with the **tunnels'** passwords.
    ///
    /// ## Why the tunnels need their own sentence
    ///
    /// Because a tunnel's connection is opened by the **tunnels' own driver**
    /// and not by the terminal's session: the report of the session's connect
    /// says nothing about a tunnel's, and a password that was asked to be
    /// remembered and was not is the same news in either place.
    ///
    /// The same helper says it — the strip, the notice and the four catalogue
    /// rows are the session's, and a second wording would be a second rule.
    ///
    /// Answers whether it said something, so the frame that says it is drawn.
    pub fn say_tunnel_password_reports(&mut self) -> bool {
        let Some(driver) = &self.tunnel_driver else {
            return false;
        };
        let reports = driver.password_reports();
        if reports.is_empty() {
            return false;
        }
        self.say_password_reports(reports);
        true
    }

    /// Adds a tunnel to the runtime.
    ///
    /// The tunnel is **pending** when this returns: nothing is opened until
    /// somebody presses *Start*, because a tunnel that opens on its own is a
    /// tunnel nobody asked for.
    pub fn add_tunnel(&mut self, spec: emuterra_tunnels::TunnelSpec) -> bool {
        let Some(worker) = &self.tunnels else {
            return false;
        };
        worker.send(TunnelCommand::Add(spec));
        true
    }

    /// Takes what the runtime has said and refreshes the panel.
    ///
    /// Called from the frame loop, and the reason it is **not** called from
    /// the click handler: a tunnel that is starting takes a moment, and the
    /// frame that shows it is the frame after the answer — not the frame the
    /// button was pressed in.
    ///
    /// Answers whether the panel **changed**: the redraw is
    /// damage-gated, and an answer that arrives while the window sits still
    /// drew only the status clock's clip — the strip said `tunnels: 1` while the
    /// sidebar row still said *pending* with a *Start* button over a hit map
    /// that already meant *Stop*.
    pub fn refresh_tunnels(&mut self) -> bool {
        let Some(worker) = &self.tunnels else {
            return false;
        };
        let mut changed = false;
        for reply in worker.take_replies() {
            match reply {
                TunnelReply::Autostart {
                    owner,
                    bookmark,
                    started,
                    refused,
                } => {
                    // The **bookmark's** tunnels: their ids go on the pane
                    // that owns them — the pane is what stops them — and a
                    // tunnel that did not start is **said** on the strip.
                    self.say_bookmark_tunnels(owner, bookmark, started, refused);
                    changed = true;
                }
                TunnelReply::Rows(rows) => {
                    changed |= self.tunnel_panel.rows() != rows.as_slice();
                    self.tunnel_panel.refresh(rows);
                }
                TunnelReply::Traffic(all) => {
                    for (id, buckets) in all {
                        if self.tunnel_panel.traffic(id) != buckets.as_slice() {
                            self.tunnel_panel.set_traffic(id, buckets);
                            changed = true;
                        }
                    }
                }
                TunnelReply::Refused(reason) => {
                    self.note = reason;
                    changed = true;
                }
                TunnelReply::Forward { owner, id, error } => {
                    // The **session's forward**: its id goes on the pane that
                    // owns it, and a failure is said on the strip.
                    self.say_config_forward(owner, id, error);
                    changed = true;
                }
            }
        }
        // The panel's **content** may have changed under the keyboard: the
        // rows that arrive are what the arrows walk and what the ring is
        // drawn on, so the keyboard's place follows them.
        self.panel_keyboard_follow_content();
        changed
    }

    /// The panel's rows, as the person reads them.
    pub fn tunnel_rows(&self) -> Vec<String> {
        self.tunnel_panel
            .ordered()
            .iter()
            .map(|row| crate::tunnel_panel::row_text(row))
            .collect()
    }

    /// The panel's rows' **names**, in the order they are drawn.
    ///
    /// The order the person arranged is what the tunnels file keeps, and this
    /// is the order the file is written from.
    pub fn tunnel_order(&self) -> Vec<String> {
        self.tunnel_panel.names_in_order()
    }

    /// Moves a row of the panel to another place — **and writes the order
    /// back**.
    ///
    /// The **selection follows the row** (the panel's own rule), and the
    /// keyboard's place follows it too: a person who moved a row with
    /// `Alt+Down` expects the ring to be on that row afterwards, not on the
    /// row that took its place.
    ///
    /// The order is **written back** to the tunnels file: a rearrangement that
    /// is gone when the window closes is not an arrangement. A file that
    /// cannot be written says so on the strip — the rows are still moved,
    /// because the person moved them, and the strip is where the failure is
    /// said.
    pub fn move_tunnel_row(&mut self, from: usize, to: usize) -> bool {
        let name = self
            .tunnel_panel
            .ordered()
            .get(from)
            .map(|row| row.name.clone());
        if !self.tunnel_panel.move_row(from, to) {
            return false;
        }
        // The **keyboard's** place follows the row that moved.
        if let Some(selected) = self.tunnel_panel.selected() {
            self.panel_cursor.row = selected;
        }
        if let Some(name) = name {
            self.note = tr!("tunnels.moved", "name" => &name);
        }
        self.save_the_tunnel_order();
        self.request_redraw();
        true
    }

    /// Moves the focused row of the panel by `delta` rows.
    ///
    /// The row that is already at the end of the list **does not move**, and
    /// the strip says so: a key that did nothing and said nothing is a key
    /// that looks broken.
    pub(super) fn reorder_the_tunnel_row(&mut self, delta: i64) -> bool {
        let Some(row) = self.tunnel_panel.selected() else {
            return false;
        };
        let last = self.tunnel_panel.len().saturating_sub(1) as i64;
        let next = (row as i64 + delta).clamp(0, last) as usize;
        if next == row {
            self.note = tr!("tunnels.not-moved");
            return false;
        }
        self.move_tunnel_row(row, next)
    }

    /// Writes the panel's order to the tunnels file.
    ///
    /// The file holds the tunnels that **stand on their own**; a tunnel that
    /// rides a bookmark is not in it, and the file's writer ignores a name it
    /// does not hold. The order that is written is therefore the order of the
    /// rows that are in the file — the person's arrangement, and not the
    /// runtime's.
    fn save_the_tunnel_order(&mut self) {
        let Some(store) = self.tunnel_store.as_ref() else {
            return;
        };
        let names = self.tunnel_panel.names_in_order();
        if let Err(error) = store.save_order(&names) {
            self.note = tr!("tunnels.order-not-saved", "reason" => &error.to_string());
        }
    }

    // ── The rows' **reorder** with the pointer ───────────────────────
    //
    // A drag of a row to another place is the **same** act as the keyboard's
    // `Alt+Down`: the row moves and the order is written back. The pointer
    // only says **where** the row goes — the move itself is the panel's own,
    // so the two cannot say two different things about one arrangement.

    /// The **drag** starts on a row of the panel.
    ///
    /// The press **starts** the drag and decides nothing: the row is moved
    /// when the button comes up, and a press that moved a row would move it
    /// under a pointer that has not settled.
    pub(super) fn tunnel_drag_start(&mut self, row: usize) {
        self.tunnel_drag = Some(TunnelDrag {
            from: row,
            over: None,
        });
    }

    /// The **drag** follows the pointer: the row it is over is the row the
    /// row would be moved to.
    ///
    /// It answers whether the **drop target** changed, because the target is
    /// drawn and a drag that moved without changing the target still has to
    /// ask for a frame.
    pub(super) fn tunnel_drag_move(&mut self, over: Option<usize>) -> bool {
        let Some(drag) = self.tunnel_drag.as_mut() else {
            return false;
        };
        if drag.over == over {
            return false;
        }
        drag.over = over;
        true
    }

    /// The **release** of the drag: the row moves to the row it was over.
    ///
    /// A drag that ended on the row it started on moves **nothing**, and a
    /// drag that ended nowhere moves nothing either: a row that jumped to the
    /// end of the list because the pointer left the panel would be a row
    /// nobody put there.
    pub(super) fn tunnel_drag_release(&mut self) -> bool {
        let Some(drag) = self.tunnel_drag.take() else {
            return false;
        };
        let Some(over) = drag.over else {
            return false;
        };
        if over == drag.from {
            return false;
        }
        self.move_tunnel_row(drag.from, over)
    }

    /// The per-second traffic buckets the panel holds for a tunnel (the
    /// sparkline's data); empty until the first sample has arrived.
    pub fn tunnel_traffic(&self, id: emuterra_tunnels::TunnelId) -> Vec<u64> {
        self.tunnel_panel.traffic(id).to_vec()
    }

    /// Where one tunnel has got to.
    pub fn tunnel_state(
        &self,
        id: emuterra_tunnels::TunnelId,
    ) -> Option<emuterra_tunnels::TunnelState> {
        self.tunnel_panel
            .ordered()
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.state)
    }

    /// Starts or stops the tunnel of a row, by the row's place in the panel.
    ///
    /// The **row's index** and not the tunnel's id, because the index is what
    /// the hit map carries — and the panel's order is the person's, so the
    /// index and the id are the same tunnel as long as the panel has not moved
    /// a row between the click and the command.
    pub(super) fn tunnel_action(&mut self, row: usize, action: chrome::TunnelAction) {
        let Some(view) = self.tunnel_panel.ordered().get(row).copied() else {
            return;
        };
        let Some(worker) = &self.tunnels else {
            self.note = tr!("tunnels.no-driver");
            return;
        };
        match action {
            chrome::TunnelAction::Start => {
                // The **expose confirmation**: a bind outside the loopback is a
                // service on the network, and the person has to say so. The
                // rule is the tunnels crate's **own** `bind_ok`, so the panel
                // and the refusal in the manager cannot say two different
                // things about one bind.
                //
                // The tunnel is **not** started while the question is open:
                // a tunnel that went on before the answer would be the answer.
                let bind = view.bind.clone();
                if emuterra_tunnels::bind_ok(&bind, false).is_err() {
                    let sentence =
                        crate::tunnel_form::the_expose_question(&bind, self.tunnel_expose_warning)
                            .sentence;
                    let question = crate::tunnel_form::TunnelQuestion::Expose {
                        id: view.id,
                        bind,
                        sentence,
                    };
                    let modal = question.modal();
                    self.tunnel_question = Some(question);
                    // The **question** is a centred **pop-up** too: the
                    // question's own rows are what the pop-up shows while it
                    // waits.
                    self.open_modal(modal, crate::icons::dialog_icon("dialog.tunnel-action"));
                    return;
                }
                worker.send(TunnelCommand::Start(view.id, false));
            }
            chrome::TunnelAction::Stop => worker.send(TunnelCommand::Stop(view.id)),
        }
    }

    // ── The tunnels' actions ───────────────────────────────
    //
    // The **form** behind *Add a tunnel…*, the two **questions** the panel
    // asks and the **store** the new tunnels are written to. The model of the
    // panel is [`crate::tunnel_panel`]'s and the form's is
    // [`crate::tunnel_form`]'s — the window owns only the wiring.

    /// Opens the **tunnels panel** — the *Tools* side tab.
    ///
    /// The **same** function the *Tools → Port forwarding…* row and the chord
    /// `ui.tunnels_key` call, so the three cannot show different things.
    pub fn open_tunnels_panel(&mut self) {
        self.side_tab = chrome::SideTab::Tools;
        // The panel lives in the sidebar, so a **collapsed** sidebar is
        // opened: a narrow window collapses it by itself, and *Tools → Port
        // forwarding* then changed a tab nobody could see — the command looked
        // as if it did nothing.
        if self.chrome.sidebar_collapsed {
            self.toggle_sidebar();
        }
        if self.focus != Focus::Terminal {
            self.focus_terminal();
        }
        self.request_redraw();
    }

    /// Opens the **form** behind *Add a tunnel…*.
    ///
    /// The form starts with the schema's own bind (`tunnels.default_bind`),
    /// read by the caller and handed over.
    pub fn open_tunnel_form(&mut self) -> bool {
        let form = crate::tunnel_form::TunnelForm::new(&self.tunnel_default_bind);
        let modal = form.modal();
        self.tunnel_form = Some(form);
        self.tunnel_edit = None;
        self.tunnel_question = None;
        // The tunnels' form is a centred **pop-up** and not a tab. Every
        // confirm and every short form is a pop-up; only the big surfaces
        // (Settings, Files, Help, Diagnostics, Commands, About, Home) are
        // tabs.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.tunnel-form"));
        true
    }

    /// Whether the tunnels' **panel** is open — the form or a question.
    pub fn tunnel_panel_is_open(&self) -> bool {
        self.modal_purpose() == Some(crate::modal::ModalPurpose::Tunnels)
    }

    /// The question the panel is asking, if it is asking one.
    pub fn tunnel_question(&self) -> Option<&crate::tunnel_form::TunnelQuestion> {
        self.tunnel_question.as_ref()
    }

    /// The form the panel is filling in, if it is filling one in.
    pub fn tunnel_form(&self) -> Option<&crate::tunnel_form::TunnelForm> {
        self.tunnel_form.as_ref()
    }

    /// The panel's buttons — the answers the window acts on.
    ///
    /// The panel **stays open** for every answer but *Cancel*: a refused
    /// value must not throw the form away, and a question that closes the
    /// panel would throw the question's own form away with it.
    pub(super) fn tunnel_button(&mut self, button: &str, values: &[(String, String)]) {
        match button {
            crate::tunnel_form::ADD => {
                // The form takes the panel's values first: the press carries
                // them, and the form is what is written.
                if let Some(form) = self.tunnel_form.as_mut() {
                    form.apply(values);
                }
                self.add_the_tunnel();
            }
            crate::tunnel_form::CANCEL => {
                if self.return_to_tunnel_form() {
                    return;
                }
                self.close_modal();
            }
            crate::tunnel_form::DELETE_CONFIRM_KEY => {
                let question = self.tunnel_question.take();
                self.close_modal();
                if let Some(crate::tunnel_form::TunnelQuestion::Delete { id, name, .. }) = question
                {
                    self.delete_the_tunnel(id, &name);
                }
            }
            crate::tunnel_form::RESTART_CONFIRM_KEY => {
                self.tunnel_question = None;
                self.save_the_tunnel(true);
            }
            crate::tunnel_form::CONFIRM => {
                // The **expose confirmation**: the answer goes with the start,
                // and the tunnel starts **only** because the person said so.
                let question = self.tunnel_question.take();
                self.close_modal();
                if let Some(crate::tunnel_form::TunnelQuestion::Expose { id, .. }) = question {
                    self.start_the_tunnel(id, true);
                }
            }
            crate::tunnel_form::CHANGE_PORT_KEY => {
                // The **port conflict**: the port the program found is used and
                // the add is tried again.
                let question = self.tunnel_question.take();
                if let Some(crate::tunnel_form::TunnelQuestion::PortTaken { conflict }) = question {
                    // The port was free when the question was asked; another
                    // process may have taken it since, so it is probed again and a
                    // new one is chosen when it is gone.
                    let kind = self.tunnel_form.as_ref().map(|f| f.kind());
                    let port = match kind {
                        Some(kind)
                            if !crate::tunnel_form::port_is_free(
                                kind,
                                &conflict.bind,
                                conflict.free_port,
                            ) =>
                        {
                            crate::tunnel_form::a_free_port().unwrap_or(conflict.free_port)
                        }
                        _ => conflict.free_port,
                    };
                    if let Some(form) = self.tunnel_form.as_mut() {
                        form.set_port(port);
                    }
                    self.add_the_tunnel();
                    self.rebuild_tunnel_form();
                }
            }
            crate::tunnel_form::PICK_FREE_KEY => {
                // The **port conflict**, the other answer: the program looks
                // for a free port itself.
                let question = self.tunnel_question.take();
                if let Some(crate::tunnel_form::TunnelQuestion::PortTaken { .. }) = question {
                    if let Some(port) = crate::tunnel_form::a_free_port() {
                        if let Some(form) = self.tunnel_form.as_mut() {
                            form.set_port(port);
                        }
                    }
                    self.add_the_tunnel();
                    self.rebuild_tunnel_form();
                }
            }
            _ => {}
        }
    }

    /// Puts the filled form back in place of a question its *Add* or *Save*
    /// asked. `false` when the open panel is not such a question.
    pub(super) fn return_to_tunnel_form(&mut self) -> bool {
        use crate::tunnel_form::TunnelQuestion;
        if !matches!(
            self.tunnel_question,
            Some(TunnelQuestion::PortTaken { .. } | TunnelQuestion::Restart { .. })
        ) {
            return false;
        }
        let Some(modal) = self.tunnel_form.as_ref().map(|form| form.modal()) else {
            return false;
        };
        self.tunnel_question = None;
        self.open_modal(modal, crate::icons::dialog_icon("dialog.tunnel-form"));
        true
    }

    /// Rebuilds the form's panel around the form's **own** values.
    ///
    /// The panel is rebuilt from the form and not the other way round: the
    /// form is what the answer changed (the port is another one), and a panel
    /// that was rebuilt from itself would put the **old** port back.
    pub(super) fn rebuild_tunnel_form(&mut self) {
        let Some(form) = self.tunnel_form.as_ref() else {
            return;
        };
        let modal = form.modal();
        self.replace_modal(modal);
    }

    /// Rebuilds the form's panel around what the person has typed.
    ///
    /// The **kind** is live: choosing `-D` takes the target's rows away, and a
    /// form that showed them would be a form with two fields that do nothing.
    pub(super) fn refresh_tunnel_form(&mut self) {
        // A **question** is not the form: the panel on the screen is the
        // question's, and the form waits behind it.
        if !self.tunnel_panel_is_open() || self.tunnel_question.is_some() {
            return;
        }
        let Some(values) = self.modal.as_ref().map(crate::modal::Modal::submit) else {
            return;
        };
        let before = self
            .tunnel_form
            .as_ref()
            .map(crate::tunnel_form::TunnelForm::kind);
        if let Some(form) = self.tunnel_form.as_mut() {
            form.apply(&values);
        }
        if let (Some(modal), Some(form)) = (self.modal.as_mut(), self.tunnel_form.as_ref()) {
            form.apply_status(modal);
        }
        let after = self
            .tunnel_form
            .as_ref()
            .map(crate::tunnel_form::TunnelForm::kind);
        if before == after {
            // The kind did not change: the fields keep their text and their
            // caret, and a panel that rebuilt itself around the caret would
            // put the caret at the beginning of the field on every keystroke.
            return;
        }
        let modal = self
            .tunnel_form
            .as_ref()
            .map(crate::tunnel_form::TunnelForm::modal);
        if let Some(modal) = modal {
            self.replace_modal(modal);
        }
    }

    /// Adds the tunnel the form describes.
    ///
    /// The order is the rule: the values are checked, the **port conflict** is
    /// asked, the tunnel is **written** and only then is it **added** to the
    /// runtime. A tunnel that is written and cannot start is a file entry
    /// nobody asked for.
    pub(super) fn add_the_tunnel(&mut self) {
        self.save_the_tunnel(false);
    }

    /// *Add* and *Save*: the form's tunnel is checked, asked about, written and
    /// then handed to the runtime — a new one is **added**, an edited one
    /// **replaces** the old (a running one is restarted, after the person has
    /// confirmed `restart_confirmed`).
    pub(super) fn save_the_tunnel(&mut self, restart_confirmed: bool) {
        let Some(form) = self.tunnel_form.as_ref() else {
            return;
        };
        let spec = match form.spec() {
            Ok(spec) => spec,
            Err(reason) => {
                self.note = tr!("tunnels.not-added", "reason" => &reason.to_string());
                return;
            }
        };
        let edit = self.tunnel_edit.clone();
        // An **unchanged** listener of an edited tunnel is not a conflict with
        // itself: the port the tunnel holds now is the tunnel's own.
        let own_listener = edit
            .as_ref()
            .is_some_and(|e| e.kind == spec.kind && e.bind == spec.bind && e.port == spec.port);
        // The **port conflict** is asked **before** the tunnel is written: a
        // tunnel whose port is taken cannot start, and a person who is asked
        // after the file was written has to undo the writing by hand.
        if !own_listener {
            if let Some(conflict) =
                crate::tunnel_form::the_conflict(spec.kind, &spec.bind, spec.port)
            {
                let question = crate::tunnel_form::TunnelQuestion::PortTaken { conflict };
                let modal = question.modal();
                self.tunnel_question = Some(question);
                // The **port conflict** is a centred **pop-up** too — the same
                // rule as the expose question.
                self.open_modal(modal, crate::icons::dialog_icon("dialog.tunnel-save"));
                return;
            }
        }
        // A **running** tunnel is restarted by a save: that is asked first.
        if let Some(e) = edit.as_ref().filter(|e| e.running && !restart_confirmed) {
            let question = crate::tunnel_form::TunnelQuestion::Restart {
                name: e.name.clone(),
            };
            let modal = question.modal();
            self.tunnel_question = Some(question);
            self.open_modal(modal, crate::icons::dialog_icon("dialog.tunnel-save"));
            return;
        }
        let stored = match form.stored() {
            Ok(stored) => stored,
            Err(reason) => {
                self.note = tr!("tunnels.not-added", "reason" => &reason.to_string());
                return;
            }
        };
        let Some(store) = self.tunnel_store.as_ref() else {
            self.note = tr!("tunnels.no-store");
            return;
        };
        if let Some(e) = edit.as_ref() {
            // A **rename** must not land on another tunnel's name, and the old
            // entry goes: the same two store calls `emt tunnel rm` and
            // `emt tunnel add` make.
            if e.name != spec.name {
                if store.tunnel(&spec.name).ok().flatten().is_some() {
                    self.note = tr!("tunnels.name-taken", "name" => &spec.name);
                    return;
                }
                if let Err(error) = store.remove_tunnel(&e.name) {
                    self.note = tr!("tunnels.not-added", "reason" => &error.to_string());
                    return;
                }
            }
        }
        if let Err(error) = store.save_tunnel(stored) {
            self.note = tr!("tunnels.not-added", "reason" => &error.to_string());
            return;
        }
        let name = spec.name.clone();
        match edit {
            Some(e) => {
                if let Some(worker) = &self.tunnels {
                    worker.send(TunnelCommand::Replace {
                        old: e.id,
                        spec,
                        restart: e.running,
                    });
                }
                self.note = tr!("tunnels.saved", "name" => &name);
            }
            None => {
                self.add_tunnel(spec);
                self.note = tr!("tunnels.added", "name" => &name);
            }
        }
        self.tunnel_form = None;
        self.tunnel_edit = None;
        self.tunnel_question = None;
        self.close_modal();
    }

    /// *Edit…* on a tunnel row: the add form, prefilled from the **stored**
    /// entry (the one `emt tunnel add` wrote). A tunnel that is not in the
    /// tunnels file — one that rides a bookmark — is refused with the reason.
    pub fn open_tunnel_edit(&mut self, row: usize) -> bool {
        let Some(view) = self.tunnel_panel.ordered().get(row).copied().cloned() else {
            return false;
        };
        let stored = self
            .tunnel_store
            .as_ref()
            .and_then(|store| store.tunnel(&view.name).ok().flatten());
        let Some(stored) = stored else {
            self.note = tr!("tunnels.not-stored", "name" => &view.name);
            return false;
        };
        let form = crate::tunnel_form::TunnelForm::editing(&stored, &self.tunnel_default_bind);
        let modal = form.modal();
        self.tunnel_form = Some(form);
        self.tunnel_edit = Some(TunnelEdit {
            id: view.id,
            name: view.name.clone(),
            bind: view.bind.clone(),
            port: view.port,
            kind: view.kind,
            running: view.state == emuterra_tunnels::TunnelState::Running,
        });
        self.tunnel_question = None;
        self.open_modal(modal, crate::icons::dialog_icon("dialog.tunnel-edit"));
        true
    }

    /// *Delete…* on a tunnel row: removes it and offers Undo for eight seconds.
    pub fn ask_delete_tunnel(&mut self, row: usize) -> bool {
        let Some(view) = self.tunnel_panel.ordered().get(row).copied().cloned() else {
            return false;
        };
        let Some(stored) = self
            .tunnel_store
            .as_ref()
            .and_then(|store| store.tunnel(&view.name).ok().flatten())
        else {
            self.note = tr!("tunnels.not-stored", "name" => &view.name);
            return false;
        };
        let Some(store) = self.tunnel_store.as_ref() else {
            self.note = tr!("tunnels.no-store");
            return false;
        };
        if let Err(error) = store.remove_tunnel(&view.name) {
            self.note = tr!("tunnels.not-added", "reason" => &error.to_string());
            return false;
        }
        let mut runtime =
            emuterra_tunnels::TunnelSpec::new(view.name.clone(), view.kind, view.session.clone())
                .with_bind(view.bind.clone())
                .with_port(view.port)
                .with_autostart(view.autostart)
                .with_exit_on_failure(view.exit_on_failure)
                .with_gateway_ports(view.gateway_ports);
        if let (Some(host), Some(port)) = (view.target_host.clone(), view.target_port) {
            runtime = runtime.with_target(host, port);
        }
        if let Some(worker) = &self.tunnels {
            worker.send(TunnelCommand::Remove(view.id));
        }
        self.tunnel_question = None;
        self.offer_undo_delete(super::UndoDelete::Tunnel { stored, runtime }, &view.name);
        true
    }

    /// The delete itself: the entry leaves the file (the store call
    /// `emt tunnel rm` makes) and the runtime stops and forgets the tunnel.
    pub(super) fn delete_the_tunnel(&mut self, id: emuterra_tunnels::TunnelId, name: &str) {
        let Some(store) = self.tunnel_store.as_ref() else {
            self.note = tr!("tunnels.no-store");
            return;
        };
        if let Err(error) = store.remove_tunnel(name) {
            self.note = tr!("tunnels.not-added", "reason" => &error.to_string());
            return;
        }
        if let Some(worker) = &self.tunnels {
            worker.send(TunnelCommand::Remove(id));
        }
        self.note = tr!("tunnels.deleted", "name" => name);
    }

    /// Starts a tunnel — with the person's answer about the bind.
    pub(super) fn start_the_tunnel(&mut self, id: emuterra_tunnels::TunnelId, confirmed: bool) {
        let Some(worker) = &self.tunnels else {
            self.note = tr!("tunnels.no-driver");
            return;
        };
        worker.send(TunnelCommand::Start(id, confirmed));
    }

    // ── The **bookmark's** tunnels ───────────────
    //
    // A bookmark may carry **tunnels** of its own, and the ones marked to
    // start with the session start with it: they are the session's, and the
    // pane is what stops them — the same rule the session's forwards keep.

    /// Raises the **tunnels of a bookmark** with the session they belong to.
    ///
    /// The `owner` is the pane the session belongs to: the tunnels are
    /// **the session's**, and a tunnel that outlived the session that asked
    /// for it would be a service nobody owns.
    pub fn autostart_bookmark_tunnels(
        &mut self,
        bookmark: &emuterra_session::bookmarks::Bookmark,
        owner: u64,
    ) -> bool {
        let Some(worker) = self.tunnels.as_ref() else {
            self.note = tr!("tunnels.no-driver");
            return false;
        };
        worker.send(TunnelCommand::Autostart {
            bookmark: Box::new(bookmark.clone()),
            owner,
        });
        true
    }

    /// The **bookmark's** tunnels, when the session they belong to opens.
    ///
    /// The name is the session's own name — the one the connect was made
    /// with — and the bookmark is looked up in the **bookmarks file**: the
    /// tree is a drawing, and a session may be opened by a name that is not
    /// in it.
    pub fn start_bookmark_tunnels(&mut self, name: &str, owner: u64) -> bool {
        let Some(bookmark) = self.the_bookmark_of(name) else {
            return false;
        };
        if bookmark.tunnels.is_empty() {
            return false;
        }
        self.autostart_bookmark_tunnels(&bookmark, owner)
    }

    /// The **bookmark's** tunnels, when the session they belong to opens.
    ///
    /// The **pane** is the session's own: the tunnels are the session's, and
    /// the pane is what stops them. The pane is found by the **name** the
    /// session was opened with — the same name the bookmark is looked up by,
    /// so the two cannot be about different sessions.
    pub(super) fn start_the_bookmarks_tunnels(&mut self, name: &str) -> bool {
        let Some(pane) = self.pane_of_the_session(name) else {
            return false;
        };
        self.start_bookmark_tunnels(name, pane.id.0)
    }

    /// The **pane** a session's name belongs to.
    ///
    /// The pane's own **target** is the session's name — the pane dials the
    /// target the connect was made with — so the pane is found by the name
    /// and not by its place in the list: a pane's place is not a fact.
    fn pane_of_the_session(&self, name: &str) -> Option<&crate::app::Pane> {
        self.panes.iter().find(|pane| {
            pane.target
                .as_ref()
                .is_some_and(|target| target.name == name)
        })
    }

    /// The **bookmark** a session's name stands for, when it is one.
    ///
    /// The file is asked and not the tree: a session is opened by a **name**,
    /// and the name may be the bookmark's own or its **alias** — the tree
    /// draws one of them and the other is the name the session was opened
    /// with.
    fn the_bookmark_of(&self, name: &str) -> Option<emuterra_session::bookmarks::Bookmark> {
        let source = self.host_source.as_ref()?;
        let settings = source
            .settings_path
            .clone()
            .unwrap_or_else(|| source.bookmarks.with_file_name("settings.toml"));
        let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
            source.bookmarks.clone(),
            settings,
        );
        let bookmarks = store.load().ok()?;
        bookmarks
            .into_iter()
            .find(|bookmark| bookmark.name == name || bookmark.alias.as_deref() == Some(name))
    }

    /// What the runtime said about the **bookmark's** tunnels.
    ///
    /// The tunnels that were raised go on the **pane** that owns them — the
    /// pane is what stops them — and a tunnel that was **not** raised is said
    /// on the strip: a tunnel that did not start and said nothing is a
    /// tunnel nobody can fix.
    ///
    /// The tunnels that **were** raised are said as well, with the bookmark's
    /// name: the success is a fact the person asked for (the tunnels of a
    /// bookmark start with its session), and a fact that is never said is a
    /// fact nobody knows — the strip's row for the bookmark's tunnels is a
    /// list of names, and it does not say that they are up.
    ///
    /// The **order** of the two sentences is a decision: the refusal is the
    /// more urgent news, so it is said **last** and is the sentence that is
    /// left on the strip.
    pub(super) fn say_bookmark_tunnels(
        &mut self,
        owner: u64,
        bookmark: String,
        started: Vec<emuterra_tunnels::TunnelId>,
        refused: Vec<(String, String)>,
    ) {
        let known = self.panes.iter().any(|pane| pane.id.0 == owner);
        if !started.is_empty() && known {
            self.note = tr!("tunnels.autostart-started", "name" => &bookmark);
        }
        for (name, reason) in &refused {
            self.note = tr!("tunnels.autostart-failed", "name" => name, "reason" => reason);
        }
        if started.is_empty() {
            return;
        }
        if !known {
            // The pane is gone and the tunnels outlived it: they stop.
            if let Some(worker) = self.tunnels.as_ref() {
                for id in started {
                    worker.send(TunnelCommand::Remove(id));
                }
            }
            return;
        }
        self.bookmark_tunnels
            .entry(owner)
            .or_default()
            .extend(started);
    }

    /// Stops the **bookmark's** tunnels of a session that ended.
    ///
    /// They are the session's, and a session that is gone takes them with it.
    pub(super) fn stop_bookmark_tunnels(&mut self, pane: crate::pane_tree::PaneId) {
        let ids = self.bookmark_tunnels.remove(&pane.0).unwrap_or_default();
        if ids.is_empty() {
            return;
        }
        let Some(worker) = self.tunnels.as_ref() else {
            return;
        };
        for id in ids {
            // **Remove** stops the tunnel first (the listener closes), so the
            // tunnel is gone from the panel as well as from the network.
            worker.send(TunnelCommand::Remove(id));
        }
    }
}

#[cfg(test)]
mod replace_tests {
    use super::*;
    use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
    use emuterra_core::tunnels::TunnelFailure;
    use emuterra_tunnels::{BoxFuture, TunnelKind, TunnelSpec};

    struct Quiet;

    impl TunnelDriver for Quiet {
        fn start(
            self: std::sync::Arc<Self>,
            _id: emuterra_tunnels::TunnelId,
            _spec: TunnelSpec,
            _report: Reporter,
        ) -> BoxFuture<'static, Result<(), TunnelFailure>> {
            Box::pin(async { Ok(()) })
        }

        fn stop(self: std::sync::Arc<Self>, _id: emuterra_tunnels::TunnelId) {}
    }

    fn runtime() -> emuterra_core::TunnelRuntime {
        emuterra_core::TunnelRuntime::new(
            &emuterra_session::Settings::default(),
            std::sync::Arc::new(Quiet),
            std::sync::Arc::new(emuterra_core::SystemClock),
        )
    }

    fn spec(name: &str, port: u16) -> TunnelSpec {
        TunnelSpec::new(name, TunnelKind::Local, "web-1")
            .with_port(port)
            .with_target("127.0.0.1", 5432)
    }

    fn names(tunnels: &emuterra_core::TunnelRuntime) -> Vec<String> {
        let mut names: Vec<String> = tunnels.snapshot().into_iter().map(|v| v.name).collect();
        names.sort();
        names
    }

    /// A replacement that is rejected must not delete the old tunnel.
    #[tokio::test]
    async fn a_rejected_replacement_keeps_the_old_tunnel() {
        let mut tunnels = runtime();
        let old = tunnels.add(spec("a", 8001)).expect("a");
        tunnels.add(spec("b", 8002)).expect("b");
        let result = replace_tunnel(&mut tunnels, old, spec("b", 8002), false).await;
        assert!(result.is_err(), "the duplicate is reported");
        assert_eq!(names(&tunnels), vec!["a", "b"]);
    }

    #[tokio::test]
    async fn an_accepted_replacement_swaps_the_tunnel() {
        let mut tunnels = runtime();
        let old = tunnels.add(spec("a", 8001)).expect("a");
        replace_tunnel(&mut tunnels, old, spec("c", 8003), false)
            .await
            .expect("replaced");
        assert_eq!(names(&tunnels), vec!["c"]);
    }

    #[tokio::test]
    async fn the_same_tunnel_can_be_replaced_by_itself() {
        let mut tunnels = runtime();
        let old = tunnels.add(spec("a", 8001)).expect("a");
        replace_tunnel(&mut tunnels, old, spec("a", 8001), false)
            .await
            .expect("replaced");
        assert_eq!(names(&tunnels), vec!["a"]);
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    /// A command a full queue refuses is reported to the window.
    #[test]
    fn a_full_command_queue_tells_the_window() {
        let (commands, _inbox) = tokio::sync::mpsc::channel::<TunnelCommand>(1);
        let (_outbox, replies) = std::sync::mpsc::channel::<TunnelReply>();
        let worker = TunnelWorker {
            commands: Some(commands),
            replies,
            handle: None,
            refused: std::sync::atomic::AtomicUsize::new(0),
        };
        worker.send(TunnelCommand::Stop(emuterra_tunnels::TunnelId(1)));
        assert!(worker.take_replies().is_empty(), "the first one fits");
        worker.send(TunnelCommand::Stop(emuterra_tunnels::TunnelId(2)));
        worker.send(TunnelCommand::Stop(emuterra_tunnels::TunnelId(3)));
        let replies = worker.take_replies();
        assert!(
            matches!(replies.as_slice(), [TunnelReply::Refused(text)] if !text.is_empty()),
            "one refusal for the dropped commands"
        );
        assert!(worker.take_replies().is_empty(), "and it is said once");
    }
}
