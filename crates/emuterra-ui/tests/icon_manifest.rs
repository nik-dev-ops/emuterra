//! The icon set is a **manifest and a file per use**, and the toolbar draws it.
//!
//! ## What this test file is for
//!
//! Twelve of those squares in a row read as a rendering fault; the gallery's first
//! Windows capture holds **220 distinct colours** and the toolbar was still the worst
//! part of it.
//!
//! So the claim this file makes is structural, and it is checked against the **files**
//! rather than against a screenshot:
//!
//! 1. every toolbar label has a `use`, and every `use` names a file that exists — a new
//!    button cannot ship without an icon, which is how the rectangles became the default;
//! 2. every file **rasterises to something** at 16 and 32 px, which is the failure an SVG
//!    with a feature the rasteriser does not have produces, and it is invisible until
//!    somebody looks at the window;
//! 3. a tint is one of the six `icon_*` roles the themes actually define;
//! 4. the toolbar pushes **no plate at rest** and a **rounded** one on hover.

use emuterra_termgpu::image::ImageId;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    hit_map, layout, paint, Band, ChromeConfig, ChromeState, Hit, StatusStrip, TOOLBAR_ITEMS,
    TOOLBAR_RIGHT,
};
use emuterra_ui::icons::{icon_for_key, manifest, rasterize_bytes, svg_bytes, IconId};

const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

/// The window the gallery's capture was taken in, so "the toolbar band" means the same
/// rectangle here as in a screenshot at this size.
const WINDOW: (u32, u32) = (816, 639);

fn inter() -> fontdue::Font {
    emuterra_termgpu::atlas::load_font(INTER).expect("Inter loads")
}

fn chrome_config() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

/// Every toolbar button's label, in the order the hit map builds them.
fn toolbar_labels() -> Vec<emuterra_ui::chrome::ToolbarButton> {
    emuterra_ui::chrome::toolbar_buttons()
}

/// A window with a full toolbar, hovered on `hovered`, and every icon **drawn**.
///
/// ## Why the resolver is a fake
///
/// The painter's contract is "`IconId` in, a drawable quad out", and the honest test of
/// it needs **no GPU**: `ImageId::from_slot` hands out an identifier for a slot nobody
/// filled, which is exactly what a unit test can have. Uploading twenty textures to
/// rasterise twenty icons would test the driver, and it would be skipped on every
/// machine without one.
fn a_window(hovered: Option<Hit>, resolve: bool) -> (fontdue::Font, ChromeConfig, Chrome) {
    let font = inter();
    let cfg = chrome_config();
    let l = layout(WINDOW, &cfg);
    let toolbar = toolbar_labels();
    let state = a_state(&toolbar, hovered);
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    let painted = if resolve {
        let mut some = |_id: IconId, _px: u32| ImageId::from_slot(0);
        paint(&font, &mut some, &l, &cfg, &state, &map)
    } else {
        let mut none = emuterra_ui::icons::no_icons();
        paint(&font, &mut none, &l, &cfg, &state, &map)
    };
    (font, cfg, painted)
}

