use super::*;

/// What a connect reads from the settings, as one value: the connect settings and
/// the three values the connector closure used to capture at start
/// (`ssh.sftp_subsystem`, `sftp.mode`, `ssh.control_master`).
#[derive(Clone, Debug)]
pub struct ConnectSnapshot {
    /// The settings every session, tunnel and rotation is made with.
    pub connect: crate::connect::ConnectSettings,
    /// `ssh.sftp_subsystem`.
    pub sftp_subsystem: bool,
    /// `sftp.mode` (a bookmark's own pin wins over it at connect time).
    pub sftp_mode: String,
    /// `ssh.control_master`.
    pub control_master: bool,
}

impl ConnectSnapshot {
    /// Reads every connect setting from `settings`; `bookmarks` is the file a host's
    /// own legacy-algorithm answer lives in.
    pub fn from_settings(
        settings: &emuterra_session::Settings,
        bookmarks: std::path::PathBuf,
    ) -> Self {
        let legacy = emuterra_core::connect::LegacySetting::parse(
            settings
                .get("ssh.legacy_algorithms")
                .and_then(|v| v.as_str())
                .unwrap_or("auto"),
        );
        let connect = crate::connect::ConnectSettings {
            store_known_hosts: settings.bool_or_default("ssh.store_known_hosts"),
            changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::parse(
                settings.str_or_default("ssh.host_key_changed"),
            ),
            changed_key_hosts: emuterra_session::host_key_audit::parse_opt_in_hosts(
                settings.str_or_default("ssh.accept_and_log_hosts"),
            ),
            kbdint: crate::connect::KbdIntOptions {
                limits: emuterra_core::kbdint::limits_from_settings(settings),
                reuse_saved_password: settings.bool_or_default("ssh.kbdint.reuse_saved_password"),
            },
            agent: crate::connect::AgentOptions {
                forward_setting: emuterra_sshconf::ForwardPolicy::parse(
                    settings.str_or_default("ssh.forward_agent"),
                )
                .unwrap_or(emuterra_sshconf::ForwardPolicy::Ask),
            },
            max_depth: settings.num_or_default("ssh.jump_max_depth").max(1.0) as usize,
            legacy,
            legacy_per_host: settings.bool_or_default("ssh.allow_legacy_algorithms_per_host"),
            bookmarks: Some(bookmarks),
            max_auth_attempts: emuterra_core::connect::max_auth_attempts_from_settings(settings),
            connect_timeout: emuterra_core::connect::connect_timeout_from_settings(settings),
        };
        Self {
            connect,
            sftp_subsystem: settings.bool_or_default("ssh.sftp_subsystem"),
            sftp_mode: settings.str_or_default("sftp.mode").to_string(),
            control_master: settings.bool_or_default("ssh.control_master"),
        }
    }
}

/// The connect settings **as they are now**: shared between the window (which
/// refreshes them in `after_settings_write`) and the connector (which reads them
/// on every connect), so a saved `ssh.*` or `sftp.mode` value reaches the next
/// session without a restart.
#[derive(Clone, Debug)]
pub struct LiveConnect {
    shared: std::sync::Arc<std::sync::RwLock<ConnectSnapshot>>,
    bookmarks: std::path::PathBuf,
}

impl LiveConnect {
    /// The shared value, first read from `settings`.
    pub fn new(settings: &emuterra_session::Settings, bookmarks: std::path::PathBuf) -> Self {
        let first = ConnectSnapshot::from_settings(settings, bookmarks.clone());
        Self {
            shared: std::sync::Arc::new(std::sync::RwLock::new(first)),
            bookmarks,
        }
    }

