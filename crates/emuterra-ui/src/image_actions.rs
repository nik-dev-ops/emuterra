//! The design's image actions: click an image, press `Enter`, get four choices.
//!
//! ## Why a second menu and not four rows of the terminal's
//!
//! The terminal's own menu opens on **right click** and is about text. Reusing it
//! would mean a menu whose contents change with what is under the pointer, and a
//! right click on an image would silently lose Paste/Find/Split. Four items with
//! their own trigger is a smaller thing to get right, and it is what the plan
//! writes.
//!
//! ## What is here and what is not
//!
//! **Here:** which image is under a pixel, which items the menu has, what each
//! item does to the state, and the zoom factor — all as pure functions, because
//! a menu that cannot be tested without a window is a menu nobody opens.
//!
//! **Not here:** the file dialog for "Save as…" and the program picker for "Open
//! with…". What the app does instead is written down where it is decided — see
//! [`SaveRequest`] and [`OpenRequest`].

use emuterra_termgpu::image::ImageId;

use crate::images::ImageConfig;

/// The four items the design names, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageAction {
    /// `Save as…` — write the image to a file.
    SaveAs,
    /// `Open with…` — hand the file to another program.
    OpenWith,
    /// `Copy PNG` — the image's pixels onto the clipboard.
    CopyPng,
    /// `Zoom` — change how large it is drawn.
    Zoom,
}

/// One row of the image menu.
///
/// The row holds the **catalogue's key** and not the label: a `const` table
/// cannot hold a translation, so the key is the row's **identity** and
/// [`Item::label`] is the sentence the window draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    /// The **catalogue's key** of the row's label.
    pub key: &'static str,
    pub action: ImageAction,
}

impl Item {
    /// The row's label, in the language the window speaks.
    pub fn label(&self) -> String {
        emuterra_session::tr!(self.key)
    }
}

/// The menu's rows.
///
/// Not a function of the state, because a menu whose rows appear and disappear
/// with the selection is a menu that mis-clicks; `images.actions = "none"` is
/// the only thing that changes whether the menu exists at all, and that is
/// decided by [`menu_items`] returning nothing.
pub const ITEMS: [Item; 4] = [
    Item {
        key: "image-menu.save-as",
        action: ImageAction::SaveAs,
    },
    Item {
        key: "image-menu.open-with",
        action: ImageAction::OpenWith,
    },
    Item {
        key: "image-menu.copy-png",
        action: ImageAction::CopyPng,
    },
    Item {
        key: "image-menu.zoom",
        action: ImageAction::Zoom,
    },
];

/// The menu's rows, or nothing at all.
///
/// **Empty when `images.actions = "none"`**. A menu that is drawn but does
/// nothing is worse than no menu, so "none" has to remove the rows rather than
/// grey them.
pub fn menu_items(cfg: &ImageConfig) -> &'static [Item] {
    if cfg.actions {
        &ITEMS
    } else {
        &[]
    }
}

/// The **note** the status strip shows while the menu is not drawn.
///
/// The frame is the **catalogue's** (`image-menu.note`): an English frame
/// around Serbian names is a sentence in two languages, and a sentence a
/// person reads is one language. The names inside it are the rows' own.
pub fn note(items: &[Item]) -> String {
    if items.is_empty() {
        return emuterra_session::tr!("image-menu.off");
    }
    let names: Vec<String> = items.iter().map(|item| item.label()).collect();
    emuterra_session::tr!("image-menu.note", "names" => &names.join(", "))
}

/// An image's place on the grid, in **cells**, plus its pixel size.
///
/// The pixel size is here because two of the four actions need it and because
/// `ImageStore::source_size` is what answers it — a `Chrome` quad has no size of
/// its own once it has been placed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub id: ImageId,
    pub col: f32,
    pub row: f32,
    pub cols: f32,
    pub rows: f32,
    /// The image's own `(width, height)` in pixels, from `ImageStore::source_size`.
    pub px: (u32, u32),
}

