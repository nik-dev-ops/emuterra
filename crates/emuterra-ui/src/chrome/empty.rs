use super::*;

/// What a panel with **nothing in it** says.
///
/// ## Why this is a struct and not a sentence
///
/// *"Empty states carry an action"*. An empty panel that only says "not built"
/// is a dead end; one that says what the panel is **for** and what **fills
/// it** is a way in. The two halves are different facts — the sentence and the
/// action — and a `&'static str` could only hold one of them, so the other
/// would have to be a second table beside this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyState {
    /// What the panel is for, in one sentence.
    pub sentence: String,
    /// The **icon** the empty state wears — 32 px, muted.
    ///
    /// `None` for a state that has no picture of its own.
    pub icon: Option<crate::icons::IconId>,
    /// The **action** that fills it — `None` for a panel that does not exist yet.
    ///
    /// `None` is not "no action": it is "there is nothing to press **yet**", and
    /// the second line says so. A button that lights up and then
    /// reports that it does nothing has already told the person it works.
    pub action: Option<String>,
    /// The sidebar's empty state has **two** ways in: *Import from SSH
    /// config…* brings the hosts of the config, and *New session…* makes a
    /// host that is in no file at all.
    pub action2: Option<String>,
    /// The phase that builds it — `None` for a panel that **exists** and is empty.
    ///
    /// A line of its own, and not part of the sentence, because the sidebar is
    /// narrow: one long line is ellipsized to "Tunnels and port forwarding — the…"
    /// and the last part — the one that is a checkable claim — is gone with it.
    pub phase: Option<String>,
}

/// What a side tab says when it has nothing in it yet, or `None` when it has the tree.
///
/// ## Why the **phase** is in the empty state
///
/// "Empty states carry an action". An empty panel that only says "not built" is a dead
/// end.
///
/// ## And why the sentence says what the panel is **for**
///
/// "Tools are not built yet" tells a person nothing about what Tools *is*, and a panel
/// whose purpose is unknown cannot be waited for with any patience. So each sentence
/// names the purpose.
pub fn side_tab_empty_state(t: SideTab) -> Option<EmptyState> {
    match t {
        SideTab::Sessions => None,
        // The sentence of every tab is a row of `empty_states::EMPTY_STATES`,
        // and this match only chooses the row. The **Tools** and **Macros**
        // tabs are built and say what fills them; the **SFTP** tab says what it
        // is and which phase delivered it.
        SideTab::Tools => Some(tools_empty_state()),
        SideTab::Macros => Some(macros_empty_state()),
        SideTab::Sftp => Some(sftp_empty_state()),
    }
}

/// The **SFTP** tab's empty state, read from the table.
pub fn sftp_empty_state() -> EmptyState {
    crate::empty_states::empty_state(crate::empty_states::ListId::SftpTab)
}

/// The **Macros** tab's empty state: the macros of this machine, and the
/// action that fills the list.
///
/// ## Why there is **no phase** here
///
/// Because the panel **exists**: it lists the macros, it records, stops,
/// plays and deletes them, and a machine with no macros says so and offers
/// the way to make one. A line saying "not built yet" above a panel that
/// draws rows is a promise the panel has already broken.
///
/// The **action** is the one the panel's own action row carries — *Record* —
/// and it is drawn as a target of its own
/// ([`Hit::MacroAction`]), because a sentence that names an action nobody can
/// press is advice and not a way in.
pub fn macros_empty_state() -> EmptyState {
    crate::empty_states::empty_state(crate::empty_states::ListId::MacrosTab)
}

/// The **Tools** tab's empty state: the tunnels of this window, and the action
/// that fills the list.
///
/// ## Why there is **no phase** here
///
/// Because the panel **exists**: it lists the tunnels, it starts and stops
/// them, and a window with no tunnels says so and offers the way to make one. A
/// line saying "not built yet" above a panel that draws rows is a promise the
/// panel has already broken.
///
/// The **action** is *Add a tunnel…* — and it is
/// drawn as a target of its own ([`Hit::TunnelAdd`]), because a sentence that
/// names an action nobody can press is advice and not a way in.
pub fn tools_empty_state() -> EmptyState {
    crate::empty_states::empty_state(crate::empty_states::ListId::ToolsTab)
}

