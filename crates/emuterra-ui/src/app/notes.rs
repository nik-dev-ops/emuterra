use super::*;

/// The longest failure sentence the status strip shows whole; a longer one is
/// replaced by its short form (the whole text stays in the tab and a notice).
pub(super) const STATUS_NOTE_LIMIT: usize = 90;

/// A connect failure's reason as the status strip can hold it: a
/// known refusal in a few words, anything else its first clause, cut.
pub(super) fn short_failure_reason(reason: &str) -> String {
    let lower = reason.to_lowercase();
    if lower.contains("host key") && lower.contains("changed") {
        return tr!("status.reason-host-key-changed");
    }
    if lower.contains("host key") {
        return tr!("status.reason-host-key");
    }
    let first = reason
        .lines()
        .next()
        .unwrap_or(reason)
        .split(": ")
        .next()
        .unwrap_or(reason)
        .trim();
    const LIMIT: usize = 48;
    if first.chars().count() <= LIMIT {
        first.to_string()
    } else {
        let cut: String = first.chars().take(LIMIT - 1).collect();
        format!("{cut}…")
    }
}

/// How long a note nobody gave a lifetime stays on the status strip.
pub const NOTE_FADE: std::time::Duration = std::time::Duration::from_secs(8);

/// What the bottom bar shows of `note`, given a note that expires at `deadline`, at `now`.
///
/// ## Why the expiry is a **value** and not a field that is cleared by a timer
///
/// Because there is no timer: the window asks this question once per frame, and a question that
/// is answered by reading two numbers is a question a test can ask with two numbers. The first
/// version kept the deadline in the same field as the text and cleared it from a `tick`, which
/// made "the note is gone" a thing that happened only while the window was running — so nothing
/// without a display server could see it, which is where this is
/// proved.
///
/// ## The text is compared too, and that is the whole trick
///
/// `transient` carries **the text the deadline belongs to**. A note that has since been
/// replaced by another one — "connecting to 198.51.100.47 …", which has no expiry — must show,
/// and a deadline for text that is no longer on the bar must not hide what replaced it. A
/// deadline with no text to go with it would hide the second message the moment the first one
/// expired, which is a fault nobody would find by reading the code.
pub fn shown_note_at<'a>(
    note: &'a str,
    transient: Option<(&str, std::time::Instant)>,
    now: std::time::Instant,
) -> &'a str {
    match transient {
        Some((text, deadline)) if text == note && now >= deadline => "",
        _ => note,
    }
}

/// The **status strip's** opening note — the faults first, then the offer,
/// then the first-run steps, then the font fallbacks.
///
/// ## Why the order
///
/// A **fault** is first, because it is the one a person has to act on: a
/// definition that cannot be used, or a shell this machine does not have, is a
/// fault nobody can see anywhere else. The one-time **offer** is next, because
/// it is the one that has to be acted on once. The **first-run steps** are next
/// again, because they are on the Home tab and the window opens on the local
/// shell — so the strip is where a person learns that there is something to go
/// and do. The **font fallbacks** are last, because they are there for ever and
/// a person reads them when they look.
///
/// ## Why there is a **list** of faults and not one
///
/// Because there is more than one: the syntax definition that cannot be
/// compiled and the shell that is not a program on this machine are two
/// different faults, and a signature that took one of them would have had to
/// pick a winner in every caller. Two callers that each picked a different
/// winner were two callers that each dropped a fault nobody was told about.
///
/// The separator goes **between** the parts only: a note that ended in `" · "`
/// would be a note with a dangling separator.
///
/// ## Why it is **one** function
///
/// Because two binaries open a window — `emuterra-gui` and the `shell`
/// example — and the gallery picture comes from the example. Two places that
/// composed the sentence separately were two places that could leave out the
/// fault, and a fault that is left out is a fault nobody is told about.
pub fn opening_note(
    faults: &[&str],
    offer: Option<&str>,
    onboarding: Option<&str>,
    font_notes: &[String],
) -> String {
    let mut parts: Vec<String> = Vec::new();
    for fault in faults {
        parts.push((*fault).to_string());
    }
    if let Some(offer) = offer {
        parts.push(offer.to_string());
    }
    if let Some(onboarding) = onboarding {
        parts.push(onboarding.to_string());
    }
    parts.extend(font_notes.iter().cloned());
    parts.join(" · ")
}

/// The sentence that says the **first-run steps** are waiting on the Home tab.
///
/// ## Why the strip says it
///
/// Because the window opens on the **local shell**, and the steps are on the
/// Home tab — so a person who never clicks the Home tab would never find them,
/// and a first run that nobody sees is not a first run. The strip is where the
/// window says the things a person has to know once.
///
/// The sentence is the catalogue's (`status.onboarding`), so it is read in the
/// language the window is in.
pub fn onboarding_note() -> String {
    tr!("status.onboarding")
}