fn a_state(
    toolbar: &[emuterra_ui::chrome::ToolbarButton],
    hovered: Option<Hit>,
) -> ChromeState<'_> {
    ChromeState {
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
        menu: &[],
        toolbar,
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        hovered,
        pressed: None,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// The hit map's toolbar buttons, by hit.
///
/// `HitMap::toolbar` and not `spots()`: `spots()` yields the **hits** and throws the
/// geometry away, and the geometry is the half these assertions are about.
fn toolbar_buttons(map: &emuterra_ui::chrome::HitMap) -> Vec<(Hit, Band)> {
    map.toolbar
        .iter()
        .filter(|s| matches!(s.hit, Hit::ToolbarButton(_)))
        .map(|s| (s.hit, s.band))
        .collect()
}

/// Whether a rectangle is the toolbar's **group rule** — the one rectangle the resting
/// toolbar draws that is not a plate.
///
/// ## Why the test cannot say "narrow"
///
/// A plate is a **surface** a control sits on, and no plate can be one pixel wide: the
/// narrowest toolbar button is the icon's edge plus two gaps. That made a width test
/// *almost* the right exemption, and it is the wrong one to write down — a groove, a caret
/// or a future one-pixel line of another kind inside a button's band would pass it, and the
/// criterion is about what the toolbar draws at rest, not about how wide it is.
///
/// So the exemption is the rule's **definition**, all three facts at once: the theme's
/// `border`, a one-pixel stroke, and the middle of the boundary between two **neighbouring**
/// spots whose groups differ. Anything else inside a band is still a plate.
fn is_group_rule(
    rect: &emuterra_termgpu::pipeline::Rect,
    cfg: &ChromeConfig,
    map: &emuterra_ui::chrome::HitMap,
) -> bool {
    if rect.color != cfg.border || (rect.w - 1.0).abs() > 0.01 {
        return false;
    }
    let centre = rect.x + rect.w * 0.5;
    let group = |spot: &emuterra_ui::chrome::Spot| match spot.hit {
        Hit::ToolbarButton(i) => TOOLBAR_ITEMS
            .iter()
            .chain(TOOLBAR_RIGHT.iter())
            .nth(i)
            .and_then(|label| emuterra_ui::chrome::toolbar_row(label))
            .map(|row| row.2),
        _ => None,
    };
    map.toolbar.windows(2).any(|pair| {
        let (left, right) = (pair[0].band, pair[1].band);
        let neighbours = (right.x - (left.x + left.w)).abs() <= 0.5;
        let boundary = (centre - (left.x + left.w)).abs() < 0.01;
        group(&pair[0])
            .zip(group(&pair[1]))
            .is_some_and(|(left_group, right_group)| {
                neighbours && boundary && left_group != right_group
            })
    })
}

/// Whether the rectangle at `(x, y)` `w`×`h` lies **inside** `band`.
///
/// ## Containment, and why not overlap
///
/// Asking whether two rectangles **overlap** would fail on the
/// window's own 816x639 background rect - which does overlap every button band, is drawn
/// before any of them, and is not a plate anybody chose.
///
/// "No rect inside any toolbar button band" is about a plate **belonging to** a button:
/// a button-sized rect drawn within that button's own band. A band fill *contains* its
/// buttons and is not contained by one, so containment is the right relation and
/// overlap is the wrong one - and the wrong one fails on the correct code.
///
/// The `EPS` is a half pixel because `spot.band` carries a half-gap either side and the
/// painter insets it by `TOOL_GAP / 2`; without slack a plate would test as outside by
/// exactly the gap it was inset by.
fn inside(x: f32, y: f32, w: f32, h: f32, band: &Band) -> bool {
    const EPS: f32 = 0.5;
    x >= band.x - EPS
        && y >= band.y - EPS
        && x + w <= band.x + band.w + EPS
        && y + h <= band.y + band.h + EPS
}

/// The pixels of `img`, four bytes at a time.
///
/// `as_chunks::<4>()` and not `chunks_exact(4)`: the latter yields `&[u8]`, so every
/// `p[3]` in the assertions below is an **index** into a slice and a reader has to
/// count bytes to know what it is. The array form is `[u8; 4]`, which **is** a pixel
/// - and these tests are about pixels.
fn pixels(img: &emuterra_termgpu::image::DecodedImage) -> &[[u8; 4]] {
    img.rgba.as_chunks::<4>().0
}

/// The uses the rest of the window will ask for. **Not** used by the toolbar, which is
/// why this list is written out here rather than derived from the manifest: a manifest
/// that grew a use nobody draws would make this test pass for the wrong reason.
const WINDOW_USES: [&str; 12] = [
    "folder",
    "folder_open",
    "host",
    "local",
    "home",
    "close",
    "add",
    "search",
    "sessions",
    "tools",
    "macros",
    "sftp",
];

/// **The rectangle-drawing API is gone — and this is the check that can tell a
/// deleted declaration from a comment about one.**
///
/// ## Why the obvious grep is not this test
///
/// A `grep -rn 'draw_mark\|Mark::' crates --include=*.rs` for zero matches would
/// also count comments that say what was deleted and why:
///
/// ```text
/// crates/emuterra-ui/src/chrome.rs:2026:  /// and `power_red()` - a hard-coded 0.85/0.25/0.20 ... is **gone**
/// ```
///
/// Deleting such sentences to make a grep read zero would trade the record for the
/// appearance. So the grep is not the criterion; **the declarations are**. This test reads the two sources and fails
/// the criterion; **the declarations are**. This test reads the two sources and fails
/// on a declaration, which is the thing that would make a button draw bars again.
#[test]
fn the_rectangle_drawing_api_is_declared_nowhere() {
    let source = include_str!("../src/icons.rs");
    let chrome = include_str!("../src/chrome/icons.rs");
    for (what, needle) in [
        ("the `Mark` enum", "pub enum Mark"),
        ("the `SegmentMark` enum", "pub enum SegmentMark"),
        ("`draw_mark`", "pub fn draw_mark"),
        ("`draw_segment_mark`", "pub fn draw_segment_mark"),
        ("`mark_for`", "pub fn mark_for"),
        ("`power_red`", "pub fn power_red"),
    ] {
        assert!(
            !source.contains(needle),
            "emuterra-ui/src/icons.rs still declares {what} (`{needle}`). The rectangle \
             module is meant to be deleted, not renamed."
        );
        assert!(
            !chrome.contains(needle),
            "emuterra-ui/src/chrome.rs still declares {what} (`{needle}`)."
        );
    }
    // And the bar tables went with it: a mark was rows of 1-2 px bars on a 16x16 grid,
    // so a `16.0` divisor is the shape of the old code.
    assert!(
        !source.contains("edge / 16.0"),
        "emuterra-ui/src/icons.rs still scales by `edge / 16.0`, which is the 16x16 grid \
         the marks were drawn on"
    );
}

#[test]
fn every_toolbar_label_has_an_icon_in_the_manifest() {
    // The defect this replaces: thirteen buttons, and `mark_for` answered `Box` for
    // anything it had not heard of. A label with no icon is now a named gap — the test
    // says which, and the fix is one line in `icon_for_label` and one in `MANIFEST.toml`.
    let mut missing: Vec<&str> = Vec::new();
    for key in TOOLBAR_ITEMS.iter().chain(TOOLBAR_RIGHT.iter()) {
        match icon_for_key(key) {
            Some(id) => assert!(
                manifest().get(id).is_some(),
                "the toolbar button {key:?} maps to {id:?}, which MANIFEST.toml has no \
                 entry for — the icon would be a gap in the window"
            ),
            None => missing.push(key),
        }
    }
    assert!(
        missing.is_empty(),
        "{missing:?} are toolbar buttons with no icon. Add a `use` to \
         assets/icons/MANIFEST.toml and an arm to `icon_for_label`; a button with no \
         icon is exactly the rectangle that was deleted."
    );
    assert_eq!(
        toolbar_labels().len(),
        TOOLBAR_ITEMS.len() + TOOLBAR_RIGHT.len(),
        "every button must be checked; a shorter list is a button that was not walked"
    );
}

#[test]
fn every_tree_row_tab_and_side_tab_use_has_an_entry() {
    let missing: Vec<&str> = WINDOW_USES
        .iter()
        .copied()
        .filter(|u| manifest().get(IconId(u)).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "{missing:?} are uses the tree rows, tabs and side tabs ask for and MANIFEST.toml \
         does not have. The window would draw a hole where an icon should be."
    );
}

#[test]
fn every_manifest_entry_names_a_file_that_exists() {
    let mut checked = 0;
    for id in manifest().uses() {
        let entry = manifest()
            .get(id)
            .unwrap_or_else(|| panic!("{id:?} is yielded by `uses()` but `get` does not find it"));
        let bytes = svg_bytes(entry.file).unwrap_or_else(|| {
            panic!(
                "{id:?} names `{}`, which is not embedded. Every SVG in assets/icons/ has \
                 an `include_bytes!` arm in `emuterra_ui::icons::svg_bytes`; a manifest \
                 entry with no file is an icon that cannot be drawn.",
                entry.file
            )
        });
        assert!(
            bytes.starts_with(b"<svg"),
            "{id:?} names `{}`, whose bytes do not start with `<svg` — the download is not \
             an SVG",
            entry.file
        );
        checked += 1;
    }
    assert!(
        checked >= 21,
        "the manifest has {checked} uses; at least 21 are expected"
    );
}

/// **Only the status icons carry a colour**.
///
/// The unified design system says: "Monochrome by default: `fg-muted`; `fg` on hover;
/// `accent` only for the active/selected item and inside a primary button. **Colour only for
/// status**: `ok` (connected), `warn`, `danger`. Remove every decorative tint (AI purple,
/// Settings-nav blue, coloured rail)."
///
/// The window's icons are **tinted in the manifest** (the tint is baked into
/// the rasterised image), so the rule the manifest can hold is the one that
/// matters: an icon that is not a **status** is the neutral grey.
///
/// The **status** icons are the badges (a saved password, a password only, a
/// legacy host, a tunnel, an insecure host, a config problem), the warning
/// and the delete — and the **selected** rows, whose icons wear the selected
/// label's own colour.
///
/// ## The two rows that are told apart by colour
///
/// A **folder** and a **host** are the one pair in the tree that a person has to tell apart
/// at a glance, and three grey outline pictures in one column made that a reading task.
/// `folder` and `folder_open` wear `icon-amber` and `host` wears `icon-blue` — the theme's
/// own roles, both of which reach 3:1 on every fill a tree row is drawn on in all six themes
/// (`tests/tree_icons.rs::the_tree_icons_reach_3_to_1_on_every_fill_a_tree_row_is_drawn_on`).
#[test]
fn only_the_status_icons_carry_a_colour() {
    use emuterra_session::themes::Role;
    let status_prefix = "badge_";
    let status_uses = [
        "warning",
        "files_delete",
        "folder_selected",
        "entry_file_selected",
        "entry_symlink_selected",
    ];
    let kind_uses = [
        ("folder", Role::IconAmber),
        ("folder_open", Role::IconAmber),
        ("host", Role::IconBlue),
    ];
    for id in manifest().uses() {
        let entry = manifest().get(id).expect("in the manifest");
        let Some(role) = entry.tint else {
            // The **app** icon carries the vendor's palette for the operating
            // system's own surfaces.
            continue;
        };
        if status_uses.contains(&id.0) || id.0.starts_with(status_prefix) {
            continue;
        }
        if let Some((_, wanted)) = kind_uses.iter().find(|(use_name, _)| *use_name == id.0) {
            assert_eq!(role, *wanted, "{id:?} wears the wrong colour");
            continue;
        }
        // The **danger** copy of the delete icon: the button wears the grey
        // one at rest and the danger one under the pointer.
        if id.0.ends_with("_danger") {
            continue;
        }
        assert_eq!(
            role,
            emuterra_session::themes::Role::IconGrey,
            "{id:?} wears a colour of its own — the design system says colour is for status"
        );
    }
}

#[test]
fn every_tint_names_an_icon_role_the_themes_have() {
    let six = [
        emuterra_session::themes::Role::IconBlue,
        emuterra_session::themes::Role::IconGreen,
        emuterra_session::themes::Role::IconAmber,
        emuterra_session::themes::Role::IconRed,
        emuterra_session::themes::Role::IconViolet,
        emuterra_session::themes::Role::IconGrey,
        // The selected Files row's icons (`*_selected`): the selected label's role.
        emuterra_session::themes::Role::TextOnAccent,
    ];
    let (mut tinted, mut untinted) = (0usize, 0usize);
    for id in manifest().uses() {
        let entry = manifest().get(id).expect("in the manifest");
        match entry.tint {
            Some(role) => {
                assert!(
                    six.contains(&role),
                    "{id:?} is tinted {role:?}, which is not one of the six icon roles. \
                     A tint nobody has a colour for is an icon drawn in no colour."
                );
                tinted += 1;
            }
            // A Color icon carries its own palette.
            None => untinted += 1,
        }
    }
    assert!(
        tinted > 0 && untinted > 0,
        "expected both tinted Filled icons and untinted Color ones, got {tinted} and \
         {untinted}. If one style disappeared entirely the manifest's rule changed, and \
         this test should be rewritten rather than deleted."
    );
}

#[test]
fn every_icon_rasterises_to_a_non_empty_image_at_16_and_32_px() {
    // **The failure this catches is silent.** `resvg` parses an SVG with a feature it
    // does not implement, renders nothing, and returns `Ok`. The window then draws a
    // transparent square where an icon should be, which looks like a layout bug. Ten per
    // cent of the pixels having alpha is the floor: a 20 px icon is thin strokes on a
    // 20 px grid, and even the sparsest of these is well past it.
    // 16, 20 and 24 logical px at 100%, 150% and 200% device scale.
    for px in [16u32, 20, 24, 30, 32, 36, 40, 48] {
        for id in manifest().uses() {
            let file = manifest().get(id).expect("in the manifest").file;
            let img = rasterize_bytes(svg_bytes(file).expect("embedded"), px, None)
                .unwrap_or_else(|e| panic!("{id:?} at {px} px did not rasterise: {e}"));
            assert_eq!(img.width, px, "{id:?} at {px} px is not {px} wide");
            assert_eq!(img.height, px, "{id:?} at {px} px is not {px} tall");
            assert_eq!(
                img.rgba.len(),
                (px * px * 4) as usize,
                "{id:?} at {px} px has {} bytes, which is not RGBA8 rows-top-to-bottom",
                img.rgba.len()
            );
            let opaque = pixels(&img).iter().filter(|p| p[3] > 0).count();
            let total = (px * px) as usize;
            assert!(
                opaque * 10 >= total,
                "{id:?} at {px} px rasterised {opaque} of {total} pixels with any alpha \
                 ({:.1}%), below the 10% floor — an SVG feature `resvg` does not render \
                 draws as nothing, and nothing else in the tree would say so",
                opaque as f64 * 100.0 / total as f64
            );
        }
    }
}

#[test]
fn every_toolbar_icon_has_a_localized_description() {
    for key in emuterra_ui::chrome::toolbar_keys() {
        let description = emuterra_ui::chrome::toolbar_tooltip(key)
            .unwrap_or_else(|| panic!("{key} has no translated tooltip description"));
        assert!(
            description.chars().count() > 8,
            "{key} needs an action description, not a repeated short label"
        );
    }
    assert!(emuterra_ui::chrome::toolbar_tooltip("toolbar.unknown").is_none());
}

#[test]
fn a_tinted_icon_has_one_colour_and_varying_alpha() {
    // Tinting happens **in the rasteriser**, on straight-alpha bytes, so a tinted icon
    // carries the tint's RGB and the SVG's own alpha. A bug that kept the vendor's
    // near-black (`#212121`) would be invisible against `sunken` and is exactly what the
    // six roles exist to prevent.
    let tint: [u8; 4] = [0x4f, 0xa3, 0xf7, 0xff];
    let file = manifest()
        .get(IconId("servers"))
        .expect("servers is a use")
        .file;
    let img = rasterize_bytes(svg_bytes(file).expect("embedded"), 32, Some(tint))
        .unwrap_or_else(|e| panic!("a tinted icon did not rasterise: {e}"));
    let mut alphas: Vec<u8> = Vec::new();
    let mut wrong = 0;
    for p in pixels(&img) {
        if p[3] == 0 {
            continue;
        }
        if p[..3] != tint[..3] {
            wrong += 1;
        }
        if alphas.last() != Some(&p[3]) {
            alphas.push(p[3]);
        }
    }
    assert_eq!(
        wrong, 0,
        "{wrong} pixels carry a colour that is not the tint {tint:?}. Either the tint is \
         not applied or the SVG's own colour is leaking through it."
    );
    assert!(
        alphas.len() > 8,
        "the tinted icon has {} distinct alpha values; an icon with almost none is a \
         silhouette with no anti-aliasing, which is what a hard-edged renderer gives",
        alphas.len()
    );

    // And the untinted one keeps the vendor's own palette, which is the whole reason the
    // Color icons are not tinted. The **use** is `sessions`; `star` is the file name, and
    // the difference between asking for a meaning and asking for a file is the whole point
    // of having a manifest.
    let file = manifest()
        .get(IconId("sessions"))
        .expect("sessions is a use")
        .file;
    let plain = rasterize_bytes(svg_bytes(file).expect("embedded"), 32, None)
        .expect("a Color icon rasterises");
    let mut colours = std::collections::BTreeSet::new();
    for p in pixels(&plain) {
        if p[3] > 0 {
            colours.insert([p[0], p[1], p[2]]);
        }
    }
    assert!(
        colours.len() > 1,
        "`sessions` is a Color icon and rendered {} colour(s); it carries its own \
         palette, which is the property that makes it not a tint target",
        colours.len()
    );
}

#[test]
fn a_broken_svg_draws_a_placeholder_and_does_not_panic() {
    // **Never a panic, never an empty hole.** This is the rasteriser half and the
    // placeholder half together.
    let err = rasterize_bytes(b"<svg", 32, None)
        .expect_err("a truncated SVG must be refused, not rasterised")
        .to_string();
    assert!(
        !err.is_empty(),
        "the refusal carries no reason, and every refusal must say why"
    );

    // An empty document and a valid-but-blank one are two more shapes of the same
    // failure, and both must be refusals rather than a transparent square.
    let empty = rasterize_bytes(b"", 16, None)
        .expect_err("no bytes must be refused")
        .to_string();
    assert!(!empty.is_empty(), "the refusal carries no reason: {empty}");
    let blank = rasterize_bytes(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", 16, None)
        .expect_err("an SVG with no shapes must be refused, not rasterised to nothing")
        .to_string();
    assert!(
        !blank.is_empty(),
        "an icon that rendered nothing must say so; `Ok` with an all-transparent image is \
         the failure this whole test exists for"
    );

    // And a zero-size request is refused rather than dividing by zero.
    let file = manifest().get(IconId("help")).expect("help is a use").file;
    assert!(
        rasterize_bytes(svg_bytes(file).expect("embedded"), 0, None).is_err(),
        "a 0 px icon was accepted; the scale would be a division by zero"
    );

    // The **painter** half: a resolver with nothing draws the label's initial instead,
    // once per button, so a missing icon is a letter on a plate and not a hole.
    let (font, cfg, with_icons) = a_window(None, true);
    let l = layout(WINDOW, &cfg);
    let toolbar = toolbar_labels();
    let state = a_state(&toolbar, None);
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    let mut nothing = emuterra_ui::icons::no_icons();
    let blank_paint = paint(&font, &mut nothing, &l, &cfg, &state, &map);
    assert_eq!(
        blank_paint.icons.len(),
        0,
        "the painter pushed {} icon quads with a resolver that has no icons",
        blank_paint.icons.len()
    );
    assert!(
        blank_paint.labels.len() > with_icons.labels.len(),
        "with every icon missing there should be a placeholder glyph per button, and \
         there were {} labels against {} with icons",
        blank_paint.labels.len(),
        with_icons.labels.len()
    );
}

#[test]
fn the_toolbar_pushes_no_plate_at_rest() {
    // The criterion, asserted on the painter's **arguments** so it needs no GPU: with
    // nothing hovered and nothing pressed, no rectangle may land inside any toolbar
    // button's band. `Rest` carries no fill in `look::surface_for`, so the plate helper
    // returns before pushing — this is the test that says so.
    //
    // **The group separators are the one rectangle the resting toolbar draws**: a 1 px
    // stroke in `cfg.border` at the seam between two groups. The seam is the boundary of
    // two spots, which is inside each of their half-gap margins — so a walk that treats a
    // spot as a button sees it. It is excluded by what it **is** ([`is_group_rule`]) and
    // not by being narrow, because nothing else in a button's band is one pixel wide today
    // and a width test would wave the next 1 px groove through.
    let (font, cfg, painted) = a_window(None, true);
    let l = layout(WINDOW, &cfg);
    let toolbar = toolbar_labels();
    let state = a_state(&toolbar, None);
    let map = hit_map(&font, &l, &cfg, &state, 0.0);

    let buttons = toolbar_buttons(&map);
    assert_eq!(
        buttons.len(),
        TOOLBAR_ITEMS.len() + TOOLBAR_RIGHT.len(),
        "the map produced {} toolbar buttons, so the walk below is not covering the row",
        buttons.len()
    );
    for (_, band) in &buttons {
        for r in &painted.rects {
            if is_group_rule(r, &cfg, &map) || !inside(r.x, r.y, r.w, r.h, band) {
                continue;
            }
            panic!(
                "at rest a toolbar button's band ({:.1},{:.1} {:.1}x{:.1}) has a plate on \
                 it: a {}x{} rect at ({:.1}, {:.1}). The old toolbar pushed a solid 26x26 \
         saturated square per button — that is the twelve squares that were \
         deleted.",
                band.x, band.y, band.w, band.h, r.w, r.h, r.x, r.y
            );
        }
    }
}

#[test]
fn a_hovered_toolbar_button_gets_a_rounded_plate() {
    // The other half of the same pair: a toolbar that never changes looks like a picture
    // of a toolbar. Hover pushes **one** rounded plate in `surface_3`, and
    // `corner_radius > 0` is checked separately from the fill because a square plate is
    // the shape the rectangles had.
    let toolbar = toolbar_labels();
    // The **first button a person can press**, found through the window's own action
    // table rather than by index.
    //
    // `Hit::ToolbarButton(2)` was written first and it found `Tools`, whose action is
    // `NotBuilt`: a disabled control is drawn `Disabled`, and `Disabled` carries **no
    // fill** — so the plate count was 0 and the test failed on correct code. A hover is a
    // thing that happens to a working button. Skips the first two: *Session* is a group
    // of its own (*Servers* left), so its band touches the group's seam rule and would
    // count it as a second rectangle. The third, *View*, is inside its group.
    let hit = (2..toolbar.len())
        .map(Hit::ToolbarButton)
        .find(|h| emuterra_ui::look::is_enabled(h, &toolbar, &[]))
        .expect("at least one toolbar button is built");
    let (font, cfg, painted) = a_window(Some(hit), true);
    let l = layout(WINDOW, &cfg);
    let state = a_state(&toolbar, Some(hit));
    let map = hit_map(&font, &l, &cfg, &state, 0.0);

    let band = toolbar_buttons(&map)
        .into_iter()
        .find(|(h, _)| *h == hit)
        .map(|(_, b)| b)
        .unwrap_or_else(|| panic!("{hit:?} is not in the toolbar map"));
    let plates: Vec<_> = painted
        .rects
        .iter()
        .filter(|r| inside(r.x, r.y, r.w, r.h, &band))
        .collect();
    assert_eq!(
        plates.len(),
        1,
        "a hovered toolbar button pushed {} rectangles on its own band; a hover plate is \
         one shape, and several is what makes a chrome look noisy",
        plates.len()
    );
    let plate = plates[0];
    assert!(
        plate.radius > 0.0,
        "the hover plate has radius {}, which is the square the rectangle marks used",
        plate.radius
    );
    assert_eq!(
        plate.color, cfg.surface_3,
        "the hover plate is not `surface_3`. A plate in the colour of the band it sits on \
         is not a hover — it is a rectangle drawn in the background's colour."
    );

    // And the icon is still there: a button that lights up and shows nothing is a
    // different defect.
    let in_band = painted
        .icons
        .iter()
        .filter(|q| inside(q.x, q.y, q.w, q.h, &band))
        .count();
    assert_eq!(
        in_band, 1,
        "a hovered toolbar button has {in_band} icon quads in its band; a button with a \
         plate and no icon is a blank rounded square"
    );
}

#[test]
fn an_unknown_label_gets_no_icon_rather_than_a_wrong_one() {
    // The counterpart of the old `mark_for`'s `_ => Mark::Box`: an unknown label has no
    // icon, the painter draws the label's initial on a neutral plate, and the test says
    // so here. A *wrong* icon is worse than a placeholder — it says the wrong thing.
    assert_eq!(icon_for_key("toolbar.sessions-and-servers"), None);
    assert_eq!(icon_for_key(""), None);
    // The key is the button's **identity**, so it is exact: a padded or a
    // differently-cased key is a key nobody has.
    assert_eq!(icon_for_key("  toolbar.exit  "), None);
    assert_eq!(icon_for_key("multiExec"), None);
    // A key with no icon is drawn as the label's initial on a plate, and the
    // window never asks.
    assert_eq!(icon_for_key("x-server"), None);
}

#[test]
fn no_two_toolbar_buttons_share_an_icon() {
    // The defect the old marks had, in its new form: thirteen buttons drawing the same
    // picture is a rendering fault, not a design. `session`, `host` and `local` *do*
    // share a file on purpose and are not toolbar labels, so this walk is over the
    // toolbar only.
    let mut seen: Vec<(String, IconId)> = Vec::new();
    for button in toolbar_labels() {
        let id = icon_for_key(button.key).unwrap_or_else(|| panic!("{} has no icon", button.key));
        assert!(
            !seen.iter().any(|(_, i)| *i == id),
            "{} draws {id:?}, which another toolbar button already draws",
            button.key
        );
        seen.push((button.key.to_string(), id));
    }
    assert_eq!(
        seen.len(),
        TOOLBAR_ITEMS.len() + TOOLBAR_RIGHT.len(),
        "every button must be checked; a shorter list is a button that was not walked"
    );
}
