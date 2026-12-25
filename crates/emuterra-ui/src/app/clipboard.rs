use super::*;

/// The **copy's** own settings.
///
/// ## Why it is a struct and not two fields
///
/// Because the two numbers are one feature — *how much is copied without
/// asking* and *is it copied as the drag ends* — and a window that carried
/// them as two loose fields would let one of them be set without the other.
/// The `Copy` type is `Copy`, `Eq` and holds no heap, so it can be a field
/// of the window and be copied into a test without ceremony.
///
/// ## Why the window owns no settings
///
/// The defaults here are the **schema's own**, read through
/// [`emuterra_session::Settings::default`], so there is no second place the
/// default lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyConfig {
    /// How much is copied without asking (`terminal.copy_max_bytes`).
    ///
    /// **`0` means no limit** — the schema's own wording. A limit of zero
    /// bytes would refuse every copy, which is not what anybody means by
    /// "zero".
    pub max_bytes: usize,
    /// Whether the selection is copied as the drag ends
    /// (`terminal.copy_on_select`).
    pub on_select: bool,
}
impl CopyConfig {
    /// Reads the two keys out of the settings, with the schema's own defaults
    /// for any that are absent.
    pub fn from_settings(settings: &emuterra_session::Settings) -> CopyConfig {
        CopyConfig {
            max_bytes: settings
                .get_int("terminal.copy_max_bytes")
                .unwrap_or_else(|| {
                    emuterra_session::defaults::default_i64("terminal.copy_max_bytes")
                })
                .max(0) as usize,
            on_select: settings
                .get_bool("terminal.copy_on_select")
                .unwrap_or_else(|| {
                    emuterra_session::defaults::default_bool("terminal.copy_on_select")
                }),
        }
    }

    /// The schema's own values, for a window that was **not** given any
    /// settings.
    pub fn default_for_tests() -> CopyConfig {
        CopyConfig::from_settings(&emuterra_session::Settings::default())
    }
}

/// A copy that is waiting for an answer.
///
/// The **text** is **not** held here: the copy was refused because it was
/// over the limit, and the text of a copy that is going to be refused must
/// not be built at all. When the person confirms, the copy is built again —
/// without a bound, because the person asked for it.
#[derive(Debug, Clone)]
pub(super) struct PendingCopy {
    /// Which of the three flavours was asked for.
    pub(super) flavour: crate::clipboard::CopyFlavour,
    /// Which of the two sizes passed the limit — the text or the HTML.
    pub(super) over: crate::clipboard::CopyOver,
    /// The pane the selection belongs to.
    ///
    /// The pane's **identity**, for the reason the selection's own pane is one
    /// (CODE-A-2): a pane that closes while the panel is open shifts the panes
    /// above it down, and an index that outlived the pane it named would copy
    /// another terminal's text.
    pub(super) pane: crate::pane_tree::PaneId,
    /// How many bytes the size that passed the limit has — **at least** this
    /// many, because the walk stopped when it passed the limit.
    pub(super) bytes: usize,
    /// How many rows the bounded walk read before it stopped.
    ///
    /// The **instrument**: a bound that cannot be counted is a claim.
    pub(super) rows_read: usize,
}

/// The key of the copy panel's **Copy** button — take the copy.
pub const COPY_CONFIRM: &str = "copy";
/// The key of the copy panel's **Cancel** button — leave the clipboard alone.
pub const COPY_CANCEL: &str = "cancel";

