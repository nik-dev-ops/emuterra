//! The owner window's half of the dialog link.
//!
//! The owner keeps the panel and every answer; it tells the router when a
//! dialog window must open, change or close ([`DialogRequest`]), and applies
//! what the dialog window sends back ([`DialogInput`]) through the **same**
//! functions the in-window sheet uses, so a key, a click or a close from the
//! dialog does exactly what it does in the sheet.

use super::*;
use crate::dialog_link::{DialogInput, DialogRequest, DialogView, PointerKind};
use crate::windows::RoutedOutcome;

impl TerminalApp {
    /// Turn dialog windows on or off for this window (the caller resolves the
    /// `ui.dialog_windows` setting against the backend and calls this).
    pub fn set_dialog_windows(&mut self, on: bool) {
        self.dialog_windows = on;
    }

    /// Resolve `ui.dialog_windows` against the display server this window is
    /// on and apply it. Called when the window is made and when the setting
    /// is written.
    pub fn resolve_dialog_windows(&mut self) {
        let wayland = self
            .window
            .as_ref()
            .and_then(|w| w.window_arc())
            .is_some_and(|w| on_wayland(&w));
        let setting = self
            .settings
            .str_or_default("ui.dialog_windows")
            .to_string();
        self.set_dialog_windows(dialog_windows_active(&setting, wayland));
    }

    /// The dialog window's client band, while one shows the panel and has said
    /// how big it is.
    pub(crate) fn dialog_client_band(&self) -> Option<chrome::Band> {
        self.dialog_geom
            .as_ref()
            .filter(|_| self.dialog_open)
            .map(|(band, _)| *band)
    }

