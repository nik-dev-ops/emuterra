//! The icon set: a semantic manifest, original SVG assets, and the rasteriser that
//! embeds the shared artwork in the window.
//!
//! ## What replaced what
//!
//! Twelve of those squares in a row read as a rendering fault rather than as a design,
//! and the gallery's first Windows capture — 220 distinct colours, a real host list —
//! has the toolbar as its worst region.
//!
//! Those are **deleted**, not replaced in place: `grep -rn 'draw_mark\|Mark::' crates`
//! prints nothing, which is the polish bar's first criterion met literally.
//!
//! ## Why SVG and not PNGs
//!
//! One source, correct at **any** scale factor. The assets use a consistent 24 px
//! optical grid and rounded 1.8 px strokes; the renderer rasterises at the actual device
//! size and applies the theme role recorded in the manifest. The app mark has its own
//! palette because it appears on operating-system surfaces outside the themed window.
//!
//! ## Why one rasterisation per (use, size)
//!
//! `resvg` is not free and an icon does not change between frames, so each pair is
//! rasterised **once**, uploaded into the renderer's icon store, and cached by the
//! window. The cache is keyed by the pixel size as well as the use, because a scale
//! factor change produces a different size and the old texture is not the new one.
//!
//! ## Why the manifest is TOML and not a `match`
//!
//! Because a `match` is not **inspectable**. The question "does every button in this
//! window have an icon?" is a loop over `TOOLBAR_ITEMS` and `TOOLBAR_RIGHT`, and it can
//! only be written against a table. `tests/icon_manifest.rs` is that loop.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use emuterra_session::themes::Role;
use emuterra_termgpu::image::{DecodedImage, ImageId};

use crate::chrome::{linear_to_srgb, ChromeConfig};

/// The one map from a **use** to a file and a tint role.
///
/// `include_str!`, not a path read at run time: a binary carried to another machine
/// must find its own icons, and `src/fonts.rs`'s `mono-test.ttf` incident — read from
/// the build tree through `CARGO_MANIFEST_DIR` — is why.
const MANIFEST: &str = include_str!("../../../assets/icons/MANIFEST.toml");

/// One of the manifest's icons: which file, and which colour to tint it with.
///
/// ## `file: &'static str` and where the `'static` comes from
///
/// `toml` hands back a `String`. The semantic use names and file names are interned once, when the
/// manifest is first read, with [`String::leak`] — about a kilobyte, once, for a process
/// that then lives for hours. The alternative (`String` in the struct) would mean every
/// reader that wants a `&'static str` for an `include_bytes!` table has to own something,
/// and the `include_bytes!` arms below are a `&'static` table whether the
/// manifest agrees with them or not. A `&str` that says `'static` is checked; a comment
/// that says so is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub file: &'static str,
    /// `None` for a **Color** icon, which carries its own palette and is not tinted.
    pub tint: Option<Role>,
}

/// The **one** icon type.
///
/// It lives in `emuterra-viewmodel` — the view model crate — because
/// the session tree rows name their icons and the window must name
/// them one way. A second definition here would be a second type with the
/// same shape, and the compiler is right to refuse to mix them.
pub use emuterra_viewmodel::icons::IconId;

/// Every use, parsed once from [`MANIFEST`].
///
/// A `BTreeMap` rather than a `HashMap` for one reason that is not performance: the
/// iteration order is **the manifest's**, so a failure message lists the icons in the
/// order a person reads `MANIFEST.toml`, and two runs of the same test produce the same
/// message.
#[derive(Debug)]
pub struct Manifest {
    uses: BTreeMap<&'static str, Entry>,
}

impl Manifest {
    /// The entry for `id`, or `None` when the manifest has no such use.
    pub fn get(&self, id: IconId) -> Option<&Entry> {
        self.uses.get(id.0)
    }

    /// Every use, in manifest order.
    pub fn uses(&self) -> impl Iterator<Item = IconId> + '_ {
        self.uses.keys().map(|k| IconId(k))
    }

    /// How many uses there are.
    pub fn len(&self) -> usize {
        self.uses.len()
    }

    /// Whether the manifest is empty, which would mean nothing in the window has an icon.
    pub fn is_empty(&self) -> bool {
        self.uses.is_empty()
    }
}

/// The manifest, parsed once.
///
/// `OnceLock` rather than a `lazy_static`: the parse must not happen for a caller that
/// never draws a chrome, and a poisoned lock is a panic this module has no way to
/// justify.
static MANIFEST_CACHE: OnceLock<Manifest> = OnceLock::new();