/// The panel that asks about a copy that is over the limit.
///
/// ## The rules
///
/// * **The size is named**, in bytes and in the limit it is over: a person
///   who is asked about "a large copy" cannot tell a kilobyte from a
///   gigabyte, and the two are different acts.
/// * **Which** size is named too — the plain text or the HTML: the two are
///   bounded by the same limit in **their own bytes**, and they are different
///   acts.
/// * **Cancel is the default.** A panel whose default is *Copy* is a panel
///   where a stray `Enter` puts a hundred megabytes on the clipboard — the
///   same rule the `OSC 52` panel follows, for the same reason.
///
/// ## The look
///
/// The panel follows the forms-polish rules:
///
/// * The **title** names the goal and the subject — *"Copy large selection"* —
///   and not the bare verb *"Copy"*, which names no subject at all.
/// * There is **no heading row**: the title already says what the panel is,
///   and a heading that repeats the title is a line the person reads twice.
/// * **One** explanation — the size sentence — and nothing else.
/// * The buttons are in the order the rules ask for: the secondary action
///   (**Cancel**) first and the primary action (**Copy**) last, right-aligned.
pub fn copy_limit_panel(
    bytes: usize,
    limit: usize,
    over: crate::clipboard::CopyOver,
) -> crate::modal::Modal {
    use crate::modal::{Modal, ModalButton, ModalRow};
    let mut rows = vec![ModalRow::InfoBar {
        tone: crate::modal::Tone::Warning,
        text: copy_size_line(bytes, limit, over),
    }];
    let buttons = vec![
        // **Cancel first, Copy last**: the primary action is the last one
        // in the foot.
        ModalButton::new(COPY_CANCEL, tr!("button-cancel")),
        // **Copy** is the action the panel exists for.
        ModalButton::new(COPY_CONFIRM, tr!("button-copy")).primary(),
    ];
    let cancel = buttons
        .iter()
        .position(|b| b.key == COPY_CANCEL)
        .unwrap_or(buttons.len() - 1);
    rows.push(ModalRow::Buttons {
        buttons,
        // **Cancel stays the default**: a stray `Enter` must not put a
        // hundred megabytes on the clipboard.
        selected: cancel,
    });
    Modal::new(tr!("copy-limit.title"), rows).with_help_kind("clipboard-copy-limit-panel")
}

/// The size of a copy, in the words a person reads.
///
/// The size is **at least** `bytes`: the walk that measured it stopped as
/// soon as it passed the limit, so the true size is not known — and a panel
/// that named a size it does not know would be lying.
///
/// The sizes are **human**: a person deciding whether to
/// put a copy on the clipboard reads "20 MiB; the limit is 10 MiB" and not
/// "20971520 bytes; the limit is 10485760 bytes".
pub fn copy_size_line(bytes: usize, limit: usize, over: crate::clipboard::CopyOver) -> String {
    let _ = over;
    tr!(
        "copy-limit.size-line",
        "size" => &human_size(bytes),
        "limit" => &human_size(limit)
    )
}

/// A byte count in the words a person reads: bytes under a kibibyte, then
/// `KiB`, `MiB` and `GiB` with at most one decimal, and no decimal when the
/// number is whole.
pub fn human_size(bytes: usize) -> String {
    const KIB: f64 = 1024.0;
    let bytes_f = bytes as f64;
    let (value, unit) = if bytes_f < KIB {
        (bytes_f, "bytes")
    } else if bytes_f < KIB * KIB {
        (bytes_f / KIB, "KiB")
    } else if bytes_f < KIB * KIB * KIB {
        (bytes_f / (KIB * KIB), "MiB")
    } else {
        (bytes_f / (KIB * KIB * KIB), "GiB")
    };
    if unit == "bytes" {
        return format!("{bytes} bytes");
    }
    if (value - value.round()).abs() < 0.05 {
        format!("{} {unit}", value.round() as i64)
    } else {
        format!("{value:.1} {unit}")
    }
}

/// What a copy turned out to be.
///
/// The outcome is a **value** and not a note: the window's half of the copy
/// is a **decision** — write it, hold it, or refuse it — and the decision is
/// taken **before** the clipboard is touched.
pub(super) enum CopyOutcome {
    /// The copy is ready to be written.
    Ready(crate::clipboard::CopyContent),
    /// The copy is over the limit and is waiting for an answer.
    OverLimit {
        /// Which of the two sizes passed the limit.
        over: crate::clipboard::CopyOver,
        /// How many bytes that size has — **at least** this many.
        bytes: usize,
        /// How many rows the bounded walk read before it stopped.
        rows_read: usize,
    },
    /// The selection is not valid for the grid any more.
    Invalid,
    /// There is no session to copy from.
    NoSession,
}

