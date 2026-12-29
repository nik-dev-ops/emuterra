use super::*;
use unicode_segmentation::UnicodeSegmentation;

/// What one group of [`TerminalApp::click_at`]'s arms did with a click.
enum Arm {
    /// None of the group's arms is for this hit.
    Skip,
    /// An arm ran and the click is reported as `hit`.
    Done,
    /// An arm ended the click early with this answer, without the click handler.
    Return(chrome::Hit),
}

impl Arm {
    /// Asks the next group when this one skipped the hit.
    fn then(self, next: impl FnOnce() -> Arm) -> Arm {
        match self {
            Arm::Skip => next(),
            done => done,
        }
    }
}

/// What a click in the terminal band selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragKind {
    /// A plain drag: a stream of text, or a rectangle.
    Drag,
    /// A double click: the word under the pointer.
    Word,
    /// A triple click: the whole logical line.
    Line,
}

/// The drag in progress in the terminal band.
///
/// The three facts a drag needs and nothing else: **where** it began, **which
/// pane** it is in and **what** it selects.
///
/// A click is **not** one of them: a click without a drag **clears** the
/// selection and a drag makes one, and the press is what tells the two apart
/// — the press clears, and the first motion makes a new selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TerminalDrag {
    /// The pane the drag is in.
    pub(crate) pane: usize,
    /// Where the press was.
    pub(crate) anchor: emuterra_termcore::selection::Point,
    /// What the drag selects: a stream, a rectangle or whole lines.
    pub(crate) mode: emuterra_termcore::selection::SelectionMode,
    /// What the press selected: a plain press, a word (double click) or a
    /// line (triple click). A drag after a double or triple press grows the
    /// selection by **words** or **lines**, as xterm and Windows Terminal do;
    /// it used to be ignored, so the copy was the press's word and not what
    /// the person dragged over.
    pub(crate) kind: DragKind,
    /// Whether the pointer has left the cell it was pressed on.
    ///
    /// A hand that trembles **inside** the pressed cell has not dragged: the
    /// press is still a click, so it makes no one-cell selection (which copy
    /// on select put on the clipboard over the person's copy) and it does not
    /// end the click streak (so a trembling double click is still a double
    /// click) — owner defect.
    pub(crate) left_its_cell: bool,
}
impl TerminalApp {
    /// The scrollback search's needle **field**: where its drawn text starts and
    /// how much room it has — the two numbers the window is cut with.
    ///
    /// `None` when the search is not open or the bar has no room. The layout is
    /// [`chrome::search_slots`]'s, the one the painter lays the bar out with, so
    /// the caret lands on the character the pointer is over.
    fn search_needle_field(&self) -> Option<(f32, f32)> {
        let layout = self.layout_for(self.size_now());
        let m = self.measurer();
        let count = chrome::search_bar_text(self.search_position(), self.chrome.search_max_rows);
        let bar = chrome::search_bar(
            &layout,
            &self.chrome,
            &m,
            self.search.value(),
            count.as_deref(),
        )?;
        let inner = chrome::search_inner(bar);
        if inner.is_empty() {
            return None;
        }
        let slots = chrome::search_slots(inner, &self.chrome, &m, count.as_deref());
        Some((slots.text_x, slots.field_w))
    }

    /// The caret a click at `x` would put in the scrollback search's **needle**.
    ///
    /// `None` when the search is not open, or when the click was **beside** the
    /// needle rather than in it — a click on the bar's icon is not a click on
    /// the pattern.
    ///
    /// Resolved in the needle's **window** — the run of the pattern the bar
    /// actually drew — because a long pattern is not on the bar from its first
    /// character.
    fn search_needle_caret_at(&self, x: f32) -> Option<usize> {
        if !self.search_open {
            return None;
        }
        let (text_x, field_w) = self.search_needle_field()?;
        if x < text_x {
            return None;
        }
        let m = self.measurer();
        Some(
            chrome::needle_window(&m, self.search.value(), self.search.caret(), field_w)
                .caret_at_x(x, text_x, &|text| m.width(text)),
        )
    }

    /// The caret a click at `x` would put in the sidebar's **filter box**.
    ///
    /// `None` when the filter is closed.
    ///
    /// The **nearest boundary** is the rule — [`crate::field::boundary_at_x`]'s,
    /// the one every field in the window answers with — and it is applied to the
    /// box's **window**: the run of the text the box actually drew, from the place
    /// those characters start. Resolved against the whole value from the box's
    /// left edge, a click in a long filter landed on a character that is not on
    /// the screen.
    fn sidebar_filter_caret_at(&self, x: f32) -> Option<usize> {
        let layout = self.layout_for(self.size_now());
        let row = chrome::sidebar_filter_row(&layout, &self.chrome);
        let text = chrome::sidebar_filter_text(&row, &self.chrome);
        let m = self.measurer();
        Some(
            chrome::sidebar_filter_window(
                &m,
                &self.chrome,
                &text,
                self.filter.value(),
                self.filter.caret(),
            )
            .caret_at_x(x, text.x, &|t| m.width(t)),
        )
    }

    /// Extends the search box's selection with the pointer while a drag that
    /// started in it is held.
    fn sidebar_filter_pointer_drag(&mut self, x: f32) -> bool {
        let Some(anchor) = self.filter_pointer_anchor else {
            return false;
        };
        let Some(caret) = self.sidebar_filter_caret_at(x) else {
            return false;
        };
        self.filter.select_range(anchor, caret);
        self.request_redraw();
        true
    }

    fn settings_field_band(&self, target: SettingsFieldPointer) -> Option<crate::chrome::Band> {
        let layout = self.settings_page_layout();
        match target {
            SettingsFieldPointer::Search => Some(layout.search.text),
            SettingsFieldPointer::Edit(key) => layout
                .groups
                .iter()
                .flat_map(|group| group.rows.iter())
                .find(|row| row.key == key)
                .and_then(|row| match &row.control {
                    crate::settings_page::PageControl::Field(field) => Some(field.text),
                    _ => None,
                }),
        }
    }

    /// The caret a click at `x` would put in the **Help page's** search field.
    ///
    /// `None` when the page is not showing.
    ///
    /// The **nearest boundary** is the rule — [`crate::field::boundary_at_x`]'s,
    /// the one every field in the window answers with — and the origin is the
    /// page's own **text** band, so the caret lands on the character the
    /// pointer is over and not a gap to the left of it.
    fn help_search_caret_at(&self, x: f32) -> Option<usize> {
        let layout = self.help_page_layout()?;
        let origin = layout.search_text.x;
        let display = self.help_page.query_field().display();
        let m = self.measurer();
        Some(crate::field::boundary_at_x(&display, x, origin, &|t| {
            m.width(t)
        }))
    }

    fn settings_field_caret_at(
        &self,
        target: SettingsFieldPointer,
        band: crate::chrome::Band,
        x: f32,
    ) -> Option<usize> {
        let measurer = self.measurer();
        match target {
            SettingsFieldPointer::Search => {
                let display = self.settings_page.search.display();
                let (start, shown) = crate::settings_page::search_window(
                    &display,
                    self.settings_page.search.display_caret(),
                    band.w,
                    &|text| measurer.width(text),
                );
                let local = crate::field::Field::with_text(&shown)
                    .caret_at_x(x, band.x, &|text| measurer.width(text));
                let prefix = display
                    .graphemes(true)
                    .take(start)
                    .map(|grapheme| grapheme.chars().count())
                    .sum::<usize>();
                Some(prefix + local)
            }
            SettingsFieldPointer::Edit(key) => self
                .settings_page
                .edit
                .as_ref()
                .filter(|edit| edit.key == key)
                .map(|edit| {
                    edit.field
                        .caret_at_x(x, band.x, &|text| measurer.width(text))
                }),
        }
    }

    fn settings_field_pointer_press(&mut self, hit: chrome::Hit, x: f32) -> bool {
        let target = match hit {
            chrome::Hit::PageSearch => SettingsFieldPointer::Search,
            chrome::Hit::PageControl(index) => {
                let layout = self.settings_page_layout();
                let key = layout
                    .groups
                    .iter()
                    .flat_map(|group| group.rows.iter())
                    .nth(index)
                    .filter(|row| {
                        matches!(&row.control, crate::settings_page::PageControl::Field(_))
                    })
                    .map(|row| row.key);
                let Some(key) = key else { return false };
                self.select_settings_row(index);
                self.settings_page.focus = crate::settings_page::PageFocus::Rows;
                self.settings_page.nav_focused = false;
                self.activate_settings_row(crate::settings_page::PageWidget::Field);
                SettingsFieldPointer::Edit(key)
            }
            _ => return false,
        };
        let Some(band) = self.settings_field_band(target) else {
            return false;
        };
        let Some(caret) = self.settings_field_caret_at(target, band, x) else {
            return false;
        };
        let count = self.settings_pointer_click.count(
            target,
            x,
            Instant::now(),
            self.double_click_window(),
        );
        let field = match target {
            SettingsFieldPointer::Search => &mut self.settings_page.search,
            SettingsFieldPointer::Edit(key) => {
                let Some(edit) = self
                    .settings_page
                    .edit
                    .as_mut()
                    .filter(|edit| edit.key == key)
                else {
                    return false;
                };
                &mut edit.field
            }
        };
        let press = crate::field::press(field, caret, count);
        self.settings_pointer_anchor = match press {
            crate::field::Press::Caret(at) => Some((target, at)),
            _ => None,
        };
        self.request_redraw();
        true
    }

    fn settings_field_pointer_drag(&mut self, x: f32) -> bool {
        let Some((target, anchor)) = self.settings_pointer_anchor else {
            return false;
        };
        let Some(band) = self.settings_field_band(target) else {
            return false;
        };
        let Some(caret) = self.settings_field_caret_at(target, band, x) else {
            return false;
        };
        let field = match target {
            SettingsFieldPointer::Search => &mut self.settings_page.search,
            SettingsFieldPointer::Edit(key) => {
                let Some(edit) = self
                    .settings_page
                    .edit
                    .as_mut()
                    .filter(|edit| edit.key == key)
                else {
                    return false;
                };
                &mut edit.field
            }
        };
        field.select_range(anchor, caret);
        if target == SettingsFieldPointer::Search {
            self.settings_page.clear_hit_selection();
        }
        true
    }