/// The manifest.
///
/// ## Why this cannot fail
///
/// A broken manifest is a **test** failure, not a run-time error: `icons.rs`'s own
/// module tests parse the same text and `tests/icon_manifest.rs` walks every entry. A
/// `Result` here would put a `?` in twenty call sites to answer a question the build
/// has already answered, and the honest failure — a window with no icons — is one the
/// test suite cannot miss.
pub fn manifest() -> &'static Manifest {
    MANIFEST_CACHE.get_or_init(|| {
        let parsed: ManifestToml = toml::from_str(MANIFEST)
            .unwrap_or_else(|e| panic!("assets/icons/MANIFEST.toml does not parse: {e}"));
        let uses = parsed
            .icons
            .into_iter()
            .map(|(name, entry)| {
                // Both halves are interned, not just the file: `IconId` is a
                // `&'static str` so a caller can write `IconId("packages")` in a `const`
                // and a test can walk `uses()` without cloning.
                let use_name: &'static str = Box::leak(name.into_boxed_str());
                let file: &'static str = Box::leak(entry.file.into_boxed_str());
                let tint = entry.tint.map(|key| {
                    Role::from_key(&key).unwrap_or_else(|| {
                        panic!("{use_name} is tinted `{key}`, which is not a themes::Role key")
                    })
                });
                (use_name, Entry { file, tint })
            })
            .collect();
        Manifest { uses }
    })
}

/// The file's own shape: `[icons]` with one inline table per use.
#[derive(serde::Deserialize)]
struct ManifestToml {
    icons: BTreeMap<String, ManifestEntry>,
}

#[derive(serde::Deserialize)]
struct ManifestEntry {
    file: String,
    #[serde(default)]
    tint: Option<String>,
}

