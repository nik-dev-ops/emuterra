use super::*;

/// One tab of the tab strip.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    pub title: String,
    /// Semantic tab accent, blended into the theme's surface by the painter.
    pub color: Option<String>,
    pub active: bool,
    /// Which kind of session the tab holds, so the strip can draw the right icon.
    pub kind: SessionKind,
    /// Whether the session is **up**: connected, or a local shell that is running.
    ///
    /// A tab whose session is still connecting is `active` and is not `connected`, and
    /// the two are different facts — the tab strip marks a tab that has not answered yet
    /// so a person does not read an empty tab as a closed one.
    pub connected: bool,
    /// This is the pinned **Home** tab, which owns no session.
    ///
    /// ## Why a `bool` and not a third [`SessionKind`]
    ///
    /// `kind` answers *what session is behind this tab*, and Home has none — so making
    /// Home a `SessionKind` would give the answer "a local shell", which is false in a
    /// way somebody would one day rely on. `home` is the separate fact that decides the
    /// three things `kind` does not: the strip draws the `home` icon rather than a
    /// console window, the **title is empty**, and there is **no close cross**.
    ///
    /// A Home tab also carries `connected: false` and `kind: Local` because those
    /// fields are not optional. Nothing reads them for a Home tab, and `home` is what
    /// every reader asks first.
    pub home: bool,
    /// Whether this tab is in the **broadcast's selection**.
    ///
    /// The strip draws a small dot for it, whether or not the broadcast is on: the
    /// selection is prepared **before** the mode is switched on, and a mark that only
    /// appeared once `Ctrl+Shift+B` was pressed would make the preparation invisible.
    ///
    /// It is a fact about the **window's** selection and not about the tab's session,
    /// which is why it is read from `tab_titles` every frame instead of stored in a
    /// pane: a closed tab cannot leave a stale dot behind.
    pub broadcast: bool,
    /// Whether an MCP tool call is in flight on this tab (or just finished and
    /// its badge is lingering): the strip draws the agent badge and the
    /// tooltip names the tool.
    pub agent: bool,
}
impl Tab {
    /// The icon the strip draws for this tab.
    ///
    /// One function so the painter and anything that has to say what a tab is cannot
    /// disagree: `home` wins over `kind`, which is the whole rule.
    pub fn icon(&self) -> crate::icons::IconId {
        if self.home {
            crate::icons::IconId("home")
        } else if self.kind == crate::chrome::SessionKind::Remote && !self.connected {
            crate::icons::IconId("warning")
        } else {
            self.kind.icon()
        }
    }
}

/// The padding between a tab's right edge and its close cross's centre.
pub(super) const TAB_CLOSE_PAD: f32 = 8.0;
/// How far the cross's centre sits inside that padding.
pub(super) const TAB_CLOSE_INSET: f32 = 6.0;
/// One of the strip's lengths at the interface's scale. The constants below are
/// the lengths at a scale of one.
pub(super) fn scaled(cfg: &ChromeConfig, px: f32) -> f32 {
    px * cfg.scale
}

/// The room a tab keeps at its right for the close cross: the cross's own
/// padding, the mark's half width and a **gap** so the label never touches the
/// mark. The mark scales with the interface (`small_icon_px`); the
/// bare pixel constants did not, so at 150 % the label met the cross.
pub(super) fn tab_cross_room(cfg: &ChromeConfig) -> f32 {
    let half_mark = (cfg.small_icon_px * 0.5).max(scaled(cfg, TAB_CLOSE_HIT_R * 0.5));
    scaled(cfg, TAB_CLOSE_PAD + TAB_CLOSE_INSET) + half_mark + cfg.units(2.0)
}

/// The narrowest a tab may be, in pixels.
///
/// ## Why not 48
///
/// 48 was the value here until the close cross got its own hit target, and at 48 the
/// cross covered the tab's **middle**: the cross's centre is `w - 14` and its target is
/// 20 px wide, so it spans `w - 24 .. w - 4`, and the geometric centre `w / 2` is
/// inside that whenever `w <= 48`. A tab at the minimum width was therefore mostly a
/// close button — the middle of the tab, which is where a person aims, closed it.
///
/// Found by a test that predates the cross: `a_click_at_a_buttons_centre_returns_that_
/// button` clicks the centre of every button including each tab, and it answered
/// `TabClose(1)` where it expected `Tab(1)`. The test was right and the width was
/// wrong.
pub(super) const TAB_MIN_W: f32 = 96.0;

/// The narrowest the pinned **Home** tab is drawn, in pixels.
///
/// The point of a number is that it is a floor and not the answer: the tab is as wide
/// as its icon and its padding, and this is what stops a 16 px icon from becoming a 24
/// px target.
///
/// Not `TAB_MIN_W`, and the difference is the whole look: a session tab needs room for
/// an icon, a name and a close cross, and the Home tab has neither the name nor the
/// cross.
pub(super) const TAB_HOME_MIN_W: f32 = 44.0;

/// The narrowest a tab is drawn, in pixels.
///
/// Public so a test can assert that it really built a tab **at** the minimum: the
/// property "the middle of a tab is not its cross" is vacuous for a tab that is
/// wider than the cross can reach, and a test that cannot tell whether its premise
/// holds is a test that measures nothing.
pub fn tab_min_width() -> f32 {
    TAB_MIN_W
}

/// The edge of a tab's close target, in pixels (at least 24).
pub fn tab_close_hit_edge() -> f32 {
    TAB_CLOSE_HIT_R * 2.0
}

/// The widest a session tab grows, in pixels.
///
/// Public for the reason [`tab_min_width`] is: the strip's two ends are the numbers a
/// test asserts against, and a test that typed its own would pass for a strip that
/// had drifted from both.
pub fn tab_max_width() -> f32 {
    TAB_MAX_W
}

/// Half the size of the cross's **hit target**, in pixels.
///
/// 12 px rather than the cross's own 7: a 7 px target is smaller than a fingertip
/// and than a mouse's useful precision, and the target is invisible — a person is
/// aiming at what they can see. Closing a session tab is destructive for a live
/// SSH session, so this target has no density excuse. It stays inside the tab, so
/// it cannot steal a click meant for the tab itself.
pub(crate) const TAB_CLOSE_HIT_R: f32 = 12.0;

/// The gap between two tabs in the strip, in pixels.
pub(super) const TAB_GAP: f32 = 8.0;

/// The **widest** a session tab grows, in pixels.
///
/// The title is ellipsized to what is left, so a long session name cannot make one tab
/// as wide as the strip. 220 is about three times [`TAB_MIN_W`] and is what a tab of
/// `user@host: /a/long/directory` measures: past that the name is a paragraph and the
/// tab is a column.
pub(super) const TAB_MAX_W: f32 = 220.0;

/// The width of one of the strip's **scroll arrows**, in pixels.
///
/// `20`, which is more than the `small_icon_px` icon it holds and less than a tab at
/// its minimum: the arrows appear only once the tabs are at that minimum, and an arrow
/// wider than a tab would take more room than the tab it reveals.
pub(super) const TAB_ARROW_W: f32 = 20.0;

/// What one tab of a strip measures its natural width from.
///
/// The session strip and the Settings page's category strip are the **one** tab
/// idiom, and their content is the only thing that differs: an icon, a title and
/// the room for a close cross, or a title and a key count. [`strip_window`] is
/// the one home for that content's width.
#[derive(Debug, Clone, Copy)]
pub(super) enum TabContent<'a> {
    /// A session tab: its kind's icon, its title and the room its close cross
    /// keeps whether or not the pointer is over it.
    Session {
        icon: f32,
        title: &'a str,
        cross: f32,
    },
    /// A category tab: the name and the key count at its right end.
    Category { title: &'a str, count: &'a str },
}

