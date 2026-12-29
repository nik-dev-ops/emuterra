use super::*;

impl TerminalApp {
    pub(super) fn open_context_submenu(
        &mut self,
        action: crate::context_menu::ContextAction,
    ) -> bool {
        match action {
            crate::context_menu::ContextAction::SyntaxHighlighting => self.open_syntax_submenu(),
            crate::context_menu::ContextAction::TabColorMenu => self.open_tab_color_submenu(),
            _ => false,
        }
    }

    pub(super) fn open_tab_color_submenu(&mut self) -> bool {
        let Some(tab) = self.context_tab else {
            return false;
        };
        let active = self.tabs.get(tab).and_then(|entry| entry.color.as_deref());
        let items = crate::context_menu::tab_colour_items();
        let active_index = items
            .iter()
            .position(|item| Some(item.name) == active)
            .unwrap_or(0);
        if let Some(open) = self.context.as_mut() {
            open.submenu = Some(crate::context_menu::Submenu::new(items, active_index));
            true
        } else {
            false
        }
    }

    pub(super) fn choose_submenu_item(&mut self, index: usize) -> bool {
        let Some((rows, name, label)) = self.context.as_ref().and_then(|open| {
            open.submenu
                .as_ref()?
                .items
                .get(index)
                .map(|item| (open.rows, item.name, item.label.clone()))
        }) else {
            return false;
        };
        if rows == crate::context_menu::Rows::Tab {
            let color = (name != "none").then_some(name);
            let changed = self
                .context_tab
                .is_some_and(|tab| self.set_tab_color(tab, color));
            self.context = None;
            self.context_pane = None;
            self.note = if name == "none" {
                emuterra_session::tr!("status.tab-colour-cleared")
            } else {
                emuterra_session::tr!("status.tab-colour-set", "colour" => &label)
            };
            self.request_redraw();
            return changed;
        }
        self.choose_syntax(index)
    }

    /// The rows of the open **Syntax highlighting** submenu, or an empty slice.
    ///
    /// A reader of the hit map needs these because the submenu's rows are the
    /// window's **own** list (the eight user definitions are files on the
    /// person's disk), and a driving script that clicked a label it had typed
    /// itself would be a second answer to "what does the submenu show" — the
    /// same defect the map exists to prevent.
    pub fn syntax_submenu_items(&self) -> &[crate::context_menu::SyntaxItem] {
        self.context
            .as_ref()
            .and_then(|c| c.submenu.as_ref())
            .map(|s| s.items.as_slice())
            .unwrap_or(&[])
    }
}
impl TerminalApp {
    /// Opens the **Syntax highlighting** submenu, over the menu's own row.
    ///
    /// The **active** name is the one the pane is using, so the dot beside it
    /// is beside the right name — and the keyboard starts **nowhere**, because
    /// a person who opens a submenu is looking at it, not choosing yet.
    pub fn open_syntax_submenu(&mut self) -> bool {
        let Some(pane) = self.context_pane.or_else(|| self.active_pane_index()) else {
            self.note = tr!("status.no-pane-to-highlight");
            return false;
        };
        let name = self.pane_syntax_name(pane).to_string();
        // The rows are **read now**: the eight user definitions are files on
        // the person's disk, and a file that appeared (or was deleted) since
        // the last time the menu was open has to be in the list.
        let items = crate::syntax::menu_items(&self.syntax_dir());
        let Some(active) = items.iter().position(|i| i.name == name) else {
            // A name the submenu does not offer (a user's own definition that
            // is not there, or a name this build does not have) — the submenu
            // opens with nothing ticked rather than refusing to open.
            let sub = crate::context_menu::Submenu::unknown(items);
            if let Some(open) = self.context.as_mut() {
                open.submenu = Some(sub);
            }
            return true;
        };
        let sub = crate::context_menu::Submenu::new(items, active);
        if let Some(open) = self.context.as_mut() {
            open.submenu = Some(sub);
        }
        true
    }