/// The sentence the status strip carries when the **presets** cannot be reached.
///
/// ## Why a function and not four literals
///
/// Because the sentence is said in **four** places — the two panels that open a
/// preset form and the two that submit one — and four copies of a sentence are
/// four sentences that drift. It is also the sentence a **person** reads: the
/// window owns no file of its own, so "the window was not told where the
/// bookmarks file is" is the whole of the diagnosis, and saying it **once**
/// means it is said the same way every time — in the language the window is in,
/// because the sentence is the catalogue's.
///
/// ## Why the two submissions said nothing
///
/// Because they returned: the panel was open, the person pressed *Save*, and
/// the window did nothing at all and said nothing — the one failure a person
/// cannot act on. The sentence is the fix, and it is the same sentence the
/// two panels already carried.
pub fn preset_paths_missing_note() -> String {
    tr!("status.preset-paths-missing")
}
impl TerminalApp {
    // --- the SSH config diagnostics ------------------------

    /// The note the status strip carries at start-up, or `None` when the
    /// config has no problems.
    ///
    /// A clean config is **not** news, and a note that appears every time it is
    /// right is a note nobody reads.
    pub(super) fn diagnostics_note(&self, ssh_config: &std::path::Path) -> Option<String> {
        let report = emuterra_session::config_report::collect(ssh_config);
        crate::diagnostics_page::start_up_note(report.problem_count())
    }
}
impl TerminalApp {
    /// What the status strip is saying that is not the session's name: the connection
    /// in flight, or the last one that failed.
    ///
    /// Public because "the window cannot open sessions" is an **answer**, and a caller
    /// has to be able to ask for it rather than infer it from silence.
    ///
    /// ## The **fault** comes first
    ///
    /// The refused binding is a fault the person has to act on — their file named
    /// a value the schema does not accept — and a fault is **before** anything
    /// else, exactly as [`opening_note`] puts it. So when there is one it is
    /// the first thing on the strip.
    pub fn note(&self) -> &str {
        match &self.binding_fault {
            Some(fault) => fault,
            None => &self.note,
        }
    }
}
impl TerminalApp {
    /// The SFTP pane's **sentence** — what the pane has to say.
    ///
    /// The empty string when there is no pane at all: the pane that is not
    /// there has nothing to say, and a sentence about a missing pane would be
    /// about the window and not about the browser.
    pub fn sftp_note(&self) -> String {
        self.sftp
            .as_ref()
            .map(|pane| pane.note())
            .unwrap_or_default()
    }
}
impl TerminalApp {
    /// A **serial device** that went away: the pane says so and offers the
    /// reconnect (QA5C).
    ///
    /// ## Why the pane says it and not only the strip
    ///
    /// Because the strip is **one line at the bottom of the window** and the
    /// pane is where the person is looking: a device that is gone and a
    /// status bar that says so is a fact a person has to notice, and the
    /// notice belongs where the device's own output is.
    ///
    /// ## Why it is written **once**
    ///
    /// Because the sentence is written into the pane's **grid** — the device's
    /// own scrollback — and a pane that wrote it every frame would fill its
    /// scrollback with the sentence. [`Pane::serial_gone`] is the flag that
    /// says "the pane has already said it".
    ///
    /// ## Why a device that came **back** is said too
    ///
    /// Because `serial.auto_reconnect` opens the port again by itself, and a
    /// pane that still said "the device is gone" while the device was back
    /// would be lying — and would still be offering a reconnect that is not
    /// needed.
    pub(super) fn note_serial_devices(&mut self) -> bool {
        let mut changed = false;
        let mut note: Option<String> = None;
        for index in 0..self.panes.len() {
            let Some(pane) = self.panes.get(index) else {
                continue;
            };
            let Some(status) = pane.session.serial_status() else {
                continue;
            };
            if status.connected {
                if !pane.serial_gone {
                    continue;
                }
                // The device is **back**: the pane says so, the button goes
                // away, and the dot on the strip is green again.
                let port = status.port.clone();
                if let Some(pane) = self.panes.get_mut(index) {
                    pane.serial_gone = false;
                    pane.retry_button = None;
                    pane.tab.connected = true;
                    let sentence = format!(
                        "\r\n  {}\r\n",
                        tr!("serial.device-back", "port" => port.as_str())
                    );
                    pane.session.terminal_mut().advance(sentence.as_bytes());
                }
                note = Some(tr!("serial.device-back-note", "port" => port.as_str()).to_string());
                changed = true;
                continue;
            }
            if pane.serial_gone {
                continue;
            }
            // The device is **gone**: the pane says so and offers the reconnect.
            let headline = match status.reason.as_deref() {
                Some(reason) => tr!(
                    "serial.disconnected-reason",
                    "port" => status.port.as_str(),
                    "reason" => reason
                ),
                None => tr!("serial.disconnected", "port" => status.port.as_str()),
            };
            let headline = headline.to_string();
            let style = PaneButtonStyle::of(&self.chrome, false);
            if let Some(pane) = self.panes.get_mut(index) {
                pane.serial_gone = true;
                pane.tab.connected = false;
                let mut button = Self::write_dead_pane(
                    &mut pane.session,
                    headline.clone(),
                    tr!("session.reconnect-button"),
                    style,
                );
                if let Some(button) = button.as_mut() {
                    // The grid holds the **device's own** output, so the
                    // sentence is not re-wrapped when the pane changes size.
                    button.source = None;
                }
                pane.retry_button = button;
            }
            note = Some(headline);
            changed = true;
        }
        if let Some(note) = note {
            self.say_event(note);
        }
        if changed {
            self.request_redraw();
        }
        changed
    }
}
impl TerminalApp {
    /// A change of the shape: the file is **due**.
    ///
    /// **Debounced**: the write happens after the quiet time, so ten cuts in a
    /// second are **one** write and not ten — and a `kill -9` a moment after a
    /// cut still finds the cut in the file.
    pub fn note_layout_change(&mut self) {
        self.layout_debounce.changed();
    }
}
impl TerminalApp {
    /// Shows the tab at `index`, as a click on the strip's tab does.
    ///
    /// ## Why this is a method and not a field write
    ///
    /// The tab strip's click handler and the **tab cycle** are the same operation —
    /// *show this tab* — and a field write in two places is two places to keep in
    /// step. This is the one door both go through.
    ///
    /// **Out of range does nothing**, which is what the click's guard does: a tab
    /// index that names no tab is a hit map that disagrees with the tab list, and the
    /// honest answer to that is not to move. Shows tab `index` and gives the keyboard
    /// back when the **page** is no longer the tab showing.
    ///
    /// The doors that write `active_tab` **directly** — a new session, a pane that
    /// arrives from another window, a restored layout choosing its start tab — call
    /// this, because [`Self::select_tab`] is not their path and a window whose
    /// `focus` still said *Settings* while a session was showing would be lying about
    /// the one thing a stuck keyboard is diagnosed with.
    pub(super) fn note_active_tab(&mut self, index: usize) {
        if let Some(session_index) =
            crate::tabs::tab_at(self.home_tab(), self.tabs.len(), self.pages(), index)
                .and_then(|kind| kind.session())
        {
            if let Some(tab) = self.tabs.get_mut(session_index) {
                tab.attention = false;
            }
        }
        self.active_tab = index;
        // The **page** gives the keyboard back when its tab is not the one
        // showing — the same rule the strip's click keeps, and the same rule
        // for **every** page.
        if self.focus.is_a_page() && !self.the_focused_page_is_showing() {
            self.focus = Focus::Terminal;
        }
    }
}
impl TerminalApp {
    /// The status note the window opens with.
    ///
    /// For the **font fallbacks** (`fonts.rs` builds one sentence per role that
    /// could not be honoured) and anything else the user should see without
    /// waiting for an event. The note is the status strip's own line, and a
    /// fallback printed to stderr instead is a line that scrolls away before
    /// anybody reads it — which is exactly how `terminal.font_family` stayed
    /// unread through M1 without anyone noticing.
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        let note = note.into();
        // The **whole** opening sentence is kept: the strip says it in one
        // line, and the details panel holds it in full — a keychain notice
        // names a path, and a path cut in half is not a path.
        self.remember_event(note.clone());
        self.opening_note = Some(note.clone());
        self.note = note;
        self
    }

    /// How long a transient note stays on the bottom bar — `ui.note_ms`.
    ///
    /// Handed over rather than read, for the reason every other value is, and because a `0`
    /// here is a **real answer** — a note that does not expire — rather than "unset".
    pub fn with_note_ms(mut self, ms: u64) -> Self {
        self.note_ms = ms;
        self
    }
}
impl TerminalApp {
    /// Put the blink's clock back to `at`, as a keystroke does.
    ///
    /// It moves the clock and **nothing else**: it does not also record the lit
    /// state. That separation is the point — a keystroke arriving while the caret
    /// is in its dark run makes it lit, and that *is* a change somebody has to
    /// redraw for. A `note_input_at` that quietly recorded the new state would
    /// swallow it, and the caret would stay dark until the next edge.
    ///
    /// Public because a test cannot make a second elapse in real time, and the
    /// rule — "lit for a whole period after every keystroke" — is only checkable
    /// if the clock can be moved.
    pub fn note_input_at(&mut self, at: std::time::Instant) {
        self.last_input = at;
    }
}
impl TerminalApp {
    /// **No sentence is lost to the strip's ellipsis**: the strip is one
    /// line and cuts what does not fit, so a note longer than the strip's
    /// summary is **kept whole** in the status details (with its *Copy*
    /// action) the moment it is said — whichever of the hundreds of
    /// producers said it, with or without `say_event`.
    pub(crate) fn keep_long_note(&mut self) {
        let long = self.note.chars().count() > crate::status_details::STRIP_LIMIT;
        if !long || self.note == self.note_kept {
            return;
        }
        self.note_kept = self.note.clone();
        let kept = self
            .status_log
            .notes()
            .iter()
            .any(|n| n.text.contains(self.note.trim()));
        if !kept {
            self.remember_event(self.note.clone());
        }
    }