/// One strip's numbers — the session strip's own constants, or the page's
/// on-grid ones.
///
/// `grid` is the grid the **equal-shrink** target is floored to. The session
/// strip's numbers pre-date the grid rule and stay as they are, so it passes
/// `0.0`; the page passes `ui.spacing_unit`, so its widths land on the grid even
/// when the shrink target would not.
#[derive(Debug, Clone, Copy)]
pub(super) struct StripMetrics {
    pub(super) pad: f32,
    /// The gap between two tabs.
    pub(super) gap: f32,
    /// The gap between a session tab's icon and its title. The page has no icon;
    /// it passes the same one-unit gap its content uses.
    pub(super) icon_gap: f32,
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) arrow: f32,
    pub(super) grid: f32,
}

/// The one strip-window answer: every tab's natural width, the equal shrink,
/// the arrows and the whole-tab window.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct StripWindow {
    /// One band per input, in order; `None` when the tab is off the window.
    pub(super) bands: Vec<Option<Band>>,
    pub(super) left_arrow: Option<Band>,
    pub(super) right_arrow: Option<Band>,
    pub(super) scroll: usize,
    pub(super) max_scroll: usize,
    pub(super) overflow: bool,
    /// The tabs' natural width **before** the equal shrink. A caller's state,
    /// so a test can show the shrink branch ran rather than that nothing
    /// overflowed.
    pub(super) natural_total: f32,
    /// The floored target the equal shrink used, or `None` when the tabs fit
    /// without one. Its presence is the branch's own evidence.
    pub(super) shrink_target: Option<f32>,
}

/// `value` rounded **down** to `grid`; `0.0` leaves it alone.
pub(super) fn snap_down_to_grid(value: f32, grid: f32) -> f32 {
    if grid <= 0.0 || !grid.is_finite() {
        return value.max(0.0);
    }
    ((value / grid).floor() * grid).max(0.0)
}

/// The natural width of one tab, from its content and the caller's metrics.
pub(super) fn natural_width(
    m: &Measurer,
    cfg: &ChromeConfig,
    metrics: &StripMetrics,
    content: &TabContent<'_>,
) -> f32 {
    let natural = match content {
        TabContent::Session { icon, title, cross } => {
            // The painter's own grouping: `pad + icon + gap` is where the title
            // starts and `cross` is its room on the right. Keeping the order is
            // what lets the title fit exactly instead of losing a glyph to one
            // ULP.
            metrics.pad + icon + metrics.icon_gap + m.width(title) + cross
        }
        // The page's title and count are measured to the grid, because its
        // every band is.
        TabContent::Category { title, count } => {
            metrics.pad
                + on_grid(m.width(title), cfg)
                + metrics.gap
                + on_grid(m.width(count), cfg)
                + metrics.pad
        }
    };
    natural.clamp(metrics.min, metrics.max)
}

/// The one strip geometry: natural widths, equal shrink, arrows, whole-tab
/// window — shared by the session strip and the Settings page's category strip.
///
/// `start_x` is where the scrollable tabs begin (after a pinned Home tab) and
/// `right_limit` where they end (before the new-tab button). The **first** tab
/// in a window too narrow for one is clamped and still shown; every later tab
/// that does not fit is `None`.
#[allow(
    clippy::too_many_arguments,
    reason = "the strip's geometry is one expression over the caller's strip, metrics, contents, bounds and scroll; a struct would only rename them for two call sites"
)]
pub(super) fn strip_window(
    m: &Measurer,
    cfg: &ChromeConfig,
    strip: Band,
    metrics: &StripMetrics,
    contents: &[TabContent<'_>],
    start_x: f32,
    right_limit: f32,
    scroll: usize,
) -> StripWindow {
    let n = contents.len();
    let mut widths: Vec<f32> = contents
        .iter()
        .map(|content| natural_width(m, cfg, metrics, content))
        .collect();
    let total = |widths: &[f32]| -> f32 {
        widths.iter().sum::<f32>() + metrics.gap * n.saturating_sub(1) as f32
    };
    let available = (right_limit - start_x).max(0.0);
    let natural_total = total(&widths);
    let mut overflow = natural_total > available + 0.01;
    let mut shrink_target = None;
    if overflow && n > 0 {
        let target =
            ((available - metrics.gap * n.saturating_sub(1) as f32) / n as f32).max(metrics.min);
        // The page's target is floored to the grid so its bands stay on it; the
        // session strip's `grid` is `0.0` and keeps its pre-existing numbers.
        let target = snap_down_to_grid(target, metrics.grid).max(metrics.min);
        shrink_target = Some(target);
        for width in &mut widths {
            *width = width.min(target);
        }
        overflow = total(&widths) > available + 0.01;
    }

    let (mut x, limit, left_arrow, right_arrow) = if overflow {
        let arrow = metrics.arrow.min(strip.w);
        let left = Band::at(start_x, strip.y, arrow, strip.h);
        let right = Band::at(right_limit - arrow, strip.y, arrow, strip.h);
        let inner = left.x + left.w + metrics.gap;
        (
            inner,
            (right.x - metrics.gap).max(inner),
            Some(left),
            Some(right),
        )
    } else {
        (start_x, right_limit, None, None)
    };

    // The furthest window: scan backwards while the tabs fit.
    let mut max_scroll = 0usize;
    if overflow {
        let mut used = 0.0f32;
        for i in (0..n).rev() {
            let add = widths[i] + if used > 0.0 { metrics.gap } else { 0.0 };
            if used > 0.0 && used + add > (limit - x) + 0.01 {
                break;
            }
            used += add;
            max_scroll = i;
        }
    }
    let scroll = scroll.min(max_scroll);

    let mut bands = vec![None; n];
    let mut first = true;
    for i in scroll..n {
        let mut width = widths[i];
        if x + width > limit + 0.01 {
            if !first {
                break;
            }
            // A strip too narrow for one minimum tab still shows one, clamped.
            width = (limit - x).max(0.0);
        }
        if width < 1.0 {
            break;
        }
        bands[i] = Some(Band::at(x, strip.y, width, strip.h));
        first = false;
        x += widths[i] + metrics.gap;
    }

    StripWindow {
        bands,
        left_arrow,
        right_arrow,
        scroll,
        max_scroll,
        overflow,
        natural_total,
        shrink_target,
    }
}

/// What the tab strip draws, given the tabs and the scroll window.
///
/// ## Why this is one function
///
/// The strip has three answers that must agree: how wide a tab is, which tabs fit in
/// the window, and where the scroll arrows are. [`hit_map`] and [`paint_tabs`] used to
/// share the widths by accident — the painter read the map — and the widths were
/// computed inline with a `break` that made every tab past the edge unreachable. Now
/// the plan is computed once, and the painter draws exactly the bands the map built.
///
/// ## The three widths, in order
///
/// 1. Every session tab's natural width is its **measured content**, capped at
///    [`TAB_MAX_W`] and floored at [`TAB_MIN_W`].
/// 2. If the whole strip does not fit, every session tab is shrunk to the **same**
///    target, down to [`TAB_MIN_W`] — not proportionally, because a short name beside a
///    long one would leave the short tab huge and the long one unreadable.
/// 3. If the strip still does not fit at the minimum, the **arrows appear** and the
///    strip shows a contiguous window from `scroll` — whole tabs only, so no tab is
///    ever half drawn or half clickable.
///
/// The **Home** tab is pinned at the left: it is not in the window and never scrolls.
#[derive(Debug, Clone, PartialEq)]
pub struct TabStripPlan {
    /// One spot per **visible** tab, in strip order.
    pub tabs: Vec<Spot>,
    /// One spot per visible **session** tab's close cross.
    pub closes: Vec<Spot>,
    /// The left scroll arrow, when the strip overflows.
    pub left_arrow: Option<Spot>,
    /// The right scroll arrow, when the strip overflows.
    pub right_arrow: Option<Spot>,
    /// The new-tab button, when the strip has room to draw it.
    pub new_tab: Option<Spot>,
    /// The shell selector and its visible option rows.
    pub shell_choice: Option<Spot>,
    pub shell_options: Vec<Spot>,
    /// The **session tab** the window starts at, clamped to `0..=max_scroll`.
    pub scroll: usize,
    /// The furthest the window may scroll.
    pub max_scroll: usize,
    /// Whether the tabs do not fit at their minimum — which is also the answer to
    /// "are the arrows drawn".
    pub overflow: bool,
}

/// The shell selector's small piece of view state, grouped so the tab-strip
/// geometry keeps one coherent input instead of several parallel arguments.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShellChoiceState<'a> {
    pub labels: &'a [String],
    pub open: bool,
}
impl TabStripPlan {
    /// Whether the tab at this **strip** index is one of the visible ones.
    pub fn shows(&self, tab: usize) -> bool {
        self.tabs.iter().any(|s| s.hit == Hit::Tab(tab))
    }
}