    /// Closes the submenu and leaves the main menu open.
    pub fn close_syntax_submenu(&mut self) {
        if let Some(open) = self.context.as_mut() {
            open.submenu = None;
        }
    }

    /// Whether the **submenu** is open.
    pub fn syntax_submenu_is_open(&self) -> bool {
        self.context.as_ref().is_some_and(|c| c.submenu.is_some())
    }

    /// Chooses the `i`-th name of the submenu, for the menu's own pane.
    ///
    /// The window writes nothing, so the next start-up is the global again.
    pub fn choose_syntax(&mut self, i: usize) -> bool {
        let Some(item) = self
            .context
            .as_ref()
            .and_then(|c| c.submenu.as_ref())
            .and_then(|s| s.items.get(i))
            .map(|item| (item.name, item.label.clone()))
        else {
            return false;
        };
        let Some(pane) = self.context_pane.or_else(|| self.active_pane_index()) else {
            self.note = tr!("status.no-pane-to-highlight");
            return false;
        };
        // A **user** definition is a file, and a file that is missing or broken
        // is a fault of the person's directory — the sentence says which.
        let definition = match crate::syntax::resolve(item.0, &self.syntax_dir()) {
            Ok(d) => d,
            Err(why) => {
                self.note =
                    tr!("status.syntax-not-usable", "name" => &item.0, "why" => &why.to_string());
                self.context = None;
                self.context_pane = None;
                self.request_redraw();
                return false;
            }
        };
        let changed = self.set_pane_syntax(pane, definition);
        self.context = None;
        self.context_pane = None;
        self.note = if changed {
            tr!("status.syntax-highlighting-set", "name" => &item.1.to_string())
        } else {
            tr!("status.syntax-highlighting-already", "name" => &item.1.to_string())
        };
        self.request_redraw();
        true
    }
}
impl TerminalApp {
    /// Install the window's **global** definition and the three switches.
    ///
    /// ## The global and the per-pane one
    ///
    /// A pane uses its **own** definition when it has one — a bookmark's `syntax`,
    /// or the one a person picked from the right-click submenu — and the **global**
    /// one otherwise.
    ///
    /// Consumes and returns `self`, like every other `with_*` in this file.
    ///
    /// The caches are **reset**, not kept: a compiled definition is immutable, so a
    /// cache built by the previous one holds spans a different set of entries
    /// would not produce, and every one of them is stale.
    pub fn set_syntax(
        mut self,
        definition: crate::syntax::Definition,
        options: HighlightOptions,
    ) -> Self {
        self.syntax = definition;
        self.syntax_options = options;
        self.syntax_caches.clear();
        self
    }

    /// The bookmarks' own definitions, by alias — handed over by the caller.
    ///
    /// A **map of names** and not of compiled definitions: a bookmark's
    /// `syntax` is a name until a session is opened for it, and a window that
    /// compiled every bookmark's word lists at start-up would pay for all of
    /// them to highlight the one pane a person opened.
    pub fn with_bookmark_syntax(mut self, map: BTreeMap<String, String>) -> Self {
        self.bookmark_syntax = map;
        self
    }
}
impl TerminalApp {
    /// Changes the **global** definition at run time, and says whether it
    /// changed.
    ///
    /// ## Why this is a separate call and not `set_syntax`
    ///
    /// Because `set_syntax` is a **builder**: it consumes the window and hands
    /// it back, which is what a start-up wants and what a running window does
    /// not. The window that applies a key already owns itself and has one write
    /// to set off, and it must be able to change the definition **without a
    /// restart** — the same way a theme change repaints without one.
    ///
    /// The panes that have an opinion of their own keep it; the ones that
    /// follow the global pick the new one up, because "follow the global" is
    /// exactly what they say.
    pub fn set_global_syntax(&mut self, definition: crate::syntax::Definition) -> bool {
        if self.syntax.name() == definition.name() {
            return false;
        }
        self.syntax = definition;
        // The caches hold spans the **old** definition produced. A cache keyed by
        // row text cannot know that the definition behind it changed, so they
        // are dropped — the same reason `set_syntax` clears them.
        self.syntax_caches.clear();
        true
    }