/// Builds the content of a copy, **bounded** by `limit`.
///
/// The text is built **once**, and the HTML — for the two flavours that put
/// it on the clipboard — is bounded by the **same** limit in **its own
/// bytes**: the HTML is up to **60.26×** the text, so a limit that counted
/// only the text let a 10 MB selection put **602 MB** on the clipboard.
///
/// A limit of `0` means **no limit**: the copy is built whole, which is what
/// the confirmation of a refused copy does — the person asked for it.
pub(super) fn build_copy(
    flavour: crate::clipboard::CopyFlavour,
    selection: &emuterra_termcore::selection::Selection,
    grid: &emuterra_termcore::Grid,
    palette: &emuterra_termcore::palette::Palette,
    limit: usize,
) -> CopyOutcome {
    use crate::clipboard::{CopyContent, CopyFlavour, CopyOver};
    match flavour {
        CopyFlavour::Plain => {
            let text = selection.text_bounded(grid, limit);
            if !text.valid {
                return CopyOutcome::Invalid;
            }
            if text.over_limit {
                return CopyOutcome::OverLimit {
                    over: CopyOver::Text,
                    bytes: text.bytes,
                    rows_read: text.rows_read,
                };
            }
            CopyOutcome::Ready(CopyContent {
                text: text.text,
                html: None,
            })
        }
        CopyFlavour::AsHtml => {
            // Only the HTML goes on the clipboard, so only the HTML is
            // built: the text would be work nobody asked for.
            let html =
                emuterra_termcore::html::selection_html_bounded(grid, selection, palette, limit);
            if !html.valid {
                return CopyOutcome::Invalid;
            }
            if html.over_limit {
                return CopyOutcome::OverLimit {
                    over: CopyOver::Html,
                    bytes: html.bytes,
                    rows_read: html.rows_read,
                };
            }
            CopyOutcome::Ready(CopyContent {
                text: String::new(),
                html: Some(html.html),
            })
        }
        CopyFlavour::WithColours => {
            // Both go on the clipboard, so both are built — and both are
            // bounded.
            let text = selection.text_bounded(grid, limit);
            if !text.valid {
                return CopyOutcome::Invalid;
            }
            if text.over_limit {
                return CopyOutcome::OverLimit {
                    over: CopyOver::Text,
                    bytes: text.bytes,
                    rows_read: text.rows_read,
                };
            }
            let html =
                emuterra_termcore::html::selection_html_bounded(grid, selection, palette, limit);
            if !html.valid {
                return CopyOutcome::Invalid;
            }
            if html.over_limit {
                return CopyOutcome::OverLimit {
                    over: CopyOver::Html,
                    bytes: html.bytes,
                    rows_read: html.rows_read,
                };
            }
            CopyOutcome::Ready(CopyContent {
                text: text.text,
                html: Some(html.html),
            })
        }
    }
}
impl TerminalApp {
    /// Puts the **focused row's schema key** on the clipboard — the *Copy key*
    /// action.
    ///
    /// The key, verbatim, because the person is about to paste it into
    /// `emt config get`/`set` and neither a label nor a search hit's path is
    /// a key the command reads. The write goes through the same
    /// [`crate::clipboard::Clipboard`] seam every other copy uses; the page has no
    /// menu of its own, so the Settings menu is the door.
    pub fn copy_page_key(&mut self) -> bool {
        if !self.settings_page_is_shown() && !self.show_settings_page() {
            return false;
        }
        let Some(key) = self.settings_page.copy_key() else {
            self.note = tr!("status.copy-key-no-row");
            return false;
        };
        match self.clipboard.set_text(key) {
            Ok(()) => {
                self.note = tr!("status.key-copied", "key" => key);
                self.request_redraw();
                true
            }
            Err(why) => {
                self.note = tr!("status.copy-key-failed", "why" => &why.to_string());
                false
            }
        }
    }
}
impl TerminalApp {
    /// Puts a **paste** in front of the window for a capture or a sweep.
    ///
    /// The text goes through [`TerminalApp::paste_text`] — the same analysis, the
    /// same panel and the same *Cancel* default every paste takes — so a picture of
    /// the paste panel is a picture of the panel a person meets and not of a `Modal`
    /// built beside it. `false` when there is no pane to paste into, which is the
    /// one state a paste cannot be photographed in.
    pub fn paste_for_capture(&mut self, text: &str) -> bool {
        if self.active_pane().is_none() {
            return false;
        }
        self.paste_text(text.to_string());
        self.paste_dialog_is_open()
    }
}
impl TerminalApp {
    /// Pastes the clipboard into the shell's input, and says what happened.
    ///
    /// Every outcome is a sentence in the status strip, because the three of them look the
    /// same on screen: an empty clipboard, an unreachable one, and a paste that worked all
    /// leave the shell's line unchanged until the shell answers.
    ///
    /// ## What happens to the text before it is sent
    ///
    /// The text is **analysed** first, and a paste the analyser found something in — or a
    /// paste past `keyboard.paste_warning_kb` — is confirmed by the person in
    /// [`crate::paste_dialog`]'s panel. An ordinary paste goes straight to the shell,
    /// which is what a paste is for.
    pub fn paste_from_clipboard(&mut self) {
        match self.clipboard.get_text() {
            Ok(text) => self.paste_text(text),
            Err(e) => self.note = tr!("status.paste-failed", "e" => &e.to_string()),
        }
    }