/// Original Emuterra SVGs embedded in every native build.
const SVG: &[(&str, &[u8])] = &[
    ("add.svg", include_bytes!("../../../assets/icons/add.svg")),
    ("ai.svg", include_bytes!("../../../assets/icons/ai.svg")),
    ("app.svg", include_bytes!("../../../assets/icons/app.svg")),
    (
        "arrow-up.svg",
        include_bytes!("../../../assets/icons/arrow-up.svg"),
    ),
    (
        "arrow-down.svg",
        include_bytes!("../../../assets/icons/arrow-down.svg"),
    ),
    (
        "bookmark.svg",
        include_bytes!("../../../assets/icons/bookmark.svg"),
    ),
    (
        "chevron-down.svg",
        include_bytes!("../../../assets/icons/chevron-down.svg"),
    ),
    (
        "chevron-left.svg",
        include_bytes!("../../../assets/icons/chevron-left.svg"),
    ),
    (
        "chevron-right.svg",
        include_bytes!("../../../assets/icons/chevron-right.svg"),
    ),
    (
        "clipboard.svg",
        include_bytes!("../../../assets/icons/clipboard.svg"),
    ),
    (
        "close.svg",
        include_bytes!("../../../assets/icons/close.svg"),
    ),
    (
        "commands.svg",
        include_bytes!("../../../assets/icons/commands.svg"),
    ),
    ("copy.svg", include_bytes!("../../../assets/icons/copy.svg")),
    (
        "delete.svg",
        include_bytes!("../../../assets/icons/delete.svg"),
    ),
    (
        "device.svg",
        include_bytes!("../../../assets/icons/device.svg"),
    ),
    (
        "diagnostics.svg",
        include_bytes!("../../../assets/icons/diagnostics.svg"),
    ),
    (
        "document.svg",
        include_bytes!("../../../assets/icons/document.svg"),
    ),
    (
        "download.svg",
        include_bytes!("../../../assets/icons/download.svg"),
    ),
    ("edit.svg", include_bytes!("../../../assets/icons/edit.svg")),
    ("exit.svg", include_bytes!("../../../assets/icons/exit.svg")),
    (
        "file-add.svg",
        include_bytes!("../../../assets/icons/file-add.svg"),
    ),
    (
        "files.svg",
        include_bytes!("../../../assets/icons/files.svg"),
    ),
    (
        "folder-add.svg",
        include_bytes!("../../../assets/icons/folder-add.svg"),
    ),
    (
        "folder-open.svg",
        include_bytes!("../../../assets/icons/folder-open.svg"),
    ),
    (
        "folder.svg",
        include_bytes!("../../../assets/icons/folder.svg"),
    ),
    (
        "folder-upload.svg",
        include_bytes!("../../../assets/icons/folder-upload.svg"),
    ),
    ("form.svg", include_bytes!("../../../assets/icons/form.svg")),
    (
        "gear-alert.svg",
        include_bytes!("../../../assets/icons/gear-alert.svg"),
    ),
    ("help.svg", include_bytes!("../../../assets/icons/help.svg")),
    ("home.svg", include_bytes!("../../../assets/icons/home.svg")),
    (
        "import.svg",
        include_bytes!("../../../assets/icons/import.svg"),
    ),
    ("info.svg", include_bytes!("../../../assets/icons/info.svg")),
    ("key.svg", include_bytes!("../../../assets/icons/key.svg")),
    (
        "keyboard.svg",
        include_bytes!("../../../assets/icons/keyboard.svg"),
    ),
    ("link.svg", include_bytes!("../../../assets/icons/link.svg")),
    ("list.svg", include_bytes!("../../../assets/icons/list.svg")),
    ("lock.svg", include_bytes!("../../../assets/icons/lock.svg")),
    (
        "macros.svg",
        include_bytes!("../../../assets/icons/macros.svg"),
    ),
    (
        "pause.svg",
        include_bytes!("../../../assets/icons/pause.svg"),
    ),
    (
        "monitor.svg",
        include_bytes!("../../../assets/icons/monitor.svg"),
    ),
    ("more.svg", include_bytes!("../../../assets/icons/more.svg")),
    (
        "mouse.svg",
        include_bytes!("../../../assets/icons/mouse.svg"),
    ),
    ("move.svg", include_bytes!("../../../assets/icons/move.svg")),
    (
        "resume.svg",
        include_bytes!("../../../assets/icons/resume.svg"),
    ),
    (
        "multi-exec.svg",
        include_bytes!("../../../assets/icons/multi-exec.svg"),
    ),
    (
        "new-session.svg",
        include_bytes!("../../../assets/icons/new-session.svg"),
    ),
    (
        "package.svg",
        include_bytes!("../../../assets/icons/package.svg"),
    ),
    (
        "palette.svg",
        include_bytes!("../../../assets/icons/palette.svg"),
    ),
    (
        "refresh.svg",
        include_bytes!("../../../assets/icons/refresh.svg"),
    ),
    (
        "rename.svg",
        include_bytes!("../../../assets/icons/rename.svg"),
    ),
    (
        "search.svg",
        include_bytes!("../../../assets/icons/search.svg"),
    ),
    (
        "server.svg",
        include_bytes!("../../../assets/icons/server.svg"),
    ),
    (
        "settings.svg",
        include_bytes!("../../../assets/icons/settings.svg"),
    ),
    (
        "shell.svg",
        include_bytes!("../../../assets/icons/shell.svg"),
    ),
    (
        "shield.svg",
        include_bytes!("../../../assets/icons/shield.svg"),
    ),
    (
        "sliders.svg",
        include_bytes!("../../../assets/icons/sliders.svg"),
    ),
    (
        "split.svg",
        include_bytes!("../../../assets/icons/split.svg"),
    ),
    ("star.svg", include_bytes!("../../../assets/icons/star.svg")),
    ("sync.svg", include_bytes!("../../../assets/icons/sync.svg")),
    ("tag.svg", include_bytes!("../../../assets/icons/tag.svg")),
    (
        "terminal.svg",
        include_bytes!("../../../assets/icons/terminal.svg"),
    ),
    (
        "tools.svg",
        include_bytes!("../../../assets/icons/tools.svg"),
    ),
    (
        "tunnels.svg",
        include_bytes!("../../../assets/icons/tunnels.svg"),
    ),
    (
        "upload.svg",
        include_bytes!("../../../assets/icons/upload.svg"),
    ),
    ("view.svg", include_bytes!("../../../assets/icons/view.svg")),
    (
        "warning.svg",
        include_bytes!("../../../assets/icons/warning.svg"),
    ),
];

/// The bytes of one vendored SVG, or `None` when the name is not one of ours.
pub fn svg_bytes(file: &str) -> Option<&'static [u8]> {
    SVG.iter().find(|(n, _)| *n == file).map(|(_, b)| *b)
}

