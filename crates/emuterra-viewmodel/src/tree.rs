//! The **session tree's model** — the logic half of `emuterra-ui`'s
//! `chrome::tree`.
//!
//! One flat list of [`TreeRow`]s and the rules over it: the grouping
//! ([`session_tree`], [`group_of`]), the collapse view ([`visible_rows`]), the
//! folder's drawn name ([`tree_display_name`], [`folder_label`]) and the count
//! under it ([`hosts_under`]). What stays in the window is the geometry: the
//! marks, the bands, the badges' widths and the row's look.

/// One entry of the session tree.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeRow {
    /// Nesting level; 0 is a root row.
    pub depth: u8,
    pub label: String,
    pub kind: RowKind,
    /// A live session — other clients marks these with a green dot.
    pub connected: bool,
    /// The row's **own** icon, when the host has one.
    ///
    /// ## Why `None` is "the kind's icon" and not "no icon"
    ///
    /// Because a row with no icon of its own is a **session** or a **local
    /// shell**, and those two have icons of their own. A separate "no icon at
    /// all" would be a third thing a row can be, and the painter would have to
    /// know about it.
    ///
    /// The icon is a **use** and not a name: the vendored set is the window's,
    /// and a name it does not have was already refused by the caller that read
    /// it — which is where the fallback and the sentence about it live.
    pub icon: Option<crate::icons::IconId>,
    /// The row's **badges** — the pictures of the facts about this host.
    ///
    /// ## Why the badges and not the facts
    ///
    /// Because the facts are the **session crate's** (`emuterra_session::hosts`),
    /// and the window's row carries the **pictures**: the order is the product's
    /// and the list is already capped by
    /// [`emuterra_ui::chrome::ChromeConfig::tree_badges_max`] when it is drawn.
    ///
    /// ## Why an empty list and not "no badges"
    ///
    /// Because a row with no badges is a row with nothing to draw, and a row
    /// whose badges are switched off (`ui.tree_badges = false`) is the same
    /// thing — one answer, and the painter has nothing to decide.
    pub badges: Vec<emuterra_session::hosts::Badge>,
    /// The bookmark's tags, shown as clickable muted chips.
    pub tags: Vec<String>,
}

/// What a tree row stands for. It decides the mark drawn to its left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// A group. `expanded` says which way its arrow points.
    Folder { expanded: bool },
    /// A saved SSH session.
    Session,
    /// A local shell.
    Local,
    /// A **serial device**.
    ///
    /// A third kind and not a second `Session`: a serial row opens a
    /// **device**, not a host, and the icon, the dot and the double click
    /// all have to know which it is. A `Session` row would have said "an SSH
    /// session" about a `/dev/ttyUSB0`.
    Serial,
}