    /// The definition a pane is using: its own, or the window's global one.
    pub fn pane_syntax(&self, pane: usize) -> &crate::syntax::Definition {
        match self.panes.get(pane).and_then(|p| p.syntax.as_ref()) {
            Some(def) => def,
            None => &self.syntax,
        }
    }

    /// The **name** of the definition a pane is using, for the submenu's tick
    /// and for a note.
    pub fn pane_syntax_name(&self, pane: usize) -> &str {
        self.pane_syntax(pane).name()
    }

    /// Where the **user's own** syntax definitions live: a `syntax/` directory
    /// **beside** the settings file.
    ///
    /// ## Why it is derived and not stored
    ///
    /// Because it is a fact about **the settings file this window was given**,
    /// and a window that was handed a `settings.toml` in another directory
    /// must look for the definitions **beside that file** and not beside the
    /// one the platform would choose. `Paths::syntax_dir` is the same rule
    /// with the default path.
    pub fn syntax_dir(&self) -> std::path::PathBuf {
        match self.settings_path.as_deref() {
            Some(path) => emuterra_session::paths::syntax_dir_beside(path),
            None => self
                .state_paths
                .as_ref()
                .map(emuterra_session::Paths::syntax_dir)
                .unwrap_or_default(),
        }
    }

    /// Opens the **editor** for a user's own syntax definition.
    ///
    /// The panel edits the definition in the **first empty slot** — or in the
    /// slot the panel names, which is the slot the person changes.
    ///
    /// It is a [`crate::modal::ModalPurpose::Editor`] panel, so the window
    /// knows that a button press in it is an **answer** and not a dismissal.
    ///
    /// The panel shows **one section at a time** and the window keeps the
    /// [`Draft`] of all three, so the work a person typed in one section is
    /// there when they switch to it again.
    ///
    /// [`Draft`]: crate::syntax_editor::Draft
    pub fn open_syntax_editor(&mut self) -> bool {
        let dir = self.syntax_dir();
        let slot = self.first_empty_syntax_slot(&dir);
        let draft = crate::syntax_editor::Draft::open(&dir, &slot);
        let panel = draft
            .panel()
            .with_purpose(crate::modal::ModalPurpose::Editor);
        self.syntax_editor = Some(draft);
        // The syntax editor is a centred **pop-up** and not a tab. Every
        // confirm and every short form is a pop-up; only the big surfaces
        // (Settings, Files, Help, Diagnostics, Commands, About, Home) are
        // tabs.
        self.open_modal(panel, crate::icons::dialog_icon("dialog.syntax-editor"));
        self.note = tr!("status.editing-syntax", "slot" => &slot.to_string());
        true
    }

    /// The first slot of the eight that has **no** file, or `custom-1`.
    ///
    /// The first **empty** one, because that is the slot a person who opens
    /// the editor for the first time wants: the editor is how a definition is
    /// written, and the slot that is taken is one they would have to empty
    /// first.
    pub fn first_empty_syntax_slot(&self, dir: &std::path::Path) -> String {
        let present = emuterra_termcore::syntax::custom::present(dir);
        emuterra_termcore::syntax::custom::CUSTOM_NAMES
            .iter()
            .find(|n| !present.iter().any(|p| p == *n))
            .map(|n| (*n).to_string())
            .unwrap_or_else(|| "custom-1".to_string())
    }

    /// Whether the open panel is the **syntax editor**.
    pub fn syntax_editor_is_open(&self) -> bool {
        self.modal
            .as_ref()
            .is_some_and(|m| m.purpose == crate::modal::ModalPurpose::Editor)
    }