/// Which image, if any, is under `(x, y)`.
///
/// `origin` is where the grid's cell (0, 0) sits in the window and `cell` is its
/// size in pixels — the same two numbers `Chrome` is laid out with, passed in
/// rather than recomputed here, because a second implementation of "where is the
/// grid" is how a click ends up on the wrong image.
///
/// **The last match wins.** Two images may overlap (a later placement draws over
/// an earlier one, which is what `render_chrome_damaged` does by painting in
/// order), so the one the user can *see* is the one drawn last, and that is the
/// one a click must reach. Iterating forwards and taking the last hit is that
/// rule; returning the first would make the top image unclickable wherever it
/// overlaps.
pub fn image_at(
    images: &[Placed],
    origin: (f32, f32),
    cell: (f32, f32),
    x: f32,
    y: f32,
) -> Option<ImageId> {
    let (cw, ch) = (cell.0.max(1.0), cell.1.max(1.0));
    let mut found = None;
    for im in images {
        let left = origin.0 + im.col * cw;
        let top = origin.1 + im.row * ch;
        let right = left + im.cols * cw;
        let bottom = top + im.rows * ch;
        if x >= left && x < right && y >= top && y < bottom {
            found = Some(im.id);
        }
    }
    found
}

/// The size, in **cells**, that shows the image at (roughly) one pixel per cell
/// and as wide as the grid allows.
///
/// The section says the item is called `Zoom` and stops. What **is** derivable is
/// the image's own pixel size against the grid's own column count, so the size is:
/// **as many columns as the image has pixels, capped at the grid's width**.
///
/// ## Why the aspect is taken from the image and not from the current quad
///
/// Multiplying a factor into the quad's existing `cols`/`rows`
/// would produce a square 1×1 image from a 10×5 one — a "Zoom" that changes the
/// shape of the picture. The aspect is now `height / width` from the **pixels**,
/// so a 10×5 image comes out twice as wide as it is tall no matter what the quad
/// happened to be.
///
/// The floor is one cell on each axis: an image scaled to zero columns is
/// invisible, and an invisible result is not a zoom. The ceiling is the grid's own
/// width, because a quad wider than the window is clipped at an arbitrary point
/// rather than at a cell boundary.
pub fn zoomed(im: &Placed, grid: (u16, u16)) -> (u32, u32) {
    let (pw, ph) = (im.px.0.max(1) as f64, im.px.1.max(1) as f64);
    let cols_cap = f64::from(grid.0.max(1));
    // One pixel per cell, capped at the grid's width.
    let cols = (pw.min(cols_cap)).round().max(1.0) as u32;
    let rows = (cols as f64 * ph / pw).round().max(1.0) as u32;
    (cols, rows)
}

/// What an action asks the **application** to do, because it cannot be done here.
///
/// Rather than invent a dialog dependency, the app turns them into one of these
/// and shows the **quick-connect row**, which is a text input the window already
/// has. That is a visible, working path prompt with no new crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Write the focused image to this path.
    SaveAs { id: ImageId, path: String },
    /// Hand this path to another program.
    OpenWith { id: ImageId, path: String },
    /// The image's pixels, RGBA8, onto the clipboard.
    CopyPng { id: ImageId },
    /// Redraw the image at a new size.
    Zoom { id: ImageId, cols: u32, rows: u32 },
}

/// Whether `Enter` opens the image menu.
///
/// That is worth a function of its own rather than a `Request`: a menu that opened
/// *and* activated `Save as…` would be destructive, and the difference is a single
/// `true`/`false` that a test can read.
pub fn enter_opens(focused: Option<ImageId>, cfg: &ImageConfig) -> bool {
    focused.is_some() && cfg.actions
}

/// The outcome of choosing one row of the menu.
///
/// Split from [`Request`] because `Zoom` needs the image and the grid and the
/// others do not, and a function that took everything would make the caller pass
/// values it does not have.
pub fn apply(
    action: ImageAction,
    id: ImageId,
    placed: &Placed,
    grid: (u16, u16),
    path: &str,
) -> Option<Request> {
    Some(match action {
        ImageAction::SaveAs => Request::SaveAs {
            id,
            path: path.to_string(),
        },
        ImageAction::OpenWith => Request::OpenWith {
            id,
            path: path.to_string(),
        },
        ImageAction::CopyPng => Request::CopyPng { id },
        ImageAction::Zoom => {
            let (cols, rows) = zoomed(placed, grid);
            Request::Zoom { id, cols, rows }
        }
    })
}

