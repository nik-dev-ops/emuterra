use super::*;

/// The text and actions drawn on the Home welcome page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeTexts {
    /// The start button's label.
    pub button: String,
    /// The Quick connect field's own text, or its hint.
    pub quick: String,
    /// `22 hosts from ~/.ssh/config — double-click one in the sidebar`.
    pub hosts: String,
    /// Why there is nothing below the button.
    pub recent: String,
    /// Render-ready recent connection rows, newest first.
    pub recent_items: Vec<String>,
    /// Relative connection times, newest first.
    pub recent_times: Vec<String>,
    /// Home page identity and hierarchy.
    pub title: String,
    pub subtitle: String,
    pub get_started: String,
    pub progress: String,
    pub recent_empty: String,
    pub recent_enabled: bool,
    pub new_session: String,
    pub clear: String,
    pub connect: String,
    /// First-run step titles, in stable order.
    ///
    /// Empty when no guide is active; completed rows remain while another step is pending.
    pub steps: Vec<String>,
    /// Action button labels for each first-run step.
    pub step_actions: Vec<String>,
    /// Whether each first-run step is still pending.
    pub step_pending: Vec<bool>,
    /// One short explanation under each step.
    pub step_details: Vec<String>,
    /// The visible label of each step's completion action.
    pub done: String,
    /// The visible label of each step's skip action.
    pub step_skip: String,
    /// The global dismissal label, or `None` when there are no steps.
    pub do_not_show: Option<String>,
}

/// What the Home tab says, as a pure function of what it was given.
///
/// ## Why a function and not painter arithmetic
///
/// The same reason [`bottom_bar_texts`] exists: a sentence assembled inside a painter
/// can only be checked by painting a whole window and reading every label out of it,
/// and "22 hosts" is a number a person wants to see **and** a test wants to assert.
/// Here it is one value a test asks about directly.
///
/// ## The **singular**
///
/// `1 hosts` is not a sentence anybody wrote, and the host count is `1` in a real
/// enough configuration (a `~/.ssh/config` with one host in it is the case a new user
/// has). So the noun agrees with the number — and the **catalogue** is what says so,
/// in a row for each number, because a language's plural is not the English one.
pub fn home_texts(h: &HomeContent<'_>) -> HomeTexts {
    // Keep each step title and action label separate so the page does not repeat an
    // action in the title line. Completed steps remain visible as status while another
    // step is pending.
    let steps: Vec<String> = if h.onboarding.is_empty() {
        Vec::new()
    } else {
        crate::onboarding::ONBOARDING_STEPS
            .iter()
            .map(|step| step.title())
            .collect()
    };
    let step_actions: Vec<String> = if h.onboarding.is_empty() {
        Vec::new()
    } else {
        crate::onboarding::ONBOARDING_STEPS
            .iter()
            .map(|step| step.button())
            .collect()
    };
    let step_pending: Vec<bool> = crate::onboarding::ONBOARDING_STEPS
        .iter()
        .map(|known| {
            h.onboarding
                .iter()
                .any(|pending| pending.action == known.action)
        })
        .collect();
    let do_not_show = if steps.is_empty() {
        None
    } else {
        Some(crate::onboarding::do_not_show_label())
    };
    HomeTexts {
        button: home_start_label(),
        quick: match h.quick_connect {
            QuickConnect::Typing(t) | QuickConnect::TypingSelection(t, _) => t.to_string(),
            QuickConnect::Hint | QuickConnect::Empty => {
                emuterra_session::tr!("home.quick-connect")
            }
        },
        hosts: home_hosts_text(h),
        recent: home_recent_label(),
        recent_items: h
            .recent_connections
            .iter()
            .map(|entry| entry.label.clone())
            .collect(),
        recent_times: h
            .recent_connections
            .iter()
            .map(|entry| {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(entry.connected_at, |duration| duration.as_secs() as i64);
                let minutes = now.saturating_sub(entry.connected_at).max(0) / 60;
                if minutes < 1 {
                    emuterra_session::tr!("home.time-now")
                } else if minutes < 60 {
                    emuterra_session::tr!("home.time-minutes", "n" => &minutes.to_string())
                } else if minutes < 1440 {
                    emuterra_session::tr!("home.time-hours", "n" => &(minutes / 60).to_string())
                } else {
                    emuterra_session::tr!("home.time-days", "n" => &(minutes / 1440).to_string())
                }
            })
            .collect(),
        title: emuterra_session::tr!("home.title"),
        subtitle: emuterra_session::tr!("home.subtitle"),
        get_started: emuterra_session::tr!("home.get-started"),
        progress: emuterra_session::tr!("home.progress", "n" => &(3usize.saturating_sub(h.onboarding.len())).to_string()),
        recent_empty: emuterra_session::tr!("home.recent-empty"),
        recent_enabled: h.recent_enabled,
        new_session: emuterra_session::tr!("home.new-session"),
        clear: emuterra_session::tr!("home.clear"),
        connect: emuterra_session::tr!("home.connect"),
        steps,
        step_actions,
        step_pending,
        step_details: if h.onboarding.is_empty() {
            Vec::new()
        } else {
            crate::onboarding::ONBOARDING_STEPS
                .iter()
                .map(|step| step.detail())
                .collect()
        },
        done: emuterra_session::tr!("onboarding.done"),
        step_skip: emuterra_session::tr!("onboarding.skip-step"),
        do_not_show,
    }
}

