use super::*;

/// The bottom bar, left to right.
///
/// ## What it replaced
///
/// Three saturated chips — the date on `accent_muted`, the time on `success`, the path on
/// `warning` — which were the **worst pair `themes.rs`'s audit found** at 1.45:1. The bar
/// is one quiet `surface_2` strip now, with the active session as unboxed text and no
/// decorative connection-state marker.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusStrip {
    /// The strip has the keyboard (`Focus::Status`): it wears the focus ring.
    pub focused: bool,
    /// `Some(true)` connected, `Some(false)` failed, `None` for a local shell.
    ///
    /// **Three states, not two.** "A local shell" is not "a session that failed", and a
    /// red dot on a local shell would be a fault the window is reporting about itself.
    pub connected: Option<bool>,
    /// `198.51.100.47:22` for a session, the shell's name for a local one.
    ///
    /// **The chain, when the session went through one**: the bar shows
    /// `k8s-1 → docker-1 → host` — the hops and the host, in the order they
    /// are used. The chain **replaces** the endpoint and not the two of them
    /// are printed one after the other: a bar that said "k8s-1 → docker-1 →
    /// host · host" would say the same thing twice.
    ///
    /// The chain is the one that is **in force**: the session was opened
    /// through it, so the bar names the machines the bytes really travelled
    /// through.
    pub endpoint: String,
    /// `root`, or empty for a local shell — there is no user to name.
    pub user: String,
    /// How far back the viewport is, or `None` while it is at the live bottom.
    ///
    /// `Some(0)` is deliberately **not** "not scrolled": the viewport reports a line
    /// count, and `bottom_bar_texts` turns `Some(0)` into nothing because "history −0" is
    /// a sentence nobody wrote.
    pub history: Option<usize>,
    /// Transient: a zoom, a font fallback, a refusal. Empty when there is nothing to say.
    pub note: String,
    /// Whether what is typed goes to every pane, and how many panes there are.
    ///
    /// `None` is the mode being **off** and `Some(n)` is it being on with `n` panes, in
    /// **one** field: a `bool` beside a count is a pair that can disagree, and a bar
    /// that said "BROADCAST" over a window with three panes when only two are open is a
    /// bar lying about the thing it exists to warn about. The **count** is the part a
    /// person cannot work out for themselves — a window with a pane hidden behind the
    /// Home tab does not look like it has four — and
    /// [`crate::app::broadcast_label`] is the one sentence that spells it, so the bar,
    /// the note and the test cannot each write their own.
    ///
    /// **Not** the note, because the note is transient and this is a mode that stays on
    /// until somebody turns it off. `Some(0)` is reachable and true: broadcast turned on
    /// and then every session tab closed.
    pub broadcast: Option<usize>,
    /// Right-aligned renderer information in the application; explicit fixtures may still use this slot for a clock.
    pub time: String,
    /// The URL the pointer is over.
    ///
    /// `None` when the pointer is not over a URL. It is **not** the note: the
    /// note goes away by itself, and this must go away the moment the pointer
    /// moves off the URL — a URL that stayed on the bar after the pointer left
    /// it would be a bar that lies about what the pointer is over.
    ///
    /// It may hold a **link** (`OSC 8`) as well, and then it is the link's
    /// target — or **both** the text and the target, when the text names
    /// another host.
    pub hover_url: Option<String>,
    /// The working directory of the session.
    ///
    /// The directory the program reported (`OSC 7`), and **only** when it is
    /// on this session's own machine: a path that names another machine is
    /// not this session's path.
    ///
    /// It is on the **left** with the endpoint, because it says *where* the
    /// session is — the same kind of fact the endpoint is — and not with the
    /// note and the clock on the right, which are about things that happened.
    pub path: Option<String>,
    /// The **serial line** in force (`115200 8N1`), when the session is a
    /// serial one.
    ///
    /// `None` for a local shell and for an SSH channel — they have no line.
    /// It goes with the **endpoint** on the left, because the endpoint of a
    /// serial session is the **device** and the line is the other half of the
    /// same fact: `COM3 115200 8N1` is one answer, and a bar that printed
    /// the device and the line in two places would be two answers.
    pub serial: Option<String>,
    /// The **round trip** of the active SSH session, in milliseconds, from a
    /// timed ping the session's driver sends (`SyncSession::link`).
    ///
    /// `None` is "never measured" — a local shell, a serial line, a session that
    /// holds no connection, or a connection that has not answered yet — and the
    /// strip then draws **no** cell. It is never `Some(0)` standing in for "none":
    /// `Some(0)` is a reply that took under a millisecond.
    pub latency_ms: Option<u32>,
    /// The **legacy algorithm** the active SSH session negotiated (`ssh-rsa`,
    /// `3des-cbc`, ...), or `None` for a modern one and for a session that
    /// negotiated nothing it can name (a local shell, a serial line, a chain).
    ///
    /// "Legacy" is the profile's own definition
    /// (`emuterra_sshcore::LEGACY_ALGORITHM_NAMES`), asked of what was **agreed**:
    /// a legacy profile that ended up on modern algorithms shows nothing.
    pub legacy: Option<String>,
    /// How many tunnels are **running** (state `Running`, not starting, backing
    /// off, stopped or failed) — the count the Tunnels panel's rows say. `0`
    /// draws no cell; the cell is a target that opens the panel.
    pub tunnels: usize,
    /// The MCP tool call **in flight** — `(tool, session/host)` — for the
    /// `MCP: <tool> on <session>` line in the `status.mcp-*` area.
    pub mcp_call: Option<(String, String)>,
    /// Whether there is a **note to read in full**.
    ///
    /// `false` when no note has been said yet: the cell is a **target**, and a
    /// target that opens an empty panel is a button that does nothing.
    pub has_details: bool,
    /// The name of the macro being **recorded**, or `None`. Draws a
    /// `● REC name` cell that is a target: a click stops the recording.
    pub recording: Option<String>,
}

