use super::*;

/// The application's own key bindings, parsed from the settings.
///
/// **One struct rather than a list of separate parameters**, because there are two of
/// them now and a third would make `action_for(key, &a, &b, &c)` a function whose
/// arguments cannot be told apart at the call site — the reason `action_for` took a
/// `Binding` named `quit` rather than something called `binding`.
///
/// **Not `Copy`**, and that is a consequence of the `refused` list: a `Vec` cannot be
/// copied, and the list is a fact about **this** settings file rather than about
/// the chords. Every place that used to copy the whole struct now clones it, and
/// the clone is a few chords and a short list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bindings {
    /// The sequence that closes the window. `terminal.quit_key`.
    pub quit: Binding,
    /// The sequence that closes the active tab. `terminal.close_tab_key`.
    pub close_tab: Binding,
    /// The sequence that shows the instrumentation overlay. `ui.overlay_key`.
    ///
    /// A **binding** and not a hard-coded `F12`, because `terminal.close_tab_key` is a
    /// binding and an application with two hard-coded keys and fourteen configurable ones
    /// is an application whose two hard-coded keys collide with the user's terminal.
    pub overlay: Binding,
    /// The sequence that opens the sidebar filter. `ui.session_browser_key`.
    ///
    /// `Ctrl+Shift+S`, which is the PLAN's **Session browser** row — a binding
    /// and not a hard-coded key, for the reason the overlay's is: two
    /// hard-coded keys in an application with fifteen configurable ones collide
    /// with somebody's terminal.
    pub filter: Binding,
    /// `terminal.zoom_in_key`, `terminal.zoom_out_key` and `terminal.zoom_reset_key`.
    pub zoom_in: Binding,
    pub zoom_out: Binding,
    pub zoom_reset: Binding,
    /// The sequence that opens the scrollback search. `ui.search_key`.
    pub find: Binding,
    /// The sequence that opens the help panel. `ui.help_key`.
    ///
    /// **A binding and not a literal `F1`**, for the reason [`Bindings::overlay`] is
    /// one.
    pub help: Binding,
    /// The two chords that cut the active pane — `terminal.split_vertical_key` and
    /// `terminal.split_horizontal_key`.
    ///
    /// **Bindings and not two `Ctrl+Shift` chords in the window**, for the reason
    /// [`Bindings::overlay`] is one. `Ctrl+Shift+O` is readline's "kill to end of
    /// line" in some shells, which is exactly the class of chord a person needs to be
    /// able to move.
    pub split_vertical: Binding,
    pub split_horizontal: Binding,
    /// The sequence that turns broadcast on and off. `terminal.broadcast_key`.
    ///
    /// **A binding and not a literal `Ctrl+Shift+B`**, for the reason [`Bindings::overlay`] is one,
    /// and with the same evidence behind it: `Ctrl+Shift+B` is a chord a remote program's own
    /// binding can want, and there is no reason the window should win.
    ///
    /// What this key is **not** is a setting for the flag itself — broadcast is off by
    /// default and never persisted, so there is no `terminal.broadcast`  <!-- named-keys: absent -->
    /// to read. The marker is the checker's `named-keys: absent` bucket, which is for
    /// exactly this: a line that says a key does not exist, rather than one that uses it.
    pub broadcast: Binding,
    /// The sequence that collapses the sidebar and brings it back.
    /// `ui.sidebar_toggle_key`.
    ///
    /// **A binding and not a literal `Ctrl+Shift+J`**, for the reason
    /// [`Bindings::overlay`] is one — and because the chord the **menu** prints
    /// beside *Show sidebar* has to be **this person's** chord, not the schema's
    /// default. The two read the same value, so they cannot disagree.
    pub sidebar_toggle: Binding,
    /// The sequence that opens the **parallel dialog**.
    ///
    /// **A binding and not a literal `Ctrl+Shift+X`**, for the reason
    /// [`Bindings::overlay`] is one — and because the chord the *Tools → Run on
    /// many hosts…* row prints beside it has to be **this person's** chord, not
    /// the schema's default. The two read the same value, so they cannot
    /// disagree.
    pub parallel: Binding,
    /// The sequence that opens the **tunnels panel**.
    ///
    /// **A binding and not a literal `Ctrl+Shift+U`**, for the reason
    /// [`Bindings::overlay`] is one — and because the chord the *Tools → Port
    /// forwarding…* row prints beside it has to be **this person's** chord,
    /// not the schema's default. The two read the same value, so they cannot
    /// disagree.
    pub tunnels: Binding,
    /// The sequence that opens the **command palette** (`ui.command_palette_key`).
    pub command_palette: Binding,
    /// The sequence that re-reads the ssh config and refreshes the tree.
    /// `ui.reload_ssh_config_key` (`Ctrl+Shift+R`).
    pub reload_ssh_config: Binding,
    /// `terminal.new_tab_key`.
    ///
    /// **A binding and not a literal `Ctrl+Shift+T`**, for the reason
    /// [`Bindings::overlay`] is one.
    pub new_tab: Binding,
    /// `terminal.new_window_key` (`Ctrl+Shift+N`): a new window of this process with a fresh
    /// local shell.
    pub new_window: Binding,
    /// The sequence that moves to the next tab. `terminal.next_tab_key`.
    pub next_tab: Binding,
    /// The sequence that moves to the previous tab.
    /// `terminal.prev_tab_key`.
    pub prev_tab: Binding,
    /// The sequence that moves the focus to the **next pane** of the active tab.
    /// `terminal.next_pane_key`.
    ///
    /// **A binding and not a literal `Ctrl+Alt+Right`**, for the reason
    /// [`Bindings::overlay`] is one — and because some desktops already have
    /// that chord, and a person whose desktop has it needs somewhere to move it
    /// to.
    pub next_pane: Binding,
    /// The sequence that moves the focus to the **previous pane** of the active
    /// tab. `terminal.prev_pane_key`.
    pub prev_pane: Binding,
    /// The sequence that exchanges the focused pane with the **next** one.
    /// `terminal.swap_pane_next_key`.
    pub swap_pane_next: Binding,
    /// The sequence that exchanges the focused pane with the **previous** one.
    /// `terminal.swap_pane_prev_key`.
    pub swap_pane_prev: Binding,
    /// The sequence that moves the focused pane into a **new window of this
    /// process**, with its session running. `terminal.detach_pane_key`.
    ///
    /// A **binding and not a literal `Ctrl+Shift+D`**, for the reason
    /// [`Bindings::next_pane`] is one.
    pub detach_pane: Binding,
    /// The sequence that pastes the clipboard. `terminal.paste_key`.
    ///
    /// **The chord the context menu's *Paste* row prints**, so the menu's row and
    /// this key are one feature — which is what
    /// [`menu_chord_conflicts`] checks.
    pub paste: Binding,
    /// The sequence that copies the selection. `terminal.copy_key`.
    ///
    /// **The chord the context menu's *Copy* row prints**, so the menu's row
    /// and this key are one feature — which is what
    /// [`menu_chord_conflicts`] checks.
    pub copy: Binding,
    /// The sequence that enters **copy mode**. `terminal.copy_mode_key`.
    ///
    /// The chord is **ours**: the claim that `ctrl+shift+space` is Alacritty's
    /// default was never verified and is dropped. It is a binding and not a
    /// literal, for the reason [`Bindings::overlay`] is one — a person whose
    /// program already takes the chord needs somewhere to move it to.
    ///
    /// The **mode** is honoured only when `terminal.copy_mode_keys` is `true`,
    /// and that switch is **not** here: it is a flag and not a chord, and the
    /// window reads it beside the bindings.
    pub copy_mode: Binding,
    /// The sequence that selects everything. `terminal.select_all_key`.
    ///
    /// **The chord the context menu prints** beside its own *Select All* row,
    /// so the menu's row and this key are one feature — which is what
    /// [`menu_chord_conflicts`] checks.
    pub select_all: Binding,
    /// The sequence that selects from the cursor to the start of its line.
    /// `terminal.select_to_line_start_key`.
    ///
    /// **The chord the context menu prints** beside its own *Select to Line
    /// Start* row, for the reason [`Bindings::select_all`] gives.
    pub select_to_line_start: Binding,
    /// The sequence that selects from the cursor to the end of its line.
    /// `terminal.select_to_line_end_key`.
    ///
    /// **The chord the context menu prints** beside its own *Select to Line
    /// End* row, for the reason [`Bindings::select_all`] gives.
    pub select_to_line_end: Binding,
    /// The sequence that clears the scrollback; the screen stays.
    /// `terminal.clear_scrollback_key`.
    ///
    /// **The chord the context menu prints** beside its own *Clear Scrollback
    /// and Screen* row, for the reason [`Bindings::select_all`] gives.
    pub clear_scrollback: Binding,
    /// The sequence that moves the view to the **previous** prompt.
    /// `terminal.prev_prompt_key`.
    ///
    /// A **binding** and not a literal, for the reason [`Bindings::overlay`]
    /// is one: `Alt+Up` is readline's *previous history* and a program's own
    /// key, so a person who wants the window to have it needs somewhere to
    /// move it to.
    pub prev_prompt: Binding,
    /// The sequence that moves the view to the **next** prompt.
    /// `terminal.next_prompt_key`.
    pub next_prompt: Binding,
    /// The sequence that puts the **last command** back on the line.
    /// `terminal.rerun_key`.
    ///
    /// The **chord the context menu prints** beside its own *Re-run Last
    /// Command* row, so the row and the key are one feature — which is what
    /// [`menu_chord_conflicts`] checks.
    pub rerun: Binding,
    /// The sequence that marks the **cursor's line** as a prompt.
    /// `terminal.mark_prompt_key`.
    ///
    /// The **chord the context menu prints** beside its own *Mark Prompt* row,
    /// for the reason [`Bindings::rerun`] gives.
    pub mark_prompt: Binding,
    /// The sequence that gives the quick-connect row the keyboard.
    /// `ui.quick_connect_key`.
    ///
    /// **`Ctrl+Shift+P` and not `Ctrl+P`**, for the reason the schema's row says:
    /// `Ctrl+P` is readline's and Emacs's *previous line*.
    pub quick_connect: Binding,
    /// The sequence that opens the **AI palette** — `ai.palette_key`.
    ///
    /// A **binding** and not a literal `Ctrl+Shift+I`, for the reason
    /// [`Bindings::overlay`] is one: the chord is in the schema, and a person
    /// whose shell already takes it needs to be able to move it.
    ///
    /// The key is a **`global`** one — the palette is the window's, not a
    /// pane's — so it is checked before the pane's own chords.
    pub ai_palette: Binding,
    /// The sequence that opens the **menu bar** from the keyboard, with its first
    /// enabled row highlighted. `ui.menu_bar_key`.
    ///
    /// **A binding and not a literal `Ctrl+F10`**, for the reason
    /// [`Bindings::overlay`] is one: a person whose program already takes it needs
    /// somewhere to move it to.
    pub menu_bar: Binding,
    /// The sequence that moves the keyboard to the **next** focus region —
    /// Terminal → Tree → Tabs → Terminal. `ui.focus_region_key`.
    pub focus_region: Binding,
    /// The sequence that moves the keyboard to the **previous** focus region.
    /// `ui.focus_region_back_key`.
    pub focus_region_back: Binding,
    /// The binding keys the **settings file refused** — the file named a value
    /// the schema does not accept, so the schema's own default is in force.
    ///
    /// ## Why the window carries this
    ///
    /// Because a refused value leaves **no trace in the values**: the settings
    /// hold the schema's default for a refused key exactly as they hold it for
    /// a key the file never mentioned. A person whose `Ctrl+Shift+V` was
    /// ignored would have no way to tell which of their settings was dropped —
    /// so the window has to be able to **name** the key, and the settings file
    /// is where the name is.
    ///
    /// The list is **empty** for the schema's defaults, which is the ordinary
    /// case.
    pub refused: Vec<&'static str>,
}
impl Default for Bindings {
    /// The **schema's** defaults — every key's own default sequence.
    ///
    /// A struct literal that names every field is a list to keep in step with
    /// [`Bindings`], and the step that is missed is a test that quietly stops
    /// testing the binding it meant to. `..Default::default()` says "and the
    /// rest are the schema's", which cannot drift.
    fn default() -> Self {
        Self::schema_defaults()
    }
}
impl Bindings {
    /// The bindings a bootstrap gets when a chord in the settings file does not parse:
    /// **every** key's schema default, read from `SPECS`.
    ///
    /// ## Why this exists as a constructor and not as three hand-written blocks
    ///
    /// `main.rs`, `examples/shell.rs` and `examples/ssh.rs` all need "the bindings when
    /// `from_settings` said no". Each wrote its own, and each spelled out the same twelve
    /// chords — eight of them from `DEFAULT_*` constants and four (`ctrl+q`,
    /// `ctrl+shift+w`, `f12`, `ctrl+shift+s`) written inline. Twelve copies of twelve
    /// values, in the one code path a person reaches only when something has already gone
    /// wrong, which is the path nobody looks at twice.
    ///
    /// `Binding::never` for a chord the schema spells in a way this build cannot parse is
    /// the honest answer: the alternative is to panic in the very path that exists
    /// because something was wrong to begin with.
    pub fn schema_defaults() -> Self {
        use emuterra_session::defaults::default_str;
        let key = |k: &str| parse_binding(default_str(k));
        let never = Binding::never;
        Self {
            filter: key("ui.session_browser_key").unwrap_or_else(never),
            quit: key("terminal.quit_key").unwrap_or_else(never),
            close_tab: key("terminal.close_tab_key").unwrap_or_else(never),
            overlay: key("ui.overlay_key").unwrap_or_else(never),
            zoom_in: key("terminal.zoom_in_key").unwrap_or_else(never),
            zoom_out: key("terminal.zoom_out_key").unwrap_or_else(never),
            zoom_reset: key("terminal.zoom_reset_key").unwrap_or_else(never),
            find: key("ui.search_key").unwrap_or_else(never),
            help: key("ui.help_key").unwrap_or_else(never),
            split_vertical: key("terminal.split_vertical_key").unwrap_or_else(never),
            split_horizontal: key("terminal.split_horizontal_key").unwrap_or_else(never),
            broadcast: key("terminal.broadcast_key").unwrap_or_else(never),
            sidebar_toggle: key("ui.sidebar_toggle_key").unwrap_or_else(never),
            new_tab: key("terminal.new_tab_key").unwrap_or_else(never),
            new_window: key("terminal.new_window_key").unwrap_or_else(never),
            next_tab: key("terminal.next_tab_key").unwrap_or_else(never),
            prev_tab: key("terminal.prev_tab_key").unwrap_or_else(never),
            next_pane: key("terminal.next_pane_key").unwrap_or_else(never),
            prev_pane: key("terminal.prev_pane_key").unwrap_or_else(never),
            swap_pane_next: key("terminal.swap_pane_next_key").unwrap_or_else(never),
            swap_pane_prev: key("terminal.swap_pane_prev_key").unwrap_or_else(never),
            detach_pane: key("terminal.detach_pane_key").unwrap_or_else(never),
            paste: key("terminal.paste_key").unwrap_or_else(never),
            copy: key("terminal.copy_key").unwrap_or_else(never),
            copy_mode: key("terminal.copy_mode_key").unwrap_or_else(never),
            select_all: key("terminal.select_all_key").unwrap_or_else(never),
            select_to_line_start: key("terminal.select_to_line_start_key").unwrap_or_else(never),
            select_to_line_end: key("terminal.select_to_line_end_key").unwrap_or_else(never),
            parallel: key("ui.parallel_key").unwrap_or_else(never),
            tunnels: key("ui.tunnels_key").unwrap_or_else(never),
            command_palette: key("ui.command_palette_key").unwrap_or_else(never),
            reload_ssh_config: key("ui.reload_ssh_config_key").unwrap_or_else(never),
            clear_scrollback: key("terminal.clear_scrollback_key").unwrap_or_else(never),
            prev_prompt: key("terminal.prev_prompt_key").unwrap_or_else(never),
            next_prompt: key("terminal.next_prompt_key").unwrap_or_else(never),
            rerun: key("terminal.rerun_key").unwrap_or_else(never),
            mark_prompt: key("terminal.mark_prompt_key").unwrap_or_else(never),
            quick_connect: key("ui.quick_connect_key").unwrap_or_else(never),
            ai_palette: key("ai.palette_key").unwrap_or_else(never),
            menu_bar: key("ui.menu_bar_key").unwrap_or_else(never),
            focus_region: key("ui.focus_region_key").unwrap_or_else(never),
            focus_region_back: key("ui.focus_region_back_key").unwrap_or_else(never),
            // The schema's own defaults refuse nothing.
            refused: Vec::new(),
        }
    }