    /// Records the pointer's position and works out what it is over.
    ///
    /// Returns **whether anything a person could see changed**, which is the caller's
    /// cue to ask for a frame and nothing else.
    ///
    /// The hit comes from the frame's own [`chrome::HitMap`] — the same one the
    /// painter drew from — so a button cannot be lit at `x` and hovered at `x + 4`.
    /// Before the first frame there is no map, the answer is `Hit::Nothing`, and
    /// **no** redraw is asked for.
    pub fn on_pointer_moved(&mut self, x: f32, y: f32) -> bool {
        // Pane headers and the cells of one row share a hit, so their tooltip
        // is compared by its text.
        let cut_before = self.cursor.and_then(|at| self.cut_cell_text(at));
        // The position is recorded whatever the hit is: `MouseInput` in winit 0.30
        // carries no position, so this is the only source the press handler has.
        self.cursor = Some((x, y));
        // A program that asked for the mouse gets the **motion** as well. The
        // throttle is inside `report_motion`, and a report does not change the
        // window, so it asks for no frame.
        //
        // **Before** the early return below: the motion is reported whether or
        // not the *hover* changed, and a pointer that crosses the same control
        // twice is still two motions the program asked for.
        self.report_motion();
        // **Before** the hover, and before the early return: a drag step that did not
        // change what the pointer is over still has to move the edge, or a person who
        // grabbed the splitter and pulled away from it watches nothing happen.
        let mut dragged = self.drag_to(x, y);
        // A **tree row carried** to another place: the plan, the ghost and the
        // resting folder follow the pointer.
        dragged |= self.tree_drag_step(x, y);
        // A **tab dragged along the strip**: the button went down on a
        // session tab and the pointer is over another one, so the tab takes that
        // place; the press follows the tab so the drag can go on.
        if let Some(chrome::Hit::Tab(from)) = self.pressed {
            if let chrome::Hit::Tab(to) = self.hit_at(x, y) {
                if to != from && self.move_tab(from, to) {
                    self.pressed = Some(chrome::Hit::Tab(to));
                    dragged = true;
                }
            }
        }
        // The **panel's** drag moves it with the pointer. Asked before the early
        // return below for the same reason the splitter's is: a step that did not
        // change what the pointer is over still moves the panel, and a person who
        // grabbed the title bar and pulled away from it must watch it move.
        let panel_dragged = self.drag_modal_to(x, y) | self.drag_modal_resize_to(x);
        // Gated on the button being held, so a pointer merely crossing the bar scrolls
        // nothing.
        let thumbed =
            self.pressed == Some(chrome::Hit::Scrollbar) && self.drag_scrollbar_to(self.cursor);
        // The session tree's own bar: the same gesture.
        let tree_thumbed =
            self.pressed == Some(chrome::Hit::TreeScrollbar) && self.drag_tree_thumb_to(y);
        // Gated on the button being held, for the reason the window's is: a pointer
        // crossing the bar scrolls nothing.
        let page_thumbed = self.pressed == Some(chrome::Hit::PageScrollThumb)
            && self.drag_settings_thumb_to(self.cursor);
        // The **colour sheet**'s band and square (settings-input **T4**): a press
        // on either and a motion moves the colour — the same gesture the
        // scrollbar's thumb has, and gated on the button being held for the same
        // reason: a pointer crossing the square moves nothing.
        let colour_dragged = matches!(
            self.pressed,
            Some(chrome::Hit::PageColourHue) | Some(chrome::Hit::PageColourSquare)
        ) && self.drag_colour_to((x, y));
        // Gated on the button being held, for the reason the window's own is: a
        // pointer crossing the bar scrolls nothing.
        let form_thumbed = self.pressed == Some(chrome::Hit::FormScrollThumb)
            && self.drag_form_page_thumb_to(self.cursor);
        // The **dialog's list** scrollbar: the same gesture for a list inside
        // a panel — a press on its thumb and a motion is the list scrolling to
        // where the pointer is.
        let list_thumbed = match self.pressed {
            Some(chrome::Hit::ModalListScroll { row }) => {
                self.drag_modal_list_thumb_to(row, self.cursor)
            }
            _ => false,
        };
        // The **selection** follows the pointer while a drag is in progress.
        // It is asked **before** the early return below, because a drag that
        // moved the selection without changing what the pointer is over is
        // still a change somebody has to see.
        let selected = self.drag_selection_to(x, y);
        let field_selected = self.modal_field_pointer_drag(x);
        let quick_selected = self.sidebar_filter_pointer_drag(x);
        let settings_selected = self.settings_field_pointer_drag(x);
        // The **path fields**: the Files page's two path bars and the SFTP
        // browser's path row extend their selection with the pointer, the same
        // gesture every other field in the window keeps.
        let files_path_selected = self.files_path_pointer_drag(x);
        let sftp_path_selected = self.sftp_path_pointer_drag(x);
        // The **Files page**'s row drag follows the pointer too: the drop
        // target is the pane the pointer is over, and a drag that moved
        // without changing the target still has to ask for a frame — the
        // target is drawn.
        let dragged_row = self.files_drag.is_some() && {
            self.files_drag_move((x, y));
            true
        };
        // The **tunnels panel**'s row drag follows the pointer too:
        // the drop target is the row the pointer is over, and a drag that
        // moved without changing the target still has to ask for a frame.
        let tunnel_dragged = self.tunnel_drag.is_some() && {
            let over = match self.hit_at(x, y) {
                chrome::Hit::TunnelRow(row) => Some(row),
                _ => None,
            };
            self.tunnel_drag_move(over)
        };
        // The open font list: the option under the pointer is lit.
        let popup_hover = self.font_popup_hover_at(x, y);
        let hit = self.hit_at(x, y);
        // `Hit::Nothing` and `None` are the same state. A separate `Hit::Nothing`
        // hover would mean every gap between two controls had a look of its own, and
        // `surface_for` has nothing to say about a gap.
        let next = if hit == chrome::Hit::Nothing {
            None
        } else {
            Some(hit)
        };
        // The **same** label is left alone: opening it again would throw away the
        // row the keyboard had moved to, for a pointer that has not moved off the
        // label at all.
        let switched = match next {
            Some(chrome::Hit::MenuItem(i)) => {
                let label = chrome::MENU_ITEMS.get(i).copied();
                match label {
                    Some(label)
                        if self.menu_bar.is_some() && self.open_menu_label() != Some(label) =>
                    {
                        let opened = self.open_menu_bar(label);
                        if opened {
                            self.menu_bar_opened_by_hover = true;
                        }
                        opened
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        // The clock the sidebar edge's **tooltip** counts from.
        //
        // Set when the pointer **arrives** on the edge and cleared when it leaves, so
        // a pointer that slides along the edge does not restart the delay — the hint
        // is about the edge, not about the last pixel the pointer was on.
        //
        // **Before** the early return below, because the arrival is exactly the case
        // where the early return does not fire (the hover changed) and the departure
        // is the other one.
        let on_edge = next == Some(chrome::Hit::Splitter);
        if on_edge {
            if self.edge_hover_since.is_none() {
                self.edge_hover_since = Some(Instant::now());
            }
        } else {
            self.edge_hover_since = None;
        }
        // The pointer's hover over a **badge**, and the clock its tooltip counts
        // from.
        //
        // The badge is a **picture of a fact** and the tooltip is where the fact
        // is said, so the pointer has to be *on the badge* and not on the row
        // beside it. The clock restarts when the badge **changes** and is
        // cleared when the pointer leaves — the rule is the module's
        // (`badge_tooltip::BadgeTooltip`), and it is here because the pointer's
        // motion is here.
        let badge = match next {
            Some(chrome::Hit::TreeBadge(row, i)) => Some((row, i)),
            _ => None,
        };
        self.badge_tooltip.moved(badge, Instant::now());
        // The hover over a **host row** (its label, not a badge) starts
        // the clock of the host's own tooltip. A drag shows none.
        let host = match next {
            Some(chrome::Hit::TreeRow(row))
                if !self.tree_drag_active()
                    && self
                        .tree
                        .get(row)
                        .is_some_and(|r| r.kind == chrome::RowKind::Session) =>
            {
                Some((row, 0))
            }
            _ => None,
        };
        self.host_tooltip.moved(host, Instant::now());
        let setting = match next {
            Some(chrome::Hit::PageRow(row) | chrome::Hit::PageControl(row)) => Some((row, 0)),
            _ => None,
        };
        self.setting_tooltip.moved(setting, Instant::now());
        // The URL under the pointer. It is asked **only** over the terminal,
        // because it is the only place a URL is — and it is asked here, on the
        // motion, because the pointer's shape and the status strip both answer
        // from it.
        //
        // The answer may be a **link** (`OSC 8`), and the text the bar shows is
        // then the target — or **both** the text and the target, when the text
        // names another host. That is the phishing shape, and the bar is where
        // a person reads it.
        let url = if hit == chrome::Hit::Terminal {
            self.target_under_pointer(x, y)
                .as_ref()
                .map(crate::urls::hover_text)
        } else {
            None
        };
        if !dragged
            && !panel_dragged
            && !thumbed
            && !tree_thumbed
            && !page_thumbed
            && !colour_dragged
            && !form_thumbed
            && !list_thumbed
            && !selected
            && !field_selected
            && !quick_selected
            && !settings_selected
            && !files_path_selected
            && !sftp_path_selected
            && !dragged_row
            && !tunnel_dragged
            && !switched
            && !popup_hover
            && self.hovered == next
            && self.hover_url == url
            && cut_before == self.cut_cell_text((x, y))
        {
            return false;
        }
        self.hovered = next;
        self.hover_url = url;
        true
    }

    /// Records which option of the open font list the pointer is over.
    /// Whether that changed (the caller asks for a frame).
    pub(crate) fn font_popup_hover_at(&mut self, x: f32, y: f32) -> bool {
        if self.settings_page.popup.is_none() {
            return false;
        }
        let layout = self.settings_page_layout();
        let over = layout.popup.as_ref().and_then(|popup| {
            popup
                .rows
                .iter()
                .find(|(_, band)| {
                    x >= band.x && x < band.x + band.w && y >= band.y && y < band.y + band.h
                })
                .map(|(index, _)| *index)
        });
        match self.settings_page.popup.as_mut() {
            Some(open) if open.list.hover != over => {
                open.list.hover = over;
                true
            }
            _ => false,
        }
    }

    /// Moves the sidebar's edge to the pointer, if a drag is in progress. Whether it moved.
    ///
    /// ## The whole of the drag, and it is five lines
    ///
    /// [`crate::splitter::splitter_drag`] does the arithmetic and clamps it; this records
    /// the width, asks the grid for a new size, and says whether anything a person could
    /// see changed. The early return when no drag is in progress is what keeps a pointer
    /// moving across the sidebar from resizing anything.
    ///
    /// ## Why the PTY is told here and the file is not
    ///
    /// `sync_size` compares the **cell count** with what was applied and returns early
    /// when they are equal, so the child sees a `SIGWINCH` per crossed column and not per
    /// pixel — its `stty` and every full-screen program redraw on that signal. The file is
    /// written on the **release**, in [`Self::on_button_released`]: a write per mouse event
    /// is a disk write per mouse event.
    pub(crate) fn drag_to(&mut self, x: f32, y: f32) -> bool {
        // A column separator of the sidebar browser is held.
        if self.sftp_column_drag.is_some() {
            return self.sftp_column_drag_to(x);
        }
        if self.files_column_drag.is_some() {
            return self.files_column_drag_to(x);
        }
        if self.files_queue_column_drag.is_some() {
            return self.files_queue_column_drag_to(x);
        }
        if self.files_layout_drag.is_some() {
            return self.files_layout_drag_to(x, y);
        }
        let Some(from) = self.drag_from else {
            return false;
        };
        if let Some(pane) = self.drag_split {
            // The drag's coordinates are the ones of the **cut's own axis**: a
            // divider that stands upright is dragged along `x`, and a stacked
            // one along `y`. The drag used to hand the cut the pointer's `y`
            // whatever the axis was, so a divider moved sideways when the
            // pointer moved down — and the drag is the only way a person
            // resizes a cut.
            let axis = self
                .split_dividers(self.size_now())
                .get(pane)
                .map(|d| d.axis);
            return match axis {
                Some(crate::split::SplitAxis::Vertical) => self.drag_divider_to(pane, from.0, x),
                Some(crate::split::SplitAxis::Horizontal) => self.drag_divider_to(pane, from.1, y),
                None => false,
            };
        }
        let size = self.size_now();
        if size == (0, 0) {
            // No frame has been drawn, so there is no layout and no edge to move. A drag
            // cannot reach here in a real window — the press needs the frame's own hit map
            // — and it says so by doing nothing rather than by inventing a position.
            return false;
        }
        let l = self.layout_for(size);
        // **The width the drag began at**, and not `l.sidebar.w`: `splitter_drag` moves the
        // edge `at` by the pointer's own travel, so `at` has to be where the edge was when
        // the button went down. Rebuilding it from the current layout re-adds every previous
        // step and the edge runs away — see `chrome::splitter_at`'s doc, which is the
        // measurement of that.
        let Some(s) = chrome::splitter_at(&l, &self.chrome, self.drag_start_width) else {
            return false;
        };
        // The splitter works in **edge** coordinates, because that is where the pointer is;
        // the width the chrome config holds is the same edge without the strip of side tabs
        // in front of it. One subtraction, and no second copy of the strip's width here.
        let width = crate::splitter::splitter_drag(&s, from.0, x) - l.sidebar.x;
        if (width - self.chrome.sidebar_width).abs() < f32::EPSILON {
            return false;
        }
        self.chrome.sidebar_width = width;
        // **Not** `sync_size`: that one reads the window's own size and returns without a
        // window, and a drag that a test cannot reach is a drag nothing can check. The
        // guard inside `apply_size` is the same either way.
        self.apply_size(size);
        true
    }

    /// The drop-down's rectangle, in window pixels, from the hit map the same frame built.
    ///
    /// `None` when the map has no rows — the panel is not open, and a rectangle of zero
    /// would compare nothing and report "0 differing", which is the answer to a question
    /// about a panel that was never drawn.
    pub(crate) fn menu_bar_panel_rect(map: &chrome::HitMap) -> Option<(u32, u32, u32, u32)> {
        let first = map.menu_rows.first()?;
        let mut x = first.band.x;
        let mut y = first.band.y;
        let mut right = first.band.x + first.band.w;
        let mut bottom = first.band.y + first.band.h;
        for spot in &map.menu_rows {
            x = x.min(spot.band.x);
            y = y.min(spot.band.y);
            right = right.max(spot.band.x + spot.band.w);
            bottom = bottom.max(spot.band.y + spot.band.h);
        }
        Some((
            x.max(0.0) as u32,
            y.max(0.0) as u32,
            (right - x).max(0.0) as u32,
            (bottom - y).max(0.0) as u32,
        ))
    }

    /// The window's own size, or the last one a frame was drawn at when there is no window.
    ///
    /// The fallback is what makes a drag reachable by a test: every test in this crate
    /// builds an application with **no window at all**, and a drag that gave up for want of
    /// one would be a drag nothing could check.
    pub(crate) fn size_now(&self) -> (u32, u32) {
        self.window.as_ref().map_or(self.last_size, |w| {
            let s = w.window().inner_size();
            (s.width, s.height)
        })
    }

    /// Records that the left button went down on whatever is under the pointer.
    ///
    /// Returns whether the **pressed** look changed, which is the same cue
    /// [`Self::on_pointer_moved`] returns and is reported separately because a press
    /// changes two things: the control's look and, in the same breath, the action.
    ///
    /// ## A press on the splitter **starts the drag**
    ///
    /// Here rather than in `window_event`, because `MouseInput` carries no position in
    /// winit 0.30 — the last `CursorMoved` is the only source, and this is the one place
    /// that already has it.
    pub fn on_button_pressed(&mut self, at: (f32, f32)) -> bool {
        let hit = self.hit_at(at.0, at.1);
        // A press that is **not** on a tunnels row ends the drag of one:
        // a drag that outlived its press would move a row when some other
        // button came up.
        if !matches!(hit, chrome::Hit::TunnelRow(_)) {
            self.tunnel_drag = None;
        }
        // A press on the bar **starts a drag**. The move itself is [`Self::click_at`]'s
        // `Hit::Scrollbar` arm, because a press that moved the view has to move it on
        // the way *down* as well as on the way up — a thumb that only followed on the
        // second motion event is a thumb that jumped.
        if hit == chrome::Hit::Scrollbar {
            self.note_scroll();
        }
        // A press on the tree's thumb grabs it where it was pressed; a press beside it
        // takes it by the middle, and the click's own arm brings it there.
        if hit == chrome::Hit::TreeScrollbar {
            if let Some(thumb) = self.hits.as_ref().and_then(|h| h.tree_thumb) {
                let inside = at.1 >= thumb.y && at.1 < thumb.y + thumb.h;
                self.tree_thumb_grab = if inside {
                    at.1 - thumb.y
                } else {
                    thumb.h * 0.5
                };
            }
        }
        if hit == chrome::Hit::Splitter {
            self.drag_from = Some(at);
            self.drag_split = None;
            self.drag_start_ratio = None;
            // The width the drag **begins** at, which `drag_to` needs: the pointer's travel
            // is applied to this edge, not to the one the previous step produced.
            self.drag_start_width = self.chrome.sidebar_width;
        }
        // The position is recorded in **full**, because a stacked cut is dragged along
        // `y` and a `(x, y)` that threw `y` away could not move one.
        if let chrome::Hit::PaneDivider(pane) = hit {
            self.drag_from = Some(at);
            self.drag_split = Some(pane);
            // The cut's **ratio at the press**. Every motion of this gesture is
            // measured from it, so the divider follows the pointer instead of
            // re-applying the travel it has already applied.
            self.drag_start_ratio = self.divider_ratio(pane);
        }
        let next = if hit == chrome::Hit::Nothing {
            None
        } else {
            Some(hit)
        };
        if self.pressed == next {
            return false;
        }
        self.pressed = next;
        true
    }

    // ---------------------------------------------------------------- the mouse
    //
    // The window routes the mouse, the focus and the wheel.
    //
    // The **decisions** are free functions in [`crate::mouse`] — `route_pointer`,
    // `focus_report`, `alt_scroll_keys` — and this is the half that touches the
    // session: it asks where the pointer is, asks what the program asked for,
    // and writes the bytes.

    /// The pane under the pointer, the cell in it, and the pointer's pixel
    /// offsets inside that pane's grid.
    ///
    /// **The origins the renderer was given** — the same ones
    /// [`Self::pane_grid_origins`] reads — so the cell a click lands on is the
    /// cell that is drawn there, and a second implementation of "where is the
    /// grid" is how a click lands on the wrong cell.
    pub(crate) fn pointer_target(
        &self,
        size: (u32, u32),
        x: f32,
        y: f32,
    ) -> Option<(usize, u16, u16, (u32, u32))> {
        let cw = self.metrics.cell_width.max(1.0);
        let ch = self.metrics.cell_height.max(1.0);
        for (pane, (ox, oy)) in self.pane_grid_origins(size) {
            let Some(p) = self.panes.get(pane) else {
                continue;
            };
            let grid = p.session.terminal().grid();
            let col = ((x - ox) / cw).floor();
            let row = ((y - oy) / ch).floor();
            if col < 0.0 || row < 0.0 {
                continue;
            }
            let (col, row) = (col as u32, row as u32);
            if col >= grid.cols() as u32 || row >= grid.rows() as u32 {
                continue;
            }
            let px = ((x - ox).max(0.0) as u32, (y - oy).max(0.0) as u32);
            return Some((pane, row as u16, col as u16, px));
        }
        None
    }

    /// Where a pointer event at `at` goes: the program, or the window.
    ///
    /// The **decision** is [`crate::mouse::route`] and nothing here decides
    /// anything: the rule is one function, and the window is the hand that
    /// carries it out.
    ///
    /// The modes asked about are the ones **in the pane under the pointer**,
    /// because that is the program the bytes would go to; the modes of another
    /// pane are another program's business.
    pub fn pointer_route(&self, at: (f32, f32)) -> crate::mouse::Route {
        // A **panel traps the pointer**: the panel is modal, and a program
        // behind it must not hear about a click the panel is going to spend on
        // itself — a press on the panel's own field would be a mouse report to
        // the program *and* a focus for the field, and the program would act on
        // a click nobody aimed at it.
        //
        // The program gets the mouse back when the panel closes.
        if self.modal.is_some() {
            return crate::mouse::Route::Window;
        }
        let over_terminal = self.hit_at(at.0, at.1) == chrome::Hit::Terminal;
        let size = self.size_now();
        let Some((pane, _, _, _)) = self.pointer_target(size, at.0, at.1) else {
            return crate::mouse::Route::Window;
        };
        let modes = *self.panes[pane].session.terminal().grid().modes();
        crate::mouse::route(&self.mouse, &modes, self.mouse_mods(), over_terminal)
    }

    /// A press, sent to the program that asked for the mouse.
    ///
    /// Returns whether the **program** took it — in which case the window's own
    /// handling must not run, because the program is drawing its own screen
    /// over the terminal band.
    ///
    /// The **bypass modifier** is what makes this return `false` while a
    /// program has the mouse: with it held, the press belongs to the window.
    pub fn on_pointer_press(&mut self, button: crate::mouse::Button, at: (f32, f32)) -> bool {
        if button == crate::mouse::Button::Middle {
            self.middle_press_on_terminal = false;
        }
        if self.pointer_route(at) != crate::mouse::Route::Program {
            return false;
        }
        // A press the **program** takes is still a press in the terminal: the person
        // clicked the grid, so the zoom chords are the grid's.
        self.zoom_focus = crate::mouse::ZoomTarget::Terminal;
        let size = self.size_now();
        let Some((pane, row, col, _)) = self.pointer_target(size, at.0, at.1) else {
            return false;
        };
        // A press in a pane is a **focus** press even when the program takes the
        // mouse. `htop` enables mouse reporting, so a click in its split used to
        // go to the program and leave the keyboard on the other pane: `q` closed
        // nothing, and the sibling received every key.
        if self.active_pane_index() != Some(pane) {
            self.focus_pane(pane);
        }
        let event = crate::mouse::program_press(
            button,
            u32::from(col) + 1,
            u32::from(row) + 1,
            self.mouse_mods(),
        );
        if !self.send_mouse_event(pane, &event) {
            return false;
        }
        // The press's own pane and cell are kept, because the release carries
        // no position and the pointer may have left the window by then.
        self.held_button = Some(button);
        self.held_pane = Some(pane);
        self.held_cell = Some((u32::from(col) + 1, u32::from(row) + 1));
        // The **pointer door** of the recorder, and here it matters: a click
        // the **program** takes is still a click in the terminal, and the cell
        // is the one the program saw. A macro recorded in `vim` or `htop` — the
        // programs that grab the mouse — was missing **every** click they
        // received, because the recording door was only on the path that does
        // **not** hand the mouse to the program.
        self.record_pointer_gesture(at, 1);
        true
    }

    /// The release of a button a program is holding.
    ///
    /// Reported **once**, at the pointer's cell if it is still over the terminal
    /// and at the press's own cell if it is not — a button that was let go
    /// outside the window is still let go, and a program that counts presses
    /// and releases would wait for ever.
    pub fn on_pointer_release(&mut self, button: crate::mouse::Button) -> bool {
        if button == crate::mouse::Button::Left {
            self.filter_pointer_anchor = None;
            self.settings_pointer_anchor = None;
            self.files_path_anchor = None;
            self.sftp_path_anchor = None;
            if let Some(modal) = self.modal.as_mut() {
                modal.field_pointer_release();
            }
        }
        if self.held_button != Some(button) {
            return false;
        }
        self.held_button = None;
        let pane = self.held_pane.take();
        self.held_pane = None;
        let Some(pane) = pane else {
            self.held_cell = None;
            return false;
        };
        // The pointer's own cell **when it is still over the same pane**, and
        // the press's cell when it is not — a button that was let go outside
        // the window is still let go.
        let cell = self
            .cursor
            .and_then(|(x, y)| {
                let size = self.size_now();
                self.pointer_target(size, x, y)
                    .filter(|(p, _, _, _)| *p == pane)
                    .map(|(_, row, col, _)| (u32::from(col) + 1, u32::from(row) + 1))
            })
            .or(self.held_cell);
        self.held_cell = None;
        let Some((col, row)) = cell else {
            return false;
        };
        let event = crate::mouse::program_release(button, col, row, self.mouse_mods());
        self.send_mouse_event(pane, &event)
    }

    // ------------------------------------------------- the selection ---

    /// The selection, if it still means what it meant when it was made.
    ///
    /// The **rule** is the model's own
    /// ([`emuterra_termcore::selection::Selection::is_valid_for`]): the rows
    /// were re-laid (a reflow), the alternate screen took them over, or the
    /// lines themselves were trimmed away. A selection that stopped meaning
    /// something is **dropped**, never moved — a selection that pointed at
    /// other text would be worse than no selection at all.
    ///
    /// This is the accessor the tests ask, and the frame path is what drops
    /// the stale one; the two agree because they ask the same question of the
    /// same model.
    pub fn selection(&self) -> Option<emuterra_termcore::selection::Selection> {
        let selection = self.selection?;
        let pane = self.selection_pane_index()?;
        let grid = self.panes.get(pane)?.session.terminal().grid();
        if selection.is_valid_for(grid) {
            Some(selection)
        } else {
            None
        }
    }
}
impl TerminalApp {
    /// Puts a selection into a pane — the way the mouse does it, and the way
    /// a test does it.
    ///
    /// The **pane** is an argument and not a fact of the selection, because a
    /// selection names lines by their ids and the ids are the pane's own: the
    /// same id in two panes names two different texts.
    pub fn set_selection(
        &mut self,
        pane: usize,
        selection: emuterra_termcore::selection::Selection,
    ) {
        self.selection = Some(selection);
        self.selection_pane = self.pane_id(pane);
    }
}
impl TerminalApp {
    /// Drops a selection that no longer means what it meant.
    ///
    /// Called from the frame path, because that is where a reflow, an
    /// alternate screen or a trim becomes visible — and a selection that is
    /// **drawn** after its text is gone is a selection over the wrong thing.
    pub(crate) fn drop_stale_selection(&mut self) {
        if self.selection.is_some() && self.selection().is_none() {
            self.selection = None;
            self.selection_pane = None;
        }
    }

    /// Enters **copy mode** — the window's own mode.
    ///
    /// ## What happens here, and what does not
    ///
    /// The **cursor** starts on the newest line of the buffer, and the mode
    /// owns the keyboard: every key from now on is the machine's and **none**
    /// of them reaches the program. The program's keyboard mode was never
    /// changed, so leaving the mode sends **nothing** back — there is nothing
    /// to restore.
    ///
    /// ## The mode needs a **session**
    ///
    /// The Home tab owns no text, so there is nothing to copy and no cursor
    /// to move: the mode says so and does not start.
    pub fn enter_copy_mode(&mut self) {
        if !self.copy_mode_enabled {
            self.note = tr!("copy-mode.off").to_string();
            return;
        }
        let Some(pane) = self.active_pane_index() else {
            self.note = tr!("status.no-session");
            return;
        };
        let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
            return;
        };
        self.copy_mode = Some(crate::copy_mode::CopyMode::new(grid));
        // The window's own selection (the mouse's) goes: the mode's cursor is
        // what the person is looking at now, and two cursors over one
        // terminal is one too many.
        self.selection = None;
        self.selection_pane = None;
        self.note = tr!("copy-mode.note").to_string();
        self.request_redraw();
    }

    /// Leaves **copy mode**, and says so.
    ///
    /// The mode's **selection** goes with it: it was the mode's, and the
    /// window's own selection (the mouse's) is a different thing. Nothing is
    /// sent to the program — leaving is not a key the program ever saw.
    pub(crate) fn leave_copy_mode(&mut self) {
        self.end_copy_mode();
        self.note = tr!("copy-mode.left").to_string();
        self.request_redraw();
    }

    /// Ends **copy mode** and says **nothing**.
    ///
    /// The way `y` leaves: the copy has already said what it copied, and a
    /// second sentence about the mode would be the last word — and the copy's
    /// sentence is the one a person wants to read.
    pub(crate) fn end_copy_mode(&mut self) {
        self.copy_mode = None;
        self.request_redraw();
    }
}
impl TerminalApp {
    /// Scrolls the view so that the copy mode's **cursor** is on the screen.
    ///
    /// ## The view **follows** the cursor
    ///
    /// The machine does not scroll: it moves a cursor over the history, and
    /// the window is the one that owns the view. A cursor in the history that
    /// the view does not show is a cursor nobody can see.
    ///
    /// ## The **smallest** move that shows it
    ///
    /// A cursor that is already on the screen costs nothing. A cursor that is
    /// **older** than the view scrolls back just far enough to put it on the
    /// **top** row, and a cursor that is **newer** scrolls forward just far
    /// enough to put it on the **bottom** one — the same arithmetic
    /// [`Self::scroll_to_match`] uses, because "where is the line the view is
    /// on" must have one answer in this window.
    pub(crate) fn follow_copy_cursor(&mut self, cursor: emuterra_termcore::selection::Point) {
        let Some(index) = self.active_pane_index() else {
            return;
        };
        let scrolled = {
            let Some(pane) = self.panes.get_mut(index) else {
                return;
            };
            let terminal = &mut pane.session.terminal_mut();
            let (history, first, viewport_top, rows) = {
                let grid = terminal.grid();
                (
                    grid.scrollback_len(),
                    grid.first_line_id().0,
                    grid.viewport_top(),
                    grid.rows() as usize,
                )
            };
            let Some(relative) = cursor.line.0.checked_sub(first) else {
                return;
            };
            let index = relative as usize;
            let visible_first = history.saturating_sub(viewport_top);
            let visible_last = visible_first + rows.saturating_sub(1);
            if index >= visible_first && index <= visible_last {
                return;
            }
            let target = if index < visible_first {
                // Older than the view: the cursor goes to the **top** row.
                history.saturating_sub(index)
            } else {
                // Newer than the view: the cursor goes to the **bottom** row.
                viewport_top.saturating_sub(index - visible_last)
            };
            let delta = target as i64 - viewport_top as i64;
            terminal.scroll_by(delta)
        };
        if scrolled {
            self.note_scroll();
        }
    }

    /// The id of the line shown at `row`, read **through the viewport**.
    ///
    /// The viewport shows the last `viewport_top` lines of the history above
    /// the live screen, so a visible row is a **history** line when the view
    /// is scrolled back and a **screen** line when it is not. The arithmetic
    /// is the grid's own (`Grid::line_at_viewport`), written out here because
    /// the grid's version answers a *line* and this needs its **id**.
    pub(crate) fn viewport_line_id(
        grid: &emuterra_termcore::Grid,
        row: u16,
    ) -> emuterra_termcore::LineId {
        let back = grid.viewport_top().min(grid.scrollback_len());
        let row = row as usize;
        let index = if row < back {
            grid.scrollback_len().saturating_sub(back - row)
        } else {
            grid.scrollback_len() + (row - back)
        };
        grid.line_id_of(index)
    }

    /// The place in the text under the pointer.
    pub(crate) fn point_at(
        &self,
        pane: usize,
        row: u16,
        col: u16,
    ) -> Option<emuterra_termcore::selection::Point> {
        let grid = self.panes.get(pane)?.session.terminal().grid();
        if row >= grid.rows() || col >= grid.cols() {
            return None;
        }
        Some(emuterra_termcore::selection::Point::new(
            Self::viewport_line_id(grid, row),
            col,
        ))
    }

    /// The mode a plain drag selects.
    ///
    /// **Unless the bypass modifier is `Alt`.** Then the bypass is taken off
    /// first and `Alt` means "bypass" only: a person who chose `Alt` as the
    /// bypass chose it for that, and the rectangle is one `Shift` away.
    pub(crate) fn drag_mode(&self) -> emuterra_termcore::selection::SelectionMode {
        use emuterra_termcore::selection::SelectionMode;
        let plain = match self.mouse.selection_drag {
            crate::mouse::SelectionDrag::Stream => SelectionMode::Stream,
            crate::mouse::SelectionDrag::Block => SelectionMode::Block,
        };
        let alt = self.mouse_mods().alt && self.mouse.bypass != crate::mouse::Bypass::Alt;
        if !alt {
            return plain;
        }
        match plain {
            SelectionMode::Stream => SelectionMode::Block,
            SelectionMode::Block => SelectionMode::Stream,
            SelectionMode::Line => SelectionMode::Line,
        }
    }

    /// Starts a selection, if the press was in the terminal band.
    ///
    /// Three gestures, and the **click count** tells them apart: a plain drag
    /// makes a stream (or a rectangle), a **double click** makes a word and a
    /// **triple click** makes the whole logical line.
    ///
    /// A press **anywhere** clears the selection.
    pub(crate) fn begin_selection(&mut self, at: (f32, f32)) {
        // A program that asked for the mouse **keeps** it: the window does not
        // select while `vim` is drawing over the terminal band. The rule is
        // the window's own ([`crate::mouse::route`]) and the **bypass**
        // modifier is what gives the pointer back — a person who holds it is
        // asking for the window's own handling.
        //
        // **Before** the selection is cleared: a press that belongs to the
        // program is not the window's press, and it must not take the
        // selection away either.
        if self.pointer_route(at) == crate::mouse::Route::Program {
            return;
        }
        // A press **anywhere** clears the selection.
        self.selection = None;
        self.selection_pane = None;
        if self.hit_at(at.0, at.1) != chrome::Hit::Terminal {
            return;
        }
        let size = self.size_now();
        let Some((pane, row, col, _)) = self.pointer_target(size, at.0, at.1) else {
            return;
        };
        let Some(point) = self.point_at(pane, row, col) else {
            return;
        };
        let now = Instant::now();
        // A streak is clicks on **one place**: a press on another cell is the
        // first click of a new streak, so a drag that begins away from the
        // last click is a drag and not a word.
        let last = self
            .selection_clicks
            .filter(|(_, _, at)| *at == point)
            .map(|(when, count, _)| (when, count));
        let count = click_streak(last, now, self.double_click_window());
        self.selection_clicks = Some((now, count, point));
        self.selection_by_click = false;
        let kind = match count {
            2 => DragKind::Word,
            3 => DragKind::Line,
            _ => DragKind::Drag,
        };
        let mode = self.drag_mode();
        match kind {
            DragKind::Word => {
                // The word around the pointer, with the characters the person
                // configured as **part of** a word.
                let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
                    return;
                };
                let (start, end) =
                    emuterra_termcore::selection::word_at(grid, point, &self.selection_word_chars);
                self.selection = Some(emuterra_termcore::selection::Selection::of(
                    grid,
                    start,
                    end,
                    emuterra_termcore::selection::SelectionMode::Stream,
                ));
                self.selection_pane = self.pane_id(pane);
                self.selection_by_click = true;
                self.selection_drag = Some(TerminalDrag {
                    pane,
                    anchor: point,
                    mode,
                    kind,
                    left_its_cell: false,
                });
            }
            DragKind::Line => {
                // The whole **logical** line — the rows a wrapped line takes
                // and not only the row the pointer was on.
                let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
                    return;
                };
                let (start, end) = emuterra_termcore::selection::line_at(grid, point);
                self.selection = Some(emuterra_termcore::selection::Selection::of(
                    grid,
                    start,
                    end,
                    emuterra_termcore::selection::SelectionMode::Line,
                ));
                self.selection_pane = self.pane_id(pane);
                self.selection_by_click = true;
                self.selection_drag = Some(TerminalDrag {
                    pane,
                    anchor: point,
                    mode,
                    kind,
                    left_its_cell: false,
                });
            }
            DragKind::Drag => {
                self.selection_drag = Some(TerminalDrag {
                    pane,
                    anchor: point,
                    mode,
                    kind,
                    left_its_cell: false,
                });
            }
        }
    }

    /// Moves the selection's head to the pointer, if a drag is in progress.
    ///
    /// Whether the selection changed.
    pub(crate) fn drag_selection_to(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.selection_drag else {
            return false;
        };
        let size = self.size_now();
        // The pointer **past the edge** of the band: the view follows it and
        // the selection grows into the history.
        if self.drag_past_the_edge(x, y) {
            return true;
        }
        let Some((pane, row, col, _)) = self.pointer_target(size, x, y) else {
            return false;
        };
        if pane != drag.pane {
            return false;
        }
        let Some(point) = self.point_at(pane, row, col) else {
            return false;
        };
        // A motion **inside** the pressed cell is not a drag (see
        // `TerminalDrag::left_its_cell`): the press stays a click.
        if !drag.left_its_cell && point == drag.anchor {
            return false;
        }
        let Some(grid) = self.panes.get(pane).map(|p| p.session.terminal().grid()) else {
            return false;
        };
        let selection = self.drag_selection(grid, &drag, point);
        self.selection_drag = Some(TerminalDrag {
            left_its_cell: true,
            ..drag
        });
        self.selection = Some(selection);
        self.selection_pane = self.pane_id(pane);
        // A gesture that **moved** is a drag and not a click, so the click
        // streak is over: the click after a drag is the **first** click of the
        // next one, and not the second click of a double click. Without this,
        // a person who dragged a selection and then clicked somewhere would
        // get a word instead of an empty selection.
        self.selection_clicks = None;
        true
    }

    /// The selection a drag from its press to `point` makes.
    ///
    /// A plain press selects from the press to the pointer; a double press
    /// grows by **words** and a triple press by **lines**, so both ends of
    /// the selection are whole words (or whole logical lines).
    fn drag_selection(
        &self,
        grid: &emuterra_termcore::Grid,
        drag: &TerminalDrag,
        point: emuterra_termcore::selection::Point,
    ) -> emuterra_termcore::selection::Selection {
        use emuterra_termcore::selection::{line_at, word_at, Point, Selection, SelectionMode};
        let span = |a: (Point, Point), b: (Point, Point)| {
            let key = |p: Point| (p.line.0, p.col);
            let start = if key(a.0) <= key(b.0) { a.0 } else { b.0 };
            let end = if key(a.1) >= key(b.1) { a.1 } else { b.1 };
            (start, end)
        };
        match drag.kind {
            DragKind::Drag => Selection::of(grid, drag.anchor, point, drag.mode),
            DragKind::Word => {
                let chars = &self.selection_word_chars;
                let (start, end) = span(
                    word_at(grid, drag.anchor, chars),
                    word_at(grid, point, chars),
                );
                Selection::of(grid, start, end, SelectionMode::Stream)
            }
            DragKind::Line => {
                let (start, end) = span(line_at(grid, drag.anchor), line_at(grid, point));
                Selection::of(grid, start, end, SelectionMode::Line)
            }
        }
    }

    /// Scrolls the view while a drag is **past the edge** of the band.
    ///
    /// A drag that reaches the top of the band and stops there is a person who
    /// wants the text above: the view follows the pointer **one line per
    /// motion** and the selection grows into the history.
    ///
    /// One line per motion and **not** a timer: a pointer that is held still
    /// outside the band does not keep scrolling. That is a limitation and not
    /// a rule — the timer needs a frame loop of its own, and there is
    /// none.
    pub(crate) fn drag_past_the_edge(&mut self, _x: f32, y: f32) -> bool {
        let Some(drag) = self.selection_drag else {
            return false;
        };
        let size = self.size_now();
        let band = self.layout_for(size).terminal;
        let above = y < band.y;
        let below = y > band.y + band.h;
        if !above && !below {
            return false;
        }
        let Some(pane) = self.panes.get_mut(drag.pane) else {
            return false;
        };
        let moved = pane
            .session
            .terminal_mut()
            .scroll_by(if above { 1 } else { -1 });
        if !moved {
            return false;
        }
        // The head is the row the pointer is **past**: the top row when the
        // pointer is above the band, the bottom row when it is below.
        let Some(grid) = self
            .panes
            .get(drag.pane)
            .map(|p| p.session.terminal().grid())
        else {
            return false;
        };
        let (row, col) = if above {
            (0, 0)
        } else {
            (grid.rows().saturating_sub(1), grid.cols().saturating_sub(1))
        };
        let Some(point) = self.point_at(drag.pane, row, col) else {
            return false;
        };
        let selection = self.drag_selection(grid, &drag, point);
        self.selection_drag = Some(TerminalDrag {
            left_its_cell: true,
            ..drag
        });
        self.selection = Some(selection);
        self.selection_pane = self.pane_id(drag.pane);
        true
    }

    /// The window's own answer to a press in the terminal band.
    ///
    /// The **pressed look is set before the action runs**, because the action may
    /// replace the window's contents and the state has to be the one the click
    /// was made against.
    pub fn press_in_terminal(&mut self, at: (f32, f32)) -> chrome::Hit {
        self.on_button_pressed(at);
        // The **pointer door** of the recorder. A click in the terminal is a
        // gesture at a **cell**, and the cell is the one the pointer is over
        // — so a window that is resized does not change what the macro means.
        self.record_pointer_gesture(at, 1);
        // The **selection**. A press clears it and starts the drag that may make
        // a new one — and it is here, beside the pressed look, because the
        // pressed look and the selection are the two halves of the same gesture.
        //
        // **Not while a panel is open**. A panel traps the pointer, so a press
        // on it belongs to the panel — and the copy's limit panel asks about
        // **the selection it would copy**. Clearing the selection before the
        // panel answered made its *Copy* button say "the selection is gone —
        // nothing was copied": the keyboard's `Enter` was fine (it does not come
        // through here) and the mouse's click was not.
        if self.modal.is_none() {
            self.begin_selection(at);
        }
        self.click_at(at.0, at.1)
    }

    /// A pointer motion, sent to the program that asked for it.
    ///
    /// The **throttle** is [`crate::mouse::MotionLimiter`]'s, and it is asked
    /// before the bytes are built: a program in mode `1003` would otherwise
    /// receive one report per pixel of movement.
    pub(crate) fn report_motion(&mut self) -> bool {
        let Some(at) = self.cursor else {
            return false;
        };
        if self.pointer_route(at) != crate::mouse::Route::Program {
            return false;
        }
        let size = self.size_now();
        let Some((pane, row, col, px)) = self.pointer_target(size, at.0, at.1) else {
            return false;
        };
        let modes = *self.panes[pane].session.terminal().grid().modes();
        // The **pixel** is the key only in the `1016` encoding, where the report
        // carries the pixel and two motions in the same cell are different
        // reports. In every other encoding the cell is all the report says.
        let pixel =
            if modes.mouse_encoding.effective() == emuterra_termcore::MouseEncodingKind::SgrPixel {
                Some(px)
            } else {
                None
            };
        let cell = (u32::from(col) + 1, u32::from(row) + 1);
        let now = self.motion_clock.elapsed();
        if !self.motion_limiter.allows(now, cell, pixel) {
            return false;
        }
        let event = crate::mouse::program_motion(
            self.held_button,
            cell.0,
            cell.1,
            self.mouse_mods(),
            pixel,
        );
        self.send_mouse_event(pane, &event)
    }
}
impl TerminalApp {
    /// The wheel, sent to the program that asked for the mouse.
    ///
    /// A **notch** is one report, and the sign says which way: positive is
    /// towards older output, which is the wheel pushed away, and that is xterm's
    /// button 4.
    pub(crate) fn wheel_to_program(&mut self, notches: f32) -> bool {
        if notches == 0.0 {
            return false;
        }
        let Some(at) = self.cursor else {
            return false;
        };
        if self.pointer_route(at) != crate::mouse::Route::Program {
            return false;
        }
        let size = self.size_now();
        let Some((pane, row, col, _)) = self.pointer_target(size, at.0, at.1) else {
            return false;
        };
        let button = if notches > 0.0 {
            emuterra_termcore::MouseButton::WheelUp
        } else {
            emuterra_termcore::MouseButton::WheelDown
        };
        let count = notches.abs().round().max(1.0) as usize;
        let mut sent = false;
        for _ in 0..count {
            let event = crate::mouse::program_wheel(
                button,
                u32::from(col) + 1,
                u32::from(row) + 1,
                self.mouse_mods(),
            );
            sent |= self.send_mouse_event(pane, &event);
        }
        sent
    }