/// The Home tab's line about the **hosts**, in the language the window speaks.
///
/// ## Why **six** rows and not one with a word in it
///
/// The line says a **number** and, sometimes, **where the hosts came from** —
/// and the noun that agrees with the number is the **catalogue's** business,
/// not the window's: a language's plural is not the English one. So the count
/// and the source are **values**, and the sentences that carry them are six
/// rows — one for each plural category and source the page can say.
///
/// ## Which row a count takes
///
/// The **catalogue's** rule ([`emuterra_session::i18n::PLURAL_RULE_KEY`]) says:
/// Serbian counts 2–4 as *few*, so a Serbian window says *2 hosta* and not the
/// English *2 hosts*. The window asks the catalogue which category a count is
/// and reads the row that category names — it does not know that "not one" is
/// one plural in English and three in Serbian.
pub(super) fn home_hosts_text(h: &HomeContent<'_>) -> String {
    if h.hosts == 0 {
        // The **empty** state of the host list. "0 hosts from ~/.ssh/config —
        // double-click one in the sidebar" is a sentence that asks a person
        // to double-click a row that is not there, and it does not say what
        // the list is for. This one does — and the way in is the sidebar's
        // own empty state and the first-run step, both of which open the
        // import checklist.
        return emuterra_session::tr!("home.no-hosts");
    }
    let count = h.hosts.to_string();
    let source = h.config_path.map(str::trim).filter(|path| !path.is_empty());
    let row = hosts_row(emuterra_session::i18n::plural_category(h.hosts as u64));
    match source {
        Some(source) => emuterra_session::tr!(
            HOME_HOSTS_FROM_KEYS[row],
            "n" => &count,
            "source" => source
        ),
        None => emuterra_session::tr!(HOME_HOSTS_KEYS[row], "n" => &count),
    }
}

/// The Home tab's host count **while the sidebar is closed**.
///
/// The same number and the same source as [`home_hosts_text`], and **not** the
/// sentence that asks for a double-click in a panel that is not on screen.
pub(super) fn home_hosts_text_closed(h: &HomeContent<'_>) -> String {
    if h.hosts == 0 {
        return emuterra_session::tr!("home.no-hosts");
    }
    let count = h.hosts.to_string();
    let source = h.config_path.map(str::trim).filter(|path| !path.is_empty());
    let row = hosts_row(emuterra_session::i18n::plural_category(h.hosts as u64));
    match source {
        Some(source) => emuterra_session::tr!(
            HOME_HOSTS_CLOSED_FROM_KEYS[row],
            "n" => &count,
            "source" => source
        ),
        None => emuterra_session::tr!(HOME_HOSTS_CLOSED_KEYS[row], "n" => &count),
    }
}

/// The Home tab's host-count rows' **keys**, in the categories' order: *one*,
/// *few*, *many*.
///
/// The table holds **keys** and not sentences: the sentence is the
/// catalogue's, and the key is the row's identity.
pub(super) const HOME_HOSTS_KEYS: [&str; 3] =
    ["home.hosts-one", "home.hosts-few", "home.hosts-many"];

/// The same rows, with the **source** the hosts came from.
pub(super) const HOME_HOSTS_FROM_KEYS: [&str; 3] = [
    "home.hosts-one-from",
    "home.hosts-few-from",
    "home.hosts-many-from",
];

/// The Home tab's host count **without** the promise of the sidebar.
///
/// ## Why there is a second set of rows
///
/// The sentence with "double-click one in the sidebar" is right while the
/// sidebar is **open** and wrong while it is **closed**: there is nothing to
/// double-click then, and a sentence that asks for a gesture the window cannot
/// offer is a broken promise.
///
/// The count is still worth saying — it is the same number and the same
/// source — so the **closed** window says the count and offers the way in
/// instead: the "Show hosts" action.
pub(super) const HOME_HOSTS_CLOSED_KEYS: [&str; 3] = [
    "home.hosts-one-closed",
    "home.hosts-few-closed",
    "home.hosts-many-closed",
];

/// The same rows, with the **source** the hosts came from.
pub(super) const HOME_HOSTS_CLOSED_FROM_KEYS: [&str; 3] = [
    "home.hosts-one-from-closed",
    "home.hosts-few-from-closed",
    "home.hosts-many-from-closed",
];

/// The **row** of the two tables above that a plural category takes.
pub(super) fn hosts_row(category: emuterra_session::i18n::PluralCategory) -> usize {
    match category {
        emuterra_session::i18n::PluralCategory::One => 0,
        emuterra_session::i18n::PluralCategory::Few => 1,
        emuterra_session::i18n::PluralCategory::Many => 2,
    }
}

/// The **catalogue's key** of the start button's label.
pub const HOME_START_LABEL_KEY: &str = "home.start";

/// The start button's label, in the language the window speaks.
///
/// It is also the sentence `home_texts` returns, so a test can compare against the
/// same name the painter draws instead of a string typed a second time.
pub fn home_start_label() -> String {
    emuterra_session::tr!(HOME_START_LABEL_KEY)
}

/// The **catalogue's key** of the line that says why there is no list of past
/// connections.
pub const HOME_RECENT_LABEL_KEY: &str = "home.recent";

/// The catalogue key for the Recent connections heading.
///
/// The Home heading for the label-and-time history, including when the list is empty.
pub fn home_recent_label() -> String {
    emuterra_session::tr!(HOME_RECENT_LABEL_KEY)
}

/// What the Home tab's content area says.
///
/// ## Why this is a field on [`ChromeState`] and not something the painter works out
///
/// The painter is a **pure function of its arguments** (`chrome::paint`'s own doc), and
/// the host count and the config path are state the application owns. A painter that
/// counted rows itself would need the tree, and the tree is the sidebar's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeContent<'a> {
    /// How many hosts the sidebar's tree holds, counted over the **unfiltered** rows.
    ///
    /// The count is of [`RowKind::Session`] rows and nothing else: a folder is not a
    /// host, and the local-shell row `main.rs` puts in an empty tree is not one either.
    pub hosts: usize,
    /// Where they came from, as the caller spelled it.
    ///
    /// `None` when the caller did not say, and the count line then leaves the "from"
    /// out rather than naming a path this window has never seen.
    pub config_path: Option<&'a str>,
    /// The Quick connect field's own state, so the Home page shows what the sidebar's
    /// field is showing rather than a second copy of it that can disagree.
    pub quick_connect: QuickConnect<'a>,
    /// The **first-run steps**, or an empty slice when the first run is over.
    ///
    /// A **slice** and not a count or an index: the steps are the table in
    /// [`crate::onboarding`], and the page draws the very rows the window will
    /// act on — so a step that is drawn and a step that is pressed are the same
    /// step.
    pub onboarding: &'a [crate::onboarding::OnboardingStep],
    /// Recent successful host labels and connection times; no credential data.
    pub recent_connections: &'a [emuterra_session::recent_connections::RecentConnection],
    pub recent_enabled: bool,
}