    /// Every binding, or `None` if any spec does not parse.
    ///
    /// `None` for **any** of them, deliberately: an application that starts with half
    /// its bindings and no warning is an application in which `ctrl+w` closes a tab
    /// on one machine and does nothing on another.
    pub fn from_settings(settings: &emuterra_session::Settings) -> Option<Self> {
        Some(Self {
            quit: parse_binding(settings.get_str("terminal.quit_key")?)?,
            close_tab: parse_binding(settings.get_str("terminal.close_tab_key")?)?,
            overlay: parse_binding(settings.str_or_default("ui.overlay_key"))?,
            filter: parse_binding(settings.str_or_default("ui.session_browser_key"))?,
            zoom_in: parse_binding(settings.str_or_default("terminal.zoom_in_key"))?,
            zoom_out: parse_binding(settings.str_or_default("terminal.zoom_out_key"))?,
            zoom_reset: parse_binding(settings.str_or_default("terminal.zoom_reset_key"))?,
            find: parse_binding(settings.str_or_default("ui.search_key"))?,
            help: parse_binding(settings.str_or_default("ui.help_key"))?,
            split_vertical: parse_binding(settings.str_or_default("terminal.split_vertical_key"))?,
            split_horizontal: parse_binding(
                settings.str_or_default("terminal.split_horizontal_key"),
            )?,
            broadcast: parse_binding(settings.str_or_default("terminal.broadcast_key"))?,
            sidebar_toggle: parse_binding(settings.str_or_default("ui.sidebar_toggle_key"))?,
            new_tab: parse_binding(settings.str_or_default("terminal.new_tab_key"))?,
            new_window: parse_binding(settings.str_or_default("terminal.new_window_key"))?,
            next_tab: parse_binding(settings.str_or_default("terminal.next_tab_key"))?,
            prev_tab: parse_binding(settings.str_or_default("terminal.prev_tab_key"))?,
            next_pane: parse_binding(settings.str_or_default("terminal.next_pane_key"))?,
            prev_pane: parse_binding(settings.str_or_default("terminal.prev_pane_key"))?,
            swap_pane_next: parse_binding(settings.str_or_default("terminal.swap_pane_next_key"))?,
            swap_pane_prev: parse_binding(settings.str_or_default("terminal.swap_pane_prev_key"))?,
            detach_pane: parse_binding(settings.str_or_default("terminal.detach_pane_key"))?,
            paste: parse_binding(settings.str_or_default("terminal.paste_key"))?,
            copy: parse_binding(settings.str_or_default("terminal.copy_key"))?,
            copy_mode: parse_binding(settings.str_or_default("terminal.copy_mode_key"))?,
            select_all: parse_binding(settings.str_or_default("terminal.select_all_key"))?,
            select_to_line_start: parse_binding(
                settings.str_or_default("terminal.select_to_line_start_key"),
            )?,
            select_to_line_end: parse_binding(
                settings.str_or_default("terminal.select_to_line_end_key"),
            )?,
            parallel: parse_binding(settings.str_or_default("ui.parallel_key"))?,
            tunnels: parse_binding(settings.str_or_default("ui.tunnels_key"))?,
            command_palette: parse_binding(settings.str_or_default("ui.command_palette_key"))?,
            clear_scrollback: parse_binding(
                settings.str_or_default("terminal.clear_scrollback_key"),
            )?,
            reload_ssh_config: parse_binding(settings.str_or_default("ui.reload_ssh_config_key"))?,
            prev_prompt: parse_binding(settings.str_or_default("terminal.prev_prompt_key"))?,
            next_prompt: parse_binding(settings.str_or_default("terminal.next_prompt_key"))?,
            rerun: parse_binding(settings.str_or_default("terminal.rerun_key"))?,
            mark_prompt: parse_binding(settings.str_or_default("terminal.mark_prompt_key"))?,
            quick_connect: parse_binding(settings.str_or_default("ui.quick_connect_key"))?,
            ai_palette: parse_binding(settings.str_or_default("ai.palette_key"))?,
            menu_bar: parse_binding(settings.str_or_default("ui.menu_bar_key"))?,
            focus_region: parse_binding(settings.str_or_default("ui.focus_region_key"))?,
            focus_region_back: parse_binding(settings.str_or_default("ui.focus_region_back_key"))?,
            refused: emuterra_session::keybinds::refused_bindings(settings),
        })
    }

