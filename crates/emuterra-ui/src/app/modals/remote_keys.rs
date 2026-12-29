//! The window's half of the **server keys** dialog: opening it, draining its
//! worker, answering its buttons and the keys only it owns (Delete, Ctrl+C,
//! Escape back to the table). The rules are `crate::remote_keys_dialog`.

use super::*;
use crate::remote_keys_dialog::{self as dialog, Dialog, FolderDialog, HostDialog, HostView};
use emuterra_core::remote_keys::service::Limits;

impl TerminalApp {
    /// Opens the server keys of the host `alias`.
    pub fn open_remote_keys(&mut self, alias: &str) -> bool {
        let (Some(source), Some(bridge)) = (self.rotation_source.clone(), self.prompt_bridge())
        else {
            self.note = tr!("remote-keys.unavailable");
            return false;
        };
        let connect = crate::rotate_dialog::host_facts(alias, &source)
            .map_or_else(|| alias.to_string(), |facts| facts.alias);
        let limits = Limits::from_settings(&self.settings);
        let dialog = HostDialog::open(
            alias,
            &connect,
            dialog::input_factory(
                source,
                bridge.for_panel(crate::prompt::PanelOrigin::ServerKeys),
            ),
            limits,
        );
        let modal = dialog.modal();
        self.open_modal(modal, crate::icons::dialog_icon("dialog.key-batch"));
        self.remote_keys = Some(Dialog::Host(Box::new(dialog)));
        true
    }

    /// Opens the server keys of the hosts of the folder `path`.
    pub fn open_remote_keys_folder(&mut self, path: &str) -> bool {
        let (Some(source), Some(bridge)) = (self.rotation_source.clone(), self.prompt_bridge())
        else {
            self.note = tr!("remote-keys.unavailable");
            return false;
        };
        let limits = Limits::from_settings(&self.settings);
        let bridge = bridge.for_panel(crate::prompt::PanelOrigin::ServerKeys);
        match FolderDialog::open(path, &source, bridge, limits) {
            Ok(dialog) => {
                let modal = dialog.modal();
                self.open_modal(modal, crate::icons::dialog_icon("dialog.key-batch"));
                self.remote_keys = Some(Dialog::Folder(Box::new(dialog)));
                true
            }
            Err(why) => {
                self.note = why;
                false
            }
        }
    }

    /// Opens the server keys dialog over a fictional account, for a capture
    /// (`--show-dialog remote-keys…`): the panel is the one a person meets and
    /// nothing connects.
    pub fn remote_keys_for_capture(&mut self, which: &str) -> bool {
        let dialog = match which {
            "folder" | "folder-preview" => Dialog::Folder(Box::new(FolderDialog::for_capture())),
            "folder-setup" | "folder-done" => Dialog::Folder(Box::new(
                FolderDialog::for_capture_which(which.strip_prefix("folder-").unwrap_or("preview")),
            )),
            other => Dialog::Host(Box::new(HostDialog::for_capture(other))),
        };
        let modal = match &dialog {
            Dialog::Host(d) => d.modal(),
            Dialog::Folder(d) => d.modal(),
        };
        self.open_modal(modal, crate::icons::dialog_icon("dialog.key-batch"));
        self.remote_keys = Some(dialog);
        true
    }

    /// Whether the server keys dialog is open.
    pub fn remote_keys_is_open(&self) -> bool {
        self.remote_keys.is_some()
    }

    /// The dialog, for a test.
    pub fn remote_keys_dialog(&self) -> Option<&Dialog> {
        self.remote_keys.as_ref()
    }

    /// The dialog, for a test that feeds it worker events.
    pub fn remote_keys_dialog_mut(&mut self) -> Option<&mut Dialog> {
        self.remote_keys.as_mut()
    }

    /// Rebuilds the panel from the dialog, for a test that fed it an event.
    pub fn remote_keys_redraw_for_test(&mut self) {
        self.remote_keys_redraw();
    }

    fn remote_keys_redraw(&mut self) {
        let modal = match self.remote_keys.as_ref() {
            Some(Dialog::Host(d)) => d.modal(),
            Some(Dialog::Folder(d)) => d.modal(),
            None => return,
        };
        self.replace_modal(modal);
    }

    /// Takes what the worker has said and redraws.
    pub(crate) fn tick_remote_keys(&mut self) -> bool {
        let changed = match self.remote_keys.as_mut() {
            Some(Dialog::Host(d)) => d.tick(),
            Some(Dialog::Folder(d)) => d.tick(),
            None => false,
        };
        if changed {
            self.remote_keys_redraw();
        }
        changed
    }