/// The sidebar's empty state when it has **no hosts** to show.
///
/// The sentence says what the panel is for and the action says what fills it — and
/// the action is the **import checklist**, which is the one thing that turns an empty
/// sidebar into a full one.
pub fn sessions_empty_state() -> EmptyState {
    crate::empty_states::empty_state(crate::empty_states::ListId::SessionTree)
}

/// The sidebar's empty state **as the window shows it**: the table's answer ([`sidebar_empty_state`]),
/// or — for the Sessions tab with an empty tree — the window's own override
/// ([`ChromeState::sessions_empty`], a `bookmarks.toml` that cannot be read).
pub fn sidebar_empty_state_for(
    state: &ChromeState<'_>,
    tunnel_rows: usize,
    macro_rows: usize,
) -> Option<EmptyState> {
    if state.side_tab == SideTab::Sessions && state.tree.is_empty() {
        if let Some(empty) = state.sessions_empty {
            return Some(empty.clone());
        }
    }
    sidebar_empty_state(state.side_tab, state.tree.len(), tunnel_rows, macro_rows)
}

/// The sidebar's empty state, or `None` when it has something to show.
///
/// `rows` is how many rows the tree holds **now** and `tunnel_rows` how many
/// tunnels the **Tools** panel holds.
///
/// ## Why the tree's emptiness is the question
///
/// Because the panel that is empty is the **sidebar**, and the sidebar is empty
/// exactly when the tree has nothing in it. The side tabs that are not built yet
/// are empty whatever the tree holds — they are not the tree at all.
///
/// ## The one case where the sentence is not quite right
///
/// A **filter** that matches nothing empties the tree too, and the sentence then
/// says "no hosts yet" about a window that has hosts. The filter's own **box**
/// says what happened — it is drawn at the top of the sidebar with the person's
/// own text and a caret in it — and the filter's note on the status strip says
/// *"no host matches …"*, so the person is told what happened; and the
/// alternative — a second sentence for the filtered case — would mean the
/// sidebar's empty state depends on a filter the **painter** would have to read
/// a second time.
///
/// The empty state is laid out in the sidebar's **tree area** — the band
/// below the filter's row — so the sentence is never drawn under the box.
///
/// ## And the **Tools** tab's own rows
///
/// The **Tools** tab is the one side tab that is **not** about the tree: it
/// lists the tunnels of the window, and it is empty when there are none. So the
/// count that decides it is the **tunnel** count, and a window with hosts and no
/// tunnels is told that it has no tunnels — not that it has no hosts.
///
/// The **Macros** tab is the same kind of tab: it lists the macros of the
/// machine, and it is empty when there are none.
pub fn sidebar_empty_state(
    t: SideTab,
    rows: usize,
    tunnel_rows: usize,
    macro_rows: usize,
) -> Option<EmptyState> {
    match t {
        SideTab::Sessions => (rows == 0).then(sessions_empty_state),
        SideTab::Tools => (tunnel_rows == 0).then(tools_empty_state),
        SideTab::Macros => (macro_rows == 0).then(macros_empty_state),
        other => side_tab_empty_state(other),
    }
}

/// Where the empty state's lines go, inside the sidebar.
///
/// ## One function, for the painter **and** the click map
///
/// The same argument [`crate::chrome::layout`]'s own doc makes: a sentence drawn at
/// one `y` and clicked at another is a sentence that does nothing, and no screenshot
/// shows it. The action's band is the width of **its own text**, so the plate a
/// pointer puts under it is the size of the action and not the size of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmptyStateLayout {
    /// The sentence's box.
    pub sentence: Band,
    /// The phase's box — `None` for a panel that exists and is empty.
    pub phase: Option<Band>,
    /// The action's box — `None` when the panel does not exist yet.
    pub action: Option<Band>,
    /// The **second** action's box.
    pub action2: Option<Band>,
}