    /// The slot the open **editor** names — the value of its *Definition*
    /// row when that row is drawn, and the **draft's** slot otherwise: the
    /// *Definition* row stands on the General section, and a person on
    /// another section is still editing the same slot.
    pub(super) fn syntax_editor_slot(&self) -> String {
        self.modal
            .as_ref()
            .and_then(|m| {
                m.rows.iter().find_map(|r| match r {
                    crate::modal::ModalRow::Input { key, field, .. } if key == "slot" => {
                        Some(field.value().to_string())
                    }
                    _ => None,
                })
            })
            .or_else(|| self.syntax_editor.as_ref().map(|d| d.slot()))
            .unwrap_or_default()
    }

    /// The **section** the open editor shows, or `None` when no editor draft
    /// is held. Public because the tests and the parity checks ask it.
    pub fn syntax_editor_section(&self) -> Option<crate::syntax_editor::Section> {
        self.syntax_editor.as_ref().map(|d| d.section())
    }

    /// The **whole draft** the open editor holds — the values of every
    /// section, shown or not. Public because a test that proves a draft
    /// survives a switch must read what the screen no longer draws.
    pub fn syntax_editor_values(&self) -> Vec<(String, String)> {
        self.syntax_editor
            .as_ref()
            .map(|d| d.values().to_vec())
            .unwrap_or_default()
    }

    /// The **section** moved: the person chose another answer of the
    /// *Section* row — by the list, by a click, or by the keyboard's arrows
    /// through the list. The draft is updated from the rows that are going
    /// away, the panel is rebuilt for the section that is coming, and the
    /// keyboard **stays on the selector**: the person is choosing sections,
    /// and a caret that jumped into a field would put their next character
    /// somewhere they did not type it.
    ///
    /// It is called wherever the sheet calls [`Self::sync_sheet_tab`] and in
    /// [`Self::panel_select_choose`], and it is a no-op unless the open panel
    /// **is** the editor and the selector's answer differs from the draft's
    /// section.
    pub(crate) fn syntax_editor_sync_section(&mut self) {
        if !self.syntax_editor_is_open() || self.syntax_editor.is_none() {
            return;
        }
        let Some(modal) = self.modal.as_ref() else {
            return;
        };
        let values = modal.submit();
        let Some(section) = crate::syntax_editor::Section::of(&values) else {
            return;
        };
        let moved = {
            let Some(draft) = self.syntax_editor.as_mut() else {
                return;
            };
            let moved = draft.section() != section;
            draft.merge(&values);
            moved
        };
        if !moved {
            self.request_redraw();
            return;
        }
        let Some(panel) = self.syntax_editor.as_ref().map(|d| d.panel()) else {
            return;
        };
        self.replace_modal(panel);
        if let Some(m) = self.modal.as_mut() {
            if let Some(i) = m.rows.iter().position(|r| {
                matches!(r, crate::modal::ModalRow::Select { key, .. }
                    if key == crate::syntax_editor::SECTION_KEY)
            }) {
                m.focus = i;
            }
        }
        self.request_redraw();
    }