    /// Every binding, with **each key** falling back on its own.
    ///
    /// ## Why this is not [`Self::from_settings`]
    ///
    /// `from_settings` says **no** when one key does not parse, and the window
    /// then falls back to the schema's defaults for **every** key. That is the
    /// right answer at **start-up** — a window with half its bindings is a
    /// window that behaves differently on two machines — but it is the wrong
    /// answer **after a recording**: a person who bound a two-step chord (a
    /// sequence the schema holds and this window's one-step [`Binding`] cannot)
    /// would lose every other binding they had, because of one key they
    /// cannot use yet.
    ///
    /// So this one falls back **per key**: the key that does not parse gets
    /// the schema's default, every other key keeps the person's own value, and
    /// the key that was refused is **named** in `refused` — so the status strip
    /// says which one it was.
    pub fn from_settings_lenient(settings: &emuterra_session::Settings) -> Self {
        use emuterra_session::defaults::default_str;
        let mut refused: Vec<&'static str> = emuterra_session::keybinds::refused_bindings(settings);
        let mut take = |key: &'static str| -> Binding {
            match parse_binding(settings.str_or_default(key)) {
                Some(binding) => binding,
                None => {
                    if !refused.contains(&key) {
                        refused.push(key);
                    }
                    parse_binding(default_str(key)).unwrap_or_else(Binding::never)
                }
            }
        };
        let bindings = Self {
            filter: take("ui.session_browser_key"),
            quit: take("terminal.quit_key"),
            close_tab: take("terminal.close_tab_key"),
            overlay: take("ui.overlay_key"),
            zoom_in: take("terminal.zoom_in_key"),
            zoom_out: take("terminal.zoom_out_key"),
            zoom_reset: take("terminal.zoom_reset_key"),
            find: take("ui.search_key"),
            help: take("ui.help_key"),
            split_vertical: take("terminal.split_vertical_key"),
            split_horizontal: take("terminal.split_horizontal_key"),
            broadcast: take("terminal.broadcast_key"),
            sidebar_toggle: take("ui.sidebar_toggle_key"),
            new_tab: take("terminal.new_tab_key"),
            new_window: take("terminal.new_window_key"),
            next_tab: take("terminal.next_tab_key"),
            prev_tab: take("terminal.prev_tab_key"),
            next_pane: take("terminal.next_pane_key"),
            prev_pane: take("terminal.prev_pane_key"),
            swap_pane_next: take("terminal.swap_pane_next_key"),
            swap_pane_prev: take("terminal.swap_pane_prev_key"),
            detach_pane: take("terminal.detach_pane_key"),
            paste: take("terminal.paste_key"),
            copy: take("terminal.copy_key"),
            copy_mode: take("terminal.copy_mode_key"),
            select_all: take("terminal.select_all_key"),
            select_to_line_start: take("terminal.select_to_line_start_key"),
            select_to_line_end: take("terminal.select_to_line_end_key"),
            parallel: take("ui.parallel_key"),
            tunnels: take("ui.tunnels_key"),
            command_palette: take("ui.command_palette_key"),
            reload_ssh_config: take("ui.reload_ssh_config_key"),
            clear_scrollback: take("terminal.clear_scrollback_key"),
            prev_prompt: take("terminal.prev_prompt_key"),
            next_prompt: take("terminal.next_prompt_key"),
            rerun: take("terminal.rerun_key"),
            mark_prompt: take("terminal.mark_prompt_key"),
            quick_connect: take("ui.quick_connect_key"),
            ai_palette: take("ai.palette_key"),
            menu_bar: take("ui.menu_bar_key"),
            focus_region: take("ui.focus_region_key"),
            focus_region_back: take("ui.focus_region_back_key"),
            refused: Vec::new(),
        };
        let mut out = Self {
            refused,
            ..bindings
        };
        // A chord whose prefix is also a whole binding is refused: the schema's default
        // takes its place and the key is named on the status strip.
        for key in out.conflicting_chords() {
            use emuterra_session::defaults::default_str;
            if let Some((_, b)) = out.named_mut().into_iter().find(|(k, _)| *k == key) {
                *b = parse_binding(default_str(key)).unwrap_or_else(Binding::never);
            }
            if !out.refused.contains(&key) {
                out.refused.push(key);
            }
        }
        out
    }

    /// Every binding with the settings key that holds it.
    pub(super) fn named_mut(&mut self) -> Vec<(&'static str, &mut Binding)> {
        vec![
            ("ui.session_browser_key", &mut self.filter),
            ("terminal.quit_key", &mut self.quit),
            ("terminal.close_tab_key", &mut self.close_tab),
            ("ui.overlay_key", &mut self.overlay),
            ("terminal.zoom_in_key", &mut self.zoom_in),
            ("terminal.zoom_out_key", &mut self.zoom_out),
            ("terminal.zoom_reset_key", &mut self.zoom_reset),
            ("ui.search_key", &mut self.find),
            ("ui.help_key", &mut self.help),
            ("terminal.split_vertical_key", &mut self.split_vertical),
            ("terminal.split_horizontal_key", &mut self.split_horizontal),
            ("terminal.broadcast_key", &mut self.broadcast),
            ("ui.sidebar_toggle_key", &mut self.sidebar_toggle),
            ("terminal.new_tab_key", &mut self.new_tab),
            ("terminal.new_window_key", &mut self.new_window),
            ("terminal.next_tab_key", &mut self.next_tab),
            ("terminal.prev_tab_key", &mut self.prev_tab),
            ("terminal.next_pane_key", &mut self.next_pane),
            ("terminal.prev_pane_key", &mut self.prev_pane),
            ("terminal.swap_pane_next_key", &mut self.swap_pane_next),
            ("terminal.swap_pane_prev_key", &mut self.swap_pane_prev),
            ("terminal.detach_pane_key", &mut self.detach_pane),
            ("terminal.paste_key", &mut self.paste),
            ("terminal.copy_key", &mut self.copy),
            ("terminal.copy_mode_key", &mut self.copy_mode),
            ("terminal.select_all_key", &mut self.select_all),
            (
                "terminal.select_to_line_start_key",
                &mut self.select_to_line_start,
            ),
            (
                "terminal.select_to_line_end_key",
                &mut self.select_to_line_end,
            ),
            ("ui.parallel_key", &mut self.parallel),
            ("ui.tunnels_key", &mut self.tunnels),
            ("ui.command_palette_key", &mut self.command_palette),
            ("ui.reload_ssh_config_key", &mut self.reload_ssh_config),
            ("terminal.clear_scrollback_key", &mut self.clear_scrollback),
            ("terminal.prev_prompt_key", &mut self.prev_prompt),
            ("terminal.next_prompt_key", &mut self.next_prompt),
            ("terminal.rerun_key", &mut self.rerun),
            ("terminal.mark_prompt_key", &mut self.mark_prompt),
            ("ui.quick_connect_key", &mut self.quick_connect),
            ("ai.palette_key", &mut self.ai_palette),
            ("ui.menu_bar_key", &mut self.menu_bar),
            ("ui.focus_region_key", &mut self.focus_region),
            ("ui.focus_region_back_key", &mut self.focus_region_back),
        ]
    }

    /// Whether `key` is the first press of any chord.
    pub fn is_chord_prefix(&self, key: &Key) -> bool {
        self.clone()
            .named_mut()
            .iter()
            .any(|(_, b)| b.is_prefix(key))
    }

    /// What the second press `key` means after the pending prefix `first`: the action of the
    /// chord it completes, or [`Action::None`] when it completes nothing (the caller then
    /// handles `key` as itself).
    ///
    /// Every binding except the completed chord is made unmatchable, and the completed chord
    /// is made a one-press binding on `key` itself, so the same [`action_for`] order that
    /// ranks the one-press bindings ranks the chords too.
    pub fn resolve_chord(&self, first: &Key, key: &Key) -> Option<Action> {
        let mut probe = self.clone();
        let mut hit = false;
        for (_, b) in probe.named_mut() {
            if b.completes(first, key) {
                *b = b.second_step().unwrap_or_else(Binding::never);
                hit = true;
            } else {
                *b = Binding::never();
            }
        }
        hit.then(|| action_for(*key, &probe))
    }

    /// The settings keys of chords whose **prefix is also a whole binding** on its own.
    /// Such a chord is refused: the one-press binding would have to wait out the timeout
    /// before it could fire, which makes every other binding unpredictable.
    pub(super) fn conflicting_chords(&mut self) -> Vec<&'static str> {
        let singles: Vec<Binding> = self
            .clone()
            .named_mut()
            .into_iter()
            .map(|(_, b)| *b)
            .filter(|b| !b.is_chord() && !b.is_never())
            .collect();
        self.named_mut()
            .into_iter()
            .filter(|(_, b)| b.is_chord())
            .filter(|(_, b)| singles.iter().any(|s| *s == b.first_step()))
            .map(|(k, _)| k)
            .collect()
    }
}

