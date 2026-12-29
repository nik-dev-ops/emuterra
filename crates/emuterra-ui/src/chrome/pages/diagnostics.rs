use super::*;

/// The **Diagnostics page**, as the painter reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagnosticsPageView<'a> {
    /// The rows — the findings, projected.
    pub rows: &'a [ListRow],
    /// How many of the rows are **findings** (problems); the rows after them
    /// are facts about the window, such as the renderer's sentence.
    pub findings: usize,
    /// The summary line — how many problems, and in which file.
    pub summary: &'a str,
    /// The **chosen** row.
    pub selected: Option<usize>,
    /// The page's geometry.
    pub layout: &'a ListPageLayout,
    /// The region the keyboard is in — the **rows** or one of the foot's
    /// buttons.
    pub region: crate::diagnostics_page::DiagnosticsRegion,
    /// The page's **empty** state — the clean-config sentence and its action.
    pub empty: Option<&'a crate::chrome::EmptyState>,
}

/// Every target of the Settings page, from the layout the painter draws.
///
/// ## Why a target per control and not one for the page
///
/// Because each of them does something else: a category tab shows another
/// category, a row selects, a control takes the caret, a Reset puts one row back,
/// a hit jumps, an arrow scrolls and a foot button commits or cancels. One target
/// for the page would make every click a click on *the page*, which is a page a
/// mouse cannot use.
///
/// ## The two skips
///
/// A **Reset** is made only while the row is modified — the painter draws it only
/// then — and a row whose **upper line** is scrolled out of the
/// property page gets no target, because the painter does not draw it. A target for
/// something that is not on screen is a click that lands on a control the person
/// cannot see.
/// The **Diagnostics page**'s foot — the two answers, in the words the
/// catalogue gives them.
pub fn diagnostics_foot_labels() -> [String; 2] {
    [
        emuterra_session::tr!("button-open"),
        emuterra_session::tr!("diagnostics-dialog.copy-location"),
    ]
}