    /// The editor's **slot** row names a slot: that slot's file is loaded.
    ///
    /// ## Why the panel reloads
    ///
    /// Because a person who types `custom-2` means **"edit `custom-2`"**, and
    /// a panel that kept showing the previous slot's fields would write them
    /// into `custom-2` on the next save — which is how a definition is lost.
    /// The reload brings the **file's** own fields, and a file that does not
    /// parse brings **the reason it does not parse**, because the editor is
    /// where a person looks when the highlighting does nothing.
    ///
    /// ## Why only a **complete** slot name reloads
    ///
    /// Because the row is typed one character at a time, and `c` is not a
    /// slot: a reload per character would replace the panel under the caret
    /// on every key. The load happens once, when the name is a slot.
    pub(super) fn syntax_editor_load_slot(&mut self, before: &str, after: &str) {
        if before == after {
            return;
        }
        if !emuterra_termcore::syntax::custom::CUSTOM_NAMES.contains(&after) {
            return;
        }
        let dir = self.syntax_dir();
        let file = crate::syntax_editor::default_file(&dir, after);
        // The **draft** comes from the file the new slot names — the values
        // of the slot that was being typed out do not follow the person to
        // the slot they just named, because a *Save* would otherwise write
        // them into it.
        let mut draft = crate::syntax_editor::Draft::open(&dir, after);
        draft.set_value("file", &file.display().to_string());
        let panel = draft.panel();
        self.syntax_editor = Some(draft);
        self.replace_modal(panel);
        // The caret goes back to the **Definition** row — which is drawn on
        // the **General** section, the one a slot is named on: the person is
        // naming the slot, and a caret that jumped to another row would put
        // their next character in the wrong field. The row the reload added —
        // the reason a file is broken — shifts the indices, so the focus
        // cannot simply be kept.
        if let Some(m) = self.modal.as_mut() {
            if let Some(i) = m.rows.iter().position(
                |r| matches!(r, crate::modal::ModalRow::Input { key, .. } if key == "slot"),
            ) {
                m.focus = i;
            }
        }
        self.note = tr!("status.syntax-loaded", "after" => after);
    }

