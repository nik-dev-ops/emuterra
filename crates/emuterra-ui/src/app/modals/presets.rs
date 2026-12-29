use super::*;

impl TerminalApp {
    // --- the session presets -----------------------------
    //
    // The **rules** live in `crate::preset_dialog` (what the panels show and
    // what they refuse) and in `emuterra_session::presets` (what a preset
    // carries and how it is applied), where a test can reach them. The window
    // asks: it opens the panels, hands them the presses and writes what they
    // say. The same arrangement as the host panel above.
    //
    // ## The one rule that is not a panel's
    //
    // **A preset changes new bookmarks only.** It holds because the presets
    // are in their **own file** (`presets.toml`, beside `bookmarks.toml`) and
    // the code that writes them has no handle on the bookmark store: the
    // window never opens the two stores at once, and the capture reads the
    // bookmarks without writing them.

    /// The files the presets need.
    ///
    /// `None` when the window was not told where the files are — the window
    /// owns no file of its own.
    pub(crate) fn preset_paths(&self) -> Option<PresetPaths> {
        let source = self.host_source.as_ref()?;
        Some(PresetPaths {
            presets: emuterra_session::presets::presets_file_beside(&source.bookmarks),
            bookmarks: source.bookmarks.clone(),
            ssh_config: source.ssh_config.clone(),
            settings: source
                .settings_path
                .clone()
                .or_else(|| {
                    self.state_paths
                        .as_ref()
                        .map(emuterra_session::Paths::settings_file)
                })
                .unwrap_or_default(),
        })
    }