    /// **A failed transfer row's reason is never lost to the row's
    /// ellipsis**: the queue row is one line and cuts what does not fit, so
    /// the whole reason of every failed row is kept in the status details
    /// (with *Copy*) the first time the window sees it.
    pub(crate) fn keep_failed_rows(&mut self) {
        let Some(files) = self.files.as_ref() else {
            return;
        };
        let failed: Vec<String> = files
            .queue
            .rows()
            .iter()
            .filter(|row| row.state == crate::transfer_queue::QueueState::Failed)
            .filter_map(|row| {
                let why = row.note.as_deref().filter(|n| !n.trim().is_empty())?;
                Some(match &row.host {
                    Some(host) => format!("{host}: {} — {why}", row.name),
                    None => format!("{} — {why}", row.name),
                })
            })
            .collect();
        for text in failed {
            let kept = self.status_log.notes().iter().any(|n| n.text == text);
            if !kept {
                self.remember_event(text);
            }
        }
    }

    /// When the current note goes away by itself, if it does.
    ///
    /// `None` for a note a person needs until the next event, for `ui.note_ms = 0`, and for a
    /// deadline left over from text that has since been replaced — all three are "nothing here
    /// expires", and a caller cannot tell them apart, which is deliberate: the three behave
    /// the same way.
    pub fn note_deadline(&self) -> Option<std::time::Instant> {
        match &self.note_expiry {
            Some((text, at)) if text == &self.note => Some(*at),
            _ => None,
        }
    }