/// The kinds of **status cell** that sit between the messages and the clock.
///
/// A cell and not a message: it keeps its own place at the right-hand end (a long
/// note or URL ellipsizes in the room that is left, it never pushes these off),
/// and it has a band the hit map can point at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusCellKind {
    /// The latency of the active SSH session (`23 ms`).
    Latency,
    /// `⚠ legacy`: the session negotiated a legacy algorithm. Its tooltip and
    /// accessible name say which ([`status_cell_name`]).
    Legacy,
    /// The number of running tunnels (`tunnels: 2`); a click opens the Tunnels panel.
    Tunnels,
    /// `● REC name`: a macro is being recorded; a click stops the recording.
    Recording,
    /// `Details`: the **whole** text of the notes the strip has said.
    ///
    /// A **target** and not a fact: a note that has expired is still
    /// readable, and the strip is one line — so the strip carries a
    /// **summary** and this cell opens the full text.
    Details,
}

/// The sentence a status cell is **named** by — its tooltip and its accessible name.
///
/// The cell itself is a short word (`⚠ legacy`); this is where the fact is said.
pub fn status_cell_name(s: &StatusStrip, kind: StatusCellKind) -> Option<String> {
    match kind {
        StatusCellKind::Latency => None,
        StatusCellKind::Recording => s
            .recording
            .as_deref()
            .map(|name| emuterra_session::tr!("status.recording-name", "name" => name)),
        StatusCellKind::Tunnels => (s.tunnels > 0)
            .then(|| emuterra_session::tr!("status.tunnels-name", "n" => &s.tunnels.to_string())),
        StatusCellKind::Legacy => s
            .legacy
            .as_deref()
            .map(|algorithm| emuterra_session::tr!("status.legacy-name", "algorithm" => algorithm)),
        StatusCellKind::Details => s
            .has_details
            .then(|| emuterra_session::tr!("status.details-name")),
    }
}

/// One thing the status strip says, and **what kind of thing it is**.
///
/// ## Why the painter cannot work from the strings alone
///
/// A painter that decided which string gets a cell from its position in a `Vec<String>`
/// would be a second copy of the order [`status_facts`] owns, and the two would drift the
/// day a fact is added.
///
/// ## The two cells this build has no fact for
///
/// **Encoding** and **transfers** are the classic cells the window cannot fill yet: the
/// terminal decodes UTF-8 and nothing on the strip says otherwise, and a transfer's
/// progress lives in the SFTP pane's queue rather than on the strip. A cell with no fact
/// would be a well with nothing in it, so neither is drawn; when one gains a fact it
/// takes its place in this order, between the session and the clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusFact {
    /// The session's connection **state**, separate from its name.
    State,
    /// The session's **name** — `endpoint · user · path serial`.
    Session(String),
    /// Something that happened or is in force: the broadcast mode, the scrollback
    /// offset, the note, the URL under the pointer.
    ///
    /// Not a cell. A message is about an event, and an event does not get a well of its
    /// own; it is drawn in the room between the session's cell and the clock's, and it is
    /// **ellipsized** into that room rather than dropped (see [`paint_status`]).
    Message(String),
    /// The **clock**, which is right-aligned against the window's edge.
    Clock(String),
    /// A small cell left of the clock: latency, and the cells added with it.
    Cell(StatusCellKind, String),
}

