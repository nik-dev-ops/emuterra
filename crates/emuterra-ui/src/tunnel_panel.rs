//! The tunnel panel's **model**.
//!
//! ## What this is, and what it is not
//!
//! The *Tools* side tab of the window shows the tunnels: their kind, their
//! bind, their state, their traffic and the reason of the last failure. This
//! module is the **model** of that panel — the rows, the text of a row, the
//! geometry of the sparkline, the duplicate, the reorder and the two
//! questions the panel asks.
//!
//! It draws **nothing** and it touches **no** session, **no** socket and
//! **no** clock. Everything here is a function of its arguments, so every
//! rule is a test with no display server and no host — the same arrangement
//! the file panes (`file_pane.rs`), the copy-mode machine (`copy_mode.rs`) and
//! the pane tree (`pane_tree.rs`) use, and for the same reason: the window's
//! two biggest files are `app.rs` and `chrome.rs`, and a rule that lives in
//! an event handler is a rule no test can reach.
//!
//! ## The three rules the model keeps
//!
//! 1. **The rows are a view, and the view cannot be changed by accident.**
//!    The panel holds `TunnelView`s — the manager's own read-only picture of
//!    a tunnel — and never a `TunnelSpec` it could edit. A drawing that
//!    changed the state would be a drawing that started a tunnel.
//! 2. **The warning is not the confirmation**. Turning
//!    `tunnels.expose_bind_warning` off removes the **sentence** that says
//!    what the exposure means; the **question** — and with it the person's
//!    answer that a bind outside the loopback needs — stays. A setting nobody
//!    meant to touch must not expose a tunnel to the network.
//! 3. **A copy does not start by itself.** The duplicate of a tunnel has a
//!    new name and **autostart off**: a tunnel that is raised when a
//!    session opens is a statement about the *session*, and a copy of it is
//!    not that statement.
//!
//! ## The order is the panel's own
//!
//! The manager's `snapshot()` hands the tunnels over in the order it holds
//! them. The panel keeps its **own** order (`Vec<TunnelId>`), because a
//! person reorders the rows by dragging them and the manager has no reason
//! to care about the order of a list on the screen. The order holds **ids**
//! and not indices: an index slides when a tunnel is removed, and a row
//! that moved under the pointer is a row that is clicked by mistake.

use std::collections::HashMap;

use emuterra_session::tr;
use emuterra_tunnels::{exposure_warning, TunnelId, TunnelSpec, TunnelView};

use crate::chrome::Band;

/// The panel's rows, the order they are drawn in and the selected row.
///
/// The fields are **private** and the accessors are the only way in: a panel
/// whose order could be edited behind its back is a panel whose drawn row
/// and whose clickable row can disagree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TunnelPanel {
    /// The rows, in the order the manager handed them over.
    rows: Vec<TunnelView>,
    /// The **display** order: the ids, in the order they are drawn.
    order: Vec<TunnelId>,
    /// The selected row, as an index into the **display** order.
    selected: Option<usize>,
    /// The first row shown — the sidebar's wheel moves it.
    scroll: usize,
    /// The **traffic** of each tunnel: the per-second buckets the sparkline is
    /// drawn from.
    ///
    /// Empty until somebody measures it — the runtime's snapshot does not carry
    /// traffic yet — and a sparkline with no buckets draws nothing, which is
    /// the honest answer for a tunnel whose traffic nobody has counted.
    traffic: HashMap<TunnelId, Vec<u64>>,
    /// Where the **keyboard** is in this panel, when the panel has it.
    ///
    /// `None` while the panel does not have the keyboard: the focus ring says
    /// where the keys go, and a ring on a panel nobody can type at is a lie.
    ///
    /// It is the panel's own answer and not the window's, for the reason the
    /// rows are the panel's own: the painter and the click handler read the
    /// **same** panel, and a second copy of "where is the keyboard" could
    /// disagree with it.
    keyboard: Option<crate::chrome::PanelKeyboard>,
}

impl TunnelPanel {
    /// A panel over the rows the manager handed over.
    ///
    /// The display order starts as the manager's order: a panel that
    /// reordered its rows on the way in would show the person something
    /// they did not ask for.
    pub fn new(rows: Vec<TunnelView>) -> Self {
        let order = rows.iter().map(|row| row.id).collect();
        Self {
            rows,
            order,
            selected: None,
            scroll: 0,
            traffic: HashMap::new(),
            keyboard: None,
        }
    }