    /// What a button in the **syntax editor** does.
    ///
    /// The panel **stays open** for everything but `save` and `cancel`: the
    /// editor is a form, and a form that closes on every press is a form a
    /// person cannot use.
    ///
    /// The `values` are the rows the panel **shows** — one section of the
    /// form. They are merged into the window's [`Draft`] first, and the
    /// answer — a definition to write, samples to fill — is the **whole**
    /// draft: the eight colour lists a person typed before switching to this
    /// section are part of the definition the button acts on, whatever
    /// section the keyboard happens to be looking at.
    ///
    /// [`Draft`]: crate::syntax_editor::Draft
    pub fn syntax_editor_button(&mut self, button: String, values: Vec<(String, String)>) {
        let dir = self.syntax_dir();
        // The submitted values land in the draft — and a caller that handed
        // the answer over without the window opening the editor (a test, a
        // direct parity call) gets a draft seeded from the slot the values
        // name, so one rule reads the form either way.
        if let Some(draft) = self.syntax_editor.as_mut() {
            draft.merge(&values);
        } else {
            let slot = crate::syntax_editor::slot_from(&values);
            let mut draft = crate::syntax_editor::Draft::open(
                &dir,
                if slot.is_empty() { "custom-1" } else { &slot },
            );
            draft.merge(&values);
            self.syntax_editor = Some(draft);
        }
        match button.as_str() {
            "samples" => {
                let outcome = {
                    let Some(draft) = self.syntax_editor.as_mut() else {
                        return;
                    };
                    match draft.definition() {
                        Ok(mut def) => {
                            let filled = crate::syntax_editor::fill_with_samples(&mut def);
                            draft.apply(&def);
                            Ok(filled)
                        }
                        Err(why) => Err(why),
                    }
                };
                let filled = match outcome {
                    Ok(filled) => filled,
                    Err(why) => {
                        self.note = why.to_string();
                        self.request_redraw();
                        return;
                    }
                };
                let Some(panel) = self.syntax_editor.as_ref().map(|d| d.panel()) else {
                    return;
                };
                self.replace_modal(panel);
                self.note = tr!("status.slots-filled", "filled" => &filled.to_string());
            }
            "import" => {
                let file = match self.syntax_editor.as_ref() {
                    Some(draft) => draft.file(),
                    None => return,
                };
                let text = match std::fs::read_to_string(&file) {
                    Ok(t) => t,
                    Err(e) => {
                        self.note = tr!("status.file-read-failed", "file" => &file.display().to_string(), "e" => &e.to_string());
                        self.request_redraw();
                        return;
                    }
                };
                let imported = match crate::syntax_editor::from_file(&text) {
                    Ok(v) => v,
                    Err(why) => {
                        self.note = tr!("status.file-parse-failed", "file" => &file.display().to_string(), "why" => &why.to_string());
                        self.request_redraw();
                        return;
                    }
                };
                {
                    // The slot and the file stay the person's: an import
                    // brings the **contents**, and `from_file` carries no
                    // slot and no file to bring.
                    let Some(draft) = self.syntax_editor.as_mut() else {
                        return;
                    };
                    for (key, value) in &imported {
                        draft.set_value(key, value);
                    }
                }
                let Some(panel) = self.syntax_editor.as_ref().map(|d| d.panel()) else {
                    return;
                };
                self.replace_modal(panel);
                self.note = tr!("status.file-imported", "file" => &file.display().to_string());
            }
            "export" => {
                let Some(draft) = self.syntax_editor.as_ref() else {
                    return;
                };
                let file = draft.file();
                let text = match crate::syntax_editor::to_file(draft.values()) {
                    Ok(t) => t,
                    Err(why) => {
                        self.note = why.to_string();
                        self.request_redraw();
                        return;
                    }
                };
                self.note = match crate::syntax_editor::write_file(&file, &text) {
                    Ok(()) => tr!("status.file-exported", "file" => &file.display().to_string()),
                    Err(why) => why.to_string(),
                };
            }
            "save" => {
                let slot = match self.syntax_editor.as_ref() {
                    Some(draft) => draft.slot(),
                    None => return,
                };
                // The slot is **checked** before anything is written: a name
                // that is not one of the eight would write a file that can
                // never be used, and a person who typed `custom-9` would have
                // a file on disk and no definition.
                if !emuterra_termcore::syntax::custom::CUSTOM_NAMES.contains(&slot.as_str()) {
                    self.note = tr!("status.slot-not-user-definition", "slot" => &slot.to_string(), "names" => &emuterra_termcore::syntax::custom::CUSTOM_NAMES.join("  ").to_string());
                    self.request_redraw();
                    return;
                }
                if dir.as_os_str().is_empty() {
                    self.note = tr!("status.no-syntax-directory");
                    self.request_redraw();
                    return;
                }
                let file = crate::syntax_editor::default_file(&dir, &slot);
                let text = {
                    let Some(draft) = self.syntax_editor.as_ref() else {
                        return;
                    };
                    match crate::syntax_editor::to_file(draft.values()) {
                        Ok(t) => t,
                        Err(why) => {
                            self.note = why.to_string();
                            self.request_redraw();
                            return;
                        }
                    }
                };
                if let Err(why) = crate::syntax_editor::write_file(&file, &text) {
                    self.note = why.to_string();
                    self.request_redraw();
                    return;
                }
                // The definition is the one in force for the pane the menu was
                // opened on — the same "that pane only" rule the submenu has.
                let definition = crate::syntax::resolve(&slot, &dir);
                let pane = self.context_pane.or_else(|| self.active_pane_index());
                self.close_modal();
                match definition {
                    Ok(d) => {
                        if let Some(pane) = pane {
                            self.set_pane_syntax(pane, d);
                        }
                        self.note = tr!("status.slot-saved", "slot" => &slot.to_string());
                    }
                    Err(why) => {
                        self.note = tr!("status.slot-saved-not-usable", "slot" => &slot.to_string(), "why" => &why.to_string())
                    }
                }
            }
            // `cancel` — and anything else the panel does not own.
            _ => {
                self.close_modal();
                self.note = tr!("status.syntax-editor-closed");
            }
        }
        self.request_redraw();
    }