    fn modal_values(&self) -> Vec<(String, String)> {
        self.modal.as_ref().map(|m| m.submit()).unwrap_or_default()
    }

    /// The index of the key row the panel's focus is on.
    fn focused_key_row(&self) -> Option<usize> {
        let modal = self.modal.as_ref()?;
        match modal.rows.get(modal.focus)? {
            crate::modal::ModalRow::Choice { key, .. } => {
                key.strip_prefix(dialog::ROW_PREFIX)?.parse().ok()
            }
            _ => None,
        }
    }

    /// After any key: copies the panel's values into the model, follows the
    /// account select, and rebuilds the panel when it changed shape.
    pub(crate) fn remote_keys_after_key(&mut self) {
        if self.remote_keys.is_none() {
            return;
        }
        let values = self.modal_values();
        let row = self.focused_key_row();
        let mut rebuild = false;
        match self.remote_keys.as_mut() {
            Some(Dialog::Host(d)) => {
                if let Some(account) = d.account_change(&values) {
                    d.load_account(&account);
                    rebuild = true;
                } else {
                    // `needs_rebuild` syncs the values itself and compares
                    // against the model as it was: a sync before it made every
                    // live change (a checked key, the add form, the
                    // confirmation's box) look like no change at all.
                    d.focus_row(row);
                    rebuild = d.needs_rebuild(&values);
                }
            }
            Some(Dialog::Folder(d)) => rebuild = d.needs_rebuild(&values),
            None => {}
        }
        if rebuild {
            self.remote_keys_redraw();
        }
    }

    /// The keys only this dialog owns. `true` when the key was used.
    pub(crate) fn remote_keys_press(&mut self, key: Key) -> bool {
        if self.remote_keys.is_none() || key.alt {
            return false;
        }
        let plain = !key.ctrl && !key.shift;
        let row = self.focused_key_row();
        // Escape inside the add form or the confirmation goes back to the
        // table; the table's Escape closes the dialog like any panel.
        if key.code == KeyCode::Escape {
            if let Some(Dialog::Host(d)) = self.remote_keys.as_mut() {
                if *d.view() != HostView::List {
                    d.back();
                    self.remote_keys_redraw();
                    return true;
                }
            }
            return false;
        }
        let Some(Dialog::Host(d)) = self.remote_keys.as_mut() else {
            return false;
        };
        if *d.view() != HostView::List {
            return false;
        }
        match key.code {
            // Delete opens the removal confirmation for what is checked.
            KeyCode::Delete if plain => {
                let values = self.modal.as_ref().map(|m| m.submit()).unwrap_or_default();
                d.sync(&values);
                d.focus_row(row);
                if d.open_confirm() {
                    self.remote_keys_redraw();
                }
                true
            }
            // Ctrl+C copies the full line of the row under the cursor.
            KeyCode::Char('c') | KeyCode::Char('C') if key.ctrl && !key.shift && row.is_some() => {
                d.focus_row(row);
                if let Some(text) = d.copy_text() {
                    self.note = match self.clipboard.set_text(&text) {
                        Ok(()) => {
                            tr!("status.field-copied", "count" => &text.chars().count().to_string())
                        }
                        Err(error) => tr!("status.field-copy-failed", "e" => &error.to_string()),
                    };
                }
                true
            }
            _ => false,
        }
    }