    /// The values the next connect uses.
    pub fn current(&self) -> ConnectSnapshot {
        match self.shared.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn refresh(&self, settings: &emuterra_session::Settings) {
        let next = ConnectSnapshot::from_settings(settings, self.bookmarks.clone());
        match self.shared.write() {
            Ok(mut guard) => *guard = next,
            Err(poisoned) => *poisoned.into_inner() = next,
        }
    }
}

fn is_connect_key(key: &str) -> bool {
    key.starts_with("ssh.") || key == "sftp.mode"
}

/// The popup-help overrides: the `bool` entries of `ui-state.json`. The same
/// file also holds `dialog_geometry` (an object), which
/// is not an override and is neither read here nor lost by a write.
pub(super) fn read_popup_help_overrides(settings_path: &std::path::Path) -> BTreeMap<String, bool> {
    crate::dialog_window::read_ui_state(settings_path)
        .into_iter()
        .filter_map(|(key, value)| Some((key, value.as_bool()?)))
        .collect()
}

pub(super) fn write_popup_help_overrides(
    settings_path: &std::path::Path,
    overrides: &BTreeMap<String, bool>,
) {
    let mut state = crate::dialog_window::read_ui_state(settings_path);
    state.retain(|_, value| !value.is_boolean());
    for (key, value) in overrides {
        state.insert(key.clone(), serde_json::Value::Bool(*value));
    }
    crate::dialog_window::write_ui_state(settings_path, &state);
}

pub(super) fn popup_disclosure_state_path(settings_path: &std::path::Path) -> std::path::PathBuf {
    settings_path.with_file_name("popup-disclosures.json")
}

pub(super) fn read_popup_disclosure_overrides(
    settings_path: &std::path::Path,
) -> BTreeMap<String, bool> {
    std::fs::read(popup_disclosure_state_path(settings_path))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(super) fn write_popup_disclosure_overrides(
    settings_path: &std::path::Path,
    overrides: &BTreeMap<String, bool>,
) {
    let path = popup_disclosure_state_path(settings_path);
    let Some(parent) = path.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let temporary = path.with_extension("json.tmp");
    let Ok(bytes) = serde_json::to_vec(overrides) else {
        return;
    };
    if std::fs::write(&temporary, bytes).is_ok() {
        let _ = std::fs::rename(temporary, path);
    }
}
impl TerminalApp {
    /// Hands the window the settings the page shows and writes.
    ///
    /// **The caller resolves them**, for the reason [`Self::with_about`] does: the window
    /// owns no `Settings`, and `main.rs` has already loaded the file. Both builders are
    /// given the **same** `&Settings`, so there is one read of one file and the About
    /// panel's rows and the dialog's values cannot disagree.
    ///
    /// ## Only the image — the path is [`Self::with_settings_path`]'s
    ///
    /// There is **one** place a settings file's path enters this window, and it is the
    /// builder the sidebar's width already used. A second argument here would be the same
    /// fact twice, and the two could disagree: the page would name one file and write
    /// another. So this replaces the image and leaves the path alone, which also means the
    /// two builders may be called in either order.
    pub fn with_settings(mut self, settings: &emuterra_session::Settings) -> Self {
        self.settings = settings.clone();
        // Two values no other door hands over: the image policy (it was built from
        // the schema's defaults and never from the person's file) and the dialog
        // lists' height.
        self.image_config = crate::images::ImageConfig::from_settings(settings);
        crate::modal::install_list_rows(settings);
        self.follow_keygen_type();
        self
    }

    /// Hands the window the shared connect settings its connector reads per connect.
    pub fn with_live_connect(mut self, live: LiveConnect) -> Self {
        self.live_connect = Some(live);
        self
    }

    /// Opens the **Settings page** — the one door the three entry points share.
    ///
    /// ## One page per window
    ///
    /// A second *Settings* click **focuses** the page that is already there, exactly
    /// as the second click on a Home tab does: a window with two Settings tabs would
    /// be two models of one file, and the second one's OK would write over the first
    /// one's cancel.
    ///
    /// ## The terminal behind it
    ///
    /// The pane the person is looking at **now** is remembered as the page's
    /// terminal ([`Self::settings_behind`]) before the page's tab takes the strip —
    /// so a letter typed while the page is open reaches the shell the person came
    /// from, and opening the page sends it no byte and stops nothing.
    ///
    /// The page opens on **its own** category — the model's, which is the schema's
    /// default — so a second open does not re-decide where it was.
    pub fn show_settings_page(&mut self) -> bool {
        // The **transient view state** starts fresh every time the page is
        // opened: *Show technical names* is off again, and the raw key is not
        // something a person is shown by accident. Nothing is written: the
        // toggle is the page's, not a setting.
        self.settings_page.show_technical = false;
        if !self.settings_tab {
            self.settings_behind = self
                .active_pane_index()
                .and_then(|index| self.pane_id(index));
            self.settings_tab = true;
        }
        let Some(index) = self.settings_tab_index() else {
            return false;
        };
        self.focus = Focus::Settings;
        self.select_tab(index);
        self.request_redraw();
        true
    }

    /// Opens the page on **one named category** — the capture state's door.
    ///
    /// The category is the schema's own name (`sections::SECTIONS`), so a name the
    /// table does not know changes nothing and is refused — the same answer the
    /// retired panel's `set_section` gave. `false` when the page could not open or
    /// the name is not a category.
    pub fn show_settings_page_section(&mut self, category: &str) -> bool {
        if !self.show_settings_page() {
            return false;
        }
        let Some(index) = emuterra_session::sections::SECTIONS
            .iter()
            .position(|name| *name == category)
        else {
            return false;
        };
        self.settings_page.category = index;
        self.settings_page.selected_row = None;
        self.settings_page.scroll = 0;
        // The strip is asked to show it: the layout clamps this to the last window
        // that shows the last tab, so a category the strip fits leaves the scroll at
        // zero by itself.
        self.settings_page.tab_scroll = index;
        self.request_redraw();
        true
    }

    /// The **tab index** of the Settings page, when its tab is in the strip.
    pub fn settings_tab_index(&self) -> Option<usize> {
        // The page's tab is **after** the sessions, so its index is the count
        // of what comes before it — Home and the session tabs. It is written
        // this way and not as "the last tab", because the Files page's tab
        // sits **after** this one, and a page's index that moved when another
        // page opened would move the page under the pointer.
        self.settings_tab
            .then(|| usize::from(self.home_tab()) + self.tabs.len())
    }

    /// Whether the page's tab is the one showing — the question the painter, the hit
    /// map and the a11y tree all ask before they draw or name a page.
    pub fn settings_page_is_shown(&self) -> bool {
        self.settings_tab && Some(self.active_tab) == self.settings_tab_index()
    }

    /// Closes the page's **tab** (its cross, `Ctrl+W` on it, and OK's leave).
    ///
    /// ## What it does to the pending values: **nothing**
    ///
    /// They survive the trip: the model lives with the window, and a
    /// reopened page brings them back. **Cancel** is the door that discards them, and
    /// it is the person's own choice — which is why the cross asks nothing: a
    /// question about unsaved changes would be a question about nothing when the
    /// changes are still there.
    pub fn close_settings_tab(&mut self) -> bool {
        let Some(index) = self.settings_tab_index() else {
            return false;
        };
        self.settings_tab = false;
        // An edit in flight is **kept as a pending value**: the pending
        // values survive the trip and a typed number must not vanish with the
        // tab. It is not written — only Apply/OK write.
        self.commit_settings_edit();
        if self.active_tab == index {
            self.active_tab = crate::tabs::active_after_close(
                self.home_tab(),
                self.tabs.len(),
                // The pages the strip held **before** the close: the Settings
                // page is closing and it is still there.
                crate::tabs::Pages {
                    settings: true,
                    files: self.files_tab,
                    help: self.help_tab,
                    diagnostics: self.diagnostics.is_some(),
                    commands: self.commands_page.is_some(),
                    // The **form page** is in the strip while it is open —
                    // and it is not the page being closed here, so it keeps
                    // its own place.
                    form: self.pages().form,

                    // The **Hosts page** and the **Keybindings page** are
                    // in the strip while they are open.
                    hosts: self.hosts_page.is_some(),
                    keybindings: self.keybindings_page.is_some(),
                },
                self.active_tab,
                index,
            );
        }
        if self.focus == Focus::Settings {
            self.focus = Focus::Terminal;
        }
        // The strip's cursor cannot stay on a tab that went.
        let count = self.tab_count();
        self.tab_cursor = self
            .tab_cursor
            .map(|cursor| cursor.min(count.saturating_sub(1)));
        self.request_redraw();
        true
    }

    /// One key press while the **Settings page** has the keyboard. Whether the page
    /// wanted it.
    ///
    /// ## The rule, and where it comes from
    ///
    /// `false` is therefore not a refusal to be fixed but the answer that makes the
    /// page not a keyboard trap: with the categories focused a letter is the shell's,
    /// and with the search field focused it is the field's.
    ///
    /// The decision of *which* key is which is [`crate::settings_page::page_key`]'s —
    /// one function with tests, rather than the same branches spread through the
    /// event loop.
    pub fn settings_page_press(&mut self, key: emuterra_termcore::Key) -> bool {
        use crate::settings_page::{PageFocus, PageKey, PageWidget};
        if !self.settings_page_is_shown() {
            return false;
        }
        // The **colour sheet** (settings-input **T4**) is the page's topmost
        // popup: it owns the keyboard while it is open, so the page's own keys
        // never reach the row behind it.
        if self.settings_page.colour.is_some() {
            return self.settings_colour_press(key);
        }
        if self.select_popup_press(&key) {
            return true;
        }
        let field_has_keyboard =
            self.settings_page.edit.is_some() || self.settings_page.focus == PageFocus::Search;
        if field_has_keyboard {
            if let Some(chord) = field_chord(key) {
                let note = if let Some(edit) = self.settings_page.edit.as_mut() {
                    apply_field_chord(&mut edit.field, chord, self.clipboard.as_mut())
                } else {
                    apply_field_chord(
                        &mut self.settings_page.search,
                        chord,
                        self.clipboard.as_mut(),
                    )
                };
                if let Some(note) = note.note {
                    self.note = note;
                }
                if self.settings_page.edit.is_none() {
                    self.settings_page.clear_hit_selection();
                }
                return true;
            }
            if key.shift && !key.ctrl && !key.alt {
                let field = if let Some(edit) = self.settings_page.edit.as_mut() {
                    Some(&mut edit.field)
                } else if self.settings_page.focus == PageFocus::Search {
                    Some(&mut self.settings_page.search)
                } else {
                    None
                };
                if let Some(field) = field {
                    match key.code {
                        emuterra_termcore::KeyCode::Left => field.select_left(),
                        emuterra_termcore::KeyCode::Right => field.select_right(),
                        emuterra_termcore::KeyCode::Home => field.select_home(),
                        emuterra_termcore::KeyCode::End => field.select_end(),
                        _ => {}
                    }
                    if self.settings_page.edit.is_none() {
                        self.settings_page.clear_hit_selection();
                    }
                    if matches!(
                        key.code,
                        emuterra_termcore::KeyCode::Left
                            | emuterra_termcore::KeyCode::Right
                            | emuterra_termcore::KeyCode::Home
                            | emuterra_termcore::KeyCode::End
                    ) {
                        return true;
                    }
                }
            }
        }
        // A list editor (one entry per line) has the keys of a text box:
        // `Enter` starts a new line, `Up`/`Down` move between lines and `Tab`
        // is what finishes the edit (`Esc` abandons it).
        if let Some(edit) = self.settings_page.edit.as_mut() {
            if crate::settings_page::list_editor_rows(edit.key).is_some() && !key.ctrl && !key.alt {
                let by_chars = |t: &str| t.chars().count() as f32;
                match key.code {
                    emuterra_termcore::KeyCode::Enter => {
                        edit.field.insert('\n');
                        return true;
                    }
                    emuterra_termcore::KeyCode::Up => {
                        edit.field.move_line_by(-1, key.shift, &by_chars, f32::MAX);
                        return true;
                    }
                    emuterra_termcore::KeyCode::Down => {
                        edit.field.move_line_by(1, key.shift, &by_chars, f32::MAX);
                        return true;
                    }
                    emuterra_termcore::KeyCode::Tab => {
                        self.commit_settings_edit();
                        return true;
                    }
                    _ => {}
                }
            }
        }
        let effect = crate::settings_page::page_key(
            self.settings_page.focus,
            self.settings_page.edit.is_some(),
            &key,
        );
        match effect {
            PageKey::Pass => return false,
            PageKey::Take => {}
            PageKey::Left | PageKey::Right => {
                // With a row focused and no edit open, these never
                // arrive — `page_key` answers `Pass`, so they reach the shell as
                // `readline`'s word movement (and every full-screen program's own).
                // The three cases that do arrive are the caret's inside an open edit,
                // the caret's in the search field, and the category strip.
                if let Some(edit) = self.settings_page.edit.as_mut() {
                    // The caret is the **field's**, so the page
                    // asks the field and walks no text of its own.
                    if effect == PageKey::Left {
                        edit.field.left();
                    } else {
                        edit.field.right();
                    }
                } else if self.settings_page.focus == PageFocus::Search {
                    // The search is the same field, so its caret
                    // moves through the same calls and the page holds no second text
                    // model to keep in step.
                    if effect == PageKey::Left {
                        self.settings_page.search.left();
                    } else {
                        self.settings_page.search.right();
                    }
                } else if self.settings_page.focus == PageFocus::Categories {
                    self.commit_settings_edit();
                    // The **list** has the keyboard now: the selected section
                    // wears the focus ring while the list is the focused
                    // region.
                    self.settings_page.nav_focused = true;
                    let last = emuterra_session::sections::SECTIONS.len().saturating_sub(1);
                    let step: isize = if effect == PageKey::Left { -1 } else { 1 };
                    let now = self.settings_page.category as isize;
                    self.settings_page.category = (now + step).clamp(0, last as isize) as usize;
                    self.settings_page.selected_row = None;
                    self.settings_page.scroll = 0;
                    // The strip follows the category: the layout clamps the request
                    // to a window that can show it.
                    self.settings_page.tab_scroll = self.settings_page.category;
                    // Keyboard focus keeps the selected category in the list.
                    let layout = self.settings_page_layout();
                    if let Some(scroll) = layout.nav.scroll_to_show(self.settings_page.category) {
                        self.settings_page.nav_scroll = scroll;
                    }
                }
            }
            PageKey::Up | PageKey::Down => {
                let step: isize = if effect == PageKey::Up { -1 } else { 1 };
                if self.settings_page.focus == PageFocus::Rows {
                    if self.settings_page.move_selection(&self.settings, step) {
                        let turn = if step < 0 {
                            crate::settings_page::PageTurn::Up
                        } else {
                            crate::settings_page::PageTurn::Down
                        };
                        self.reveal_settings_row(turn);
                    }
                } else if self.settings_page.focus == PageFocus::Search {
                    // While the search field has the caret the
                    // arrows walk the **hit list's** selection. The list is drawn
                    // (`layout.hit_rows`) only while a hit fits, and the selection is
                    // an index into the same answer.
                    self.settings_page.move_hit_selection(step);
                }
            }
            // `Tab` is the **page's** while the page has the
            // focus — the same rule the panel this page replaces had
            // (`modal.rs`'s `cycle_focus`) — so it walks the page's stops and never
            // becomes a byte for the shell behind it.
            PageKey::Next | PageKey::Previous => {
                let step: isize = if effect == PageKey::Next { 1 } else { -1 };
                if self.settings_page.cycle_focus(&self.settings, step) {
                    // A row stop has to be visible: the layout is the one place
                    // that knows how many rows fit, and the page turns the way the
                    // focus moved so the ring moves with it.
                    if self.settings_page.focus == PageFocus::Rows {
                        let turn = if step < 0 {
                            crate::settings_page::PageTurn::Up
                        } else {
                            crate::settings_page::PageTurn::Down
                        };
                        self.reveal_settings_row(turn);
                    }
                }
            }
            PageKey::Activate => match self.settings_page.focus {
                // The categories step into their rows — the page's reading order.
                PageFocus::Categories => {
                    self.settings_page.focus = PageFocus::Rows;
                    self.settings_page.nav_focused = false;
                    if self.settings_page.selected_row.is_none() {
                        let _ = self.settings_page.move_selection(&self.settings, 0);
                        self.reveal_settings_row(crate::settings_page::PageTurn::Down);
                    }
                }
                // The search's `Enter` jumps to its **selected** hit, and to the **first** one when nothing is selected. The
                // schema's order is the answer's order.
                PageFocus::Search => {
                    if self.settings_page.edit.is_none() {
                        let key = match self.settings_page.selected_hit() {
                            Some(hit) => Some(hit.key),
                            None => self.settings_page.hits().first().map(|hit| hit.key),
                        };
                        if let Some(key) = key {
                            if self.open_settings_hit(key) {
                                self.settings_page.focus = PageFocus::Rows;
                                self.settings_page.nav_focused = false;
                            }
                        }
                    } else {
                        self.commit_settings_edit();
                    }
                }
                PageFocus::Rows => {
                    if self.settings_page.edit.is_some() {
                        self.commit_settings_edit();
                    } else {
                        self.activate_settings_row(PageWidget::Field);
                    }
                }
                // A focused foot button is pressed by `Enter` or `Space` — a stop of
                // the tab order a person can reach and not press would be a control
                // that does nothing.
                PageFocus::Buttons(button) => {
                    self.press_settings_button(button);
                }
            },
            PageKey::Text(c) => {
                if let Some(edit) = self.settings_page.edit.as_mut() {
                    edit.field.insert(c);
                } else if self.settings_page.focus == PageFocus::Search {
                    // The field's insert, at the caret: the page types through the
                    // field and not into a `String` of its own.
                    self.settings_page.search.insert(c);
                    self.settings_page.clear_hit_selection();
                }
            }
            PageKey::Backspace => {
                if let Some(edit) = self.settings_page.edit.as_mut() {
                    edit.field.backspace();
                } else if self.settings_page.focus == PageFocus::Search {
                    self.settings_page.search.backspace();
                    self.settings_page.clear_hit_selection();
                }
            }
            PageKey::Delete => {
                if let Some(edit) = self.settings_page.edit.as_mut() {
                    edit.field.delete();
                } else if self.settings_page.focus == PageFocus::Search {
                    self.settings_page.search.delete();
                    self.settings_page.clear_hit_selection();
                }
            }
            PageKey::Home => {
                if let Some(edit) = self.settings_page.edit.as_mut() {
                    edit.field.home();
                } else if self.settings_page.focus == PageFocus::Search {
                    self.settings_page.search.home();
                }
            }
            PageKey::End => {
                if let Some(edit) = self.settings_page.edit.as_mut() {
                    edit.field.end();
                } else if self.settings_page.focus == PageFocus::Search {
                    self.settings_page.search.end();
                }
            }
            PageKey::Leave => {
                if self.settings_page.edit.is_some() {
                    // `Esc` abandons the edit: the field goes back to what the row
                    // holds, and nothing is pending from the typing.
                    self.settings_page.edit = None;
                    // And the capture dies with the edit — the belt below the
                    // door: while a capture is armed `Esc` is the
                    // **capture's** and never reaches here, so this arm
                    // closes the case where the edit was already disarmed.
                    self.settings_page.capture = None;
                } else if self.settings_page.focus == PageFocus::Search {
                    // The search field's `Esc` closes the search — the query goes and
                    // the hits' plate with it — and the keyboard returns to the
                    // category tabs. A second `Esc` gives it back to the terminal.
                    self.settings_page.search.clear();
                    self.settings_page.clear_hit_selection();
                    self.settings_page.focus = PageFocus::Categories;
                } else if matches!(
                    self.settings_page.focus,
                    PageFocus::Rows | PageFocus::Buttons(_)
                ) {
                    self.settings_page.focus = PageFocus::Categories;
                } else {
                    // The categories give the keyboard back to the terminal — the
                    // tree's own `Esc`. The key does **not** reach the shell on this
                    // press: a person leaving a region has not asked their shell for
                    // anything. The **rule** is the window's own, so every page answers `Esc` the same way.
                    self.page_escape();
                }
            }
        }
        self.request_redraw();
        true
    }

    /// `Enter` (or a click) on the selected row's control.
    ///
    /// A checkbox is **toggled**, a select **opens its list** and a field opens
    /// its **edit** — the three controls the page draws, each with the one thing
    /// its key does. Every value goes through
    /// [`crate::settings_page::SettingsPage::edit_row`], so the row's verdict and the
    /// batch's verdict are the same judgement.
    ///
    /// ## Why a select **opens** and does not **step**
    ///
    /// Because a select is a **drop-down** in this window — it is drawn with the
    /// drop-down's arrow, and a control that looks like a list and cycles to
    /// its next value is a control nobody can predict. Every select in the
    /// window opens **the same list** ([`crate::chrome::dropdown`]): click
    /// opens, the arrows move, `Enter` or a click picks and `Esc` closes.
    pub(super) fn activate_settings_row(&mut self, _widget: crate::settings_page::PageWidget) {
        use crate::settings_page::PageWidget;
        let settings = self.settings.clone();
        let Some(index) = self.settings_page.selected_row.and_then(|key| {
            self.settings_page
                .row_keys(&settings)
                .iter()
                .position(|row_key| *row_key == key)
        }) else {
            return;
        };
        let Some(row) = self.settings_page.row_at(&settings, index) else {
            return;
        };
        match row.widget {
            PageWidget::CheckBox => {
                let next = if row.value() == "true" {
                    "false"
                } else {
                    "true"
                };
                self.settings_page.edit_row(row.key, next, &row.current);
            }
            PageWidget::Combo | PageWidget::FontSelect => self.toggle_select_popup(row.key),
            PageWidget::Field => {
                let opened = self.settings_page.begin_edit(&settings);
                if opened && crate::settings_page::is_colour_key(row.key) && !row.is_modified() {
                    let drawn = crate::settings_page::effective_colour_hex(
                        &self.chrome,
                        &self.settings,
                        row.key,
                        row.value(),
                    );
                    if let Some(edit) = self.settings_page.edit.as_mut() {
                        edit.field = crate::field::Field::with_text(&drawn);
                        edit.field.select_all();
                        edit.shown = Some(drawn);
                    }
                }
                // **Arming** (armed by
                // clicking the shortcut field): a row whose key the binding
                // table knows opens its edit **with the capture listening** —
                // the shared machine, armed with the schema's own
                // `keyboard.chord_timeout_ms`. Any other field row drops a
                // stale capture: the edit is the capture's home, and this row
                // has none.
                if opened {
                    if emuterra_session::keybinds::action_of_key(row.key).is_some() {
                        let timeout = self.chord_timeout();
                        self.settings_page.capture = Some(crate::settings_page::RowCapture {
                            key: row.key,
                            machine: emuterra_session::keybinds::Capture::armed(timeout),
                        });
                        self.note = tr!(
                            "settings-page.capturing",
                            "label" => &crate::setting_labels::label_for(row.key)
                        )
                        .to_string();
                    } else {
                        self.settings_page.capture = None;
                    }
                }
            }
        }
    }

    /// Opens the select of `key` (asking for the installed families the first
    /// time a **font** select asks), or closes it when it is the one that is
    /// open.
    ///
    /// ## The one list
    ///
    /// The list is the window's own dropdown ([`crate::chrome::dropdown`]): the
    /// schema's `allowed` choices and the installed families are the same kind
    /// of list, and a select that opened a list of its own would be a second
    /// answer to "what does this select show".
    pub(super) fn toggle_select_popup(&mut self, key: &'static str) {
        // A select's list is a keyboard of its own (arrows, `Enter`, `Esc`),
        // and the page has **one** keyboard: opening or closing a popup
        // disarms the shortcut capture.
        self.settings_page.capture = None;
        if self
            .settings_page
            .popup
            .as_ref()
            .is_some_and(|open| open.key == key)
        {
            self.settings_page.popup = None;
            return;
        }
        let settings = self.settings.clone();
        let Some(row) = self
            .settings_page
            .row_keys(&settings)
            .iter()
            .position(|row_key| *row_key == key)
            .and_then(|index| self.settings_page.row_at(&settings, index))
        else {
            return;
        };
        // A **font** select needs the installed families, and they are read
        // lazily: the ask happens here and the answer is taken when it is
        // ready. Every other select has its options in the schema.
        if row.widget == crate::settings_page::PageWidget::FontSelect {
            self.font_families.request();
            self.take_font_families();
        }
        let current = row.value().to_string();
        let options =
            crate::settings_page::select_options(&row, self.settings_page.families.as_deref());
        let selected = options
            .iter()
            .position(|option| option.value == current)
            .unwrap_or(0);
        self.settings_page.popup = Some(crate::settings_page::SelectPopup {
            key,
            list: crate::chrome::Dropdown::open(selected),
        });
        self.reveal_select_popup();
        self.request_redraw();
    }

    /// Keeps the highlighted option of the open select on its list.
    pub(super) fn reveal_select_popup(&mut self) {
        let layout = self.settings_page_layout();
        let (Some(popup), Some(open)) = (layout.popup.as_ref(), self.settings_page.popup.as_mut())
        else {
            return;
        };
        if let Some(scroll) = popup.scroll_to_show(open.list.selected) {
            open.list.scroll = scroll;
        } else {
            open.list.scroll = popup.scroll;
        }
    }

    /// Writes option `index` of the open select through the page's one
    /// judgement ([`crate::settings_page::SettingsPage::edit_row`]) and closes it.
    pub(super) fn choose_select_option(&mut self, index: usize) {
        let layout = self.settings_page_layout();
        let Some(open) = self.settings_page.popup.take() else {
            return;
        };
        let Some(option) = layout
            .popup
            .as_ref()
            .and_then(|popup| popup.options.get(index))
        else {
            return;
        };
        let settings = self.settings.clone();
        let current = self
            .settings_page
            .row_keys(&settings)
            .iter()
            .position(|row_key| *row_key == open.key)
            .and_then(|at| self.settings_page.row_at(&settings, at))
            .map(|row| row.current)
            .unwrap_or_default();
        self.settings_page
            .edit_row(open.key, &option.value, &current);
        self.request_redraw();
    }

    /// The keys of an open select; `true` when it took the key.
    ///
    /// The list owns the keyboard while it is open: the arrows move the
    /// highlight, `Enter` chooses, `Esc` closes and every other key is
    /// swallowed — a letter typed at an open list is a letter typed at nothing.
    pub(super) fn select_popup_press(&mut self, key: &emuterra_termcore::Key) -> bool {
        use crate::chrome::DropdownAction;
        let Some(open) = self.settings_page.popup.as_ref() else {
            return false;
        };
        let layout = self.settings_page_layout();
        if layout.popup.is_none() {
            // Its row is off the page (another category, a scroll): the list is
            // gone and must not keep the keyboard.
            self.settings_page.popup = None;
            return false;
        }
        let count = layout.popup.as_ref().map_or(0, |popup| popup.options.len());
        let visible = layout
            .popup
            .as_ref()
            .map_or(1, |popup| popup.visible.max(1));
        let action = crate::chrome::dropdown_key(key, count, visible, open.list.selected);
        match action {
            DropdownAction::Close => {
                self.settings_page.popup = None;
                self.request_redraw();
            }
            DropdownAction::Pick(index) => self.choose_select_option(index),
            DropdownAction::Move(index) => {
                if let Some(open) = self.settings_page.popup.as_mut() {
                    open.list.selected = index;
                }
                self.reveal_select_popup();
                self.request_redraw();
            }
            // The list owns the keyboard: the key is swallowed.
            DropdownAction::Pass => {}
        }
        true
    }

    /// A click while a select's list is open: on an option it chooses it, on the
    /// list's frame it does nothing, anywhere else it closes the list. Returns
    /// `true` when the click is spent.
    pub(super) fn select_popup_click(&mut self, x: f32, y: f32) -> bool {
        if self.settings_page.popup.is_none() {
            return false;
        }
        let layout = self.settings_page_layout();
        match layout.popup.as_ref() {
            Some(popup) if popup.contains(x, y) => {
                if let Some(index) = popup.option_at(x, y) {
                    self.choose_select_option(index);
                }
            }
            _ => {
                self.settings_page.popup = None;
                self.request_redraw();
            }
        }
        true
    }

    /// Commits the field being typed into, through
    /// [`crate::settings_page::SettingsPage::edit_row`].
    ///
    /// The **on-disk value** the row carried when the edit opened is what tells the
    /// page whether the typed text is a change (`pending_value`'s rule), and it was
    /// read then: re-reading the file here would be a second answer to "what did the
    /// person start from". The text is the **field's** value, so the
    /// page and the painter read one answer.
    pub(super) fn commit_settings_edit(&mut self) {
        let Some(edit) = self.settings_page.edit.take() else {
            return;
        };
        // The capture **dies with the edit**: a commit, a category step, a
        // tab close or an OK that flushes the field all end the listening
        // too — no capture is left armed on a row whose field went closed.
        self.settings_page.capture = None;
        // A list editor's text is its entries: blank lines and the spaces around
        // an entry are not part of the list.
        let text = if crate::settings_page::list_editor_rows(edit.key).is_some() {
            edit.field
                .value()
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            edit.field.value().to_string()
        };
        if edit.shown.as_deref() == Some(text.as_str()) {
            return;
        }
        self.settings_page.edit_row(edit.key, &text, &edit.current);
    }

    /// A press while the Settings page's shortcut capture is **listening**.
    ///
    /// While a binding row's field is armed, **every** press belongs to the
    /// capture: `press_at` asks this **beside the Keybindings panel's capture
    /// and before it**, ahead of the window-global allowlist, the field's own
    /// keys and chords, `settings_page_press`, `action_for` and the shell —
    /// so `Ctrl+Shift+Q` fills the draft and types nothing, `Ctrl+Q`
    /// is captured and does not quit, `F1` does not open Help, and
    /// `Ctrl+V` is captured and not pasted. `true` is "the capture had the
    /// keyboard": the caller must not hand the press to anyone else.
    pub fn settings_capture_press(&mut self, key: emuterra_termcore::Key) -> bool {
        self.settings_capture_press_at(key, std::time::Instant::now())
    }

    /// [`Self::settings_capture_press`] with the moment the press happened
    /// at, so the chord's timeout is a test argument and not a sleep — the
    /// same shape the panel's public `keybindings_expire` has for the same
    /// reason.
    pub fn settings_capture_press_at(
        &mut self,
        key: emuterra_termcore::Key,
        now: std::time::Instant,
    ) -> bool {
        if !self.capture_is_listening() {
            // The guard is the belt to the disarm doors: a stale capture
            // never swallows a press on another surface, and leaving the
            // page or opening a popup disarms it here too.
            self.settings_page.capture = None;
            return false;
        }
        let Some(step) = capture_step(&key) else {
            // A press the window can name no step for — a **pure modifier**
            // (the `F(0)` sentinel), `menu` — changes nothing and goes
            // nowhere.
            return true;
        };
        let row_key = self
            .settings_page
            .capture
            .as_ref()
            .map(|capture| capture.key)
            .unwrap_or_default();
        use emuterra_session::keybinds::Captured;
        let machine = &mut self
            .settings_page
            .capture
            .as_mut()
            .expect("listening")
            .machine;
        match machine.press(step, now) {
            Captured::Ignored => {
                // `Enter`, `Tab` and `BackTab` belong to the page around the
                // field and are never recorded; the **manual route** is how
                // they stay assignable.
            }
            Captured::Cancelled => {
                // `Esc` cancels the **capture** and leaves the field's text
                // edit open with the row's value still selected.
                self.settings_page.capture = None;
                self.note = tr!("keybindings-dialog.cancelled").to_string();
            }
            Captured::Pending => {
                let step = self
                    .settings_page
                    .capture
                    .as_ref()
                    .and_then(|capture| capture.pending_step())
                    .unwrap_or_default();
                // The same sentence the panel shows — one machine, one
                // vocabulary.
                self.note = crate::keybindings_page::pending_sentence(&step);
            }
            Captured::Done(sequence) => {
                self.settings_capture_done(row_key, sequence);
            }
        }
        self.request_redraw();
        true
    }

    /// The pending first step's timeout — called every frame from `tick`,
    /// beside the panel's own [`Self::keybindings_expire`]: a first step
    /// nobody completed is the whole sequence (the existing chord timeout,
    /// `keyboard.chord_timeout_ms` — no new schema key).
    pub fn settings_capture_expire(&mut self, now: std::time::Instant) {
        if !self.capture_is_listening() {
            self.settings_page.capture = None;
            return;
        }
        let Some(sequence) = self
            .settings_page
            .capture
            .as_mut()
            .and_then(|capture| capture.machine.expire(now))
        else {
            return;
        };
        let row_key = self
            .settings_page
            .capture
            .as_ref()
            .map(|capture| capture.key)
            .unwrap_or_default();
        self.settings_capture_done(row_key, sequence);
        self.request_redraw();
    }

    /// Whether the capture may own the keyboard: the Settings page is the
    /// shown tab and has the focus, no modal is over it, and a row's capture
    /// is armed on the edit that is open.
    fn capture_is_listening(&self) -> bool {
        self.focus == Focus::Settings
            && self.settings_page_is_shown()
            && self.modal.is_none()
            && self.settings_page.capture.as_ref().is_some_and(|capture| {
                self.settings_page
                    .edit
                    .as_ref()
                    .is_some_and(|edit| edit.key == capture.key)
            })
    }

    /// The completed sequence, refused or inserted.
    ///
    /// The refusal comes **here**, at insert time, and not two steps later at
    /// *Apply* (the capture analysis' F9): the row's own grammar first —
    /// `is_sequence` for the fifty-six, `invert_sequence` for
    /// `sftp.invert_key`, so the palette's chord `ctrl+shift+i` is refused
    /// for that row at capture — then **both** conflict rules the
    /// union names: an identical sequence another overlapping action holds
    /// and a chord whose first step is another action's whole
    /// binding. A refusal **names the owner**, the field
    /// is not filled, and the capture keeps listening.
    ///
    /// On accept the sequence **replaces the selection in the draft** — the
    /// page's own `Enter` commits it through `edit_row`, and only *Apply*
    /// writes the file: the page's transaction and its *Cancel* keep working
    /// (F10), and the field stays editable so the person can still correct
    /// the text by hand.
    fn settings_capture_done(
        &mut self,
        row_key: &'static str,
        sequence: emuterra_session::keybinds::Sequence,
    ) {
        use emuterra_session::keybinds::format_sequence;
        let spelled = format_sequence(&sequence);
        match self.offer_captured_sequence(row_key, &spelled) {
            Ok(()) => {
                self.settings_page.capture = None;
                self.note = tr!(
                    "settings-page.captured",
                    "label" => &crate::setting_labels::label_for(row_key),
                    "sequence" => &spelled
                )
                .to_string();
            }
            Err(why) => {
                self.note = why;
            }
        }
    }

    /// The insert-time judgement of [`Self::settings_capture_done`], split out
    /// so the refusal sentences have one home.
    fn offer_captured_sequence(&mut self, row_key: &str, sequence: &str) -> Result<(), String> {
        use emuterra_session::keybinds;
        // The row's grammar: the **one** judgement the CLI, the schema and the
        // page's own `edit_row` already share. Str keys of this grammar are
        // never clamped, so only a refusal answers "not a sequence".
        if let emuterra_session::ValueOutcome::Refused(why) =
            emuterra_session::check_value(row_key, sequence)
        {
            return Err(tr!(
                "settings-page.capture-refused",
                "why" => &why.to_string()
            )
            .to_string());
        }
        let Some(row) = keybinds::action_of_key(row_key) else {
            // Not a binding row: no action, nothing to record. The arm only
            // ever sets a capture on table rows, so this is a defect's voice
            // and not a refusal the person can fix.
            return Err(tr!(
                "keybindings-dialog.no-such-action",
                "action" => row_key
            )
            .to_string());
        };
        let table = keybinds::bindings(&self.settings, self.settings_path.as_deref());
        if let Some(owner) = keybinds::conflicting_owner(&table, row.action, sequence) {
            return Err(crate::keybindings_page::conflict_sentence(sequence, owner));
        }
        if let Some(owner) = keybinds::conflicting_chord_prefix(&table, row.action, sequence) {
            return Err(crate::keybindings_page::conflict_sentence(sequence, owner));
        }
        if let Some(edit) = self
            .settings_page
            .edit
            .as_mut()
            .filter(|edit| edit.key == row_key)
        {
            // The captured sequence **replaces the selection in the draft** —
            // the value the edit opened with, selected, so
            // the recording behaves like the first key a person types.
            edit.field.select_all();
            edit.field.insert_str(sequence);
        }
        Ok(())
    }

    /// Scrolls the page so the selected row is on it.
    ///
    /// The number comes from the **frame's own** layout
    /// ([`crate::settings_page::PageLayout::scroll_to_show`]), which is the one place
    /// that knows how many rows fit; a second arithmetic here would be a scroll that
    /// disagrees with the scrollbar beside it.
    ///
    /// The **turn** is the way the focus moved: a `Tab` down turns the page down
    /// and a `Tab` up turns it up, so the row that was focused is never left
    /// standing in the same place on the page — a ring that stands still says
    /// nothing about where the keyboard is.
    pub(super) fn reveal_settings_row(&mut self, turn: crate::settings_page::PageTurn) {
        let Some(key) = self.settings_page.selected_row else {
            return;
        };
        let settings = self.settings.clone();
        let Some(index) = self
            .settings_page
            .row_keys(&settings)
            .iter()
            .position(|row_key| *row_key == key)
        else {
            return;
        };
        let layout = self.settings_page_layout();
        if let Some(scroll) = layout.scroll_to_show(index, turn) {
            self.settings_page.scroll = scroll;
        }
    }

    /// The page's own layout for the window's current size, measured once per caller.
    pub fn settings_page_layout(&self) -> crate::settings_page::PageLayout {
        let l = chrome::layout(self.last_size, &self.chrome);
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        let category = emuterra_session::sections::SECTIONS
            .get(self.settings_page.category)
            .copied()
            .unwrap_or("");
        let groups = self.settings_page.rows(category, &self.settings);
        crate::settings_page::page_layout(
            &l.terminal,
            &m,
            &self.chrome,
            &self.settings,
            &self.settings_page,
            &groups,
        )
    }
}
impl TerminalApp {
    /// Applies one setting the way `emt config set` does, and says whether it did.
    ///
    /// ## Why the window still has this door
    ///
    /// It was the Settings **panel's** single-key path (the panel pressed `Enter` on a
    /// row), and the panel is retired. The door stays because it is not the panel's: it
    /// is *"apply one value the way the shell does"*, and the proofs of other slices —
    /// the theme repaint, the syntax definition, the splitter's width — drive the window
    /// through it. The page's own write is [`Self::write_settings_page`], one batch
    /// through `Settings::update_many`; both go to the **one** writer,
    /// [`emuterra_session::Settings::update`] / `update_many`, so there is no second
    /// answer to "which file does the write go to".
    ///
    /// ## Three things happen, in this order, and only on success
    ///
    /// 1. the **file** is written through [`Self::persist`] — `Settings::update`, the
    ///    CLI's own locked read-set-write;
    /// 2. the **image** the page shows moves to the value just written, inside the same
    ///    call, so a refusal cannot leave the page offering a value the file does not
    ///    hold;
    /// 3. [`Self::after_settings_write`] re-resolves the chrome, the icons and the
    ///    syntax and asks for a redraw — the **one** home of the side effects, shared
    ///    with the page's batch.
    ///
    /// The note names the key, because "settings not saved" without the key sends a
    /// reader to the file to find out which of the twelve they typed into; a refused
    /// write also names the file it tried.
    pub fn apply_setting(&mut self, key: &str, value: &str) -> bool {
        let file = self.settings_path.clone();
        match self.persist_refusal(key, value) {
            Ok(()) => {}
            Err(refusal) => {
                // The refusal is in the **parts**, so the path can be added
                // beside it without reading a sentence back out of a
                // translated note — and without asking the note whether it
                // happens to contain an English word.
                self.note = match (&file, &refusal) {
                    (Some(path), SettingsRefusal::Refused { key, reason }) => tr!(
                        "status.settings-not-saved-tried",
                        "note" => &tr!("status.settings-not-saved-key", "key" => key, "e" => reason),
                        "path" => &path.display().to_string()
                    ),
                    _ => refusal.note(),
                };
                return false;
            }
        }
        // The image moves **after** the file, and only on success. `update` just ran
        // the same validation against the same key and the same string, so a failure
        // here would be a defect rather than a refusal — the row says so rather than
        // the window panicking.
        if let Err(why) = self.settings.set(key, value) {
            self.note = tr!("status.saved-not-shown", "key" => key, "why" => &why.to_string());
            return false;
        }
        let note = self.after_settings_write(&[key]);
        // The **fault** is on the status strip, beside the key that was applied: the
        // guide says the strip says what is wrong with a definition, and a sentence
        // printed to stderr is not the strip.
        let mut said = format!("{key} = {value}");
        if let Some(why) = note {
            said = tr!("status.setting-said-with-why", "said" => &said, "why" => &why);
        }
        self.note = said;
        true
    }

    /// **OK** — writes the page's pending values in **one** batch, records that the page may
    /// be left **only** when nothing is left to commit, and says whether it wrote anything.
    ///
    /// The pending values are cleared for the keys the writer **wrote**; a
    /// refused key keeps its value and the CLI's sentence, so the person can fix
    /// it and commit again.
    ///
    /// The page does not close itself here.
    ///
    /// The condition is the page's own [`SettingsPage::is_dirty`] and not the
    /// write's return value. A refused key and a window with no
    /// settings file both leave pending values, and a page that may be left with
    /// a pending value throws it away — so those two keep the page. The flag is
    /// set **after** the write, from what is left, and it is never a leftover
    /// from an earlier OK: [`Self::settings_apply`] and [`Self::settings_cancel`]
    /// clear it, because both said *stay*.
    ///
    /// [`SettingsPage::leave_requested`]: crate::settings_page::SettingsPage::leave_requested
    pub fn settings_commit(&mut self) -> bool {
        // A field that is still being typed into counts: OK used to
        // drop the text that only `Enter` committed.
        self.commit_settings_edit();
        let wrote = self.write_settings_page();
        // The write has removed every key it wrote and kept the refused ones, so
        // "nothing left to commit" is the page's state and not a second account
        // of what the write did.
        self.settings_page.leave_requested = !self.settings_page.is_dirty();
        // OK that stays open says why — a refused value is still
        // pending and the row carries its sentence.
        // Only a **refused value** is a reason to say "a value was refused": a write the disk
        // refused has its own sentence (`write_failure`) and the values are fine.
        if !self.settings_page.leave_requested
            && self.settings_page.is_dirty()
            && self.settings_page.write_failure.is_none()
        {
            self.note = tr!("status.settings-ok-stays");
            self.request_redraw();
        }
        wrote
    }

    /// **Apply** — the same batch as [`Self::settings_commit`], and the page stays
    /// open with nothing pending.
    ///
    /// Apply is the door that does **not** ask to leave: it commits and **clears**
    /// [`SettingsPage::leave_requested`], so a flag an earlier OK set does not
    /// answer for it. That is the difference between the two
    /// buttons the classic sheet draws.
    ///
    /// [`SettingsPage::leave_requested`]: crate::settings_page::SettingsPage::leave_requested
    pub fn settings_apply(&mut self) -> bool {
        // The same flush as OK's.
        self.commit_settings_edit();
        let wrote = self.write_settings_page();
        // Apply said *stay*, so it answers the flag even when an earlier OK left
        // it set: the field says what the **last** door said.
        self.settings_page.leave_requested = false;
        wrote
    }

    /// **Cancel** — the pending values are dropped and **nothing is written**.
    ///
    /// The rows' outcome sentences go with them: a message about a value the page
    /// no longer holds would name a change that is not there. Whether there was a
    /// transaction to cancel.
    ///
    /// Cancel said *stay*, and it discarded the transaction, so it clears
    /// [`SettingsPage::leave_requested`] too — otherwise the field
    /// would still answer for an earlier OK.
    ///
    /// [`SettingsPage::leave_requested`]: crate::settings_page::SettingsPage::leave_requested
    pub fn settings_cancel(&mut self) -> bool {
        let had_something = self.settings_page.is_dirty()
            || !self.settings_page.messages.is_empty()
            || self.settings_page.write_failure.is_some();
        // The capture is disarmed on cancel and on save: the transaction it
        // served is gone, and a field left listening after *Cancel* would
        // record into a draft that no longer exists.
        self.settings_page.capture = None;
        self.settings_page.pending.clear();
        self.settings_page.messages.clear();
        self.settings_page.write_failure = None;
        self.settings_page.leave_requested = false;
        if had_something {
            self.request_redraw();
        }
        had_something
    }

    /// Presses one of the page's **foot buttons**, and whether it
    /// did something.
    ///
    /// The mapping from the button to the transaction is here, once: the mouse
    /// (`PageLayout::button_at`), a key and a test all arrive through this method,
    /// so the three buttons cannot mean two things.
    pub fn press_settings_button(&mut self, button: crate::settings_page::PageButton) -> bool {
        use crate::settings_page::PageButton;
        let wrote = match button {
            PageButton::Ok => self.settings_commit(),
            PageButton::Cancel => self.settings_cancel(),
            PageButton::Apply => self.settings_apply(),
        };
        // OK keeps the changes and *Cancel* drops them, and both leave: the page is
        // a tab, so leaving is closing its tab. An OK with a refused value stays.
        if self.settings_page.leave_requested || button == PageButton::Cancel {
            self.close_settings_tab();
        }
        wrote
    }

    /// Opens the **colour sheet** on `key` — the settings-input plan's **T4**.
    ///
    /// The sheet is the picker's two doors (the row's **value** and its
    /// **swatch**) and the one place it is opened from: the pointer, the
    /// keyboard and a test all arrive here, so a click and a key cannot open two
    /// different sheets.
    ///
    /// The sheet starts from the colour the window **draws** now — the theme's
    /// own colour for an inherited key — and it is the **topmost** popup on the
    /// page: the select's list and the shortcut capture are not on screen any
    /// more, so neither keeps listening.
    pub(super) fn open_colour_sheet(&mut self, key: &'static str) -> bool {
        if !crate::settings_page::is_colour_key(key) {
            return false;
        }
        // A field that was being typed into is **committed** first: the person
        // typed it, and the sheet is not a place to throw text away (the same
        // rule the page's own doors follow).
        self.commit_settings_edit();
        let settings = self.settings.clone();
        let Some(index) = self
            .settings_page
            .row_keys(&settings)
            .iter()
            .position(|row_key| *row_key == key)
        else {
            return false;
        };
        let Some(row) = self.settings_page.row_at(&settings, index) else {
            return false;
        };
        let effective = crate::settings_page::effective_colour_hex(
            &self.chrome,
            &self.settings,
            key,
            row.value(),
        );
        let sheet =
            crate::settings_page::RowColour::open(key, &row.current, row.value(), &effective);
        self.settings_page.popup = None;
        self.settings_page.capture = None;
        self.settings_page.colour = Some(sheet);
        self.settings_page.focus = crate::settings_page::PageFocus::Rows;
        self.settings_page.nav_focused = false;
        self.note = crate::settings_page::colour_status_sentence(key);
        self.request_redraw();
        true
    }

    /// Closes the colour sheet without committing: the sheet's *Cancel*, the
    /// page's `Esc` and a click outside the plate are the **same door**, and the
    /// row goes back to the value it held when the sheet opened.
    ///
    /// ## Why the restore is here and not "nothing to do"
    ///
    /// *Reset* is an **immediate** draft write — that is what makes it the one
    /// control for "inherit" — so a sheet that is closed after a Reset still
    /// holds that write. Leaving it would store a colour the person just
    /// refused: the foot would count a change, *Apply* would write it, and the
    /// row the sheet was opened on would read differently than the file.
    /// [`crate::settings_page::SettingsPage::edit_row`] is therefore called with
    /// the value the row **showed** when the sheet opened, and `pending_value`'s
    /// one rule — a value equal to the file's is not pending — takes the row out
    /// of the pending map by itself.
    pub(super) fn close_colour_sheet(&mut self) -> bool {
        let Some(sheet) = self.settings_page.colour.take() else {
            return false;
        };
        if sheet.wrote {
            self.settings_page
                .edit_row(sheet.key, &sheet.restore, &sheet.current);
        }
        self.request_redraw();
        true
    }

    /// Presses one of the colour sheet's three buttons.
    ///
    /// * **Cancel** writes nothing and closes the sheet;
    /// * **OK** writes the picked colour through
    ///   [`crate::settings_page::SettingsPage::edit_row`] — a **pending** value,
    ///   the file is untouched until *Apply*;
    /// * **Reset** writes the schema's own default — the one control for
    ///   "inherit" — and the sheet keeps showing the colour the window now
    ///   draws, which for an inherited key is the **same** colour it showed:
    ///   Reset does not freeze the drawn colour as an override.
    ///
    /// A hex the field cannot read is **not committed**: the sheet stays open
    /// and says why.
    pub(super) fn press_colour_button(&mut self, button: crate::settings_page::ColourFoot) -> bool {
        use crate::settings_page::ColourFoot;
        let Some(sheet) = self.settings_page.colour.as_ref() else {
            return false;
        };
        match button {
            ColourFoot::Cancel => self.close_colour_sheet(),
            ColourFoot::Ok => {
                let Some(value) = sheet.commit_value() else {
                    self.note = tr!("colour-picker.invalid-hex").to_string();
                    self.request_redraw();
                    return true;
                };
                let key = sheet.key;
                let current = sheet.current.clone();
                self.settings_page.colour = None;
                self.settings_page.edit_row(key, &value, &current);
                self.request_redraw();
                true
            }
            ColourFoot::Reset => {
                let key = sheet.key;
                let current = sheet.current.clone();
                let written = sheet.reset_value();
                self.settings_page.edit_row(key, &written, &current);
                let effective = crate::settings_page::effective_colour_hex(
                    &self.chrome,
                    &self.settings,
                    key,
                    &written,
                );
                if let Some(sheet) = self.settings_page.colour.as_mut() {
                    sheet.after_reset(&written, &effective);
                }
                self.request_redraw();
                true
            }
        }
    }

    /// A key press while the **colour sheet** is open.
    ///
    /// The sheet is the topmost popup and it owns the keyboard while it is
    /// open: `Esc` closes it, `Tab` walks its stops, the arrows drive the band
    /// and the square, the hex field takes every printable key, and `Enter`
    /// presses **OK** — the sheet's one default button.
    pub(super) fn settings_colour_press(&mut self, key: emuterra_termcore::Key) -> bool {
        use crate::settings_page::{ColourFocus, ColourFoot};
        use emuterra_termcore::KeyCode;
        if self.settings_page.colour.is_none() {
            return false;
        }
        /// What the press asked the window to do.
        enum Action {
            /// Nothing but a redraw.
            Stay,
            /// Close the sheet, writing nothing.
            Close,
            /// Press **OK**.
            Ok,
        }
        // The hex field is a text field like every other: its chords and its
        // `Shift` selection are the shared table's.
        if let Some(sheet) = self.settings_page.colour.as_mut() {
            if sheet.focus == ColourFocus::Hex {
                if let Some(chord) = field_chord(key) {
                    let outcome = apply_field_chord(&mut sheet.hex, chord, self.clipboard.as_mut());
                    if outcome.changed {
                        sheet.set_typed_hex();
                    }
                    if let Some(note) = outcome.note {
                        self.note = note;
                    }
                    self.request_redraw();
                    return true;
                }
                if matches!(
                    key.code,
                    KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End
                ) {
                    if let Some(moved) = field_key(key) {
                        crate::modal::apply_to_field(&mut sheet.hex, moved);
                    }
                    self.request_redraw();
                    return true;
                }
            }
        }
        let action = {
            let Some(sheet) = self.settings_page.colour.as_mut() else {
                return false;
            };
            match key.code {
                KeyCode::Escape => Action::Close,
                KeyCode::Enter => Action::Ok,
                KeyCode::Tab | KeyCode::BackTab => {
                    let back = key.code == KeyCode::BackTab || key.shift;
                    sheet.focus = if back {
                        sheet.focus.previous()
                    } else {
                        sheet.focus.next()
                    };
                    Action::Stay
                }
                KeyCode::Left | KeyCode::Right | KeyCode::Down | KeyCode::Up => {
                    let back = key.code == KeyCode::Left || key.code == KeyCode::Down;
                    match sheet.focus {
                        ColourFocus::Hue => {
                            if matches!(key.code, KeyCode::Left | KeyCode::Right) {
                                sheet.nudge_hue(if back { -2.0 } else { 2.0 });
                            }
                        }
                        ColourFocus::Square => match key.code {
                            KeyCode::Left => sheet.nudge_square(-0.01, 0.0),
                            KeyCode::Right => sheet.nudge_square(0.01, 0.0),
                            KeyCode::Up => sheet.nudge_square(0.0, 0.01),
                            _ => sheet.nudge_square(0.0, -0.01),
                        },
                        // `Left` and `Right` were answered above.
                        ColourFocus::Hex => {}
                        ColourFocus::Foot(button) => {
                            sheet.focus = ColourFocus::Foot(if back {
                                button.previous()
                            } else {
                                button.next()
                            });
                        }
                    }
                    Action::Stay
                }
                KeyCode::Backspace | KeyCode::Delete => {
                    if sheet.focus == ColourFocus::Hex {
                        if key.code == KeyCode::Delete {
                            sheet.hex.delete();
                        } else {
                            sheet.hex.backspace();
                        }
                        sheet.set_typed_hex();
                    }
                    Action::Stay
                }
                KeyCode::Char(c) => {
                    // The hex field owns every printable key while it has the
                    // caret; a modified key is not text.
                    if sheet.focus == ColourFocus::Hex && !key.ctrl && !key.alt {
                        sheet.hex.insert(c);
                        sheet.set_typed_hex();
                    }
                    Action::Stay
                }
                _ => Action::Stay,
            }
        };
        match action {
            Action::Stay => {
                self.request_redraw();
            }
            Action::Close => {
                self.close_colour_sheet();
            }
            Action::Ok => {
                self.press_colour_button(ColourFoot::Ok);
            }
        }
        true
    }

    /// The pointer's move over the sheet's **band** or **square** — the drag
    /// that follows a press on either.
    ///
    /// `at` is the pointer's place; the bands are the ones the sheet was
    /// measured with, so the colour follows the pointer across the very square
    /// the painter drew.
    pub(super) fn drag_colour_to(&mut self, at: (f32, f32)) -> bool {
        let layout = self.settings_page_layout();
        let Some(sheet) = layout.colour.as_ref() else {
            return false;
        };
        let (hue, square) = (sheet.hue, sheet.square);
        if hue.contains(at) {
            let fraction = if hue.w > 0.0 {
                (at.0 - hue.x) / hue.w
            } else {
                0.0
            };
            if let Some(open) = self.settings_page.colour.as_mut() {
                open.set_hue_at(fraction);
            }
            self.request_redraw();
            return true;
        }
        if square.contains(at) && square.w > 0.0 && square.h > 0.0 {
            let x = (at.0 - square.x) / square.w;
            let y = (at.1 - square.y) / square.h;
            if let Some(open) = self.settings_page.colour.as_mut() {
                open.set_square_at(x, y);
            }
            self.request_redraw();
            return true;
        }
        false
    }

    /// Opens the page **on** the row a search hit names — the jump.
    ///
    /// The category and the row are [`SettingsPage::select_row`]'s answer, the
    /// **one** way to be on a row; this method adds only what "open" means to
    /// the window: the search that produced the list is cleared, because the
    /// results are how the person got there and not the page they asked for —
    /// leaving them over the opened row would hide the row the jump selected.
    /// A key the schema does not have answers `false` and leaves the page where
    /// it was.
    ///
    /// [`SettingsPage::select_row`]: crate::settings_page::SettingsPage::select_row
    /// The schema key of the page's row at `index` — the index space every
    /// `Hit::PageRow`, `Hit::PageControl` and `Hit::PageColourChip` names.
    pub(super) fn settings_row_key(&self, index: usize) -> Option<&'static str> {
        let settings = self.settings.clone();
        self.settings_page
            .row_at(&settings, index)
            .map(|row| row.key)
    }

    /// A click in the sheet's **hex field**: the field takes the keyboard and
    /// the caret goes where the pointer is — the window's own rule for a
    /// field.
    pub(super) fn focus_colour_hex(&mut self, x: f32) -> bool {
        let layout = self.settings_page_layout();
        let Some(band) = layout.colour.as_ref().map(|sheet| sheet.hex.text) else {
            return false;
        };
        let Some(open) = self.settings_page.colour.as_mut() else {
            return false;
        };
        open.focus = crate::settings_page::ColourFocus::Hex;
        // The measurer borrows the **face**, not the page: the two are disjoint
        // fields, so the field's own borrow can live beside it.
        let m = chrome::Measurer::new(&self.faces.ui, self.chrome.font_px);
        let width_of = |text: &str| m.width(text);
        let caret = open.hex.caret_at_x(x, band.x, &width_of);
        open.hex.set_caret(caret);
        self.request_redraw();
        true
    }

    pub fn open_settings_hit(&mut self, key: &str) -> bool {
        if !self.settings_page.select_row(key) {
            return false;
        }
        self.settings_page.search.clear();
        self.settings_page.clear_hit_selection();
        self.request_redraw();
        true
    }

    /// The **one** write of the page's transaction: [`Settings::update_many`] with
    /// every pending pair, then the per-key outcomes.
    ///
    /// ## Why one batch and not a loop of `update`
    ///
    /// Three separate writes would take the lock, read the file and write it three
    /// times, and a concurrent writer's change could land between two of the page's
    /// keys. The batch is one read → change → write under one lock, so the file
    /// after an OK holds **all** the pending values and every key the page did not
    /// touch.
    ///
    /// ## Where the file is
    ///
    /// [`Self::settings_path`], which [`Self::with_settings_path`] set. The image
    /// it shows moves with the write, inside this function, for the reason
    /// [`Self::apply_setting`] moves it: a page offering a value the file does not
    /// hold is worse than one offering nothing.
    ///
    /// [`Settings::update_many`]: emuterra_session::Settings::update_many
    pub(super) fn write_settings_page(&mut self) -> bool {
        let pairs = self.settings_page.pending_pairs();
        if pairs.is_empty() {
            return false;
        }
        let Some(path) = self.settings_path.clone() else {
            // A window built without a settings file cannot write one. The pending
            // values stay, so nothing the person typed is lost; there is no
            // sentence for the rows here because there is no CLI error to carry.
            return false;
        };
        // The window's write keeps a copy of a file that does not parse (or holds values the
        // schema rejected) as `settings.toml.broken-<time>` before it replaces it.
        let (outcomes, kept) =
            match emuterra_session::Settings::update_many_recovering(&path, &pairs) {
                Ok(done) => done,
                Err(why)
                    if why.is_write_failure()
                        || matches!(why, emuterra_session::ConfigError::LockHeld { .. }) =>
                {
                    // The disk (or another writer) refused the **write**, not a value: one sentence
                    // in the foot and on the strip, and no row is called refused.
                    let sentence = if why.is_write_failure() {
                        let dir = path
                            .parent()
                            .map(emuterra_session::display_path)
                            .unwrap_or_default();
                        tr!("status.settings-write-failed", "dir" => &dir)
                    } else {
                        why.to_string()
                    };
                    self.settings_page.write_failure = Some(sentence.clone());
                    self.note = sentence;
                    self.request_redraw();
                    return false;
                }
                Err(why) => {
                    // The batch's own rule: a key the schema does not have aborts the
                    // write **before** any touch of the disk, so nothing was written.
                    // The page's pairs come from the schema, so this cannot fire from
                    // here; if it does, every row says what happened rather than the
                    // page claiming a write.
                    for (key, _) in &pairs {
                        self.settings_page.messages.insert(
                            key.clone(),
                            crate::settings_page::RowMessage::Refused {
                                reason: why.to_string(),
                            },
                        );
                    }
                    self.request_redraw();
                    return false;
                }
            };
        self.settings_page.write_failure = None;
        if let Some(kept) = kept {
            self.note = tr!(
                "status.settings-broken-kept",
                "kept" => &emuterra_session::display_path(&kept)
            );
            self.raise_notice(crate::notice::NoticeKind::Fact, self.note.clone());
        }

        let mut written: Vec<&str> = Vec::with_capacity(pairs.len());
        for ((key, value), outcome) in pairs.iter().zip(outcomes) {
            // The **one** rule for a batch's outcomes — the page's and the
            // sheet's, because a rule that is written twice is a rule that
            // drifts.
            let (shown, message) = settings_outcome(value, outcome);
            let Some(shown) = shown else {
                // A **refused** key keeps its pending value, so the
                // person fixes it and commits again instead of fighting the page.
                // The sentence is the CLI's own, carried whole.
                if let Some(message) = message {
                    self.settings_page.messages.insert(key.clone(), message);
                }
                continue;
            };
            // The image moves to the value the file now holds — the **clamped** one
            // when the schema clamped it — before the side effects read it, because
            // the syntax definition is rebuilt from this image. `update_many` ran the
            // same judgement on the same string, so a refusal here would be a defect
            // in the writer and not a value the person can fix; the row says so and
            // keeps the text the person typed.
            if let Err(why) = self.settings.set(key, &shown) {
                self.settings_page.messages.insert(
                    key.clone(),
                    crate::settings_page::RowMessage::Refused {
                        reason: why.to_string(),
                    },
                );
                continue;
            }
            self.settings_page.pending.remove(key);
            match message {
                Some(message) => {
                    self.settings_page.messages.insert(key.clone(), message);
                }
                None => {
                    self.settings_page.messages.remove(key);
                }
            }
            written.push(key);
        }
        if written.is_empty() {
            self.request_redraw();
            return false;
        }
        self.after_settings_write(&written);
        true
    }

    /// What the **window** does when settings keys were written — the one home of
    /// the rule for both writers.
    ///
    /// The old panel's single-key path ([`Self::apply_setting`]) and the page's
    /// batch both call this, because two copies of the side effects are two
    /// answers to "what does a write show". It:
    ///
    /// 1. **re-resolves the chrome** through [`Self::chrome_with_zoom`], so a
    ///    theme change repaints without a restart and neither undoes a zoom the
    ///    person made nor keeps a value the file no longer holds;
    /// 2. **empties the icon cache** when `ui.theme` changed: an icon is rasterised
    ///    with the theme's tint and cached by `(use, px)`, so the cache keys
    ///    something the theme's change does not;
    /// 3. **rebuilds the global syntax** from the image: `terminal.syntax` is not
    ///    a chrome value, so re-resolving the chrome does not pick it up;
    /// 4. **asks for a redraw**, because a write the window does not draw is a
    ///    write the person cannot see.
    ///
    /// It answers the syntax note, for the caller that puts it on the status strip;
    /// the page shows its own per-row outcomes instead.
    /// Turns `secrets.vault.remember` on after the vault panel's *Remember on
    /// this computer* box was ticked: the file, the window's copy of the
    /// settings and the store say the same thing.
    pub(super) fn remember_vault_master(&mut self) {
        if self.settings.bool_or_default("secrets.vault.remember") {
            return;
        }
        if self.persist("secrets.vault.remember", "true") {
            let _ = self.settings.set("secrets.vault.remember", "true");
        }
        if let Some(store) = self.credential_store() {
            store.set_remember(true);
        }
    }

    pub(super) fn after_settings_write(&mut self, keys: &[&str]) -> Option<String> {
        self.chrome = self.chrome_with_zoom(self.chrome_zoom);
        // The MCP server's gate and command rules follow `ai.permission` and
        // `ai.mcp.*` live, and the status strip names the new level.
        if keys.iter().any(|k| k.starts_with("ai.")) {
            crate::mcp_host::refresh(&self.settings);
        }
        // CODE-A-5: the connect settings, the keepalive and the connect tuning are
        // process-wide / shared values read by the next connect; a write to any
        // `ssh.*` key or `sftp.mode` refreshes them now.
        if keys.iter().any(|k| is_connect_key(k)) {
            emuterra_core::connect::set_keepalive_from_settings(&self.settings);
            emuterra_core::connect::set_connect_tuning_from_settings(&self.settings);
            if let Some(live) = self.live_connect.as_ref() {
                live.refresh(&self.settings);
            }
        }
        // `secrets.vault.remember` applies live: off forgets the sealed
        // master password at once, on seals at the next unlock.
        if keys.contains(&"secrets.vault.remember") {
            let on = self.settings.bool_or_default("secrets.vault.remember");
            if let Some(store) = self.credential_store() {
                store.set_remember(on);
            }
        }
        // The window's `self.bindings` is a **parsed snapshot**, and it was
        // rebuilt in exactly one place — the Keybindings panel's write path.
        // A shortcut written through the Settings page therefore reached the
        // file and stayed **inert until a restart**. The page's write path
        // re-reads the snapshot the way the panel's does, so what was just
        // saved is in force at once; and a value the load still refuses — the
        // chord whose prefix is a whole binding, a value the schema cannot
        // read — is **named on the strip**, not swallowed by the per-key
        // fallback to the default.
        self.bindings = Bindings::from_settings_lenient(&self.settings);
        let refused_written = self.bindings.refused.iter().any(|key| keys.contains(key));
        if refused_written {
            if let Some(why) = refused_binding_fault(&self.bindings) {
                self.note = why;
            }
        }
        if keys
            .iter()
            .any(|k| matches!(*k, "ui.font_weights" | "ui.font_family"))
        {
            // The two chrome faces follow the weights without a restart: the
            // faces are re-resolved and the renderer drops the glyphs it cached.
            let (ui, ui_strong, _notes) = crate::fonts::resolve_ui_faces(&self.settings);
            self.faces.ui = ui.clone();
            self.faces.ui_strong = ui_strong.clone();
            if let Some(w) = self.window.as_mut() {
                w.set_ui_faces(ui, ui_strong);
            }
        }
        // The copy's two settings are read into `copy_config` once at start; a
        // write refreshes it so the switch is in force at once.
        self.reapply_input_settings(keys);
        self.reapply_window_settings(keys);
        if keys.contains(&"terminal.font_ligatures") {
            // Ligatures follow the setting without a restart: the shapers are
            // built from the terminal faces' bytes when it turns on, dropped
            // when it turns off, and the frame is redrawn either way.
            let enabled = self.settings.bool_or_default("terminal.font_ligatures");
            if let Some(w) = self.window.as_mut() {
                w.set_ligatures_enabled(enabled);
            }
        }
        if keys.contains(&"ui.theme") {
            if let Some(w) = self.window.as_mut() {
                w.clear_icons();
            }
        }
        // The language: the translator is global and every word is read through it as it is
        // drawn, so installing the new catalogue and redrawing changes the whole window.
        if keys.contains(&"ui.language") {
            let dir = self
                .settings_path
                .as_ref()
                .map(|path| path.with_file_name("i18n"));
            let _ = emuterra_session::i18n::install_from_settings(&self.settings, dir.as_deref());
            // The toolbar's labels are read once into the window; they follow the language.
            self.toolbar = chrome::toolbar_buttons();
            self.applied = Vec::new();
        }
        // A **font size** written in Settings reaches the open panes at
        // once — the same path a zoom takes (`zoom_pending` -> `apply_pending_zoom` ->
        // `zoomed_state`), which re-lays every grid out at the new cell and keeps the
        // scrollback. The zoom's bounds and its reset size follow the file too.
        if keys.iter().any(|k| {
            matches!(
                *k,
                "terminal.font_size" | "terminal.min_font_size" | "terminal.max_font_size"
            )
        }) {
            self.mouse.font_min = self.settings.num_or_default("terminal.min_font_size");
            self.mouse.font_max = self.settings.num_or_default("terminal.max_font_size");
            self.mouse.font_base = self.settings.num_or_default("terminal.font_size");
        }
        if keys.contains(&"terminal.font_size") {
            let pt = self.mouse.font_base;
            if (pt - self.metrics.font_pt).abs() > f32::EPSILON {
                self.zoom_pending = Some(pt);
            }
        }
        let (definition, note) = crate::syntax::from_settings(&self.settings, &self.syntax_dir());
        self.set_global_syntax(definition);
        self.request_redraw();
        note
    }

    /// The window-level values that were read once at start and follow a write
    /// now. Each group is re-read only when one of its keys was written.
    fn reapply_window_settings(&mut self, keys: &[&str]) {
        let any = |f: &dyn Fn(&str) -> bool| keys.iter().any(|k| f(k));
        // The engine's configuration the next pane is built with: the bounds, the
        // palette and its policy. Cheap, so it follows every write — before this,
        // every one of these keys needed a restart even for a new pane.
        self.terminal_config =
            crate::session::refreshed_config(&self.settings, &self.terminal_config);
        // The palette and its policy reach the panes that are open, too.
        if any(&|k| {
            matches!(
                k,
                "terminal.palette"
                    | "terminal.foreground"
                    | "terminal.background"
                    | "terminal.cursor_color"
                    | "terminal.osc_colors"
            )
        }) {
            let palette = self.terminal_config.palette.clone();
            let policy = self.terminal_config.osc_colors;
            for pane in &mut self.panes {
                let terminal = pane.session.terminal_mut();
                terminal.set_configured_palette(palette.clone());
                terminal.set_osc_colors(policy);
            }
        }
        // A new terminal face: the renderer takes the faces, and the cell is
        // measured again from the new face below.
        let face = keys.contains(&"terminal.font_family");
        if face {
            let (faces, _notes) = crate::fonts::resolve_faces(&self.settings);
            self.faces = faces.clone();
            if let Some(w) = self.window.as_mut() {
                w.set_faces(faces);
            }
        }
        if face || any(&|k| METRIC_KEYS.contains(&k)) {
            self.reapply_render_metrics();
        }
        if any(&|k| {
            matches!(
                k,
                "ui.toolbar_icon_px"
                    | "ui.small_icon_px"
                    | "ui.side_tab_icon_px"
                    | "ui.tree_icon_px"
                    | "ui.ui_scale"
                    | "ui.dpi_aware"
            )
        }) {
            if let Some(w) = self.window.as_mut() {
                w.clear_icons();
            }
        }
        if any(&|k| k == "ui.dialog_windows") {
            self.resolve_dialog_windows();
        }
        if any(&|k| matches!(k, "ui.theme" | "ui.dark_title_bar")) {
            let theme =
                emuterra_session::themes::resolve(self.settings.str_or_default("ui.theme")).theme;
            let dark = crate::theme::title_bar_dark(&self.settings, theme);
            if let Some(w) = self.window.as_ref() {
                w.apply_title_chrome(dark, crate::theme::frame_rgb_of(theme));
            }
        }
        if keys.contains(&"terminal.max_fps") {
            self.max_fps = self.settings.num_or_default("terminal.max_fps") as u16;
        }
        if any(&|k| matches!(k, "ui.animations" | "ui.animation_ms")) {
            self.animator =
                crate::motion::Animator::new(crate::motion::MotionConfig::from_settings(
                    &self.settings,
                    &crate::motion::SystemReducedMotion,
                ));
        }
        if any(&|k| k.starts_with("images.")) {
            self.image_config = crate::images::ImageConfig::from_settings(&self.settings);
        }
        if keys.contains(&"ssh.keygen_type") {
            self.follow_keygen_type();
        }
        if keys.contains(&"ui.dialog_list_rows") {
            crate::modal::install_list_rows(&self.settings);
        }
        if keys.contains(&"ui.layout_save_debounce_ms") {
            let ms = self.settings.num_or_default("ui.layout_save_debounce_ms") as u64;
            self.layout_config.debounce_ms = ms;
            self.layout_debounce.set_quiet_ms(ms);
        }
        if any(&|k| matches!(k, "ui.password_reveal_s" | "terminal.clipboard_clear_s")) {
            if let Some(source) = self.host_source.as_mut() {
                source.reveal_s = self.settings.num_or_default("ui.password_reveal_s") as u64;
                source.clipboard_clear_s =
                    self.settings.num_or_default("terminal.clipboard_clear_s") as u64;
            }
        }
        if any(&|k| {
            matches!(
                k,
                "ui.sidebar_sort" | "ui.sidebar_folders_first" | "ui.sidebar_source"
            )
        }) {
            self.tree_sort = emuterra_session::tree_order::sort_from_settings(&self.settings);
            self.refresh_tree();
        }
    }

    /// The frame cap now (`terminal.max_fps`), for a test of a live write.
    #[doc(hidden)]
    pub fn max_fps_now(&self) -> u16 {
        self.max_fps
    }

    /// The motion the window animates with now, for a test of a live write.
    #[doc(hidden)]
    pub fn motion_now(&self) -> crate::motion::MotionConfig {
        self.animator.config()
    }

    /// The image policy now (`images.*`), for a test of a live write.
    #[doc(hidden)]
    pub fn image_config_now(&self) -> &crate::images::ImageConfig {
        &self.image_config
    }

    /// The image limits now, for a test of a live write.
    #[doc(hidden)]
    pub fn image_limits_now(&self) -> emuterra_termgpu::image::ImageLimits {
        self.image_limits()
    }

    /// The layout save's quiet time now, for a test of a live write.
    #[doc(hidden)]
    pub fn layout_quiet_now(&self) -> std::time::Duration {
        self.layout_debounce.quiet()
    }

    /// Measures the cell again from the settings and the terminal face, keeping
    /// a live zoom, and hands the renderer the result whatever changed.
    fn reapply_render_metrics(&mut self) {
        let pt = self.metrics.font_pt;
        let fresh = emuterra_termgpu::RenderMetrics::from_settings_and_font(
            &self.settings,
            &self.faces.terminal,
        )
        .with_font_pt(pt);
        let effective = emuterra_termgpu::scale::effective_scale_from_settings(
            &self.settings,
            self.surface_scale,
        );
        self.metrics = fresh.with_scale(effective);
        self.chrome = self.chrome_with_zoom(self.chrome_zoom);
        if let Some(w) = self.window.as_mut() {
            w.replace_metrics(self.metrics);
        }
        self.applied = Vec::new();
        self.sync_size();
    }

    /// Puts the panel's keyboard on row `i`, clamped into the rows.
    ///
    /// Public because [`Self::modal_press`] moves the focus by one and a test that wants
    /// to ask about a *particular* row has to be able to say which.
    /// Re-derives the **input policies** the window was handed at start from the
    /// settings image, for the keys that were just written.
    ///
    /// The one home of "this setting applies without a restart" for the copy,
    /// paste, OSC 52, mouse, URL, caret, scrolling and timing values, reached by
    /// the Settings page (Apply/OK) and by the settings-file watcher through
    /// [`Self::after_settings_write`]. Each group is re-read only when one of its
    /// keys was written, so a value a caller installed on purpose is not reset by
    /// an unrelated write.
    fn reapply_input_settings(&mut self, keys: &[&str]) {
        let any = |f: &dyn Fn(&str) -> bool| keys.iter().any(|k| f(k));
        if any(&|k| matches!(k, "terminal.copy_on_select" | "terminal.copy_max_bytes")) {
            self.copy_config = CopyConfig::from_settings(&self.settings);
        }
        if any(&|k| {
            k.starts_with("terminal.paste_")
                || matches!(k, "keyboard.paste_warning_kb" | "terminal.bracketed_paste")
        }) {
            self.paste_config = crate::paste_dialog::PasteConfig::from_settings(&self.settings);
        }
        if any(&|k| k.starts_with("terminal.osc52_")) {
            self.osc52_policy = crate::osc52::Osc52Policy::from_settings(&self.settings);
        }
        if keys.contains(&"terminal.copy_mode_keys") {
            self.copy_mode_enabled = self.settings.bool_or_default("terminal.copy_mode_keys");
        }
        if keys.contains(&"ui.tooltip_delay_ms") {
            self.tooltip_delay_ms = self.settings.num_or_default("ui.tooltip_delay_ms") as u64;
        }
        if keys.contains(&"ui.double_click_ms") {
            self.double_click_ms = Some(self.settings.num_or_default("ui.double_click_ms") as u64);
        }
        if keys.contains(&"ui.note_ms") {
            self.note_ms = self.settings.num_or_default("ui.note_ms") as u64;
        }
        if any(&|k| matches!(k, "terminal.url_open_modifier" | "terminal.url_underline")) {
            self.url_modifier = crate::urls::UrlOpenModifier::from_settings(&self.settings);
            self.url_underline = self.settings.bool_or_default("terminal.url_underline");
        }
        if any(&|k| {
            matches!(
                k,
                "terminal.right_click_action"
                    | "terminal.middle_click"
                    | "terminal.wheel_lines"
                    | "terminal.wheel_multiplier"
                    | "terminal.font_zoom_step"
                    | "terminal.mouse_reporting"
                    | "terminal.mouse_bypass_modifier"
                    | "terminal.mouse_motion_max_hz"
                    | "terminal.alt_scroll"
                    | "terminal.focus_reporting"
                    | "terminal.selection_drag"
            )
        }) {
            let mouse = crate::mouse::MouseConfig::from_settings(&self.settings);
            self.motion_limiter = crate::mouse::MotionLimiter::new(mouse.motion_max_hz);
            self.mouse = mouse;
        }
        if any(&|k| k.starts_with("terminal.cursor_")) {
            self.caret = crate::cursor::CursorConfig::from_settings(&self.settings);
            self.cursor_lit = self.cursor_lit_now();
        }
        if keys.contains(&"terminal.scroll_on_output") {
            self.scroll_on_output = if self.settings.bool_or_default("terminal.scroll_on_output") {
                emuterra_termcore::OutputScroll::Follow
            } else {
                emuterra_termcore::OutputScroll::Hold
            };
            let mode = self.scroll_on_output;
            for pane in &mut self.panes {
                pane.session.terminal_mut().set_output_scroll(mode);
            }
        }
        if keys.contains(&"terminal.scroll_on_keystroke") {
            self.scroll_on_keystroke = self
                .settings
                .bool_or_default("terminal.scroll_on_keystroke");
        }
        if keys.contains(&"keyboard.broadcast_enter_only") {
            self.broadcast_enter_only = self
                .settings
                .bool_or_default("keyboard.broadcast_enter_only");
        }
        if keys.contains(&"general.confirm_close_with_sessions") {
            self.confirm_close_with_sessions = self
                .settings
                .bool_or_default("general.confirm_close_with_sessions");
        }
        if keys.contains(&"ui.sidebar_filter_mode") {
            self.filter_mode = emuterra_session::filter::mode_from_settings(&self.settings);
        }
    }

    pub fn focus_modal_row(&mut self, i: usize) {
        if let Some(m) = self.modal.as_mut() {
            m.focus = i.min(m.rows.len().saturating_sub(1));
        }
    }

    /// The chrome's regular and strong faces as the window now holds them.
    pub fn ui_faces(&self) -> (&fontdue::Font, &fontdue::Font) {
        (&self.faces.ui, &self.faces.ui_strong)
    }

    /// The Settings **page**'s model — the window's one page.
    pub fn settings_page(&self) -> &crate::settings_page::SettingsPage {
        &self.settings_page
    }

    /// The Settings page's **drawn rows**, in the order the page draws them: each
    /// row's schema key and the text it shows (`label: value`).
    ///
    /// ## Why the window answers, and not the hit dump
    ///
    /// The dump (`main.rs`) is a driver's map of **controls**, and a page control is
    /// an **index** (`Hit::PageRow`, `Hit::PageControl`, `Hit::PageReset`). Turning
    /// that index back into a key needs the page's drawn order and the image the
    /// values come from — both are the window's, and a dump that recomputed the
    /// order would be a second answer to "which row is row 7".
    pub fn settings_page_rows(&self) -> Vec<(&'static str, String)> {
        let category = emuterra_session::sections::SECTIONS
            .get(self.settings_page.category)
            .copied()
            .unwrap_or("");
        self.settings_page
            .rows(category, &self.settings)
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| {
                let text = format!("{}: {}", row.label, row.value());
                (row.key, text)
            })
            .collect()
    }