/// The strip's facts, in the order it reads them, as a pure function.
///
/// ## Why a function and not painter arithmetic
///
/// The painter and the tests must agree about **what the bar says**, and the first
/// version of this put the strings together inside `paint_status` — where a test can only
/// reach them by painting a whole window and reading every label out of it. Here
/// `the_bottom_bar_says_how_far_back_the_view_is` asks the question directly, and a
/// change to the order or to the separator is a one-line failure rather than a paint
/// that happens to look right.
///
/// [`bottom_bar_texts`] is the flat answer for the callers that need the words and not
/// the cells; it is built from this and never decides anything itself.
pub fn status_facts(s: &StatusStrip) -> Vec<StatusFact> {
    let mut facts = Vec::with_capacity(6);
    facts.push(StatusFact::State);
    // `endpoint · user`, or the endpoint alone. The separator is added **only** when
    // there is a user, so a local shell does not read "bash · ".
    //
    // The endpoint **is** the chain when the session went through one — the
    // window puts it there (`app.rs::status_strip`), because the chain and the
    // endpoint are the same thing on the bar: the machines the bytes
    // travelled through.
    let name = if s.user.is_empty() {
        s.endpoint.clone()
    } else {
        format!("{} · {}", s.endpoint, s.user)
    };
    // The **path** (`OSC 7`) goes with the endpoint and not with the note: it
    // says where the session is, and the note says what happened. The
    // separator is added only when there is a path, so a session with none
    // does not read "bash · ".
    let name = match &s.path {
        Some(path) if !path.is_empty() => format!("{name} · {path}"),
        _ => name,
    };
    // The **serial line** (`115200 8N1`) goes with the device, and the
    // separator is a **space** and not the ` · ` of the other two: the pair
    // is one fact — `COM3 115200 8N1` is how a device's manual writes it —
    // and a dot between them would read like two separate columns.
    let name = match &s.serial {
        Some(line) if !line.is_empty() => format!("{name} {line}"),
        _ => name,
    };
    // An empty name is no fact: drawing a cell for it would be a well with nothing in it.
    if !name.is_empty() {
        facts.push(StatusFact::Session(name));
    }
    // Broadcast **first**, before everything else on the right: the failure it prevents
    // is a person typing at four machines while believing they are typing at one, so it
    // is the one thing on this bar that must not be what a long note pushes off the
    // end. `paint_status` draws the first message in `text_primary` for the same reason,
    // which is [`status_text_color`]'s whole rule.
    if let Some(panes) = s.broadcast {
        facts.push(StatusFact::Message(crate::app::broadcast_label(panes)));
    }
    // The scrollback offset first, because it is the only thing on this bar a person
    // cannot work out for themselves: an output that has stopped scrolling and a shell
    // that has stopped printing look identical on the screen.
    if let Some(n) = s.history.filter(|n| *n > 0) {
        facts.push(StatusFact::Message(emuterra_session::tr!(
            "status.history-offset",
            "n" => &n.to_string()
        )));
    }
    // The **MCP server** the window is listening with — the network
    // transport. It is a **mode that is in force**, like the broadcast, and
    // not a thing that happened: so it goes before the note and the URL,
    // which are.
    //
    // It is the address the server bound, and it is on the bar because a
    // person who opened a port has to know that it is open.
    if let Some(level) = crate::mcp_host::warning_level() {
        facts.push(StatusFact::Message(emuterra_session::tr!(
            "status.mcp-level",
            "level" => level
        )));
    }
    if let Some(address) = crate::mcp_host::listening() {
        facts.push(StatusFact::Message(emuterra_session::tr!(
            "status.mcp-listening",
            "addr" => &address.as_str()
        )));
    }
    // The MCP tool call **in flight**: `MCP: <tool> on <session>`, in the
    // same `status.mcp-*` area as the listening address. The window sets it
    // from the activity log on its tick.
    if let Some((tool, session)) = &s.mcp_call {
        facts.push(StatusFact::Message(emuterra_session::tr!(
            "status.mcp-call",
            "tool" => tool.as_str(),
            "session" => session.as_str()
        )));
    }
    if !s.note.is_empty() {
        facts.push(StatusFact::Message(s.note.clone()));
    }
    // The URL under the pointer, **after** the note: the note is about
    // something that happened and the URL is about where the pointer is, and
    // the pointer moves. The clock stays last, because it is right-aligned
    // against the window's edge.
    if let Some(url) = &s.hover_url {
        facts.push(StatusFact::Message(url.clone()));
    }
    // The cells that sit left of the clock, in the order they read. The legacy
    // warning is the first of them: it is the one that must not go unseen.
    if let Some(name) = &s.recording {
        facts.push(StatusFact::Cell(
            StatusCellKind::Recording,
            emuterra_session::tr!("status.rec-cell", "name" => name.as_str()),
        ));
    }
    if s.legacy.is_some() {
        facts.push(StatusFact::Cell(
            StatusCellKind::Legacy,
            emuterra_session::tr!("status.legacy"),
        ));
    }
    if s.tunnels > 0 {
        facts.push(StatusFact::Cell(
            StatusCellKind::Tunnels,
            emuterra_session::tr!("status.tunnels", "n" => &s.tunnels.to_string()),
        ));
    }
    if let Some(ms) = s.latency_ms {
        facts.push(StatusFact::Cell(StatusCellKind::Latency, latency_label(ms)));
    }
    if !s.time.is_empty() {
        facts.push(StatusFact::Clock(s.time.clone()));
    }
    facts
}

