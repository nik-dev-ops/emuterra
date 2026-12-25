use super::*;

/// Paints the whole window.
///
/// `map` is [`hit_map`]'s output, and it is a **parameter** rather than something
/// recomputed here. That is the whole point of it: the painter reads where each
/// button is from the same place the click handler reads it, so a button cannot be
/// drawn at `x` and clicked at `x + 4`.
///
/// `icons` is the window's icon resolver. It is a **parameter** for the same reason
/// `map` is, and for a second one: it is the only thing that holds the GPU, so a painter
/// that owned it would own the device. A caller with no window — every test in this
/// repository — passes [`crate::icons::no_icons`] and the painter draws the label's
/// initial wherever an icon would have been, which is the honest fallback rather than a
/// hole.
pub fn paint(
    font: &fontdue::Font,
    icons: crate::icons::IconResolver<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
) -> Chrome {
    paint_with_motion(font, icons, l, cfg, state, map, 1.0)
}

/// The same paint, with the **panel's fade**.
///
/// ## Why the fade is an argument and not a field
///
/// The fade is the window's own animation progress and it changes **every frame**
/// while a panel is opening, so it cannot be a field of [`ChromeConfig`] — that
/// is rebuilt when the settings change, not per frame. It is not a field of
/// [`ChromeState`] either, for the same reason: the state is the window's
/// *situation*, and the fade is the window's *clock*.
///
/// So it is an argument of the paint, and [`paint`] — the door every other
/// caller uses — is this function with a fade of **1.0**, which is the panel
/// exactly as it was drawn before the wiring. A window with the animation off
/// draws **the same picture**, and that is a claim a test can make.
pub fn paint_with_motion(
    font: &fontdue::Font,
    icons: crate::icons::IconResolver<'_>,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
    fade: f32,
) -> Chrome {
    let m = Measurer::new(font, cfg.font_px);
    let px = m.px;
    let mut c = Chrome {
        size: (l.window.w, l.window.h),
        background: cfg.surface_2,
        origin: (l.terminal.x, l.terminal.y),
        font_px: px,
        rects: Vec::new(),
        labels: Vec::new(),
        images: Vec::new(),
        // Filled by `paint_toolbar` as it resolves each button's icon. Not `push`ed
        // into `images`: the handles belong to a different store.
        icons: Vec::new(),
        layer_starts: Vec::new(),
    };

    // The window's own background is a rectangle rather than left to the clear.
    // The clear happens once per frame, and the renderer skips a frame that has
    // no damage — "the chrome vanished" must not be a thing a partial frame can
    // cause.
    fill(&mut c, &l.window, cfg.surface_2);
    // The terminal's own background, so a gap between two bands is the chrome's
    // colour and not whatever was drawn there before.
    //
    // `terminal_background`, and **not** `sunken` (F3): this rectangle covers the
    // renderer's clear colour, so filling it with a theme role made
    // `terminal.background` a key that validated, was read into `RenderMetrics`,
    // and had no visible effect whatever it was set to. Measured in the Windows
    // capture: the well read `#0c0c0c` — `Role::Sunken` — with
    // `terminal.background` at its own default of `#1e1e1e`.
    fill(&mut c, &l.terminal, cfg.terminal_background);

    paint_menu_bar(&m, &mut c, l, cfg, state, map);
    paint_toolbar(&m, &mut c, l, cfg, state, map, icons);
    paint_side_tabs(&m, &mut c, l, cfg, state, map, icons);
    paint_quick_connect(&m, &mut c, l, cfg, state);
    paint_sidebar(&m, &mut c, l, cfg, state, map, icons);
    // The tab strip **or** the grid.
    match state.tiles {
        Some(_) => paint_tiles(&m, &mut c, l, cfg, state, map, icons),
        None => paint_tabs(&m, &mut c, l, cfg, state, map, icons),
    }
    // The Home page, over the terminal band, when Home is what is being shown.
    // After the tab strip so it is over the band and not under anything. Not in the
    // grid: the grid's band is the sessions, and a start page over it would be a
    // page no tile belongs to.
    if state.tiles.is_none() {
        paint_home(&m, &mut c, l, cfg, state, map, icons);
    }
    // The **Settings page**, over the terminal band when its tab is what is
    // showing. After the strip and the Home page — the Home page is never drawn
    // with the page, because they are two tabs — and **before** the scrollbar, the
    // search bar and the panels, so nothing of the grid's own chrome is drawn over
    // a page that covers it, while a dialog over the page still is (a panel is a
    // floating thing and the page is content).
    if let Some(view) = state.settings_page.as_ref() {
        paint_settings_page(
            &m,
            &mut c,
            cfg,
            view.layout,
            view.page,
            view.settings,
            view.groups,
            icons,
            state,
        );
    }
    // The **Files page**, over the terminal band when its tab is what is
    // showing. After the strip and the Home page — they are two tabs — and
    // **before** the scrollbar, the search bar and the panels, so nothing of
    // the grid's own chrome is drawn over a page that covers it, while a
    // dialog over the page still is.
    if let Some(view) = state.files_page.as_ref() {
        paint_files_page(&m, &mut c, cfg, view, state, map, icons);
    }
    // The **Help page**, over the terminal band when its tab is what is
    // showing — the same place the other two pages are drawn, and for the
    // same reason: a page is drawn in the band and the terminal behind it
    // keeps running.
    if let Some(view) = state.help_page.as_ref() {
        paint_help_page(&m, &mut c, cfg, view, state, icons);
    }
    // The **Diagnostics page**, over the terminal band when its tab is what is
    // showing — the same place the other pages are drawn.
    if let Some(view) = state.diagnostics_page.as_ref() {
        paint_diagnostics_page(&m, &mut c, cfg, view, state, icons);
    }
    // The **Commands page**, over the terminal band when its tab is the one
    // showing.
    if let Some(view) = state.commands_page.as_ref() {
        paint_commands_page(&m, &mut c, cfg, view, state, icons);
    }
    // The **Hosts page**, over the terminal band when its tab is the one
    // showing — the same place the other pages are drawn.
    if let Some(view) = state.hosts_page.as_ref() {
        paint_hosts_page(&m, &mut c, cfg, view, state, icons);
    }
    // The **Keybindings page**, over the terminal band when its tab is the
    // one showing.
    if let Some(view) = state.keybindings_page.as_ref() {
        paint_keybindings_page(&m, &mut c, cfg, view, state, icons);
    }
    // The **form page**, over the terminal band when its tab is the one
    // showing — the same place the other pages are drawn.
    //
    // **Before** the panels: a page is content, and a panel is a floating
    // thing over the content.
    if let Some(view) = state.form_page.as_ref() {
        paint_form_page(&m, &mut c, cfg, view, state, icons);
    }
    // The **notices**, in the corner above the status strip, over the
    // terminal.
    paint_notices(&m, &mut c, cfg, l, state.notices);
    paint_scrollbar(&m, &mut c, l, cfg, state);
    // The pane dividers, **over the grids** and before the search bar — a cut's
    // line is the one thing a person looks for while reading output, and it is a
    // `border` hairline at rest and `accent` under the pointer, exactly as the
    // sidebar's own splitter is.
    paint_pane_dividers(&mut c, cfg, state);
    // The **identity headers**: one strip above each split pane's grid, saying
    // which session it is. After the dividers and before the search bar, so a
    // header is over the band it belongs to and under anything floating above it.
    // A single-pane tab has none.
    paint_pane_headers(&m, &mut c, cfg, state);
    paint_search(&m, &mut c, l, cfg, state, icons);
    paint_status(&m, &mut c, l, cfg, &state.status);
    if state.status.focused {
        focus_ring(&mut c, &l.status_bar, cfg);
    }
    // Everything from here on is **over** the window: the overlay, the panel, the
    // context menu, the menu bar's drop-down and the tooltip are floating things,
    // and each one is drawn in a **layer** of its own — completely, before the
    // next one starts.
    //
    // ## Why a layer and not "pushed last"
    //
    // The renderer used to draw the frame in three batches — every rectangle, then
    // every icon, then every label — so a floating panel's rectangle was drawn
    // **before** the window's labels, and the toolbar's words and the sidebar's host
    // names came back **through** the panel.
    //
    // A layer fixes it in one place: the panel's rectangles, then its icons,
    // then its labels, and only then the next layer's. The call goes **before**
    // the floating thing is painted, because everything pushed after it belongs
    // to the new layer.
    //
    // Last, so it is over everything: the overlay is the only chrome that is allowed to
    // cover something.
    if !state.overlay.is_empty() {
        c.push_layer();
        paint_overlay(&mut c, l, cfg, px, state.overlay, &m);
    }
    // **Over the overlay and the search bar, under nothing** — it is the only thing in
    // the window that takes the keyboard away, so whatever was under it is unavailable
    // and must not be drawn as if it were not.
    if let Some(modal) = state.modal.as_ref() {
        // The dim is a **rectangle in this layer**, so it is drawn over the window's
        // labels and over the grid's glyphs — which is what a dim is. It used to be
        // drawn in the base layer, where it was under every word of the window, and
        // the words had to be dimmed **by hand** (`dim_under_the_scrim`, now gone)
        // because a rectangle cannot dim what is drawn over it.
        c.push_layer();
        // Where the panel's own drawing begins, so the **fade** can be applied to
        // it as a whole — see `fade_layer`.
        let start = (c.rects.len(), c.labels.len(), c.icons.len());
        paint_modal(&m, &mut c, l, cfg, modal, state, icons);
        fade_layer(&mut c, start, fade);
    }
    // Last of all: a context menu is over the overlay, because a person who opened the menu
    // wants the menu and not the frame timings.
    if state.context.is_some() {
        c.push_layer();
        paint_context_menu(&mut c, state, cfg, l.window, &m);
    }
    // The menu bar's drop-down, over the context menu: a person who opened a menu
    // from the bar wants the bar's menu, and the two cannot both be up.
    if state.menu_bar.is_some() {
        c.push_layer();
        paint_menu_dropdown(&mut c, state, cfg, l.window, &m);
    }
    // The tooltip, **last of all**: it is a hint about what is under the pointer, and
    // anything drawn over it would be what the hint is about.
    if let Some(ref tip) = state.tooltip {
        c.push_layer();
        paint_tooltip(&mut c, cfg, tip, &m);
    }
    c
}