/// A key sequence from the settings, such as `ctrl+q`.
///
/// This is a **parsed form**, not the string: comparing `String`s on every
/// keystroke would mean re-parsing a configuration value per key, and — worse —
/// it would make "does this binding match" a string comparison whose answer
/// depends on spelling. The modifiers are compared as flags and the key as an
/// enum.
///
/// A binding that matched nothing would make every key a quit, so
/// [`Binding::never`] exists as the explicit "no binding configured" value and
/// [`Binding::is_never`] makes that state testable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub(super) ctrl: bool,
    pub(super) shift: bool,
    pub(super) alt: bool,
    pub(super) code: KeyCode,
    /// Which of the **names** a key can be written as was used, because two of them are not
    /// the character they press.
    ///
    /// `Plus` is the one that changes matching: on a US layout the key labelled `+` **is**
    /// `=` held with `Shift`, so `ctrl+plus` answers `Ctrl+=` **and** `Ctrl+Shift+=`, and
    /// whether the toolkit folds the Shift into the character before winit sees it is not the
    /// window's business. `Minus` only decides how it is printed back out.
    pub(super) spelling: Spelling,
    /// `true` when this is the "never matches" value from [`Binding::never`].
    ///
    /// Modelled as a real key rather than an `Option` field so that `Option`
    /// cannot be half-initialised into a binding that matches something.
    pub(super) disabled: bool,
    /// The **second press** of a two-step chord (`ctrl+k t`), or `None` for a one-press
    /// binding. A chord's first press never fires anything by itself: the window keeps it
    /// pending ([`Bindings::is_chord_prefix`]) and [`Bindings::resolve_chord`] answers the
    /// second press.
    pub(super) second: Option<Second>,
}

/// The second press of a chord: the same fields as a one-press [`Binding`], kept apart so
/// that [`Binding`] stays `Copy` without containing itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Second {
    pub(super) ctrl: bool,
    pub(super) shift: bool,
    pub(super) alt: bool,
    pub(super) code: KeyCode,
    pub(super) spelling: Spelling,
}

/// How a sequence's key was **spelled**, which is not always the character it presses.
///
/// That matters twice — a message that printed `Ctrl+=` names a character nobody has on
/// their keyboard, and a toolkit that reports `Ctrl+Shift+=` as `+` must still be answered
/// by `Ctrl+plus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spelling {
    /// An ordinary character key: `q`, `1`, `0`. Compared as itself.
    Char,
    /// `plus`: `=` with or without `Shift`, in either spelling of the character.
    Plus,
    /// `minus`: `-`, spelled by name. Compared as itself, like every other character.
    Minus,
}
impl Binding {
    /// A binding that cannot match any key.
    ///
    /// Used when the configured value does not parse. Refusing to quit is the
    /// safe direction: a terminal that cannot be closed is worse than one whose
    /// quit shortcut needs fixing, and the bad value is reported by the parser
    /// rather than being papered over here.
    pub fn never() -> Self {
        Self {
            ctrl: false,
            shift: false,
            alt: false,
            code: KeyCode::F(0),
            spelling: Spelling::Char,
            disabled: true,
            second: None,
        }
    }

    /// Whether this is a two-press chord.
    pub fn is_chord(&self) -> bool {
        self.second.is_some()
    }

    /// The first press of this binding as a one-press binding (itself, for a one-press one).
    pub fn first_step(&self) -> Binding {
        Binding {
            second: None,
            ..*self
        }
    }

    /// The second press of a chord as a one-press binding, or `None`.
    pub(super) fn second_step(&self) -> Option<Binding> {
        self.second.map(|s| Binding {
            ctrl: s.ctrl,
            shift: s.shift,
            alt: s.alt,
            code: s.code,
            spelling: s.spelling,
            disabled: false,
            second: None,
        })
    }

    /// Whether `key` is this chord's **first** press (and the binding is a chord).
    pub fn is_prefix(&self, key: &Key) -> bool {
        self.second.is_some() && self.first_step().matches_step(key)
    }

    /// Whether `key` completes this chord, given that its first press was `first`.
    pub fn completes(&self, first: &Key, key: &Key) -> bool {
        match self.second_step() {
            Some(second) => self.first_step().matches_step(first) && second.matches_step(key),
            None => false,
        }
    }

    /// Whether this is the [`Binding::never`] value.
    pub fn is_never(&self) -> bool {
        self.disabled
    }

    /// The key this binding names, as the window's own [`Key`].
    ///
    /// ## Why a parsed binding can be pressed
    ///
    /// [`Self::matches`] takes a [`Key`] and [`parse_binding`] produces a `Binding`, so
    /// everything that *asks* whether a sequence is bound — the window, and
    /// [`menu_chord_conflicts`] over the chords the context menu prints — needs a way to turn
    /// a sequence back into the key a person would press. Without it the two halves of this
    /// type could only be compared through a string, and the string is the thing that drifts.
    ///
    /// `Spelling::Plus` becomes `=`, which is what [`parse_binding`] stored: on a US layout
    /// the key labelled `+` **is** `=` held with `Shift`, and [`Self::matches`] already
    /// answers both presses for a `plus` binding.
    pub fn as_key(&self) -> Key {
        Key {
            code: self.code,
            ctrl: self.ctrl,
            shift: self.shift,
            alt: self.alt,
        }
    }

    /// Whether this binding requires ctrl.
    ///
    /// Accessors rather than public fields on purpose: a `Binding` is a parsed
    /// configuration value, and letting a caller assemble one field at a time
    /// would allow a half-built sequence to exist at all. There is exactly one
    /// way to make one that is not [`Binding::never`]: [`parse_binding`].
    pub fn ctrl(&self) -> bool {
        self.ctrl
    }