    /// The page's **search hits**, in the order the plate draws them — the index
    /// `Hit::PageHit` names.
    pub fn settings_page_hits(&self) -> Vec<&'static str> {
        self.settings_page
            .hits()
            .into_iter()
            .map(|hit| hit.key)
            .collect()
    }

    /// Whether the Settings **page**'s tab is the one showing — the state line's
    /// `page=settings`.
    pub fn settings_page_state(&self) -> &'static str {
        if self.settings_page_is_shown() {
            "settings"
        } else {
            ""
        }
    }

    /// The Settings page's **category**, by name, when the page is showing.
    ///
    /// The state line's `pagecat`: the page already says it is showing
    /// (`page=settings`), and this says **which** category it shows — a
    /// driver that could only see "settings" would not know whether the link
    /// it followed opened the place the link named, and the sheet's link is
    /// only worth having if where it goes can be **seen**.
    pub fn settings_page_category(&self) -> Option<&'static str> {
        if !self.settings_page_is_shown() {
            return None;
        }
        emuterra_session::sections::SECTIONS
            .get(self.settings_page.category)
            .copied()
    }

    /// How many **hits** the page's search has for its current query — the state
    /// line's `pagehits`.
    ///
    /// The hits' plate is drawn over the page and the rows behind it do not
    /// move, so without this number a click on a hit that **jumps** to a row of
    /// the same category — and so clears the query — would change no line the
    /// mouse-only sweep can read, and a real click would look like a no-op.
    pub fn settings_page_hit_count(&self) -> usize {
        self.settings_page.hits().len()
    }

    /// The Settings **page**'s model, to edit.
    ///
    /// The page is a tab of this window and its pending values survive a trip to
    /// another tab, so its state is the window's.
    pub fn settings_page_mut(&mut self) -> &mut crate::settings_page::SettingsPage {
        &mut self.settings_page
    }

    /// What the open panel is **for**, or `None` when none is open.
    pub fn modal_purpose(&self) -> Option<crate::modal::ModalPurpose> {
        self.modal.as_ref().map(|m| m.purpose)
    }

    pub(super) fn popup_help_visible(&self) -> bool {
        let global = self.settings.bool_or_default("ui.show_help");
        self.modal
            .as_ref()
            .and_then(|modal| self.popup_help_overrides.get(modal.help_kind()))
            .copied()
            .unwrap_or(global)
    }

    pub(super) fn toggle_popup_help(&mut self) {
        let Some(kind) = self.modal.as_ref().map(|modal| modal.help_kind()) else {
            return;
        };
        let visible = !self.popup_help_visible();
        self.popup_help_overrides.insert(kind.to_string(), visible);
        if let Some(path) = self.settings_path.as_deref() {
            write_popup_help_overrides(path, &self.popup_help_overrides);
        }
        self.request_redraw();
    }

    pub(super) fn remember_popup_disclosure(&mut self) {
        let Some(modal) = self.modal.as_ref() else {
            return;
        };
        let kind = modal.help_kind().to_string();
        let Some(expanded) = modal.rows.iter().find_map(|row| match row {
            crate::modal::ModalRow::Disclosure { expanded, .. } => Some(*expanded),
            _ => None,
        }) else {
            return;
        };
        self.popup_disclosure_overrides.insert(kind, expanded);
        if let Some(path) = self.settings_path.as_deref() {
            write_popup_disclosure_overrides(path, &self.popup_disclosure_overrides);
        }
    }
}