/// The tab strip's geometry — the **one** answer the painter and the hit map share.
///
/// `scroll` is the person's request (a wheel notch, an arrow press); the plan
/// **clamps** it, so a scroll past the end cannot leave a blank strip and a stale
/// value after a tab closed cannot hide every tab.
pub fn tab_strip(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    tabs: &[Tab],
    scroll: usize,
) -> TabStripPlan {
    tab_strip_with_shell_choice(l, cfg, m, tabs, scroll, ShellChoiceState::default())
}

/// The width the shell selector's **label** needs, with the air around it.
///
/// The **one** answer: the plan sizes the selector with it and the painter
/// leaves the same air, so the label is never cut. The air is the left pad,
/// the gap before the chevron, the chevron's own room and the band's right
/// margin — the four terms the painter's ellipsize bound is made of.
///
/// Public because a test has to be able to ask the question the painter
/// answers ("does the text fit?"), and a test that recomputed the padding
/// would be testing its own arithmetic.
pub fn shell_choice_label_width(cfg: &ChromeConfig, m: &Measurer, label: &str) -> f32 {
    m.width(label)
        + scaled(
            cfg,
            TAB_PAD + cfg.units(SHELL_GAP + SHELL_CHEVRON + SHELL_MARGIN),
        )
}

/// The selector's chevron, the gap before it and the margin after it, in
/// spacing units at a scale of one.
const SHELL_CHEVRON: f32 = 3.0;
const SHELL_GAP: f32 = 2.0;
const SHELL_MARGIN: f32 = 2.0;

/// Where the chevron stands in the selector's `band`.
pub fn shell_choice_chevron(cfg: &ChromeConfig, band: &Band) -> Band {
    let edge = scaled(cfg, cfg.units(SHELL_CHEVRON)).min(band.h).max(1.0);
    Band::at(
        band.x + band.w - scaled(cfg, cfg.units(SHELL_MARGIN)) - edge,
        band.y + (band.h - edge) * 0.5,
        edge,
        edge,
    )
}

/// The room the selector's label has: from its left pad to the gap before the
/// chevron.
pub fn shell_choice_label_room(cfg: &ChromeConfig, band: &Band) -> f32 {
    let chevron = shell_choice_chevron(cfg, band);
    (chevron.x - scaled(cfg, cfg.units(SHELL_GAP)) - band.x - scaled(cfg, TAB_PAD)).max(0.0)
}

