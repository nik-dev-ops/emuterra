use super::*;

/// Where the **caret** is, in the terminal's visible rows.
///
/// The row is a **visible** row (the tree publishes the visible rows and not
/// the scrollback) and the column is a **cell** column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caret {
    /// The visible row the caret is on.
    pub row: u16,
    /// The column, in cells.
    pub col: u16,
}

/// A **selection** over the terminal's visible rows.
///
/// The two ends are the **reading order**: the start comes first, and the end
/// is the column **after** the last selected cell of its row — the same way a
/// text selection counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    /// The first row the selection covers.
    pub start_row: u16,
    /// The first selected cell of that row.
    pub start_col: u16,
    /// The last row the selection covers.
    pub end_row: u16,
    /// The column **after** the last selected cell of that row.
    pub end_col: u16,
}

/// The terminal, as the tree sees it.
///
/// ## Why the rows are handed over and not read here
///
/// Because "the **visible** rows" is a decision the window makes: the grid
/// knows what is on screen, and the tree must say the same thing. A tree that
/// read the scrollback would read text the person cannot see, which is the
/// same defect the copy path has and for the same reason.
///
/// The rows are **owned** and not borrowed: the window builds them per frame
/// out of the grid's viewport, and a tree that borrowed them would keep the
/// window's borrow alive for as long as the tree lived.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Terminal {
    /// The text of the rows that are **on screen**, top to bottom.
    pub rows: Vec<String>,
    /// Where the caret is, when the terminal has the keyboard.
    pub caret: Option<Caret>,
    /// What is selected, when something is.
    pub selection: Option<Selection>,
}

/// The window's contents, as the tree sees them.
#[derive(Debug, Clone)]
pub struct Contents<'a> {
    /// The window's title.
    pub title: &'a str,
    /// The chrome — the state the painter draws from.
    pub chrome: &'a ChromeState<'a>,
    /// The open dialog, when one is open.
    pub modal: Option<&'a Modal>,
    /// The terminal, when the window has one.
    pub terminal: Option<Terminal>,
    /// Where the keyboard is.
    pub focus: Focus,
    /// Whether the **tab strip overflows** and draws its two scroll arrows.
    ///
    /// The tree is built from the same state the painter draws from, and the arrows
    /// exist only when the strip is scrolled — a target a screen reader can land on
    /// while it is not drawn is the defect the whole map exists to prevent. The
    /// answer comes from the frame's hit map, which is the one that decided it.
    pub tab_overflow: bool,
    /// Whether the **session property sheet's strip** overflows and draws its two
    /// arrows.
    ///
    /// The same rule as [`Self::tab_overflow`], for the sheet's own strip: the
    /// arrows are published only while the frame's hit map holds them, so a
    /// reader never hears a button the window did not draw.
    pub sheet_arrows: bool,
}

/// The tree the window publishes, and the way back from a node to its target.
#[derive(Debug, Clone)]
pub struct Tree {
    /// The update the adapter publishes.
    pub update: TreeUpdate,
    /// The node each target stands for.
    ///
    /// The **way back** is what makes a screen reader's *click* a click on the
    /// thing the reader was reading, and it is why the id is a function of the
    /// hit: the map is built from the same ids the tree is.
    ///
    /// A **list** and not a map: [`crate::chrome::Hit`] is not `Hash` (and
    /// `chrome.rs` belongs to another task), and a window's tree holds a
    /// hundred-odd targets — a linear walk over them is cheaper than a hash
    /// table that would have to be built first.
    pub nodes: Vec<(Hit, NodeId)>,
}

impl Tree {
    /// The node a target stands for.
    pub fn node(&self, hit: &Hit) -> Option<NodeId> {
        self.nodes.iter().find(|(h, _)| h == hit).map(|(_, id)| *id)
    }

    /// Whether the node is one a keyboard can land on.
    pub fn is_focusable(&self, id: NodeId) -> bool {
        self.update
            .nodes
            .iter()
            .find(|(n, _)| *n == id)
            .map(|(_, node)| FOCUSABLE.contains(&node.role()))
            .unwrap_or(false)
    }

    /// Whether the node is on the tree's keyboard path: it is a node a keyboard
    /// can land on, or it sits **inside** one.
    ///
    /// "Inside" is the ancestor relation, and it is what makes a badge inside a
    /// tree row reachable: the row is the control and the badge is part of what
    /// it says. A **dialog** is a container for the same reason: the reader
    /// moves into it and reads what is inside it.
    pub fn is_on_the_keyboard_path(&self, id: NodeId) -> bool {
        let mut current = Some(id);
        // The tree is a tree, so the walk is bounded by its depth; the bound is
        // the number of nodes, which cannot be exceeded.
        for _ in 0..=self.update.nodes.len() {
            let Some(node) = current else { return false };
            if self.is_focusable(node) || self.is_container(node) {
                return true;
            }
            current = self.parent_of(node);
        }
        false
    }

    /// Whether the node is one whose contents a screen reader reads.
    pub fn is_container(&self, id: NodeId) -> bool {
        self.update
            .nodes
            .iter()
            .find(|(n, _)| *n == id)
            .map(|(_, node)| CONTAINERS.contains(&node.role()))
            .unwrap_or(false)
    }

    /// The node's parent, or `None` for the root.
    pub(super) fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        self.update.nodes.iter().find_map(|(parent, node)| {
            if node.children().contains(&id) {
                Some(*parent)
            } else {
                None
            }
        })
    }
}

/// Build the tree.
///
/// A **pure function**: the same contents give the same tree, and nothing in
/// here reads a clock, a file or a setting.
pub fn tree(contents: &Contents<'_>) -> Tree {
    let mut b = Builder::new();
    b.build(contents);
    b.finish(contents)
}