    /// A button of the dialog.
    pub(crate) fn remote_keys_button(&mut self, button: &str, values: &[(String, String)]) {
        let mut close = false;
        let mut browse = false;
        let mut paste = false;
        let mut copy: Option<String> = None;
        match self.remote_keys.as_mut() {
            Some(Dialog::Host(d)) => {
                d.sync(values);
                match button {
                    dialog::CLOSE => close = true,
                    dialog::RETRY => d.reload(),
                    dialog::COPY_DETAILS => {
                        if let Some(text) = d.error_text() {
                            copy = Some(text);
                        }
                    }
                    dialog::ADD => d.open_add(),
                    dialog::REMOVE => {
                        d.open_confirm();
                    }
                    dialog::ADD_CANCEL | dialog::CONFIRM_CANCEL => d.back(),
                    dialog::ADD_OK => {
                        d.confirm_add();
                    }
                    dialog::ADD_BROWSE => browse = true,
                    dialog::ADD_CLIPBOARD => paste = true,
                    dialog::ADD_ADVANCED => d.open_advanced(),
                    dialog::ADD_DONE => d.back(),
                    dialog::CONFIRM_OK => d.confirm_remove(),
                    _ => {}
                }
            }
            Some(Dialog::Folder(d)) => {
                d.sync(values);
                match button {
                    dialog::CLOSE => close = true,
                    dialog::PREVIEW => {
                        d.preview();
                    }
                    dialog::RUN => {
                        d.run();
                    }
                    dialog::BACK => {
                        d.back();
                    }
                    dialog::ADD_BROWSE => browse = true,
                    dialog::ADD_CLIPBOARD => paste = true,
                    _ => {}
                }
            }
            None => return,
        }
        if let Some(text) = copy {
            self.copy_error_details(&text);
        }
        if browse {
            self.browse_for_remote_key();
        }
        if paste {
            // An unreadable clipboard holds no key, and the form says that.
            let text = self.clipboard.get_text().unwrap_or_default();
            match self.remote_keys.as_mut() {
                Some(Dialog::Host(d)) => d.use_clipboard_text(&text),
                Some(Dialog::Folder(d)) => d.use_clipboard_text(&text),
                None => {}
            }
        }
        if close {
            self.close_modal();
        } else {
            self.remote_keys_redraw();
        }
        if paste {
            // The caret goes to the field: Ctrl+V and typing work at once.
            if let Some(modal) = self.modal.as_mut() {
                let field = modal.rows.iter().position(|r| {
                    matches!(r, crate::modal::ModalRow::Input { key, .. } if key == dialog::ADD_PASTE)
                });
                if let Some(row) = field {
                    modal.focus = row;
                }
            }
        }
    }

    /// **Copy details**: the whole error text to the clipboard, and the strip
    /// says so (an error is shown whole; this is the way to take it away).
    pub(crate) fn copy_error_details(&mut self, text: &str) {
        self.note = match self.clipboard.set_text(text) {
            Ok(()) => {
                tr!("status.field-copied", "count" => &text.chars().count().to_string())
            }
            Err(error) => tr!("status.field-copy-failed", "e" => &error.to_string()),
        };
    }

    /// **Browse…** on the add form: the native *Open* dialog, in the keys
    /// directory, with `*.pub` first and every file as the other choice.
    pub(crate) fn browse_for_remote_key(&mut self) {
        let Some(source) = self.rotation_source.clone() else {
            return;
        };
        let request = crate::file_dialog::PickRequest::open()
            .in_folder(crate::rotate_dialog::keys_dir(&source))
            .with_filter(tr!("remote-keys.add-filter-pub"), &["*.pub"])
            .with_filter(tr!("remote-keys.add-filter-all"), &["*"]);
        if !self.acquire_picker(crate::app::files::PickerAsk::RemoteKeyFile, request) {
            return;
        }
        self.note = crate::file_dialog::ask_open();
    }

    /// The add form's *Browse…* answer: the file is read (a public key is one
    /// short line, so a large file is refused) and its text goes through the
    /// form's own check, which refuses a private key with a clear sentence.
    pub(crate) fn remote_key_file_answered(
        &mut self,
        answer: Result<crate::file_dialog::Pick, crate::file_dialog::PickerError>,
    ) {
        use crate::file_dialog::{Pick, PickerError};
        const LIMIT: u64 = 16 * 1024;
        match answer {
            Ok(Pick::Cancelled) => self.note = tr!("sftp-picker.cancelled").to_string(),
            Ok(Pick::Chosen(paths)) => {
                let Some(chosen) = paths.into_iter().next() else {
                    self.note = tr!("status.nothing-chosen");
                    return;
                };
                let text = match std::fs::metadata(&chosen) {
                    Ok(meta) if meta.len() > LIMIT => {
                        self.note = tr!("remote-keys.add-file-too-large");
                        return;
                    }
                    Ok(_) => std::fs::read(&chosen)
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()),
                    Err(error) => Err(error),
                };
                match text {
                    Ok(text) => {
                        match self.remote_keys.as_mut() {
                            Some(Dialog::Host(d)) => d.use_key_text(&text),
                            Some(Dialog::Folder(d)) => d.use_key_text(&text),
                            None => {}
                        }
                        self.remote_keys_redraw();
                    }
                    Err(error) => {
                        self.note =
                            tr!("remote-keys.add-file-unreadable", "error" => &error.to_string());
                    }
                }
            }
            Err(PickerError::NoPicker) => self.note = tr!("rotate-dialog.no-picker"),
            Err(other) => self.note = other.to_string(),
        }
    }
}