/// The geometry shared by the tab strip and its local-shell selector.
pub fn tab_strip_with_shell_choice(
    l: &Layout,
    cfg: &ChromeConfig,
    m: &Measurer,
    tabs: &[Tab],
    scroll: usize,
    shell_choice: ShellChoiceState<'_>,
) -> TabStripPlan {
    let mut plan = TabStripPlan {
        tabs: Vec::new(),
        closes: Vec::new(),
        left_arrow: None,
        right_arrow: None,
        new_tab: None,
        shell_choice: None,
        shell_options: Vec::new(),
        scroll: 0,
        max_scroll: 0,
        overflow: false,
    };
    if l.tab_bar.is_empty() {
        return plan;
    }
    // The named action is at the right-hand end whether or not a tab fits: it is
    // how a person opens a local shell, and its width follows the translated label.
    let new_shell_label = emuterra_session::tr!("tab.new-local-shell");
    let shell_icon = cfg.small_icon_px.max(1.0);
    let new_tab_w =
        (m.width(&new_shell_label) + scaled(cfg, TAB_PAD * 2.0 + TAB_ICON_GAP) + shell_icon)
            .max(scaled(cfg, NEW_TAB_W));
    let new_tab_right_margin = cfg.units(2.0);
    // ## The controls of the row end **where the strip's foot begins**
    //
    // The strip's **foot** is painted after the controls: it covers the tabs'
    // square bottom corners with the strip's own surface, and it is `max(crown,
    // border_px)` tall. A control whose band ran into that foot lost its
    // **bottom rim**.
    //
    // So the two controls of the row are **shorter** than the strip: they end
    // where the foot begins, and all four sides of their frame are painted.
    // Their hit target is that band too, so the target is the box a person
    // sees and not the foot under it.
    let foot = cfg.corner_radius.max(cfg.border_px);
    let control_h = (l.tab_bar.h - foot).max(1.0);
    plan.new_tab = Some(Spot {
        hit: Hit::NewTab,
        band: Band::at(
            l.tab_bar.x + l.tab_bar.w - new_tab_w - new_tab_right_margin,
            l.tab_bar.y,
            new_tab_w,
            control_h,
        ),
    });
    const SHELL_CHOICE_MIN_W: f32 = 144.0;
    const SHELL_OPTION_H: f32 = 26.0;
    // The selector's width follows **its own text**: the longest option it
    // holds, with the air around it that the painter leaves (the left pad,
    // the gap before the chevron, the chevron's room and the band's right
    // margin). The old width was a **fixed** 144 px — a number of pixels at
    // 96 dpi — so at 150 % and 200 % the label did not fit and the painter
    // cut it ("Default …") while the window had room for it.
    let shell_label = shell_choice
        .labels
        .iter()
        .max_by(|left, right| {
            m.width(left)
                .partial_cmp(&m.width(right))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .cloned()
        .unwrap_or_else(|| emuterra_session::tr!("local-shell.default").to_string());
    let shell_choice_w =
        shell_choice_label_width(cfg, m, &shell_label).max(scaled(cfg, SHELL_CHOICE_MIN_W));
    let shell_band = Band::at(
        l.tab_bar.x + l.tab_bar.w
            - new_tab_w
            - new_tab_right_margin
            - scaled(cfg, TAB_GAP)
            - shell_choice_w,
        l.tab_bar.y,
        shell_choice_w,
        control_h,
    );
    plan.shell_choice = Some(Spot {
        hit: Hit::ShellChoice,
        band: shell_band,
    });
    if shell_choice.open {
        for (index, label) in shell_choice.labels.iter().enumerate() {
            let _ = label;
            plan.shell_options.push(Spot {
                hit: Hit::ShellOption(index),
                band: Band::at(
                    shell_band.x,
                    shell_band.y + shell_band.h + index as f32 * scaled(cfg, SHELL_OPTION_H),
                    shell_band.w,
                    scaled(cfg, SHELL_OPTION_H),
                ),
            });
        }
    }
    if tabs.is_empty() {
        return plan;
    }

    let icon_edge = cfg.small_icon_px;
    // The cross's room is in the sum whether or not the cross is drawn, so a tab's
    // width does not change when the pointer arrives and the cross appears.
    let cross_room = tab_cross_room(cfg);
    let home = tabs.first().is_some_and(|tab| tab.home);
    let session_start = usize::from(home);
    let home_label = emuterra_session::tr!("tab.home");
    let home_w = if home {
        (scaled(cfg, TAB_PAD * 2.0) + m.width(&home_label))
            .max(scaled(cfg, TAB_HOME_MIN_W))
            .min(l.tab_bar.w.max(0.0))
    } else {
        0.0
    };
    let pad = scaled(cfg, TAB_PAD);
    let gap = scaled(cfg, TAB_GAP);
    let start_x = l.tab_bar.x + pad + if home { home_w + gap } else { 0.0 };
    let right_limit = shell_band.x - gap;
    // The session strip's own numbers, which are not on the grid.
    let metrics = StripMetrics {
        pad,
        gap,
        icon_gap: scaled(cfg, TAB_ICON_GAP),
        min: scaled(cfg, TAB_MIN_W),
        max: scaled(cfg, TAB_MAX_W),
        arrow: scaled(cfg, TAB_ARROW_W),
        grid: 0.0,
    };
    let contents: Vec<TabContent<'_>> = tabs[session_start..]
        .iter()
        .map(|tab| TabContent::Session {
            icon: icon_edge,
            title: &tab.title,
            cross: cross_room,
        })
        .collect();
    let window = strip_window(
        m,
        cfg,
        l.tab_bar,
        &metrics,
        &contents,
        start_x,
        right_limit,
        scroll,
    );

    plan.overflow = window.overflow;
    plan.max_scroll = window.max_scroll;
    plan.scroll = window.scroll;
    plan.left_arrow = window.left_arrow.map(|band| Spot {
        hit: Hit::TabScrollLeft,
        band,
    });
    plan.right_arrow = window.right_arrow.map(|band| Spot {
        hit: Hit::TabScrollRight,
        band,
    });

    // The Home tab, pinned at the left whether or not the strip scrolls.
    if home {
        plan.tabs.push(Spot {
            hit: Hit::Tab(0),
            band: Band::at(l.tab_bar.x + pad, l.tab_bar.y, home_w, l.tab_bar.h),
        });
    }

    for (offset, band) in window.bands.iter().enumerate() {
        let Some(band) = band else {
            continue;
        };
        let index = session_start + offset;
        plan.tabs.push(Spot {
            hit: Hit::Tab(index),
            band: *band,
        });
        // The cross's centre is the expression the painter uses (see its own note).
        //
        // A tab **narrower than the cross's own target** (a strip squeezed past its
        // minimum) gets no cross and no target: half a target is a button whose
        // visible half is not the half that closes it. The minimum is `w >= r + pad +
        // inset`, the point where the target's left edge reaches the tab's.
        let r = scaled(cfg, TAB_CLOSE_HIT_R);
        let inset = scaled(cfg, TAB_CLOSE_PAD + TAB_CLOSE_INSET);
        if band.w >= r + inset {
            let cross_cx = band.x + band.w - inset;
            let cross_cy = l.tab_bar.y + l.tab_bar.h * 0.5;
            plan.closes.push(Spot {
                hit: Hit::TabClose(index),
                band: Band::at(cross_cx - r, cross_cy - r, r * 2.0, r * 2.0),
            });
        }
    }
    plan
}

/// One category tab of the Settings page's strip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CategoryTab {
    /// The index into `sections::SECTIONS` — the model's own numbering.
    pub index: usize,
    /// The tab's band, or an empty one when it is off the strip's window.
    pub band: Band,
    /// The room the category's name has.
    pub title: Band,
    /// The room the category's key count has, at the tab's right end.
    pub count: Band,
    /// The accent underline along the tab's bottom edge, drawn when active.
    pub underline: Band,
    /// Whether the tab is inside the strip's window.
    pub visible: bool,
    /// Whether this is the selected category.
    pub active: bool,
}

/// The Settings page's category strip.
///
/// ## The window's tab idiom, without its icon and its close cross
///
/// The strip is the same one the window draws for its sessions: the same
/// `TAB_MIN_W`/`TAB_MAX_W` floor and ceiling, the same equal shrink, the same
/// arrows once even the minimum does not fit, the same [`paint_edge`] raised
/// frame on the open tab and the same accent underline that names it. What it
/// does not carry is what a category does not own: an icon, a close cross and a
/// new-tab button.
///
/// ## Every tab is in the plan
///
/// A category that is off the strip's edge keeps its entry — [`CategoryTab::band`]
/// is empty and [`CategoryTab::visible`] is `false` — because the strip
/// **scrolls**, and a plan that dropped the tabs the window did not show could not
/// scroll them back. The old session strip's defect was exactly a `break` that
/// made the tabs past the edge unreachable.
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryStrip {
    /// The band the strip was given.
    pub strip: Band,
    /// How far the rounded crown of a tab stands above the strip. The page's
    /// crown is on the grid; the layout reserves the room at the top of the page.
    pub crown: f32,
    /// One entry per category, in `sections::SECTIONS`' order.
    pub tabs: Vec<CategoryTab>,
    /// The left scroll arrow, when the strip overflows.
    pub left_arrow: Option<Band>,
    /// The right scroll arrow, when the strip overflows.
    pub right_arrow: Option<Band>,
    /// The first tab the window shows, clamped to `max_scroll`.
    pub scroll: usize,
    /// The furthest the window may scroll.
    pub max_scroll: usize,
    /// Whether the tabs do not fit at their minimum — which is also the answer
    /// to "are the arrows drawn".
    pub overflow: bool,
    /// The tabs' natural width **before** the equal shrink.
    pub natural_total: f32,
    /// The floored target the equal shrink used, or `None` when the tabs fit
    /// without one. A test can show the shrink **ran**, not merely that nothing
    /// overflowed.
    pub shrink_target: Option<f32>,
}

/// The category strip's geometry — the **one** answer [`crate::settings_page`]
/// places and [`paint_settings_page`] draws.
///
/// `titles` and `counts` are the model's: the categories from
/// `sections::SECTIONS` and the keys behind each from
/// `SettingsPage::category_key_counts`. The geometry measures the two strings;
/// it copies neither.
#[allow(
    clippy::too_many_arguments,
    reason = "the category strip is one call with the page's own facts (its band, its titles and counts, the selection, the scroll and the crown); a request struct would only rename them"
)]
pub fn category_strip(
    band: Band,
    m: &Measurer,
    cfg: &ChromeConfig,
    titles: &[&str],
    counts: &[usize],
    selected: usize,
    scroll: usize,
    crown: f32,
) -> CategoryStrip {
    let pad = cfg.units(2.0);
    let gap = cfg.units(1.0);
    // The page's numbers are on the grid, and its equal-shrink target is floored
    // to it; the session strip keeps its own constants through the same helper.
    let metrics = StripMetrics {
        pad,
        gap,
        icon_gap: gap,
        min: on_grid(scaled(cfg, TAB_MIN_W), cfg),
        max: on_grid(scaled(cfg, TAB_MAX_W), cfg),
        arrow: on_grid(scaled(cfg, TAB_ARROW_W), cfg),
        grid: cfg.spacing_unit,
    };
    let count_texts: Vec<String> = (0..titles.len())
        .map(|i| counts.get(i).copied().unwrap_or(0).to_string())
        .collect();
    let contents: Vec<TabContent<'_>> = titles
        .iter()
        .enumerate()
        .map(|(i, title)| TabContent::Category {
            title,
            count: &count_texts[i],
        })
        .collect();
    let window = strip_window(
        m,
        cfg,
        band,
        &metrics,
        &contents,
        band.x,
        band.x + band.w,
        scroll,
    );

    let mut tabs = Vec::with_capacity(titles.len());
    for i in 0..titles.len() {
        // A category off the window keeps its entry; the strip **scrolls**.
        let visible = window.bands[i].is_some();
        let band = window.bands[i].unwrap_or(Band::at(band.x + band.w, band.y, 0.0, band.h));
        let count_w = on_grid(m.width(&count_texts[i]), cfg);
        let room = (band.w - 2.0 * pad).max(0.0);
        let shown_count_w = count_w.min(room);
        let count = Band::at(
            band.x + band.w - pad - shown_count_w,
            band.y,
            shown_count_w,
            band.h,
        );
        let title = Band::at(
            band.x + pad,
            band.y,
            (count.x - gap - (band.x + pad))
                .max(0.0)
                .min(on_grid(m.width(titles[i]), cfg)),
            band.h,
        );
        tabs.push(CategoryTab {
            index: i,
            band,
            title,
            count,
            underline: Band::at(
                band.x,
                band.y + band.h - TAB_UNDERLINE_STROKE_PX,
                band.w,
                TAB_UNDERLINE_STROKE_PX,
            ),
            visible,
            active: i == selected,
        });
    }

    CategoryStrip {
        strip: band,
        crown,
        tabs,
        left_arrow: window.left_arrow,
        right_arrow: window.right_arrow,
        scroll: window.scroll,
        max_scroll: window.max_scroll,
        overflow: window.overflow,
        natural_total: window.natural_total,
        shrink_target: window.shrink_target,
    }
}