    /// The wheel, sent as the cursor keys to a program on the alternate screen.
    ///
    /// The alternate scroll wheel is xterm's mode `1007`: a program that owns
    /// the alternate screen and did **not** ask for the mouse gets the wheel as
    /// cursor keys, so `less` scrolls and `vim` moves.
    ///
    /// Two switches, and they are not the same thing: the setting
    /// (`terminal.alt_scroll`) is the **policy** and the program's mode `1007`
    /// is its **request**. Either one turns it on, because a program that asked
    /// for the alternate scroll knows what it is doing with the cursor keys.
    pub(crate) fn wheel_to_alt_scroll(&mut self, lines: i32) -> bool {
        if lines == 0 {
            return false;
        }
        let Some(pane) = self.active_pane_index() else {
            return false;
        };
        let modes = *self.panes[pane].session.terminal().grid().modes();
        if !modes.alt_screen {
            return false;
        }
        if !(self.mouse.alt_scroll || modes.alt_scroll) {
            return false;
        }
        let keys = crate::mouse::alt_scroll_keys(lines, modes.cursor_keys);
        if keys.is_empty() {
            return false;
        }
        self.write_bytes_to_pane(pane, &keys)
    }

    /// Sends one mouse event to a pane, if the program asked for it.
    ///
    /// The **bytes** are the terminal's own encoder's
    /// ([`emuterra_termcore::encode_mouse`]) and the window does not touch
    /// them: what a report looks like is the terminal's business, and a second
    /// implementation of the arithmetic here is how two programs disagree
    /// about the protocol.
    pub(crate) fn send_mouse_event(
        &mut self,
        pane: usize,
        event: &emuterra_termcore::MouseEvent,
    ) -> bool {
        let Some(p) = self.panes.get(pane) else {
            return false;
        };
        let modes = *p.session.terminal().grid().modes();
        let Some(bytes) = emuterra_termcore::encode_mouse(event, &modes) else {
            return false;
        };
        self.write_bytes_to_pane(pane, &bytes)
    }

    /// Writes bytes to a pane, as a keyboard would.
    ///
    /// Whether the write **succeeded**: a pane that is gone, or a session that
    /// has ended, is a fact the caller needs — "the program was told" and "the
    /// program could not be told" are different answers.
    pub(crate) fn write_bytes_to_pane(&mut self, pane: usize, bytes: &[u8]) -> bool {
        let Some(p) = self.panes.get_mut(pane) else {
            return false;
        };
        p.session.write_input(bytes).is_ok()
    }