    /// What the bottom bar shows of the note **right now**.
    ///
    /// [`Self::note`] is what was said; this is what is still true to show. The bar draws
    /// this one, so an expired note leaves the bar without anything having to remember to
    /// clear it.
    pub fn shown_note(&self) -> &str {
        let transient = self
            .note_expiry
            .as_ref()
            .map(|(text, at)| (text.as_str(), *at));
        let now = std::time::Instant::now();
        let shown = shown_note_at(&self.note, transient, now);
        if shown.is_empty() || self.note_ms == 0 || !self.pending_titles.is_empty() {
            return shown;
        }
        let mut seen = self.note_seen.borrow_mut();
        match seen.as_ref() {
            Some((text, at)) if text == shown => {
                if now.duration_since(*at) >= NOTE_FADE {
                    return "";
                }
            }
            _ => *seen = Some((shown.to_string(), now)),
        }
        shown
    }
}
impl TerminalApp {
    /// **Records which part of the window a click focused** — the zoom's target.
    ///
    /// So every click passes here, and the classifier is the pure
    /// [`crate::mouse::zoom_target`] over the frame's own layout: the **terminal band** is
    /// the terminal (when nothing covers it), and every other place — the menu bar, the
    /// toolbar, the quick-connect row, the tab bar, the sidebar and its tree, the status
    /// strip — is the interface.
    ///
    /// A **panel, a menu or the bar's drop-down** is the interface wherever it is: it owns
    /// the click (the pointer is trapped by it), so a click inside a dialog over the grid is
    /// an interface click and not a terminal one.
    pub(super) fn note_click_target(&mut self, at: (f32, f32)) {
        self.zoom_focus =
            if self.modal.is_some() || self.context.is_some() || self.menu_bar.is_some() {
                crate::mouse::ZoomTarget::Chrome
            } else {
                let size = self.size_now();
                if size == (0, 0) {
                    // No frame, no layout. A real click cannot arrive before the frame that
                    // built the hit map it is answered against; the default is the terminal.
                    crate::mouse::ZoomTarget::Terminal
                } else {
                    crate::mouse::zoom_target(at, &self.layout_for(size))
                }
            };
    }
}
impl TerminalApp {
    /// Restarts the scrollbar's fade, as a wheel notch, a drag or a click on the bar does.
    ///
    /// **Not** called by output arriving: a line pushed into the history while the view is
    /// away does not bring the bar back, because [`chrome::scrollbar_visible`] already
    /// keeps it on screen for exactly as long as the view is away. What restarts the fade
    /// is the person moving.
    pub fn note_scroll(&mut self) {
        self.last_scroll = Some(std::time::Instant::now());
    }
}
impl TerminalApp {
    /// Says what the design did with the password the person asked to remember.
    ///
    /// ## Why the window says it at all
    ///
    /// A windowed program's person does not read the log, so a refused write looked
    /// exactly like a successful one, and the ticked box looked like a control that
    /// does nothing. The report is the fix: the connect thread hands the answer back
    /// on the session, and the strip and a notice say it in the language the window
    /// is in.
    ///
    /// ## What is not said
    ///
    /// [`emuterra_core::password::PasswordSaveReport::worth_saying`] is the filter,
    /// and it drops the two reports that are not news: nothing was parked, and the
    /// person left the box unticked. The **secret is never in a report** — the
    /// target, the store's *name* and the store's reason are all the sentence has,
    /// and the same rule holds for screenshots.
    ///
    /// ## Why the notice and the strip
    ///
    /// The strip is where a person looks after clicking a host, and it is **one**
    /// line that the next keystroke may clear; the notice is the copy that survives
    /// the clear. The failure paths already raise both, and a fact about
    /// a credential the person asked for is the same kind of fact.
    pub(super) fn say_password_reports(
        &mut self,
        reports: Vec<emuterra_core::password::PasswordSaveReport>,
    ) {
        use emuterra_core::password::PasswordSaveReport as Report;
        let mut said: Option<String> = None;
        for report in reports {
            if !report.worth_saying() {
                continue;
            }
            let sentence = match &report {
                Report::Stored { target, store } => {
                    tr!("status.password-stored", "target" => target, "store" => store)
                }
                Report::PolicyNever { target } => {
                    tr!("status.password-not-stored-policy", "target" => target)
                }
                Report::RefusedHostKey { target } => {
                    tr!("status.password-not-stored-host-key", "target" => target)
                }
                Report::StoreFailed {
                    target,
                    store,
                    reason,
                } => tr!(
                    "status.password-store-failed",
                    "target" => target,
                    "store" => store,
                    "reason" => reason
                ),
                // `worth_saying` kept these two out already; the arms are here
                // because the match is exhaustive and the rule is one place.
                Report::Nothing | Report::SessionOnly { .. } => continue,
            };
            self.raise_notice(crate::notice::NoticeKind::Fact, sentence.clone());
            said = Some(sentence);
        }
        if let Some(sentence) = said {
            // The strip says the **whole** sentence — the password's report is
            // a fact a person has to act on — and the details keep it too.
            self.note = sentence.clone();
            self.remember_event(sentence);
            self.request_redraw();
        }
    }
}