/// Whether a path is one this app should offer to save to.
///
/// **A directory is refused**, because writing an image over a directory fails
/// with an error the user cannot connect to their click, and an empty path is
/// refused because it is not a path at all. This is a pure predicate over a
/// string so the rule is one line and testable without a filesystem.
/// ## Both separators, on every platform
///
/// `std::path::MAIN_SEPARATOR` is `'/'` on Linux
/// and `'\\'` on Windows — so with it a path typed as `C:\tmp\` passes the check on the
/// machine the tests run on and fails on the one the users run on. A
/// check about **both** separators runs everywhere.
pub fn path_is_acceptable(path: &str) -> bool {
    let p = path.trim();
    !p.is_empty() && !p.ends_with('/') && !p.ends_with('\\')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A handle for a slot that does not exist.
    ///
    /// `ImageId::from_slot` is public (see its doc comment): the type's only
    /// invariant is "non-zero", and a fabricated one is **harmless** because
    /// `Renderer` filters every quad through `ImageStore::bind_group(..)` and a
    /// slot nobody filled draws nothing. A test that had to open a GPU device to
    /// make an identifier would be testing the driver, not this module.
    fn id(n: u32) -> ImageId {
        ImageId::from_slot(n).expect("a slot below u32::MAX")
    }

    #[test]
    fn the_menu_is_four_items_in_order() {
        let cfg = ImageConfig::from_settings(&emuterra_session::Settings::default());
        assert_eq!(menu_items(&cfg).len(), 4, "the menu has exactly four items");
        let labels: Vec<String> = menu_items(&cfg).iter().map(|i| i.label()).collect();
        assert_eq!(
            labels,
            vec!["Save as…", "Open with…", "Copy PNG", "Zoom"],
            "the order is fixed, not alphabetical"
        );
        let actions: Vec<ImageAction> = menu_items(&cfg).iter().map(|i| i.action).collect();
        assert_eq!(
            actions,
            vec![
                ImageAction::SaveAs,
                ImageAction::OpenWith,
                ImageAction::CopyPng,
                ImageAction::Zoom
            ]
        );
        // Every item is reachable by exactly one action and vice versa, so a row
        // cannot be added without a decision and an action cannot be unhandled.
        assert_eq!(ITEMS.len(), 4);
        for a in [
            ImageAction::SaveAs,
            ImageAction::OpenWith,
            ImageAction::CopyPng,
            ImageAction::Zoom,
        ] {
            assert_eq!(
                ITEMS.iter().filter(|i| i.action == a).count(),
                1,
                "{a:?} is on {count} rows",
                count = ITEMS.iter().filter(|i| i.action == a).count()
            );
        }
    }

    #[test]
    fn actions_none_removes_the_menu_rather_than_greying_it() {
        let mut cfg = ImageConfig::from_settings(&emuterra_session::Settings::default());
        assert!(cfg.actions, "the default is actions = click");
        cfg.actions = false;
        assert!(
            menu_items(&cfg).is_empty(),
            "actions = none drew rows that do nothing"
        );
        assert!(
            !enter_opens(Some(id(0)), &cfg),
            "`Enter` still opened the menu while actions = none"
        );
    }

    fn placed(slot: u32, col: f32, row: f32, cols: f32, rows: f32, w: u32, h: u32) -> Placed {
        Placed {
            id: id(slot),
            col,
            row,
            cols,
            rows,
            px: (w, h),
        }
    }

    #[test]
    fn a_click_lands_on_the_image_under_the_pointer() {
        let imgs = [placed(0, 2.0, 1.0, 8.0, 4.0, 100, 50)];
        // The grid starts at (0, 0) and a cell is 10 x 20 px in this test.
        let cell = (10.0, 20.0);
        let origin = (0.0, 0.0);
        // Cell (2, 1) is x 20..100, y 20..100.
        assert_eq!(image_at(&imgs, origin, cell, 50.0, 50.0), Some(id(0)));
        // One pixel left of it is the grid, not the image.
        assert_eq!(image_at(&imgs, origin, cell, 19.0, 50.0), None);
        assert_eq!(image_at(&imgs, origin, cell, 50.0, 19.0), None);
        // The bottom-right corner is **outside**: `x < right` and `y < bottom`,
        // so a quad's far edge belongs to whatever is next.
        assert_eq!(image_at(&imgs, origin, cell, 100.0, 50.0), None);
        assert_eq!(image_at(&imgs, origin, cell, 50.0, 100.0), None);
    }

    #[test]
    fn the_offset_of_the_grid_moves_what_is_under_the_pointer() {
        // A sidebar moves the terminal right. A hit test that ignored `origin`
        // would answer with the image the user can see **beside** where they
        // clicked, which is the bug the parameter exists to prevent.
        let imgs = [placed(0, 2.0, 1.0, 8.0, 4.0, 100, 50)];
        let cell = (10.0, 20.0);
        assert_eq!(
            image_at(&imgs, (200.0, 0.0), cell, 50.0, 50.0),
            None,
            "x=50 is left of a grid that starts at 200"
        );
        assert_eq!(
            image_at(&imgs, (200.0, 0.0), cell, 250.0, 50.0),
            Some(id(0))
        );
    }

    #[test]
    fn the_topmost_of_two_overlapping_images_is_the_one_that_is_clicked() {
        // `render_chrome_damaged` paints the images in order, so the last one is
        // the one the user sees. Returning the first hit would make it
        // unclickable wherever it overlaps.
        let imgs = [
            placed(0, 0.0, 0.0, 10.0, 5.0, 100, 50),
            placed(1, 5.0, 0.0, 10.0, 5.0, 100, 50),
        ];
        // x 50..100 is inside both.
        assert_eq!(
            image_at(&imgs, (0.0, 0.0), (10.0, 20.0), 75.0, 30.0),
            Some(id(1)),
            "the drawn-on-top image must be the clickable one"
        );
        // x 20 is inside only the first.
        assert_eq!(
            image_at(&imgs, (0.0, 0.0), (10.0, 20.0), 25.0, 30.0),
            Some(id(0))
        );
    }

    #[test]
    fn a_zero_sized_image_is_not_clickable_and_does_not_divide_by_zero() {
        // `Placed` can carry zeros from a caller that has not clamped yet, and a
        // zero-width quad must not swallow the whole grid.
        let imgs = [placed(0, 0.0, 0.0, 0.0, 0.0, 10, 10)];
        assert_eq!(image_at(&imgs, (0.0, 0.0), (10.0, 20.0), 5.0, 5.0), None);
        // And a zero cell size is clamped rather than producing a division by 0.
        assert_eq!(image_at(&imgs, (0.0, 0.0), (0.0, 0.0), 5.0, 5.0), None);
    }

    #[test]
    fn zoom_shows_the_image_at_one_pixel_per_cell_and_keeps_its_shape() {
        // 10x5 pixels is 10 columns and 5 rows, and the grid is wide enough.
        assert_eq!(
            zoomed(&placed(0, 0.0, 0.0, 1.0, 1.0, 10, 5), (80, 24)),
            (10, 5)
        );
        // The **aspect comes from the pixels**, so the quad it was drawn at does
        // not change the result. This is the assertion that caught the first
        // version, which multiplied a factor into the quad and turned a 10x5
        // image into an 8x8 one — a Zoom that changes the shape of the picture.
        assert_eq!(
            zoomed(&placed(0, 0.0, 0.0, 8.0, 8.0, 10, 5), (80, 24)),
            (10, 5),
            "a square quad must not square the image"
        );
        assert_eq!(
            zoomed(&placed(0, 0.0, 0.0, 1.0, 1.0, 1, 1), (80, 24)),
            (1, 1)
        );
    }

    #[test]
    fn zoom_stops_at_the_grid_width_and_keeps_the_aspect_when_it_does() {
        // 300x150 pixels on an 80-column grid: 80 columns, and the aspect makes
        // 40 rows rather than 80.
        assert_eq!(
            zoomed(&placed(0, 0.0, 0.0, 1.0, 1.0, 300, 150), (80, 24)),
            (80, 40)
        );
        // A wide, short image rounds down to one row rather than to zero.
        assert_eq!(
            zoomed(&placed(0, 0.0, 0.0, 1.0, 1.0, 400, 3), (80, 24)),
            (80, 1)
        );
    }

    #[test]
    fn a_zoom_is_never_zero_cells_and_never_wider_than_the_grid() {
        let grid = (1u16, 1u16);
        assert_eq!(
            zoomed(&placed(0, 0.0, 0.0, 2.0, 1.0, 100, 50), grid),
            (1, 1),
            "a one-column grid gives a one-column image"
        );
        // A degenerate grid (a minimised window reporting 0x0) still yields a
        // drawable size instead of dividing by zero.
        assert_eq!(
            zoomed(&placed(0, 0.0, 0.0, 1.0, 1.0, 10, 5), (0, 0)),
            (1, 1)
        );
        assert_eq!(
            zoomed(&placed(0, 0.0, 0.0, 1.0, 1.0, 0, 0), (80, 24)),
            (1, 1)
        );
    }

    #[test]
    fn each_item_produces_its_own_request() {
        let im = placed(0, 1.0, 2.0, 4.0, 2.0, 20, 10);
        assert_eq!(
            apply(ImageAction::SaveAs, id(0), &im, (80, 24), "/tmp/a.png"),
            Some(Request::SaveAs {
                id: id(0),
                path: "/tmp/a.png".into()
            })
        );
        assert_eq!(
            apply(ImageAction::OpenWith, id(0), &im, (80, 24), "/tmp/a.png"),
            Some(Request::OpenWith {
                id: id(0),
                path: "/tmp/a.png".into()
            })
        );
        assert_eq!(
            apply(ImageAction::CopyPng, id(0), &im, (80, 24), ""),
            Some(Request::CopyPng { id: id(0) })
        );
        // Zoom: a 20x10 pixel image is 20 columns and 10 rows on an 80-column grid.
        assert_eq!(
            apply(ImageAction::Zoom, id(0), &im, (80, 24), ""),
            Some(Request::Zoom {
                id: id(0),
                cols: 20,
                rows: 10
            })
        );
    }

    #[test]
    fn enter_opens_the_menu_and_never_activates_its_first_row() {
        // "Focus + Enter opens image actions". Running "Save as…" because the
        // user pressed Enter would be the worst reading of that sentence, and
        // this test exists because the temptation to make `Enter` mean "activate"
        // is exactly what turns a menu into a data-loss button.
        let cfg = ImageConfig::from_settings(&emuterra_session::Settings::default());
        assert!(
            enter_opens(Some(id(0)), &cfg),
            "a focused image plus Enter opens the menu"
        );
        assert!(
            !enter_opens(None, &cfg),
            "`Enter` with no image focused opens nothing"
        );
        // The type cannot produce a request from `Enter` at all: `apply` is the
        // only route to a `Request`, and it needs an `ImageAction`, which comes
        // from a row the user picked.
        assert_eq!(
            ITEMS.first().map(|i| i.action),
            Some(ImageAction::SaveAs),
            "the first row is Save as…, which is why Enter must not reach it"
        );
    }

    #[test]
    fn an_empty_or_directory_path_is_refused() {
        assert!(path_is_acceptable("/tmp/a.png"));
        assert!(
            path_is_acceptable("  /tmp/a.png  "),
            "surrounding space is trimmed"
        );
        assert!(!path_is_acceptable(""));
        assert!(!path_is_acceptable("   "));
        assert!(
            !path_is_acceptable("/tmp/"),
            "writing an image over a directory fails with an error the user cannot read"
        );
        // The separator check is written for **both** platforms rather than
        // `std::path::MAIN_SEPARATOR`, which is only `'/'` on Linux: a test
        // asserting a Windows path on Linux would pass here and fail there.
        assert!(!path_is_acceptable("C:\\tmp\\"));
        assert!(!path_is_acceptable("/tmp\\"));
    }
}