    /// The configuration the open panel is laid out with: the dialog window's
    /// own (its scale) while one shows it, the window's otherwise.
    pub(crate) fn modal_cfg(&self) -> std::borrow::Cow<'_, ChromeConfig> {
        match self.dialog_geom.as_ref().filter(|_| self.dialog_open) {
            Some((_, cfg)) => std::borrow::Cow::Borrowed(cfg),
            None => std::borrow::Cow::Borrowed(&self.chrome),
        }
    }

    /// The panel's text measurer at `cfg` (the body size, as the painter's).
    pub(crate) fn modal_text_measurer(&self, cfg: &ChromeConfig) -> chrome::Measurer<'_> {
        chrome::modal_measurer(&chrome::Measurer::new(&self.faces.ui, cfg.font_px), cfg)
    }

    /// The layout the open panel is placed in: the dialog window's client band
    /// while one shows it, else the window's.
    pub(crate) fn modal_layout(&self, _cfg: &ChromeConfig) -> chrome::Layout {
        match self.dialog_client_band() {
            Some(client) => chrome::dialog_layout(client),
            None => self.layout_for(self.last_size),
        }
    }

    /// Run `f` in the panel's frame and with the panel's table widths in
    /// scope: the dialog window's body, or the sheet.
    pub(crate) fn in_modal_frame<R>(&self, f: impl FnOnce() -> R) -> R {
        let (columns, table_width, table_policy, min_rows) = self.modal.as_ref().map_or_else(
            || (Vec::new(), None, Vec::new(), 0),
            |m| {
                (
                    m.column_widths.clone(),
                    m.table_width,
                    m.table_columns.clone(),
                    m.min_rows,
                )
            },
        );
        chrome::with_modal_min_rows(min_rows, || match self.dialog_client_band() {
            Some(client) => {
                let kind = self
                    .modal
                    .as_ref()
                    .map_or(crate::modal::PanelKind::Info, |m| m.kind());
                chrome::with_dialog_frame(chrome::PanelFrame::Window { client }, kind, || {
                    chrome::with_table_layout_policy(&columns, table_width, &table_policy, f)
                })
            }
            None => chrome::with_table_layout_policy(&columns, table_width, &table_policy, f),
        })
    }

    /// Whether panels open as dialog windows in this window.
    pub fn dialog_windows_on(&self) -> bool {
        self.dialog_windows
    }

    /// This window's id, for the dialog windows it owns.
    pub fn owner_window_id(&self) -> Option<winit::window::WindowId> {
        self.window_id
    }

    /// What a dialog window needs from this window to draw at its own scale.
    pub fn dialog_env(&self) -> crate::dialog_window::DialogEnv {
        crate::dialog_window::DialogEnv {
            settings: self.settings.clone(),
            metrics: self.metrics,
            faces: crate::dialog_window::shared_faces(&self.faces),
            zoom: self.chrome_zoom,
            surface_scale: self.surface_scale,
            owner_window: self.window.as_ref().and_then(|w| w.window_arc()),
            settings_path: self.settings_path.clone(),
        }
    }

    /// The dialog window could not be created: show the panel in the window.
    pub fn dialog_failed(&mut self) {
        self.dialog_windows = false;
        self.dialog_open = false;
        self.dialog_requests.clear();
        self.dialog_last = None;
        self.request_redraw();
    }

    /// Whether a dialog window shows the open panel.
    pub fn dialog_open(&self) -> bool {
        self.dialog_open
    }

    /// The open dialog window's hit targets in its own client coordinates, for
    /// `--capture-hits`: the same `hit_dialog` map the window answers
    /// clicks with.
    pub fn dialog_hit_targets(&self) -> Option<(chrome::Band, chrome::HitMap)> {
        if !self.dialog_open {
            return None;
        }
        let cfg = self
            .dialog_geom
            .as_ref()
            .map_or_else(|| self.chrome.clone(), |(_, cfg)| cfg.clone());
        let modal = self.modal.as_ref()?;
        let m = self.modal_text_measurer(&cfg);
        let icon = self.modal_icon;
        let facts = chrome::DialogFacts {
            modal,
            icon,
            scroll: self.modal_scroll as f32,
            help_visible: self.popup_help_visible(),
            kind: modal.kind(),
            title: modal.title.as_str(),
        };
        let client = self.dialog_geom.as_ref().map_or_else(
            || {
                let natural = chrome::dialog_sizes(&m, &cfg, &facts, None).natural;
                chrome::Band {
                    x: 0.0,
                    y: 0.0,
                    w: natural.0,
                    h: natural.1,
                }
            },
            |(band, _)| *band,
        );
        let mut map = chrome::HitMap::blank(0.0, client);
        chrome::hit_dialog(&m, &cfg, &facts, client, &mut map);
        Some((client, map))
    }

    /// The snapshot of the open panel, as the dialog window shows it.
    fn dialog_view(&self) -> Option<DialogView> {
        let modal = self.modal.as_ref()?;
        let mut shown = modal.clone();
        // The other sections' rows are only for sizing the window at open.
        shown.measure_sections = Vec::new();
        Some(DialogView {
            title: modal.title.clone(),
            kind: modal.kind(),
            modal: shown,
            icon: Some(self.modal_icon),
            scroll: self.modal_scroll as f32,
            help_visible: self.popup_help_visible(),
        })
    }

    /// A sheet was just opened: ask for a dialog window when they are on.
    ///
    /// Called from `open_panel` after the panel is set. An earlier request that
    /// was never taken is dropped, so a panel that replaces another before the
    /// router looks is **one** `Open` and the old snapshot (maybe with a typed
    /// password) is gone.
    pub(super) fn dialog_panel_opened(&mut self) {
        if !self.dialog_windows || self.panel_container != PanelContainer::Sheet {
            return;
        }
        let Some(view) = self.dialog_view() else {
            return;
        };
        self.dialog_forget_queued();
        if !self.dialog_open {
            self.dialog_geom = None;
        }
        let mut open = view.clone();
        open.modal.measure_sections = self
            .modal
            .as_ref()
            .map(|m| m.measure_sections.clone())
            .unwrap_or_default();
        self.dialog_requests.push(DialogRequest::Open(open));
        self.dialog_last = Some(view);
        self.dialog_open = true;
    }

    /// The panel is gone: the dialog window closes.
    ///
    /// Every snapshot the link still holds is wiped first (a typed password is
    /// in a clone of the panel), and only the `Close` is left to send.
    pub(super) fn dialog_panel_closed(&mut self) {
        if !self.dialog_open {
            return;
        }
        self.dialog_forget_queued();
        self.dialog_requests.push(DialogRequest::Close);
        self.dialog_open = false;
        self.dialog_geom = None;
    }

    /// Drop the queued snapshots and the remembered one, wiping masked fields.
    fn dialog_forget_queued(&mut self) {
        for request in std::mem::take(&mut self.dialog_requests) {
            match request {
                DialogRequest::Open(mut view) | DialogRequest::Update(mut view) => {
                    view.modal.clear_masked_fields();
                }
                DialogRequest::Close => {}
            }
        }
        if let Some(mut view) = self.dialog_last.take() {
            view.modal.clear_masked_fields();
        }
    }

    /// The requests for the router, **taken**.
    ///
    /// A change to the panel since the last snapshot becomes **one** `Update`
    /// however many rebuilds and keys made it: the router calls this once per
    /// tick. When the dialog has not been opened yet the change is folded into
    /// the queued `Open`.
    pub fn take_dialog_requests(&mut self) -> Vec<DialogRequest> {
        if self.dialog_open {
            if let Some(view) = self.dialog_view() {
                if self.dialog_last.as_ref() != Some(&view) {
                    match self.dialog_requests.last_mut() {
                        Some(DialogRequest::Open(queued)) | Some(DialogRequest::Update(queued)) => {
                            queued.modal.clear_masked_fields();
                            // A queued `Open` keeps the sections that size its window.
                            let sections = std::mem::take(&mut queued.modal.measure_sections);
                            *queued = view.clone();
                            queued.modal.measure_sections = sections;
                        }
                        _ => self
                            .dialog_requests
                            .push(DialogRequest::Update(view.clone())),
                    }
                    if let Some(mut old) = self.dialog_last.replace(view) {
                        old.modal.clear_masked_fields();
                    }
                }
            }
        }
        std::mem::take(&mut self.dialog_requests)
    }

    /// One input from the dialog window, answered by the in-window sheet's own
    /// functions. The outcome says whether the answer ended this window.
    pub fn apply_dialog_input(&mut self, input: DialogInput) -> RoutedOutcome {
        if !self.dialog_open {
            return RoutedOutcome::Stay;
        }
        let mut outcome = RoutedOutcome::Stay;
        match input {
            DialogInput::Key(key) => {
                outcome = self.dialog_key(key);
            }
            DialogInput::Text(text) => {
                for c in text.chars() {
                    let key = Key {
                        code: KeyCode::Char(c),
                        shift: false,
                        ctrl: false,
                        alt: false,
                    };
                    outcome = self.dialog_key(key);
                    if outcome != RoutedOutcome::Stay {
                        break;
                    }
                }
            }
            DialogInput::Pointer { hit, x, y, kind } => match kind {
                PointerKind::Press | PointerKind::DoubleClick => {
                    self.cursor = Some((x, y));
                    // An open select's list owns the pointer while it is open,
                    // as it does in the in-window sheet: a click chooses an
                    // option or closes the list and never reaches the row
                    // under it.
                    if self
                        .modal
                        .as_ref()
                        .is_some_and(|m| m.select_popup.is_some())
                    {
                        self.panel_select_popup_click(x, y);
                    } else if hit != chrome::Hit::Nothing {
                        // A dialog window has no outside: a press on empty
                        // space is spent, and does not close an `Info` panel
                        // the way the in-window sheet's scrim does.
                        self.pressed = Some(hit);
                        self.sheet_hit_press(hit, x, y);
                    }
                }
                PointerKind::Release => {
                    self.on_pointer_release(crate::mouse::Button::Left);
                    self.end_modal_drag();
                    if self.on_button_released() {
                        self.request_redraw();
                    }
                }
                PointerKind::Move => {
                    self.cursor = Some((x, y));
                    self.drag_modal_resize_to(x);
                    // A list scrollbar's thumb follows the pointer while the
                    // button that pressed it is down.
                    if let Some(chrome::Hit::ModalListScroll { row }) = self.pressed {
                        self.drag_modal_list_thumb_to(row, self.cursor);
                    }
                    self.modal_field_pointer_drag(x);
                }
            },
            DialogInput::Scroll(rows) => {
                let rows = rows.round() as i64;
                // A panel's focused list takes the wheel over the list's own
                // selection first, exactly as the in-window sheet's `on_wheel`
                // does; only a panel without a focused list scrolls its rows.
                if let Some(row) = self.modal.as_ref().and_then(|m| m.focused_list_row()) {
                    if let Some(m) = self.modal.as_mut() {
                        if m.list_move(row, rows as isize) {
                            // A wheel notch over a list chooses a row: a
                            // picker's foot follows in the same frame.
                            self.refresh_picker_foot();
                            self.request_redraw();
                            return RoutedOutcome::Stay;
                        }
                    }
                }
                self.scroll_modal(rows);
            }
            DialogInput::Focus(_) => {}
            DialogInput::Resize {
                width,
                height,
                scale,
            } => {
                let cfg =
                    crate::dialog_window::DialogWindow::config_for(Some(&self.dialog_env()), scale);
                let band = chrome::Band::at(0.0, 0.0, width as f32, height as f32);
                self.dialog_geom = Some((band, cfg));
            }
            DialogInput::CloseRequested => {
                self.finish_modal(crate::modal::ModalResult::Cancelled);
            }
        }
        self.request_redraw();
        outcome
    }

    /// A key from the dialog: the sheet's own path, and what it ended.
    fn dialog_key(&mut self, key: Key) -> RoutedOutcome {
        let Some(action) = self.window_press(key) else {
            return RoutedOutcome::Stay;
        };
        let quit = matches!(&action, Action::Quit);
        if self.act(action) {
            if quit {
                RoutedOutcome::Quit
            } else {
                RoutedOutcome::Close
            }
        } else {
            RoutedOutcome::Stay
        }
    }
}

/// `ui.dialog_windows` against the display server: `windows` and `in_window`
/// are the person's override; `auto` opens windows wherever the platform has
/// a parent relation (Windows, X11) and keeps the sheet on Wayland, which
/// has none that a client can place or modal-block. An unknown value is
/// `auto`.
pub fn dialog_windows_active(setting: &str, on_wayland: bool) -> bool {
    match setting {
        "windows" => true,
        "in_window" => false,
        _ => !on_wayland,
    }
}

/// Whether `window` is a Wayland surface.
fn on_wayland(window: &winit::window::Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    matches!(
        window.window_handle().map(|h| h.as_raw()),
        Ok(RawWindowHandle::Wayland(_))
    )
}