/// What a session **is**, which is what decides a tab's icon.
///
/// Not a `bool`: the tab strip draws one picture for a local shell and another for an
/// SSH session, and a flag named `remote` would be a question about transport rather
/// than about what the tab is a picture of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    /// A shell on this machine.
    Local,
    /// An SSH session, connected or still connecting.
    Remote,
    /// A **serial device**.
    ///
    /// The third kind, and a kind and not a flag: the tab strip draws one
    /// picture for a local shell, another for an SSH session and a third for
    /// a serial line, and the tint is what tells them apart.
    Serial,
    /// The **Settings page's tab**.
    ///
    /// The one kind whose tab holds **no** session: it is here because the strip
    /// draws an icon per tab and the page's icon is its own — a settings tab drawn
    /// with a console window would say there is a shell behind it, which is exactly
    /// the thing the page's close cross and its title exist to say is not so.
    Settings,
    /// The **Files page's tab**.
    ///
    /// The second kind whose tab holds **no** session: the page is the
    /// window's own browser, over **both** sides, and a tab drawn with a
    /// console window would say there is a shell behind it.
    Files,
    /// The **Help page's tab**.
    ///
    /// The third kind whose tab holds **no** session: the page is the
    /// window's own answer to "which key was that?".
    Help,
    /// The **Diagnostics page's tab**.
    ///
    /// The fourth kind whose tab holds **no** session: the page is the
    /// window's own answer to "what is wrong with my ssh config".
    Diagnostics,
    /// The **Commands page's tab**.
    ///
    /// The fifth kind whose tab holds **no** session: the page is the
    /// window's own answer to "what did this pane run?".
    Commands,
    /// The **Hosts page's tab**.
    ///
    /// A kind whose tab holds **no** session: the page is the window's own
    /// answer to "which hosts are here?", and a tab drawn with a console
    /// window would say there is a shell behind it.
    Hosts,
    /// The **Keybindings page's tab**.
    ///
    /// A kind whose tab holds **no** session: the page is the window's own
    /// answer to "what does this key do?", and a tab drawn with a console
    /// window would say there is a shell behind it.
    Keybindings,
    /// The **form page's tab**.
    ///
    /// The sixth kind whose tab holds **no** session: the page is the
    /// window's own answer to "what is this form's own business?", and a tab
    /// drawn with a console window would say there is a shell behind it.
    ///
    /// One kind for the **ten** forms: they are one shape — a form drawn in
    /// the band — and the tab's **title** says which form it is.
    Form,
}
impl SessionKind {
    /// The icon this kind of tab draws (`assets/icons/MANIFEST.toml`).
    ///
    /// The **command table** answers, so the tab strip and the table cannot
    /// disagree about which picture a kind of tab draws.
    pub fn icon(self) -> crate::icons::IconId {
        crate::icon_map::icon_for_key(match self {
            SessionKind::Local => "tab.local",
            SessionKind::Remote => "tab.remote",
            SessionKind::Serial => "tab.serial",
            SessionKind::Settings => "tab.settings",
            SessionKind::Files => "tab.files",
            SessionKind::Help => "tab.help",
            SessionKind::Diagnostics => "tab.diagnostics",
            SessionKind::Commands => "tab.commands",
            SessionKind::Form => "tab.form",
            SessionKind::Hosts => "tab.hosts",
            SessionKind::Keybindings => "tab.keybindings",
        })
        .expect("every kind of tab has an icon in the command table")
    }
}

/// Builds the session tree from a list of SSH aliases.
///
/// ## The grouping, and why it is the first word
///
/// `app-1` and `app-2` sit under **App**, `intra-central` and `intra-office` under
/// **Intra**, and `svc-db-hz` and `svc-app-hz` under **Svc**. The group is the first
/// `-`-separated word of the alias, capitalised — which is a convention the aliases in
/// `~/.ssh/config` already follow, and therefore the one grouping that needs no extra
/// configuration.
///
///
/// ## Wildcards are not sessions
///
/// `Host *` in `~/.ssh/config` is a pattern, not a host. Offering it in a tree
/// would produce a row that cannot be connected to, and a `.notdef` box in the
/// label if the alias carries characters outside the font.
pub fn session_tree(aliases: &[String], connected: Option<&str>) -> Vec<TreeRow> {
    let mut rows: Vec<TreeRow> = Vec::new();

    rows.push(TreeRow {
        depth: 0,
        label: emuterra_session::tr!("tree-menu.user-sessions"),
        kind: RowKind::Folder { expanded: true },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    });

    // (group, aliases in it), kept sorted so the tree is stable between runs.
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for alias in aliases {
        let alias = alias.trim();
        // A **safety net**, strictly narrower than the caller's filter.
        //
        // The authoritative rule is `emuterra_sshconf::is_concrete_alias`, and the
        // front-end that has the config is expected to have applied it already.
        // This copy cannot call it — `emuterra-ui`'s library must not depend on the
        // config parser — and it is deliberately **narrower**: it also refuses an
        // alias that merely *contains* a `!`, which the authoritative rule accepts.
        //
        // Narrower is the safe direction. A second filter that is too eager can only
        // leave a row out; one that is too lax would put a session in the tree that
        // cannot be connected to, and the difference is a bug report instead of a
        // missing row.
        if alias.is_empty() || alias.contains(['*', '?', '!']) {
            continue;
        }
        let group = group_of(alias);
        match groups.iter_mut().find(|(g, _)| *g == group) {
            Some((_, list)) => list.push(alias.to_string()),
            None => groups.push((group, vec![alias.to_string()])),
        }
    }
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, list) in groups.iter_mut() {
        list.sort();
    }

    // The open session's group first.
    if let Some(home) = connected.map(group_of) {
        if let Some(i) = groups.iter().position(|(g, _)| *g == home) {
            let taken = groups.remove(i);
            groups.insert(0, taken);
        }
    }

    for (group, list) in groups {
        rows.push(TreeRow {
            depth: 1,
            label: group.clone(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        });
        for alias in list {
            rows.push(TreeRow {
                depth: 2,
                label: alias.clone(),
                kind: RowKind::Session,
                connected: Some(alias.as_str()) == connected,
                icon: None,
                badges: Vec::new(),
                tags: Vec::new(),
            });
        }
    }
    rows
}