/// The room a session tab `w` wide has for its title: what is left beside the
/// icon, the close cross and, when it is shown, the agent's badge.
pub(crate) fn tab_title_room(cfg: &ChromeConfig, w: f32, agent: bool) -> f32 {
    let badge = if agent {
        cfg.small_icon_px + cfg.units(1.0)
    } else {
        0.0
    };
    let label_x = scaled(cfg, TAB_PAD + TAB_ICON_GAP) + cfg.small_icon_px;
    (w - label_x - tab_cross_room(cfg) - badge).max(0.0)
}

/// The tab strip.
///
/// ## The classic idiom: the open tab stands above the band
///
/// The tab the terminal belongs to is **raised** — [`paint_edge`]'s four lines in the tab's
/// own fill, light on the top and the left and dark on the bottom and the right — and every
/// other tab is flat, which is the picture a classic application's strip has. Nothing about
/// the strip's behaviour moves: the tabs are the same bands, their icons and titles are drawn
/// from the same expressions, and the keyboard's ring is still drawn over the tab the cursor
/// is on.
///
/// The frame is drawn around the whole tab — the band the hit map gives and a person
/// clicks — and the strip's base is filled over its bottom line, so the tab is open along
/// the strip's edge. A tab that is sealed into a box on all four sides does not read as a
/// page joined to its content, which is what a tab is. The rounded crown above the frame's
/// top line, and why the frame does not follow `shaped` up there, is written down at the
/// call in this function.
///
/// ## The mark, because the frame alone cannot name the tab
///
/// A bevel is a **luminance** picture, and in the light themes the open tab's fill is white
/// on a near-white band: the highlight is the fill's own colour and the base covers the
/// bottom shadow. So the open tab also carries a 2 px `accent` line along its **bottom**
/// edge — [`TAB_UNDERLINE_STROKE_PX`] — drawn **after** the base and in the one colour the
/// strip can rely on in every theme. It is the mark; the frame is the idiom.
///
/// ## Rounded **top** corners only, and how
///
/// A tab is rounded at the top and square at the bottom, because it sits on the terminal
/// and the bottom edge is where it meets the content. The shader has one rounded-rect
/// path, so the bottom is not rounded at all: the tab is drawn `cfg.corner_radius` **taller**
/// — starting that far above the strip — and the strip's own bottom edge is filled again
/// over the top of it afterwards. One extra rectangle, no second shader, and the
/// arithmetic is in [`paint_tabs`] where the tab's own `y` is.
///
/// ## The close cross
///
/// `dismiss` from the manifest, shown on the **active** tab and on the **hovered** one
/// only, and `danger` when the pointer is over the cross itself. A cross on every tab is a
/// row of nine identical targets; a cross that appears under the pointer is the one
/// target a person was aiming at.
pub(super) fn paint_tabs(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    // The strip's own background: `surface_0` by default, replaced when the
    // person chose `ui.tab_bar_bg`.
    fill(c, &l.tab_bar, cfg.tab_bar_bg);
    if l.tab_bar.is_empty() {
        return;
    }
    let radius = cfg.corner_radius;
    let icon_edge = cfg.small_icon_px;

    // The one tab idiom's shapes, built from the **map** so the painting and the
    // click target are the same bands. The content follows between the shapes and
    // the strip's foot, because the foot covers the tabs' square bottom corners.
    let shapes: Vec<TabShape> = map
        .tabs
        .iter()
        .filter_map(|spot| {
            let Hit::Tab(i) = spot.hit else {
                return None;
            };
            let tab = state.tabs.get(i)?;
            Some(TabShape {
                band: spot.band,
                active: tab.active,
                color: tab
                    .color
                    .as_deref()
                    .and_then(|name| tab_palette_color(name, cfg.accent))
                    .map(|colour| {
                        tab_mark_on(
                            colour,
                            if tab.active {
                                cfg.surface_3
                            } else {
                                cfg.tab_inactive_bg
                            },
                        )
                    }),
                fill: if tab.active {
                    // The open tab is the **lighter** neutral: the near-black
                    // `sunken` read as a hole cut in the strip.
                    cfg.surface_3
                } else {
                    // `surface_2` by default; `ui.tab_inactive_bg`, once
                    // chosen, is the colour an inactive tab wears.
                    cfg.tab_inactive_bg
                },
                look: crate::look::surface_for(
                    crate::look::interaction_of(&spot.hit, state, true),
                    cfg,
                ),
                focused: state.focused_tab == Some(i),
            })
        })
        .collect();
    paint_tab_shapes(c, cfg, &l.tab_bar, radius, &shapes);

    for spot in &map.tabs {
        let Hit::Tab(i) = spot.hit else {
            continue;
        };
        let Some(tab) = state.tabs.get(i) else {
            continue;
        };
        let (x, w) = (spot.band.x, spot.band.w);

        // The kind icon, then the title. The Home tab draws the `home` icon
        // **centred** and **no title** — it is pinned, unnamed, and identified by the
        // icon alone. Centred because the tab is now as wide as its icon and two
        // paddings, so anything else would put it against the tab's left edge.
        let iy = l.tab_bar.y + (l.tab_bar.h - icon_edge) * 0.5;
        let icon_x = x + scaled(cfg, TAB_PAD);
        if !tab.home {
            icon_quad(c, icons, tab.icon(), icon_x, iy, icon_edge);
        }
        // The **broadcast's selection dot**, over the icon's bottom-right corner —
        // the same 6 px dot the tree draws on a host whose session is open, because
        // it means the same kind of thing: *this one is in the set*. It is drawn
        // whether or not the broadcast is on, so a person can prepare the selection
        // before pressing `Ctrl+Shift+B`.
        if tab.broadcast && !tab.home {
            let d = scaled(cfg, TREE_DOT * 2.0);
            fill(
                c,
                &Band::at(icon_x + icon_edge - d, iy + icon_edge - d, d, d),
                cfg.accent,
            );
        }
        let label_x = if tab.home {
            x + (w - m.width(&emuterra_session::tr!("tab.home"))) * 0.5
        } else {
            scaled(cfg, TAB_PAD + TAB_ICON_GAP) + x + icon_edge
        };
        // The cross's own room, which `hit_map` put in the tab's width whether or not
        // the cross is drawn — see its own note. A title measured without it would be
        // cut on every tab, because the cross sits on top of it.
        let room = tab_title_room(cfg, w, tab.agent);
        // **No label at all** for Home: it has no title, and an empty `Label` is a
        // `String` allocated per frame that the renderer then walks for nothing. The
        // icon is the whole of the tab's identity.
        if tab.home {
            c.labels.push(Label {
                x: label_x,
                y: text_y(&l.tab_bar, m),
                text: emuterra_session::tr!("tab.home"),
                color: cfg.text_muted,
                face: FaceId::UI,
                px: m.px,
            });
        } else {
            c.labels.push(Label {
                x: label_x,
                y: text_y(&l.tab_bar, m),
                text: m.ellipsize(&tab.title, room),
                color: if tab.active {
                    cfg.text_primary
                } else {
                    cfg.text_muted
                },
                face: FaceId::UI,
                px: m.px,
            });
        }

        // The **AI agent badge**: the `ai` icon inside the tab, left of the close
        // cross, while an MCP call is in flight or its linger is running. The
        // tooltip names the tool.
        if tab.agent && !tab.home {
            let badge_x = x + w - tab_cross_room(cfg) - icon_edge - cfg.units(1.0).max(0.0);
            icon_quad(c, icons, crate::icons::IconId("ai"), badge_x, iy, icon_edge);
        }

        // The cross, from the **map** — which is where the click target was computed
        // from the same two constants, so the mark and its target cannot be in different
        // places. A Home tab has no entry there at all (it is pinned, and it owns no
        // session), so this returns and the tab ends on its icon.
        let Some(close) = map.tab_closes.iter().find(|s| s.hit == Hit::TabClose(i)) else {
            continue;
        };
        if !tab.active && state.hovered != Some(Hit::TabClose(i)) {
            continue;
        }
        let cx = close.band.x + close.band.w * 0.5;
        let cy = close.band.y + close.band.h * 0.5;
        let over_itself = state.hovered == Some(Hit::TabClose(i));
        let edge = icon_edge.min(close.band.w);
        if over_itself {
            c.rects.push(
                Rect::solid(cx - edge * 0.5, cy - edge * 0.5, edge, edge, cfg.danger)
                    .rounded(cfg.corner_radius),
            );
        }
        icon_quad(
            c,
            icons,
            crate::icons::IconId("close"),
            cx - edge * 0.5,
            cy - edge * 0.5,
            edge,
        );
    }

    // The named local-shell action at the right-hand end. Its label and hit target are
    // both sized from the same catalogue value in `tab_strip_with_shell_choice`.
    //
    // ## The frame: one even rim, no bevel
    //
    // The action used to be drawn with the window's **classic bevel** — `paint_edge`'s
    // raised edge, a light strip along the top and the left and a dark strip along the
    // bottom and the right, each of them the grid's own step (four pixels).
    //
    // So the bevel is gone and the control carries the **same** frame as the
    // shell selector beside it: one plate, one rim of the **hairline's** width
    // on all four sides, and the theme's corner radius. The rim is the
    // **accent**, the colour of the *New local shell* action; the fill is the
    // theme's own surface.
    if let Some(spot) = &map.new_tab {
        let tokens = crate::look::FormTokens::from(cfg);
        let base =
            crate::look::surface_for(crate::look::interaction_of(&spot.hit, state, true), cfg);
        let look = crate::look::Look {
            fill: Some(base.fill.unwrap_or(cfg.surface_2)),
            border: Some(cfg.accent),
            ..base
        };
        plate_with_radius_and_width(
            c,
            &spot.band,
            &look,
            cfg,
            cfg.corner_radius,
            tokens.hairline,
        );
        let icon_edge = cfg.small_icon_px.min(spot.band.h).max(1.0);
        let icon_x = spot.band.x + scaled(cfg, TAB_PAD);
        let icon_y = spot.band.y + (spot.band.h - icon_edge) * 0.5;
        icon_quad(
            c,
            icons,
            crate::icons::IconId("local"),
            icon_x,
            icon_y,
            icon_edge,
        );
        c.labels.push(Label {
            x: icon_x + icon_edge + scaled(cfg, TAB_ICON_GAP),
            y: text_y(&spot.band, m),
            text: emuterra_session::tr!("tab.new-local-shell"),
            color: look.text,
            face: FaceId::UI,
            px: m.px,
        });
        // The keyboard's cursor on this action is the stop after the shell selector.
        if state.focused_tab == Some(state.tabs.len() + 1) {
            focus_ring(c, &spot.band, cfg);
        }
    }
    if let Some(spot) = &map.shell_choice {
        let base =
            crate::look::surface_for(crate::look::interaction_of(&spot.hit, state, true), cfg);
        let look = crate::look::Look {
            fill: Some(base.fill.unwrap_or(cfg.surface_2)),
            border: Some(base.border.unwrap_or(cfg.border)),
            ..base
        };
        plate_with_radius_and_width(
            c,
            &spot.band,
            &look,
            cfg,
            cfg.corner_radius,
            // The **hairline**, and not the window's own border step: the two
            // controls of this row are one pair, and a rim of four pixels on
            // one of them would look like a frame.
            crate::look::FormTokens::from(cfg).hairline,
        );
        let label = state
            .shell_choice_labels
            .get(state.shell_choice_selected)
            .map_or_else(
                || emuterra_session::tr!("local-shell.default"),
                Clone::clone,
            );
        let label_x = spot.band.x + scaled(cfg, TAB_PAD);
        let chevron = shell_choice_chevron(cfg, &spot.band);
        c.labels.push(Label {
            x: label_x,
            y: text_y(&spot.band, m),
            text: m.ellipsize(&label, shell_choice_label_room(cfg, &spot.band)),
            color: look.text,
            face: FaceId::UI,
            px: m.px,
        });
        icon_quad(
            c,
            icons,
            crate::icons::IconId("chevron_down"),
            chevron.x,
            chevron.y,
            chevron.w,
        );
        if state.focused_tab == Some(state.tabs.len()) {
            focus_ring(c, &spot.band, cfg);
        }
    }
    for (index, spot) in map.shell_options.iter().enumerate() {
        c.rects.push(
            Rect::solid(
                spot.band.x,
                spot.band.y,
                spot.band.w,
                spot.band.h,
                if index == state.shell_choice_selected {
                    cfg.surface_2
                } else {
                    cfg.surface_1
                },
            )
            .rounded(cfg.corner_radius),
        );
        if let Some(label) = state.shell_choice_labels.get(index) {
            c.labels.push(Label {
                x: spot.band.x + scaled(cfg, TAB_PAD),
                y: text_y(&spot.band, m),
                text: label.clone(),
                color: cfg.text_primary,
                face: FaceId::UI,
                px: m.px,
            });
        }
    }

    // The **scroll arrows**, only when the strip overflows — the map builds them only
    // then, so a target for an arrow that is not drawn cannot exist.
    for (spot, icon) in [
        (map.tab_scroll_left.as_ref(), "tab_left"),
        (map.tab_scroll_right.as_ref(), "tab_right"),
    ] {
        let Some(spot) = spot else { continue };
        let edge = icon_edge.min(spot.band.w).min(spot.band.h);
        let look =
            crate::look::surface_for(crate::look::interaction_of(&spot.hit, state, true), cfg);
        plate(c, &spot.band, &look, cfg);
        icon_quad(
            c,
            icons,
            crate::icons::IconId(icon),
            spot.band.x + (spot.band.w - edge) * 0.5,
            spot.band.y + (spot.band.h - edge) * 0.5,
            edge,
        );
    }

    paint_tab_strip_foot(c, cfg, &l.tab_bar, radius, &shapes);
}

