use super::*;

impl TerminalApp {
    /// Opens the **Export sessions** panel.
    ///
    /// The **same** model the CLI's `emt export` uses
    /// ([`emuterra_session::exporters`]), and the same five password rules.
    /// The window owns no file and no store of its own: the paths and the
    /// store are the caller's, and the panel only holds what the person
    /// typed.
    pub fn open_export_dialog(&mut self) -> bool {
        // The format the panel starts on is the **setting**
        // (`export.default_format`), read from the settings file the caller
        // named — the window owns no settings of its own, and the default
        // lives in one place (`defaults.rs`).
        let default = self
            .host_source
            .as_ref()
            .and_then(|s| s.settings_path.as_ref())
            .and_then(|p| emuterra_session::Settings::load(p).ok())
            .map(|s| s.str_or_default("export.default_format").to_string())
            .filter(|f| !f.trim().is_empty())
            .unwrap_or_else(|| "emuterra".to_string());
        let mut dialog = crate::export_dialog::ExportDialog::new(&default);
        if let Some(summary) = self.export_summary(&dialog) {
            dialog = dialog.with_summary(summary);
        }
        let modal = dialog.modal();
        self.export_dialog = Some(dialog);
        // The export form is a centred **pop-up** and not a tab. Every
        // confirm and every short form is a pop-up; only the big surfaces
        // (Settings, Files, Help, Diagnostics, Commands, About, Home) are
        // tabs.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.export"));
        true
    }
}
impl TerminalApp {
    /// Whether the **Export sessions** panel is open.
    pub fn export_dialog_is_open(&self) -> bool {
        self.export_dialog.is_some()
    }

    /// The summary of what the panel would write — **before** it writes it.
    ///
    /// It is `None` when the window was not told where the files are, and the
    /// panel then says so instead of showing a count of nothing.
    pub(crate) fn export_summary(
        &self,
        dialog: &crate::export_dialog::ExportDialog,
    ) -> Option<emuterra_session::exporters::ExportSummary> {
        let source = self.host_source.as_ref()?;
        let format = dialog.format()?;
        let set = self.export_set(dialog, source)?;
        Some(emuterra_session::exporters::summary(
            format,
            &set,
            dialog.with_passwords,
        ))
    }