    /// Opens the form that saves a host's session settings as a preset.
    ///
    /// This is what the host panel's *Save as preset…* button opens.
    pub fn open_save_preset(&mut self, alias: &str) -> bool {
        let Some(paths) = self.preset_paths() else {
            self.note = preset_paths_missing_note();
            return false;
        };
        let store = emuterra_session::presets::PresetStore::with_settings(
            paths.presets.clone(),
            paths.settings.clone(),
        );
        let taken: Vec<String> = store
            .presets()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.name)
            .collect();
        let dialog = crate::preset_dialog::SavePresetDialog::new(alias, taken);
        let modal = dialog.modal();
        self.preset_save = Some(dialog);
        // The save-as-preset form is a centred **pop-up** and not a tab.
        // Every confirm and every short form is a pop-up; only the big
        // surfaces (Settings, Files, Help, Diagnostics, Commands, About,
        // Home) are tabs.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.preset-save"));
        true
    }

    /// Whether the **save-as-preset** form is open.
    pub fn preset_save_is_open(&self) -> bool {
        self.preset_save.is_some()
    }

    /// The **save-as-preset** form, if it is open.
    pub fn preset_save(&self) -> Option<&crate::preset_dialog::SavePresetDialog> {
        self.preset_save.as_ref()
    }

    /// Opens the form that creates a **new** host.
    ///
    /// This is what the host manager's *New…* button opens, and it is where
    /// the **Preset** row is: the preset the new bookmark starts from.
    pub fn open_new_host(&mut self) -> bool {
        let Some(paths) = self.preset_paths() else {
            self.note = preset_paths_missing_note();
            return false;
        };
        let store = emuterra_session::presets::PresetStore::with_settings(
            paths.presets.clone(),
            paths.settings.clone(),
        );
        let presets: Vec<String> = store
            .presets()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.name)
            .collect();
        let default = store.default_name().unwrap_or(None);
        let dialog = crate::preset_dialog::NewHostDialog::new(presets, default);
        let modal = dialog.modal();
        self.preset_new = Some(dialog);
        // The new-host form is a centred **pop-up** and not a tab — the
        // same rule as the save-as-preset form above.
        self.open_modal(modal, crate::icons::dialog_icon("dialog.new-host"));
        true
    }

    /// Whether the **new-host** form is open.
    pub fn preset_new_is_open(&self) -> bool {
        self.preset_new.is_some()
    }

    /// The **new-host** form, if it is open.
    pub fn preset_new(&self) -> Option<&crate::preset_dialog::NewHostDialog> {
        self.preset_new.as_ref()
    }

    /// Whether **any** of the preset panels is open.
    pub fn preset_dialog_is_open(&self) -> bool {
        self.preset_save.is_some() || self.preset_new.is_some()
    }

    /// A **button** of one of the preset panels was pressed.
    pub(crate) fn preset_button(&mut self, button: String, values: Vec<(String, String)>) {
        if self.preset_save.is_some() {
            self.preset_save_button(&button, &values);
            return;
        }
        if self.preset_new.is_some() {
            self.new_host_button(&button, &values);
        }
    }

    /// The **save-as-preset** form's button.
    pub(crate) fn preset_save_button(&mut self, button: &str, values: &[(String, String)]) {
        use crate::preset_dialog as panel;
        match button {
            panel::SAVE => {
                // The typed name is taken over **before** anything else, so a
                // refusal keeps it: a form that lost what the person wrote
                // would make them write it again.
                if let Some(dialog) = self.preset_save.as_mut() {
                    dialog.set_values(values);
                }
                let name = value_of(values, panel::NAME).trim().to_string();
                if name.is_empty() {
                    self.refuse_preset_save(&tr!("status.preset-needs-name"));
                    return;
                }
                let Some(paths) = self.preset_paths() else {
                    self.note = preset_paths_missing_note();
                    self.session_failed = true;
                    return;
                };
                let Some(alias) = self.preset_save.as_ref().map(|d| d.alias().to_string()) else {
                    return;
                };
                let settings =
                    emuterra_session::Settings::load(&paths.settings).unwrap_or_default();
                let mut preset = match emuterra_session::presets::capture(
                    &alias,
                    &paths.ssh_config,
                    &paths.bookmarks,
                    &settings,
                ) {
                    Ok(p) => p,
                    Err(e) => {
                        self.refuse_preset_save(&e.to_string());
                        return;
                    }
                };
                preset.name = name.clone();
                let store = emuterra_session::presets::PresetStore::with_settings(
                    paths.presets.clone(),
                    paths.settings.clone(),
                );
                match store.save_preset(preset) {
                    Ok(_) => {
                        self.preset_save = None;
                        self.close_modal();
                        self.note = tr!("status.preset-saved", "name" => &name.to_string());
                    }
                    Err(e) => self.refuse_preset_save(&e.to_string()),
                }
            }
            panel::CANCEL => {
                self.preset_save = None;
                self.close_modal();
            }
            _ => {}
        }
    }

    /// The **new-host** form's button.
    pub(crate) fn new_host_button(&mut self, button: &str, values: &[(String, String)]) {
        use crate::preset_dialog as panel;
        match button {
            panel::CREATE => {
                let checked = self.preset_new.as_mut().map(|d| {
                    d.set_values(values);
                    d.check()
                });
                let v = match checked {
                    Some(Ok(v)) => v,
                    Some(Err(why)) => {
                        self.refuse_new_host(&why.to_string());
                        return;
                    }
                    None => return,
                };
                let Some(paths) = self.preset_paths() else {
                    self.note = preset_paths_missing_note();
                    self.session_failed = true;
                    return;
                };
                let store = emuterra_session::presets::PresetStore::with_settings(
                    paths.presets.clone(),
                    paths.settings.clone(),
                );
                // The **preset**: the named one, or the default one — the preset
                // new sessions get. An empty row means the default.
                let preset = if v.preset.is_empty() {
                    store.default_preset().unwrap_or(None)
                } else {
                    store.preset(&v.preset).unwrap_or(None)
                };
                let mut bookmark = emuterra_session::bookmarks::Bookmark {
                    name: v.name.clone(),
                    hostname: v.hostname.clone(),
                    user: v.user.clone(),
                    port: match v.port.parse::<u16>() {
                        Ok(p) => p,
                        Err(_) => emuterra_sshconf::defaults::DEFAULT_SSH_PORT,
                    },
                    ..emuterra_session::bookmarks::Bookmark::default()
                };
                if let Some(p) = &preset {
                    p.apply_to(&mut bookmark);
                }
                let bookmarks = emuterra_session::bookmarks::BookmarkStore::with_settings(
                    paths.bookmarks.clone(),
                    paths.settings.clone(),
                );
                // It adds and never replaces: a bookmark of the same name stays.
                match bookmarks.restore_bookmark(bookmark) {
                    Ok(false) => {
                        let why = tr!("connect-dialog.bookmark-exists", "name" => v.name.as_str());
                        self.refuse_new_host(&why);
                    }
                    Ok(true) => {
                        self.preset_new = None;
                        self.close_modal();
                        self.note = tr!("status.host-added", "name" => &v.name.to_string());
                        self.refresh_tree();
                    }
                    Err(e) => self.refuse_new_host(&e.to_string()),
                }
            }
            panel::CANCEL => {
                self.preset_new = None;
                self.close_modal();
            }
            _ => {}
        }
    }

    /// Says why the **save-as-preset** form refused, and keeps it open.
    pub(crate) fn refuse_preset_save(&mut self, why: &str) {
        if let Some(dialog) = self.preset_save.as_mut() {
            dialog.refuse(why);
            let modal = dialog.modal();
            self.replace_modal(modal);
        }
        self.note = why.to_string();
    }

    /// Says why the **new-host** form refused, and keeps it open.
    pub(crate) fn refuse_new_host(&mut self, why: &str) {
        if let Some(dialog) = self.preset_new.as_mut() {
            dialog.refuse(why);
            let modal = dialog.modal();
            self.replace_modal(modal);
        }
        self.note = why.to_string();
    }
}
