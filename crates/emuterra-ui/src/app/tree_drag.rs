//! **Dragging in the sessions tree** — the window's half.
//!
//! A press on a bookmark or a folder row *arms* a drag; the drag *starts* when
//! the pointer has travelled [`crate::tree_drag::DRAG_THRESHOLD_PX`], so a click
//! is never a drag. While it runs the window asks the model
//! ([`crate::tree_drag::plan_for`]) what the pointer's place would do, draws the
//! answer (the lit folder, the insertion line, the ghost, a *not allowed*
//! pointer), opens a closed folder the pointer rests on, and scrolls the tree
//! when the pointer is at its top or bottom edge. The release writes through
//! the **same** store call the shell's `bookmark mv` and `folder mv` use, and
//! `Esc` cancels.
//!
//! A press on a **folder** used to open or close it at once. That moved to the
//! release, and only when nothing was dragged: a folder cannot collapse under a
//! pointer that is picking it up.

use super::*;
use crate::tree_drag::{DropMark, DropRow, Plan};
use emuterra_session::bookmarks::{Bookmark, Dragged, DropAt, DropRefusal, Folder};

/// The state of one drag of a tree row.
pub(super) struct TreeDrag {
    /// What is being dragged.
    pub(super) dragged: Dragged,
    /// The words of the ghost.
    pub(super) label: String,
    /// Where the button went down.
    pub(super) origin: (f32, f32),
    /// Whether the pointer has travelled far enough for this to be a drag.
    pub(super) active: bool,
    /// The bookmark file as it was when the drag started.
    pub(super) snapshot: (Vec<Bookmark>, Vec<Folder>),
    /// What the pointer's place means now; `None` outside the tree.
    pub(super) plan: Option<Plan>,
    /// The closed folder the pointer is resting on, and since when (ms).
    pub(super) rest: Option<(String, u64)>,
    /// A press on a folder opens or closes it when the button comes up, unless
    /// the press turned into a drag.
    pub(super) toggle_on_release: Option<String>,
    /// When the tree last scrolled by itself (ms).
    pub(super) last_scroll_ms: u64,
    /// Where the pointer was at the last step. The ghost is drawn here, so a
    /// `CursorLeft` between two steps (which forgets the window's own cursor)
    /// does not make it vanish.
    pub(super) pointer: (f32, f32),
}

/// What the painter needs of a drag that is running.
pub(super) struct TreeDragView<'a> {
    pub(super) label: &'a str,
    pub(super) plan: Option<&'a Plan>,
    pub(super) pointer: (f32, f32),
}

impl TerminalApp {
    /// A press on row `row` arms a drag. Whether the press was taken as a
    /// folder's: the caller then leaves the folder's toggle to the release.
    pub(super) fn tree_drag_arm(&mut self, row: usize, at: (f32, f32)) -> bool {
        self.tree_drag = None;
        let Some(r) = self.tree.get(row) else {
            return false;
        };
        let (dragged, toggle) = match r.kind {
            chrome::RowKind::Session => (Dragged::Bookmark(r.label.clone()), None),
            chrome::RowKind::Folder { .. } => {
                let Some(path) = self.folder_path_of_row(row) else {
                    return false;
                };
                // The pseudo-folder of the bookmarks that are in no folder is
                // not a folder of the file.
                if r.depth == 0 && r.label == emuterra_session::hosts::BOOKMARKS {
                    return false;
                }
                (Dragged::Folder(path), Some(r.label.clone()))
            }
            _ => return false,
        };
        let label = r.label.clone();
        self.tree_drag = Some(TreeDrag {
            dragged,
            label,
            origin: at,
            active: false,
            snapshot: (Vec::new(), Vec::new()),
            plan: None,
            rest: None,
            toggle_on_release: toggle,
            last_scroll_ms: 0,
            pointer: at,
        });
        true
    }

    /// Whether a tree drag is running (past the threshold).
    pub fn tree_drag_active(&self) -> bool {
        self.tree_drag.as_ref().is_some_and(|d| d.active)
    }