/// Where each part of the Home tab's content goes, inside the terminal band.
#[derive(Debug, Clone, PartialEq)]
pub struct HomeLayout {
    pub title: Band,
    pub subtitle: Band,
    /// The *Start local terminal* button, and `Hit::HomeStart`'s target.
    pub button: Band,
    pub new_session: Band,
    /// The Quick connect line's box.
    pub quick: Band,
    /// The host count's box.
    pub hosts: Band,
    /// The **Show hosts** button, when the sidebar is closed.
    ///
    /// `None` while the sidebar is open: then the host count's own sentence
    /// points at the rows that are on screen, and a button that opens what is
    /// already open is noise.
    pub show_hosts: Option<Band>,
    /// The Recent connections heading's box.
    pub recent: Band,
    pub recent_items: Vec<Band>,
    pub recent_labels: Vec<Band>,
    pub recent_times: Vec<Band>,
    pub recent_connect: Vec<Band>,
    pub recent_empty: Band,
    pub recent_clear: Option<Band>,
    pub get_started: Band,
    pub recent_card: Option<Band>,
    pub get_started_card: Option<Band>,
    /// The **first-run steps**, one box each.
    pub steps: Vec<Band>,
    /// Which **onboarding step** each drawn row stands for.
    ///
    /// The guide's rows are the steps' **own** order, but a **compact** guide
    /// draws only the **next action** — the step that is still pending — and
    /// that step is not the first one. So the bands and the sentences are two
    /// lists, and this is the join between them.
    pub step_indices: Vec<usize>,
    /// One explanatory line under each step.
    pub step_details: Vec<Band>,
    /// Primary action button per step.
    pub step_actions: Vec<Band>,
    /// Whether the row action moves below its description to preserve the full title.
    pub step_actions_below: Vec<bool>,
    /// Done status per completed step; pending rows have an empty band here.
    pub done: Vec<Band>,
    /// Skip control per step.
    pub step_skip: Vec<Band>,
    /// Global dismissal control.
    pub do_not_show: Option<Band>,
}

/// The Home page's **title face**: one and a half times the UI font.
///
/// A function and not a number written twice, because the painter draws the
/// title with it **and** the layout has to know how tall the title is — the
/// subtitle starts under the title's band, and a band sized by the *body* line
/// is shorter than the glyphs the title puts down.
pub fn home_title_px(m: &Measurer) -> f32 {
    m.px * 1.5
}