    /// Clears the pressed look, wherever the button was released.
    ///
    /// A separate function and not a line in the handler for the reason winit's shape
    /// forces: a release is not paired with a position, so "clear it" is the only
    /// thing that can be said — and saying it in a function is what lets a test prove
    /// that a release **anywhere** clears the look.
    ///
    /// ## It also ends a splitter drag, and that is where the width is written
    ///
    /// One write, **on the release** and never per step: a file write per mouse event is a
    /// disk write per mouse event, and the width survives the window closing without any of
    /// them. The value is [`Self::chrome`]'s own width, already clamped by
    /// [`crate::splitter::splitter_drag`], so what lands in the file is exactly what is on
    /// the screen — and it goes through [`Self::persist`], the CLI's own
    /// `Settings::update`.
    ///
    /// The width is written **before** `pressed` is cleared, so a drag that was never moved
    /// writes the width it started at: a person who pressed the edge and let go has said
    /// where the edge is, and the file should agree with the screen.
    pub fn on_button_released(&mut self) -> bool {
        self.sftp_column_drag_end();
        self.files_column_drag_end();
        self.files_layout_drag_end();
        // The **tunnels panel**'s row drag ends with the button: the
        // row is moved to the row the pointer was over. It is asked here,
        // beside the **selection**'s drag, because a drag that outlived the
        // button would follow the pointer across the window with nothing
        // held.
        self.tunnel_drag_release();
        // A **tree row** that was carried is dropped now; a folder that was only
        // pressed opens or closes.
        let dropped = self.tree_drag_release();
        // The **drag** is over. The selection stays — it is what the drag
        // made, and the person is going to copy it.
        //
        // The drag that **made** a selection is remembered before it is
        // cleared, because `terminal.copy_on_select` copies the selection
        // **as the drag ends** — and a drag that made nothing (a click) has
        // no selection to copy.
        let was_a_drag = self.selection_drag.take().is_some();
        if let Some(_start) = self.macro_press.take() {
            if let Some((x, y)) = self.cursor {
                let size = self.size_now();
                if let Some((_, row, col, _)) = self.pointer_target(size, x, y) {
                    if let Some(recorder) = self.macro_recorder.as_mut() {
                        recorder.end_drag_at(u32::from(row), u32::from(col));
                    }
                }
            }
        }
        let was = self.drag_from.take().is_some();
        // Was the drag a **divider's**? The programs are resized **once**, when
        // the button is released: the divider moves under the pointer, and the
        // resize follows the release.
        let was_a_divider = self.drag_split.take().is_some();
        // The press's ratio is the drag's origin and lives exactly as long as the
        // gesture: the next press records its own.
        self.drag_start_ratio = None;
        // A **held** tab-strip arrow stops on any release, wherever the pointer is:
        // a release carries no position, so "this was the arrow" cannot be asked, and
        // an arrow that kept repeating after the button came up is the one failure
        // this flag must not have.
        self.tab_scroll_hold = None;
        self.tile_page_hold = None;
        if was {
            // The drag works in **drawn** pixels and `ui.sidebar_width` is the setting, so
            // the write is divided by the chrome's own scale: at a 2× interface a 600 px
            // sidebar is the setting 300, and the file must hold the number a person
            // typed, not twice it.
            let width = (self.chrome.sidebar_width / self.chrome.scale)
                .round()
                .max(0.0) as i64;
            self.persist("ui.sidebar_width", &width.to_string());
        }
        if was_a_divider {
            // The pane's new size is the one the **release** gives it, and the
            // programs are told now — once, and not on every step of the drag.
            let size = self.size_now();
            if size != (0, 0) {
                self.apply_size(size);
            }
        }
        // The **primary selection** (X11, and Wayland where the compositor has
        // the protocol): whatever text the person selected is what a middle
        // click in another program pastes — the convention of every Linux
        // terminal. Failures are silent: the clipboard proper is the contract.
        if self.selection().is_some() {
            self.publish_primary_selection();
        }
        // A double or triple click makes a selection as well, and it is
        // copied as the press made it: the text on the clipboard is the text
        // that is highlighted, whichever gesture highlighted it.
        let by_click = std::mem::take(&mut self.selection_by_click);
        if (was_a_drag || by_click) && self.copy_config.on_select && self.selection().is_some() {
            // The **same** function the menu's *Copy* row and the copy chord
            // call, so a copy as the drag ends is the same copy — the same
            // limit, the same confirmation and the same sentence.
            self.copy_to_clipboard();
        }
        self.pressed.take().is_some() || dropped
    }
}
impl TerminalApp {
    /// A **middle-button release** over a tab closes it.
    ///
    /// ## Why the release and not the press
    ///
    /// The release is where "this was a click on a tab" can be answered without
    /// contradicting what the press already did, and it is what every tabbed interface
    /// does.
    ///
    /// ## Over the tab, not over its cross
    ///
    /// The whole tab is the target, so the gesture does not require aiming at a 20 px
    /// cross. A cross that has to be hit twice — once to press it, once to release it —
    /// is not a target.
    pub fn on_middle_released(&mut self) -> bool {
        let Some((x, y)) = self.cursor else {
            self.middle_press_on_terminal = false;
            return false;
        };
        let pressed_on_terminal = std::mem::take(&mut self.middle_press_on_terminal);
        match self.hit_at(x, y) {
            chrome::Hit::Tab(i) => {
                self.close_tab(i);
                true
            }
            chrome::Hit::Terminal
                if pressed_on_terminal && self.pointer_target(self.size_now(), x, y).is_some() =>
            {
                self.paste_primary_selection();
                true
            }
            _ => false,
        }
    }

    /// What is at `(x, y)`, from the last frame's map.
    pub(crate) fn hit_at(&self, x: f32, y: f32) -> chrome::Hit {
        self.hits
            .as_ref()
            .map_or(chrome::Hit::Nothing, |map| map.hit_test(x, y))
    }

    /// Answers a click at `(x, y)` in physical pixels.
    ///
    /// **The point is hit-tested against the frame's own map**, so "what is at this
    /// pixel" has exactly one answer in the program — the same one the painter used.
    /// A second implementation here is how a button ends up drawn at `x` and
    /// clickable at `x + 4`, which is a window where clicking does nothing and no
    /// screenshot reveals it.
    ///
    /// The result is *reported*, not acted on: opening a session needs a connection,
    /// a key and a profile, and this library must not depend on the config parser
    /// (`emuterra-ui/Cargo.toml`). So a caller installs a handler with
    /// [`TerminalApp::on_click`] and decides what a row means.
    pub fn click_at(&mut self, x: f32, y: f32) -> chrome::Hit {
        // **The zoom's target follows this click**. It is recorded here, before the panel
        // takes the click, because a click on a dialog is an interface click wherever the
        // dialog is drawn (`note_click_target` asks the panel first).
        self.note_click_target((x, y));
        // An **open list** owns the pointer while it is open: a click on an
        // option chooses it and a click anywhere else closes the list. It is
        // the first line, because a click that lands on the panel under the
        // list would press the panel's control instead.
        if self.panel_select_popup_click(x, y) {
            return chrome::Hit::Nothing;
        }
        // A panel over the window is **modal for the pointer too**, and this is the first
        // line because it is the whole rule: a click dismisses it and nothing else
        // happens.
        //
        // ## Why the click does not fall through to the button behind
        //
        // Because the panel is drawn over the grid and the chrome behind it is **not**
        // inert otherwise — a click on `Exit` would close the window behind a panel that
        // is asking the reader a question, and a click on a tree row would open a
        // session while the panel still owns the keyboard. A panel that is modal for the
        // keyboard and not for the mouse is two different answers to "what is this
        // window doing", and the second one is wrong.
        //
        // `Hit::Nothing` is the honest answer: the click was spent on the panel, so no
        // control was pressed, and a caller that reports a hit here would be reporting
        // one the click did not cause.
        //
        // **Except on one of its own controls.** A click is the other way a person
        // answers a dialog — the mouse is the fast way to reach "Connect" when the
        // panel opened with the keyboard on the password field — and a panel that
        // dismissed itself instead would be a dialog a mouse cannot fill in. The check is
        // against **the frame's own hit map**, for the reason the rest of this function
        // gives: a button drawn at `x` and clicked at `x + 4` is a window where clicking
        // does nothing and no screenshot reveals it.
        //
        // ## The panel traps the **pointer** too
        //
        // A click on one of the panel's own controls is answered by that
        // control; a click that lands on **nothing** of the panel's is spent on
        // the panel and does not reach the chrome behind it. What a click that
        // missed the panel does is the panel's own rule —
        // [`crate::modal::Modal::closes_on_outside_click`] — and it is asked of
        // the panel rather than decided here, because "is this panel still
        // asking?" is a fact about the panel and not about the pointer.
        if let Some(h) = self.click_form_page(x, y) {
            return h;
        }
        if let Some(h) = self.click_sheet(x, y) {
            return h;
        }
        // The **Files page**'s column headers: a click on one **sorts** that
        // pane, and the same column again reverses the order.
        //
        // The header row is a band of the **layout** and not a target of the
        // hit map: the map has a target for every row and for the path field,
        // and the header row is the one band of the page that answers a
        // click of its own. It is asked **after** the panels, because a panel
        // over the page is the thing the person is looking at.
        if self.files_page_is_shown() && self.files_click_column_header(x, y) {
            return chrome::Hit::Nothing;
        }
        let hit = self
            .hits
            .as_ref()
            .map_or(chrome::Hit::Nothing, |map| map.hit_test(x, y));
        if let Some(h) = self.click_colour_sheet(x, y) {
            return h;
        }
        // An open floating list of the sidebar browser is modal for the
        // pointer, like a select's.
        if self.sftp_float_click(x, y) {
            return chrome::Hit::Nothing;
        }
        // An open select is modal for the pointer: the click is its own.
        if self.settings_page_is_shown() && self.select_popup_click(x, y) {
            return chrome::Hit::Nothing;
        }
        // **A click inside the page answers both questions**, and it does it here —
        // once, for every page target — instead of once per arm below.
        //
        // The two questions are not the same one:
        //
        // - **`self.focus`** — *does the page have the keyboard at all?* The window's
        //   answer, and the one [`Self::press`] gates on. `Esc` from the categories
        //   gives it back to the terminal while the page stays shown, so a person can
        //   have the page in front of them and their shell on the keyboard.
        // - **`SettingsPage::focus`** (`PageFocus`) — *where inside the page is it?*
        //   The page's answer, and the one the painter draws the focus ring from.
        //
        // The click arms below answer the second.
        if hit_takes_the_page_keyboard(hit) {
            self.focus = Focus::Settings;
        }
        // The **browser's keyboard** follows a click: a click on one of its
        // rows or on its empty space keeps it (the row arm gives it), and any
        // other click in the window takes it away. Without this a person who
        // clicked the terminal would still send `Backspace` to the file list.
        if !matches!(
            hit,
            chrome::Hit::SftpRow(_)
                | chrome::Hit::SftpEmpty
                | chrome::Hit::SftpPath
                | chrome::Hit::SftpTool(_)
                | chrome::Hit::SftpPathArrow
                | chrome::Hit::SftpHeader(_)
                | chrome::Hit::SftpColumnEdge(_)
                | chrome::Hit::StateButton(..)
        ) {
            self.sftp_focus = false;
            self.sftp_path_focus = false;
        }
        // The label is computed **before** the handler is borrowed: the handler is
        // a `&mut` borrow of one field and the label reads another, and asking for
        // both at once is a borrow the compiler is right to refuse.
        let label = self.session_label(hit);

        // A click on a **session** row opens it, and a click on a **tab** switches to
        // it. A folder row does neither — there is nothing to open and the folder
        // does not collapse, which is the honest state of a feature that is not built.
        if let chrome::Hit::TreeTag(row, tag) = hit {
            if let Some(tag) = self
                .tree
                .get(row)
                .and_then(|row| row.tags.get(tag))
                .cloned()
            {
                self.filter_by_tag(&tag);
            }
            return hit;
        }
        // The search's *Connect to …* row opens on a **single** click: it is a button
        // that says what it does, and no double click is needed to mean it.
        if let chrome::Hit::TreeRow(i) = hit {
            if self.is_connect_offer(i) {
                if let Some(name) = label.clone() {
                    self.connect_from_search(&name);
                }
                return hit;
            }
        }
        let row_is_session = match hit {
            chrome::Hit::TreeRow(i) => matches!(
                self.tree.get(i).map(|r| r.kind),
                Some(chrome::RowKind::Session)
            ),
            _ => false,
        };
        // A click on a row **selects** it, and that is the whole of a single click.
        //
        // Before the arms below, because the two of them act on the same row and the
        // selection has to be recorded whichever one runs — a folder collapses *and* is
        // selected, and `toggle_folder` re-derives the selection by label.
        if let chrome::Hit::TreeRow(i) = hit {
            self.select_row(i);
            // The press may become a **drag** of the row (a bookmark or a folder
            // carried to another place in the tree); it is one only when the
            // pointer travels. A press that is not on a row ends any drag.
            self.tree_drag_arm(i, (x, y));
        } else {
            self.tree_drag = None;
        }
        // The handler used to be told only *what* was clicked and left to work
        // out *how*, which meant every handler reimplemented this and
        // `context_menu`'s "Select Word — double click" could never fire.
        //
        // **The pair is consumed**: Windows' `WM_LBUTTONDBLCLK` does not arrive
        // as a second click — the second press *is* the double click — so a
        // third press starts a new one. Without this, three quick clicks open
        // **two** sessions: the second click pairs, and the third pairs again
        // against the second.
        let clicks = self.clicks_for_hit(hit);

        if self.local_shell_choice_open
            && !matches!(hit, chrome::Hit::ShellChoice | chrome::Hit::ShellOption(_))
        {
            self.local_shell_choice_open = false;
        }

        let arm = self
            .click_tree(hit, x, clicks, row_is_session, &label)
            .then(|| self.click_tabs(hit))
            .then(|| self.click_settings_page(hit, x))
            .then(|| self.click_side_chrome(hit, clicks))
            .then(|| self.click_home(hit))
            .then(|| self.click_sidebar_panels(hit))
            .then(|| self.click_status(hit))
            .then(|| self.click_terminal_overlays(hit, x))
            .then(|| self.click_files_page(hit, x, clicks))
            .then(|| self.click_other_pages(hit, x, clicks))
            .then(|| self.click_sftp(hit, x, clicks))
            .then(|| self.click_bars_and_terminal(hit, x, y));
        match arm {
            Arm::Return(hit) => return hit,
            Arm::Skip if self.focus != Focus::Terminal => self.focus_terminal(),
            _ => {}
        }

        if let Some(handler) = &mut self.on_click {
            handler(hit, label, clicks);
        }
        hit
    }

    /// The form page's own targets: a click that misses them belongs to the chrome behind the page.
    fn click_form_page(&mut self, x: f32, y: f32) -> Option<chrome::Hit> {
        // The **form page**: its own targets, and the rule the other pages
        // follow — **a click that misses them belongs to the chrome behind the
        // page**.
        //
        // A page is **content**, drawn in the band: it is not a sheet over the
        // window, and it does not trap the pointer.
        if self.panel_container == PanelContainer::Page {
            let hit = self.hit_at(x, y);
            match hit {
                chrome::Hit::FormButton(ordinal) => {
                    self.panel_button_click(ordinal);
                    return Some(chrome::Hit::FormButton(ordinal));
                }
                chrome::Hit::FormSelect { row } => {
                    self.panel_select_open_click(row);
                    return Some(chrome::Hit::FormSelect { row });
                }
                chrome::Hit::FormListItem { row, index } => {
                    self.panel_list_item_click(row, index, hit);
                    return Some(chrome::Hit::FormListItem { row, index });
                }
                chrome::Hit::FormRow(row) => {
                    self.panel_row_click(row, x);
                    self.modal_field_pointer_press(row, x);
                    return Some(chrome::Hit::FormRow(row));
                }
                // The page's **scrollbar's thumb**: a press on it puts its
                // centre under the pointer — the same gesture the Settings
                // page's own bar answers — and the motion that follows is
                // [`Self::drag_form_page_thumb_to`], gated on the button being
                // held.
                chrome::Hit::FormScrollThumb => {
                    self.drag_form_page_thumb_to(self.cursor);
                    return Some(chrome::Hit::FormScrollThumb);
                }
                _ => {}
            }
        }
        None
    }

    /// A sheet traps the pointer: its controls answer, and a click that misses them is spent on it.
    fn click_sheet(&mut self, x: f32, y: f32) -> Option<chrome::Hit> {
        // A **sheet** traps the pointer — and a **page** does not, so the
        // sheet's own block is the sheet's alone.
        if self.modal.is_some() && self.panel_container == PanelContainer::Sheet {
            // A table dialog's header separator answers through the hit map
            // (drag on press, fit on a double click).
            let hit = self.hit_at(x, y);
            if matches!(hit, chrome::Hit::ModalColumnSeparator { .. }) {
                return Some(self.sheet_hit_press(hit, x, y));
            }
            // The in-window sheet's own edge grips are a drag handle.
            if self.start_modal_resize((x, y)) {
                return Some(chrome::Hit::ModalTitleBar);
            }
            return Some(self.sheet_hit_press(hit, x, y));
        }
        None
    }

    /// What a press on `hit` does to the open sheet — the one answer the
    /// in-window sheet and a dialog window share.
    pub(crate) fn sheet_hit_press(&mut self, hit: chrome::Hit, x: f32, y: f32) -> chrome::Hit {
        match hit {
            // The **title bar** is the drag handle: pressing it takes hold of
            // the panel and moves nothing by itself, which is why the answer is
            // the bar and not a row.
            chrome::Hit::ModalTitleBar => {
                self.start_modal_drag((x, y));
                chrome::Hit::ModalTitleBar
            }
            // The **close control** is `Esc`'s path, through the **same**
            // dispatcher: `finish_modal(Cancelled)` queues the refusal for a
            // panel that is a prompt and closes the rest, exactly as the
            // keyboard's way out does. Two ways out that answered a waiting
            // worker differently would be two dialogs in one.
            chrome::Hit::ModalClose => {
                self.finish_modal(crate::modal::ModalResult::Cancelled);
                chrome::Hit::ModalClose
            }
            chrome::Hit::ModalHelpToggle => {
                self.toggle_popup_help();
                chrome::Hit::ModalHelpToggle
            }
            chrome::Hit::ModalButton(ordinal) => {
                self.panel_button_click(ordinal);
                chrome::Hit::ModalButton(ordinal)
            }
            // The **control** of a `Select` row: it opens the shared list —
            // the same list every select in the window opens.
            chrome::Hit::ModalSelect { row } => {
                self.panel_select_open_click(row);
                chrome::Hit::ModalSelect { row }
            }
            // An **item** of a `List` row: a click selects it, and a **second**
            // click on the chosen item activates it. The double-click reader is
            // the **window's** — `ui.double_click_ms` — because "were these two
            // clicks fast enough" is a fact about the window's input and not
            // about the panel.
            chrome::Hit::ModalListItem { row, index } => {
                self.panel_list_item_click(row, index, hit);
                chrome::Hit::ModalListItem { row, index }
            }
            // The **thumb** of a list's scrollbar: a press on it puts its
            // centre under the pointer, and the motion that follows scrolls
            // the list.
            chrome::Hit::ModalListScroll { row } => {
                self.drag_modal_list_thumb_to(row, self.cursor);
                chrome::Hit::ModalListScroll { row }
            }
            // A **focusable row**: the click focuses it, and a `Choice`
            // toggles and an `Input` gets the caret where the pointer is. The
            // **sheet's tab**: a click on a tab shows that tab, the same as
            // the chord does and for the same reason — the pointer and the
            // keyboard are two doors to one answer.
            chrome::Hit::SheetTab(index) => {
                self.sheet_show_tab(index);
                chrome::Hit::SheetTab(index)
            }
            // The sheet strip's **arrows**: the pointer's door to the
            // previous/next part — the sheet's own cycle rule, the same one
            // the chord uses, wrapping at the ends. A mark the window draws
            // and nobody can press is a mark that only looks like a
            // control.
            chrome::Hit::SheetPrev => {
                self.sheet_move_tab(-1);
                chrome::Hit::SheetPrev
            }
            chrome::Hit::SheetNext => {
                self.sheet_move_tab(1);
                chrome::Hit::SheetNext
            }
            chrome::Hit::ModalRow(row) => {
                self.panel_row_click(row, x);
                self.modal_field_pointer_press(row, x);
                chrome::Hit::ModalRow(row)
            }
            chrome::Hit::ModalColumnSeparator { column, .. } => {
                if matches!(self.clicks_for_hit(hit), Clicks::Double) {
                    self.fit_table_column(column);
                } else {
                    self.start_column_resize(column, x);
                }
                hit
            }
            chrome::Hit::ModalTagFilter(row, tag) => {
                let tag_value = self
                    .modal
                    .as_ref()
                    .and_then(|modal| modal.rows.get(row))
                    .and_then(|row| match row {
                        crate::modal::ModalRow::Tags { tags, .. } => tags.get(tag),
                        _ => None,
                    })
                    .cloned();
                if let Some(tag) = tag_value {
                    self.filter_by_tag(&tag);
                }
                chrome::Hit::ModalTagFilter(row, tag)
            }
            chrome::Hit::ModalTagRemove(row, tag) => {
                if let Some(crate::modal::ModalRow::Tags { tags, .. }) = self
                    .modal
                    .as_mut()
                    .and_then(|modal| modal.rows.get_mut(row))
                {
                    if tag < tags.len() {
                        tags.remove(tag);
                    }
                }
                self.sync_sheet_value(row, crate::app::SheetChange::Text);
                chrome::Hit::ModalTagRemove(row, tag)
            }
            _ => {
                // The click missed the panel's controls. An `Info` panel
                // closes; a panel that is **asking** something stays open,
                // because the question is still asked.
                if self
                    .modal
                    .as_ref()
                    .is_some_and(crate::modal::Modal::closes_on_outside_click)
                {
                    self.close_modal();
                }
                chrome::Hit::Nothing
            }
        }
    }