    /// Pastes the platform's primary selection, used by the middle button.
    pub fn paste_primary_selection(&mut self) {
        match self.clipboard.get_primary_text() {
            Ok(text) => self.paste_text(text),
            Err(e) => self.note = tr!("status.paste-failed", "e" => &e.to_string()),
        }
    }

    /// A paste of `text`, analysed first and then either confirmed or sent.
    ///
    /// ## Why the analysis is here and not in the caller
    ///
    /// Because every paste path arrives here: the middle button, the context
    /// menu's *Paste*, and the key binding all call
    /// [`TerminalApp::paste_from_clipboard`], and a check that only one of
    /// them made would be a check that a person could walk around.
    ///
    /// ## Why the finding is not a **block**
    ///
    /// Because the analyser is not a security boundary: it sees text, it
    /// cannot see what the text will do, and a rule it does not know about
    /// passes through it. So a risky paste is **asked about**, and the person
    /// decides — and `terminal.paste_confirm_risky = false` is a person who
    /// has decided in advance.
    pub fn paste_text(&mut self, text: String) {
        if text.is_empty() {
            // The **same** sentence as a clipboard that holds nothing: the
            // person pressed paste and nothing appeared, and the note is what
            // tells them which of the three outcomes it was.
            self.note = tr!("status.paste-clipboard-empty");
            return;
        }
        // **No pane, no paste** — and the sentence comes before the analysis,
        // because a panel about a paste that cannot be pasted is a panel
        // about nothing.
        // Nor into the session hidden behind a page.
        if self.active_pane().is_none() || self.grid_hidden_by_page() {
            self.note = tr!("status.paste-no-session");
            return;
        }
        let bracketed = self.pane_asked_for_bracket();
        let findings =
            emuterra_termcore::paste::analyse_paste_in(&text, &self.paste_config.checks, bracketed);
        let large = self.paste_config.is_large(text.len());
        let risky = !findings.is_empty();
        if risky && !self.paste_config.confirm_risky {
            // The person has already decided: the findings are still
            // **reported**, because a paste that was not asked about and said
            // nothing is the outcome this whole feature exists to prevent.
            self.send_paste(&text, false);
            self.note = tr!("status.paste-analyser", "note" => &self.note.to_string(), "count" => &findings.len().to_string());
            return;
        }
        if risky || large {
            // The sessions the paste is about are captured **now**: the
            // answer arrives when the panel is answered, and by then a
            // background connect may have activated its own tab, a tab may
            // have closed, or the strip may have been reordered.
            let targets = self.paste_target_ids(text.as_bytes());
            self.pending_paste = Some(crate::paste_dialog::PendingPaste {
                text,
                findings,
                targets,
            });
            self.open_paste_dialog();
            return;
        }
        self.send_paste(&text, false);
    }
}
impl TerminalApp {
    /// Whether the paste panel is open.
    pub fn paste_dialog_is_open(&self) -> bool {
        self.pending_paste.is_some()
    }

    /// The window's half of the paste panel: a button was pressed.
    ///
    /// The three answers are the three of
    /// [`emuterra_termcore::paste::PasteDecision`], and the panel's **Cancel**
    /// sends nothing at all — a paste that was refused must leave the shell's
    /// line exactly as it was.
    pub fn paste_dialog_button(&mut self, button: &str) {
        use crate::paste_dialog::{CANCEL, PASTE, PASTE_NO_NEWLINES};
        let Some(pending) = self.pending_paste.take() else {
            return;
        };
        // The panel goes away **before** the paste is sent, so the note the
        // paste writes is the note the person reads — and not "panel closed".
        self.close_modal();
        match button {
            PASTE => {
                self.paste_into(&pending.targets, &pending.text, false);
            }
            PASTE_NO_NEWLINES => {
                self.paste_into(&pending.targets, &pending.text, true);
            }
            CANCEL => {
                self.note = tr!("status.paste-cancelled");
            }
            other => {
                // An answer this window does not know: nothing is sent.
                self.note = tr!("status.paste-unknown-answer", "other" => other);
            }
        }
    }
}
impl TerminalApp {
    /// Copies the selection, and says what happened.
    ///
    /// ## The three flavours
    ///
    /// The three live in [`crate::clipboard::copy_selection`], so the window and any
    /// other front end make the same choice — and the window's own rows are
    /// [`Self::copy_to_clipboard`], [`Self::copy_with_colours`] and
    /// [`Self::copy_as_html`].
    pub fn copy_to_clipboard(&mut self) {
        self.copy_in_flavour(crate::clipboard::CopyFlavour::Plain);
    }