/// One tab's shape, as the shared strip painter draws it.
///
/// The content is the caller's — an icon and a title for a session, a title and a
/// key count for a category — and the shape is this: the crown, the fill, the
/// hover plate, the raised frame and the focus ring. One painter for both strips
/// is what makes a page tab and a session tab the same object.
pub(super) struct TabShape {
    pub(super) band: Band,
    pub(super) active: bool,
    pub(super) color: Option<[f32; 4]>,
    pub(super) fill: [f32; 4],
    pub(super) look: crate::look::Look,
    pub(super) focused: bool,
}

/// The tabs' classic shapes: the rounded crown, the fill, the hover plate, the
/// raised frame and the keyboard's ring.
///
/// `strip` is the band the tabs belong to and `crown` how far the rounded top
/// stands above it. The frame is [`paint_edge`]'s and is drawn on the tab's
/// **band** — the one the hit map gives and a person clicks — not on the crown,
/// because a square line across the rounded crown would square off the one shape
/// the strip is made of.
///
/// The strip's **foot** ([`paint_tab_strip_foot`]) is drawn after the content, so
/// the content sits between the two halves and the foot can cover the tabs'
/// square bottom corners.
pub(super) fn paint_tab_shapes(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    strip: &Band,
    crown: f32,
    tabs: &[TabShape],
) {
    if strip.is_empty() {
        return;
    }
    for tab in tabs {
        // The tab stays **inside** its strip: the plate used to start `crown`
        // pixels above the strip, so the open tab's shade ran over the band
        // above it. The rounded top corners are inside the strip and the
        // strip's foot covers the square bottom ones.
        let top = tab.band.y.max(strip.y);
        let shaped = Band::at(tab.band.x, top, tab.band.w, tab.band.y + tab.band.h - top);
        c.rects
            .push(Rect::solid(shaped.x, shaped.y, shaped.w, shaped.h, tab.fill).rounded(crown));
        plate(c, &shaped, &tab.look, cfg);
        if let Some(color) = tab.color {
            fill(c, &Band::at(tab.band.x, shaped.y, tab.band.w, 3.0), color);
        }
        if tab.focused {
            focus_ring(c, &tab.band, cfg);
        }
    }
}