/// What one key's outcome means in a settings batch — the **one** rule the
/// page's commit and the sheet's commit both read.
///
/// ## Why it is a function and not a copy in each writer
///
/// Because the two writers had already drifted: the sheet's copy said the
/// messages **before** it cleared the written keys' own sentences, so a
/// **clamped** value lost the sentence that says what was asked for — and the
/// page kept it. One rule, read by both, cannot drift.
///
/// ## What it answers
///
/// - the value the **image** moves to (`None` when the value was refused and
///   the key keeps what the person typed);
/// - the message the **row** carries (`None` when the value was accepted and
///   the row has nothing to say).
///
/// The writer's own state — the page's pending map and messages, the sheet's —
/// is the writer's business; this is the **meaning** of the outcome.
pub(super) fn settings_outcome(
    value: &str,
    outcome: emuterra_session::ValueOutcome,
) -> (Option<String>, Option<crate::settings_page::RowMessage>) {
    match outcome {
        emuterra_session::ValueOutcome::Accepted => (Some(value.to_string()), None),
        emuterra_session::ValueOutcome::Clamped { asked, used } => (
            Some(used.clone()),
            Some(crate::settings_page::RowMessage::Clamped { asked, used }),
        ),
        emuterra_session::ValueOutcome::Refused(why) => (
            None,
            Some(crate::settings_page::RowMessage::Refused {
                reason: why.to_string(),
            }),
        ),
    }
}

/// The keys [`RenderMetrics`](emuterra_termgpu::RenderMetrics) is built from: a
/// write of any of them measures the cell again and re-rasterises the glyphs.
const METRIC_KEYS: &[&str] = &[
    "terminal.atlas_dim",
    "terminal.background",
    "terminal.bold_is_bright",
    "terminal.bold_offset_px",
    "terminal.cell_aspect_ratio",
    "terminal.cursor_color",
    "terminal.decor_thickness_px",
    "terminal.dim_bold",
    "terminal.fallback_advance_em",
    "terminal.foreground",
    "terminal.italic_slant",
    "terminal.line_height",
    "terminal.palette",
    "terminal.px_per_pt",
    "terminal.search_current",
    "terminal.search_match",
    "terminal.selection_color",
    "terminal.subpixel_steps",
    "terminal.text_contrast",
    "terminal.text_gamma",
    "terminal.text_gamma_2x",
    "terminal.text_gamma_inverted",
    "terminal.text_gamma_inverted_2x",
    "terminal.underline_offset_px",
    "ui.dpi_aware",
    "ui.text_gamma",
    "ui.theme",
    "ui.ui_scale",
];