    /// The set the panel would write.
    pub(crate) fn export_set(
        &self,
        dialog: &crate::export_dialog::ExportDialog,
        source: &crate::host_details_dialog::HostSource,
    ) -> Option<emuterra_session::exporters::ExportSet> {
        use emuterra_session::exporters::ExportScope;
        let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
            source.bookmarks.clone(),
            source
                .settings_path
                .clone()
                .unwrap_or_else(|| source.bookmarks.clone()),
        );
        let scope = if dialog.folder.trim().is_empty() {
            ExportScope::All
        } else {
            ExportScope::Folder(dialog.folder.trim().to_string())
        };
        emuterra_session::exporters::export_set(&store, &source.ssh_config, &scope).ok()
    }

    /// The **Export sessions** panel's button.
    ///
    /// *Export* writes the file; *Cancel* closes the panel. A refused export
    /// **keeps the panel open** and says why on the status strip — a form
    /// that closed on a wrong value loses what the person typed.
    pub(crate) fn export_dialog_button(&mut self, button: &str, values: &[(String, String)]) {
        use crate::export_dialog as panel;
        if button != panel::EXPORT {
            self.export_dialog = None;
            self.close_modal();
            return;
        }
        // The typed values are taken over **first**, so a refusal keeps them.
        if let Some(dialog) = self.export_dialog.as_mut() {
            dialog.format = value_of(values, panel::FORMAT).trim().to_string();
            dialog.path = value_of(values, panel::PATH).trim().to_string();
            dialog.folder = value_of(values, panel::FOLDER).trim().to_string();
            dialog.with_passwords = value_of(values, panel::WITH_PASSWORDS) == "true";
            dialog.plaintext = value_of(values, panel::PLAINTEXT) == "true";
            dialog.passphrase = value_of(values, panel::PASSPHRASE).to_string();
        }
        let Some(dialog) = self.export_dialog.clone() else {
            return;
        };
        if !dialog.may_export() {
            self.refuse_export(&tr!("status.export-plaintext-warning"));
            return;
        }
        let Some(format) = dialog.format() else {
            self.refuse_export(&tr!("status.export-not-a-format"));
            return;
        };
        if dialog.path.trim().is_empty() {
            self.refuse_export(&tr!("status.export-needs-a-file"));
            return;
        }
        let Some(source) = self.host_source.clone() else {
            self.refuse_export(&tr!("status.export-not-available"));
            return;
        };
        let Some(mut set) = self.export_set(&dialog, &source) else {
            self.refuse_export(&tr!("status.sessions-not-read"));
            return;
        };
        // The passwords, read **now** — at the moment of writing.
        if dialog.with_passwords {
            self.fill_export_passwords(&mut set, &source);
        }
        let path = std::path::PathBuf::from(&dialog.path);
        // A file that is already there is replaced only after the panel asked.
        if path.exists() && dialog.replace.as_deref() != Some(dialog.path.as_str()) {
            if let Some(shown) = self.export_dialog.as_mut() {
                shown.replace = Some(dialog.path.clone());
                shown.note = None;
                let modal = shown.modal();
                self.replace_modal(modal);
            }
            return;
        }
        match self.write_export(format, &set, &dialog, &path) {
            Ok(()) => {
                let summary =
                    emuterra_session::exporters::summary(format, &set, dialog.with_passwords);
                self.export_dialog = None;
                self.close_modal();
                self.note = tr!("status.exported-to", "count" => &summary.counts().to_string(), "path" => &emuterra_session::display_path(&path).to_string());
            }
            Err(e) => self.refuse_export(&e),
        }
    }

    /// Fills the set's passwords from the store — **only** the hosts that have
    /// one.
    pub(crate) fn fill_export_passwords(
        &self,
        set: &mut emuterra_session::exporters::ExportSet,
        source: &crate::host_details_dialog::HostSource,
    ) {
        use emuterra_secrets::SecretKey;
        for host in &mut set.hosts {
            let key = SecretKey::ssh(&host.hostname, host.port, &host.user);
            host.password_key = Some(key.user.clone());
            if let Ok(Some(secret)) = source.store.get(&key) {
                host.password = Some(emuterra_session::exporters::ExportPassword::new(
                    secret.expose(),
                ));
            }
        }
    }

    /// Writes the export.
    pub(crate) fn write_export(
        &self,
        format: emuterra_session::exporters::ExportFormat,
        set: &emuterra_session::exporters::ExportSet,
        dialog: &crate::export_dialog::ExportDialog,
        path: &std::path::Path,
    ) -> Result<(), String> {
        use emuterra_session::exporters::{ExportError, RenderOptions};
        let bytes = match format {
            emuterra_session::exporters::ExportFormat::Emuterra => {
                let payload =
                    emuterra_session::exporters::native::payload(set, dialog.with_passwords)
                        .map_err(|e| e.to_string())?;
                // The native format is **always** encrypted: the passphrase
                // comes from the panel's own masked field, and a file that
                // cannot be opened is a file nobody can read.
                let shortest =
                    emuterra_session::defaults::default_i64("export.min_passphrase_len") as usize;
                if dialog.passphrase.chars().count() < shortest {
                    return Err(tr!(
                        "status.export-passphrase-short",
                        "shortest" => &shortest.to_string()
                    ));
                }
                emuterra_core::export::seal(&payload, &dialog.passphrase)
                    .map_err(|e| e.to_string())?
            }
            emuterra_session::exporters::ExportFormat::Mremoteng => {
                let cipher = emuterra_core::export::MremotengCipher::with_default_master(
                    emuterra_session::defaults::default_i64("export.mremoteng_kdf_iterations")
                        as u32,
                );
                let encrypt = |value: &str| cipher.encrypt(value).map_err(|e| e.to_string());
                emuterra_session::exporters::render(
                    format,
                    set,
                    &RenderOptions {
                        with_passwords: dialog.with_passwords,
                        mremoteng_cipher: Some(&encrypt),
                        mremoteng_protected: true,
                        mremoteng_kdf_iterations: emuterra_session::defaults::default_i64(
                            "export.mremoteng_kdf_iterations",
                        ) as u32,
                    },
                )
                .map_err(|e| e.to_string())?
            }
            _ => emuterra_session::exporters::render(
                format,
                set,
                &RenderOptions {
                    with_passwords: dialog.with_passwords,
                    ..RenderOptions::default()
                },
            )
            .map_err(|e: ExportError| e.to_string())?,
        };
        emuterra_fsutil::write_atomic_detailed(path, &bytes).map_err(|e| e.to_string())
    }

    /// Says why the export was refused, and keeps the panel open.
    pub(crate) fn refuse_export(&mut self, why: &str) {
        if let Some(dialog) = self.export_dialog.as_mut() {
            dialog.note = Some(why.to_string());
            let modal = dialog.modal();
            self.replace_modal(modal);
        }
        self.note = why.to_string();
    }
}