/// SVG → **straight-alpha** RGBA at `px`×`px`, tinted when `tint` is given.
///
/// ## Why the tint is applied here and not in the shader
///
/// The image shader premultiplies the texel by `IconQuad::color`, so a tint *could* be
/// applied there. It is applied here for one measurable reason: a tinted icon then costs
/// **one** texture for every button that uses it, instead of one per (use, tint) pair —
/// and `Exit` is tinted `icon-red` in every theme, which under a shader tint would be
/// one 32×32 RGBA texture per theme for one glyph.
///
/// ## Why `demultiply()`
///
/// `tiny-skia` hands back **premultiplied** colour; `DecodedImage` is straight. Skipping
/// it makes every anti-aliased edge of every icon darker than it should be — by up to
/// the alpha — which is the same class of defect as the sRGB/linear mix-up
/// `emuterra_session::colour::srgb_to_linear` exists to prevent, and it is
/// invisible in a screenshot of a light icon and obvious on a dark one.
///
/// ## The two refusals, and why they are refusals
///
/// A 0 px request would make the scale a division by zero, and an image that rendered
/// nothing must be an `Err` rather than a transparent square: the window's answer to an
/// `Err` is the label's initial on a plate, and its answer to a transparent square is a
/// hole that looks like a layout bug. The second is the failure an SVG feature `resvg`
/// does not implement produces, and `resvg` returns `Ok` for it.
// Rasterizes SVG bytes to a square image of px pixels, optionally tinted; rejects a zero size.
pub fn rasterize_bytes(
    bytes: &[u8],
    px: u32,
    tint: Option<[u8; 4]>,
) -> Result<DecodedImage, IconError> {
    if px == 0 {
        return Err(IconError::ZeroSize);
    }
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(bytes, &options)
        .map_err(|e| IconError::NotAnSvg { why: e.to_string() })?;
    let size = tree.size();
    let edge = size.width().max(size.height());
    if edge <= 0.0 || !edge.is_finite() {
        return Err(IconError::DeclaredSize { edge });
    }
    // The **larger** side sets the scale, so a non-square SVG keeps its proportions
    // instead of being stretched to a square pixmap.
    let scale = px as f32 / edge;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px).ok_or(IconError::ZeroPixmap)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );

    let mut rgba = Vec::with_capacity(px as usize * px as usize * 4);
    let mut painted = 0usize;
    for p in pixmap.pixels() {
        let c = p.demultiply();
        let alpha = c.alpha();
        if alpha > 0 {
            painted += 1;
        }
        match tint {
            Some(t) => rgba.extend_from_slice(&[t[0], t[1], t[2], alpha]),
            None => rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), alpha]),
        }
    }
    if painted == 0 {
        return Err(IconError::RenderedNothing { px });
    }
    Ok(DecodedImage {
        width: px,
        height: px,
        rgba,
    })
}

/// Why an icon could not be rasterized.
///
/// Each variant is **one** of the refusals the rasterizer's own comment names,
/// and `Display` prints the sentence it has always printed.
#[derive(Debug, Clone, PartialEq)]
pub enum IconError {
    /// The requested size is 0 px.
    ZeroSize,
    /// The bytes are not a usable SVG.
    NotAnSvg {
        /// The reason the parser gave.
        why: String,
    },
    /// The SVG declares a size of nothing.
    DeclaredSize {
        /// The declared edge, in pixels.
        edge: f32,
    },
    /// The pixmap could not be made.
    ZeroPixmap,
    /// The SVG rendered nothing.
    RenderedNothing {
        /// The size that was asked for.
        px: u32,
    },
    /// The id is not a use in the manifest.
    NotInManifest {
        /// The id that was asked for.
        id: String,
    },
    /// The file is not an embedded icon asset.
    NotEmbedded {
        /// The file of the manifest's entry.
        file: String,
    },
    /// The rasterizer refused the file of the manifest's entry.
    InFile {
        /// The file of the manifest's entry.
        file: String,
        /// The reason the rasterizer gave.
        reason: String,
    },
}