    /// Whether this binding requires shift.
    pub fn shift(&self) -> bool {
        self.shift
    }

    /// Whether this binding requires alt (the meta key).
    pub fn alt(&self) -> bool {
        self.alt
    }

    /// The key this binding names.
    pub fn code(&self) -> KeyCode {
        self.code
    }

    /// Whether this sequence answers to the key **with or without** `Shift`.
    ///
    /// Only `ctrl+plus`, and only because on a US layout the key labelled `+` is the one
    /// labelled `=` held down with `Shift`.
    pub fn shift_is_either(&self) -> bool {
        self.spelling == Spelling::Plus
    }

    /// This sequence written the way `settings.toml` writes it — `ctrl+plus`, `f12`.
    ///
    /// ## Why a `Binding` can be printed again
    ///
    /// Because the status strip has to **name the key that undoes what just happened**:
    /// "14.3 pt (Ctrl+0 resets)" is only useful if the `Ctrl+0` in it is the one this person
    /// configured. A literal would be a second place the answer lives, and it would be wrong
    /// for everybody who moved the binding.
    pub fn spec(&self) -> String {
        if self.disabled {
            return "none".to_string();
        }
        let mut out = String::new();
        if self.ctrl {
            out.push_str("ctrl+");
        }
        if self.shift {
            out.push_str("shift+");
        }
        if self.alt {
            out.push_str("alt+");
        }
        // `Ctrl+=` printed as `Ctrl+=` is a message about a key **labelled** with a
        // character nobody has on their keyboard, and the reverse — `Ctrl+plus` printed as
        // `Ctrl++` — is a sequence `parse_binding` cannot read back.
        out.push_str(&match self.spelling {
            Spelling::Char => key_spec(self.code),
            Spelling::Plus => "plus".to_string(),
            Spelling::Minus => "minus".to_string(),
        });
        if let Some(second) = self.second_step() {
            out.push(' ');
            out.push_str(&second.spec());
        }
        out
    }

    /// This sequence as a person **reads it**: `Ctrl+Shift+F`, `F12`, `Ctrl+plus`.
    ///
    /// [`Self::spec`] is the `settings.toml` spelling and has to stay that one — it is
    /// the string `parse_binding` reads back, and the status strip names keys with it.
    pub fn display(&self) -> String {
        self.spec()
            .split(' ')
            .map(crate::help::display_sequence)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Whether `key` is exactly this sequence.
    ///
    /// "Exactly" includes the modifiers: `ctrl+q` and `ctrl+shift+q` are two
    /// sequences, and a terminal that quits on both is one keystroke away from
    /// losing a session.
    ///
    /// The one exception is [`Binding::shift_is_either`], which is the rule that
    /// `Ctrl+plus` answers both presses — see the field's own comment.
    ///
    /// The letter itself is compared case-insensitively. That is not laxity, it
    /// is the only reading that works: the plan writes its bindings in capitals
    /// (`Ctrl+Shift+T`), and a press of Ctrl+Q arrives as the character `q`, so a
    /// binding written `Ctrl+Q` would otherwise parse, compare unequal to
    /// everything, and silently do nothing.
    pub fn matches(&self, key: &Key) -> bool {
        // A chord's first press is **not** the chord: it waits for the second.
        if self.second.is_some() {
            return false;
        }
        self.matches_step(key)
    }

    /// Whether `key` is this binding's (first) press, whether or not a second follows.
    pub(super) fn matches_step(&self, key: &Key) -> bool {
        if self.disabled {
            return false;
        }
        if self.ctrl != key.ctrl || self.alt != key.alt {
            return false;
        }
        if self.spelling != Spelling::Plus && self.shift != key.shift {
            return false;
        }
        // **`Shift+Tab` arrives as `BackTab`.** The window's own key translation
        // (`key_from`) turns the named key into the code the *terminal* writes for
        // it — `CSI Z` — and a binding that means *shift+tab* must still answer it.
        // Without this a `ctrl+shift+tab` binding could never fire, and the chord
        // would reach the shell as `CSI Z` instead.
        //
        // The fold is **only** for a binding that means shift+tab: `self.shift` is
        // true for exactly those, and the shift comparison above has already
        // established that the press carried it too.
        let got = if self.shift && key.code == KeyCode::BackTab {
            KeyCode::Tab
        } else {
            key.code
        };
        match (self.code, got) {
            (KeyCode::Char(want), KeyCode::Char(got)) => {
                if want.eq_ignore_ascii_case(&got) {
                    return true;
                }
                // The other spelling of a `plus`: some toolkits resolve `Shift`+`=` to the
                // character `+` before the window ever sees it, and the binding has to
                // answer that press as well as the `=` one.
                self.spelling == Spelling::Plus && plus_is(want) && plus_is(got)
            }
            (want, got) => want == got,
        }
    }
}

/// A pressed key as a person reads it (`Ctrl+K`), for the status strip's pending chord.
pub(super) fn key_label(key: &Key) -> String {
    let mut spec = String::new();
    if key.ctrl {
        spec.push_str("ctrl+");
    }
    if key.shift {
        spec.push_str("shift+");
    }
    if key.alt {
        spec.push_str("alt+");
    }
    spec.push_str(&key_spec(key.code));
    crate::help::display_sequence(&spec)
}

/// Whether `c` is one of the two characters a `plus` binding is pressed as.
pub(super) fn plus_is(c: char) -> bool {
    c == '=' || c == '+'
}

/// The inverse of [`key_name`]: a key as `settings.toml` spells it.
///
/// Every name [`parse_binding`] accepts has a spelling here, because the two are **one**
/// table read in two directions: a binding that could be parsed but not printed could not be
/// named on the status strip, and the status strip is where a person reads which key does
/// what.
///
/// **`pub(crate)`** because the **Keybindings panel** writes a press as a step, and the step is
/// this table's spelling of the key — a second spelling would be a second answer to "what is
/// this key called".
///
/// **Exhaustive on purpose.** `KeyCode::F(0)` is the "no key" sentinel `key_from` produces, and
/// `key_spec` prints it as `f0` — a sequence nothing can be pressed as. It is unreachable from
/// a parsed binding, and a wildcard arm here would have printed *whatever a future `KeyCode`
/// variant is* on the status strip instead of making the compiler ask what its name is.
pub(crate) fn key_spec(code: KeyCode) -> String {
    match code {
        // The **space** is a key with a name, not a character: `ctrl+ ` is not a
        // sequence anybody can read back, and the grammar's name for it is
        // `space`.
        KeyCode::Char(' ') => "space".to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Enter => "enter".to_string(),
        KeyCode::Tab => "tab".to_string(),
        KeyCode::BackTab => "backtab".to_string(),
        KeyCode::Backspace => "backspace".to_string(),
        KeyCode::Escape => "escape".to_string(),
        KeyCode::Up => "up".to_string(),
        KeyCode::Down => "down".to_string(),
        KeyCode::Left => "left".to_string(),
        KeyCode::Right => "right".to_string(),
        KeyCode::Home => "home".to_string(),
        KeyCode::End => "end".to_string(),
        KeyCode::PageUp => "pageup".to_string(),
        KeyCode::PageDown => "pagedown".to_string(),
        KeyCode::Insert => "insert".to_string(),
        KeyCode::Delete => "delete".to_string(),
        // The **Menu** key: a key with a name, and no sequence — the window
        // gives it its meaning and the program never sees it.
        KeyCode::Menu => "menu".to_string(),
        KeyCode::F(n) => format!("f{n}"),
    }
}

/// Parse one binding string: a **sequence** of one or two steps.
///
/// ## Why this **delegates** and does not parse
///
/// The schema validates a binding's value with `keybinds::is_sequence`, and the
/// CLI asks the same function. A second parser here would be a second answer to
/// "is this a sequence?" — and the answer that matters is the schema's: a value
/// the schema accepts and the window cannot read is a setting that validates
/// and does nothing.
///
/// The grammar's own rule: **one or two steps**, a step is `ctrl`, `shift` and
/// and/or `alt` and exactly one key, and the sequence must hold a modifier or a
/// named key. A **bare letter** is not a sequence — it would eat a character of
/// the line a person is typing.
pub fn parse_binding(spec: &str) -> Option<Binding> {
    let sequence = emuterra_session::keybinds::parse_sequence(spec)?;
    let step_binding = |step: &emuterra_session::keybinds::Step| -> Option<Binding> {
        let (code, spelling) = key_of(step.key)?;
        Some(Binding {
            ctrl: step.ctrl,
            // `ctrl+shift+plus` means the same gesture as `ctrl+plus`: a person who
            // pressed `+` **has** held Shift, so demanding the sequence also carry it
            // would refuse the only way to press the key it names.
            shift: step.shift && spelling != Spelling::Plus,
            alt: step.alt,
            code,
            spelling,
            disabled: false,
            second: None,
        })
    };
    let mut steps = sequence.steps.iter();
    let mut first = step_binding(steps.next()?)?;
    if let Some(next) = steps.next() {
        let second = step_binding(next)?;
        first.second = Some(Second {
            ctrl: second.ctrl,
            shift: second.shift,
            alt: second.alt,
            code: second.code,
            spelling: second.spelling,
        });
    }
    Some(first)
}

/// The window's own key for the grammar's key.
///
/// ## Why this is a table and not the grammar's enum
///
/// The grammar **names** keys and the window **presses** them, and the window's
/// own [`key_name`] knows every name the grammar has. The two lists are the same
/// list, and the one name they did not share — `space` — is now in [`key_name`]
/// too: the space bar is a key like any other, and a binding that names it has
/// to be printable back — `key_spec` prints `space`.
pub(super) fn key_of(key: emuterra_session::keybinds::Key) -> Option<(KeyCode, Spelling)> {
    use emuterra_session::keybinds::Key as GrammarKey;
    match key {
        GrammarKey::Char(c) => Some((KeyCode::Char(c), Spelling::Char)),
        GrammarKey::Named(named) => {
            let name = named.name();
            // The two names that are **not** the characters they press: `plus` is
            // `=` held with `Shift`, and on a US layout that arrives as either `=`
            // with Shift or `+` with Shift depending on the toolkit — so it is
            // stored as `=` and marked [`Spelling::Plus`]. `minus` is `-`, and only
            // needs its name back.
            if name == "plus" {
                return Some((KeyCode::Char('='), Spelling::Plus));
            }
            if name == "minus" {
                return Some((KeyCode::Char('-'), Spelling::Minus));
            }
            Some((key_name(name)?, Spelling::Char))
        }
    }
}

/// The window's **one** press → grammar conversion: the tracked modifiers and
/// the key's own name, handed to the grammar's `step_for`. Both the Keybindings
/// panel's *Record* and the Settings page's armed shortcut field read a press
/// through this one function, so the two doors cannot disagree about what a
/// press means.
///
/// ## Why the `+` arm is here
///
/// `key_spec` prints the character `+` as `+`, and `+` is **not** a name the
/// grammar reads back inside a step — `ctrl++` is refused, and the key is
/// written `plus`. The `=` of a US-layout `Shift+=` arrives as the character
/// `=` and is named as itself, exactly as the press reports it — the window's
/// `Binding::matches_step` already answers both spellings of `plus`.
///
/// `None` is "no step": the `F(0)` sentinel of a key the window cannot name — a
/// **pure modifier's** press, `menu`, and `F13` and above, which the encoder
/// does not know.
pub(crate) fn capture_step(
    key: &emuterra_termcore::Key,
) -> Option<emuterra_session::keybinds::Step> {
    use emuterra_termcore::KeyCode;
    let name = match key.code {
        KeyCode::Char('+') => "plus".to_string(),
        other => key_spec(other),
    };
    emuterra_session::keybinds::step_for(key.ctrl, key.shift, key.alt, &name)
}

/// The key a name spells, or `None` if this file does not define it.
pub(super) fn key_name(name: &str) -> Option<KeyCode> {
    // A single character is the common case, and going through `encode` for the
    // whole match would mean every key press parses a string.
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        // Folded to lower case, and it does **not** imply shift. The plan writes
        // its bindings in capitals (`Ctrl+Shift+T`), and a real Ctrl+Q arrives as
        // the character `q`; a binding whose letter kept its capital would
        // compare unequal to every press and quit on nothing.
        return Some(KeyCode::Char(c.to_ascii_lowercase()));
    }
    let lower = name.to_ascii_lowercase();
    Some(match lower.as_str() {
        // So it is stored as `=` and marked [`Spelling::Plus`]. `ctrl+=` is the same
        // sequence spelled by what it types, and goes through the single-character branch
        // above.
        "plus" => KeyCode::Char('='),
        "minus" => KeyCode::Char('-'),
        // The **space** is a key with a name, not a character: `ctrl+ ` is not
        // a sequence anybody can read back, and the grammar's name for it is
        // `space`.
        //
        // It is here and not in `key_of` because the window's own name table
        // is **the** table: the grammar's names and the window's names are one
        // list, and a name that only one of the two knows is a name that has
        // to be discovered twice.
        "space" => KeyCode::Char(' '),
        "enter" | "return" => KeyCode::Enter,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "backspace" => KeyCode::Backspace,
        "escape" | "esc" => KeyCode::Escape,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" | "page_up" => KeyCode::PageUp,
        "pagedown" | "page_down" => KeyCode::PageDown,
        "insert" => KeyCode::Insert,
        "delete" | "del" => KeyCode::Delete,
        _ => {
            let rest = lower.strip_prefix('f')?;
            let n: u8 = rest.parse().ok()?;
            if !(1..=12).contains(&n) {
                return None;
            }
            KeyCode::F(n)
        }
    })
}