/// The latency cell's words: `23 ms`, or `<1 ms` for a reply under a millisecond.
///
/// A reply that took no whole millisecond is still a **measurement**, so it is said
/// as one; the *absence* of a measurement is `None` upstream and draws no cell.
pub fn latency_label(ms: u32) -> String {
    if ms == 0 {
        emuterra_session::tr!("status.latency-under-1ms")
    } else {
        emuterra_session::tr!("status.latency", "ms" => &ms.to_string())
    }
}

/// The bottom bar's texts, left and right, as a pure function.
///
/// The **flat** answer: the session's name, then the right-hand texts in the order
/// [`status_facts`] gives them (the mode chip, the scrollback offset, the note, the URL,
/// the clock). The strip draws **cells**, so the painter reads [`status_facts`]; this is
/// for the readers that want the sentence — the parity and layout tests — and it decides
/// nothing that function has not already decided.
pub fn bottom_bar_texts(s: &StatusStrip) -> (String, Vec<String>) {
    let mut left = String::new();
    let mut right = Vec::new();
    for fact in status_facts(s) {
        match fact {
            StatusFact::State => {}
            StatusFact::Session(name) => left = name,
            StatusFact::Message(text) | StatusFact::Clock(text) | StatusFact::Cell(_, text) => {
                right.push(text)
            }
        }
    }
    (left, right)
}

/// The colour the `i`-th right-hand text on the status strip is drawn in.
///
/// ## Why one entry is **not** muted
///
/// [`paint_status`] draws every right-hand text in `text_muted`, which is right for a
/// clock and for a note that is about to be replaced. It is wrong for the broadcast
/// chip: the one accident this feature has to prevent is a person not seeing that the
/// mode is on, and `text_primary` on the bar's own `surface_2` is a pair
/// `themes.rs` audits at **text** level (4.5:1) — the same pair the bar's left-hand
/// session name is already drawn in. `accent` there is audited at 3:1, which is
/// WCAG 1.4.11's level for a *component*, not for a label, so the chip does not use it.
pub fn status_text_color(status: &StatusStrip, i: usize, cfg: &ChromeConfig) -> [f32; 4] {
    if i == 0 && status.broadcast.is_some() {
        cfg.text_primary
    } else {
        cfg.text_muted
    }
}

/// Where the clock's cell begins — the right edge of everything left of it.
///
/// One function for the painter and the hit map. With no clock (or one wider than the
/// strip) the run ends one `ui.spacing_unit` in from the window's edge, where a last
/// cell's trailing groove would.
pub(super) fn status_clock_left(
    m: &Measurer,
    cfg: &ChromeConfig,
    bar: &Band,
    facts: &[StatusFact],
) -> f32 {
    let right = bar.x + bar.w;
    facts
        .iter()
        .find_map(|fact| match fact {
            StatusFact::Clock(time) => Some(crate::widgets::status_cell(m, cfg, time, bar.h)),
            _ => None,
        })
        .filter(|cell| cell.band.w <= bar.w)
        .map_or(right - cfg.units(1.0), |cell| right - cell.band.w)
}