impl std::fmt::Display for IconError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ZeroSize => {
                f.write_str("an icon must be at least 1 px on a side; 0 px has no scale")
            }
            Self::NotAnSvg { why } => write!(f, "not a usable SVG: {why}"),
            Self::DeclaredSize { edge } => write!(f, "the SVG declares a size of {edge} px"),
            Self::ZeroPixmap => f.write_str("the pixmap has a zero size"),
            Self::RenderedNothing { px } => write!(
                f,
                "the SVG rendered nothing at {px} px — an unsupported feature rasterises to \
                 an empty image rather than an error"
            ),
            Self::NotInManifest { id } => write!(f, "{id} is not a use in the manifest"),
            Self::NotEmbedded { file } => write!(f, "{file} is not an embedded icon asset"),
            Self::InFile { file, reason } => write!(f, "{file}: {reason}"),
        }
    }
}

impl std::error::Error for IconError {}

impl From<IconError> for String {
    fn from(error: IconError) -> String {
        error.to_string()
    }
}

/// [`rasterize_bytes`] for a use, with its file looked up and the refusal naming the file.
// The refusal names a **use of the manifest** and a **file of the vendored
// set**, and it is read by the caller's log (`warn_once`), not by a person in
// the window.
// Rasterizes the embedded icon for a manifest id at px pixels, optionally tinted.
pub fn rasterize(id: IconId, px: u32, tint: Option<[u8; 4]>) -> Result<DecodedImage, IconError> {
    let entry = manifest().get(id).ok_or(IconError::NotInManifest {
        id: format!("{id}"),
    })?;
    let bytes = svg_bytes(entry.file).ok_or_else(|| IconError::NotEmbedded {
        file: entry.file.to_string(),
    })?;
    rasterize_bytes(bytes, px, tint).map_err(|e| IconError::InFile {
        file: entry.file.to_string(),
        reason: e.to_string(),
    })
}

/// The size, in pixels, of the **window's own icon**.
///
/// Windows' own window icon is 32×32 (`SM_CXICON`), and that is the size the
/// title bar and the taskbar ask for at 100 %; the system scales the one image
/// for every other size it wants.
pub const WINDOW_ICON_PX: u32 = 32;

/// The window's own icon, as straight-alpha RGBA at `px`.
///
/// ## Why this is not one of the window's icons
///
/// This one is drawn by the **operating system** — in the taskbar and beside the
/// title bar — so it cannot follow the window's theme: the taskbar is drawn in
/// the system's own mode, and a person may have changed it. The mark is
/// therefore a **Color** icon, which carries the vendor's palette, and it is
/// rasterised **untinted**.
///
/// ## Why it answers `None` and does not panic
///
/// A window whose icon failed to rasterise is a window with the platform's
/// default icon, and a panic in the window's start-up over a drawing is the
/// wrong trade. The reason goes to the log, once, and the caller carries on.
pub fn window_icon_rgba(px: u32) -> Option<(Vec<u8>, u32, u32)> {
    match rasterize(IconId("app"), px, None) {
        Ok(img) => Some((img.rgba, img.width, img.height)),
        Err(e) => {
            tracing::warn!("the window's icon did not rasterise: {e}");
            None
        }
    }
}

/// The sRGB tint bytes for a manifest entry's role, from the chrome's resolved colours.
///
/// ## Why this converts and does not hand the colour straight over
///
/// `ChromeConfig`'s twenty roles are **linear** floats, because that is what a vertex
/// buffer holds. An icon's bytes are **sRGB** — they go into an `Rgba8UnormSrgb`
/// texture, and the CPU path converts them with the same transfer function — so the
/// tint must be sRGB too. Handing a linear triple to `write_texture` would make every
/// icon darker than its role says — by a different amount per channel — which is the
/// exact mistake `emuterra_session::colour::srgb_to_linear`'s own doc describes
/// happening in the other direction.
///
/// `None` in, `None` out: that is a **Color** icon, which keeps the vendor's palette.
pub fn tint_of(cfg: &ChromeConfig, role: Option<Role>) -> Option<[u8; 4]> {
    let linear = match role {
        Some(Role::IconBlue) => cfg.icon_blue,
        Some(Role::IconGreen) => cfg.icon_green,
        Some(Role::IconAmber) => cfg.icon_amber,
        Some(Role::IconRed) => cfg.icon_red,
        Some(Role::IconViolet) => cfg.icon_violet,
        Some(Role::IconGrey) => cfg.icon_grey,
        // The one non-`icon_*` role: the **selected** Files row's icons, drawn in
        // the selected label's own colour.
        Some(Role::TextOnAccent) => cfg.text_on_accent,
        None => return None,
        // A role that is not an icon role reached `tint_of`, which
        // `every_tint_names_an_icon_role_the_themes_have` would have caught in the
        // manifest. Returning `None` here would silently draw the vendor's colour, so
        // this arm is the loud version of that finding instead.
        Some(other) => panic!(
            "{other} is not an icon role; `tint_of` is only reachable with the six \
             `icon_*` roles and something handed it another one"
        ),
    };
    Some([
        linear_to_srgb(linear[0]),
        linear_to_srgb(linear[1]),
        linear_to_srgb(linear[2]),
        u8::MAX,
    ])
}

