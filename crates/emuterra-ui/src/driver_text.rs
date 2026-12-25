//! The driver/debug text a capture page prints: the window's hit map and state, as
//! lines a driving script reads. Lives in the library (not the binary) so tests
//! can reach it.

/// The window's **own answers**, as the text a driving script reads: where
/// every control is, and what the window is showing.
///
/// ## Why the hit map and not a table of coordinates
///
/// Because the hit map is the window's **own** answer to "where is the `Sessions`
/// label" — the answer the click handler uses — so a script that clicks where
/// this file says the label is, clicks where the person would. A table of
/// coordinates written out by hand would be a second answer, and it would be
/// wrong the moment the font or the padding changed.
///
/// ## Why the state is in it too
///
/// Because a driver that clicks and reports a click is a driver that reports
/// its own intent: a driver can print "clicked
/// label=Sessions" for a window in which no menu had opened. The state lines
/// are the window's **own** answer to "what are you showing", so a script can
/// be told the difference between a click that was made and a click that did
/// something.
///
/// ## The format
///
/// One line per target, `kind x=… y=… w=… h=… name=…`, in the window's own
/// coordinates (the origin is the **client** area's top-left corner). `label`
/// is a menu-bar label, `row` a row of the open drop-down, `tab` a tab in the
/// strip (named by its **index**, because the Home tab has no title) and
/// `button` a button of the toolbar (which shares four names with the menu
/// bar's labels, and the two are different controls).
///
/// **The name is last** and not first, because a row's label may hold a space
/// ("Import from SSH config…") and a parser that split the line on spaces
/// would read half a name.
///
/// The state lines are `state …`: `focus` is where the keyboard is, `menu` the
/// open drop-down, `modal` the panel's title, `quick` the quick-connect row's
/// text, `tab` the active tab's index, `home` whether the Home tab is pinned,
/// `cursor` where the pointer is, `syntax` the definition the focused pane is
/// using (its **name**, so a run-time choice that is never written down is
/// still observable), `page` whether the Settings page is showing
/// (`page=settings`), `pagehits` how many hits its search has, and `note` the
/// status strip's sentence.
///
/// The **Syntax highlighting** submenu's rows are `contextsub`, beside the main
/// menu's `context`: the two are different menus with different labels, and a
/// driver that told them apart by an index would be reading a number rather
/// than the window's own answer.
///
/// ## The Settings page's seven kinds
///
/// `pagecat`, `pagerow`, `pagectl`, `pagebtn`, `pagesearch`, `pagehit` and
/// `pagereset`, each with the geometry `ci/button-sweep.sh`'s `centre()` reads.
/// A row's own three kinds name the **schema key** and carry `row=<index>`
/// *before* `name=` — `name=` stays last, because `centre()` and `names()` take
/// everything after it as the name. The index is the one `pagetext <index>
/// <text>` names, which is how a driver joins a row's text to its target when
/// the text is printed for every row and the target only for the rows on the
/// page.
// Renders the window's hit map and open menu rows as text for the capture page.
pub fn hit_map_text(window: &crate::app::TerminalApp) -> String {
    let map = window.hit_map();
    let rows = window.open_menu_rows();
    let mut out = String::new();
    hit_text_menus_and_sftp_tools(&mut out, &map, &rows);
    hit_text_sftp_pane(&mut out, window, &map);
    hit_text_tabs_and_toolbar(&mut out, window, &map);
    hit_text_tunnels_macros_and_shell(&mut out, window, &map);
    hit_text_tree_and_context_menu(&mut out, window, &map);
    hit_text_modal(&mut out, window, &map, "", true);
    if let Some((_client, dialog_map)) = window.dialog_hit_targets() {
        hit_text_modal(&mut out, window, &dialog_map, " window=dialog", false);
    }
    hit_text_settings_page(&mut out, window, &map);
    hit_text_files_page(&mut out, window, &map);
    hit_text_help_diagnostics_commands(&mut out, window, &map);
    hit_text_forms_and_notices(&mut out, window, &map);
    hit_text_regions(&mut out, window, &map);
    hit_text_state_line(&mut out, window);
    out
}