/// Lays out the Home welcome page in the terminal band.
///
/// ## A shared column with upper placement
///
/// The title, actions and cards share one left edge in a column capped at 720 px. The
/// page uses available vertical slack near the top; on compact windows it starts at the
/// top so the visible controls stay inside the terminal band.
///
/// ## One function, for the painter **and** the click map
///
/// The same argument [`crate::chrome::layout`]'s own doc makes: a button drawn at one
/// `y` and clicked at another is a button that does nothing, and no screenshot shows
/// it. So the geometry is computed once and both read it.
pub fn home_layout(
    terminal: Band,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    texts: &HomeTexts,
) -> HomeLayout {
    let button_h = cfg.units_up(6.0).max(m.line_height());
    let gap = cfg.units(4.0);
    let line = m.line_height();
    let compact = terminal.w < cfg.units(120.0);
    let recent_gap = if compact {
        cfg.units(0.5)
    } else {
        cfg.units(2.0)
    };
    let step_heading_gap = if compact { 0.0 } else { cfg.units(3.0) };
    let card_pad = cfg.units(4.0);
    let card_max = cfg.units(180.0);
    let widest = m.width(&texts.quick).max(m.width(&texts.hosts));
    // The **room** the band has for the column — and the column is what the
    // cards are sized by, at their own width **plus** their two insets.
    //
    // A column as wide as the band therefore puts a card's frame outside the
    // band. That is not hypothetical: the hosts line names the config file, a
    // real path is longer than the demo's, and the Recent card reached the
    // panel's edge and was cut off on the right.
    let room = (terminal.w - card_pad * 4.0).max(0.0);
    let col = (card_max - card_pad * 2.0).min(room).max(widest.min(room));
    let action_button_w = |label: &str| (m.width(label) + cfg.units(4.0)).max(cfg.units(18.0));
    let button_w =
        (cfg.small_icon_px + TAB_ICON_GAP * cfg.scale + m.width(&texts.button) + cfg.units(10.0))
            .min(terminal.w.max(0.0));
    let new_w = action_button_w(&texts.new_session).min(terminal.w.max(0.0));
    let step_action_widths: Vec<f32> = texts
        .step_actions
        .iter()
        .map(|s| action_button_w(s))
        .collect();
    let step_button_h = line + cfg.units(1.0);
    let skip_w = action_button_w(&texts.step_skip).min(terminal.w.max(0.0));
    let done_text = format!("✓ {}", texts.done);
    let done_w = action_button_w(&done_text).min(terminal.w.max(0.0));
    let steps_gap = cfg.units(2.0);
    let step_detail_gap = cfg.units(1.25);
    let step_action_gap = cfg.units(1.0);
    let step_row_gap = cfg.units(3.0);
    let step_icon_gap = cfg.units(2.0);
    let step_icon_w = cfg.small_icon_px + step_icon_gap;
    let step_right_widths: Vec<f32> = step_action_widths
        .iter()
        .map(|width| width + steps_gap + skip_w)
        .collect();
    let step_inline_text_widths: Vec<f32> = (0..texts.steps.len())
        .map(|i| {
            let right_w = if texts.step_pending.get(i).copied().unwrap_or(false) {
                step_right_widths[i]
            } else {
                done_w
            };
            (col - step_icon_w - right_w - gap).max(0.0)
        })
        .collect();
    let step_actions_below: Vec<bool> = (0..texts.steps.len())
        .map(|i| m.width(&texts.steps[i]) > step_inline_text_widths[i])
        .collect();
    let step_row_heights: Vec<f32> = step_actions_below
        .iter()
        .map(|below| {
            line * 2.0
                + step_detail_gap
                + if *below {
                    step_action_gap + step_button_h
                } else {
                    0.0
                }
                + step_row_gap
        })
        .collect();
    let recent_items_n = if texts.recent_enabled {
        texts.recent_items.len().min(10)
    } else {
        0
    };
    // The **rows of history** the page shows — the block that **gives** the
    // room when the guide needs it.
    let mut rows_n = recent_items_n;
    let recent_button_h = line + cfg.units(1.0);
    let recent_rows_h = |rows: usize| -> f32 {
        if rows == 0 {
            line
        } else {
            rows as f32 * recent_button_h + (rows.saturating_sub(1) as f32) * recent_gap
        }
    };
    let recent_title_h = line;
    let recent_card_h =
        |rows: usize| -> f32 { card_pad * 2.0 + recent_title_h + recent_gap + recent_rows_h(rows) };
    let requested_steps_n = texts.steps.len();
    let steps_head_h = line;
    // The **next action** — the first step that is still pending.
    let next_step: Option<usize> = texts.step_pending.iter().position(|pending| *pending);
    // The guide's body, for a given set of steps.
    let body_h_for = |shown: &[usize]| -> f32 {
        if shown.is_empty() {
            return 0.0;
        }
        steps_head_h
            + step_heading_gap
            + shown.iter().map(|i| step_row_heights[*i]).sum::<f32>()
            + step_heading_gap
            + line
    };
    // The **full** guide: every step, the pending one and the completed ones.
    let full_steps: Vec<usize> = (0..requested_steps_n).collect();
    // The **compact** guide: the heading and the **next action** — one step
    // and not three, and no completed step's status line.
    let compact_steps: Vec<usize> = next_step.into_iter().collect();
    let requested_steps_body_h = body_h_for(&full_steps);
    let compact_steps_body_h = body_h_for(&compact_steps);
    // The title is drawn in its **own face** ([`home_title_px`]), so its band
    // has to be that face's line — and not a multiple of the *body* line,
    // which is shorter than the glyphs the title puts down. "the subtitle
    // sticks to the title", and at the compact multiplier it did: the band was
    // 1.25 body lines and the title's own line is 1.5.
    let title_line = m.with_px(home_title_px(m)).line_height();
    // The page's own vertical gaps: the space under the title, and the space
    // between its blocks. At a compact width they are **two** units — at one
    // unit the owner read the action row as part of the subtitle, because the
    // buttons stood four pixels under it.
    //
    // When the page does not fit with them, the page **tightens them before it
    // gives up the guide**: a page with less air is still a page, and an
    // onboarding nobody sees is not. Only when even the tight page leaves no
    // room does the guide go — which is the rule below.
    let roomy = (
        title_line + cfg.units(1.0),
        if compact { cfg.units(2.0) } else { gap },
    );
    let tight = (
        title_line + cfg.units(0.5),
        if compact { cfg.units(1.0) } else { gap },
    );
    let blocks = |(title_h, page_gap): (f32, f32)| {
        title_h + line + page_gap + button_h + page_gap + line + recent_gap + line
    };
    let recent_block = |rows: usize| -> f32 {
        if texts.recent_enabled {
            gap + recent_card_h(rows)
        } else {
            0.0
        }
    };
    // The guide is **never** the block that goes: the page gives the **room**
    // first — the recent history shrinks — and the guide keeps a **compact**
    // entry: its heading and the next action.
    let fits = |gaps: (f32, f32), guide_h: f32, rows: usize| {
        let guide = if guide_h > 0.0 {
            gap + guide_h + card_pad * 2.0
        } else {
            0.0
        };
        blocks(gaps) + recent_block(rows) + guide + cfg.spacing_unit <= terminal.h
    };
    let gaps = if fits(roomy, requested_steps_body_h, recent_items_n) {
        roomy
    } else {
        tight
    };
    let (title_h, page_gap) = gaps;
    let top_blocks_h = blocks(gaps);
    let left = terminal.x + (terminal.w - col) * 0.5;
    // The guide is **never** removed: when the full guide does not fit, the
    // card keeps its heading and the **next action**, and the **recent
    // history** is the block that gives the room.
    let (shown_steps, steps_body_h) = if fits(gaps, requested_steps_body_h, rows_n) {
        (full_steps.clone(), requested_steps_body_h)
    } else if fits(gaps, compact_steps_body_h, rows_n) {
        (compact_steps.clone(), compact_steps_body_h)
    } else {
        let mut chosen = (Vec::new(), 0.0);
        for rows in (1..rows_n).rev() {
            if fits(gaps, compact_steps_body_h, rows) {
                rows_n = rows;
                chosen = (compact_steps.clone(), compact_steps_body_h);
                break;
            }
        }
        chosen
    };
    let steps_n = shown_steps.len();
    let total = top_blocks_h
        + if texts.recent_enabled {
            gap + recent_card_h(rows_n)
        } else {
            0.0
        }
        + if steps_n > 0 {
            gap + steps_body_h + card_pad * 2.0
        } else {
            0.0
        };
    // Anchor the page in the upper third when there is room, while keeping compact
    // windows' complete content visible from the top edge.
    // Keep the first line off the terminal's top edge. The margin shares the
    // same spacing unit as the gaps below and shrinks to zero only when the
    // content already fills the available height.
    let top_pad = gap.min((terminal.h - total).max(0.0));
    let top = terminal.y + top_pad + ((terminal.h - total - top_pad).max(0.0) * 0.28);
    let title_y = top;
    let subtitle_y = title_y + title_h;
    let action_y = subtitle_y + line + page_gap;
    let quick_y = action_y + button_h + page_gap;
    let hosts_y = quick_y + line + recent_gap;
    // The **Show hosts** button, at the hosts line's right edge, while the
    // sidebar is closed: the sentence beside it cannot promise a double-click
    // in a panel that is not on screen, so the page offers the way in
    // instead.
    let show_hosts = cfg.sidebar_collapsed.then(|| {
        let label = crate::host_finding::show_hosts_label();
        let w = (m.width(&label) + cfg.units(4.0)).min(col);
        Band::at(left + col - w, hosts_y, w, line)
    });
    // The hosts line sits outside the Recent card. Account for the card's
    // inset as well as the inter-block gap, so the visible gap is even.
    let recent_y = hosts_y + line + gap + card_pad;
    let recent_items_y = recent_y + line + recent_gap;
    let recent_card_y = recent_y - card_pad;
    let steps_card_y = recent_card_y
        + if texts.recent_enabled {
            recent_card_h(rows_n) + gap
        } else {
            0.0
        };
    let steps_y = steps_card_y + card_pad;
    let action_x = left;
    // The offsets of the **shown** steps — the compact guide draws one step,
    // and its row starts at the card's own first row.
    let step_offsets_shown: Vec<f32> = shown_steps
        .iter()
        .map(|i| step_row_heights[*i])
        .scan(0.0, |offset, height| {
            let current = *offset;
            *offset += height;
            Some(current)
        })
        .collect();
    let steps: Vec<Band> = (0..steps_n)
        .map(|i| {
            let step = shown_steps[i];
            let row_y = steps_y + steps_head_h + step_heading_gap + step_offsets_shown[i];
            let width = if step_actions_below[step] {
                (col - step_icon_w).max(0.0)
            } else {
                step_inline_text_widths[step]
            };
            Band::at(left + step_icon_w, row_y, width, line)
        })
        .collect();
    let step_details: Vec<Band> = (0..steps_n)
        .map(|i| {
            Band::at(
                left + step_icon_w,
                steps[i].y + line + step_detail_gap,
                (col - step_icon_w).max(0.0),
                line,
            )
        })
        .collect();
    let step_actions: Vec<Band> = (0..steps_n)
        .map(|i| {
            let step = shown_steps[i];
            Band::at(
                if step_actions_below[step] {
                    left + step_icon_w
                } else {
                    left + col - step_right_widths[step]
                },
                if step_actions_below[step] {
                    step_details[i].y + line + step_action_gap
                } else {
                    steps[i].y + (line - step_button_h).max(0.0) * 0.5
                },
                if texts.step_pending[step] {
                    step_action_widths[step]
                } else {
                    0.0
                },
                if texts.step_pending[step] {
                    step_button_h
                } else {
                    0.0
                },
            )
        })
        .collect();
    let done: Vec<Band> = (0..steps_n)
        .map(|i| {
            let step = shown_steps[i];
            let width = if texts.step_pending[step] {
                0.0
            } else {
                done_w
            };
            Band::at(
                if step_actions_below[step] {
                    left + step_icon_w
                } else {
                    left + col - width
                },
                if step_actions_below[step] {
                    step_details[i].y + line + step_action_gap
                } else {
                    steps[i].y + (line - step_button_h).max(0.0) * 0.5
                },
                width,
                step_button_h,
            )
        })
        .collect();
    let step_skip: Vec<Band> = (0..steps_n)
        .map(|i| {
            let step = shown_steps[i];
            Band::at(
                if step_actions_below[step] {
                    left + step_icon_w + step_action_widths[step] + steps_gap
                } else {
                    left + col - skip_w
                },
                if step_actions_below[step] {
                    step_details[i].y + line + step_action_gap
                } else {
                    steps[i].y + (line - step_button_h).max(0.0) * 0.5
                },
                if texts.step_pending[step] {
                    skip_w
                } else {
                    0.0
                },
                if texts.step_pending[step] {
                    step_button_h
                } else {
                    0.0
                },
            )
        })
        .collect();
    let do_not_show = (steps_n > 0)
        .then_some(texts.do_not_show.as_ref())
        .flatten()
        .map(|s| {
            let w = m.width(s).min(col);
            Band::at(
                left + (col - w) * 0.5,
                steps_y
                    + steps_head_h
                    + step_heading_gap
                    + shown_steps
                        .iter()
                        .map(|i| step_row_heights[*i])
                        .sum::<f32>()
                    + step_heading_gap,
                w,
                line,
            )
        });
    let recent_card = texts.recent_enabled.then(|| {
        Band::at(
            left - card_pad,
            recent_card_y,
            col + card_pad * 2.0,
            recent_card_h(rows_n),
        )
    });
    let get_started_card = (steps_n > 0).then(|| {
        Band::at(
            left - card_pad,
            steps_card_y,
            col + card_pad * 2.0,
            steps_body_h + card_pad * 2.0,
        )
    });
    HomeLayout {
        title: Band::at(left, title_y, col, title_h),
        subtitle: Band::at(left, subtitle_y, col, line),
        button: Band::at(action_x, action_y, button_w, button_h),
        new_session: Band::at(action_x + button_w + gap, action_y, new_w, button_h),
        quick: Band::at(left, quick_y, col, line),
        hosts: Band::at(left, hosts_y, col, line),
        show_hosts,
        recent: Band::at(
            left,
            recent_y,
            col,
            if texts.recent_enabled { line } else { 0.0 },
        ),
        recent_items: (0..rows_n)
            .map(|i| {
                Band::at(
                    left,
                    recent_items_y + i as f32 * (recent_button_h + recent_gap),
                    col,
                    recent_button_h,
                )
            })
            .collect(),
        recent_labels: (0..rows_n)
            .map(|i| {
                let x = left + cfg.small_icon_px + cfg.units(2.0);
                let time_w = m.width(&texts.recent_times[i]);
                let connect_w = recent_connect_width(m, &texts.connect, cfg, col);
                let right = left + col - connect_w - cfg.units(2.0) - time_w - cfg.units(3.0);
                Band::at(
                    x,
                    recent_items_y + i as f32 * (recent_button_h + recent_gap),
                    (right - x).max(0.0),
                    line,
                )
            })
            .collect(),
        recent_times: (0..rows_n)
            .map(|i| {
                let w = m.width(&texts.recent_times[i]);
                let connect_w = recent_connect_width(m, &texts.connect, cfg, col);
                Band::at(
                    left + col - connect_w - cfg.units(2.0) - w,
                    recent_items_y + i as f32 * (recent_button_h + recent_gap),
                    w,
                    line,
                )
            })
            .collect(),
        recent_connect: (0..rows_n)
            .map(|i| {
                let w = recent_connect_width(m, &texts.connect, cfg, col);
                Band::at(
                    left + col - w,
                    recent_items_y + i as f32 * (recent_button_h + recent_gap),
                    w,
                    recent_button_h,
                )
            })
            .collect(),
        recent_empty: Band::at(
            left,
            recent_items_y,
            col,
            if texts.recent_enabled { line } else { 0.0 },
        ),
        recent_clear: (!texts.recent_items.is_empty()).then(|| {
            Band::at(
                left + col - cfg.units(14.0),
                recent_y,
                cfg.units(14.0),
                line,
            )
        }),
        get_started: Band::at(left, steps_y, col, line),
        recent_card,
        get_started_card,
        steps,
        step_indices: shown_steps,
        step_details,
        step_actions,
        step_actions_below,
        done,
        step_skip,
        do_not_show,
    }
}