    /// What the running drag would do where the pointer is.
    pub fn tree_drag_plan(&self) -> Option<&Plan> {
        self.tree_drag.as_ref().and_then(|d| d.plan.as_ref())
    }

    /// The painter's view of the drag, while it runs.
    pub(super) fn tree_drag_view(&self) -> Option<TreeDragView<'_>> {
        let drag = self.tree_drag.as_ref().filter(|d| d.active)?;
        Some(TreeDragView {
            label: &drag.label,
            plan: drag.plan.as_ref(),
            pointer: drag.pointer,
        })
    }

    /// Whether the pointer should say *not allowed* — the drag is running and
    /// what is under it would be refused, or is nothing to drop on.
    pub(super) fn tree_drag_refuses(&self) -> Option<bool> {
        let drag = self.tree_drag.as_ref().filter(|d| d.active)?;
        Some(drag.plan.as_ref().is_none_or(Plan::refused))
    }

    /// The rows of the tree as the model reads them.
    fn drop_rows(&self, snapshot: &[Bookmark]) -> Vec<DropRow> {
        self.tree
            .iter()
            .enumerate()
            .map(|(i, row)| match row.kind {
                chrome::RowKind::Folder { expanded } => DropRow::Folder {
                    path: if row.depth == 0 && row.label == emuterra_session::hosts::BOOKMARKS {
                        None
                    } else {
                        self.folder_path_of_row(i)
                    },
                    depth: row.depth,
                    collapsed: !expanded,
                },
                chrome::RowKind::Session if snapshot.iter().any(|b| b.name == row.label) => {
                    DropRow::Bookmark {
                        name: row.label.clone(),
                        depth: row.depth,
                    }
                }
                _ => DropRow::Other,
            })
            .collect()
    }

    /// The model's answer for the pointer at `(x, y)`.
    fn tree_drag_plan_at(&self, x: f32, y: f32) -> Option<Plan> {
        let drag = self.tree_drag.as_ref()?;
        let hits = self.hits.as_ref()?;
        let row_of = |i: usize| {
            hits.tree_rows
                .iter()
                .find(|s| s.hit == chrome::Hit::TreeRow(i))
                .map(|s| s.band)
        };
        let (row, frac) = match hits.hit_test(x, y) {
            chrome::Hit::TreeRow(i) | chrome::Hit::TreeDot(i) | chrome::Hit::TreeTag(i, _) => {
                let band = row_of(i)?;
                (Some(i), ((y - band.y) / band.h.max(1.0)).clamp(0.0, 1.0))
            }
            // The empty space of the tree: below the rows, inside the sidebar.
            chrome::Hit::Nothing
                if self.side_tab == chrome::SideTab::Sessions
                    && self.over_sidebar((x, y))
                    && !hits.tree_rows.is_empty() =>
            {
                (None, 0.0)
            }
            _ => return None,
        };
        let rows = self.drop_rows(&drag.snapshot.0);
        Some(crate::tree_drag::plan_for_order(
            &rows,
            row,
            frac,
            std::slice::from_ref(&drag.dragged),
            &drag.snapshot,
            self.tree_sort == emuterra_session::tree_order::TreeSort::Manual,
        ))
    }

    /// The pointer moved: start the drag when it has travelled far enough, and
    /// keep the plan and the resting folder up to date. Whether the frame
    /// changes.
    pub(super) fn tree_drag_step(&mut self, x: f32, y: f32) -> bool {
        let scale = self.chrome.scale.max(1.0);
        let Some(drag) = self.tree_drag.as_mut() else {
            return false;
        };
        if !drag.active {
            let (dx, dy) = (x - drag.origin.0, y - drag.origin.1);
            if dx.hypot(dy) < crate::tree_drag::DRAG_THRESHOLD_PX * scale {
                return false;
            }
            // The drag starts: read the file now, once, so the plan can say
            // *not allowed* before the button comes up.
            let Some(store) = self.bookmark_store() else {
                self.tree_drag = None;
                return false;
            };
            let snapshot = match (store.load(), store.folders()) {
                (Ok(b), Ok(f)) => (b, f),
                _ => {
                    self.tree_drag = None;
                    return false;
                }
            };
            let movable = match &self.tree_drag.as_ref().expect("armed").dragged {
                Dragged::Bookmark(name) => snapshot.0.iter().any(|b| &b.name == name),
                Dragged::Folder(path) => {
                    let p = emuterra_session::bookmarks::normalise_folder(path);
                    snapshot
                        .1
                        .iter()
                        .map(|f| emuterra_session::bookmarks::normalise_folder(&f.path))
                        .chain(
                            snapshot
                                .0
                                .iter()
                                .filter_map(|b| b.group.as_deref())
                                .map(emuterra_session::bookmarks::normalise_folder),
                        )
                        .any(|g| g == p || g.starts_with(&format!("{p}/")))
                }
            };
            if !movable {
                // A host of the SSH config is not a record of the bookmark
                // file: there is nothing to move.
                self.tree_drag = None;
                self.note = tr!("tree-drag.not-movable");
                return true;
            }
            let drag = self.tree_drag.as_mut().expect("armed");
            drag.snapshot = snapshot;
            drag.active = true;
            // A drag does not open or close the folder it picked up.
            drag.toggle_on_release = None;
        }
        let plan = self.tree_drag_plan_at(x, y);
        if let Some(d) = self.tree_drag.as_mut() {
            d.pointer = (x, y);
        }
        let now = self.notice_clock.now_ms();
        let opens = plan
            .as_ref()
            .and_then(|p| p.opens)
            .and_then(|i| self.tree.get(i).map(|r| r.label.clone()));
        let drag = self.tree_drag.as_mut().expect("armed");
        drag.plan = plan;
        drag.rest = match (opens, drag.rest.take()) {
            (Some(label), Some((was, since))) if was == label => Some((was, since)),
            (Some(label), _) => Some((label, now)),
            (None, _) => None,
        };
        self.sync_pointer_shape();
        true
    }

    /// The tick of a drag: a folder the pointer rests on opens, and the tree
    /// scrolls when the pointer is at its edge. Whether the frame changes.
    pub(crate) fn tick_tree_drag(&mut self) -> bool {
        if !self.tree_drag_active() {
            return false;
        }
        let now = self.notice_clock.now_ms();
        let mut changed = false;
        let rest = self.tree_drag.as_ref().and_then(|d| d.rest.clone());
        if let Some((label, since)) = rest {
            if now.saturating_sub(since) >= crate::tree_drag::EXPAND_AFTER_MS {
                if self.is_collapsed(&label) {
                    self.toggle_folder(&label);
                }
                if let Some(d) = self.tree_drag.as_mut() {
                    d.rest = None;
                }
                changed = true;
            }
        }
        if let (Some((x, y)), Some(hits)) = (self.cursor, self.hits.as_ref()) {
            let pitch = self.chrome.tree_row_pitch.max(1.0);
            let inside = self.over_sidebar((x, y));
            let first = hits.tree_rows.first().map(|s| s.band);
            let last = hits.tree_rows.last().map(|s| s.band);
            let step = match (first, last) {
                (Some(f), _) if inside && y < f.y + pitch * 0.75 && self.tree_scroll > 0.0 => -1.0,
                (_, Some(l)) if inside && y > l.y + l.h - pitch * 0.75 => 1.0,
                _ => 0.0,
            };
            let ready = self.tree_drag.as_ref().is_some_and(|d| {
                now.saturating_sub(d.last_scroll_ms) >= crate::tree_drag::SCROLL_STEP_MS
            });
            if step != 0.0 && ready {
                let before = self.tree_scroll;
                self.tree_scroll += step * pitch;
                self.clamp_scroll();
                if let Some(d) = self.tree_drag.as_mut() {
                    d.last_scroll_ms = now;
                }
                changed |= self.tree_scroll != before;
            }
        }
        // The rows may have moved under a pointer that did not (a scroll, a
        // folder that opened), so the plan is read again from the frame's map.
        if let Some((x, y)) = self.cursor {
            let plan = self.tree_drag_plan_at(x, y);
            if let Some(d) = self.tree_drag.as_mut() {
                if d.plan != plan {
                    d.plan = plan;
                    changed = true;
                }
            }
        }
        changed
    }

    /// `Esc`: the drag is over and nothing was written. Whether one was running.
    pub(crate) fn cancel_tree_drag(&mut self) -> bool {
        let was = self.tree_drag_active();
        self.tree_drag = None;
        if was {
            self.sync_pointer_shape();
            self.request_redraw();
        }
        was
    }

    /// The button came up: drop what was dragged, or — when nothing was dragged
    /// and the press was on a folder — open or close it. Whether the window
    /// changed.
    pub(super) fn tree_drag_release(&mut self) -> bool {
        let Some(drag) = self.tree_drag.take() else {
            return false;
        };
        if !drag.active {
            return match drag.toggle_on_release {
                Some(label) => {
                    self.toggle_folder(&label);
                    true
                }
                None => false,
            };
        }
        self.sync_pointer_shape();
        let Some(plan) = drag.plan else {
            return true;
        };
        match &plan.verdict {
            Ok(true) => {}
            Ok(false) | Err(DropRefusal::OntoItself(_)) => return true,
            Err(why) => {
                self.note = refusal_text(why);
                return true;
            }
        }
        let Some(store) = self.bookmark_store() else {
            self.note = tr!("status.bookmarks-not-writable");
            return true;
        };
        match store.move_items(std::slice::from_ref(&drag.dragged), &plan.at) {
            Ok(_) => {
                let note = moved_text(&drag.dragged, &plan.at, &drag.snapshot.0);
                self.refresh_tree();
                if let Some(i) = self
                    .tree
                    .iter()
                    .position(|r| r.label == leaf_of(&drag.dragged))
                {
                    self.select_row(i);
                }
                self.note = note;
            }
            Err(e) => self.note = e.to_string(),
        }
        true
    }
}