/// One region of [`hit_map_text`]: menus and sftp tools.
fn hit_text_menus_and_sftp_tools(
    out: &mut String,
    map: &crate::chrome::HitMap,
    rows: &[crate::menu_bar::MenuBarRow],
) {
    use crate::chrome::Hit;
    for spot in &map.menu {
        let (kind, name) = match spot.hit {
            crate::chrome::Hit::MenuItem(i) => (
                "label",
                crate::chrome::MENU_ITEMS.get(i).copied().unwrap_or(""),
            ),
            crate::chrome::Hit::MenuRow(i) => {
                ("row", rows.get(i).map(|r| r.label.as_str()).unwrap_or(""))
            }
            _ => continue,
        };
        out.push_str(&format!(
            "{kind} x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // The drop-down's rows are a list of their own in the hit map (the map's
    // own doc says why), so they are read from there and not from the bar's.
    for spot in &map.menu_rows {
        let crate::chrome::Hit::MenuRow(i) = spot.hit else {
            continue;
        };
        let name = rows.get(i).map(|r| r.label.as_str()).unwrap_or("");
        // The row's **action** is its stable id: a driver finds the row by it
        // in any language, and not by the words of one catalogue.
        let action = rows
            .get(i)
            .map(|r| format!("{:?}", r.action))
            .unwrap_or_default();
        out.push_str(&format!(
            "row x={:.1} y={:.1} w={:.1} h={:.1} name={name} action={action}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // The sidebar's search box, so a driver can click it: it is the one control
    // a picture of the box wants, and its band is the window's own answer.
    if let Some(spot) = &map.sidebar_filter {
        out.push_str(&format!(
            "hit x={:.1} y={:.1} w={:.1} h={:.1} name=SidebarSearch\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // The **SFTP pane's** rows and toolbar: the pane was drawn, clickable
    // and **undrivable** — the map carried its bands but the dump did not
    // name them, so a driver could not ask for a row by the name the server
    // wrote. The names are the pane's own: the file name for a row, the
    // button's full word for a tool.
    for spot in &map.sftp_tools {
        let Hit::SftpTool(tool) = spot.hit else {
            continue;
        };
        out.push_str(&format!(
            "sftptool x={:.1} y={:.1} w={:.1} h={:.1} name={} action={:?}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            tool.name(),
            tool
        ));
    }
    // The sidebar's path arrow and column headings, and the Files page's: a
    // driver clicks them by these names.
    for spot in &map.sftp_extras {
        let name = match spot.hit {
            Hit::SftpPathArrow => "PathArrow".to_string(),
            Hit::SftpHeader(i) => format!("Header{i}"),
            _ => continue,
        };
        out.push_str(&format!(
            "sftpextra x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    for spot in &map.files_hits {
        let side_word = |side: crate::transfer_queue::PaneSide| match side {
            crate::transfer_queue::PaneSide::Local => "Local",
            crate::transfer_queue::PaneSide::Remote => "Remote",
        };
        let name = match spot.hit {
            Hit::FilesPathArrow(side) => format!("PathArrow{}", side_word(side)),
            Hit::FilesHeader(side, i) => format!("Header{}{i}", side_word(side)),
            _ => continue,
        };
        out.push_str(&format!(
            "filespage x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
}

/// One region of [`hit_map_text`]: sftp pane.
fn hit_text_sftp_pane(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
) {
    use crate::chrome::Hit;
    if let Some(view) = window.sftp_pane_view() {
        for spot in &map.sftp_rows {
            let Hit::SftpRow(i) = spot.hit else { continue };
            let name = view.rows.get(i).map(|r| r.name.as_str()).unwrap_or("");
            out.push_str(&format!(
                "sftprow x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
                spot.band.x, spot.band.y, spot.band.w, spot.band.h
            ));
        }
    }
    // The **empty sidebar's two ways in**: *Import from SSH config…* and
    // *New session…*. They are two targets of one state, and a driver that
    // had to click a coordinate would be reading a second answer to "where
    // is the action" — the rule this function exists for.
    for (spot, name) in [
        (map.sidebar_empty.as_ref(), "SidebarEmpty"),
        (map.sidebar_empty_new.as_ref(), "SidebarEmptyNew"),
    ] {
        if let Some(spot) = spot {
            out.push_str(&format!(
                "hit x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
                spot.band.x, spot.band.y, spot.band.w, spot.band.h
            ));
        }
    }
    // The **tab strip**, so a driver can click a tab: the Home tab is the
    // first one and a picture of the Home page wants it.
    //
    // The name is the tab's **index** and not its title, because the Home
    // tab has no title at all — it is an icon and nothing else — and a driver
    // that matched on a title would never find it.
}

/// A text on one line: the capture page is line-oriented.
fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

/// One region of [`hit_map_text`]: tabs and toolbar.
fn hit_text_tabs_and_toolbar(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
) {
    use crate::chrome::Hit;
    for spot in &map.tabs {
        let crate::chrome::Hit::Tab(index) = spot.hit else {
            continue;
        };
        out.push_str(&format!(
            "tab x={:.1} y={:.1} w={:.1} h={:.1} name={index}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // The **toolbar's** buttons, so a driver can click one. They have their
    // own line and their own name, because four of them share a name with a
    // menu-bar label ("Sessions", "View", "Settings", "Help") and the two
    // are **different controls**.
    for spot in &map.toolbar {
        let crate::chrome::Hit::ToolbarButton(i) = spot.hit else {
            continue;
        };
        let Some(name) = window.menu_or_toolbar_label(crate::chrome::ChromeSource::Toolbar, i)
        else {
            continue;
        };
        out.push_str(&format!(
            "button x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // ── the rest of the controls, for the mouse-only sweep ──
    //
    // The lines above were enough for the two captures that existed when this
    // function was written. `ci/button-sweep.sh` clicks **every** control of the
    // phase, so the map has to carry every target the window's own
    // `chrome::HitMap` holds — and only the map knows where a control is.
    //
    // A name is the label a person reads where one exists; the panel's buttons
    // carry their **key** as well, because that is what the click handler
    // answers with. A row's text is the panel's own projection
    // (`ModalRow::text`), which is what makes a select's step observable.
    for spot in &map.side_tabs {
        let Hit::SideTab(tab) = spot.hit else {
            continue;
        };
        out.push_str(&format!(
            "side x={:.1} y={:.1} w={:.1} h={:.1} name={}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            tab.label()
        ));
    }
    for spot in &map.tab_closes {
        let Hit::TabClose(index) = spot.hit else {
            continue;
        };
        out.push_str(&format!(
            "tabclose x={:.1} y={:.1} w={:.1} h={:.1} name={index}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // The **tunnels panel**'s rows and the action of each, and its empty
    // state's *Add a tunnel…*. A mouse-only driver clicks them, and
    // the geometry is the window's own: a driver that had to recompute a row's
    // band would be reading a second answer to "where is the row".
}

/// One region of [`hit_map_text`]: tunnels macros and shell.
fn hit_text_tunnels_macros_and_shell(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
) {
    use crate::chrome::Hit;
    let tunnel_texts = window.tunnel_rows();
    for (index, spot) in map.tunnel_rows.iter().enumerate() {
        let action = match spot.action.hit {
            Hit::TunnelAction(_, action) => action.label(),
            _ => "",
        };
        out.push_str(&format!(
            "tunnelrow x={:.1} y={:.1} w={:.1} h={:.1} name={index} label={} state={} action={}\n",
            spot.text.band.x,
            spot.text.band.y,
            spot.text.band.w,
            spot.text.band.h,
            one_line(tunnel_texts.get(index).map_or("", String::as_str)),
            spot.view.state.as_str(),
            action
        ));
        out.push_str(&format!(
            "tunnelaction x={:.1} y={:.1} w={:.1} h={:.1} name={index}:{} label={}\n",
            spot.action.band.x,
            spot.action.band.y,
            spot.action.band.w,
            spot.action.band.h,
            action,
            one_line(tunnel_texts.get(index).map_or("", String::as_str))
        ));
    }
    if let Some(spot) = &map.tunnel_add {
        out.push_str(&format!(
            "tunneladd x={:.1} y={:.1} w={:.1} h={:.1} name=Add a tunnel…\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // The **macros panel**'s rows and its four actions.
    let macro_selected = window.macro_selected();
    for (index, spot) in map.macro_rows.iter().enumerate() {
        let name = window.macro_names().get(index).map_or("", String::as_str);
        let selected = if macro_selected == Some(index) {
            "1"
        } else {
            "0"
        };
        out.push_str(&format!(
            "macrorow x={:.1} y={:.1} w={:.1} h={:.1} name={index} label={} selected={selected}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            one_line(name)
        ));
    }
    for spot in &map.macro_actions {
        let Hit::MacroAction(action) = spot.hit else {
            continue;
        };
        out.push_str(&format!(
            "macroaction x={:.1} y={:.1} w={:.1} h={:.1} name={} label={}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            action.label(),
            action.label()
        ));
    }
    if let Some(spot) = &map.new_tab {
        out.push_str(&format!(
            "newtab x={:.1} y={:.1} w={:.1} h={:.1} name=NewTab\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    if let Some(spot) = &map.shell_choice {
        let label = window
            .local_shell_choices
            .get(window.local_shell_choice_selected)
            .and_then(|choice| choice.label_key.map(|key| emuterra_session::tr!(key)))
            .or_else(|| {
                window
                    .local_shell_choices
                    .get(window.local_shell_choice_selected)
                    .and_then(|choice| choice.label.clone())
            })
            .unwrap_or_else(|| emuterra_session::tr!("local-shell.default"));
        out.push_str(&format!(
            "button x={:.1} y={:.1} w={:.1} h={:.1} name=ShellChoice label={}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            one_line(&label)
        ));
    }
    for spot in &map.shell_options {
        let Hit::ShellOption(index) = spot.hit else {
            continue;
        };
        let Some(choice) = window.local_shell_choices.get(index) else {
            continue;
        };
        let label = choice
            .label_key
            .map(|key| emuterra_session::tr!(key))
            .or_else(|| choice.label.clone())
            .unwrap_or_default();
        out.push_str(&format!(
            "row x={:.1} y={:.1} w={:.1} h={:.1} name=ShellOption{index} label={}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            one_line(&label)
        ));
    }
}

/// One region of [`hit_map_text`]: tree and context menu.
fn hit_text_tree_and_context_menu(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
) {
    use crate::chrome::Hit;
    for spot in &map.tree_rows {
        let Hit::TreeRow(index) = spot.hit else {
            continue;
        };
        let (label, kind) = window
            .tree()
            .get(index)
            .map(|r| {
                let kind = match r.kind {
                    crate::chrome::RowKind::Folder { expanded: true } => "folder-expanded",
                    crate::chrome::RowKind::Folder { expanded: false } => "folder-collapsed",
                    crate::chrome::RowKind::Session => "session",
                    crate::chrome::RowKind::Local => "local",
                    crate::chrome::RowKind::Serial => "serial",
                };
                (r.label.as_str(), kind)
            })
            .unwrap_or(("", "unknown"));
        out.push_str(&format!(
            "tree x={:.1} y={:.1} w={:.1} h={:.1} name={} kind={}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            one_line(label),
            kind
        ));
    }
    // The open menu of the **tree**: its rows are a target list of their own,
    // and the sweep clicks each of them.
    //
    // The **Syntax highlighting** submenu's rows are in the same map's
    // `context_rows` and get a line of their own, `contextsub`: the main
    // menu's rows are named `context`, and a driver that had to tell the two
    // apart by their index would be reading a number this file invented rather
    // than the window's own answer. The **label** is the submenu's own
    // (`Name=` of a user definition), which is what a person clicks.
    let context = window.context_menu().unwrap_or(&[]);
    let submenu = window.syntax_submenu_items();
    for spot in &map.context_rows {
        match spot.hit {
            Hit::ContextItem(index) => {
                let label = context
                    .get(index)
                    .map(|item| {
                        emuterra_session::i18n::split_marker(&emuterra_session::tr!(item.label_key))
                            .text
                    })
                    .unwrap_or_default();
                out.push_str(&format!(
                    "context x={:.1} y={:.1} w={:.1} h={:.1} name={}\n",
                    spot.band.x,
                    spot.band.y,
                    spot.band.w,
                    spot.band.h,
                    one_line(&label)
                ));
            }
            Hit::ContextSubItem(index) => {
                let label = submenu
                    .get(index)
                    .map(|item| item.label.as_str())
                    .unwrap_or("");
                out.push_str(&format!(
                    "contextsub x={:.1} y={:.1} w={:.1} h={:.1} name={}\n",
                    spot.band.x,
                    spot.band.y,
                    spot.band.w,
                    spot.band.h,
                    one_line(label)
                ));
            }
            _ => {}
        }
    }
    // The panel's targets: its buttons (by key and label), a select's two
    // arrows, a list's items and every focusable row.
}

/// The items of a panel's navigation list, one line each: where the item stands, whether
/// it is the selected one, and its label (`modalnav ... selected=true name=row:index label=`).
pub fn modal_nav_text(rows: &[crate::modal::ModalRow], map: &crate::chrome::HitMap) -> String {
    use crate::chrome::Hit;
    let mut out = String::new();
    for spot in &map.modal_buttons {
        let Hit::ModalListItem { row, index } = spot.hit else {
            continue;
        };
        let Some(crate::modal::ModalRow::Nav { items, selected }) = rows.get(row) else {
            continue;
        };
        out.push_str(&format!(
            "modalnav x={:.1} y={:.1} w={:.1} h={:.1} selected={} name={row}:{index} label={}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            *selected == index,
            one_line(items.get(index).map_or("", String::as_str))
        ));
    }
    out
}

/// One region of [`hit_map_text`]: modal.
fn hit_text_modal(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
    marker: &str,
    rows_out: bool,
) {
    use crate::chrome::Hit;
    let buttons = window.modal_buttons();
    let rows = window.modal_rows();
    for spot in &map.modal_buttons {
        match spot.hit {
            Hit::ModalButton(ordinal) => {
                let (_, row, key) = buttons
                    .iter()
                    .find(|(n, _, _)| *n == ordinal)
                    .cloned()
                    .unwrap_or((ordinal, 0, String::new()));
                let label = rows
                    .get(row)
                    .and_then(|r| match r {
                        crate::modal::ModalRow::Buttons { buttons, .. } => buttons
                            .iter()
                            .find(|b| b.key == key)
                            .map(|b| b.label.as_str()),
                        _ => None,
                    })
                    .unwrap_or("");
                out.push_str(&format!(
                    "modal x={:.1} y={:.1} w={:.1} h={:.1}{marker} name={key} label={}\n",
                    spot.band.x,
                    spot.band.y,
                    spot.band.w,
                    spot.band.h,
                    one_line(label)
                ));
            }
            Hit::ModalSelect { row } => {
                out.push_str(&format!(
                    "modalsel x={:.1} y={:.1} w={:.1} h={:.1}{marker} name={row}\n",
                    spot.band.x, spot.band.y, spot.band.w, spot.band.h
                ));
            }
            // The **session sheet's** four tabs: a target of its own each,
            // named by the tab the painter draws, and the **shown** one marked
            // — so a driving script can click a tab and read which one the
            // sheet is on, without a second answer about the sheet's state.
            //
            // The `selected=` field is written **before** `name=`, because the
            // sweep's `centre()` takes everything after `name=` as the name.
            Hit::SheetTab(index) => {
                let (label, shown) = rows
                    .iter()
                    .find_map(|row| match row {
                        crate::modal::ModalRow::Tabs {
                            labels, selected, ..
                        } => Some((
                            labels.get(index).map(String::as_str).unwrap_or(""),
                            *selected == index,
                        )),
                        _ => None,
                    })
                    .unwrap_or(("", false));
                out.push_str(&format!(
                    "sheettab x={:.1} y={:.1} w={:.1} h={:.1} selected={} name={}\n",
                    spot.band.x,
                    spot.band.y,
                    spot.band.w,
                    spot.band.h,
                    shown,
                    one_line(label)
                ));
            }
            // The strip's **arrows**: named for the same reason the tabs are
            // — a driver that cannot name them can only type a coordinate,
            // and a coordinate is the second answer this dump exists to
            // forbid. They exist only while the strip overflows, the hit
            // map's own rule.
            Hit::SheetPrev => {
                out.push_str(&format!(
                    "sheetprev x={:.1} y={:.1} w={:.1} h={:.1} name=previous\n",
                    spot.band.x, spot.band.y, spot.band.w, spot.band.h
                ));
            }
            Hit::SheetNext => {
                out.push_str(&format!(
                    "sheetnext x={:.1} y={:.1} w={:.1} h={:.1} name=next\n",
                    spot.band.x, spot.band.y, spot.band.w, spot.band.h
                ));
            }
            // The panel's **title bar** and its **close** control: a driver
            // drags the bar and clicks the close, and neither may be driven
            // from a coordinate typed into a script. The sweep's
            // drag-and-close row is the input-path proof of the same two bands
            // `tests/modal_position.rs` pins.
            Hit::ModalTitleBar => {
                out.push_str(&format!(
                    "modaltitlebar x={:.1} y={:.1} w={:.1} h={:.1} name=titlebar\n",
                    spot.band.x, spot.band.y, spot.band.w, spot.band.h
                ));
            }
            Hit::ModalClose => {
                out.push_str(&format!(
                    "modalclose x={:.1} y={:.1} w={:.1} h={:.1} name=close\n",
                    spot.band.x, spot.band.y, spot.band.w, spot.band.h
                ));
            }
            _ => {}
        }
    }
    out.push_str(&modal_nav_text(rows, map));
    for spot in &map.modal_buttons {
        let Hit::ModalListItem { row, index } = spot.hit else {
            continue;
        };
        if matches!(rows.get(row), Some(crate::modal::ModalRow::Nav { .. })) {
            continue;
        }
        let label = rows
            .get(row)
            .and_then(|r| match r {
                crate::modal::ModalRow::List { items, .. } => {
                    items.get(index).map(|i| i.label.as_str())
                }
                _ => None,
            })
            .unwrap_or("");
        out.push_str(&format!(
            "modallist x={:.1} y={:.1} w={:.1} h={:.1}{marker} name={row}:{index} label={}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            one_line(label)
        ));
    }
    for spot in &map.modal_buttons {
        let Hit::ModalRow(row) = spot.hit else {
            continue;
        };
        out.push_str(&format!(
            "modalrow x={:.1} y={:.1} w={:.1} h={:.1}{marker} name={row}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    if rows_out {
        for (index, row) in rows.iter().enumerate() {
            out.push_str(&format!("panelrow {index} {}\n", one_line(&row.text())));
        }
    }
    // ── the Settings **page**'s controls ──────────────────
    //
    // Sixteen clickable kinds — `pagecat`, `pagerow`, `pagectl`, `pagebtn`,
    // `pagesearch`, `pagesearchclear`, `pagekeybindings`, `pagehit`,
    // `pagereset`, the colour sheet's own five (`colourchip`, `colourhue`,
    // `coloursquare`, `colourhex`, `colourbtn`) and the page's **scrollbar**
    // four (`pagescroll`, `pagescrollup`, `pagescrolldown`, `pagescrollthumb`)
    // — each with the geometry
    // `ci/button-sweep.sh`'s `centre()` reads, and each named by what the click
    // names: the category's identifier, the schema key, the button's word, or
    // `search`. The names come from the window, because the hit carries an
    // **index** into the page's drawn order (`Hit::PageRow`) and a dump that
    // turned the index into a key itself would be a second answer to "which row
    // is row 7".
    //
    // `pagehit` and `pagereset` are easy to leave out: a
    // hit row is a click like any other, and a Reset is drawn only while the row
    // differs from its default — so the sweep has to make one differ before it
    // can click it.
    //
    // The five **colour** kinds (settings-input plan **T4**, named for the sweep
    // and the gallery by **T9**) join the list because the sheet is opened by a
    // click on the row's swatch and closed by one of the foot's three buttons:
    // a driver that cannot name them can only guess a coordinate, and a guessed
    // coordinate is the second answer this dump exists to forbid. Four of the
    // five exist **only while the sheet is drawn** — `pagereset`'s own rule —
    // and the chip carries its row's schema key, so one row is one name.
    //
    // The page's **scrollbar** four are named for the same reason the colour
    // kinds are: at a narrow size (800×600) the page **scrolls**, and the
    // rows below the fold — the accent row's swatch, for one — have no band
    // to click until the page is scrolled. The arrows are real targets (the
    // window answers a click on them), so a driver that cannot name them can
    // only type a coordinate, and a coordinate is the second answer this dump
    // exists to forbid. The rail and the thumb are named too: they are drawn
    // and they are targets, and a target the dump does not name is a target
    // no driver may reach.
    //
    // The page's **fingerprint** is `pagetext`, a line of its own the way
    // `panelrow` is separate from `modalrow`: what each row shows, which is how a
    // driving script sees a value change.
}

/// One region of [`hit_map_text`]: settings page.
fn hit_text_settings_page(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
) {
    use crate::chrome::Hit;
    let page_rows = window.settings_page_rows();
    let page_hits = window.settings_page_hits();
    let page_row_name =
        |index: usize| -> &str { page_rows.get(index).map(|(key, _)| *key).unwrap_or("") };
    // The **sheet's own row**. While the sheet is open the page's rows are not
    // targets at all — the sheet owns the pointer — so the `pagerow` line that
    // normally joins a schema key to its `pagetext` index is not there. The four
    // sheet kinds therefore carry the row they opened on, the same fact the
    // status strip's note says in words.
    let colour_row = window
        .settings_page()
        .colour
        .as_ref()
        .and_then(|sheet| page_rows.iter().position(|(key, _)| *key == sheet.key));
    let colour_key = colour_row.and_then(|index| page_rows.get(index).map(|(key, _)| *key));
    for (index, (_, text)) in page_rows.iter().enumerate() {
        out.push_str(&format!("pagetext {index} {}\n", one_line(text)));
    }
    for spot in &map.settings_hits {
        let (kind, row, name) = match spot.hit {
            Hit::PageCategory(index) => (
                "pagecat",
                None,
                emuterra_session::sections::SECTIONS
                    .get(index)
                    .copied()
                    .unwrap_or(""),
            ),
            Hit::PageRow(index) => ("pagerow", Some(index), page_row_name(index)),
            Hit::PageControl(index) => ("pagectl", Some(index), page_row_name(index)),
            Hit::PageReset(index) => ("pagereset", Some(index), page_row_name(index)),
            Hit::PageColourChip(index) => ("colourchip", Some(index), page_row_name(index)),
            Hit::PageColourHue => ("colourhue", colour_row, "hue"),
            Hit::PageColourSquare => ("coloursquare", colour_row, "square"),
            Hit::PageColourHex => ("colourhex", colour_row, "hex"),
            Hit::PageColourButton(button) => ("colourbtn", colour_row, button.name()),
            Hit::PageScrollUp => ("pagescrollup", None, "up"),
            Hit::PageScrollDown => ("pagescrolldown", None, "down"),
            Hit::PageScroll => ("pagescroll", None, "rail"),
            Hit::PageScrollThumb => ("pagescrollthumb", None, "thumb"),
            Hit::PageSearch => ("pagesearch", None, "search"),
            Hit::PageSearchClear => ("pagesearchclear", None, "clear"),
            Hit::PageKeybindings => ("pagekeybindings", None, "keybindings"),
            Hit::PageHit(index) => ("pagehit", None, page_hits.get(index).copied().unwrap_or("")),
            Hit::SettingsButton(button) => ("pagebtn", None, button.name()),
            _ => continue,
        };
        // A row's own targets carry its **index** (`row=`), which is the index
        // `pagetext <index> <text>` names: without it a driver can see the text
        // and the target and cannot join them, because the text is printed for
        // every row and the target only for the rows on the page.
        //
        // The field is written **before** `name=`, and `name=` is last, because
        // the sweep's `centre()` and `names()` take everything after `name=` up
        // to ` label=` or ` kind=` as the name — a field after it would become
        // part of the name and no target would ever be found.
        let row = row.map(|row| format!(" row={row}")).unwrap_or_default();
        // The sheet's four kinds name the row they belong to **by key** as well,
        // so a driver can join the target and the row's text while the sheet is
        // the only page thing on screen. The field comes **before** `name=`, for
        // the reason above.
        let key = match spot.hit {
            Hit::PageColourHue
            | Hit::PageColourSquare
            | Hit::PageColourHex
            | Hit::PageColourButton(_) => colour_key
                .map(|key| format!(" key={key}"))
                .unwrap_or_default(),
            _ => String::new(),
        };
        out.push_str(&format!(
            "{kind} x={:.1} y={:.1} w={:.1} h={:.1}{row}{key} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // ── the **Files page** ───────────────────────────────
    //
    // Six clickable kinds — `filesrow`, `filespath`, `filestool`, `filesqueue`,
    // `filesqueuebtn` and `filesanswer` — each with the geometry
    // `ci/button-sweep.sh`'s `centre()` reads, and each named by what the
    // click names.
    //
    // The names come from the window, because the hits carry an **index** into
    // the page's drawn order and a dump that turned the index into a name
    // itself would be a second answer to "which row is row 7" .
    //
    // The page's **fingerprint** is `filetext`, a line of its own the way
    // `panelrow` is separate from `modalrow`: what the page shows, which is
    // how a driving script sees the queue's rows change.
}

/// One region of [`hit_map_text`]: files page.
fn hit_text_files_page(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
) {
    use crate::chrome::Hit;
    let files = window.files_page_model();
    for spot in &map.files_hits {
        let (kind, name) = match spot.hit {
            Hit::FilesRow(side, index) => (
                "filesrow",
                format!(
                    "{}:{index}",
                    match side {
                        crate::transfer_queue::PaneSide::Local => "local",
                        crate::transfer_queue::PaneSide::Remote => "remote",
                    }
                ),
            ),
            Hit::FilesPath(side) => (
                "filespath",
                match side {
                    crate::transfer_queue::PaneSide::Local => "local",
                    crate::transfer_queue::PaneSide::Remote => "remote",
                }
                .to_string(),
            ),
            Hit::FilesTool(side, tool) => (
                "filestool",
                format!(
                    "{}:{}",
                    if side == crate::transfer_queue::PaneSide::Local {
                        "local"
                    } else {
                        "remote"
                    },
                    tool.name()
                ),
            ),
            Hit::FilesQueueRow(index) => {
                // The row's **id** and not its index: the id is the fact the
                // queue's own buttons act on.
                //
                // The page's rows and the page's hits are made from the **same**
                // model in the same frame, so the id is always there. The
                // fallback says so rather than naming the index as if it were
                // the id: a name that is not the id would be a click on the
                // wrong row.
                let name = match files.as_ref().and_then(|page| page.queue.get(index)) {
                    Some(row) => row.id.to_string(),
                    None => format!("index:{index}"),
                };
                ("filesqueue", name)
            }
            Hit::FilesQueueButton(key) => ("filesqueuebtn", key.to_string()),
            Hit::FilesQueueAnswer(id, answer) => ("filesanswer", format!("{id}:{}", answer.name())),
            Hit::FilesQueueApplyToAll(id) => ("filesapplyall", id.to_string()),
            Hit::FilesRowAction(id, action) => {
                ("filesrowaction", format!("{id}-{}", action.index()))
            }
            _ => continue,
        };
        out.push_str(&format!(
            "{kind} x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    if let Some(page) = files.as_ref() {
        out.push_str(&format!(
            "filetext localpath {}\n",
            one_line(&page.local_path)
        ));
        out.push_str(&format!(
            "filetext remotepath {}\n",
            one_line(&page.remote_path)
        ));
        for (index, row) in page.local.iter().enumerate() {
            out.push_str(&format!(
                "filetext localrow {index} {}\n",
                one_line(&row.name)
            ));
        }
        for (index, row) in page.remote.iter().enumerate() {
            out.push_str(&format!(
                "filetext remoterow {index} {}\n",
                one_line(&row.name)
            ));
        }
        for (index, row) in page.queue.iter().enumerate() {
            out.push_str(&format!(
                "filetext queuerow {index} {}\n",
                one_line(&row.text())
            ));
        }
        out.push_str(&format!(
            "filetext aggregate {}\n",
            one_line(&page.aggregate)
        ));
        for state in [
            page.local_empty.as_ref(),
            page.remote_empty.as_ref(),
            page.queue_empty.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            out.push_str(&format!("filetext empty {}\n", one_line(&state.sentence)));
        }
    }
    // The **drag between the panes**: the pane the dragged
    // row would land in, while the button is down. The line is the window's
    // own answer to "where would this go", so a driver can read it instead
    // of guessing the place from a picture.
    if let Some(side) = window.files_drag_target() {
        out.push_str(&format!(
            "filetext dragtarget {}\n",
            match side {
                crate::transfer_queue::PaneSide::Local => "local",
                crate::transfer_queue::PaneSide::Remote => "remote",
            }
        ));
    }
    // ── the **Help page** ─────────────────────────────────
    //
    // Three clickable kinds — `helpsearch`, `helprow` and `helpabout` — each
    // with the geometry `ci/button-sweep.sh`'s `centre()` reads, and each
    // named by what the click names.
    //
    // The page's **fingerprint** is `helptext`, a line of its own the way
    // `panelrow` is separate from `modalrow`: what the page shows, which is
    // how a driving script sees the search filter the rows.
}

/// One region of [`hit_map_text`]: help diagnostics commands.
fn hit_text_help_diagnostics_commands(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
) {
    use crate::chrome::Hit;
    let help = window.help_page_model();
    for spot in &map.help_hits {
        let (kind, name) = match spot.hit {
            Hit::HelpSearch => ("helpsearch", "search".to_string()),
            Hit::HelpRow(index) => ("helprow", index.to_string()),
            Hit::HelpAbout => ("helpabout", "about".to_string()),
            _ => continue,
        };
        out.push_str(&format!(
            "{kind} x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    if let Some(page) = help.as_ref() {
        out.push_str(&format!(
            "helptext query {}\n",
            one_line(page.query.value())
        ));
        for (index, row) in page.rows.iter().enumerate() {
            out.push_str(&format!("helptext row {index} {}\n", one_line(&row.action)));
        }
        out.push_str(&format!(
            "helptext shown {}\n",
            page.lines
                .iter()
                .map(|entry| match entry {
                    crate::help_page::HelpLine::Section(section) => {
                        format!("section:{section}")
                    }
                    crate::help_page::HelpLine::Row(index) => index.to_string(),
                    crate::help_page::HelpLine::AboutHeading(index) => {
                        format!("about-heading:{index}")
                    }
                    crate::help_page::HelpLine::AboutFact(index) => {
                        format!("about:{index}")
                    }
                })
                .collect::<Vec<_>>()
                .join(",")
        ));
        out.push_str(&format!("helptext scroll {}\n", page.scroll));
        out.push_str(&format!(
            "helptext selected {}\n",
            page.selected
                .map(|index| index.to_string())
                .unwrap_or_default()
        ));
    }
    // ── the **Diagnostics page** ───────────────────────────
    //
    // Three clickable kinds — `diagnosticsrow`, `diagnosticsopen` and
    // `diagnosticscopy` — each with the geometry `ci/button-sweep.sh`'s
    // `centre()` reads, and each named by what the click names.
    //
    // The page's **fingerprint** is `diagnosticstext`, a line of its own the
    // way `panelrow` is separate from `modalrow`: what the page shows, which
    // is how a driving script sees the findings.
    let diagnostics = window.diagnostics_page_model();
    for spot in &map.diagnostics_hits {
        let (kind, name) = match spot.hit {
            Hit::DiagnosticsRow(index) => ("diagnosticsrow", index.to_string()),
            Hit::DiagnosticsOpen => ("diagnosticsopen", "open".to_string()),
            Hit::DiagnosticsCopy => ("diagnosticscopy", "copy".to_string()),
            _ => continue,
        };
        out.push_str(&format!(
            "{kind} x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    if let Some(page) = diagnostics.as_ref() {
        out.push_str(&format!(
            "diagnosticstext summary {}\n",
            one_line(&page.summary)
        ));
        for (index, row) in page.rows.iter().enumerate() {
            out.push_str(&format!(
                "diagnosticstext row {index} {}\n",
                one_line(row.columns.first().map(String::as_str).unwrap_or_default())
            ));
        }
        out.push_str(&format!(
            "diagnosticstext selected {}\n",
            page.selected
                .map(|index| index.to_string())
                .unwrap_or_default()
        ));
    }
    // ── the **Commands page** ─────────────────────────────
    //
    // One clickable kind — `commandsrow` — with the geometry
    // `ci/button-sweep.sh`'s `centre()` reads, and named by what the click
    // names.
    //
    // The page's **fingerprint** is `commandstext`, a line of its own the way
    // `panelrow` is separate from `modalrow`: what the page shows, which is
    // how a driving script sees the history.
    let commands = window.commands_page_model();
    for spot in &map.commands_hits {
        let (kind, name) = match spot.hit {
            Hit::CommandsRow(index) => ("commandsrow", index.to_string()),
            _ => continue,
        };
        out.push_str(&format!(
            "{kind} x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    if let Some(page) = commands.as_ref() {
        out.push_str(&format!(
            "commandstext summary {}\n",
            one_line(&page.summary)
        ));
        for (index, row) in page.rows.iter().enumerate() {
            out.push_str(&format!(
                "commandstext row {index} {}\n",
                one_line(row.columns.first().map(String::as_str).unwrap_or_default())
            ));
        }
        out.push_str(&format!(
            "commandstext selected {}\n",
            page.selected
                .map(|index| index.to_string())
                .unwrap_or_default()
        ));
    }
    // ── the **form page** ──────────────────────────────
    //
    // Four clickable kinds — `formrow`, `formbutton`, `formstep` and
    // `formitem` — each with the geometry `ci/button-sweep.sh`'s `centre()`
    // reads, and each named by what the click names.
    //
    // They are the page's own targets and not the panel's: the page is not a
    // dialog, and the hit map says so.
}

/// One region of [`hit_map_text`]: forms and notices.
fn hit_text_forms_and_notices(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
) {
    let buttons = window.modal_buttons();
    let rows = window.modal_rows();
    use crate::chrome::Hit;
    for spot in &map.form_hits {
        let (kind, name, label, key) = match spot.hit {
            crate::chrome::Hit::FormRow(index) => {
                // The row's **key** when it has one: a driver names a row by
                // what it **is** (`checklist:web-2` is the checklist's row,
                // `web-2` the manager's), and only the key says which list a
                // row belongs to — the manager's page holds two lists.
                let key = rows
                    .get(index)
                    .and_then(|r| match r {
                        crate::modal::ModalRow::Input { key, .. }
                        | crate::modal::ModalRow::Select { key, .. }
                        | crate::modal::ModalRow::Choice { key, .. }
                        | crate::modal::ModalRow::List { key, .. }
                        | crate::modal::ModalRow::Link { key, .. } => Some(key.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                ("formrow", index.to_string(), String::new(), key)
            }
            crate::chrome::Hit::FormButton(ordinal) => {
                // The button is named by its **key** and not by its ordinal:
                // a driver names a control by what it **does** (*Import*,
                // *Close*), and the sheet's own buttons are named that way
                // already. The label is beside it, so a driver can read the
                // word the person sees.
                let (_, row, key) = buttons
                    .iter()
                    .find(|(n, _, _)| *n == ordinal)
                    .cloned()
                    .unwrap_or((ordinal, 0, String::new()));
                let label = rows
                    .get(row)
                    .and_then(|r| match r {
                        crate::modal::ModalRow::Buttons { buttons, .. } => buttons
                            .iter()
                            .find(|b| b.key == key)
                            .map(|b| b.label.as_str()),
                        _ => None,
                    })
                    .unwrap_or("");
                ("formbutton", key, label.to_string(), String::new())
            }
            crate::chrome::Hit::FormSelect { row } => {
                ("formselect", format!("{row}"), String::new(), String::new())
            }
            crate::chrome::Hit::FormListItem { row, index } => (
                "formitem",
                format!("{row} {index}"),
                String::new(),
                String::new(),
            ),
            _ => continue,
        };
        // The key and the name are **one line** each: a key with a newline in
        // it would break the map's own format, and the map is read by a
        // driver.
        let key = one_line(&key);
        let name = one_line(&name);
        out.push_str(&format!(
            "{kind} x={:.1} y={:.1} w={:.1} h={:.1} key={key} name={name} label={}\n",
            spot.band.x,
            spot.band.y,
            spot.band.w,
            spot.band.h,
            one_line(&label)
        ));
    }
    // ── the **page's close control** ─────────────────────
    //
    // One clickable kind — `pageclose` — with the geometry
    // `ci/button-sweep.sh`'s `centre()` reads, and named by what the click
    // names.
    //
    // It is **one** line for the whole window: only one page shows at a time,
    // and the rule is the same for all of them.
    if let Some(spot) = &map.page_close {
        out.push_str(&format!(
            "pageclose x={:.1} y={:.1} w={:.1} h={:.1} name=close\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // ── the **notices** ────────────────────────────────────
    //
    // One clickable kind — `notice` — with the geometry `ci/button-sweep.sh`'s
    // `centre()` reads, and named by what the click names.
    for spot in &map.notices_hits {
        let (kind, name) = match spot.hit {
            Hit::Notice(index) => ("notice", index.to_string()),
            _ => continue,
        };
        out.push_str(&format!(
            "{kind} x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            spot.band.x, spot.band.y, spot.band.w, spot.band.h
        ));
    }
    // The **regions** a driver may need to click on purpose (the tree's empty
    // space): the window's own layout at its real size, not a coordinate in a
    // script. `sidebar` is the tree's band; `window` is the whole client.
}

/// One region of [`hit_map_text`]: regions.
fn hit_text_regions(
    out: &mut String,
    window: &crate::app::TerminalApp,
    map: &crate::chrome::HitMap,
) {
    let layout = window.layout_for(window.window_size());
    // The terminal band as well, so a sweep can right-click **inside the
    // terminal** without a coordinate typed into the script — the context menu
    // these rows belong to is the terminal's.
    for (name, band) in [
        ("sidebar", layout.sidebar),
        ("terminal", layout.terminal),
        ("window", layout.window),
    ] {
        out.push_str(&format!(
            "region x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
            band.x, band.y, band.w, band.h
        ));
    }
    // The search bar's two switches, so a driving script can click one and
    // read the window's **own** answer about the mode it is in.
    for (spot, name) in [
        (map.search_regex.as_ref(), "regex"),
        (map.search_case.as_ref(), "case"),
    ] {
        if let Some(spot) = spot {
            out.push_str(&format!(
                "searchswitch x={:.1} y={:.1} w={:.1} h={:.1} name={name}\n",
                spot.band.x, spot.band.y, spot.band.w, spot.band.h
            ));
        }
    }
}

/// One region of [`hit_map_text`]: state line.
fn hit_text_state_line(out: &mut String, window: &crate::app::TerminalApp) {
    let selected = window
        .selected_row()
        .and_then(|i| window.tree().get(i).map(|r| r.label.clone()))
        .unwrap_or_default();
    out.push_str(&format!(
        "state focus={:?} menu={} modal={} quick={} tab={} home={} cursor={:?} side={:?} tree={} treecount={} sidebar={} tabcount={} panes={} broadcast={} modalrows={} page={} pagecat={} pagehits={} files={} help={} diagnostics={} commands={} notices={} regex={} case={} syntax={} sheet={} note={} grid={}\n",
        window.focus(),
        window.open_menu_label().unwrap_or(""),
        window.modal_title(),
        window.filter_field().value(),
        window.active_tab(),
        window.home_tab(),
        window.cursor,
        window.side_tab(),
        one_line(&selected),
        window.tree().len(),
        window.sidebar_is_collapsed(),
        window.tab_count(),
        window.pane_count(),
        // The broadcast's flag: the toolbar's *MultiExec* and the chord
        // `terminal.broadcast_key` both toggle it, and the sweep's own reset
        // asks this line whether it has to turn the mode off again.
        window.broadcast_is_on(),
        window.modal_rows().len(),
        window.settings_page_state(),
        // The page's **category**, so a driver can see **where** the page is:
        // the sheet's link names a place, and a link that cannot be proved to
        // have gone there is a link that cannot be checked.
        window.settings_page_category().unwrap_or_default(),
        window.settings_page_hit_count(),
        // The **Files page**'s own state: a driver has to be able to see
        // that the page is what is showing, the way the Settings page's
        // `page=settings` says it.
        window.files_page_state(),
        // The **Help page**'s own state: a driver has to be able to see
        // that the page is what is showing, the way the Settings page's
        // `page=settings` says it.
        window.help_page_state(),
        // The **Diagnostics page**'s own state: the same shape, for the
        // same reason.
        window.diagnostics_page_state(),
        // The **Commands page**'s own state: the same shape, for the same
        // reason.
        window.commands_page_state(),
        // The **notices**: how many are on the screen.
        window.notices().len(),
        window.search_regex_enabled(),
        window.search_case_sensitive_enabled(),
        // The definition the **focused pane** is using: the submenu's choice
        // changes this pane and writes nothing, so the state line is the only
        // place a driving script can see it. The **name** and not the label,
        // because the name is what the setting and the bookmark hold.
        window
            .active_pane_index()
            .map(|pane| window.pane_syntax_name(pane))
            .unwrap_or(""),
        // The **session sheet's** tab — the tab the sheet shows. The sheet
        // is a modal over the grid, so the tab is the one thing about it
        // that the modal's rows do not say: the rows say what the shown tab
        // holds, and this says which tab it is.
        window.session_sheet_tab().unwrap_or_default(),
        one_line(window.note()),
        // The **active pane's grid**, in cells: the number a driver reads to
        // know that the terminal followed the display's scale: the
        // cell is bigger at 150 %, so the same window holds
        // fewer columns, and the window's own answer is the one the reader
        // wants.
        {
            let grids = window.applied_grid();
            let grid = grids.first().copied().unwrap_or((0, 0));
            format!("{}x{}", grid.0, grid.1)
        }
    ));
}