/// The `x` a label of width `w` is drawn at so that it is **centred** in `band`.
///
/// The counterpart of [`text_y`] for the horizontal axis, and it exists so "the Home
/// page's lines are centred" is one expression the painter and a test can both call
/// rather than two subtractions that have to be written the same way twice.
pub fn text_x(band: &Band, w: f32) -> f32 {
    band.x + (band.w - w).max(0.0) * 0.5
}

fn recent_connect_width(m: &Measurer<'_>, label: &str, cfg: &ChromeConfig, col: f32) -> f32 {
    (m.width(label) + cfg.units(4.0))
        .max(cfg.units(10.0))
        .min(col * 0.28)
}

fn middle_ellipsis(m: &Measurer<'_>, text: &str, width: f32) -> String {
    if m.width(text) <= width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for keep in (1..chars.len()).rev() {
        let left = keep.div_ceil(2);
        let right = keep / 2;
        let candidate: String = chars[..left]
            .iter()
            .chain(std::iter::once(&'…'))
            .chain(chars[chars.len() - right..].iter())
            .collect();
        if m.width(&candidate) <= width {
            return candidate;
        }
    }
    if m.width("…") <= width {
        "…".to_owned()
    } else {
        String::new()
    }
}

/// The accent button's look: the primary button's, with a rim in the text colour
/// while the keyboard is on it.
fn primary_look(i: crate::look::Interaction, cfg: &ChromeConfig) -> crate::look::Look {
    let tokens = crate::look::FormTokens::from(cfg);
    let look = crate::look::button_look(crate::modal::ButtonRole::Primary, i, &tokens);
    crate::look::Look {
        border: (i == crate::look::Interaction::Focused).then_some(cfg.text_primary),
        ..look
    }
}