/// Lays the empty state out, centred in the sidebar.
/// Word-wraps `text` to `width` pixels: an empty state's sentence is wrapped
/// and not cut off with an ellipsis. A single word wider than the width stays whole.
pub fn wrap_to_width(m: &Measurer<'_>, text: &str, width: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && m.width(&candidate) > width {
            lines.push(std::mem::take(&mut current));
            current = word.to_string();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

pub fn empty_state_layout(sidebar: Band, m: &Measurer<'_>, state: &EmptyState) -> EmptyStateLayout {
    layout_empty_state(sidebar, m, state, false)
}

/// The **compact** empty state: **top-aligned**, with a
/// **full-width** action button.
///
/// The Tools panel's *Add a tunnel…* used to be a text-width link centred low
/// in the sidebar — "Add a tun…" once the plate's rim ate into its own band,
/// and below the fold at the small sizes. A compact empty state sits at the
/// top of the panel and the action spans it, so the whole word fits inside
/// the rim and the way in is visible at every supported size.
pub fn compact_empty_state_layout(
    sidebar: Band,
    m: &Measurer<'_>,
    state: &EmptyState,
) -> EmptyStateLayout {
    layout_empty_state(sidebar, m, state, true)
}

fn layout_empty_state(
    sidebar: Band,
    m: &Measurer<'_>,
    state: &EmptyState,
    compact: bool,
) -> EmptyStateLayout {
    let line = m.line_height();
    // The compact state keeps half a line of margin each side (left-aligned
    // text); the centred one wraps at the full width.
    let wrap_w = if compact {
        (sidebar.w - line).max(0.0)
    } else {
        sidebar.w.max(0.0)
    };
    let sentence_lines = wrap_to_width(m, &state.sentence, wrap_w).len();
    let rows = sentence_lines
        + usize::from(state.phase.is_some())
        + usize::from(state.action.is_some())
        + usize::from(state.action2.is_some());
    let total = line * rows as f32;
    // The compact state sits at the **top** (half a line of breathing room),
    // clamped so a panel shorter than the state still starts at its own top;
    // the ordinary state stays centred.
    let top = if compact {
        sidebar.y + (line * 0.5).min((sidebar.h - total).max(0.0))
    } else {
        sidebar.y + ((sidebar.h - total) * 0.5).max(0.0)
    };
    let centred = |text: &str, y: f32| {
        let w = m.width(text).min(sidebar.w.max(0.0));
        Band::at(sidebar.x + (sidebar.w - w) * 0.5, y, w, line)
    };
    // The compact action is a **full-width button** — half a line of margin
    // each side — so the word fits inside the plate's rim; the ordinary action
    // keeps the width of its own text. The compact button is a **control**: a
    // control's height (28 px against a 16 px line) and half a line clear of
    // the sentence, so its rim neither touches the words above nor runs
    // through its own caption.
    let button_h = (line * 1.75).round();
    let button_gap = (line * 0.5).round();
    let action_band = |text: &str, y: f32| {
        if compact {
            let margin = line * 0.5;
            Band::at(
                sidebar.x + margin,
                y + button_gap,
                (sidebar.w - 2.0 * margin).max(0.0),
                button_h,
            )
        } else {
            centred(text, y)
        }
    };
    let action_step = if compact { button_gap + button_h } else { line };
    let mut sentence = if compact {
        let w = m.width(&state.sentence).min(wrap_w);
        Band::at(sidebar.x + line * 0.5, top, w, line)
    } else {
        centred(&state.sentence, top)
    };
    // The wrapped sentence's box: the whole sidebar width, `sentence_lines` tall.
    if sentence_lines > 1 {
        sentence = Band::at(
            sidebar.x,
            top,
            sidebar.w.max(0.0),
            line * sentence_lines as f32,
        );
    }
    let below = top + line * sentence_lines as f32;
    let phase = state.phase.as_ref().map(|p| centred(p, below));
    let mut next = below + line * f32::from(state.phase.is_some());
    let action = state.action.as_ref().map(|a| action_band(a, next));
    if action.is_some() {
        next += action_step;
    }
    let action2 = state.action2.as_ref().map(|a| action_band(a, next));
    EmptyStateLayout {
        sentence,
        phase,
        action,
        action2,
    }
}

/// Draws an **empty state** in a band: the sentence, and the action under it.
///
/// Two lines, and they are the **table's** words
/// ([`crate::empty_states::EMPTY_STATES`]).
///
/// The words are **muted**, not the primary colour: an empty state is a
/// remark, not the page's own news, and a sentence in the primary colour
/// would read as a heading the page could not deliver.
/// The empty state, drawn — the **test's** door into the painter.
///
/// The painter's own function is `pub(super)`, and a test in another crate
/// cannot reach it; this is the door, and it is the same call ✓.
pub fn draw_empty_state_for_test(
    c: &mut Chrome,
    m: &Measurer,
    cfg: &ChromeConfig,
    area: Band,
    state: &EmptyState,
    px: f32,
    icons: crate::icons::IconResolver<'_>,
) {
    draw_empty_state(c, m, cfg, area, state, px, icons, true);
}

#[allow(
    clippy::too_many_arguments,
    reason = "the painter reads the empty state's own facts and the panel's look; a                struct would rename arguments the caller already holds as locals"
)]
pub(super) fn draw_empty_state(
    c: &mut Chrome,
    m: &Measurer,
    cfg: &ChromeConfig,
    area: Band,
    state: &EmptyState,
    px: f32,
    icons: crate::icons::IconResolver<'_>,
    action_as_text: bool,
) {
    if area.is_empty() {
        return;
    }
    let line = m.line_height();
    // The **icon** — 32 px, muted — and the block **centred** in the panel.
    let icon_edge = 32.0 * cfg.scale;
    let room = (area.w - 2.0 * cfg.units(1.0)).max(0.0);
    let wrapped = wrap_row_text(m, &state.sentence, room);
    let title_lines = wrapped.len().max(1);
    let block_h = icon_edge
        + line * title_lines as f32
        + f32::from(state.phase.is_some()) * line
        + f32::from(state.action.is_some()) * line;
    let mut y = area.y + ((area.h - block_h) * 0.5).max(0.0);
    if let Some(icon) = state.icon {
        let icon_x = area.x + (area.w - icon_edge) * 0.5;
        // The icon is the **manifest's** picture, and the manifest's tints are
        // the neutral grey — so the empty state's icon is muted by being grey.
        super::primitives::icon_quad(c, icons, icon, icon_x, y, icon_edge);
        y += icon_edge;
    }
    // The **title** — 13 px in the strong face — and the **line** under it in
    // the muted colour.
    //
    // The block is **centred** in the panel: the icon, the title and the line
    // share one centre line ✓.
    let centred = |text: &str| area.x + (area.w - m.width(text).min(room)) * 0.5;
    for word in wrapped {
        let band = Band::at(centred(&word), y, room, line);
        c.labels.push(Label {
            x: band.x,
            y: text_y(&band, m),
            text: word,
            color: cfg.text_primary,
            face: FaceId::UI_STRONG,
            px,
        });
        y += line;
    }
    if let Some(phase) = state.phase.as_ref() {
        let band = Band::at(centred(phase), y, room, line);
        c.labels.push(Label {
            x: band.x,
            y: text_y(&band, m),
            text: m.ellipsize(phase, room),
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
        y += line;
    }
    // The **action** is drawn as a line of text only where the panel has no
    // button for it: the unified design system says an empty state's action
    // is a **button** and not link text, and a panel that draws the action
    // twice draws it twice.
    if let Some(action) = state.action.as_ref().filter(|_| action_as_text) {
        let band = Band::at(centred(action), y, room, line);
        c.labels.push(Label {
            x: band.x,
            y: text_y(&band, m),
            text: m.ellipsize(action, room),
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
    }
}