    /// The panel's rows, **refreshed** from the manager.
    ///
    /// The **order is kept**: a tunnel that is still there keeps its place, a
    /// tunnel that is new goes to the end, and a tunnel that is gone takes its
    /// place with it. A panel that rebuilt its order from the manager's list
    /// on every frame would forget a person's arrangement the moment the
    /// manager's own order changed — and the manager's order is not the
    /// person's.
    ///
    /// The **selection** follows its row, for the reason
    /// [`Self::move_row`] gives: a selection that stayed on the *index* would
    /// name a different tunnel after a refresh.
    pub fn refresh(&mut self, rows: Vec<TunnelView>) {
        let ids: Vec<TunnelId> = rows.iter().map(|row| row.id).collect();
        // The **selected tunnel**, taken **before** the order moves: the
        // selection is an index, and an index that is read after the order
        // changed names a different tunnel.
        let selected = self
            .selected
            .and_then(|index| self.order.get(index).copied());
        self.order.retain(|id| ids.contains(id));
        for id in &ids {
            if !self.order.contains(id) {
                self.order.push(*id);
            }
        }
        self.traffic.retain(|id, _| ids.contains(id));
        self.rows = rows;
        self.selected = selected.and_then(|id| self.order.iter().position(|other| *other == id));
    }

    /// The traffic of a tunnel: the per-second buckets of the last window.
    ///
    /// Empty when nobody has measured it, and an **empty slice** and not
    /// `None`: the sparkline's own rule already says that a ring with no
    /// traffic draws nothing, and a second "there is no traffic" answer would
    /// be a second thing to keep in step.
    pub fn traffic(&self, id: TunnelId) -> &[u64] {
        self.traffic.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Sets the traffic of a tunnel.
    ///
    /// The buckets are the metrics ring's own — one per second over
    /// `tunnels.metrics_window_s` seconds — and the panel keeps them so the
    /// painter and the hit map read the same numbers.
    ///
    /// Only for a tunnel the panel lists: a sample for an id that is not (or no
    /// longer) a row would be kept for ever and drawn by nobody.
    pub fn set_traffic(&mut self, id: TunnelId, buckets: Vec<u64>) {
        if self.rows.iter().any(|row| row.id == id) {
            self.traffic.insert(id, buckets);
        }
    }

    /// The rows, in the manager's order.
    pub fn rows(&self) -> &[TunnelView] {
        &self.rows
    }

    /// How many tunnels are **running** — open and carrying traffic. A tunnel that
    /// is starting, backing off, stopped or failed is not up, so it is not counted.
    pub fn running_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.state == emuterra_tunnels::TunnelState::Running)
            .count()
    }

    /// How many rows the panel holds.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the panel holds no rows at all.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The rows **in the order they are drawn**.
    ///
    /// A row the order does not name is not drawn: the order is the panel's
    /// own, and a row that is in neither is a row the person cannot reach.
    pub fn ordered(&self) -> Vec<&TunnelView> {
        self.order
            .iter()
            .filter_map(|id| self.rows.iter().find(|row| row.id == *id))
            .collect()
    }

    /// The first row shown.
    pub fn scroll(&self) -> usize {
        self.scroll
    }

    /// Moves the first row shown by `delta` (positive = down), clamped to the
    /// rows; says whether it moved.
    pub fn scroll_by(&mut self, delta: i64) -> bool {
        let last = self.order.len().saturating_sub(1) as i64;
        let next = (self.scroll as i64 + delta).clamp(0, last) as usize;
        let moved = next != self.scroll;
        self.scroll = next;
        moved
    }

    /// The selected row, as an index into the **display** order.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Select a row, by its index in the display order.
    ///
    /// An index past the last row selects **nothing**: a selection that
    /// names a row that is not there is a selection the window cannot draw.
    pub fn select(&mut self, index: usize) {
        self.selected = if index < self.order.len() {
            Some(index)
        } else {
            None
        };
    }

    /// Move a row to another place in the display order.
    ///
    /// The row that moves is the one at `from`; it ends up at `to`. An index
    /// that names no row changes **nothing** and answers `false`: a drag
    /// that lands outside the list is not a move, and a panel that guessed
    /// where the row went would put it somewhere nobody put it.
    ///
    /// The **selection follows the row**: a person who has a row selected
    /// and drags it expects the selection to stay on that row and not on
    /// the row that took its place.
    pub fn move_row(&mut self, from: usize, to: usize) -> bool {
        if from >= self.order.len() || to >= self.order.len() {
            return false;
        }
        let id = self.order.remove(from);
        self.order.insert(to, id);
        self.selected = self.selected.map(|selected| {
            if selected == from {
                to
            } else if from < selected && selected <= to {
                selected - 1
            } else if to <= selected && selected < from {
                selected + 1
            } else {
                selected
            }
        });
        true
    }

    /// The rows' **names**, in the order they are drawn.
    ///
    /// The order the person arranged is written back to the tunnels file, and
    /// the file names its tunnels — so the write-back needs the **names** and
    /// not the ids: an id is the running manager's, and it is gone when the
    /// window is closed.
    pub fn names_in_order(&self) -> Vec<String> {
        self.ordered().iter().map(|row| row.name.clone()).collect()
    }

    /// The **duplicate** of a tunnel: a spec with a new name and **no**
    /// autostart.
    ///
    /// It answers `None` for a tunnel the panel does not hold: a duplicate
    /// of a tunnel that is not there is not a tunnel.
    ///
    /// The new name is the **first free** `<name> (n)`, starting at `2` —
    /// the name the person reads is the name that is not taken, and a
    /// duplicate that took a name that is already there would be two rows
    /// the person cannot tell apart.
    pub fn duplicate(&self, id: TunnelId) -> Option<TunnelSpec> {
        let view = self.rows.iter().find(|row| row.id == id)?;
        let taken: Vec<String> = self.rows.iter().map(|row| row.name.clone()).collect();
        Some(duplicate_of(view, &taken))
    }

    /// The text of a row, by its index in the display order.
    pub fn row_text_at(&self, index: usize) -> Option<String> {
        self.ordered().get(index).map(|row| row_text(row))
    }

    /// Where the **keyboard** is in this panel, when the panel has it.
    pub fn keyboard(&self) -> Option<crate::chrome::PanelKeyboard> {
        self.keyboard
    }

    /// Puts the **keyboard** in the panel — or takes it out, with `None`.
    ///
    /// The window owns the decision (the panel's keys are the window's), and the
    /// panel owns the answer, for the reason the rows are the panel's own: the
    /// painter and the click handler read the **same** panel.
    pub fn set_keyboard(&mut self, keyboard: Option<crate::chrome::PanelKeyboard>) {
        self.keyboard = keyboard;
    }
}