    /// Gives a pane its own definition — the right-click submenu's choice.
    ///
    /// The window writes nothing, so the next start-up is the global again.
    pub fn set_pane_syntax(&mut self, pane: usize, definition: crate::syntax::Definition) -> bool {
        let Some(p) = self.panes.get_mut(pane) else {
            return false;
        };
        if p.syntax.as_ref().map(|d| d.name()) == Some(definition.name()) {
            return false;
        }
        p.syntax = Some(definition);
        // The pane's cache holds the spans the **old** definition produced.
        if pane < self.syntax_caches.len() {
            self.syntax_caches[pane].clear();
        }
        true
    }
}
impl TerminalApp {
    /// The spans for one pane's `snapshot`, or **nothing** when no definition is
    /// installed.
    ///
    /// `None` and `Some(vec![])` mean the same thing to the renderer — every cell
    /// keeps its own colour — and `None` is the cheaper of the two: no row is
    /// hashed, no `text()` is built, and a window with no definition pays **zero**
    /// for a feature it does not have.
    ///
    /// **`pub`, like `Snapshot::of`** — the draw path and the tests are the two
    /// callers, and a method only the draw path could reach would be a rule no
    /// test could ask about, which is the defect this crate keeps finding. It is
    /// `&mut self` because it fills the pane's cache.
    pub fn syntax_spans(
        &mut self,
        pane: usize,
        snapshot: &emuterra_termcore::Snapshot,
    ) -> Option<Vec<Vec<Span>>> {
        let alt = self.pane_is_alt_screen(pane);
        // The pane's **own** definition, or the window's global one. The borrow
        // is of `self.panes` and of `self.syntax` — two different fields, so the
        // mutable borrow of the cache below cannot conflict with either.
        let hl = {
            // A pane the app wrote itself (a failed connect, a placeholder) is
            // not program output: it is not syntax-highlighted.
            if self
                .panes
                .get(pane)
                .is_some_and(|p| p.retry_button.is_some())
            {
                return None;
            }
            let def = match self.panes.get(pane).and_then(|p| p.syntax.as_ref()) {
                Some(def) => def,
                None => &self.syntax,
            };
            let hl = def.highlighter()?.clone();
            hl
        };
        while self.syntax_caches.len() <= pane {
            self.syntax_caches.push(RowCache::new());
        }
        // Two fields of `self` and one method that wants `&mut self.syntax_caches`:
        // the highlighter is borrowed immutably from one field while the cache is
        // borrowed mutably from another, which a borrow checker accepts and a
        // single `&mut self` helper would not. Hence the split.
        let options = self.syntax_options;
        let cache = &mut self.syntax_caches[pane];
        let mut spans = emuterra_termcore::syntax::highlight(snapshot, alt, &hl, &options, cache);
        // `terminal.url_underline` is the **Underline slot**, and the URLs are
        // what is in it. Turning it off removes the underline and nothing else
        // — the words the definition colours are still coloured.
        if !self.url_underline {
            for row in spans.iter_mut() {
                row.retain(|s| s.slot != Slot::Underline);
            }
        }
        Some(spans)
    }

    /// How many rows are cached across every pane — the number a test asks so the
    /// invalidation is observable without timing anything.
    pub fn syntax_cached_rows(&self) -> usize {
        self.syntax_caches.iter().map(RowCache::len).sum()
    }

    /// Whether **any** pane is highlighted: the global one, or one of a pane's
    /// own.
    ///
    /// The question a window asks before it pays for the row cache, and it is
    /// asked of the **panes** rather than of the global alone: a window whose
    /// global is `none` and whose one pane was switched to `standard` by the
    /// submenu is a window that highlights.
    pub fn has_syntax(&self) -> bool {
        if self.syntax.highlighter().is_some() {
            return true;
        }
        self.panes
            .iter()
            .any(|p| p.syntax.as_ref().is_some_and(|d| !d.is_none()))
    }

    /// Drops the caches of panes that no longer exist.
    ///
    /// A cache holds **another session's rows' spans**, and the wrong answer here is
    /// a plausible one rather than a loud one: a pane opened later in the same slot
    /// inherits spans computed from the old one's text and is drawn in colours
    /// nobody asked for. Closing a pane is therefore an event the cache has to hear
    /// about, and this is that call. Called from [`TerminalApp::close_pane`].
    pub fn forget_syntax_caches_above(&mut self, panes: usize) {
        self.syntax_caches.truncate(panes);
    }
}