/// Draws the **Diagnostics page**.
///
/// The page is drawn **in the band**, over the terminal, and the terminal
/// behind it keeps running — the same rule as the other three pages.
///
/// The **head** is the summary (how many problems, and in which file), the
/// **rows** are the findings — the location and the sentence — and the
/// **foot** carries the page's two answers: *Open* and *Copy location*.
pub(crate) fn paint_diagnostics_page(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &DiagnosticsPageView<'_>,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    let layout = view.layout;
    if layout.page.is_empty() {
        return;
    }
    let inset = cfg.units(1.0);

    // The page's own surface, over the terminal band's background.
    fill(c, &layout.page, cfg.surface_1);

    // The page's **title**: the same 20 px heading the Hosts and Keybindings
    // pages carry.
    let title_m = m.with_px((20.0 * cfg.scale).max(1.0));
    let title_room = (layout.title.w - inset - layout.close.w).max(0.0);
    c.labels.push(Label {
        x: layout.title.x + inset,
        y: text_y(&layout.title, &title_m),
        text: title_m.ellipsize(
            &emuterra_session::tr!(crate::diagnostics_page::TITLE),
            title_room,
        ),
        color: cfg.text_primary,
        face: FaceId::UI_STRONG,
        px: title_m.px,
    });

    // The **summary** — the head line.
    //
    // The text stops **short of the close control**, so a long summary (a long
    // path, say) does not run under the cross.
    if !view.summary.is_empty() {
        let room = (layout.head.w - inset - layout.close.w).max(0.0);
        c.labels.push(Label {
            x: layout.head.x + inset,
            y: text_y(&layout.head, m),
            text: m.ellipsize(view.summary, room),
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
    }

    // The page's **close control** — the `✕` at the head's right end. The
    // head is the page's header, and the cross is the same one the window's
    // tab carries.
    paint_page_close(c, cfg, &layout.close, icons, state);

    // The **rows** — the findings.
    //
    // The first column is the **location** and it is as wide as the widest
    // one, so the sentences all start in the same place; the second column
    // takes what is left.
    let location_w = view
        .rows
        .iter()
        .map(|row| m.width(row.columns.first().map(String::as_str).unwrap_or("")))
        .fold(0.0f32, f32::max)
        .min(layout.rows.w * 0.5);
    // A **finding** is a problem and carries the **warning** icon; a row
    // after the findings is a fact about the window (the renderer's
    // sentence) and carries the **info** icon — a GPU that draws the window
    // is not a warning.
    let leading: Vec<Option<crate::icons::IconId>> = (0..view.rows.len())
        .map(|i| Some(diagnostics_row_icon(i, view.findings)))
        .collect();
    paint_list_rows(
        m,
        c,
        cfg,
        layout,
        view.rows,
        ListSelection::new(
            view.selected,
            view.region == crate::diagnostics_page::DiagnosticsRegion::Rows,
        ),
        &[location_w],
        &leading,
        icons,
    );

    // The **empty state** — a clean config says so, and says what to do.
    if view.rows.is_empty() {
        if let Some(empty) = view.empty {
            c.labels.push(Label {
                x: layout.rows.x + inset,
                y: text_y(&layout.rows, m),
                text: empty.sentence.clone(),
                color: cfg.text_primary,
                face: FaceId::UI,
                px: m.px,
            });
            if let Some(action) = empty.action.as_ref() {
                c.labels.push(Label {
                    x: layout.rows.x + inset,
                    y: text_y(&layout.rows, m) + m.line_height(),
                    text: action.clone(),
                    color: cfg.text_muted,
                    face: FaceId::UI,
                    px: m.px,
                });
            }
        }
    }

    // The **foot** — the page's two answers, and only when there is a finding
    // for them to act on: two greyed buttons on a page with nothing to open
    // read as a broken page.
    if view.findings == 0 {
        return;
    }
    let labels = diagnostics_foot_labels();
    // *Open* and *Copy location* need a chosen finding.
    paint_list_foot_with(
        m,
        c,
        cfg,
        layout,
        &labels,
        &[Hit::DiagnosticsOpen, Hit::DiagnosticsCopy],
        state,
        view.selected.is_none() || view.rows.is_empty(),
    );
    // The foot's button the keyboard is on wears the focus ring.
    let ringed = match view.region {
        crate::diagnostics_page::DiagnosticsRegion::Rows => None,
        crate::diagnostics_page::DiagnosticsRegion::Open => Some(0),
        crate::diagnostics_page::DiagnosticsRegion::Copy => Some(1),
    };
    if let Some(band) = ringed.and_then(|i| layout.foot_buttons.get(i)) {
        focus_ring(c, band, cfg);
    }
}

/// The **Diagnostics page**'s targets.
///
/// They are built from the **same** layout the painter draws, so the row that
/// is drawn and the row that is clicked are the same row.
pub(crate) fn diagnostics_page_hits(view: &DiagnosticsPageView<'_>) -> Vec<Spot> {
    let layout = view.layout;
    let mut hits: Vec<Spot> = Vec::new();
    for (index, band) in layout.lines.iter().enumerate() {
        hits.push(Spot {
            hit: Hit::DiagnosticsRow(layout.scroll + index),
            band: *band,
        });
    }
    // The foot's two buttons are targets only while they are drawn: with no
    // finding the foot is not painted, and a target for a button nobody can
    // see is a click that lands on nothing visible.
    if view.findings == 0 {
        return hits;
    }
    let bands = &layout.foot_buttons;
    for (hit, band) in [Hit::DiagnosticsOpen, Hit::DiagnosticsCopy]
        .into_iter()
        .zip(bands.iter())
    {
        hits.push(Spot { hit, band: *band });
    }
    hits
}

/// The status icon of the Diagnostics row at `index`, when the first
/// `findings` rows are problems: a problem is a **warning**, any other row is
/// a fact about the window and is **info**.
pub(crate) fn diagnostics_row_icon(index: usize, findings: usize) -> crate::icons::IconId {
    if index < findings {
        crate::icons::IconId("warning")
    } else {
        crate::icons::IconId("info")
    }
}

#[cfg(test)]
mod tests {
    //! The page's **rows** carry a status icon.

    use super::*;
    use crate::chrome::{ChromeConfig, ChromeState, Measurer};
    use emuterra_session::Settings;

    /// A font the chrome can measure with.
    fn a_font() -> fontdue::Font {
        let bytes = include_bytes!("../../../../../assets/fonts/mono-test.ttf");
        fontdue::Font::from_bytes(bytes.as_slice(), fontdue::FontSettings::default())
            .expect("the font loads")
    }

    #[test]
    fn every_row_of_the_page_carries_a_status_icon() {
        let cfg = ChromeConfig::from_settings(&Settings::default());
        let font = a_font();
        let m = Measurer::new(&font, cfg.font_px);
        let rows = vec![
            crate::chrome::ListRow::new(vec!["config:3".to_string(), "a problem".to_string()]),
            crate::chrome::ListRow::new(vec!["config:9".to_string(), "another".to_string()]),
        ];
        let layout = crate::chrome::list_page_layout(
            Band::at(0.0, 0.0, 900.0, 600.0),
            &m,
            &cfg,
            true,
            &[],
            rows.len(),
            0,
        );
        let view = DiagnosticsPageView {
            rows: &rows,
            findings: rows.len(),
            summary: "two problems",
            selected: None,
            layout: &layout,
            region: crate::diagnostics_page::DiagnosticsRegion::Rows,
            empty: None,
        };
        let state = ChromeState {
            // The **Hosts page** and the **Keybindings page**: no page is
            // showing in a state that is built by hand.
            hosts_page: None,
            keybindings_page: None,
            help_page: None,
            diagnostics_page: None,
            commands_page: None,
            form_page: None,
            notices: &[],
            alt_held: false,
            tree_has_keyboard: false,
            focused_tab: None,
            focused_side_tab: None,
            sftp: None,
            tunnels: None,
            macros: None,
            dividers: &[],
            pane_bands: &[],
            menu_bar: None,
            tooltip: None,
            overlay: &[],
            menu: &[],
            toolbar: &[],
            tabs: &[],
            shell_choice_labels: &[],
            shell_choice_selected: 0,
            shell_choice_open: false,
            tree: &[],
            uncollapsed: &[],
            sessions_empty: None,
            selected_row: None,
            status: crate::chrome::StatusStrip::default(),
            sidebar_search: None,
            side_tab: crate::chrome::SideTab::Sessions,
            context: None,
            hovered: None,
            pressed: None,
            scrollbar: crate::chrome::Scrollbar::default(),
            home: None,
            search: None,
            modal: None,
            tab_scroll: 0,
            tiles: None,
            settings_page: None,
            files_page: None,
            sidebar_filter: None,
            transfer_line: None,
        };
        let mut chrome = emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 8.0, 16.0, 10, 10);
        let mut icons =
            |_id: crate::icons::IconId, _px: u32| emuterra_termgpu::image::ImageId::from_slot(0);
        paint_diagnostics_page(&m, &mut chrome, &cfg, &view, &state, &mut icons);
        // Every row has an icon of its own.
        assert!(
            chrome.icons.len() >= rows.len(),
            "the page drew {} icons for {} rows: the rows have no status",
            chrome.icons.len(),
            rows.len()
        );
    }

    #[test]
    fn a_finding_is_a_warning_and_the_renderers_fact_is_info() {
        // Two findings and the renderer's sentence: the GPU drawing the
        // window is a fact, not a problem, so it must not wear the warning.
        assert_eq!(diagnostics_row_icon(0, 2), crate::icons::IconId("warning"));
        assert_eq!(diagnostics_row_icon(1, 2), crate::icons::IconId("warning"));
        assert_eq!(diagnostics_row_icon(2, 2), crate::icons::IconId("info"));
        // A clean config with only the renderer's row: no warning at all.
        assert_eq!(diagnostics_row_icon(0, 0), crate::icons::IconId("info"));
    }

    /// With **no finding** the foot's *Open* and *Copy location* are not
    /// targets: the page draws no greyed buttons with nothing to act on, and
    /// a click cannot land on a button nobody sees.
    #[test]
    fn a_page_without_findings_has_no_foot_targets() {
        let cfg = ChromeConfig::from_settings(&Settings::default());
        let font = a_font();
        let m = Measurer::new(&font, cfg.font_px);
        let rows = vec![crate::chrome::ListRow::new(vec![
            "renderer".to_string(),
            "drawn by the GPU".to_string(),
        ])];
        let layout = crate::chrome::list_page_layout(
            Band::at(0.0, 0.0, 900.0, 600.0),
            &m,
            &cfg,
            true,
            &diagnostics_foot_labels(),
            rows.len(),
            0,
        );
        let mut view = DiagnosticsPageView {
            rows: &rows,
            findings: 0,
            summary: "no problems",
            selected: None,
            layout: &layout,
            region: crate::diagnostics_page::DiagnosticsRegion::Rows,
            empty: None,
        };
        let foot = |hits: &[Spot]| {
            hits.iter()
                .filter(|s| matches!(s.hit, Hit::DiagnosticsOpen | Hit::DiagnosticsCopy))
                .count()
        };
        assert_eq!(
            foot(&diagnostics_page_hits(&view)),
            0,
            "no finding, no foot"
        );
        view.findings = 1;
        assert_eq!(
            foot(&diagnostics_page_hits(&view)),
            2,
            "a finding brings the foot back"
        );
    }
}
