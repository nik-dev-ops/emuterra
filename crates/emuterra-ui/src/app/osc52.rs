use super::*;

impl TerminalApp {
    /// Queues an **`OSC 52` write** for a capture or a sweep.
    ///
    /// The request is the one the parser builds from a program's bytes, and it goes
    /// through [`TerminalApp::handle_osc52`] — the policy, the cap, the panel and the
    /// status-strip sentence are the product's. `false` when the policy did not ask
    /// (the panel is not a promise: `terminal.osc52_require_confirm = false` is a
    /// person who has already answered).
    pub fn osc52_for_capture(&mut self, text: &str) -> bool {
        let encoded = emuterra_termcore::osc52::encode_base64(text.as_bytes());
        let request = emuterra_termcore::osc52::Osc52Request {
            selection: emuterra_termcore::osc52::Osc52Selection::Clipboard,
            payload_len: encoded.len(),
            data: Some(text.as_bytes().to_vec()),
        };
        self.handle_osc52(request);
        self.osc52_dialog_is_open()
    }
}
impl TerminalApp {
    /// Handles the `OSC 52` requests a program made.
    ///
    /// ## What happens here
    ///
    /// The requests are **taken** from the terminal, **decided** by
    /// [`crate::osc52::osc52_decision`], and acted on:
    ///
    /// * a **write** puts the text on the clipboard — or, when the person
    ///   turned the confirmation off, goes straight there;
    /// * a **write** that is confirmed opens the panel, and the clipboard is
    ///   changed only when the panel is accepted;
    /// * a **read** answers the program with the clipboard's text, and only
    ///   when the person allowed reads **and** the window has the focus;
    /// * every refusal says so on the status strip, **with the size**.
    ///
    /// ## Why the requests are taken from the **active** pane only
    ///
    /// Because the clipboard is **one** clipboard: a program in a background
    /// tab asking to change it while the person is looking at another tab is
    /// the shape of thing a person would not expect, and the requests of a
    /// background pane are still queued in its own terminal — they are
    /// answered when that pane is in front.
    pub(super) fn drain_osc52(&mut self) -> bool {
        let requests = {
            let Some(pane) = self.active_pane_mut() else {
                return false;
            };
            pane.session.terminal_mut().take_osc52_requests()
        };
        if requests.is_empty() {
            return false;
        }
        for request in requests {
            self.handle_osc52(request);
        }
        true
    }

    /// The window's half of one `OSC 52` request.
    pub(super) fn handle_osc52(&mut self, request: emuterra_termcore::osc52::Osc52Request) {
        let focused = self.focused;
        let outcome = crate::osc52::osc52_decision(&request, &self.osc52_policy, focused);
        match outcome {
            crate::osc52::Osc52Outcome::Ask => {
                // The panel asks, and the payload waits **here** — not in the
                // panel, because the panel is a drawing.
                self.pending_osc52 = Some(request);
                self.open_osc52_dialog();
            }
            crate::osc52::Osc52Outcome::Write => {
                if request.selection == emuterra_termcore::osc52::Osc52Selection::Read {
                    self.answer_osc52_read(&request);
                } else {
                    self.write_osc52_to_clipboard(&request);
                }
                self.note = crate::osc52::outcome_note(outcome, &request, &self.osc52_policy);
            }
            crate::osc52::Osc52Outcome::RefuseTooLarge
            | crate::osc52::Osc52Outcome::RefuseRead
            | crate::osc52::Osc52Outcome::Ignore => {
                self.note = crate::osc52::outcome_note(outcome, &request, &self.osc52_policy);
            }
        }
    }

    /// Puts the payload on the clipboard, and says whether it worked.
    pub(super) fn write_osc52_to_clipboard(
        &mut self,
        request: &emuterra_termcore::osc52::Osc52Request,
    ) {
        let Some(data) = request.data.as_deref() else {
            return;
        };
        let Some(text) = emuterra_termcore::osc52::as_text(data) else {
            self.note = tr!("status.server-clipboard-not-text");
            return;
        };
        match self.clipboard.set_text(&text) {
            Ok(()) => {
                self.note = tr!("osc52.clipboard-set-from-server", "bytes" => &request.payload_len.to_string());
            }
            Err(e) => {
                self.note = tr!("status.clipboard-set-failed", "e" => &e.to_string());
            }
        }
    }

    /// Answers a **read** with the clipboard's text, and sends it to the
    /// program.
    ///
    /// The answer goes back over the **session's** channel — the same channel
    /// the terminal's other replies (`DSR`) use — because it is the same
    /// thing: bytes the terminal owes the program.
    pub(super) fn answer_osc52_read(&mut self, request: &emuterra_termcore::osc52::Osc52Request) {
        let text = match self.clipboard.get_text() {
            Ok(text) => text,
            Err(e) => {
                self.note = tr!("status.server-clipboard-read-failed", "e" => &e.to_string());
                return;
            }
        };
        let reply = emuterra_termcore::osc52::read_reply(request.selection, &text);
        let Some(pane) = self.active_pane_mut() else {
            self.note = tr!("status.server-clipboard-no-session");
            return;
        };
        pane.session.terminal_mut().push_reply(reply);
        self.note = tr!("osc52.server-given-clipboard");
    }

    /// Opens the panel that asks about a clipboard write.
    pub(super) fn open_osc52_dialog(&mut self) {
        let Some(request) = self.pending_osc52.clone() else {
            return;
        };
        let panel = crate::osc52::modal(&request);
        self.open_modal(panel, crate::icons::dialog_icon("dialog.osc52"));
    }

    /// Whether the `OSC 52` panel is open.
    pub fn osc52_dialog_is_open(&self) -> bool {
        self.pending_osc52.is_some()
    }

    /// The window's half of the `OSC 52` panel: a button was pressed.
    ///
    /// *Accept* puts the payload on the clipboard; *Cancel* leaves it alone,
    /// and a **cancelled** request is a request that did not happen — the
    /// clipboard is not touched at all.
    pub fn osc52_button(&mut self, button: &str) {
        use crate::osc52::{ACCEPT, CANCEL};
        let Some(request) = self.pending_osc52.take() else {
            return;
        };
        // The panel goes away **before** the clipboard is changed, so the note
        // the write makes is the note the person reads.
        self.close_modal();
        match button {
            ACCEPT => self.write_osc52_to_clipboard(&request),
            CANCEL => {
                self.note = tr!("status.server-clipboard-cancelled");
            }
            other => {
                self.note = tr!("status.server-clipboard-unknown", "other" => other);
            }
        }
    }
}
impl TerminalApp {
    /// Installs the **`OSC 52` policy**, and **only** that.
    ///
    /// A builder and not a constructor argument, for the same reason
    /// [`Self::with_paste_config`] is one: the low-level constructors take no
    /// `Settings`, and the three numbers are a **person's** settings.
    ///
    /// This is the path by which `terminal.osc52_max_bytes`,
    /// `terminal.osc52_require_confirm` and `terminal.osc52_allow_read` reach
    /// the shipped binary at all — three keys that were in the schema and
    /// that nothing would otherwise read.
    pub fn with_osc52_policy(mut self, policy: crate::osc52::Osc52Policy) -> Self {
        self.osc52_policy = policy;
        self
    }
}