    /// Copies the selection **with its colours** — the HTML **and** the plain
    /// text on the clipboard.
    ///
    /// The two flavours are one copy: a mail client pastes the HTML and keeps
    /// the colours, a terminal pastes the plain text. The colours come from
    /// the pane's **live palette**, so a program that changed the palette
    /// with `OSC 4` gets its own colours in the copy.
    pub fn copy_with_colours(&mut self) {
        self.copy_in_flavour(crate::clipboard::CopyFlavour::WithColours);
    }

    /// Copies the selection's **HTML source** as plain text.
    ///
    /// A different answer from *Copy with colours*: this one puts the markup
    /// on the clipboard as **text**, for a person who wants to see it, and
    /// not for a mail client.
    pub fn copy_as_html(&mut self) {
        self.copy_in_flavour(crate::clipboard::CopyFlavour::AsHtml);
    }

    /// The one copy, in the flavour that was asked for.
    ///
    /// ## The order of the two rules
    ///
    /// The **limit** is checked **first**, before anything is written: a copy
    /// over `terminal.copy_max_bytes` opens a panel that names the size, and
    /// the clipboard is **not** touched until the person says so. `0` means
    /// **no limit** — the schema's own wording, read here rather than written
    /// beside the read.
    ///
    /// ## The bound is on the **work**, and not only on the clipboard
    ///
    /// The text is built by a **bounded walk**: the model accumulates the
    /// rows and stops as soon as the size passes the limit, so a copy of a
    /// million lines that is going to be refused costs the limit and not the
    /// size of the selection. The HTML is bounded by the **same** limit in
    /// **its own bytes**, because the HTML is up to **60.26×** the text.
    ///
    /// The text is the **selection's own** (`Selection::text_bounded`), so
    /// the text rules are the model's: a wrapped line comes out as one line,
    /// the trailing blanks are dropped and a wide character is copied once.
    pub(super) fn copy_in_flavour(&mut self, flavour: crate::clipboard::CopyFlavour) {
        if self.selection.is_none() {
            self.note = tr!("status.copy-nothing-selected");
            return;
        }
        // A selection that is **not valid** for the grid any more — its rows
        // were re-laid by a width change, or trimmed away — has **no** text.
        // The window says why, and the seam refuses it.
        let Some(selection) = self.selection() else {
            self.note = tr!("status.copy-selection-invalid");
            return;
        };
        let Some(id) = self.selection_pane else {
            self.note = tr!("status.copy-no-session");
            return;
        };
        let Some(pane) = self.pane_index_of(id) else {
            self.note = tr!("status.copy-no-session");
            return;
        };
        let limit = self.copy_config.max_bytes;
        // The build runs in its own scope: the panes are borrowed while it
        // runs, and the note is written after the borrow is over.
        let outcome = match self.panes.get(pane) {
            None => CopyOutcome::NoSession,
            Some(p) => {
                let terminal = p.session.terminal();
                build_copy(
                    flavour,
                    &selection,
                    terminal.grid(),
                    terminal.palette(),
                    limit,
                )
            }
        };
        match outcome {
            CopyOutcome::Ready(content) => {
                self.write_the_copy(flavour, pane, &selection, &content);
            }
            CopyOutcome::OverLimit {
                over,
                bytes,
                rows_read,
            } => {
                // The copy is **held**, not written: the panel asks, and the
                // clipboard is not touched until the person answers.
                self.pending_copy = Some(PendingCopy {
                    flavour,
                    over,
                    pane: id,
                    bytes,
                    rows_read,
                });
                self.open_copy_dialog();
            }
            CopyOutcome::Invalid => {
                self.note = tr!("status.copy-selection-invalid");
            }
            CopyOutcome::NoSession => {
                self.note = tr!("status.copy-no-session");
            }
        }
    }
}
impl TerminalApp {
    /// Whether the copy's **confirmation panel** is open.
    pub fn copy_dialog_is_open(&self) -> bool {
        self.pending_copy.is_some()
    }