/// The **refusal** of a settings write, in the **parts**.
///
/// The parts and not the sentence, because a caller that has to **add** to the
/// refusal (the file it tried) must not read the refusal back out of a
/// translated sentence — that is how a window ends up testing an English word
/// of a Serbian note and taking the wrong branch.
pub(super) enum SettingsRefusal {
    /// The window was not told where the settings file is.
    NoFile,
    /// The write was refused, and the key and the reason are named.
    Refused { key: String, reason: String },
}
impl SettingsRefusal {
    /// The note the refusal is said in.
    ///
    /// The **sentence** and not the parts, because the strip shows one string
    /// and the parts are what the refusal is made of.
    pub(super) fn note(&self) -> String {
        match self {
            SettingsRefusal::NoFile => tr!("status.settings-not-saved"),
            SettingsRefusal::Refused { key, reason } => {
                tr!("status.settings-not-saved-key", "key" => key, "e" => reason)
            }
        }
    }
}

/// The **fault** the settings file caused: a binding the schema refused.
///
/// ## Why the window says it and not the settings
///
/// A refused value leaves **no trace in the values** — the settings hold the
/// schema's default for a refused key exactly as they hold it for a key the file
/// never mentioned. So a person whose `Ctrl+Shift+V` was ignored would have no
/// way to tell which of their settings was dropped, and the status strip is the
/// one place in the window that says what happened.
///
/// ## Why it names **every** refused key
///
/// Because there is no reason for there to be only one: a file written by hand
/// can name two values the schema does not accept, and a fault that names the
/// first and hides the second is half a fault.
pub fn refused_binding_fault(bindings: &Bindings) -> Option<String> {
    match bindings.refused.as_slice() {
        [] => None,
        [one] => Some(tr!("status.binding-refused-one", "one" => one)),
        many => Some(tr!(
            "status.binding-refused-many",
            "keys" => &many
                .iter()
                .map(|k| format!("`{k}`"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// What `key` means to the application.
///
/// The order is the whole design: **the application's own bindings first**, then
/// the shell.
pub fn action_for(key: Key, bindings: &Bindings) -> Action {
    if bindings.quit.matches(&key) {
        return Action::Quit;
    }
    // **After** the quit test, and the order is load-bearing: if both specs were ever
    // given the same sequence, `ctrl+q` would close a tab instead of the window, and
    // a person would have no way out of a window with several tabs open. Quitting is
    // the stronger promise, so it is checked first.
    if bindings.close_tab.matches(&key) {
        return Action::CloseTab;
    }
    // **After** the quit and close-tab tests, and for the same reason: the overlay is the
    // weakest promise of the three — a person who cannot quit can still close a tab.
    if bindings.overlay.matches(&key) {
        return Action::ToggleOverlay;
    }
    // After the three above, for the same reason: they are the three a person
    // reaches for when the window is in a state they did not expect.
    if bindings.filter.matches(&key) {
        return Action::ToggleFilter;
    }
    // Before the zoom chords, because a search has to be reachable and a zoom is a
    // convenience — and `ctrl+shift+f` cannot collide with `ctrl+plus`/`minus`/`0` anyway.
    if bindings.find.matches(&key) {
        return Action::FindInScrollback;
    }
    // It cannot collide with the zoom chords either — `f1` is a function key and
    // `ctrl+plus` is not.
    if bindings.help.matches(&key) {
        return Action::ShowHelp;
    }
    // The three navigation keys. They are checked **with** the strongest promises
    // above, because they are the way to the chrome that has no other key path — a
    // person whose pointer is on the blink has only these. Their defaults
    // (`ctrl+f10`, `ctrl+f6`, `ctrl+shift+f6`) are in no other row of the table,
    // and none of `mc`, `htop`, `vim`, `tmux` or `less` binds a Ctrl-modified `F6`
    // or `F10`.
    if bindings.menu_bar.matches(&key) {
        return Action::OpenMenuBar;
    }
    if bindings.focus_region.matches(&key) {
        return Action::FocusRegion(1);
    }
    if bindings.focus_region_back.matches(&key) {
        return Action::FocusRegion(-1);
    }
    // The **AI palette**, and **after** the five above for the same reason they
    // are — they are the five a person reaches for when the window is in a
    // state they did not expect, and a palette is not one of them.
    //
    // It cannot collide with any of them: the chord is `ctrl+shift+i`, and the
    // schema's rule for the `files` keys refuses it there (`global` overlaps
    // `files`, so a chord two features may both be given is a chord nobody can
    // rebind).
    if bindings.ai_palette.matches(&key) {
        return Action::AiPalette;
    }
    // The sidebar's toggle, and **after** the five above for the same reason they are
    // — they are the five a person reaches for when the window is in a state they did
    // not expect. It cannot collide with any of them: `ctrl+shift+j` is in no other
    // table of the plan and in no other key's default.
    if bindings.sidebar_toggle.matches(&key) {
        return Action::ToggleSidebar;
    }
    // It is checked **after** the sidebar's toggle and before the tab's own
    // chords, for the same reason they are: the ones above are the ones a
    // person reaches for when the window is in a state they did not expect,
    // and a dialog is not one of those. It cannot collide with any of them:
    // `ctrl+shift+x` is in no other table of the plan and in no other key's
    // default.
    if bindings.parallel.matches(&key) {
        return Action::OpenParallel;
    }
    // It is checked **after** the parallel dialog's and before the tab's own
    // chords, for the same reason they are: the ones above are the ones a
    // person reaches for when the window is in a state they did not expect.
    // It cannot collide with any of them: `ctrl+shift+u` is in no other
    // table of the plan and in no other key's default.
    if bindings.tunnels.matches(&key) {
        return Action::OpenTunnels;
    }
    // The **command palette** — `Ctrl+Shift+Y` (free in every table).
    if bindings.command_palette.matches(&key) {
        return Action::CommandPalette;
    }
    if bindings.reload_ssh_config.matches(&key) {
        return Action::ReloadSshConfig;
    }
    // The four **window** actions the new chords carry — the new tab, the two
    // halves of the tab cycle, and quick connect.
    //
    // **After** the six above for the same reason they are: they are the six a
    // person reaches for when the window is in a state they did not expect, and
    // a tab cycle is not one of them.
    //
    // None of the four can collide with the six above: their defaults are
    // `ctrl+shift+t`, `ctrl+tab`, `ctrl+shift+tab` and `ctrl+shift+p`, and the
    // schema's allowed lists keep them apart — one chord, one feature.
    if bindings.new_tab.matches(&key) {
        return Action::NewTab;
    }
    if bindings.new_window.matches(&key) {
        return Action::NewWindow;
    }
    if bindings.next_tab.matches(&key) {
        return Action::NextTab;
    }
    if bindings.prev_tab.matches(&key) {
        return Action::PrevTab;
    }
    if bindings.quick_connect.matches(&key) {
        return Action::FocusQuickConnect;
    }
    // The **panes'** focus cycle and the panes' swap, and **after** the tab's
    // own chords above for the same reason they are: the chords above are the
    // ones a person reaches for when the window is in a state they did not
    // expect, and a pane cycle is not one of them.
    //
    // None of the four can collide with anything above: their defaults are
    // `ctrl+alt+right`, `ctrl+alt+left`, `ctrl+shift+right` and
    // `ctrl+shift+left`, and no other row of the table holds any of them.
    if bindings.next_pane.matches(&key) {
        return Action::NextPane;
    }
    if bindings.prev_pane.matches(&key) {
        return Action::PrevPane;
    }
    if bindings.swap_pane_next.matches(&key) {
        return Action::SwapPane(true);
    }
    if bindings.swap_pane_prev.matches(&key) {
        return Action::SwapPane(false);
    }
    // The **detach** chord — and **after** the four pane chords above, for
    // the same reason they are: the panes' own chords are the ones a person
    // reaches for when the window is in a state they did not expect, and
    // moving a pane out of the window is not one of them.
    //
    // Its default (`ctrl+shift+d`) is in no other row of the table.
    if bindings.detach_pane.matches(&key) {
        return Action::Detach;
    }
    // The two split chords, and **after** everything above for the same reason they
    // are: a split is a thing a person reaches for once they know the window has it,
    // not a thing they press when the window is in a state they did not expect.
    // Checked as a pair so the two axes read as one rule.
    for (binding, axis) in [
        (bindings.split_vertical, crate::split::SplitAxis::Vertical),
        (
            bindings.split_horizontal,
            crate::split::SplitAxis::Horizontal,
        ),
    ] {
        if binding.matches(&key) {
            return Action::SplitPane(axis);
        }
    }
    // The paste chord, and **after** the window's own bindings above for the same
    // reason they are: they are what a person reaches for when the window is in a
    // state they did not expect, and a paste is not one of them.
    //
    // It is the **same chord the context menu prints beside its own *Paste* row**,
    // so the row and the key are one feature — which is what
    // [`menu_chord_conflicts`] checks.
    if bindings.paste.matches(&key) {
        return Action::Paste;
    }
    // Shift+Insert is the terminal's second conventional paste gesture.
    // Keep it on the same clipboard path as the configured paste chord so
    // MultiExec can broadcast the paste once and apply each pane's mode.
    if key.code == emuterra_termcore::KeyCode::Insert && key.shift && !key.ctrl && !key.alt {
        return Action::Paste;
    }
    // The copy chord, and **after** the paste chord for the same reason it is
    // after the window's own bindings: it is the chord the context menu
    // prints beside its own *Copy* row, so the row and the key are one
    // feature — which is what [`menu_chord_conflicts`] checks.
    //
    // It must **not** reach the shell as `^C`: a copy that interrupted the
    // program it was copying from would be worse than no copy at all.
    if bindings.copy.matches(&key) {
        return Action::Copy;
    }
    // **After** the copy chord for the same reason it is after the window's own
    // bindings: they are what a person reaches for when the window is in a
    // state they did not expect, and a selection is not one of them.
    //
    // Each of them is checked **in the menu's order**, so the reading of the
    // table and the reading of the keys are one order — and the four defaults
    // are four different chords, so none of them can shadow another.
    if bindings.select_all.matches(&key) {
        return Action::SelectAll;
    }
    if bindings.select_to_line_start.matches(&key) {
        return Action::SelectToLineStart;
    }
    if bindings.select_to_line_end.matches(&key) {
        return Action::SelectToLineEnd;
    }
    if bindings.clear_scrollback.matches(&key) {
        return Action::ClearScrollback;
    }
    // The zoom chords, and **after** all four above: a zoom that shadowed `Ctrl+Q` would
    // make the window impossible to close, and one that shadowed the shell's own `Ctrl+=`
    // would take `echo a=b` apart. They are read here rather than from the string, so a
    // binding a person moved is the binding that fires.
    for (binding, zoom) in [
        (bindings.zoom_in, crate::mouse::Zoom::In),
        (bindings.zoom_out, crate::mouse::Zoom::Out),
        (bindings.zoom_reset, crate::mouse::Zoom::Reset),
    ] {
        if binding.matches(&key) {
            return Action::Zoom(zoom);
        }
    }
    // broadcast, **last of all** and for the same reason the rest of the application's
    // own bindings are checked before `encode`: a chord that fell through to the shell
    // would arrive as `^B` and move the cursor rather than switch the mode.
    //
    // It is after the zoom chords because it is the **weakest** promise of the set — a
    // mode a person turns on deliberately and then turns off — and a mode that shadowed
    // `Ctrl+Q`, a close tab or `Ctrl+Shift+F` would be one nobody could get out of.
    if bindings.broadcast.matches(&key) {
        return Action::ToggleBroadcast;
    }
    match encode(key) {
        Some(bytes) => Action::Write(bytes),
        // `encode` returning `None` means "this table does not define it". The
        // key is dropped rather than guessed: inventing a byte sequence for a
        // key the plan has not specified is how a terminal sends garbage to a
        // remote shell.
        None => Action::None,
    }
}

/// The window action a context-menu item **is**, when the item is one of the window's
/// own features.
///
/// ## Why this is three rows and not a string comparison
///
/// "The chord printed beside this row does the same thing as this row" has to be answered by
/// *something*, and there are two wrong answers: comparing the row's label with the action's
/// name (`"Find"` against `FindInScrollback` — a coincidence, not a relation), or an
/// exemption list, which is where the next collision hides.
///
/// So the relation is written out, once, as the three items that are reached through a
/// binding. Everything else is `None` **because the window has no binding for it**: the menu
/// items the window answers on its own path — copy, paste, a selection — are reached by
/// `ContextAction` and never by a chord, so a chord printed beside them is either free
/// (fine) or bound to something else (reported).
pub fn menu_item_action(action: crate::context_menu::ContextAction) -> Option<Action> {
    use crate::context_menu::ContextAction as A;
    match action {
        A::Find => Some(Action::FindInScrollback),
        A::SplitVertical => Some(Action::SplitPane(crate::split::SplitAxis::Vertical)),
        A::SplitHorizontal => Some(Action::SplitPane(crate::split::SplitAxis::Horizontal)),
        A::Paste => Some(Action::Paste),
        A::Copy => Some(Action::Copy),
        // *Select All*, *Select to Line Start*, *Select to Line End* and
        // *Clear Scrollback and Screen*.
        A::SelectAll => Some(Action::SelectAll),
        A::SelectToLineStart => Some(Action::SelectToLineStart),
        A::SelectToLineEnd => Some(Action::SelectToLineEnd),
        A::ClearScrollback => Some(Action::ClearScrollback),
        // The menu's *Ask AI…* row prints `Ctrl+Shift+I`, and the window now
        // **binds** that chord — to the AI palette, which is what the row is.
        // So the row and the key are one feature and the row owns the chord.
        A::AskAi => Some(Action::AiPalette),
        // The two rows of the prompts print the chords the window now
        // **binds** — `Ctrl+Shift+M` and `F3` — so the rows own them, exactly
        // as the rows above own theirs.
        A::MarkPrompt => Some(Action::MarkPrompt),
        A::ReRunLast => Some(Action::Rerun),
        _ => None,
    }
}

/// A chord the context menu **prints** beside a row, and what the window would answer with
/// instead of that row's own feature.
///
/// Both halves are in the value so the finding names the defect rather than a count: this
/// is what the `Ctrl+Shift+B` collision printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuChordConflict {
    /// The menu row's own label, in the window's language.
    pub label: String,
    /// The chord the row prints, as `settings.toml` spells it.
    pub chord: &'static str,
    /// What the chord does with the menu **closed**.
    pub reaches: Action,
}

/// Every chord [`crate::context_menu::ITEMS`] prints that the window's own bindings would
/// answer with a **different** feature. The list has to be empty.
///
/// ## Why this walks the table rather than checking two rows
///
/// The collision was never in one row.
///
/// The decision is [`action_for`]'s and not the window's: with a menu open no key reaches `press`
/// at all (see [`TerminalApp::menu_key`]), so the question is what the chord does once the menu is
/// gone. A chord that reaches the shell (`Action::Write`) or nothing at all is not a conflict.
pub fn menu_chord_conflicts(bindings: &Bindings) -> Vec<MenuChordConflict> {
    let mut out = Vec::new();
    for item in crate::context_menu::ITEMS {
        let Some(chord) = item.key else {
            continue;
        };
        // A row that prints a **gesture** carries no chord at all (the words
        // are the catalogue's), and a chord `parse_binding` cannot read is
        // not a conflict either.
        let Some(binding) = parse_binding(chord) else {
            continue;
        };
        match action_for(binding.as_key(), bindings) {
            Action::None | Action::Write(_) => {}
            reaches => {
                if menu_item_action(item.action) == Some(reaches.clone()) {
                    continue;
                }
                out.push(MenuChordConflict {
                    label: emuterra_session::i18n::split_marker(&emuterra_session::tr!(
                        item.label_key
                    ))
                    .text,
                    chord,
                    reaches,
                });
            }
        }
    }
    out
}

/// Whether this key, sent to the shell, should bring the view home.
///
/// ## Why only `Action::Write` and not "anything that is not a scroll key"
///
/// Because `Action` is what a key press is *decided* to be, and the decision that matters is
/// "does this byte go to the shell". A key that is only a **scroll** never becomes a `Write`
/// at all — the wheel and `Shift`+wheel go through [`TerminalApp::on_wheel`], which is a
/// different door — so the two cannot disagree. A **modifier-only** press produces
/// [`Action::None`], which is the other half of the same fact: holding `Shift` down is not
/// typing.
///
/// The second argument is `terminal.scroll_on_keystroke`, so this is the whole of F5 in one
/// function: a keystroke brings the view home, and a person who set the key to `false` gets a
/// window that stays exactly where they left it.
pub fn key_returns_home(action: &Action, scroll_on_keystroke: bool) -> bool {
    scroll_on_keystroke && matches!(action, Action::Write(_))
}

/// `Shift+End`.
///
/// ## Why a predicate and not a binding
///
/// It is checked in [`TerminalApp::press`] **before** `action_for`, and that order is the
/// whole point: `End` is a shell key and `Shift+End` reaches a shell as `CSI 1;2F`, so a
/// check placed after would either be unreachable or would steal the byte. Stealing it is
/// the point — the person asked to go home, not to move their cursor within the line —
/// and it is why this is a `Key` predicate and not a byte sequence.
pub fn jump_to_bottom_key(k: &Key) -> bool {
    // `!ctrl && !alt` because those are **different** gestures: `Ctrl+End` is end-of-line
    // in some emacs bindings and `Alt+End` is "word forward" in more of them. Neither is
    // "take me to the bottom of the output".
    matches!(k.code, KeyCode::End) && k.shift && !k.ctrl && !k.alt
}

/// `Shift+PageUp` (`-1`), `Shift+PageDown` (`1`) and `Shift+Home` (`0`): the
/// history scroll keys, taken before the shell sees them.
pub fn scroll_history_key(k: &Key) -> Option<i8> {
    if !k.shift || k.ctrl || k.alt {
        return None;
    }
    match k.code {
        KeyCode::PageUp => Some(-1),
        KeyCode::PageDown => Some(1),
        KeyCode::Home => Some(0),
        _ => None,
    }
}
impl TerminalApp {
    /// The *Browse…* answer: a chosen path fills the *Key* row, a cancel
    /// leaves it as it was, a refusal is said in the form's own status row.
    pub(super) fn key_file_answered(
        &mut self,
        answer: Result<crate::file_dialog::Pick, crate::file_dialog::PickerError>,
    ) {
        use crate::modal::Tone;
        match answer {
            Ok(crate::file_dialog::Pick::Cancelled) => {
                self.note = tr!("sftp-picker.cancelled").to_string();
            }
            Ok(crate::file_dialog::Pick::Chosen(paths)) => {
                let Some(chosen) = paths.into_iter().next() else {
                    self.note = tr!("status.nothing-chosen");
                    return;
                };
                match crate::rotate_dialog::key_from_pick(&chosen) {
                    Ok(picked) => {
                        self.set_key_field(&picked.path.display().to_string());
                        match picked.note {
                            Some(note) => self.set_key_status(note, Tone::Success),
                            None => self.set_key_status(String::new(), Tone::Plain),
                        }
                    }
                    Err(refusal) => self.set_key_status(refusal.to_string(), Tone::Error),
                }
            }
            Err(crate::file_dialog::PickerError::NoPicker) => {
                self.set_key_status(tr!("rotate-dialog.no-picker"), Tone::Error);
            }
            Err(other) => self.set_key_status(other.to_string(), Tone::Error),
        }
    }
}
impl TerminalApp {
    /// Whether the form before a run is open.
    pub fn key_setup_is_open(&self) -> bool {
        self.key_setup.is_some()
    }
}
impl TerminalApp {
    /// Whether the folder checklist is open.
    pub fn key_batch_is_open(&self) -> bool {
        self.key_batch.is_some()
    }

    /// The folder checklist, if it is open.
    pub fn key_batch(&self) -> Option<&crate::key_batch_dialog::KeyBatch> {
        self.key_batch.as_ref()
    }

    /// A button of the folder checklist: a row's *Run*, or *Close*.
    pub(super) fn key_batch_button(&mut self, button: &str, values: &[(String, String)]) {
        if button == crate::key_batch_dialog::CLOSE {
            self.close_modal();
            return;
        }
        if button != crate::key_batch_dialog::RUN {
            return;
        }
        let Some(row) = self
            .key_batch
            .as_ref()
            .and_then(|batch| batch.target_row(values))
        else {
            return;
        };
        let (Some(source), Some(bridge)) = (self.rotation_source.clone(), self.prompt_bridge())
        else {
            self.note = tr!("status.folder-checklist-cannot-run");
            return;
        };
        if let Some(batch) = self.key_batch.as_mut() {
            batch.run_with(row, |name, operation| {
                let bridge = bridge.for_panel(crate::prompt::PanelOrigin::Checklist);
                crate::rotate_dialog::start(name, operation, None, source, bridge)
            });
            let modal = batch.modal();
            self.replace_modal(modal);
        }
    }
}

#[cfg(test)]
mod schema_defaults_tests {
    use super::*;

    /// The fallback constructor never panics, and the schema's own chords all parse
    /// (a `never` here would mean the fallback silently lost a key).
    #[test]
    fn schema_defaults_do_not_panic_and_keep_the_core_keys() {
        let bindings = Bindings::schema_defaults();
        for (name, binding) in [
            ("quit", &bindings.quit),
            ("overlay", &bindings.overlay),
            ("zoom_in", &bindings.zoom_in),
            ("zoom_out", &bindings.zoom_out),
            ("zoom_reset", &bindings.zoom_reset),
            ("find", &bindings.find),
            ("help", &bindings.help),
            ("paste", &bindings.paste),
            ("copy", &bindings.copy),
            ("new_tab", &bindings.new_tab),
        ] {
            assert!(
                !binding.is_never(),
                "the schema default of {name} must parse"
            );
        }
    }
}