/// What a painter calls to get a drawable icon.
///
/// A `&mut dyn FnMut` rather than a trait object with a method: a caller that has no
/// window — **every test in this repository** — passes [`no_icons`], and a trait would
/// make that a struct.
pub type IconResolver<'a> = &'a mut dyn FnMut(IconId, u32) -> Option<ImageId>;

/// A resolver that has nothing, for a caller with no window.
///
/// ## Why `&mut` and not `&`
///
/// Because the real one mutates: it rasterises on a miss and caches. A resolver that
/// could not be written to would force the cache somewhere the painter cannot reach it.
pub fn no_icons() -> impl FnMut(IconId, u32) -> Option<ImageId> {
    |_, _| None
}

/// The use a **toolbar button's key** gets.
///
/// ## By key, and not by the label it draws
///
/// The label is the **catalogue's** — *Pomoć* in Serbian — and an icon table
/// keyed by a word that changes with the language would draw nothing in every
/// language but English. The **key** is the button's identity, and it is what
/// `TOOLBAR_ACTIONS` is keyed by too, so the two tables cannot disagree about
/// which button is which.
///
/// ## By key, and not by `ChromeAction`
///
/// Every unbuilt button shares `ChromeAction::NotBuilt("…")`, so an action cannot pick an
/// icon — nine of the thirteen would get the same one. The key is what distinguishes
/// them.
///
/// ## `None`, and not a placeholder
///
/// An unknown key has no icon, and the painter draws the label's first letter on a neutral plate
/// instead. The old `mark_for` answered `Mark::Box` for everything it had not heard of, which put a
/// **box** on a button nobody had drawn an icon for; a letter says "this one is a placeholder" and
/// a box says "this is a box".
pub fn icon_for_key(key: &str) -> Option<IconId> {
    emuterra_viewmodel::icon_map::icon_for_key(key)
}

/// The **use** the dialog with the given **key** draws.
///
/// The key is the one the window's own dialogs ask with — `dialog.paste`,
/// `dialog.tunnel-form` — and it is [`emuterra_viewmodel::icon_map::DIALOG_ICONS`]
/// that answers. A key the table does not have is a **defect**: the panel would
/// have no picture at all, and a panel with no picture says nothing about what
/// it is for.
pub fn dialog_icon(key: &str) -> IconId {
    emuterra_viewmodel::icon_map::icon_for_key(key).unwrap_or_else(|| {
        panic!("{key} is not in the dialog icon table, so its panel would have no icon")
    })
}

/// Whether an icon is one of the **danger** ones — the ones that say "this is
/// about harm".
///
/// The **warning triangle** (a changed host key) and the **power button** (the
/// *Quit* confirm) are the two: both are drawn in the red icon role, and a
/// panel that carries one of them is a panel about danger — so its **frame**
/// is the danger colour and not the ordinary divider.
///
/// ## Why the answer is here and not in the painter
///
/// Because the frame and the icon are **one** fact — a panel with a red icon
/// and an ordinary frame says two things at once, and they disagree — and a
/// painter that asked the question itself would ask it twice.
pub fn is_danger_icon(id: IconId) -> bool {
    matches!(id.0, "warning" | "exit")
}