/// The **duplicate** of a tunnel — a spec with a new name and no autostart.
///
/// The name is the first free `<base> (n)`, starting at `2`, where `base`
/// is the original name **without** a counter of its own: the duplicate of
/// `logs` is `logs (2)` and the duplicate of `logs (2)` is `logs (3)` and
/// not `logs (2) (2)`.
pub fn duplicate_of(view: &TunnelView, taken: &[String]) -> TunnelSpec {
    let base = base_name(&view.name);
    let mut name = format!("{base} (2)");
    let mut counter = 2u32;
    while taken.iter().any(|other| other == &name) {
        counter += 1;
        name = format!("{base} ({counter})");
    }
    let mut spec = TunnelSpec::new(name, view.kind, view.session.clone())
        .with_bind(view.bind.clone())
        .with_port(view.port)
        .with_autostart(false)
        .with_exit_on_failure(view.exit_on_failure)
        .with_gateway_ports(view.gateway_ports);
    if let (Some(host), Some(port)) = (view.target_host.as_deref(), view.target_port) {
        spec = spec.with_target(host, port);
    }
    spec
}

/// The name of a tunnel **without** its own counter.
///
/// `logs` stays `logs` and `logs (2)` becomes `logs` — the counter is a
/// copy's mark and not part of the name the person chose.
fn base_name(name: &str) -> &str {
    let Some(open) = name.rfind(" (") else {
        return name;
    };
    if !name.ends_with(')') {
        return name;
    }
    let inner = &name[open + 2..name.len() - 1];
    if inner.is_empty() || !inner.bytes().all(|b| b.is_ascii_digit()) {
        return name;
    }
    &name[..open]
}

/// The text of one row: the kind, the name, the bind, the target, the state
/// and the reason of the last failure.
///
/// The **kind is a letter** — `L`, `R`, `D` — because those are the letters
/// OpenSSH uses, and a person who writes `-L` in a ticket and reads `L` in
/// the panel is reading the same thing.
///
/// The **target** is where the traffic goes: the server the tunnel rides
/// for a `-L` and a `-D`, and the host and port the **server** connects to
/// for a `-R`. The `-R` tunnel's own session is not named here, because the
/// target is the fact a person needs and the session is in the row's own
/// field.
///
/// The **reason** is appended to the state when there is one: a panel that
/// says *failed* without saying why sends the person to the wrong place.
pub fn row_text(view: &TunnelView) -> String {
    // The **state, and the reason of a failure, come right after the name**: in
    // a narrow sidebar the end of the line is what the ellipsis takes, and
    // "t1 failed: refused" is worth more than the far end's address.
    let mut state = view.state.as_str().to_string();
    if let Some(reason) = &view.reason {
        if !reason.is_empty() {
            state.push_str(": ");
            state.push_str(reason);
        }
    }
    format!(
        "{} {} · {} · {}:{} -> {}",
        view.kind.letter(),
        view.name,
        state,
        view.bind,
        view.port,
        target_of(view),
    )
}

/// Where a tunnel's traffic goes.
fn target_of(view: &TunnelView) -> String {
    match (view.target_host.as_deref(), view.target_port) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        _ => view.session.clone(),
    }
}