    /// The colour sheet is the settings page's topmost popup and modal for the pointer.
    fn click_colour_sheet(&mut self, x: f32, y: f32) -> Option<chrome::Hit> {
        // The **colour sheet** (settings-input plan **T4**) is the page's
        // topmost popup and it is modal for the pointer too: a click inside it
        // is the sheet's own, and a click outside it closes it — writing
        // nothing, the *Cancel* door. It is asked before the select's list,
        // because the sheet is above it.
        if self.settings_page_is_shown() && self.settings_page.colour.is_some() {
            let layout = self.settings_page_layout();
            let hit = self.hit_at(x, y);
            let inside = layout
                .colour
                .as_ref()
                .is_some_and(|sheet| sheet.contains(x, y));
            if inside {
                match hit {
                    chrome::Hit::PageColourHue | chrome::Hit::PageColourSquare => {
                        self.drag_colour_to((x, y));
                    }
                    chrome::Hit::PageColourHex => {
                        self.focus_colour_hex(x);
                    }
                    chrome::Hit::PageColourButton(button) => {
                        self.press_colour_button(button);
                    }
                    _ => {}
                }
                return Some(hit);
            }
            // Outside the sheet: it closes and the click is spent, the select's
            // own rule for a list that is open.
            self.close_colour_sheet();
            return Some(chrome::Hit::Nothing);
        }
        None
    }