/// The name a dragged thing has in the tree's rows.
fn leaf_of(dragged: &Dragged) -> String {
    match dragged {
        Dragged::Bookmark(n) => n.clone(),
        Dragged::Folder(p) => emuterra_session::bookmarks::folder_segments(p)
            .last()
            .copied()
            .unwrap_or_default()
            .to_string(),
    }
}

/// The status line after a move: *Moved X to Y*.
fn moved_text(dragged: &Dragged, at: &DropAt, snapshot: &[Bookmark]) -> String {
    let name = leaf_of(dragged);
    // Beside a bookmark: a bookmark says so; a folder went into that
    // bookmark's folder.
    let folder_of = |other: &str| -> Option<String> {
        snapshot
            .iter()
            .find(|b| b.name == other)
            .and_then(|b| b.group.as_deref())
            .map(emuterra_session::bookmarks::normalise_folder)
            .filter(|g| !g.is_empty())
    };
    match (dragged, at) {
        (Dragged::Bookmark(_), DropAt::Into(None)) => {
            tr!("status.host-moved-top", "name" => &name)
        }
        (Dragged::Bookmark(_), DropAt::Into(Some(f))) => {
            tr!("status.host-moved", "name" => &name, "folder" => f)
        }
        (Dragged::Bookmark(_), DropAt::Before(o) | DropAt::After(o)) => {
            tr!("tree-drag.moved-beside", "name" => &name, "other" => o)
        }
        (Dragged::Folder(_), DropAt::Into(Some(f))) => {
            tr!("tree-drag.folder-moved", "name" => &name, "folder" => f)
        }
        (Dragged::Folder(_), DropAt::Before(o) | DropAt::After(o)) => match folder_of(o) {
            Some(f) => tr!("tree-drag.folder-moved", "name" => &name, "folder" => &f),
            None => tr!("tree-drag.folder-moved-top", "name" => &name),
        },
        (Dragged::Folder(_), DropAt::Into(None)) => {
            tr!("tree-drag.folder-moved-top", "name" => &name)
        }
        (_, DropAt::BeforeFolder(o) | DropAt::AfterFolder(o)) => {
            let other = emuterra_session::bookmarks::folder_segments(o)
                .last()
                .copied()
                .unwrap_or_default()
                .to_string();
            tr!("tree-drag.moved-beside", "name" => &name, "other" => &other)
        }
    }
}