/// The eight tab accents: **fixed** colours, so the name in the tab menu is the
/// colour on the tab ("Red" is red on every theme). They are mid-tone (the 500
/// step of a common UI palette) and drawn only as the tab's 3 px top mark, which
/// reads on both the dark and the light band; they never replace the theme's
/// readable foreground/background pair.
pub(crate) fn tab_palette_color(name: &str, _accent: [f32; 4]) -> Option<[f32; 4]> {
    let hex: u32 = match name {
        "red" => 0xEF4444,
        "orange" => 0xF97316,
        "yellow" => 0xEAB308,
        "green" => 0x22C55E,
        "teal" => 0x14B8A6,
        "blue" => 0x3B82F6,
        "indigo" => 0x6366F1,
        "gray" => 0x9CA3AF,
        _ => return None,
    };
    // The palette is written in **sRGB** and the surface takes **linear**
    // values (it is an sRGB format and re-encodes them), so each channel is
    // decoded first — without it `#EF4444` showed as `#F88D8D`, a pink.
    let channel = |shift: u32| {
        emuterra_session::colour::srgb_to_linear(((hex >> shift) & 0xFF) as f32 / 255.0)
    };
    Some([channel(16), channel(8), channel(0), 1.0])
}

/// The tab's colour mark **made visible on its band**: the palette's mid-tone
/// is kept where it already reaches 3:1 (WCAG 1.4.11, non-text), and is mixed
/// towards black until it does where it does not (yellow and gray on a light
/// band).
pub(crate) fn tab_mark_on(colour: [f32; 4], ground: [f32; 4]) -> [f32; 4] {
    // Built from one grey so no inline colour literal is written here; the
    // two ends are only the directions a mark is mixed towards, not a chosen
    // colour.
    let grey = |level: f32| [level, level, level, 1.0];
    let black = grey(0.0);
    let white = grey(1.0);
    for weight in [0.0_f32, 0.15, 0.3, 0.45, 0.6, 0.75] {
        for towards in [black, white] {
            let candidate = crate::look::mix(colour, towards, weight);
            if crate::look::contrast_ratio(candidate, ground) >= 3.0 {
                return candidate;
            }
        }
    }
    colour
}

/// The strip's foot: the base over the tabs' square bottom corners, and the
/// accent underline that names the open tab.
///
/// The base is `max(crown, border_px)` — the setting, not the clamped drawing —
/// which is never narrower than the frame's line, so the shadow stays under the
/// strip's edge at every allowed width. The gate is on the base and not on the
/// crown: `ui.corner_radius` accepts **0**, and a square tab still has a raised
/// frame whose bottom line has to be covered.
///
/// The underline is drawn **after** the base: the base is the last thing that
/// covers the tabs, and a mark under it would be painted over exactly where it
/// is drawn. It is the accent — the one colour of the strip that is legible on
/// every theme's band — along the open tab's whole band.
pub(super) fn paint_tab_strip_foot(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    strip: &Band,
    crown: f32,
    tabs: &[TabShape],
) {
    let base = crown.max(cfg.border_px);
    if base > 0.0 {
        fill(
            c,
            &Band::at(strip.x, strip.y + strip.h - base, strip.w, base),
            cfg.surface_0,
        );
    }
    for tab in tabs.iter().filter(|tab| tab.active) {
        fill(
            c,
            &Band::at(
                tab.band.x,
                tab.band.y + tab.band.h - TAB_UNDERLINE_STROKE_PX,
                tab.band.w,
                TAB_UNDERLINE_STROKE_PX,
            ),
            cfg.accent,
        );
    }
}