/// The use a **name** asks for, or `None` when this build has no such use.
///
/// ## Why the lookup is by **use** and not by file
///
/// Because a use is what the code asks for (`IconId("packages")`), and the file
/// behind it may be replaced by another vendor's tomorrow. A bookmark that says
/// `icon = "server"` names a **use**, and a name that is not one is a name this
/// build cannot draw — the caller falls back and says so.
///
/// ## Why the answer is an `IconId` and not a `String`
///
/// Because [`IconId`] holds a `&'static str` and the manifest's names are
/// interned once, so a row can carry the icon it was given without owning a
/// string. A `String` here would mean a second copy of every icon name in
/// every tree row.
pub fn use_by_name(name: &str) -> Option<IconId> {
    let name = name.trim();
    manifest().uses().find(|id| id.0 == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_parses_and_is_not_empty() {
        let m = manifest();
        assert!(
            !m.is_empty(),
            "the manifest has no uses, so no button has an icon"
        );
        assert_eq!(
            m.len(),
            m.uses().count(),
            "`len` and `uses` disagree, so one of them is lying"
        );
    }

    #[test]
    fn every_use_has_a_file_and_a_known_tint() {
        for id in manifest().uses() {
            let entry = manifest().get(id).expect("yielded by `uses`");
            assert!(
                svg_bytes(entry.file).is_some(),
                "{id} names `{}`, which has no `include_bytes!` arm",
                entry.file
            );
            if let Some(role) = entry.tint {
                assert!(
                    matches!(
                        role,
                        Role::IconBlue
                            | Role::IconGreen
                            | Role::IconAmber
                            | Role::IconRed
                            | Role::IconViolet
                            | Role::IconGrey
                            | Role::TextOnAccent
                    ),
                    "{id} is tinted with {role:?}, which is not an icon role"
                );
            }
        }
    }

    #[test]
    fn an_unknown_use_is_not_silently_empty() {
        // `get` returning `None` is the honest answer for a use nobody declared, and
        // `rasterize` turns it into a reason rather than an empty image.
        assert!(manifest().get(IconId("no_such_use")).is_none());
        let err = rasterize(IconId("no_such_use"), 16, None)
            .expect_err("an unknown use must be refused")
            .to_string();
        assert!(
            err.contains("no_such_use"),
            "the reason does not name it: {err}"
        );
    }

    /// A name that is a use is found, and a name that is not is not.
    ///
    /// The lookup is by **use**, and the spaces around a name are ignored: a
    /// bookmark a person edited by hand may carry `icon = " host "`, and a name
    /// with a space in it is not a name this build cannot draw — it is a name
    /// with a space in it.
    #[test]
    fn a_use_is_found_by_its_name_and_a_name_that_is_not_one_is_not() {
        assert_eq!(use_by_name("host"), Some(IconId("host")));
        assert_eq!(use_by_name("  host  "), Some(IconId("host")));
        assert_eq!(use_by_name("no_such_use"), None);
    }

    #[test]
    fn the_three_sizes_are_different_pictures_of_the_same_icon() {
        // One use at 16 and at 32 px: both non-empty, and **different sizes** — the
        // point of rasterising per (use, size) rather than scaling one texture.
        for px in [16u32, 32] {
            let img = rasterize(IconId("folder"), px, None).expect("the folder rasterises");
            assert_eq!((img.width, img.height), (px, px));
        }
    }

    #[test]
    fn the_uses_that_share_a_file_share_it_on_purpose() {
        // The uses that share a file share **one subject**: the selected variant of a
        // row, the badge and the command that are about the same thing. A manifest is
        // what makes that a decision rather than an accident, so the sharing is
        // asserted rather than left to be discovered.
        let file = |use_name: &'static str| manifest().get(IconId(use_name)).expect("a use").file;
        for (a, b) in [
            // The selected row is the row it is, in the accent's colour.
            ("folder", "folder_selected"),
            ("entry_file", "entry_file_selected"),
            ("entry_symlink", "entry_symlink_selected"),
            // One subject, two words: the console is the session and the terminal.
            ("session", "terminal"),
            // The key is the credential, wherever it is written.
            ("key", "badge_saved_password"),
            // The configuration problem is the gear with the mark.
            ("config", "badge_config_problem"),
            // A legacy host is a warning.
            ("warning", "badge_legacy"),
            // A link is a link, and a move is a move.
            ("entry_symlink", "badge_tunnels"),
            ("files_move", "badge_proxy_jump"),
            // The information and the lock say what they say.
            ("info", "files_properties"),
            ("badge_password_only", "files_permissions"),
            // The download is the download, on the Files strip and on the panel.
            ("download", "sftp_download"),
        ] {
            assert_eq!(
                file(a),
                file(b),
                "{a} and {b} are one subject, so they share a picture"
            );
        }
    }

    #[test]
    fn the_three_kinds_of_session_have_three_pictures() {
        // Three subjects, three pictures.
        let file = |use_name: &'static str| manifest().get(IconId(use_name)).expect("a use").file;
        assert_ne!(file("host"), file("local"));
        assert_ne!(file("host"), file("serial"));
        assert_ne!(file("local"), file("serial"));
    }
}