/// The group an alias belongs to: its first `-`-separated word, capitalised.
///
/// `svc-app-hz` -> `Svc-app`? No — the first word is `svc`, and capitalising it
/// gives `Svc`. The **real** grouping in the screenshot comes from an alias's
/// leading project token, and this function takes that token as written: `app`,
/// `intra`, `svc`. Capitalising only the first letter keeps the person's own
/// spelling of the project, which is more recognisable than a title-cased
/// `App`.
pub fn group_of(alias: &str) -> String {
    let first = alias.split('-').next().unwrap_or(alias);
    let mut chars = first.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The rows of a tree with some folders **collapsed**.
///
/// ## Why the window does this and not `session_tree`
///
/// `session_tree` builds the whole hierarchy once; collapsing is a **view** over it,
/// and a view belongs to whoever is looking. Rebuilding the tree on every click would
/// throw away the open/closed state of the other folders, which is the kind of bug
/// where closing one folder closes all of them.
///
/// A folder at index `i` with depth `d` owns the rows after it while their depth is
/// greater than `d` — which is what a depth-first walk means, and it is why this needs
/// the depth and not an index range.
pub fn visible_rows(rows: &[TreeRow], collapsed: &[String]) -> Vec<TreeRow> {
    if collapsed.is_empty() {
        return rows.to_vec();
    }
    let mut out: Vec<TreeRow> = Vec::with_capacity(rows.len());
    // The stack of depths we are currently inside; a row is skipped while any of them
    // is a collapsed folder.
    let mut hiding_at: Option<u8> = None;
    for row in rows {
        if let Some(depth) = hiding_at {
            if row.depth > depth {
                continue;
            }
            hiding_at = None;
        }
        // The `expanded` flag is **derived here** from `collapsed`, not flipped by
        // the caller on top of whatever the previous call happened to leave behind.
        //
        // Found on the real window, not by reading: `toggle_folder` used to push the
        // row and then invert its flag, so the flag was stored in two places — in
        // `all_rows`, which `visible_rows` copies from, and in the copy it returns.
        // Every **even** number of toggles inverted it, because each call re-derived
        // the row from `all_rows` (where it was still `true`) and then inverted it
        // again. The tree showed a folder **closed** — a grey bar instead of a blue
        // dash — while drawing all five of its children underneath.
        //
        // Derived, it cannot be wrong at any number of toggles, and there is nothing
        // left for a caller to keep in step.
        let is_open = !collapsed.iter().any(|c| c == &row.label);
        out.push(TreeRow {
            kind: match row.kind {
                RowKind::Folder { .. } => RowKind::Folder { expanded: is_open },
                other => other,
            },
            ..row.clone()
        });
        if !is_open && matches!(row.kind, RowKind::Folder { .. }) {
            hiding_at = Some(row.depth);
        }
    }
    out
}

/// The `+N` that stands for the badges a row does not draw.
pub fn plus_n(hidden: usize) -> String {
    format!("+{hidden}")
}

/// The two tags a row may show and the number summarized by `+N`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeTags<'a> {
    pub drawn: &'a [String],
    pub hidden: usize,
}