/// Draws the **grid of tiles** and its bar.
///
/// ## The bar
///
/// Left to right: the page arrows (only when there is more than one page), the sentence.
/// Every control is drawn from the **map's band**, so a click on one lands on what was
/// drawn.
///
/// ## A tile
///
/// A header with the tab's title and its close cross, the terminal's own body
/// (the grids are drawn by the renderer, not here), and a footer with the
/// *Exclude "title" from MultiExec mode* checkbox at its left. The checkbox is
/// the **same set** the tab strip's dot and the tab menu's row write, which is
/// why it is drawn checked for a tab in the selection.
pub(super) fn paint_tiles(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    // The grid comes from the state every other painter reads, and not as an
    // eighth argument: the painter and the hit map must be handed the **same**
    // view, and a second copy is one more thing that could differ.
    let Some(view) = state.tiles else { return };
    let bar = l.tab_bar;
    fill(c, &bar, cfg.surface_0);
    if !bar.is_empty() {
        // The page arrows, drawn from the map like the strip's own.
        for (spot, icon) in [
            (map.tile_page_left.as_ref(), "tab_left"),
            (map.tile_page_right.as_ref(), "tab_right"),
        ] {
            let Some(spot) = spot else { continue };
            let edge = cfg.small_icon_px.min(spot.band.w).min(spot.band.h);
            let look =
                crate::look::surface_for(crate::look::interaction_of(&spot.hit, state, true), cfg);
            plate(c, &spot.band, &look, cfg);
            icon_quad(
                c,
                icons,
                crate::icons::IconId(icon),
                spot.band.x + (spot.band.w - edge) * 0.5,
                spot.band.y + (spot.band.h - edge) * 0.5,
                edge,
            );
        }
        // The sentence, between the left arrow and *Exit*.
        let left = map
            .tile_page_left
            .as_ref()
            .map_or(bar.x, |spot| spot.band.x + spot.band.w)
            + crate::tile_view::TILE_BAR_PAD;
        let right = map
            .tile_exit
            .as_ref()
            .map_or(bar.x + bar.w, |spot| spot.band.x)
            - crate::tile_view::TILE_BAR_PAD;
        let room = (right - left).max(0.0);
        let text = crate::tile_view::bar_text(view.layout, view.page, view.pages, view.multi);
        c.labels.push(Label {
            x: left,
            y: text_y(&bar, m),
            text: m.ellipsize(&text, room),
            color: if view.multi {
                cfg.text_primary
            } else {
                cfg.text_muted
            },
            face: FaceId::UI,
            px: m.px,
        });
        // *Exit*, the tile bar's one button and the way back to the window the
        // grid hid.
        if let Some(spot) = &map.tile_exit {
            let look =
                crate::look::surface_for(crate::look::interaction_of(&spot.hit, state, true), cfg);
            plate(c, &spot.band, &look, cfg);
            let exit_label = emuterra_session::tr!("tile-view.exit");
            let w = m.width(&exit_label);
            c.labels.push(Label {
                x: spot.band.x + (spot.band.w - w).max(0.0) * 0.5,
                y: text_y(&spot.band, m),
                text: exit_label,
                color: cfg.text_primary,
                face: FaceId::UI,
                px: m.px,
            });
        }
    }

    // The tiles themselves.
    let cells = crate::tile_view::tile_cells(l.terminal, view.layout, &view.indices());
    for cell in &cells {
        let Some(tile) = view.tabs.iter().find(|t| t.tab == cell.tab) else {
            continue;
        };
        // The tile's plate, then its header and footer. The **body** is left to
        // the renderer: the programs are drawn there over the plate.
        fill(c, &cell.band, cfg.surface_1);
        outline(
            c,
            &cell.band,
            cfg,
            if tile.active { cfg.accent } else { cfg.border },
        );
        let chrome_band = if tile.active {
            cfg.surface_2
        } else {
            cfg.surface_1
        };
        fill(c, &cell.header, chrome_band);
        fill(c, &cell.footer, chrome_band);
        // The title, ellipsized short of the cross.
        let title_room = (cell.close.x - cell.header.x - crate::tile_view::TILE_PAD * 2.0).max(0.0);
        c.labels.push(Label {
            x: cell.header.x + crate::tile_view::TILE_PAD,
            y: text_y(&cell.header, m),
            text: m.ellipsize(&tile.title, title_room),
            color: if tile.active {
                cfg.text_primary
            } else {
                cfg.text_muted
            },
            face: FaceId::UI,
            px: m.px,
        });
        // The cross, from the map's own band: the send-off is the same close the
        // tab's cross makes.
        if let Some(spot) = map
            .tile_closes
            .iter()
            .find(|spot| spot.hit == Hit::TileClose(cell.tab))
        {
            let over = state.hovered == Some(spot.hit);
            let edge = cfg.small_icon_px.min(spot.band.w).min(spot.band.h);
            if over {
                plate(
                    c,
                    &spot.band,
                    &crate::look::Look {
                        fill: Some(cfg.danger),
                        border: None,
                        text: cfg.text_primary,
                        edge: crate::look::Edge::None,
                    },
                    cfg,
                );
            }
            icon_quad(
                c,
                icons,
                crate::icons::IconId("close"),
                spot.band.x + (spot.band.w - edge) * 0.5,
                spot.band.y + (spot.band.h - edge) * 0.5,
                edge,
            );
        }
        // The **Exclude … from MultiExec mode** checkbox: a square and a
        // sentence, both inside the map's own band, so the square a person clicks
        // is the square drawn.
        if let Some(spot) = map
            .tile_checks
            .iter()
            .find(|spot| spot.hit == Hit::TileCheck(cell.tab))
        {
            let over = state.hovered == Some(spot.hit);
            if over {
                let look = crate::look::Look {
                    fill: Some(cfg.surface_2),
                    border: Some(cfg.border),
                    text: cfg.text_primary,
                    edge: crate::look::Edge::None,
                };
                plate(c, &spot.band, &look, cfg);
            }
            let square = crate::tile_view::TILE_CHECK
                .min(spot.band.h)
                .min(spot.band.w);
            let box_band = Band::at(
                spot.band.x,
                spot.band.y + (spot.band.h - square).max(0.0) * 0.5,
                square,
                square,
            );
            // **Checked** is a filled accent square, and **unchecked** is an
            // outline: two marks that differ in shape as well as colour, so the
            // selection survives a monochrome theme.
            if tile.selected {
                fill(c, &box_band, cfg.accent);
            } else {
                outline(c, &box_band, cfg, cfg.border);
            }
            let label_x = box_band.x + square + crate::tile_view::TILE_CHECK_GAP;
            let room = (spot.band.x + spot.band.w - label_x).max(0.0);
            c.labels.push(Label {
                x: label_x,
                y: text_y(&spot.band, m),
                text: m.ellipsize(&crate::tile_view::check_label(&tile.title), room),
                // The sentence is a **label for a control**, so it is the
                // primary text while its tile is the focused one and the muted
                // one otherwise — the same difference the tab's title makes.
                color: if tile.active {
                    cfg.text_primary
                } else {
                    cfg.text_muted
                },
                face: FaceId::UI,
                px: m.px,
            });
        }
    }
}

#[cfg(test)]
mod tab_palette_tests {
    use super::{tab_mark_on, tab_palette_color};

    /// Every palette colour reaches 3:1 on a white band and on a near-black one
    /// once it is made visible.
    #[test]
    fn every_tab_mark_reads_on_a_light_and_a_dark_band() {
        let bands = [[1.0, 1.0, 1.0, 1.0], [0.02, 0.02, 0.03, 1.0]];
        for name in [
            "red", "orange", "yellow", "green", "teal", "blue", "indigo", "gray",
        ] {
            let colour = tab_palette_color(name, [0.0; 4]).unwrap();
            for band in bands {
                let mark = tab_mark_on(colour, band);
                assert!(
                    crate::look::contrast_ratio(mark, band) >= 3.0,
                    "{name} on {band:?}"
                );
            }
        }
    }

    /// Each name is its own colour: the dominant channel matches the name,
    /// whatever the theme accent is.
    #[test]
    fn a_tab_colour_is_the_colour_its_name_says() {
        let accents: [(u8, u8, u8); 3] = [(51, 128, 230), (230, 77, 51), (128, 128, 128)];
        for (red, green, blue) in accents {
            let accent = [
                f32::from(red) / 255.0,
                f32::from(green) / 255.0,
                f32::from(blue) / 255.0,
                1.0,
            ];
            let red = tab_palette_color("red", accent).unwrap();
            assert!(red[0] > red[1] && red[0] > red[2], "red is red: {red:?}");
            // What the screen shows (the surface re-encodes to sRGB) is the
            // palette's own hex, not a lighter one.
            let shown = |c: f32| emuterra_session::colour::linear_to_srgb(c);
            assert_eq!(
                (shown(red[0]), shown(red[1]), shown(red[2])),
                (0xEF, 0x44, 0x44)
            );
            let green = tab_palette_color("green", accent).unwrap();
            assert!(green[1] > green[0] && green[1] > green[2], "green is green");
            let blue = tab_palette_color("blue", accent).unwrap();
            assert!(blue[2] > blue[0] && blue[2] > blue[1], "blue is blue");
            let yellow = tab_palette_color("yellow", accent).unwrap();
            assert!(
                yellow[0] > yellow[2] && yellow[1] > yellow[2],
                "yellow is yellow"
            );
            assert!(tab_palette_color("nope", accent).is_none());
        }
    }
}