/// The **sparkline**'s geometry: one band per second of traffic.
///
/// The buckets are the metrics ring's own (`TrafficRing::buckets` — one
/// bucket per second over `tunnels.metrics_window_s` seconds, zero-filled
/// for the silent seconds). The bands are drawn **bottom-up**: a second
/// with traffic is a band from the bottom of the strip, and a second
/// without is no band at all (a zero-height band is not worth drawing).
///
/// The **peak** is the height of the whole strip: the busiest second in the
/// window reaches the top, and every other second is a fraction of it. A
/// sparkline that scaled to anything else would show a quiet minute as a
/// busy one.
///
/// There are **no more bands than there are pixels**: a strip that is
/// forty pixels wide draws forty seconds of it, and the **newest** ones —
/// the traffic of the last few seconds is what a person is watching. The
/// geometry is in the strip's own coordinates (the origin is its top-left
/// corner), so the painter offsets it and does not compute it.
///
/// An empty ring, a ring with no traffic at all and a strip with no room
/// draw **nothing**: there is no shape to draw, and a zero-height band is
/// not a shape.
pub fn sparkline(buckets: &[u64], width_px: f32, height_px: f32) -> Vec<Band> {
    if buckets.is_empty() || width_px <= 0.0 || height_px <= 0.0 {
        return Vec::new();
    }
    let peak = buckets.iter().copied().max().unwrap_or(0);
    if peak == 0 {
        return Vec::new();
    }
    let shown = (width_px.max(1.0) as usize).min(buckets.len());
    let slice = &buckets[buckets.len() - shown..];
    let band_width = width_px / slice.len() as f32;
    slice
        .iter()
        .enumerate()
        .map(|(index, bytes)| {
            let height = height_px * (*bytes as f32 / peak as f32);
            Band {
                x: index as f32 * band_width,
                y: height_px - height,
                w: band_width,
                h: height,
            }
        })
        .collect()
}

/// What the panel is asking about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionKind {
    /// *May this tunnel listen outside the loopback?*
    Expose,
    /// *That port is taken.*
    PortTaken,
}

/// One answer a person can give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Use this port instead of the taken one.
    ChangePort(u16),
    /// Let the program find a free port.
    PickFree,
    /// Refuse.
    Cancel,
    /// Confirm the exposure.
    Confirm,
}

/// A question the panel asks.
///
/// The **sentence** explains the question and the **answers** are what a
/// person may say about it. The sentence may be **empty** — that is what
/// `tunnels.expose_bind_warning = false` does — and the answers never are:
/// a question with no answer is not a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// What the question is about.
    pub kind: QuestionKind,
    /// The sentence that explains it. Empty when the warning is off.
    pub sentence: String,
    /// The answers, in the order they are offered.
    pub answers: Vec<Answer>,
}

impl Question {
    /// Whether one of the answers is the one named.
    pub fn offers(&self, answer: &Answer) -> bool {
        self.answers.contains(answer)
    }
}

/// The question asked when a bind is outside the loopback.
///
/// The **confirmation is never removed**: the warning is a sentence and the
/// confirmation is the person's answer, and turning the sentence off is not
/// an answer to the question. The sentence is the tunnels crate's own —
/// `exposure_warning` — so the panel and the refusal in `bind_ok` cannot
/// say two different things about the same bind.
pub fn expose_question(bind: &str, warning_enabled: bool) -> Question {
    Question {
        kind: QuestionKind::Expose,
        sentence: if warning_enabled {
            exposure_warning(bind)
        } else {
            String::new()
        },
        answers: vec![Answer::Confirm, Answer::Cancel],
    }
}

/// The question asked when a port is **taken**.
///
/// It has **three** answers and they are the only ones: change the port,
/// let the program find a free one, or refuse. There is no fourth — *start
/// it anyway* — because a listener that cannot bind is not a tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortConflict {
    /// The address the listener wanted.
    pub bind: String,
    /// The port that is taken.
    pub port: u16,
    /// A free port the program found.
    pub free_port: u16,
}

impl PortConflict {
    /// The **three** answers to the conflict.
    pub fn answers(&self) -> Vec<Answer> {
        vec![
            Answer::ChangePort(self.free_port),
            Answer::PickFree,
            Answer::Cancel,
        ]
    }

    /// The question itself.
    pub fn question(&self) -> Question {
        Question {
            kind: QuestionKind::PortTaken,
            sentence: tr!(
                "tunnel-panel.port-taken",
                "port" => &self.port.to_string(),
                "bind" => &self.bind,
            ),
            answers: self.answers(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_base_name_drops_a_counter_of_its_own() {
        assert_eq!(base_name("logs"), "logs");
        assert_eq!(base_name("logs (2)"), "logs");
        assert_eq!(base_name("logs (x)"), "logs (x)");
        assert_eq!(base_name("logs (2"), "logs (2");
    }
}