impl TerminalApp {
    /// **A serial log that stopped** is said on the strip.
    ///
    /// A log that stopped without saying so is a log a person trusts when
    /// they should not: the bytes the device sent after that moment are
    /// nowhere, and the strip is where the program says what it can no longer
    /// do.
    ///
    /// The sentence is said **once** ([`Pane::serial_log_said`]): the note is
    /// the same text every frame, and a strip that changed every frame would
    /// be a strip that never rests.
    pub(super) fn note_serial_log_failures(&mut self) -> bool {
        let mut said: Option<(usize, String)> = None;
        for index in 0..self.panes.len() {
            let Some(pane) = self.panes.get(index) else {
                continue;
            };
            if pane.serial_log_said {
                continue;
            }
            let Some(reason) = pane.session.serial_log_error() else {
                continue;
            };
            let port = pane
                .session
                .serial_status()
                .map(|status| status.port)
                .unwrap_or_default();
            said = Some((
                index,
                tr!(
                    "serial.log-stopped",
                    "port" => port.as_str(),
                    "reason" => reason.as_str()
                )
                .to_string(),
            ));
            break;
        }
        let Some((index, sentence)) = said else {
            return false;
        };
        if let Some(pane) = self.panes.get_mut(index) {
            pane.serial_log_said = true;
        }
        self.note = sentence;
        self.request_redraw();
        true
    }
}