pub fn tree_tags(row: &TreeRow) -> TreeTags<'_> {
    let shown = row.tags.len().min(2);
    TreeTags {
        drawn: &row.tags[..shown],
        hidden: row.tags.len() - shown,
    }
}

/// `PROD (22)`: a folder's name and how many hosts are under it.
///
/// ## Why the number is not in [`TreeRow::label`]
///
/// Because [`emuterra_ui::app::filter_rows`] matches on the label. A tree whose folder rows
/// carried `PROD (22)` would match the needle `22` on **every** folder, and `1` would
/// match `prod-1` — the filter would stop being a filter and become a lottery. So the
/// count is drawn from [`hosts_under`] at paint time and never stored.
///
/// `0` is drawn rather than omitted: a folder with nothing under it says `PROD (0)`,
/// which is a fact, where a missing count looks like a row that was never finished.
/// The name a tree row is **shown** as. The root every ungrouped bookmark lands
/// in is named by a constant that is the folder's identity (collapse state,
/// paths); only its drawn name is translated.
pub fn tree_display_name(label: &str) -> String {
    if label == emuterra_session::hosts::BOOKMARKS {
        return emuterra_session::tr!("sidebar.bookmarks-root");
    }
    label.to_string()
}

pub fn folder_label(name: &str, hosts_under: usize) -> String {
    format!("{} ({hosts_under})", tree_display_name(name))
}

/// How many host rows sit under the folder called `folder`, in `rows`.
///
/// ## Why the folder is named by its **label**
///
/// Because that is already how this program identifies a folder: `collapsed` is a
/// `Vec<String>` of labels, [`emuterra_ui::app::TerminalApp::toggle_folder`] takes one and
/// [`emuterra_ui::app::TerminalApp::is_collapsed`] asks about one. A second key for the same
/// row would be a second thing to keep in step.
///
/// ## What counts
///
/// [`RowKind::Session`] rows and [`RowKind::Serial`] ones — the two kinds of
/// row that are **something a person opens**. A folder is a group, the
/// local-shell row an empty tree gets is not a host, and a serial device is
/// not a host either — but it *is* a row of the *Serial* section, and a
/// section that said `(0)` while it listed three devices would be counting
/// something other than what it shows.
///
/// The **hosts** are counted by [`emuterra_ui::app::TerminalApp::host_count`], which
/// counts the session rows and nothing else, so the Home page's "22 hosts"
/// and a group's `(22)` cannot be counting different things.
///
/// ## Which rows it is counted over
///
/// Whatever `rows` holds, which is [`emuterra_ui::chrome::ChromeState::uncollapsed`]: the **filtered** tree
/// before any folder was collapsed. Both halves are forced — the unfiltered tree counts
/// hosts a person cannot see, and the visible one counts `0` for every closed folder.
pub fn hosts_under(rows: &[TreeRow], folder: &str) -> usize {
    let Some(start) = rows
        .iter()
        .position(|r| matches!(r.kind, RowKind::Folder { .. }) && r.label == folder)
    else {
        return 0;
    };
    let depth = rows[start].depth;
    rows[start + 1..]
        .iter()
        // The block ends at the first row that is not deeper: the list is flat and
        // carries its shape in `depth`, so a sibling or an uncle ends the folder.
        .take_while(|r| r.depth > depth)
        .filter(|r| matches!(r.kind, RowKind::Session | RowKind::Serial))
        .count()
}