/// Draws the Home tab's content area over the terminal band.
///
/// ## Why it is drawn **over** the terminal and not instead of it
///
/// The terminal band is this tab's content area — the Home page has no other place on
/// screen — and `chrome::paint` has already filled it with the terminal's own
/// `sunken` colour. So this paints on top of an empty band, and the application draws
/// no grid behind it at all (see `TerminalApp::draw`'s blank-grid branch). A Home page
/// with a shell's last output showing through behind it would say there is a session
/// on this tab.
///
/// ## The button is the only target, and it is a **button**
///
/// The primary button's look is [`crate::look::button_look`]'s, so it has a hover and a
/// pressed look like every other button in the window. Its target comes from the map,
/// like every other button's.
pub(super) fn paint_home(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    let Some(home) = state.home else {
        return;
    };
    let texts = home_texts(&home);
    let hl = home_layout(l.terminal, cfg, m, &texts);

    let card_look = crate::look::Look {
        fill: Some(cfg.surface_1),
        border: Some(cfg.border),
        text: cfg.text_primary,
        edge: crate::look::Edge::None,
    };
    if let Some(card) = hl.recent_card {
        plate_with_radius_and_width(c, &card, &card_look, cfg, cfg.corner_radius.max(12.0), 1.0);
    }
    if let Some(card) = hl.get_started_card {
        plate_with_radius_and_width(c, &card, &card_look, cfg, cfg.corner_radius.max(12.0), 1.0);
    }

    // The button: the `local` icon, then the label, both centred as one pair, over the
    // plate. Centred **together** rather than each in the middle — the icon beside a
    // label is one object and its two halves have to read as one.
    let Some(spot) = map.home_start else {
        return;
    };
    c.labels.push(Label {
        x: hl.title.x,
        y: hl.title.y,
        text: m
            .with_px(home_title_px(m))
            .ellipsize(&texts.title, hl.title.w),
        color: cfg.text_primary,
        face: FaceId::UI,
        px: home_title_px(m),
    });
    c.labels.push(Label {
        x: hl.subtitle.x,
        y: text_y(&hl.subtitle, m),
        text: m.ellipsize(&texts.subtitle, hl.subtitle.w),
        color: cfg.text_muted,
        face: FaceId::UI,
        px: m.px,
    });
    let interaction = crate::look::interaction_of(&spot.hit, state, true);
    let look = primary_look(interaction, cfg);
    plate_with_radius_and_width(c, &spot.band, &look, cfg, cfg.corner_radius.max(12.0), 2.0);
    let icon_text = ">_";
    let icon_w = m.width(icon_text);
    let label_w = m.width(&texts.button);
    let pair_gap = TAB_ICON_GAP * cfg.scale;
    let pair_x = spot.band.x + (spot.band.w - icon_w - pair_gap - label_w).max(0.0) * 0.5;
    c.labels.push(Label {
        x: pair_x,
        y: text_y(&spot.band, m),
        text: icon_text.to_owned(),
        color: look.text,
        face: FaceId::UI_STRONG,
        px: m.px,
    });
    c.labels.push(Label {
        x: pair_x + icon_w + pair_gap,
        y: text_y(&spot.band, m),
        text: texts.button.clone(),
        color: look.text,
        face: FaceId::UI,
        px: m.px,
    });
    if let Some(new_session) = map.home_new_session.as_ref() {
        let interaction = crate::look::interaction_of(&new_session.hit, state, true);
        let base = crate::look::surface_for(interaction, cfg);
        let look = crate::look::Look {
            fill: base.fill.or(Some(cfg.surface_1)),
            border: if interaction == crate::look::Interaction::Focused {
                Some(cfg.accent)
            } else {
                Some(cfg.border)
            },
            text: cfg.text_primary,
            edge: crate::look::Edge::None,
        };
        plate_with_radius_and_width(
            c,
            &new_session.band,
            &look,
            cfg,
            cfg.corner_radius.max(12.0),
            1.0,
        );
        c.labels.push(Label {
            x: text_x(&new_session.band, m.width(&texts.new_session)),
            y: text_y(&new_session.band, m),
            text: texts.new_session.clone(),
            color: look.text,
            face: FaceId::UI,
            px: m.px,
        });
    }

    if let Some(quick) = map.home_quick_connect.as_ref() {
        let interaction = crate::look::interaction_of(&quick.hit, state, true);
        let look = crate::look::surface_for(interaction, cfg);
        plate(c, &quick.band, &look, cfg);
    }
    // Quick connect and host context remain directly below the action row.
    //
    // The host count says one thing or another: while the sidebar is **open**
    // the sentence points at the rows on screen, and while it is **closed**
    // that sentence would promise a double-click in a panel that is not there
    // — so the count is said on its own and the page offers the way in beside
    // it.
    let closed = cfg.sidebar_collapsed;
    let closed_hosts = closed.then(|| home_hosts_text_closed(&home));
    for (band, text, muted) in [
        (hl.quick, texts.quick.as_str(), false),
        (
            hl.hosts,
            closed_hosts.as_deref().unwrap_or(texts.hosts.as_str()),
            false,
        ),
    ] {
        // The room the count has is the line **less the button**, so the two
        // never draw over each other.
        let room = match (closed, hl.show_hosts) {
            (true, Some(button)) => (band.w - button.w - cfg.units(2.0)).max(0.0),
            _ => band.w,
        };
        c.labels.push(Label {
            x: band.x,
            y: text_y(&band, m),
            text: m.ellipsize(text, room),
            color: if muted {
                cfg.text_muted
            } else {
                cfg.text_primary
            },
            face: FaceId::UI,
            px: m.px,
        });
    }

    // The **Show hosts** button, while the sidebar is closed.
    if let Some(spot) = map.home_show_hosts.as_ref() {
        paint_secondary_button_centred(
            c,
            cfg,
            m,
            &spot.band,
            &crate::host_finding::show_hosts_label(),
            &spot.hit,
            state,
        );
    }

    if texts.recent_enabled {
        c.labels.push(Label {
            x: hl.recent.x,
            y: text_y(&hl.recent, m),
            text: texts.recent.clone(),
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
    }
    if !texts.recent_items.is_empty() {
        if let Some(clear) = map.home_recent_clear.as_ref() {
            let look =
                crate::look::surface_for(crate::look::interaction_of(&clear.hit, state, true), cfg);
            plate(c, &clear.band, &look, cfg);
            c.labels.push(Label {
                x: clear.band.x,
                y: text_y(&clear.band, m),
                text: texts.clear.clone(),
                color: if look.fill.is_some() {
                    look.text
                } else {
                    cfg.text_muted
                },
                face: FaceId::UI,
                px: m.px,
            });
        }
    }
    if texts.recent_enabled && texts.recent_items.is_empty() {
        c.labels.push(Label {
            x: hl.recent_empty.x,
            y: text_y(&hl.recent_empty, m),
            text: m.ellipsize(&texts.recent_empty, hl.recent_empty.w),
            color: cfg.text_muted,
            face: FaceId::UI,
            px: m.px,
        });
    }
    for (i, row) in hl.recent_items.iter().enumerate() {
        let Some(spot) = map
            .home_recent
            .iter()
            .find(|spot| spot.hit == Hit::HomeRecent(i))
        else {
            continue;
        };
        let interaction = crate::look::interaction_of(&spot.hit, state, true);
        let look = crate::look::surface_for(interaction, cfg);
        if let Some(connect) = hl.recent_connect.get(i) {
            let button_look = crate::look::Look {
                fill: look.fill.or(Some(cfg.surface_1)),
                border: if interaction == crate::look::Interaction::Focused {
                    Some(cfg.accent)
                } else {
                    Some(cfg.border)
                },
                text: cfg.text_primary,
                edge: crate::look::Edge::None,
            };
            plate_with_radius_and_width(
                c,
                connect,
                &button_look,
                cfg,
                cfg.corner_radius.min(connect.h * 0.5),
                1.0,
            );
            let edge = cfg.small_icon_px.min(row.h);
            icon_quad(
                c,
                icons,
                crate::icons::IconId("session"),
                row.x,
                row.y + (row.h - edge) * 0.5,
                edge,
            );
            if let Some(label) = hl.recent_labels.get(i) {
                c.labels.push(Label {
                    x: label.x,
                    y: text_y(label, m),
                    text: middle_ellipsis(m, &texts.recent_items[i], label.w),
                    color: cfg.text_primary,
                    face: FaceId::UI,
                    px: m.px,
                });
            }
            if let Some(time) = hl.recent_times.get(i) {
                c.labels.push(Label {
                    x: time.x,
                    y: text_y(time, m),
                    text: texts.recent_times[i].clone(),
                    color: cfg.text_muted,
                    face: FaceId::UI,
                    px: m.px,
                });
            }
            c.labels.push(Label {
                x: text_x(connect, m.width(&texts.connect)),
                y: text_y(connect, m),
                text: texts.connect.clone(),
                color: button_look.text,
                face: FaceId::UI,
                px: m.px,
            });
        }
    }
    if !hl.steps.is_empty() {
        c.labels.push(Label {
            x: hl.get_started.x,
            y: text_y(&hl.get_started, m),
            text: format!("{}  ·  {}", texts.get_started, texts.progress),
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
    }

    // Each guide item has a title, one-line explanation and a single primary action.
    for i in 0..hl.steps.len() {
        // The **step** this row stands for: the compact guide draws the
        // **next action**, which is not always the first step.
        let step = hl.step_indices.get(i).copied().unwrap_or(i);
        let pending = texts.step_pending[step];
        let spot = map.home_steps.iter().find(|s| s.hit == Hit::HomeStep(step));
        let interaction = spot.map_or(crate::look::Interaction::Rest, |s| {
            crate::look::interaction_of(&s.hit, state, true)
        });
        let icon = match crate::onboarding::ONBOARDING_STEPS[step].action {
            crate::onboarding::OnboardingAction::ImportHosts => "packages",
            crate::onboarding::OnboardingAction::Connect => "session",
            crate::onboarding::OnboardingAction::FindFiles => "folder",
        };
        let edge = cfg.small_icon_px.min(hl.steps[i].h);
        let icon_x = hl.steps[i].x - cfg.small_icon_px - cfg.units(2.0);
        icon_quad(
            c,
            icons,
            crate::icons::IconId(icon),
            icon_x,
            hl.steps[i].y + (hl.steps[i].h - edge) * 0.5,
            edge,
        );
        c.labels.push(Label {
            x: hl.steps[i].x,
            y: text_y(&hl.steps[i], m),
            text: m.ellipsize(&texts.steps[step], hl.steps[i].w),
            color: cfg.text_primary,
            face: FaceId::UI_STRONG,
            px: m.px,
        });

        if let Some(detail) = hl.step_details.get(i) {
            c.labels.push(Label {
                x: detail.x,
                y: text_y(detail, m),
                text: m.ellipsize(&texts.step_details[step], detail.w),
                color: cfg.text_muted,
                face: FaceId::UI,
                px: m.px,
            });
        }

        if pending {
            if let (Some(action), Some(_)) = (hl.step_actions.get(i), spot) {
                let action_look = primary_look(interaction, cfg);
                plate_with_radius_and_width(
                    c,
                    action,
                    &action_look,
                    cfg,
                    cfg.corner_radius.max(12.0),
                    1.0,
                );
                c.labels.push(Label {
                    x: text_x(action, m.width(&texts.step_actions[step])),
                    y: text_y(action, m),
                    text: texts.step_actions[step].clone(),
                    color: action_look.text,
                    face: FaceId::UI,
                    px: m.px,
                });
                let skip = &hl.step_skip[i];
                if let Some(control) = map
                    .home_step_skip
                    .iter()
                    .find(|s| s.hit == Hit::HomeStepSkip(step))
                {
                    let skip_interaction = crate::look::interaction_of(&control.hit, state, true);
                    plate(
                        c,
                        &control.band,
                        &crate::look::surface_for(skip_interaction, cfg),
                        cfg,
                    );
                    c.labels.push(Label {
                        x: text_x(skip, m.width(&texts.step_skip)),
                        y: text_y(skip, m),
                        text: texts.step_skip.clone(),
                        color: if skip_interaction == crate::look::Interaction::Rest {
                            cfg.text_muted
                        } else {
                            cfg.text_primary
                        },
                        face: FaceId::UI,
                        px: m.px,
                    });
                }
            }
        } else if let Some(done) = hl.done.get(i) {
            let done_text = format!("✓ {}", texts.done);
            c.labels.push(Label {
                x: text_x(done, m.width(&done_text)),
                y: text_y(done, m),
                text: done_text,
                color: cfg.text_muted,
                face: FaceId::UI,
                px: m.px,
            });
        }
    }

    // The line that dismisses the steps. It is the only one that is **muted** at
    // rest: it is the way out of the block, not a step of it.
    if let (Some(text), Some(spot)) = (texts.do_not_show.as_deref(), map.home_skip.as_ref()) {
        let interaction = crate::look::interaction_of(&spot.hit, state, true);
        let look = crate::look::surface_for(interaction, cfg);
        plate(c, &spot.band, &look, cfg);
        c.labels.push(Label {
            x: spot.band.x,
            y: text_y(&spot.band, m),
            text: m.ellipsize(text, spot.band.w),
            color: if interaction == crate::look::Interaction::Rest {
                cfg.text_muted
            } else {
                look.text
            },
            face: FaceId::UI,
            px: m.px,
        });
    }
}

/// The Settings page's **text path**: one word, placed at a band the layout
/// measured and cut to it.
///
/// One function for every word the page draws, so the page has **one** text path
/// — and the pseudo-locale gate (`tests/pseudo_locale.rs`) judges what it draws.
/// A button's label, **centred** in its text band: the plate is at
/// least as wide as the token's minimum, so a label placed at the band's left
/// edge sat off-centre with the spare room on its right.
pub(super) fn push_button_label(
    c: &mut Chrome,
    m: &Measurer,
    band: &Band,
    text: &str,
    color: [f32; 4],
    face: FaceId,
) {
    if band.is_empty() {
        return;
    }
    let shown = m.ellipsize(text, band.w);
    let x = band.x + ((band.w - m.width(&shown)) * 0.5).max(0.0);
    c.labels.push(Label {
        x: x.round(),
        y: text_y(band, m),
        text: shown,
        color,
        face,
        px: m.px,
    });
}

pub(super) fn push_page_label(
    c: &mut Chrome,
    m: &Measurer,
    band: &Band,
    text: &str,
    color: [f32; 4],
    face: FaceId,
) {
    if band.is_empty() {
        return;
    }
    c.labels.push(Label {
        x: band.x,
        y: text_y(band, m),
        text: m.ellipsize(text, band.w),
        color,
        face,
        px: m.px,
    });
}