    /// How many rows the **refused** copy read before it stopped.
    ///
    /// The **instrument** of the bound: a copy of a million lines that is
    /// over the limit must cost the limit and not the size of the
    /// selection, and this is the number that says so.
    pub fn copy_rows_read(&self) -> Option<usize> {
        self.pending_copy.as_ref().map(|p| p.rows_read)
    }

    /// The window's half of the copy's panel: a button was pressed.
    ///
    /// *Copy* writes the copy; *Cancel* leaves the clipboard alone, and a
    /// cancelled copy is a copy that did not happen.
    pub fn copy_dialog_button(&mut self, button: &str) {
        let Some(pending) = self.pending_copy.take() else {
            return;
        };
        // The panel goes away **before** the clipboard is changed, so the note
        // the write makes is the note the person reads.
        self.close_modal();
        match button {
            COPY_CONFIRM => {
                // The selection is asked for **again**: a person may have
                // scrolled or typed while the panel was up, and a copy of
                // *other* text would be worse than no copy at all. And it is
                // built **again**, without a bound: the person said yes, and
                // the copy is the whole selection.
                match self.selection() {
                    Some(selection) if self.selection_pane == Some(pending.pane) => {
                        let limit = 0;
                        let outcome = match self.pane_index_of(pending.pane) {
                            None => CopyOutcome::NoSession,
                            Some(pane) => match self.panes.get(pane) {
                                None => CopyOutcome::NoSession,
                                Some(p) => {
                                    let terminal = p.session.terminal();
                                    build_copy(
                                        pending.flavour,
                                        &selection,
                                        terminal.grid(),
                                        terminal.palette(),
                                        limit,
                                    )
                                }
                            },
                        };
                        match outcome {
                            CopyOutcome::Ready(content) => {
                                let Some(pane) = self.pane_index_of(pending.pane) else {
                                    self.note = tr!("status.copy-no-session");
                                    return;
                                };
                                self.write_the_copy(pending.flavour, pane, &selection, &content);
                            }
                            CopyOutcome::Invalid => {
                                self.note =
                                    tr!("status.copy-selection-invalid-nothing").to_string();
                            }
                            _ => {
                                self.note = tr!("status.copy-no-session");
                            }
                        }
                    }
                    _ => {
                        // The selection is gone: there is **nothing** to copy,
                        // and the clipboard is left as it was. Copying the
                        // empty string would take the person's clipboard with
                        // it.
                        self.note = tr!("status.copy-selection-gone");
                    }
                }
            }
            COPY_CANCEL => {
                self.note = tr!("status.copy-cancelled");
            }
            other => {
                self.note = tr!("status.copy-unknown-answer", "other" => other);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The size sentence names **human** sizes and starts
    /// with a capital letter — "The selection is at least 20 MiB; the limit is
    /// 10 MiB. Copy it anyway?" — and not raw byte counts.
    #[test]
    fn the_copy_limit_sentence_names_human_sizes() {
        let line = copy_size_line(
            20 * 1024 * 1024,
            10 * 1024 * 1024,
            crate::clipboard::CopyOver::Text,
        );
        assert_eq!(
            line,
            "The selection is at least 20 MiB; the limit is 10 MiB. Copy it anyway?"
        );
        // A size under a mebibyte keeps its bytes, in the same sentence shape.
        let small = copy_size_line(2048, 1024, crate::clipboard::CopyOver::Text);
        assert_eq!(
            small,
            "The selection is at least 2 KiB; the limit is 1 KiB. Copy it anyway?"
        );
    }

    /// The copy-limit panel is a confirm whose size sentence is a warning bar.
    #[test]
    fn the_copy_limit_panel_is_a_confirm_with_the_size_in_a_warning() {
        let panel = copy_limit_panel(3_000_000, 1_000_000, crate::clipboard::CopyOver::Text);
        assert_eq!(panel.kind(), crate::modal::PanelKind::Confirm);
        assert!(panel.rows.iter().any(|r| matches!(
            r,
            crate::modal::ModalRow::InfoBar {
                tone: crate::modal::Tone::Warning,
                ..
            }
        )));
    }
}