/// The sentence for a refused drop.
fn refusal_text(why: &DropRefusal) -> String {
    match why {
        DropRefusal::IntoItself { folder, .. } => {
            tr!("tree-drag.refused-into-itself", "name" => folder)
        }
        DropRefusal::NameTaken(path) => tr!("tree-drag.refused-taken", "name" => path),
        DropRefusal::NoSuchFolder(_) | DropRefusal::NoSuchBookmark(_) => {
            tr!("tree-drag.not-movable")
        }
        DropRefusal::Sorted => tr!("tree-drag.refused-sorted"),
        DropRefusal::NothingDragged | DropRefusal::OntoItself(_) => String::new(),
    }
}

/// Paints a drop's marks over the tree: the lit folder, the insertion line and
/// the ghost that follows the pointer.
pub(super) fn paint_marks(
    view: &TreeDragView<'_>,
    map: &chrome::HitMap,
    cfg: &chrome::ChromeConfig,
    font: &fontdue::Font,
    painted: &mut emuterra_termgpu::pipeline::Chrome,
) {
    use emuterra_termgpu::pipeline::{FaceId, Label, Rect};
    let band_of = |row: usize| {
        map.tree_rows
            .iter()
            .find(|s| s.hit == chrome::Hit::TreeRow(row))
            .map(|s| s.band)
    };
    if let Some(plan) = view.plan {
        let colour = if plan.refused() {
            cfg.danger
        } else {
            cfg.accent
        };
        let rim = 2.0 * cfg.scale;
        match plan.mark {
            DropMark::None => {}
            DropMark::Folder(i) => {
                if let Some(b) = band_of(i) {
                    painted.rects.push(
                        Rect::solid(b.x, b.y, b.w, b.h, [0.0; 4])
                            .rounded(cfg.corner_radius)
                            .bordered(rim, colour),
                    );
                }
            }
            DropMark::Line { row, below } => {
                if let Some(b) = band_of(row) {
                    let y = if below { b.y + b.h } else { b.y } - rim * 0.5;
                    painted.rects.push(Rect::solid(b.x, y, b.w, rim, colour));
                }
            }
            DropMark::Area => {
                if let Some(first) = map.tree_rows.first().map(|s| s.band) {
                    let last = map.tree_rows.last().map(|s| s.band).unwrap_or(first);
                    painted.rects.push(
                        Rect::solid(
                            first.x,
                            first.y,
                            first.w,
                            last.y + last.h - first.y,
                            [0.0; 4],
                        )
                        .rounded(cfg.corner_radius)
                        .bordered(rim, colour),
                    );
                }
            }
        }
    }
    // The ghost: the dragged name, in a small plate beside the pointer. A new
    // layer, so it is over the rows' own text.
    let m = chrome::Measurer::new(font, cfg.font_px);
    let pad = cfg.units(1.0);
    let text = m.ellipsize(view.label, 24.0 * m.px);
    let (w, h) = (m.width(&text) + 2.0 * pad, m.line_height() + pad);
    let (x, y) = (
        view.pointer.0 + 12.0 * cfg.scale,
        view.pointer.1 + 10.0 * cfg.scale,
    );
    painted.push_layer();
    painted.rects.push(
        Rect::solid(x, y, w, h, cfg.surface_3)
            .rounded(cfg.corner_radius)
            .bordered(crate::look::FormTokens::from(cfg).hairline, cfg.border),
    );
    painted.labels.push(Label {
        x: x + pad,
        y: y + (h - m.px) * 0.5,
        text,
        color: cfg.text_primary,
        face: FaceId::UI,
        px: m.px,
    });
}