    /// The session tree's filter box, dots and rows.
    fn click_tree(
        &mut self,
        hit: chrome::Hit,
        x: f32,
        clicks: Clicks,
        row_is_session: bool,
        label: &Option<String>,
    ) -> Arm {
        match hit {
            // The **sidebar's filter box**: the caret goes where the pointer
            // is, and a double click selects the word under it — the same
            // gesture every other field in the window keeps. Before this the
            // box had no target at all, and a click in it fell through to the
            // tree under it.
            chrome::Hit::SidebarFilter => {
                let Some(caret) = self.sidebar_filter_caret_at(x) else {
                    return Arm::Return(chrome::Hit::SidebarFilter);
                };
                let count = self.filter_pointer_click.count(
                    (),
                    x,
                    Instant::now(),
                    self.double_click_window(),
                );
                let press = crate::field::press(&mut self.filter, caret, count);
                self.filter_pointer_anchor = match press {
                    crate::field::Press::Caret(at) => Some(at),
                    _ => None,
                };
                // The filter takes the keyboard: it is a **field**, and a field
                // without the keyboard is a box a person cannot type into.
                if self.focus == Focus::Search {
                    self.close_search_state();
                }
                self.filter_open = true;
                self.focus = Focus::Filter;
            }
            // The **live dot** of a session that is open: it jumps to that
            // session's tab. It is **not** an open and **not** a double click —
            // the dot says the session is already there.
            chrome::Hit::TreeDot(i) => {
                self.activate_session_of_row(i);
            }
            // A **serial device** opens as an ordinary tab, and only on a
            // double click — the same gesture that opens a host, because the
            // sidebar is one list and one gesture.
            chrome::Hit::TreeRow(i)
                if matches!(
                    self.tree.get(i).map(|r| r.kind),
                    Some(chrome::RowKind::Serial)
                ) =>
            {
                if let (Clicks::Double, Some(label)) = (clicks, label.clone()) {
                    self.open_serial_row(&label);
                }
            }
            // **A double click opens the session, and only a double click.**
            chrome::Hit::TreeRow(_) if row_is_session => {
                if let (Clicks::Double, Some(name)) = (clicks, label.clone()) {
                    let _ = self.start_connecting(&name);
                    self.hand_keyboard_to_the_opened_session();
                }
            }
            // A folder opens and closes, which is the other half of what a tree is.
            // `is_folder` rather than "not a session", so a **local shell** row is
            // never mistaken for something to collapse.
            chrome::Hit::TreeRow(i)
                if matches!(
                    self.visible_tree().get(i).map(|r| r.kind),
                    Some(chrome::RowKind::Folder { .. })
                ) =>
            {
                // A folder that is pressed may be about to be **dragged**, so it
                // opens or closes when the button comes up and nothing was
                // dragged (`tree_drag_release`).
                if self.tree_drag.is_none() {
                    if let Some(name) = label.clone() {
                        self.toggle_folder(&name);
                    }
                }
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The tab strip, the shell choice and the tile view.
    fn click_tabs(&mut self, hit: chrome::Hit) -> Arm {
        match hit {
            chrome::Hit::Tab(i) => {
                // A **tab** index, stored as one. `select_tab` is the one door: the map
                // can only produce an index that names a tab, and the method refuses
                // one that does not rather than trusting it — a window whose tab list is
                // one shorter than its map would otherwise select a pane that is not on
                // screen. The **tab cycle** goes through the same door, so a key and a
                // click cannot show different tabs.
                self.select_tab(i);
            }
            // The cross sits **inside** the tab's own band, so both answers are true of
            // the same pixel and reordering these arms cannot fix that: `Tab(i)` does
            // not match `Hit::TabClose(i)`, they are different variants. What decides
            // the pixel is [`chrome::HitMap::hit_test`], which compares the two bands
            // and takes the smaller — and the cross's is smaller because it is a 20 px
            // target inside a tab that is at least 48 px wide.
            //
            // **The first run of `tab_close.rs` found that `hit_test` did not look at
            // the crosses at all**: they were built, drawn, and clickable in
            // appearance, and every click on one switched tabs instead. The crosses
            // had to be added to `hit_test`'s candidates; nothing else had to change.
            chrome::Hit::TabClose(i) => {
                self.close_tab(i);
            }
            chrome::Hit::NewTab => {
                self.open_selected_local_tab();
            }
            chrome::Hit::ShellChoice => {
                self.local_shell_choice_open = !self.local_shell_choice_open;
                self.request_redraw();
            }
            chrome::Hit::ShellOption(index) => {
                self.local_shell_choice_selected =
                    index.min(self.local_shell_choices.len().saturating_sub(1));
                self.local_shell_choice_open = false;
                self.request_redraw();
            }
            // The press is the first step, so a plain click moves one tab.
            chrome::Hit::TabScrollLeft => {
                self.press_tab_scroll_arrow(-1);
            }
            chrome::Hit::TabScrollRight => {
                self.press_tab_scroll_arrow(1);
            }
            // The **grid**. A click on a tile's body or header focuses that tab
            // and its pane and **stays in the grid**; a click on the checkbox
            // toggles that one tab's place in the broadcast's selection and does
            // **not** move the focus (the person is preparing the set, not asking
            // to type there); a click on the cross closes the tab through the
            // ordinary close.
            chrome::Hit::TileBody(tab) => {
                // Kept, every `Enter` typed into the tiles opened a session to the
                // selected host instead of reaching the terminals.
                self.selected_row = None;
                self.focus_tile(tab);
                if self.focus != Focus::Terminal {
                    self.focus_terminal();
                }
            }
            chrome::Hit::TileCheck(tab) => {
                self.toggle_broadcast_tab(tab);
            }
            chrome::Hit::TileClose(tab) => {
                self.close_tile(tab);
            }
            chrome::Hit::TileExit => {
                self.close_tiles();
            }
            chrome::Hit::TilePageLeft => {
                self.press_tile_page_arrow(-1);
            }
            chrome::Hit::TilePageRight => {
                self.press_tile_page_arrow(1);
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The Settings page's own targets.
    fn click_settings_page(&mut self, hit: chrome::Hit, x: f32) -> Arm {
        match hit {
            // ── the Settings page's own targets ──────────────
            //
            // The page covers the terminal band, so a click on any of them must be
            // answered here and not by the grid behind it. **Who has the keyboard** is
            // answered once, above, by `hit_takes_the_page_keyboard`;
            // these arms answer the other question — *where inside the page* — by
            // setting the `PageFocus` the painter draws the ring from.
            chrome::Hit::PageCategory(index) => {
                // The field being typed into is kept before the section changes.
                self.commit_settings_edit();
                let last = emuterra_session::sections::SECTIONS.len().saturating_sub(1);
                self.settings_page.category = index.min(last);
                self.settings_page.selected_row = None;
                self.settings_page.scroll = 0;
                self.settings_page.focus = crate::settings_page::PageFocus::Categories;
                // A click **on a section** is the list taking the keyboard: the
                // selected section wears the focus ring while the list is the
                // focused region.
                self.settings_page.nav_focused = true;
            }
            chrome::Hit::PageSearch => {
                self.settings_page.focus = crate::settings_page::PageFocus::Search;
                self.settings_page.nav_focused = false;
                self.settings_field_pointer_press(hit, x);
            }
            chrome::Hit::PageKeybindings => {
                // The panel is a modal, and a modal is a popup door: the page's
                // armed capture dies here — the two doors are side by side on
                // the Keyboard section, and the one that is **not** on screen
                // must not keep listening.
                self.settings_page.capture = None;
                self.settings_page.focus = crate::settings_page::PageFocus::Categories;
                self.open_keybindings_page();
            }
            chrome::Hit::PageHelpDisclosure => {
                // The help disclosure: one line of help
                // opens to the full sentence, and closes again.
                self.settings_page.help_expanded = !self.settings_page.help_expanded;
                self.request_redraw();
            }
            chrome::Hit::PageSearchClear => {
                self.settings_page.search.clear();
                self.settings_page.clear_hit_selection();
                self.settings_page.focus = crate::settings_page::PageFocus::Search;
                self.settings_page.nav_focused = false;
            }
            chrome::Hit::PageControl(index) => {
                // A **colour** row's value is the picker's door: the sheet
                // opens from the value as well as from the swatch, and a plain
                // edit would type a hex into a field the picker owns.
                if let Some(key) = self.settings_row_key(index) {
                    if crate::settings_page::is_colour_key(key) {
                        self.select_settings_row(index);
                        self.settings_page.focus = crate::settings_page::PageFocus::Rows;
                        self.settings_page.nav_focused = false;
                        self.open_colour_sheet(key);
                        return Arm::Return(chrome::Hit::PageControl(index));
                    }
                }
                if !self.settings_field_pointer_press(hit, x) {
                    self.select_settings_row(index);
                    self.settings_page.focus = crate::settings_page::PageFocus::Rows;
                    self.settings_page.nav_focused = false;
                    self.activate_settings_row(crate::settings_page::PageWidget::Field);
                }
            }
            chrome::Hit::PageColourChip(index) => {
                // The **swatch** is the picker's second door: the chip is a
                // target of its own, and it opens the same sheet the value
                // opens.
                if let Some(key) = self.settings_row_key(index) {
                    self.select_settings_row(index);
                    self.settings_page.focus = crate::settings_page::PageFocus::Rows;
                    self.settings_page.nav_focused = false;
                    self.open_colour_sheet(key);
                }
            }
            chrome::Hit::PageRow(index) => {
                self.select_settings_row(index);
                self.settings_page.focus = crate::settings_page::PageFocus::Rows;
                self.settings_page.nav_focused = false;
            }
            chrome::Hit::PageReset(index) => {
                self.select_settings_row(index);
                let settings = self.settings.clone();
                if let Some(row) = self.settings_page.row_at(&settings, index) {
                    self.settings_page.reset_row(row.key, &row.current);
                }
            }
            chrome::Hit::PageHit(index) => {
                // A click on a hit row is a click in the
                // **search's region** — the plate is only drawn while the search
                // has the focus, so the click takes the keyboard there (the plate
                // stays) and then jumps. The index is the hit's place in the
                // **whole** list, the same one the selection names.
                self.settings_page.focus = crate::settings_page::PageFocus::Search;
                let hits = self.settings_page.hits();
                if let Some(key) = hits.get(index).map(|hit| hit.key) {
                    self.open_settings_hit(key);
                }
            }
            chrome::Hit::PageScrollUp => {
                self.settings_page.scroll = self.settings_page.scroll.saturating_sub(1);
            }
            chrome::Hit::PageScrollDown => {
                let layout = self.settings_page_layout();
                self.settings_page.scroll = self
                    .settings_page
                    .scroll
                    .saturating_add(1)
                    .min(layout.max_scroll);
            }
            chrome::Hit::PageScroll => {
                // The rail's own click is a **page** step, the same gesture the
                // window's scrollbar answers: the track moves by what it shows.
                let layout = self.settings_page_layout();
                let step = layout.visible_rows.max(1);
                self.settings_page.scroll =
                    (self.settings_page.scroll + step).min(layout.max_scroll);
            }
            chrome::Hit::PageScrollThumb => {
                // The thumb is **draggable**. A press on it puts
                // its centre under the pointer — the same gesture the window's own
                // bar answers — and the motion that follows is
                // [`Self::drag_settings_thumb_to`], gated on the button being held.
                self.drag_settings_thumb_to(self.cursor);
            }
            chrome::Hit::SettingsButton(button) => {
                self.press_settings_button(button);
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The side-tab strip and its splitter.
    fn click_side_chrome(&mut self, hit: chrome::Hit, clicks: Clicks) -> Arm {
        match hit {
            // A click on a side tab opens it. The sidebar then shows either the tree or that tab's
            // empty state — `paint_sidebar` asks `side_tab_empty_state`, so there is one place that
            // knows what a tab contains.
            //
            // It is a single click and not a double click because there is nothing else a second
            // click on a side tab could mean, and the tab it opens is already open — so the gesture
            // is unambiguous.
            //
            // `if self.side_tab == t` and not "the first click": the first click on a
            // closed tab must switch to it, and the second collapses. Collapsing on the
            // switch would make the strip impossible to use, which is the mistake a
            // one-armed reading of this line makes.
            chrome::Hit::SideTab(t) => {
                // A **collapsed** sidebar comes back with the click the strip
                // names: *"sidebar collapsed — click its side tab, or
                // Ctrl+Shift+S, to bring it back"*. The click brought it back
                // only for the tab that was **already open** — a click on
                // another tab switched a panel that is not on the screen, and
                // the person saw nothing happen. So a collapsed sidebar opens
                // on **every** side tab, and the tab the person clicked is
                // the one that opens.
                if self.chrome.sidebar_collapsed {
                    self.toggle_sidebar();
                    if self.side_tab != t {
                        self.activate_side_tab(t);
                    }
                } else {
                    self.activate_side_tab(t);
                }
                // The same rule the catch-all below applies to "anything else": a person
                // who clicked the strip has asked for the strip. It is spelled out here
                // because this arm **matches before** the catch-all, so leaving it out
                // would make a side tab the one click in the window that leaves the
                // keyboard in a field.
                if self.focus != Focus::Terminal {
                    self.focus_terminal();
                }
                // A side tab that **has a panel** (Tools, Macros) puts the ring on
                // the strip, so `Down` or `Tab` goes into the panel (click the tab, press `Down`). The tabs without one keep the
                // keyboard in the terminal, as they always did.
                if Self::side_panel_of(t).is_some() && self.side_tab == t {
                    self.focus = Focus::SideTabs;
                    self.tab_cursor = None;
                    self.side_tab_cursor =
                        chrome::SIDE_TABS.iter().position(|s| *s == t).unwrap_or(0);
                    self.note = tr!("status.keyboard-side-tabs").to_string();
                }
            }
            // A **double click** on the splitter collapses the sidebar and brings it back.
            // A single click is a press, which the drag already claimed, and a click that
            // landed here at all means the drag moved no further than the 6 px hit zone —
            // so treating it as a collapse would collapse the sidebar on every attempt to
            // grab the edge.
            chrome::Hit::Splitter if clicks == Clicks::Double => {
                self.toggle_sidebar();
            }
            // The collapsed sidebar's **handle** brings it back with one click
            // (Files redesign, part 8).
            chrome::Hit::Splitter if self.chrome.sidebar_collapsed => {
                self.toggle_sidebar();
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The Home tab's content.
    fn click_home(&mut self, hit: chrome::Hit) -> Arm {
        match hit {
            // The Home page's start button. The **same** action as the toolbar's
            // `Session` button.
            chrome::Hit::HomeStart => {
                self.run_chrome_action(chrome::ChromeSource::Toolbar, HOME_START_ACTION);
            }
            chrome::Hit::HomeNewSession => {
                self.open_connect_dialog();
            }
            chrome::Hit::HomeQuickConnect => {
                self.focus_sidebar_search();
            }
            // The Home page's **Show hosts** action: the sidebar opens and
            // the host filter takes the keyboard.
            chrome::Hit::HomeShowHosts => {
                self.show_hosts();
            }
            chrome::Hit::HomeRecent(i) => {
                if let Some(name) = self
                    .recent_connections
                    .get(i)
                    .map(|item| item.label.clone())
                {
                    match self.target_for(&name) {
                        Ok(target) => {
                            let _ = self.start_connecting_target(target);
                        }
                        Err(reason) => self.note = reason,
                    }
                }
            }
            chrome::Hit::HomeRecentClear => self.clear_recent_connections(),
            // A **first-run step** on the Home page. The step names the panel
            // it opens and the window opens it — so the step is a way in and
            // not advice.
            chrome::Hit::HomeStep(i) => {
                if self.open_onboarding_step(i) {
                    self.finish_onboarding_step(i);
                }
            }
            chrome::Hit::HomeStepDone(i) | chrome::Hit::HomeStepSkip(i) => {
                self.finish_onboarding_step(i);
            }
            // Hide the optional guide on future starts.
            chrome::Hit::HomeSkip => {
                self.finish_onboarding();
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The sidebar's empty state, the tunnels panel and the macros panel.
    fn click_sidebar_panels(&mut self, hit: chrome::Hit) -> Arm {
        match hit {
            // The **action** of the sidebar's empty state — the import checklist,
            // which is the one thing that fills an empty sidebar.
            chrome::Hit::SidebarEmpty => {
                // A damaged `bookmarks.toml` has its own action: *Restore from backup*.
                if self.bookmarks_damage.is_some() {
                    self.restore_bookmarks_from_backup();
                } else {
                    self.open_import_checklist();
                }
            }
            chrome::Hit::SidebarEmptyNew => {
                self.open_connect_dialog_for(None);
            }
            // The **tunnels panel**. A row is **read** — it is selected, so
            // the panel knows which tunnel the person is looking at — and the
            // row's **action** starts or stops it. The two are different
            // things and they are different targets.
            chrome::Hit::TunnelRow(i) => {
                self.tunnel_panel.select(i);
                // The click on a row gives the panel the keyboard:
                // `Enter`, `F2`, `Delete` and `Shift+F10` act on the row ringed.
                self.panel_take_keyboard_at_row(SidePanel::Tunnels, i);
                // The **drag** of the row starts here: the press starts
                // it and decides nothing — the row moves when the button comes
                // up.
                self.tunnel_drag_start(i);
            }
            chrome::Hit::TunnelAction(i, action) => {
                self.tunnel_action(i, action);
            }
            // The panel's empty state's action — *Add a tunnel…*. The **form**
            // is the tunnels actions' own: the kind, the name, the host it
            // rides, the bind and the ports.
            chrome::Hit::TunnelAdd => {
                self.open_tunnel_form();
            }
            // The **macros panel**. A row is **selected** — it is read, so
            // the panel knows which macro *Play* and *Delete* work on — and
            // the four **actions** are pressed. The two are different things
            // and they are different targets.
            chrome::Hit::MacroRow(i) => {
                self.select_macro(i);
                self.panel_take_keyboard_at_row(SidePanel::Macros, i);
            }
            chrome::Hit::MacroAction(action) => {
                self.macro_action(action);
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The status strip's side cells.
    fn click_status(&mut self, hit: chrome::Hit) -> Arm {
        match hit {
            // The status strip's tunnel count opens the panel it counts. A
            // collapsed sidebar is brought back first: a panel that opened into
            // zero width would be a click that showed nothing.
            // The `● REC` cell stops the recording it names.
            chrome::Hit::StatusRecording => {
                self.stop_recording();
            }
            chrome::Hit::StatusTunnels => {
                if self.chrome.sidebar_collapsed {
                    self.toggle_sidebar();
                }
                self.open_tunnels_panel();
            }
            // The strip's `Details` cell opens the **whole** text of the notes
            // the strip has said.
            chrome::Hit::StatusDetails => {
                self.open_status_details();
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The terminal's pill, search bar and scrollbar.
    fn click_terminal_overlays(&mut self, hit: chrome::Hit, x: f32) -> Arm {
        match hit {
            // The *↓ N new lines* pill. Through [`ChromeAction::JumpToBottom`]'s one
            // implementation rather than a second `scroll_to_bottom` call, so "the pill"
            // and "`Shift+End`" cannot become two different ways of going home.
            chrome::Hit::JumpToBottom => {
                self.run_jump_to_bottom();
            }
            // The search bar's two switches: each is a target of its own because
            // each answers a different question, and a click must not be able to
            // change both.
            chrome::Hit::SearchRegex => {
                self.toggle_search_regex();
            }
            chrome::Hit::SearchCase => {
                self.toggle_search_case();
            }
            // The strip's **three buttons**: each is the pointer's door onto the
            // key that does the same thing, and each goes through the **same**
            // application method the key goes through — so the button and the chord
            // cannot become two ways of walking the matches.
            chrome::Hit::SearchPrev => {
                self.advance_search(false);
            }
            chrome::Hit::SearchNext => {
                self.run_search();
            }
            chrome::Hit::SearchClose => {
                self.close_search();
            }
            // The search bar's **needle**: the caret goes where the pointer
            // is, and a double click selects the word under it — the same
            // gesture every other field in the window keeps. Before this the
            // needle had no target at all, and a click on it fell through to
            // the terminal behind the bar.
            chrome::Hit::SearchNeedle => {
                let Some(caret) = self.search_needle_caret_at(x) else {
                    return Arm::Return(chrome::Hit::SearchNeedle);
                };
                let count = self.search_pointer_click.count(
                    (),
                    x,
                    Instant::now(),
                    self.double_click_window(),
                );
                crate::field::press(&mut self.search, caret, count);
                self.request_redraw();
            }
            // The scrollbar's **thumb**: a press on the track moves the view there and
            // starts a drag. It is here rather than only in `on_button_pressed` because
            // `on_button_pressed` is about the *pressed look* — this arm is the click's
            // effect, and `window_event` calls both.
            chrome::Hit::Scrollbar => {
                self.drag_scrollbar_to(self.cursor);
            }
            chrome::Hit::TreeScrollbar => {
                if let Some((_, y)) = self.cursor {
                    self.drag_tree_thumb_to(y);
                }
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The Files page's rows, tools and queue.
    fn click_files_page(&mut self, hit: chrome::Hit, x: f32, clicks: Clicks) -> Arm {
        match hit {
            // The **SFTP browser**'s rows: a left click **selects** and gives
            // the pane the keyboard; a double click also **opens** the row. The
            // modifier is the Files tab's own rule — `Ctrl` toggles, `Shift`
            // extends — and the click is consumed here, so it cannot reach the
            // terminal behind the pane. The **Files page**'s own targets. The
            // page is drawn over the terminal band, so a click on any of them
            // must be answered here and not by the grid behind it.
            chrome::Hit::FilesRow(side, index) => {
                self.files_engaged = true;
                // A plain press on a row of a **multi-selection** keeps the
                // selection, so the whole of it can be dragged; the release
                // narrows it to the row when no drag happened (Explorer's rule).
                let keep =
                    clicks != Clicks::Double && self.files_press_keeps_selection(side, index);
                if !keep {
                    self.files_click_row(side, index, clicks == Clicks::Double);
                }
                // The **drag** starts with the press: the release over the
                // other pane is the transfer, and a release anywhere else is
                // nothing.
                self.files_drag_start(side, index, keep, (x, self.cursor.map_or(0.0, |c| c.1)));
            }
            chrome::Hit::FilesTool(side, tool) => {
                self.files_page_tool(side, tool);
            }
            chrome::Hit::FilesPath(side) => self.files_focus_path(side, x),
            chrome::Hit::FilesPathArrow(side) => {
                self.files_path_edit = None;
                self.files_toggle_path_menu(side);
            }
            chrome::Hit::FilesColumnEdge(side, index) => self.files_start_column_drag(side, index),
            chrome::Hit::FilesQueueColumnEdge(index) => {
                self.files_queue_edge_press(index, clicks == Clicks::Double)
            }
            chrome::Hit::FilesSplitter => self.files_start_layout_drag(true),
            chrome::Hit::SidebarTransfers => self.files_open_at_queue(),
            chrome::Hit::FilesQueueGrip => self.files_start_layout_drag(false),
            chrome::Hit::SidebarTransfersGrip => self.sidebar_queue_start_drag(),
            chrome::Hit::FilesQueueDisclosure(group) => self.files_toggle_batch(group),
            // A heading's sort is answered before the map (see
            // `files_click_column_header`); its right-click is the menu's.
            chrome::Hit::FilesHeader(..) => {}
            chrome::Hit::FilesQueueRow(index) => {
                // A row of the sidebar's transfer panel gives the panel the keyboard.
                if self.side_tab == chrome::SideTab::Sftp && !self.files_page_is_shown() {
                    self.sftp_focus = true;
                    self.sidebar_queue_focus = true;
                }
                // The **chosen** row: the queue's own buttons act on it, and a
                // row that is not marked as chosen is a row nobody can tell
                // the buttons would act on.
                if let Some(tab) = self.files.as_mut() {
                    if let Some(row) = tab.queue.rows().get(index) {
                        tab.chosen = Some(row.id);
                    }
                }
            }
            chrome::Hit::FilesOfferRow(index) => {
                if let Some(tab) = self.files.as_mut() {
                    tab.select_resume_offer(index);
                }
            }
            chrome::Hit::FilesQueueButton(key) => {
                self.files_button(key);
            }
            chrome::Hit::FilesRowAction(id, action) => {
                self.files_row_action(id, action);
            }
            // The pane's empty state's **action**: the *New session...* button
            // that opens the New session dialog.
            chrome::Hit::FilesEmptyAction(side) => {
                // The remote pane's own action is *Refresh the listing* when
                // the session has a remote side; without one it offers the
                // New session dialog.
                let remote = side == crate::transfer_queue::PaneSide::Remote
                    && self.files.as_ref().is_some_and(|tab| tab.remote_available);
                if remote {
                    self.sftp_refresh();
                } else {
                    self.open_connect_dialog();
                }
            }
            // The **answer** to a row's question: the answer is given **in
            // the row**, and it is that row's alone.
            chrome::Hit::FilesQueueAnswer(id, answer) => {
                self.files_answer_question(id, answer);
            }
            chrome::Hit::FilesQueueApplyToAll(id) => {
                if let Some(tab) = self.files.as_mut() {
                    tab.toggle_apply_to_all(id);
                }
                self.refresh_files_panel();
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The Help, Diagnostics, Commands, Hosts and Keybindings pages, the notices and the page close control.
    fn click_other_pages(&mut self, hit: chrome::Hit, x: f32, clicks: Clicks) -> Arm {
        match hit {
            // The **Help page**'s own targets. The search takes the caret, a
            // row is chosen, and the About link opens the **Settings
            // page's** About category — the one home for the build's facts.
            chrome::Hit::HelpSearch => {
                self.help_page
                    .set_focus(crate::help_page::HelpRegion::Search);
                self.focus = Focus::Help;
                // The caret goes **where the pointer is**: the page's
                // search is a field, and a field answers a click the way
                // every other field in the window does — a double click
                // selects the word under the pointer.
                let Some(caret) = self.help_search_caret_at(x) else {
                    return Arm::Return(chrome::Hit::HelpSearch);
                };
                let count = self.help_pointer_click.count(
                    (),
                    x,
                    Instant::now(),
                    self.double_click_window(),
                );
                crate::field::press(self.help_page.query_field_mut(), caret, count);
                self.request_redraw();
            }
            chrome::Hit::HelpRow(index) => {
                self.help_page.set_focus(crate::help_page::HelpRegion::Rows);
                self.help_page.select(index);
            }
            chrome::Hit::HelpAbout => {
                self.help_page
                    .set_focus(crate::help_page::HelpRegion::About);
                self.toggle_help_about();
            }
            // The **Diagnostics page**'s own targets. A row is **chosen** by the
            // click — and a double click **activates** it, which is the same
            // answer the keyboard's `Enter` gives.
            chrome::Hit::DiagnosticsRow(index) => {
                if let Some(page) = self.diagnostics.as_mut() {
                    page.set_region(crate::diagnostics_page::DiagnosticsRegion::Rows);
                    // The **renderer's** row is a fact about the window and not a
                    // finding: it has no file and no line, so it is not chosen
                    // and it opens nothing.
                    if page.is_finding_row(index) {
                        page.select(index);
                    }
                }
                self.focus = Focus::Diagnostics;
                if clicks == Clicks::Double {
                    self.diagnostics_activate(index);
                }
            }
            // The **foot's** two buttons: *Open* and *Copy location*. A button
            // is **pressed** by the click — that is what a button is for.
            chrome::Hit::DiagnosticsOpen => {
                self.focus = Focus::Diagnostics;
                self.diagnostics_open();
            }
            chrome::Hit::DiagnosticsCopy => {
                self.focus = Focus::Diagnostics;
                self.diagnostics_copy();
            }
            // The **notice**: a click makes it go away.
            //
            // The **person's own way out**, and the only one that needs the
            // pointer: a notice that could not be dismissed would be a thing
            // on the screen that nobody could get rid of.
            chrome::Hit::Notice(index) => {
                if self
                    .notices()
                    .get(index)
                    .is_some_and(|notice| notice.kind == crate::notice::NoticeKind::UndoDelete)
                {
                    self.undo_last_delete();
                } else {
                    self.dismiss_notice(index);
                }
            }
            chrome::Hit::CommandsRow(index) => {
                if let Some(page) = self.commands_page.as_mut() {
                    page.set_region(crate::commands_page::CommandsRegion::Rows);
                    page.select(index);
                }
                self.focus = Focus::Commands;
                if clicks == Clicks::Double {
                    self.commands_activate_row(index);
                }
            }
            // The **Hosts page**'s own targets: a row is **chosen** by the
            // click — and a double click **activates** it, which is the same
            // answer the keyboard's `Enter` gives.
            chrome::Hit::HostsRow(index) => {
                if let Some(page) = self.hosts_page.as_mut() {
                    page.set_region(crate::hosts_page::HostsRegion::Rows);
                    page.select(index);
                }
                self.focus = Focus::Hosts;
                if clicks == Clicks::Double {
                    self.hosts_activate_row();
                }
            }
            // The **filter field**: a click puts the caret where the pointer
            // is, the way every other field in the window answers.
            chrome::Hit::HostsFilter => {
                if let Some(page) = self.hosts_page.as_mut() {
                    page.set_region(crate::hosts_page::HostsRegion::Filter);
                }
                self.focus = Focus::Hosts;
            }
            // The **foot**'s four answers.
            chrome::Hit::HostsFootButton(index) => {
                self.focus = Focus::Hosts;
                self.hosts_page_button_by_ordinal(index);
            }
            // The **empty list's** action: the way to fill it.
            chrome::Hit::HostsEmptyAction => {
                self.focus = Focus::Hosts;
                self.hosts_page_button(crate::hosts_page::IMPORT_FROM_CONFIG);
            }
            // The **door** to the Diagnostics page.
            chrome::Hit::HostsDiagnostics => {
                self.focus = Focus::Hosts;
                self.hosts_page_button(crate::hosts_page::DIAGNOSTICS);
            }
            // The **Keybindings page**'s own targets.
            chrome::Hit::KeybindingsRow(index) => {
                if let Some(page) = self.keybindings_page.as_mut() {
                    page.set_region(crate::keybindings_page::KeybindingsRegion::Rows);
                    page.select(index);
                }
                self.focus = Focus::Keybindings;
                if clicks == Clicks::Double {
                    self.keybindings_start_recording();
                }
            }
            // The **search field**.
            chrome::Hit::KeybindingsSearch => {
                if let Some(page) = self.keybindings_page.as_mut() {
                    page.set_region(crate::keybindings_page::KeybindingsRegion::Search);
                }
                self.focus = Focus::Keybindings;
            }
            // The **foot**'s two answers.
            chrome::Hit::KeybindingsFootButton(index) => {
                self.focus = Focus::Keybindings;
                self.keybindings_page_button_by_ordinal(index);
            }
            // The **page's own close control**: the `✕` in the page's own
            // header. It closes the **page** — and the terminal's tab is
            // untouched, because a page owns no session.
            chrome::Hit::PageClose => {
                self.close_shown_page();
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The SFTP pane's rows and tools.
    fn click_sftp(&mut self, hit: chrome::Hit, x: f32, clicks: Clicks) -> Arm {
        match hit {
            chrome::Hit::SftpRow(i) => {
                // The click is a row's and not the address's: a row that was
                // selected while the path had the caret takes the caret away,
                // or `Backspace` would edit a folder the person is no longer
                // looking at.
                self.sftp_path_focus = false;
                let mods = self.mouse_mods();
                let mode = if mods.shift {
                    crate::file_pane::SelectMode::Extend
                } else if mods.ctrl {
                    crate::file_pane::SelectMode::Toggle
                } else {
                    crate::file_pane::SelectMode::Plain
                };
                self.sftp_click(i, clicks == Clicks::Double, mode);
            }
            // The browser's **empty space**: a click gives it the keyboard and
            // is spent there. A click that fell through would put the caret in
            // a shell the person did not click.
            chrome::Hit::SftpEmpty => {
                self.sftp_path_focus = false;
                self.sftp_focus = true;
                if self.focus != Focus::Terminal {
                    self.focus_terminal();
                }
            }
            // The browser's **path row**: a click gives the field the keyboard
            // with the caret **where the pointer is**.
            chrome::Hit::SftpPath => {
                self.focus_sftp_path_at(x);
            }
            // The browser's **compact toolbar**: a button does the same thing
            // the menu row of the same name does. The click is outside the
            // field, so the path stops being edited — a toolbar press is not
            // a keystroke in the address.
            chrome::Hit::StateButton(surface, button) => {
                self.state_button_action(surface, button);
            }
            chrome::Hit::SftpTool(chrome::SftpTool::More)
            | chrome::Hit::SftpPathArrow
            | chrome::Hit::SftpHeader(_)
            | chrome::Hit::SftpColumnEdge(_) => {
                self.sftp_chrome_click(hit);
            }
            chrome::Hit::SftpTool(tool) => {
                self.sftp_path_focus = false;
                self.sftp_focus = true;
                if self.focus != Focus::Terminal {
                    self.focus_terminal();
                }
                // A button that cannot act says why in its tooltip and does
                // nothing.
                let index = chrome::SFTP_TOOLS.iter().position(|t| *t == tool);
                let enabled = index
                    .and_then(|i| self.sftp_tool_states().get(i).map(|s| s.enabled))
                    .unwrap_or(true);
                if enabled {
                    self.sftp_tool_action(tool);
                }
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }

    /// The menu bar, the toolbar and the terminal itself.
    fn click_bars_and_terminal(&mut self, hit: chrome::Hit, x: f32, y: f32) -> Arm {
        match hit {
            // A menu item or a toolbar button: look the label up in **one** table and
            // either do it or say why not. Twenty-one buttons that are drawn, clicked
            // and do nothing is the defect this closes, and doing it through a table
            // is what makes "every one of them has an entry" a testable claim.
            //
            // The same entry point the tests use, so a test and a click cannot take
            // different paths.
            chrome::Hit::MenuItem(_) | chrome::Hit::ToolbarButton(_) => {
                self.click_menu_or_toolbar(hit);
            }
            // A row of the menu bar's open drop-down. The same entry point the
            // pointer path uses, so a click and a test cannot take different
            // paths.
            chrome::Hit::MenuRow(_) => {
                self.click_menu_bar_row((x, y));
            }
            // A click into the **shell** gives the selection up, and this is the only
            // click that does.
            //
            // It is the one place where keeping it would cost a person something: they
            // clicked a row to look at it, clicked into the shell to type, and every
            // `Enter` from then on opened a session instead of sending a newline. A
            // toolbar or tab click does not do this, because those keep the keyboard
            // where it was.
            chrome::Hit::Terminal => {
                // `Ctrl`+click opens the URL under the pointer. It is asked
                // **here**, in the arm that answers a click in the terminal,
                // because that is the only arm a click on a URL can reach — and
                // the rule (`terminal.url_open_modifier`) is what decides whether
                // anything happens at all.
                self.open_url_under_pointer(x, y);
                self.selected_row = None;
                // Without it the caret and every keystroke stay in whichever pane was
                // split second, and a split nobody can type into is a picture rather
                // than a feature. `pane_at` answers from the same rectangles the painter
                // drew, so "the half under the pointer" is one question with one answer.
                if let Some(pane) = self.pane_at(self.size_now(), x, y) {
                    self.focus_pane(pane);
                    // The **Retry / Reconnect button** of a dead pane: the same
                    // action as `R` / `Enter` on the focused pane.
                    //
                    // A **device** that went away is reconnected by opening the
                    // port again (QA5C), and a **host** pane by dialling the
                    // target again — the two are told apart by the session.
                    if self.retry_button_hit(x, y) == Some(pane) && !self.reconnect_pane(pane) {
                        self.connect_placeholder(pane);
                    }
                }
                // The catch-all **below** used to answer this, and this arm matches
                // before it — so the keyboard rule is spelled out here too, for the
                // reason the `SideTab` arm spells its own out. Removing it would put the
                // keyboard back in a field that is no longer on screen, which is the
                // defect `clicking_anything_else_takes_the_keyboard_back` exists for.
                if self.focus != Focus::Terminal {
                    self.focus_terminal();
                }
            }
            _ => return Arm::Skip,
        }
        Arm::Done
    }
}
impl TerminalApp {
    /// How long two clicks on the same target stay one gesture.
    ///
    /// A bootstrap that has a `Settings` passes `ui.double_click_ms` here; without it
    /// the schema's own `ui.double_click_ms` applies. **This is a resolution pattern,
    /// not a setting stored here**: **two clicks on the same row, inside the
    /// window**, as one call.
    ///
    /// It had not — the tests were still expressing the **old** rule.
    ///
    /// **No sleep between the clicks, and no dependence on the clock.** `clicks_for`
    /// compares the two clicks' `Instant`s against `ui.double_click_ms` (400 ms), and
    /// the first click does real work (a hit map, a tree walk), so on a machine under
    /// load the second click could land outside the window and the gesture was two
    /// single clicks: the `clicking_any_button...` and
    /// `a_session_with_no_bookmark...` flakes. The helper therefore widens the window
    /// to a minute for its own two clicks and puts the configured value back, so "a
    /// double click" is deterministic here while `clicks_for`'s own tests still cover
    /// the timing.
    pub fn double_click_at(&mut self, x: f32, y: f32) -> chrome::Hit {
        let configured = self.double_click_ms;
        self.double_click_ms = Some(60_000);
        self.click_at(x, y);
        let hit = self.click_at(x, y);
        self.double_click_ms = configured;
        hit
    }
}
impl TerminalApp {
    /// The design's decision for a button, carried out. Whether the window changed.
    ///
    /// The decision itself is [`crate::mouse::button_action`] — a pure function with its own
    /// tests — and this is the part that touches the clipboard and the menu state.
    pub fn on_button(&mut self, button: crate::mouse::Button, at: (f32, f32)) -> bool {
        if button == crate::mouse::Button::Middle {
            self.middle_press_on_terminal = false;
        }
        // A right or middle click focuses what it is over, exactly as a left click does —
        // the zoom follows the **click**, not the button. Recorded before the menu opens:
        // a right click in the terminal is a terminal click even though the menu it opens
        // is the interface.
        self.note_click_target(at);
        // The **SFTP pane**'s middle click copies the row's full path, and it
        // comes **before** the table below: the table's middle click is the
        // terminal's own (a paste), and a paste into the shell because a person
        // clicked a file in the browser is a paste nobody asked for.
        if button == crate::mouse::Button::Middle && self.sftp_middle_click(at) {
            return true;
        }
        // A **middle click on the browser's empty space** is spent there too:
        // the terminal's middle click is a paste, and a paste behind a file list
        // is a paste nobody asked for. It does nothing — there is no row to
        // copy — but it is the browser's click and not the shell's.
        if button == crate::mouse::Button::Middle && self.over_sftp_pane(at) {
            return true;
        }
        // A **right click over the sidebar** opens the tree's own menu — the
        // three ways in on the empty space, the host's or the folder's menu on a
        // row.
        //
        // ## Why it is not left to `terminal.right_click_action`
        //
        // The tree's menu is the only pointer door to those two, and a menu
        // behind a setting whose default is "paste into a shell" is a menu a
        // person cannot find.
        //
        // `Shift` + right is still the **always pastes** override, and
        // `Ctrl` + right is its **always opens the menu**; only the plain click
        // changes meaning, and only over the tree.
        let mods = self.mouse_mods();
        // A **right click on a path** (the breadcrumb) copies the folder: the
        // path is the server's or the disk's own, with no host alias in it.
        if button == crate::mouse::Button::Right && self.modal.is_none() {
            let path_hit = self.hit_at(at.0, at.1);
            if matches!(path_hit, chrome::Hit::SftpPath | chrome::Hit::FilesPath(_)) {
                self.copy_path_under(path_hit);
                return true;
            }
        }
        // A **right click over the SFTP browser** opens the browser's menu and
        // never pastes into the shell: the terminal's default right click is
        // *paste*, and a paste behind a file list is a paste nobody asked for.
        // **No modifier** opens a terminal paste here — the browser is not the
        // terminal — and `Ctrl`+right is still the always-menu gesture.
        if button == crate::mouse::Button::Right && self.over_sftp_pane(at) && self.modal.is_none()
        {
            self.open_context_menu(at);
            return true;
        }
        if button == crate::mouse::Button::Right && self.over_sidebar(at) && !mods.shift {
            self.open_context_menu(at);
            return true;
        }
        // A **right click over the Files page** opens the row's own menu and
        // never pastes into the terminal behind the page: the page is drawn
        // over the terminal band, and the terminal's default right click is
        // *paste*.
        if button == crate::mouse::Button::Right
            && matches!(
                self.hit_at(at.0, at.1),
                chrome::Hit::FilesRow(_, _)
                    | chrome::Hit::FilesHeader(..)
                    | chrome::Hit::FilesColumnEdge(..)
            )
        {
            self.open_context_menu(at);
            return true;
        }
        // A **right click over a session tab** opens that tab's own menu: the
        // broadcast selection and *Close tab*. Like the tree's and the browser's menus
        // it is not left to `terminal.right_click_action`, whose default is *paste* —
        // a paste into the shell behind a tab nobody asked for.
        if button == crate::mouse::Button::Right
            && matches!(
                self.hit_at(at.0, at.1),
                chrome::Hit::Tab(_) | chrome::Hit::TabClose(_)
            )
            && !mods.shift
            && self.modal.is_none()
        {
            self.open_context_menu(at);
            return true;
        }
        // `terminal.right_click_action` (paste, menu) and the middle click
        // belong to the **terminal area of the visible session**. While a page covers
        // the terminal, the table below would paste the clipboard into the session
        // hidden behind it, so a click on a page never reaches it.
        if self.grid_hidden_by_page() {
            return false;
        }
        let action = match crate::mouse::button_action(button, mods, self.mouse) {
            crate::mouse::ButtonAction::Nothing => return false,
            crate::mouse::ButtonAction::Do(a) => a,
            // A `ButtonAction::Zoom` cannot come from a button: `Ctrl+wheel` is the only
            // zoom, and it goes through `on_wheel`. Reaching it here means the two tables
            // disagree, and quietly doing nothing hides that.
            crate::mouse::ButtonAction::Zoom(_) => return false,
        };
        match action {
            crate::mouse::ClickAction::Menu => {
                self.open_context_menu(at);
                true
            }
            crate::mouse::ClickAction::None => {
                // The terminal's own mouse table says what a click does with
                // *text*; deciding what it does with an image is a different
                // question and is asked here, because `mouse.rs` has no image and
                // must not grow one.
                //
                // A click that misses every image **clears** the focus (see
                // [`TerminalApp::click_image_at`]), so the next `Enter` is a shell
                // key again.
                self.click_image_at(at.0, at.1);
                false
            }
            crate::mouse::ClickAction::Paste => {
                if button == crate::mouse::Button::Middle {
                    self.middle_press_on_terminal = self.hit_at(at.0, at.1)
                        == chrome::Hit::Terminal
                        && self.pointer_target(self.size_now(), at.0, at.1).is_some();
                } else {
                    self.paste_from_clipboard();
                }
                true
            }
            crate::mouse::ClickAction::Copy => {
                self.copy_to_clipboard();
                true
            }
        }
    }
}
impl TerminalApp {
    /// The design's wheel, carried out. Whether the window changed.
    ///
    /// The **order** is [`crate::mouse::wheel`]'s, and one decision is this function's:
    /// `Ctrl`+wheel is a **zoom of the last-clicked focus** and it is taken **before** the
    /// panel, the program and the scrollback — *wherever the pointer is*, over a panel
    /// included. The plain wheel keeps its old order: a panel scrolls the panel, a program
    /// that asked for the mouse gets it, and otherwise the wheel scrolls the terminal
    /// (except over the sidebar, where the session tree already had it). A wheel that
    /// scrolled the tree **and** the terminal would be two panes moving from one gesture,
    /// and a `Ctrl`+wheel that scrolled as well would be two gestures from one notch.
    pub fn on_wheel(&mut self, notches: f32) -> bool {
        use crate::mouse::WheelAction;
        // **Ctrl+wheel zooms, before everything else.** The target is the stored focus —
        // the part of the application clicked last — and not the pointer: the wheel may be
        // over a menu while the shell has the focus, and the shell's font is what the
        // chord means. A panel over the window does not change the target either; it only
        // takes the **plain** wheel.
        let action = crate::mouse::wheel(self.mouse_mods(), notches, self.mouse);
        if let WheelAction::Zoom(zoom) = action {
            return self.zoom_focused(zoom);
        }
        // A panel over the window takes the **plain** wheel first, before the program
        // and before the scrollback.
        //
        // `notches` has already been through `wheel_lines`, and one notch is one line of
        // text in either surface — a panel's row is a line of the chrome face and the
        // terminal's is a cell, and the two are within a pixel of each other at every
        // density.
        if self.modal.is_some() {
            // **The sign is the terminal's, not this line's.** winit reports a
            // wheel pushed **away** as a positive `LineDelta`, and every other
            // surface here scrolls **towards older** output on a positive
            // notch — so a panel that is pushed away must move **down** its
            // rows, which is `+notches`, and one pulled back is `-notches`.
            //
            // Passing `notches` through unchanged would make a wheel
            // pulled back scroll the panel down and one pushed away be
            // clamped at the top, as seen with a real
            // XTEST wheel: `xdotool click 5` over the settings panel did
            // nothing, and `click 4` moved it.
            //
            // A **form page** scrolls by its own rule: three rows a notch,
            // because a form page's rows are **taller** than a panel's (a
            // stacked row is two lines) and a wheel that moved one row would
            // crawl through a seventeen-row form.
            if self.panel_container == PanelContainer::Page {
                return self.scroll_form_page(crate::mouse::rows_down(notches) * 3);
            }
            // A panel with a **list** that has the focus: the wheel moves the
            // list's own selection, and the list's scroll follows it.
            //
            // The panel's own scroll would have moved the panel's **rows** —
            // and a panel of three rows around a list of fifty-eight has
            // nothing to scroll: the wheel did nothing at all, and the fifty
            // items below the frame were unreachable with the mouse.
            if let Some(row) = self.modal.as_ref().and_then(|m| m.focused_list_row()) {
                let delta = crate::mouse::rows_down(notches) as isize;
                if let Some(m) = self.modal.as_mut() {
                    if m.list_move(row, delta) {
                        // A wheel notch over a list chooses a row: a picker's
                        // foot follows in the same frame.
                        self.refresh_picker_foot();
                        self.request_redraw();
                        return true;
                    }
                }
            }
            return self.scroll_modal(crate::mouse::rows_down(notches));
        }
        // The **Help page**'s own wheel: over the page, a notch moves the
        // page's table and **not the terminal behind it**.
        //
        // The page's table is **longer than the band** — fifty rows in four
        // sections — so the page has to scroll, and the terminal behind it is
        // not what the person is looking at.
        //
        // The **sign** is the terminal's, the same one the panel above uses:
        // a wheel pushed **away** goes **up** the table and one pulled **back**
        // goes **down** it.
        if self.pointer_over_help_page() {
            return self.scroll_help_page(crate::mouse::rows_down(notches));
        }
        // The **sidebar's own panels** and the **Files, Commands and
        // Diagnostics pages**: a notch over a surface moves that surface
        // down by `rows_down`, and never the terminal behind it.
        if self.wheel_over_surfaces(crate::mouse::rows_down(notches)) {
            return true;
        }
        // The **tab strip's own wheel**: over the bar, a notch moves the tabs and
        // **not the terminal**.
        // An open menu or drop-down takes the wheel first, as it does
        // over every other panel, so the strip does not move under a panel a person
        // is reading.
        if self.context.is_none() && self.menu_bar.is_none() && self.pointer_over_tab_bar() {
            // `notches` is already in **lines** (`on_wheel_delta`'s conversion), so the
            // strip's step is one **notch**: the lines divided by the notch the person's
            // settings define. A partial notch — a touchpad's pixel delta — still moves
            // one tab rather than losing the gesture to rounding.
            let per_notch = self.mouse.lines_per_notch();
            let notch = if per_notch > 0.0 {
                notches / per_notch
            } else {
                notches
            };
            let steps = crate::mouse::rows_down(notch) as i32;
            // The bar is the strip's in the ordinary window and the **grid's page
            // bar** in tiles: the same band, the same gesture, and the grid's
            // terminals are never scrolled by a wheel aimed at the bar above
            // them.
            if self.in_tiles() {
                self.page_tiles_by(steps);
            } else {
                self.scroll_tabs_by(steps);
            }
            return true;
        }
        // The **sidebar** owns every notch over its band: the program in the terminal
        // beside it must not hear of one, on the alternate screen or off it, and
        // neither may the scrollback. `false` hands the notch to the tree in
        // `on_wheel_delta`.
        if self.pointer_over_sidebar_band() {
            return false;
        }
        // The **page** covers the terminal band, so a wheel over it scrolls the page's
        // own rows — a category with 94 keys and a bar with two arrows is a list a
        // wheel is the obvious way through, and a wheel that went to the scrollback
        // behind the page would move a shell the person cannot see. It is checked after
        // the strip (a wheel over the bar still moves the tabs) and before the program
        // and the scrollback (neither is on screen).
        if self.settings_page_is_shown() {
            // **The sign is `rows_down`'s**, the one every list shares: a wheel pulled
            // towards the person (negative) moves the page down. This arm used to read
            // a positive notch as *down* would clamp wheel-down at the top
            // ("scroll does not work") and make wheel-up scroll down ("inverted").
            let lines = crate::mouse::rows_down(notches);
            let layout = self.settings_page_layout();
            // A wheel over an open font select scrolls **that list**.
            if let (Some((x, y)), Some(popup)) = (self.cursor, layout.popup.as_ref()) {
                let panel = popup.panel;
                if x >= panel.x && x < panel.x + panel.w && y >= panel.y && y < panel.y + panel.h {
                    let now = popup.scroll as i64;
                    let next = (now + lines).clamp(0, popup.max_scroll as i64) as usize;
                    if let Some(open) = self.settings_page.popup.as_mut() {
                        open.list.scroll = next;
                    }
                    self.request_redraw();
                    return true;
                }
            }
            // A wheel over the left category list scrolls **that list**.
            if let Some((x, y)) = self.cursor {
                let list = layout.nav.list;
                if x >= list.x && x < list.x + list.w && y >= list.y && y < list.y + list.h {
                    let now = self.settings_page.nav_scroll as i64;
                    self.settings_page.nav_scroll =
                        (now + lines).clamp(0, layout.nav.max_scroll as i64) as usize;
                    self.request_redraw();
                    return true;
                }
            }
            let now = self.settings_page.scroll as i64;
            self.settings_page.scroll = (now + lines).clamp(0, layout.max_scroll as i64) as usize;
            self.request_redraw();
            return true;
        }
        // A program that asked for the mouse gets the **wheel** as a mouse report,
        // and the window's own scrolling does not happen — the program is drawing
        // its own screen over the terminal band.
        //
        // The answer is `true` even though nothing on the screen changed: the `true`
        // means "the terminal took it", and the tree must not scroll as well.
        if self.wheel_to_program(notches) {
            return true;
        }
        // The alternate scroll wheel. A program on the **alternate screen** that did
        // not ask for the mouse gets the wheel as the cursor keys, so `less` scrolls
        // and `vim` moves.
        if self.wheel_to_alt_scroll((notches * self.mouse.lines_per_notch()).round() as i32) {
            return true;
        }
        match action {
            // Handled above: a `Ctrl`+wheel returned before the panel and the scrollback
            // were asked. The arm stays so the match is exhaustive without a panic.
            WheelAction::Zoom(_) => false,
            WheelAction::Nothing => false,
            WheelAction::Page(pages) => {
                let rows = (pages * self.page_rows() as f32).round() as i64;
                self.scroll_scrollback(rows)
            }
            WheelAction::Scroll(lines) => self.scroll_scrollback(lines.round() as i64),
        }
    }

    /// A whole wheel event: the terminal first, and the session tree only if the terminal
    /// declined it. Whether anything moved.
    ///
    /// ## Why the handler's arm is not this function's body
    ///
    /// Two copies of a sign rule is one copy too many, and the two had already drifted from
    /// each other and from winit's own documentation.
    ///
    /// Everything after that — the sign, the lines per notch, the modifiers, and which
    /// surface the pointer is over — is reachable from a test with no display server.
    ///
    /// ## Why the two row heights are different numbers
    ///
    /// A `PixelDelta` is pixels, and pixels become lines **through a row height**. A
    /// terminal cell and a session-tree row are not the same height, so each surface is
    /// converted through its own. The tree's is the chrome's `ui.tree_row_height`; the
    /// terminal's is the measured cell. Before this, the terminal's pixel notches were
    /// divided by the *tree's* row height — invisible on a real wheel, which sends lines,
    /// and wrong by the difference between the two rows on every touchpad.
    pub fn on_wheel_delta(&mut self, delta: crate::mouse::WheelDelta) -> bool {
        if self.scroll_proof.is_some() {
            println!(
                "--scroll-verify: a wheel event of {delta:?} arrived at {}",
                wall_clock_ms()
            );
        }
        let terminal_row = self.metrics.cell_height.max(1.0);
        let notches = crate::mouse::wheel_lines(delta, terminal_row);
        let notches = match delta {
            crate::mouse::WheelDelta::Lines(_) => notches,
            crate::mouse::WheelDelta::Pixels(_) => self.whole_touchpad_lines(notches),
        };
        if self.macro_recorder.is_some() && notches != 0.0 {
            if let Some((x, y)) = self.cursor {
                let size = self.size_now();
                if let Some((_, row, col, _)) = self.pointer_target(size, x, y) {
                    let per = self.mouse.lines_per_notch();
                    let count = if per > 0.0 { notches / per } else { notches };
                    let n = (count.round() as i32).clamp(-1000, 1000);
                    let n = if n == 0 { notches.signum() as i32 } else { n };
                    let gesture = emuterra_session::macros::Gesture::new(
                        emuterra_session::macros::GestureKind::Wheel,
                        0,
                        u32::from(row),
                        u32::from(col),
                    )
                    .with_notches(n)
                    .with_mods(self.macro_mods());
                    self.record_gesture(gesture);
                }
            }
        }
        // The terminal's own answer first. It **declines** over the session tree — see
        // [`Self::on_wheel`] — and the decline is what hands the gesture on rather than
        // moving two panes from one notch.
        if self.on_wheel(notches) {
            return true;
        }
        // The tree scrolls **only under the pointer**. A notch over a terminal with
        // nothing to scroll back to is declined by the terminal too, and that decline
        // used to fall through to here and move the bookmarks the person was not
        // pointing at.
        if !self.pointer_over_sidebar_band() {
            return false;
        }
        let tree_row = self.chrome.tree_row_pitch.max(1.0);
        let lines = crate::mouse::wheel_lines(delta, tree_row);
        lines != 0.0 && self.scroll_tree(lines)
    }

    /// The notches of a touchpad step that make **whole lines**; the rest waits for
    /// the next step.
    ///
    /// macOS sends about a hundred small steps a second, most of them worth less than
    /// half a line. Rounded one by one they were all nothing, and a slow finger did not
    /// move the terminal. A finger that turns back starts from nothing.
    fn whole_touchpad_lines(&mut self, notches: f32) -> f32 {
        let per_notch = self.mouse.lines_per_notch();
        if per_notch <= 0.0 {
            return notches;
        }
        if notches * self.touchpad_rest < 0.0 {
            self.touchpad_rest = 0.0;
        }
        let lines = self.touchpad_rest + notches * per_notch;
        let whole = lines.trunc();
        self.touchpad_rest = lines - whole;
        whole / per_notch
    }
}
impl TerminalApp {
    /// Scrolls the session tree so its thumb follows a pointer at `y`, held where it was
    /// grabbed ([`Self::on_button_pressed`]). Whether the tree moved.
    pub(crate) fn drag_tree_thumb_to(&mut self, y: f32) -> bool {
        let Some((track, thumb)) = self
            .hits
            .as_ref()
            .and_then(|h| Some((h.tree_scrollbar.as_ref()?.band, h.tree_thumb?)))
        else {
            return false;
        };
        let travel = track.h - thumb.h;
        if travel <= 0.0 {
            return false;
        }
        let share = ((y - self.tree_thumb_grab - track.y) / travel).clamp(0.0, 1.0);
        let pitch = self.chrome.tree_row_pitch.max(1.0);
        let max =
            chrome::max_tree_scroll(self.tree.len(), pitch, self.chrome.tree_row_height, track.h);
        // Whole rows, and the end rounded **up**: `clamp_scroll`'s own rule, so the last
        // bookmark is reachable with the thumb as it is with the wheel.
        let rows = (share * (max / pitch).ceil()).round();
        let before = self.tree_scroll;
        self.tree_scroll = rows * pitch;
        self.clamp_scroll();
        if self.tree_scroll == before {
            return false;
        }
        self.request_redraw();
        true
    }

    /// Moves the view so the scrollbar's thumb centre is under `(x, y)`, in pixels.
    ///
    /// The **whole** of a scrollbar drag: [`chrome::viewport_for_track_y`] decides which
    /// line that is, the grid's own `scroll_by` moves there, and this function's two jobs
    /// are to hand the pointer over in the right units and to put the redraw back. The
    /// arithmetic is deliberately **not** here — it is the inverse of the arithmetic the
    /// painter draws the thumb with, and a second copy of it is how the tree's thumb came
    /// to be drawn at one place and dragged to another.
    ///
    /// `at` is `None` when no `CursorMoved` has arrived: a drag cannot exist without a
    /// pointer, and inventing `(0, 0)` would jump the view to the top of the history on a
    /// window whose pointer has never been seen.
    pub(crate) fn drag_scrollbar_to(&mut self, at: Option<(f32, f32)>) -> bool {
        let Some((_x, y)) = at else {
            return false;
        };
        let l = self.layout_for(self.size_now());
        let track = chrome::scrollbar_track(&l, &self.chrome);
        let history = self.active_scrollback_len();
        let rows = self.page_rows();
        let min = self.chrome.tree_row_height;
        // `scroll_thumb` and **not** `Scrollbar::thumb`: the struct's method also asks
        // whether the bar is *visible*, and the question here is the other one — whether
        // there is anything to scroll to. A drag that starts on a bar which has just
        // faded out still has to move the view, because the pointer went down on it.
        if chrome::scroll_thumb(history, rows, 0, track.h, min).is_none() {
            // Nothing to scroll, so there is no thumb to put anywhere. Not an error: the
            // bar fades out, and a press that lands on where it was a moment ago is a
            // press on the grid's own margin.
            return false;
        }
        // The pointer's `y` **in the track**, and `viewport_for_track_y` subtracts half a
        // thumb itself, so the thumb's *centre* follows the pointer rather than its top
        // edge — which is what makes a 6 px target feel like a thumb.
        let target = chrome::viewport_for_track_y(history, rows, y - track.y, track.h, min);
        // As a **delta**, through the grid's own `scroll_by`, rather than as an absolute
        // setter that would have to be added to `emuterra-termcore`. One subtraction, and
        // `scroll_by`'s clamp to `0..=scrollback_len()` is the same clamp the setter would
        // have needed — so the drag cannot park the viewport past the oldest line, which is
        // the failure the tree scrollbar had (`clamp_scroll`'s own comment).
        //
        // Read **before** the mutable borrow below, for the borrow reason
        // `frame_parts` documents: a method call borrows all of `self`.
        let delta = target as i64 - self.viewport_top() as i64;
        let Some(index) = self.active_pane_index() else {
            return false;
        };
        let Some(pane) = self.panes.get_mut(index) else {
            return false;
        };
        let moved = pane.session.terminal_mut().scroll_by(delta);
        if moved {
            // The fade restarts **only when the view moved**, for the reason
            // [`Self::scroll_scrollback`] gives: a drag step that landed on the line the
            // view is already showing is a gesture that did nothing, and a gesture that
            // did nothing must not put a stripe back over the margin.
            self.note_scroll();
            self.request_redraw();
            // A drag of the scrollbar is a scroll **by hand**, like a wheel notch
            // is.
            self.sync_manual_scroll(index);
        }
        moved
    }

    /// Moves the **page's** scroll so its thumb's centre is under `(x, y)`, in
    /// pixels — the whole of a Settings-page scrollbar drag.
    ///
    /// ## The arithmetic is the page's, and it is one pair
    ///
    /// [`crate::settings_page::PageLayout::scroll_for_rail_y`] is the exact inverse
    /// of the `page_thumb` the layout drew the bar with, so the thumb cannot be
    /// drawn at one place and dragged to another. It is deliberately **not**
    /// [`Self::drag_scrollbar_to`]: that one moves a terminal's *history lines* by
    /// `scroll_by`, and the page moves *rows of a sheet* by an index — the same
    /// shape of arithmetic in units that share no scale.
    ///
    /// `at` is `None` when no `CursorMoved` has arrived: a drag cannot exist without
    /// a pointer, and inventing `(0, 0)` would jump the page to its first row on a
    /// window whose pointer has never been seen.
    pub(crate) fn drag_settings_thumb_to(&mut self, at: Option<(f32, f32)>) -> bool {
        let Some((_x, y)) = at else {
            return false;
        };
        if !self.settings_page_is_shown() {
            return false;
        }
        let layout = self.settings_page_layout();
        // Nothing to drag: a page that fits has no thumb, and a press can only be
        // `PageScrollThumb` while the map had one.
        if layout.scroll_thumb.is_none() {
            return false;
        }
        let scroll = layout.scroll_for_rail_y(y, self.chrome.tree_row_height);
        let changed = self.settings_page.scroll != scroll;
        if changed {
            self.settings_page.scroll = scroll;
            self.request_redraw();
        }
        changed
    }

    /// Moves the **form page**'s scroll so its thumb's centre is under `(x,
    /// y)` — the whole of a scrollbar drag.
    ///
    /// The **same** arithmetic the Settings page's own bar uses
    /// ([`crate::settings_page::page_scroll_at_rail_y`]), so the thumb that is
    /// drawn and the scroll that answers are one function.
    pub(crate) fn drag_form_page_thumb_to(&mut self, at: Option<(f32, f32)>) -> bool {
        let Some((_x, y)) = at else {
            return false;
        };
        let Some(layout) = self.form_page_layout_now() else {
            return false;
        };
        let Some(_thumb) = layout.scroll_thumb else {
            return false;
        };
        let column = layout.scrollbar;
        if column.is_empty() {
            return false;
        }
        let row_h = crate::type_scale::row_height(&self.measurer(), &self.chrome);
        let fit =
            ((layout.rows.h - chrome::modal_pad(&self.chrome)).max(0.0) / row_h).floor() as usize;
        // The **body's** rows are the ones that scroll: the foot stands at the
        // bottom of the page and never moves, and the thumb is sized over the
        // same rows the scroll moves.
        let total: usize = layout.row_lines.iter().take(layout.body_rows).sum();
        let scroll = crate::settings_page::page_scroll_at_rail_y(
            total.max(1),
            fit.max(1),
            layout.max_scroll,
            y - column.y,
            column.h,
            self.chrome.tree_row_height,
        );
        let changed = self.modal_scroll != scroll;
        if changed {
            self.modal_scroll = scroll;
            self.request_redraw();
        }
        changed
    }

    /// The **list's scrollbar's thumb**, dragged to the pointer.
    ///
    /// A press on the thumb puts its **centre** under the pointer, and the
    /// motion that follows scrolls the list — the same gesture the Settings
    /// page's own thumb answers, and the same reason: a list that shows eight
    /// of its fifty-eight items needs a bar a person can pull.
    pub(crate) fn drag_modal_list_thumb_to(&mut self, row: usize, at: Option<(f32, f32)>) -> bool {
        let Some((_x, y)) = at else {
            return false;
        };
        let Some(modal) = self.modal.as_ref() else {
            return false;
        };
        let Some(crate::modal::ModalRow::List {
            items,
            scroll,
            visible,
            ..
        }) = modal.rows.get(row)
        else {
            return false;
        };
        let (count, visible, scroll) = (items.len(), (*visible).max(1), *scroll);
        let cfg = self.modal_cfg().into_owned();
        let m = self.modal_text_measurer(&cfg);
        let l = self.modal_layout(&cfg);
        let framed = self.dialog_client_band().is_some();
        let title = modal.title.clone();
        let origin = if framed { None } else { self.modal_origin };
        let help_visible = self.popup_help_visible();
        let scroll_rows = self.modal_scroll;
        let wanted = self.in_modal_frame(|| {
            let geo = chrome::modal_geometry_with_help(
                &l,
                &cfg,
                &m,
                &title,
                self.modal_rows(),
                scroll_rows,
                origin,
                help_visible,
            );
            let band = chrome::modal_row_band(&geo, &cfg, &m, row)?;
            let thumb = chrome::modal_list_scrollbar(&cfg, &band, count, scroll, visible)?;
            let frame = chrome::modal_list_frame(&band);
            // The thumb's **centre** follows the pointer, and the scroll is
            // where the centre is: the same arithmetic the painter draws the
            // thumb with.
            let travel = frame.h - thumb.h;
            let max_scroll = count.saturating_sub(visible);
            Some(if travel <= 0.0 || max_scroll == 0 {
                0
            } else {
                let at = (y - thumb.h * 0.5 - frame.y) / travel;
                ((at * max_scroll as f32).round().max(0.0) as usize).min(max_scroll)
            })
        });
        let Some(wanted) = wanted else {
            return false;
        };
        let changed = self
            .modal
            .as_mut()
            .is_some_and(|m| m.list_scroll_to(row, wanted));
        if changed {
            self.request_redraw();
        }
        changed
    }

    /// Brings the active pane's view home, as a keystroke does.
    ///
    /// Whether anything moved, and a redraw when it did: a keystroke whose only visible
    /// effect is the view moving must still reach the screen, and nothing else in
    /// [`TerminalApp::apply`] asks for a frame — the write does, because the shell will
    /// answer, and a keystroke into a shell that answers nothing would otherwise leave the
    /// window showing history with the prompt off-screen.
    pub(crate) fn return_view_home(&mut self) -> bool {
        let Some(index) = self.active_pane_index() else {
            return false;
        };
        let moved = self
            .panes
            .get_mut(index)
            .map(|p| p.session.terminal_mut().scroll_to_bottom())
            .unwrap_or(false);
        if moved {
            self.request_redraw();
            // "Go home" is a scroll **by hand** too, and the panes that follow
            // go home with the source.
            self.sync_manual_scroll(index);
        }
        moved
    }

    /// Whether the pointer is over the session tree.
    pub(crate) fn pointer_over_sidebar(&self) -> bool {
        let Some((x, y)) = self.cursor else {
            return false;
        };
        let Some(hits) = self.hits.as_ref() else {
            return false;
        };
        matches!(hits.hit_test(x, y), chrome::Hit::TreeRow(_))
    }

    /// Whether the pointer is anywhere over the **sidebar's band** — its rows and
    /// the empty space below them — which is where a wheel may move the tree.
    pub(crate) fn pointer_over_sidebar_band(&self) -> bool {
        if self.pointer_over_sidebar() {
            return true;
        }
        let Some((x, y)) = self.cursor else {
            return false;
        };
        // The frame's own map, and not a layout recomputed here: the splitter is
        // drawn the full height of the sidebar, on its right edge, so left of it
        // and within its height is the sidebar the person saw.
        let Some(split) = self.hits.as_ref().and_then(|h| h.splitter.as_ref()) else {
            return false;
        };
        let b = split.band;
        x < b.x && y >= b.y && y < b.y + b.h
    }

    /// Whether the pointer is over the **tab strip**.
    ///
    /// The band and not a hit: the strip's empty space belongs to no target, and a
    /// wheel over it is a wheel over the bar.
    pub(crate) fn pointer_over_tab_bar(&self) -> bool {
        let Some((x, y)) = self.cursor else {
            return false;
        };
        let band = self.layout_for(self.size_now()).tab_bar;
        x >= band.x && x < band.x + band.w && y >= band.y && y < band.y + band.h
    }

    /// The wheel over the Files page's panes and Transfers area, the Commands
    /// and Diagnostics pages and the SFTP, tunnels and macros side panels.
    /// `rows` is [`crate::mouse::rows_down`]'s answer; `true` when the pointer
    /// was over such a surface (it takes the wheel even at its end).
    pub(crate) fn wheel_over_surfaces(&mut self, rows: i64) -> bool {
        let Some((x, y)) = self.cursor else {
            return false;
        };
        let l = self.layout_for(self.size_now());
        let inside = |b: chrome::Band| x >= b.x && x < b.x + b.w && y >= b.y && y < b.y + b.h;
        if inside(l.terminal) {
            if self.files_page_is_shown() {
                if let Some(layout) = self.files_page_layout() {
                    if let Some(tab) = self.files.as_mut() {
                        if inside(layout.local) {
                            tab.local.scroll_by(rows);
                        } else if inside(layout.remote) {
                            tab.remote.scroll_by(rows);
                        } else if inside(layout.transfers) {
                            let last = tab.queue.rows().len().saturating_sub(1) as i64;
                            tab.queue_scroll =
                                (tab.queue_scroll as i64 + rows).clamp(0, last) as usize;
                        }
                    }
                }
                self.request_redraw();
                return true;
            }
            if self.commands_page_is_shown() {
                let visible = self.commands_visible_lines();
                if let Some(page) = self.commands_page.as_mut() {
                    page.scroll_by(rows as isize);
                    page.clamp_scroll(visible);
                }
                self.request_redraw();
                return true;
            }
            if self.diagnostics_page_is_shown() {
                let visible = self.diagnostics_visible_lines();
                if let Some(page) = self.diagnostics.as_mut() {
                    page.scroll_by(rows as isize);
                    page.clamp_scroll(visible);
                }
                self.request_redraw();
                return true;
            }
            return false;
        }
        if inside(l.sidebar) {
            match self.side_tab {
                chrome::SideTab::Sftp if self.sftp.is_some() => {
                    if let Some(pane) = self.sftp.as_mut() {
                        pane.scroll_by(rows);
                    }
                    self.request_redraw();
                    return true;
                }
                chrome::SideTab::Tools => {
                    self.tunnel_panel.scroll_by(rows);
                    self.request_redraw();
                    return true;
                }
                chrome::SideTab::Macros => {
                    let last = self.macro_names.len().saturating_sub(1) as i64;
                    self.macro_scroll = (self.macro_scroll as i64 + rows).clamp(0, last) as usize;
                    self.request_redraw();
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    /// Whether the pointer is over the **Help page**'s area.
    ///
    /// The page is drawn over the **terminal band**, so the band is its area —
    /// the same band the painter draws it in.
    pub(crate) fn pointer_over_help_page(&self) -> bool {
        let Some((x, y)) = self.cursor else {
            return false;
        };
        if !self.help_page_is_shown() {
            return false;
        }
        let band = self.layout_for(self.size_now()).terminal;
        x >= band.x && x < band.x + band.w && y >= band.y && y < band.y + band.h
    }
}
impl TerminalApp {
    /// The pane whose **Retry / Reconnect button** the point is on, if any.
    pub(crate) fn retry_button_hit(&self, x: f32, y: f32) -> Option<usize> {
        let (pane, row, col) = self.cell_under_pointer(self.size_now(), x, y)?;
        let p = self.panes.get(pane)?;
        let button = p.retry_button.as_ref()?;
        (!p.tab.connected
            && row.abs_diff(button.row) <= 1
            && col >= button.col_start
            && col < button.col_end)
            .then_some(pane)
    }

    /// The cell of the terminal the pointer is over: the pane, the row and the
    /// column, in **viewport** rows.
    ///
    /// The origins are the ones the **renderer** was given, so a click lands
    /// on the cell that is drawn there: the layout's terminal band for one
    /// pane, and the split's own halves for two.
    pub(crate) fn cell_under_pointer(
        &self,
        size: (u32, u32),
        x: f32,
        y: f32,
    ) -> Option<(usize, u16, u16)> {
        let cw = self.metrics.cell_width.max(1.0);
        let ch = self.metrics.cell_height.max(1.0);
        for (pane, (ox, oy)) in self.pane_grid_origins(size) {
            let Some(p) = self.panes.get(pane) else {
                continue;
            };
            let grid = p.session.terminal().grid();
            let col = ((x - ox) / cw).floor();
            let row = ((y - oy) / ch).floor();
            if col < 0.0 || row < 0.0 {
                continue;
            }
            let (col, row) = (col as u32, row as u32);
            if col >= grid.cols() as u32 || row >= grid.rows() as u32 {
                continue;
            }
            return Some((pane, row as u16, col as u16));
        }
        None
    }

    /// Where each visible pane's cell `(0, 0)` is, in window pixels.
    ///
    /// **The origins the renderer was given**, not a recomputation: the
    /// painter drew the grid there, and a second implementation of "where is
    /// the grid" is how a click lands on the wrong cell.
    pub(crate) fn pane_grid_origins(&self, size: (u32, u32)) -> Vec<(usize, (f32, f32))> {
        let l = self.layout_for(size);
        let panes = self.visible_panes(size);
        let count = panes.len();
        panes
            .iter()
            .map(|vp| {
                let inner = self.pane_inner(vp, &l, count);
                (vp.pane, (inner.x, inner.y))
            })
            .collect()
    }
}