/// The pill's text: `↓ N new lines`, or `None` when there is nothing to say.
///
/// ## Why `None` and not an empty pill
///
/// Because a pill that is always on screen is a decoration over the bottom-right corner of
/// the grid, and a decoration that says nothing hides text to say nothing.
///
/// The arrow is `↓` and not `⤓` or `▼`: the text goes **down** the history towards the live
/// view, and the glyph every terminal on a desktop uses for "there is more below" is this
/// one. The count is spelled out in words as well as digits because `12` alone does not say
/// what it is a count of.
pub fn new_lines_label(unseen: usize) -> Option<String> {
    if unseen == 0 {
        return None;
    }
    // The **count's** plural is the catalogue's rule (`plural.rule`), so the
    // English says *line* and *lines* and the Serbian says *red*, *reda* and
    // *redova`. The English row is the sentence this function wrote before,
    // so no picture moves.
    let count = unseen.to_string();
    let key = match emuterra_session::i18n::plural_category(unseen as u64) {
        emuterra_session::i18n::PluralCategory::One => "status.new-lines-one",
        emuterra_session::i18n::PluralCategory::Few => "status.new-lines-few",
        emuterra_session::i18n::PluralCategory::Many => "status.new-lines-many",
    };
    Some(emuterra_session::tr!(key, "count" => &count))
}

/// The pill's band — bottom-right of the terminal band — or `None` when there is nothing
/// to say.
///
/// One function for the painter and the hit map, for the reason [`HitMap`] exists: a pill
/// drawn at one corner and clickable at another is a button that does nothing, and nothing
/// about a screenshot says so.
///
/// ## Why it is over the grid, deliberately
///
/// `terminal.padding_px` on both sides keeps it off the band's own edges, so what it covers is a
/// corner of the **text** and not the border the window drew. It is only ever drawn when the view
/// is scrolled back and there is unseen output — the state where the bottom-right corner is the
/// least informative thing on screen.
pub fn new_lines_pill(l: &Layout, cfg: &ChromeConfig, m: &Measurer, unseen: usize) -> Option<Band> {
    let label = new_lines_label(unseen)?;
    let pad = cfg.spacing_unit.max(0.0);
    let h = m.line_height() + pad * 2.0;
    let w = m.width(&label) + pad * 2.0;
    let x = l.terminal.x + l.terminal.w - w - cfg.terminal_padding.max(0.0);
    let y = l.terminal.y + l.terminal.h - h - cfg.terminal_padding.max(0.0);
    Some(Band::at(x, y, w, h))
}

/// The cells between the messages and the clock, **placed**, and the x where the
/// messages' room now ends.
///
/// One function for the painter and the hit map: the band a click lands on is the
/// band the cell was painted in. `clock_left` is where the clock's cell begins.
/// Cells are packed right to left against it and returned in **reading** order.
pub fn status_side_cells(
    m: &Measurer,
    cfg: &ChromeConfig,
    bar: &Band,
    facts: &[StatusFact],
    clock_left: f32,
) -> (
    Vec<(StatusCellKind, String, crate::widgets::StatusCell)>,
    f32,
) {
    let mut placed = Vec::new();
    let mut left = clock_left;
    for fact in facts.iter().rev() {
        let StatusFact::Cell(kind, text) = fact else {
            continue;
        };
        let cell = crate::widgets::status_cell(m, cfg, text, bar.h);
        if left - cell.band.w < bar.x {
            break;
        }
        left -= cell.band.w;
        placed.push((*kind, text.clone(), place_cell(cell, left, bar)));
    }
    placed.reverse();
    (placed, left)
}

/// A measured status cell, **placed** in the strip: the vocabulary measures at the
/// origin (its own rule — the widgets answer the size and the order, the caller places),
/// and this moves the cell's three bands to `x`, `bar`'s height.
pub(super) fn place_cell(
    cell: crate::widgets::StatusCell,
    x: f32,
    bar: &Band,
) -> crate::widgets::StatusCell {
    let placed = |b: Band| Band::at(x + b.x, bar.y + b.y, b.w, b.h);
    crate::widgets::StatusCell {
        band: placed(cell.band),
        text: placed(cell.text),
        groove: placed(cell.groove),
        edge: cell.edge,
    }
}

/// The **groove** between two of the strip's bands: one `ui.spacing_unit` wide, as tall
/// as the band it belongs to, drawn with the edge that band's cell **declares**.
///
/// [`paint_edge`] is the drawing, so a groove and a sunken field cannot look like two
/// different things: a `status_cell` declares [`Edge::Sunken`](crate::look::Edge::Sunken),
/// and this paints the line it asks for rather than an edge of its own. The fill is the
/// strip's own colour: the two lines are that colour's highlight and shadow and not two
/// roles, because the bar has one role in it and it is the dot.
pub(super) fn paint_groove(
    c: &mut Chrome,
    band: &Band,
    edge: crate::look::Edge,
    cfg: &ChromeConfig,
) {
    paint_edge(c, band, edge, cfg.status_bar_bg, None, cfg);
}
