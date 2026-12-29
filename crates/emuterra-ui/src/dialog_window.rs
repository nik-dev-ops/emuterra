//! The dialog window: a separate OS window that shows one panel its terminal
//! window owns.
//!
//! A dialog window owns an OS window, a CPU surface, the chrome configuration
//! at its own scale, and the hover/press state. It paints the panel snapshot
//! it was given, finds what the pointer is over, and turns window events into
//! [`DialogInput`]s for its owner; it never decides what a key or a click
//! *means*.
//!
//! ## Painting and hit testing
//!
//! The panel body is drawn by `chrome::paint_dialog`, `chrome::hit_dialog`
//! and `chrome::dialog_content_size` over the window's client band. The
//! owner lays the same panel out in the same band (see
//! `DialogInput::Resize`) when it resolves a click to a caret, scrolls and
//! reveals a row, so the two sides agree.

use std::time::Instant;

use std::collections::HashMap;
use std::sync::Arc;

use crate::chrome::{Band, ChromeConfig, DialogFacts, DialogInteraction, Hit};
use crate::dialog_link::{DialogInput, DialogView, PointerKind};
use crate::icons::IconId;
use crate::windows::RoutedOutcome;

/// The key of the dialog geometries in `ui-state.json`.
const GEOMETRY_KEY: &str = "dialog_geometry";

/// The whole `ui-state.json` as a JSON object: the popup-help overrides
/// (`bool` entries) and `dialog_geometry`. A missing, unreadable or non-object
/// file is an empty state: this is a convenience file, never a fault.
pub fn read_ui_state(
    settings_path: &std::path::Path,
) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read(settings_path.with_file_name("ui-state.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Write `ui-state.json` through a temporary file and a rename.
pub fn write_ui_state(
    settings_path: &std::path::Path,
    state: &serde_json::Map<String, serde_json::Value>,
) {
    let path = settings_path.with_file_name("ui-state.json");
    let Some(parent) = path.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let temporary = path.with_extension("json.tmp");
    let Ok(bytes) = serde_json::to_vec(state) else {
        return;
    };
    if std::fs::write(&temporary, bytes).is_ok() {
        let _ = std::fs::rename(temporary, path);
    }
}

/// The remembered place of the dialog of `kind` (`Modal::help_kind`), if
/// `ui-state.json` has one. A kind it does not name, or an entry that is not
/// four integers, is `None`.
pub fn read_dialog_geometry(settings_path: &std::path::Path, kind: &str) -> Option<Rect> {
    let state = read_ui_state(settings_path);
    let entry = state.get(GEOMETRY_KEY)?.get(kind)?;
    let number = |name: &str| entry.get(name)?.as_i64();
    Some(Rect {
        x: i32::try_from(number("x")?).ok()?,
        y: i32::try_from(number("y")?).ok()?,
        w: u32::try_from(number("w")?).ok()?,
        h: u32::try_from(number("h")?).ok()?,
    })
}

/// Remember the place of the dialog of `kind`; every other entry of the file
/// stays as it was.
pub fn write_dialog_geometry(settings_path: &std::path::Path, kind: &str, place: Rect) {
    let mut state = read_ui_state(settings_path);
    let entry = state
        .entry(GEOMETRY_KEY.to_string())
        .or_insert_with(|| serde_json::json!({}));
    if !entry.is_object() {
        *entry = serde_json::json!({});
    }
    entry[kind] = serde_json::json!({ "w": place.w, "h": place.h, "x": place.x, "y": place.y });
    write_ui_state(settings_path, &state);
}

/// Remember the place together with the display scale its size was chosen at.
pub fn write_dialog_place(settings_path: &std::path::Path, kind: &str, place: Rect, scale: f64) {
    write_dialog_geometry(settings_path, kind, place);
    let mut state = read_ui_state(settings_path);
    if let Some(entry) = state
        .get_mut(GEOMETRY_KEY)
        .and_then(|all| all.get_mut(kind))
    {
        entry["scale"] = serde_json::json!(scale);
        write_ui_state(settings_path, &state);
    }
}

/// The remembered place of the dialog of `kind` on `displays`, each with its
/// scale factor. The size is converted from the scale it was chosen at to the
/// scale of the display it opens on; an entry with no scale keeps its pixels.
pub fn restored_place(
    settings_path: &std::path::Path,
    kind: &str,
    displays: &[(crate::geometry::Display, f64)],
) -> Option<Rect> {
    let plain: Vec<_> = displays.iter().map(|(display, _)| *display).collect();
    let mut saved = read_dialog_geometry(settings_path, kind)?;
    let placed = remembered_rect(saved, &plain)?;
    let chosen_at = read_ui_state(settings_path)
        .get(GEOMETRY_KEY)
        .and_then(|all| all.get(kind)?.get("scale")?.as_f64())
        .filter(|scale| *scale > 0.0);
    let opens_at = displays.iter().find(|(d, _)| {
        let inside = |at: i32, from: i32, len: u32| {
            i64::from(at) >= i64::from(from) && i64::from(at) < i64::from(from) + i64::from(len)
        };
        inside(placed.x, d.x, d.width) && inside(placed.y, d.y, d.height)
    });
    let (Some(old), Some((_, new))) = (chosen_at, opens_at) else {
        return Some(placed);
    };
    let convert = |len: u32| (f64::from(len) * new / old).round() as u32;
    saved.w = convert(saved.w);
    saved.h = convert(saved.h);
    remembered_rect(saved, &plain)
}

/// A remembered place, brought back to where the person can see it: the
/// window rule of [`crate::geometry::placement`] (the size clamped to the
/// display the corner is on; a corner on no display moves to the primary
/// display's origin). `None` when the remembered size is empty or there is no
/// display.
pub fn remembered_rect(saved: Rect, displays: &[crate::geometry::Display]) -> Option<Rect> {
    let placed = crate::geometry::placement(
        &crate::geometry::WindowGeometry {
            width: saved.w,
            height: saved.h,
            position: Some(crate::geometry::Position {
                x: saved.x,
                y: saved.y,
            }),
            maximised: false,
        },
        displays,
    )?;
    let position = placed.position?;
    Some(Rect {
        x: position.x,
        y: position.y,
        w: placed.width,
        h: placed.height,
    })
}

/// A rectangle in physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

/// The size and the position of a dialog window.
///
/// The size is `remembered`'s when there is one, else the panel's natural
/// `content` size, never below `min` and never bigger than the usable `area`
/// of the screen (a minimum that does not fit yields to the screen). The
/// position is `remembered`'s, else centred on the `owner`; either way the
/// window is moved back inside the `area`.
pub fn dialog_geometry(
    content: (u32, u32),
    min: (u32, u32),
    owner: Rect,
    area: Rect,
    remembered: Option<Rect>,
) -> ((u32, u32), (i32, i32)) {
    let wanted = remembered.map_or(content, |r| (r.w, r.h));
    let size = (
        wanted.0.max(min.0).min(area.w),
        wanted.1.max(min.1).min(area.h),
    );
    let (x, y) = match remembered {
        Some(r) => (r.x, r.y),
        None => (
            owner.x + (owner.w as i32 - size.0 as i32) / 2,
            owner.y + (owner.h as i32 - size.1 as i32) / 2,
        ),
    };
    let max_x = area.x + area.w as i32 - size.0 as i32;
    let max_y = area.y + area.h as i32 - size.1 as i32;
    (
        size,
        (
            x.clamp(area.x, max_x.max(area.x)),
            y.clamp(area.y, max_y.max(area.y)),
        ),
    )
}

/// What the dialog needs from its owner window to keep it from taking input.
pub trait OwnerControl {
    /// Enable or disable the owner window for input.
    fn set_enabled(&self, enabled: bool);
}

impl OwnerControl for Arc<winit::window::Window> {
    fn set_enabled(&self, enabled: bool) {
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowExtWindows;
            self.set_enable(enabled);
        }
        // Other platforms: the owner ignores input while a dialog is open
        // (`TerminalApp::on_window_event`).
        #[cfg(not(windows))]
        let _ = enabled;
    }
}

/// Disables the owner window while it lives and enables it again when it is
/// released or dropped — **before** the dialog window is destroyed, because
/// the guard is declared before the window in the dialog and fields drop in
/// order, and also while a panic unwinds. An owner left disabled is a window
/// nobody can click.
pub struct OwnerGuard<O: OwnerControl> {
    owner: Option<O>,
}

impl<O: OwnerControl> OwnerGuard<O> {
    /// Disable `owner`.
    pub fn new(owner: O) -> Self {
        owner.set_enabled(false);
        OwnerGuard { owner: Some(owner) }
    }

    /// Enable the owner again (once; later calls do nothing).
    pub fn release(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.set_enabled(true);
        }
    }
}

impl<O: OwnerControl> Drop for OwnerGuard<O> {
    fn drop(&mut self) {
        self.release();
    }
}

/// Everything a dialog window needs from its owner to draw at its own scale.
#[derive(Clone)]
pub struct DialogEnv {
    /// The settings (theme, scale, fonts).
    pub settings: emuterra_session::Settings,
    /// The owner's base render metrics.
    pub metrics: emuterra_termgpu::RenderMetrics,
    /// The owner's faces (the UI faces draw the panel).
    ///
    /// **Shared**: the dialog's renderer holds this same copy, so a dialog
    /// holds no face copy of its own.
    pub faces: emuterra_termgpu::SharedFaces,
    /// The owner's interface zoom.
    pub zoom: f32,
    /// The owner window's scale factor (the dialog's own replaces it once it
    /// has a window of its own).
    pub surface_scale: f32,
    /// The owner window, for the platform's owner relation.
    pub owner_window: Option<Arc<winit::window::Window>>,
    /// The settings file; `ui-state.json` sits beside it and holds each
    /// kind's remembered size and place.
    pub settings_path: Option<std::path::PathBuf>,
}

/// The faces every open dialog window shares.
///
/// Built from the owner's faces once, when the first dialog opens, and held
/// only **weakly**: while any dialog is open they are one copy, and when the
/// last one closes the copy is freed. A change of any of the four faces
/// changes the key, so a dialog never draws with a stale face.
pub fn shared_faces(faces: &emuterra_termgpu::Faces) -> emuterra_termgpu::SharedFaces {
    use emuterra_termgpu::{SharedFaces, WeakSharedFaces};
    use std::sync::Mutex;
    static CACHE: Mutex<Option<([usize; 4], WeakSharedFaces)>> = Mutex::new(None);
    let key = SharedFaces::key(faces);
    let mut cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((cached, weak)) = cache.as_ref() {
        if *cached == key {
            if let Some(live) = weak.upgrade() {
                return live;
            }
        }
    }
    let fresh = SharedFaces::for_panels(faces);
    *cache = Some((key, fresh.downgrade()));
    fresh
}

/// The OS window and surface of a dialog.
struct Gfx {
    window: Arc<winit::window::Window>,
    surface: crate::software::SoftwareSurface,
}

/// The name of the sentinel icon that draws **no** picture: a panel
/// without its own icon passes it instead of a generic ball.
const NO_ICON_NAME: &str = "";

/// A dialog window: owns an OS window and a surface, and none of the panel's
/// behaviour.
pub struct DialogWindow {
    /// The terminal window that owns this dialog.
    owner: Option<winit::window::WindowId>,
    env: Option<DialogEnv>,
    /// What the window shows.
    view: DialogView,
    /// What the person did, until the router takes it.
    inputs: Vec<DialogInput>,
    /// Keeps the owner window disabled while this dialog is open. **Before**
    /// `gfx`: the owner is enabled again before the dialog window is destroyed.
    owner_guard: Option<OwnerGuard<Arc<winit::window::Window>>>,
    /// The window's last outer position, kept for the place that is remembered
    /// when the dialog closes.
    last_outer: Option<(i32, i32)>,
    gfx: Option<Gfx>,
    /// The software renderer: present as soon as the dialog has an
    /// environment, so a dialog can be painted without an OS window (model
    /// tests).
    renderer: Option<emuterra_termgpu::SoftwareRenderer>,
    /// The chrome at this window's scale.
    cfg: ChromeConfig,
    scale: f32,
    /// The client size in physical pixels.
    size: (u32, u32),
    cursor: Option<(f32, f32)>,
    hovered: Option<Hit>,
    pressed: Option<Hit>,
    cursor_icon: crate::splitter::PointerIcon,
    mods: winit::keyboard::ModifiersState,
    focused: bool,
    redraws: u64,
    frames: u64,
    icon_cache: HashMap<(IconId, u32), emuterra_termgpu::image::ImageId>,
    /// The work area of the monitor the window is on, when known.
    work: Option<Rect>,
    /// The person gave the window its size by hand: it is only ever grown to
    /// what would otherwise be cut, never back to the natural size.
    by_person: bool,
    /// The size this window asked the OS for, so its echo is not mistaken for
    /// the person's resize.
    requested: Option<(u32, u32)>,
    /// A scale change is being applied: the OS places the window at the
    /// rectangle it suggested, which can reach past the work area, so the
    /// place is checked once the new size has arrived.
    keep_inside_after_resize: bool,
}

/// The client size a window takes when its panel changes while it is open.
///
/// * a panel replaced by a different one takes the new natural size, unless the
///   person sized the window by hand;
/// * otherwise the window only **grows**, to the natural size, or to the
///   content's minimum when the person sized it: it never shrinks on a small
///   change, so it does not jump;
/// * never past the work area: then the body scrolls and the foot stays.
pub fn size_after_update(
    current: (u32, u32),
    natural: (u32, u32),
    min: (u32, u32),
    replaced: bool,
    by_person: bool,
    work: Option<(u32, u32)>,
) -> (u32, u32) {
    let target = if replaced && !by_person {
        natural
    } else {
        let need = if by_person { min } else { natural };
        (current.0.max(need.0), current.1.max(need.1))
    };
    match work {
        Some((w, h)) => (target.0.min(w.max(1)), target.1.min(h.max(1))),
        None => target,
    }
}

/// The header row's band and the column separators in the dialog's own frame.
struct TableHeaderGeometry {
    band: Band,
    separators: Vec<(f32, usize, f32)>,
}

impl DialogWindow {
    /// A dialog window for this snapshot, owned by `owner`. The OS window is
    /// created when the router opens it (a window may only be created from a
    /// running loop).
    pub fn new(
        view: DialogView,
        owner: Option<winit::window::WindowId>,
        env: Option<DialogEnv>,
    ) -> Self {
        let scale = env.as_ref().map_or(1.0, |e| e.surface_scale);
        let cfg = Self::config_for(env.as_ref(), scale);
        let renderer = env.as_ref().map(|env| {
            emuterra_termgpu::SoftwareRenderer::with_shared_faces(env.metrics, env.faces.clone())
        });
        let mut window = DialogWindow {
            owner,
            env,
            view,
            inputs: Vec::new(),
            owner_guard: None,
            last_outer: None,
            gfx: None,
            renderer,
            cfg,
            scale,
            size: (1, 1),
            cursor: None,
            hovered: None,
            pressed: None,
            cursor_icon: crate::splitter::PointerIcon::Default,
            mods: winit::keyboard::ModifiersState::empty(),
            focused: false,
            redraws: 0,
            frames: 0,
            icon_cache: HashMap::new(),
            work: None,
            by_person: false,
            requested: None,
            keep_inside_after_resize: false,
        };
        window.size = window.content_size();
        window
    }

    pub(crate) fn config_for(env: Option<&DialogEnv>, scale: f32) -> ChromeConfig {
        match env {
            Some(env) => crate::app::scaled_window(&env.settings, env.metrics, scale, env.zoom).1,
            None => ChromeConfig::from_settings(&emuterra_session::Settings::default()),
        }
    }

    /// The UI face the panel is measured and drawn with.
    fn font(&self) -> Option<&fontdue::Font> {
        self.env.as_ref().map(|e| e.faces.ui())
    }

    /// The terminal window that owns this dialog.
    pub fn owner(&self) -> Option<winit::window::WindowId> {
        self.owner
    }

    /// The snapshot the window shows.
    pub fn view(&self) -> &DialogView {
        &self.view
    }

    /// The client size, in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The chrome configuration at this window's own scale.
    pub fn config(&self) -> &ChromeConfig {
        &self.cfg
    }

    /// How many frames this window has painted.
    pub fn frames_painted(&self) -> u64 {
        self.frames
    }

    /// How many times this window asked for a frame.
    pub fn redraw_requests(&self) -> u64 {
        self.redraws
    }

    /// What the pointer is over.
    pub fn hovered(&self) -> Option<Hit> {
        self.hovered
    }

    /// The pointer's shape right now: the resize arrow over a table separator
    /// (and while one is being dragged), the I-beam over a text field and the
    /// hand over a link.
    pub fn pointer_shape(&self) -> crate::splitter::PointerIcon {
        use crate::splitter::PointerIcon;
        if matches!(self.pressed, Some(Hit::ModalColumnSeparator { .. }))
            || matches!(self.hovered, Some(Hit::ModalColumnSeparator { .. }))
        {
            return PointerIcon::ColResize;
        }
        match self.hovered {
            Some(Hit::ModalRow(row)) => match self.view.modal.rows.get(row) {
                Some(crate::modal::ModalRow::Input { .. })
                | Some(crate::modal::ModalRow::Tags { .. }) => PointerIcon::Text,
                Some(crate::modal::ModalRow::Link { .. })
                | Some(crate::modal::ModalRow::GroupAction { .. }) => PointerIcon::Hand,
                _ => PointerIcon::Default,
            },
            _ => PointerIcon::Default,
        }
    }

    fn sync_pointer_shape(&mut self) {
        let shape = self.pointer_shape();
        if shape == self.cursor_icon {
            return;
        }
        self.cursor_icon = shape;
        if let Some(gfx) = self.gfx.as_ref() {
            gfx.window.set_cursor(shape.winit_cursor());
        }
    }

    /// Where the column separators of the table's header are, as
    /// `(x of the separator, index of the column it ends, that column's width)`.
    pub fn table_separators(&self) -> Vec<(f32, usize, f32)> {
        self.table_header_geometry()
            .map(|geometry| geometry.separators)
            .unwrap_or_default()
    }

    /// The band of the table's header row in the client area.
    pub fn table_header_band(&self) -> Option<Band> {
        self.table_header_geometry().map(|geometry| geometry.band)
    }

    /// The natural width of every column of the table, in pixels.
    pub fn natural_column_widths(&self) -> Vec<f32> {
        let Some(font) = self.font() else {
            return Vec::new();
        };
        let m = crate::chrome::Measurer::new(font, self.cfg.font_px);
        let mm = crate::chrome::modal_measurer(&m, &self.cfg);
        crate::chrome::table_natural_columns(&self.view.modal.rows, &mm)
    }

    fn table_header_geometry(&self) -> Option<TableHeaderGeometry> {
        let font = self.font()?;
        let header = self
            .view
            .modal
            .rows
            .iter()
            .position(|r| matches!(r, crate::modal::ModalRow::ColumnHeader(_)))?;
        let m = crate::chrome::Measurer::new(font, self.cfg.font_px);
        let mm = crate::chrome::modal_measurer(&m, &self.cfg);
        let client = self.client();
        let l = crate::chrome::dialog_layout(client);
        crate::chrome::with_table_layout_policy(
            &self.view.modal.column_widths,
            self.view.modal.table_width,
            &self.view.modal.table_columns,
            || {
                crate::chrome::with_dialog_frame(
                    crate::chrome::PanelFrame::Window { client },
                    self.view.kind,
                    || {
                        let geo = crate::chrome::modal_geometry_with_help(
                            &l,
                            &self.cfg,
                            &m,
                            self.view.title.as_str(),
                            &self.view.modal.rows,
                            self.view.scroll.max(0.0).round() as usize,
                            None,
                            self.view.help_visible,
                        );
                        let band = crate::chrome::modal_row_band(&geo, &self.cfg, &mm, header)?;
                        let seps = crate::chrome::table_separators(
                            &self.view.modal.rows,
                            &mm,
                            &self.cfg,
                            &band,
                        );
                        Some(TableHeaderGeometry {
                            band,
                            separators: seps,
                        })
                    },
                )
            },
        )
    }

    /// The OS window, once the router opened it.
    pub fn window(&self) -> Option<&winit::window::Window> {
        self.gfx.as_ref().map(|g| g.window.as_ref())
    }

    /// Show a new snapshot of the panel.
    pub fn update(&mut self, view: DialogView) {
        let replaced =
            view.title != self.view.title || view.modal.help_kind() != self.view.modal.help_kind();
        let mut view = view;
        // An update carries the shown rows only; the other sections' rows that
        // sized the window at open still say how tall it must be and whether it
        // has anything that grows, so they are kept for the same panel.
        if !replaced && view.modal.measure_sections.is_empty() {
            view.modal.measure_sections = std::mem::take(&mut self.view.modal.measure_sections);
        }
        // A window that could be resized stays so for its life: the next step
        // of a flow may have no table, and a frame that comes and goes under
        // the pointer is worse than spare room.
        let was_resizable = self.view.modal.is_resizable();
        view.modal.keeps_resizable |= was_resizable;
        self.view = view;
        if !was_resizable && self.view.modal.is_resizable() {
            self.become_resizable();
        }
        self.refit(replaced);
        self.apply_min_size();
        self.refresh_hover();
        self.request_redraw();
    }

    /// Gives an open window its sizing frame and maximise button: the content
    /// that needs them came after the window was made.
    fn become_resizable(&self) {
        use winit::window::WindowButtons;
        if let Some(gfx) = self.gfx.as_ref() {
            gfx.window.set_resizable(true);
            gfx.window
                .set_enabled_buttons(WindowButtons::CLOSE | WindowButtons::MAXIMIZE);
            // Last: winit writes the whole style word again.
            crate::dialog_platform::apply_caption_style(&gfx.window, true);
        }
    }

    /// Follow the content: grow (never shrink on a small change) when the
    /// panel no longer fits, take the new natural size for a replaced panel
    /// (see [`size_after_update`]), and keep the window inside the work area.
    fn refit(&mut self, replaced: bool) {
        let target = size_after_update(
            self.size,
            self.content_size(),
            self.min_content_size(),
            replaced,
            self.by_person,
            self.work.map(|r| (r.w, r.h)),
        );
        if target == self.size {
            return;
        }
        self.size = target;
        if let Some(gfx) = self.gfx.as_mut() {
            let before = gfx.window.inner_size();
            self.requested = Some(target);
            let _ = gfx
                .window
                .request_inner_size(winit::dpi::PhysicalSize::new(target.0, target.1));
            let _ = gfx.surface.resize(target.0, target.1);
            // Keep the grown window inside the work area: up and left when it
            // would leave it.
            if let (Some(work), Ok(position)) = (self.work, gfx.window.outer_position()) {
                let outer = gfx.window.outer_size();
                let right = position.x + outer.width as i32 + target.0 as i32 - before.width as i32;
                let bottom =
                    position.y + outer.height as i32 + target.1 as i32 - before.height as i32;
                let x = position.x - (right - (work.x + work.w as i32)).max(0);
                let y = position.y - (bottom - (work.y + work.h as i32)).max(0);
                let (x, y) = (x.max(work.x), y.max(work.y));
                if (x, y) != (position.x, position.y) {
                    gfx.window
                        .set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
                }
            }
        }
        self.tell_owner_the_size();
        self.refresh_hover();
        self.request_redraw();
    }

    /// Moves the window back inside the work area when a scale change left part
    /// of it outside (the DPI proof found a 200 % dialog whose bottom edge was
    /// below the screen: the OS places it at the rectangle it suggested).
    fn keep_inside_work_area(&mut self) {
        if !self.keep_inside_after_resize {
            return;
        }
        let (Some(work), Some(gfx)) = (self.work, self.gfx.as_ref()) else {
            return;
        };
        let Ok(position) = gfx.window.outer_position() else {
            return;
        };
        let outer = gfx.window.outer_size();
        let x = position
            .x
            .min(work.x + work.w as i32 - outer.width as i32)
            .max(work.x);
        let y = position
            .y
            .min(work.y + work.h as i32 - outer.height as i32)
            .max(work.y);
        if (x, y) != (position.x, position.y) {
            gfx.window
                .set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
        }
    }

    /// Tell the OS the smallest size the person may drag the window to.
    /// A fixed window has no such limit to give: it cannot be resized at all.
    fn apply_min_size(&self) {
        let Some(gfx) = self.gfx.as_ref() else {
            return;
        };
        if !self.view.modal.is_resizable() {
            return;
        }
        let (w, h) = self.min_content_size();
        gfx.window
            .set_min_inner_size(Some(winit::dpi::PhysicalSize::new(w, h)));
    }

    /// What the person did in the window, **taken**.
    pub fn take_inputs(&mut self) -> Vec<DialogInput> {
        std::mem::take(&mut self.inputs)
    }

    fn request_redraw(&mut self) {
        self.redraws = self.redraws.saturating_add(1);
        if let Some(gfx) = self.gfx.as_ref() {
            gfx.window.request_redraw();
        }
    }

    /// The natural client size of the panel at this window's scale: its content's
    /// size, held to the kind's minimum width and, for a panel with a rail, its
    /// minimum height.
    pub fn content_size(&self) -> (u32, u32) {
        let (w, h) = self.sizes(self.work_size()).natural;
        (w.ceil() as u32, h.ceil() as u32)
    }

    /// The smallest client size at which every control stays reachable
    /// The content's minimum, never above the natural size.
    pub fn min_content_size(&self) -> (u32, u32) {
        let (w, h) = self.sizes(self.work_size()).min;
        (w.ceil() as u32, h.ceil() as u32)
    }

    fn work_size(&self) -> Option<(f32, f32)> {
        self.work.map(|r| (r.w as f32, r.h as f32))
    }

    /// Tell the window how much room the screen has: the natural size and
    /// the minimum are held inside it.
    pub fn set_work_area(&mut self, work: Option<(u32, u32)>) {
        self.work = work.map(|(w, h)| Rect { x: 0, y: 0, w, h });
    }

    fn sizes(&self, work: Option<(f32, f32)>) -> crate::chrome::DialogSizes {
        let (min_w, min_h) = self.view.kind.min_size();
        let Some(font) = self.font() else {
            let size = (min_w * self.scale, min_h * self.scale);
            return crate::chrome::DialogSizes {
                natural: size,
                min: size,
            };
        };
        let m = crate::chrome::Measurer::new(font, self.cfg.font_px);
        crate::chrome::dialog_sizes(&m, &self.cfg, &self.facts(), work)
    }

    /// The snapshot as the painter takes it.
    fn facts(&self) -> DialogFacts<'_> {
        DialogFacts {
            modal: &self.view.modal,
            // A panel without its own icon shows none: the title starts
            // at the content edge instead of a generic ball.
            icon: self.view.icon.unwrap_or(IconId(NO_ICON_NAME)),
            scroll: self.view.scroll,
            help_visible: self.view.help_visible,
            kind: self.view.kind,
            title: &self.view.title,
        }
    }

    /// The client band, in the window's own pixels.
    fn client(&self) -> Band {
        Band::at(0.0, 0.0, self.size.0 as f32, self.size.1 as f32)
    }

    /// Create the OS window and the CPU surface; answer the window's id.
    pub fn open_window(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
    ) -> Option<winit::window::WindowId> {
        self.env.as_ref()?;
        let owner = self.env.as_ref().and_then(|e| e.owner_window.clone());
        if let Some(work) = owner.as_deref().and_then(crate::dialog_platform::work_area) {
            self.work = Some(work);
        }
        let (size, position) = self.place(owner.as_deref());
        let spec = crate::window::DialogSpec {
            title: self.view.title.clone(),
            size,
            position,
            resizable: self.view.modal.is_resizable(),
            min_size: Some(self.min_content_size()),
            owner_hwnd: owner.as_deref().and_then(crate::window::hwnd_of),
        };
        let window = match event_loop.create_window(crate::window::dialog_attributes(&spec)) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                tracing::warn!("the dialog window could not be created: {error}");
                return None;
            }
        };
        let scale = window.scale_factor() as f32;
        let mut surface = match crate::software::SoftwareSurface::new(window.clone()) {
            Ok(surface) => surface,
            Err(error) => {
                tracing::warn!("the dialog window has no surface: {error}");
                return None;
            }
        };
        let inner = window.inner_size();
        let _ = surface.resize(inner.width, inner.height);
        let id = window.id();
        crate::theme::apply_frame_colour(&window, crate::theme::window_chrome().frame_rgb);
        if let Some(note) =
            crate::theme::apply_title_bar(&window, crate::theme::window_chrome().dark_title_bar)
        {
            tracing::warn!("{note}");
        }
        crate::file_dialog::remember_parent_of(&window);
        #[cfg(all(windows, feature = "test-hooks"))]
        if let Some(hwnd) = crate::window::hwnd_of(&window) {
            crate::dialog_test_hook::watch(hwnd);
        }
        self.owner_guard = owner.map(OwnerGuard::new);
        self.gfx = Some(Gfx { window, surface });
        if let Some(gfx) = self.gfx.as_ref() {
            crate::dialog_platform::apply_caption_style(
                &gfx.window,
                self.view.modal.is_resizable(),
            );
        }
        self.size = (inner.width.max(1), inner.height.max(1));
        if (scale - self.scale).abs() > f32::EPSILON {
            self.rescale(scale);
        }
        self.apply_min_size();
        self.tell_owner_the_size();
        self.request_redraw();
        Some(id)
    }

    /// Write this dialog's size and place under its kind, on close. The outer
    /// position is asked of the window when the platform can say, else the
    /// last `Moved` is used; a maximised or minimised window is not
    /// remembered (its size is not the person's choice of size).
    fn remember_place(&self) {
        let (Some(gfx), Some(path)) = (
            self.gfx.as_ref(),
            self.env.as_ref().and_then(|e| e.settings_path.as_deref()),
        ) else {
            return;
        };
        if gfx.window.is_maximized() || gfx.window.is_minimized().unwrap_or(false) {
            return;
        }
        let Some((x, y)) = gfx
            .window
            .outer_position()
            .ok()
            .map(|p| (p.x, p.y))
            .or(self.last_outer)
        else {
            return;
        };
        let inner = gfx.window.inner_size();
        write_dialog_place(
            path,
            self.view.modal.help_kind(),
            Rect {
                x,
                y,
                w: inner.width,
                h: inner.height,
            },
            gfx.window.scale_factor(),
        );
    }

    /// The window's size and place: the natural size, centred on the owner
    /// and kept inside the owner's monitor **work area** (the monitor minus the
    /// taskbar, from the platform: `GetMonitorInfo`'s `rcWork` on Windows).
    fn place(&self, owner: Option<&winit::window::Window>) -> ((u32, u32), Option<(i32, i32)>) {
        let Some(owner) = owner else {
            return (self.size, None);
        };
        let (Ok(position), Some(monitor)) = (owner.outer_position(), owner.current_monitor())
        else {
            return (self.size, None);
        };
        let area = crate::dialog_platform::work_area(owner).unwrap_or(Rect {
            x: monitor.position().x,
            y: monitor.position().y,
            w: monitor.size().width,
            h: monitor.size().height,
        });
        let sizes = self.sizes(Some((area.w as f32, area.h as f32)));
        let min = (sizes.min.0.ceil() as u32, sizes.min.1.ceil() as u32);
        let natural = (sizes.natural.0.ceil() as u32, sizes.natural.1.ceil() as u32);
        let outer = owner.outer_size();
        let owner_rect = Rect {
            x: position.x,
            y: position.y,
            w: outer.width,
            h: outer.height,
        };
        let displays: Vec<(crate::geometry::Display, f64)> = owner
            .available_monitors()
            .enumerate()
            .map(|(index, monitor)| {
                let display = crate::geometry::Display {
                    x: monitor.position().x,
                    y: monitor.position().y,
                    width: monitor.size().width,
                    height: monitor.size().height,
                    primary: index == 0,
                };
                (display, monitor.scale_factor())
            })
            .collect();
        let remembered = self
            .env
            .as_ref()
            .and_then(|e| e.settings_path.as_deref())
            .and_then(|path| restored_place(path, self.view.modal.help_kind(), &displays))
            // A fixed dialog keeps its natural size; only the place is remembered.
            .map(|saved| {
                if self.view.modal.is_resizable() {
                    saved
                } else {
                    Rect {
                        w: self.size.0,
                        h: self.size.1,
                        ..saved
                    }
                }
            });
        // The default size comes from the content, up to 90 % of the
        // monitor's work area. A size the person gave the window is theirs and
        // is only kept inside the display.
        let content = if remembered.is_some() {
            self.size
        } else {
            natural
        };
        let (size, position) = dialog_geometry(content, min, owner_rect, area, remembered);
        (size, Some(position))
    }

    fn rescale(&mut self, scale: f32) {
        self.scale = scale;
        self.cfg = Self::config_for(self.env.as_ref(), scale);
        self.apply_min_size();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.clear_icons();
        }
        self.icon_cache.clear();
    }

    /// A display-scale change: the same sizing as an open or an
    /// updated panel, at the new scale and the monitor's new work area.
    pub fn scale_factor_changed(&mut self, scale: f32) {
        let ratio = scale / self.scale.max(f32::EPSILON);
        // A window the person sized keeps its proportions at the new scale; one
        // they did not is refitted to the natural size by `refit` below.
        let kept = (
            (self.size.0 as f32 * ratio).round() as u32,
            (self.size.1 as f32 * ratio).round() as u32,
        );
        self.rescale(scale);
        let by_person = self.by_person;
        if let Some(gfx) = self.gfx.as_ref() {
            // A monitor or DPI change: the work area may differ too.
            if let Some(work) = crate::dialog_platform::work_area(&gfx.window) {
                self.work = Some(work);
            }
            let inner = gfx.window.inner_size();
            self.on_resized(inner.width, inner.height);
        }
        if by_person {
            self.size = kept;
        }
        // `replaced`: a window the person did not size takes the natural size at the
        // new scale, smaller as well as larger (a window moved from a 200 % monitor to a
        // 100 % one must not stay twice as big); one they sized keeps its proportions.
        self.refit(true);
        self.apply_min_size();
    }

    /// One window event for this dialog.
    pub fn on_event(&mut self, event: winit::event::WindowEvent) -> RoutedOutcome {
        use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent as E};
        match event {
            // The window stays until the owner's `Close`: the owner decides
            // what closing a panel means (it may refuse, or ask).
            E::CloseRequested => self.inputs.push(DialogInput::CloseRequested),
            E::Focused(focused) => {
                self.focused = focused;
                self.inputs.push(DialogInput::Focus(focused));
                self.request_redraw();
            }
            E::ModifiersChanged(mods) => self.mods = mods.state(),
            E::Moved(position) => {
                self.last_outer = Some((position.x, position.y));
                self.keep_inside_work_area();
            }
            E::Resized(size) => {
                self.on_resized(size.width, size.height);
                self.keep_inside_work_area();
            }
            E::ScaleFactorChanged {
                scale_factor,
                mut inner_size_writer,
            } => {
                self.scale_factor_changed(scale_factor as f32);
                self.keep_inside_after_resize = true;
                // The size the OS suggests is the old outer size multiplied, and
                // it can end below the window's own minimum (the key-batch dialog
                // lost a row at 150 %). The window's answer, never below its
                // minimum, is the size.
                let (min_w, min_h) = self.min_content_size();
                let size = (self.size.0.max(min_w), self.size.1.max(min_h));
                if inner_size_writer
                    .request_inner_size(winit::dpi::PhysicalSize::new(size.0, size.1))
                    .is_ok()
                {
                    self.size = size;
                    self.requested = Some(size);
                }
            }
            E::CursorMoved { position, .. } => self.on_cursor(position.x as f32, position.y as f32),
            E::CursorLeft { .. } => {
                self.cursor = None;
                self.hovered = None;
                self.sync_pointer_shape();
                self.request_redraw();
            }
            E::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => self.on_button(state == ElementState::Pressed),
            E::MouseWheel { delta, .. } => {
                let rows = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y,
                    MouseScrollDelta::PixelDelta(p) => {
                        -(p.y as f32) / self.cfg.tree_row_height.max(1.0)
                    }
                };
                if rows != 0.0 {
                    self.inputs.push(DialogInput::Scroll(rows));
                }
            }
            E::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    let key = crate::app::key_from(event.logical_key, self.mods);
                    self.inputs.push(DialogInput::Key(key));
                }
            }
            E::Ime(winit::event::Ime::Commit(text)) if !text.is_empty() => {
                self.inputs.push(DialogInput::Text(text));
            }
            E::RedrawRequested => {
                // The last look: the new size and place have both arrived by the
                // first frame after a scale change.
                self.keep_inside_work_area();
                self.keep_inside_after_resize = false;
                self.paint()
            }
            _ => {}
        }
        RoutedOutcome::Stay
    }

    /// Tell the owner the client size and scale it must lay the panel out in.
    fn tell_owner_the_size(&mut self) {
        self.inputs.push(DialogInput::Resize {
            width: self.size.0,
            height: self.size.1,
            scale: self.scale,
        });
    }

    fn on_resized(&mut self, width: u32, height: u32) {
        let size = (width.max(1), height.max(1));
        // A size this window did not ask for, after its first frame, is the
        // person's own (or a maximise): it is kept.
        if self.requested == Some(size) {
            self.requested = None;
        } else if size != self.size && (self.gfx.is_none() || self.frames > 0) {
            self.by_person = true;
        }
        self.size = size;
        self.tell_owner_the_size();
        if let Some(gfx) = self.gfx.as_mut() {
            let _ = gfx.surface.resize(self.size.0, self.size.1);
        }
        self.refresh_hover();
        self.request_redraw();
    }

    fn on_cursor(&mut self, x: f32, y: f32) {
        self.cursor = Some((x, y));
        let hit = self.hit_at(x, y);
        if self.hovered != Some(hit) {
            self.hovered = Some(hit);
            self.request_redraw();
        }
        self.sync_pointer_shape();
        // A move is only the owner's business while the button is down (a
        // field's selection drag or a column separator being dragged).
        if self.pressed.is_some() {
            self.request_redraw();
            self.inputs.push(DialogInput::Pointer {
                hit,
                x,
                y,
                kind: PointerKind::Move,
            });
        }
    }

    fn on_button(&mut self, pressed: bool) {
        let Some((x, y)) = self.cursor else {
            return;
        };
        let hit = self.hit_at(x, y);
        self.hovered = Some(hit);
        if pressed {
            self.pressed = Some(hit);
            self.inputs.push(DialogInput::Pointer {
                hit,
                x,
                y,
                kind: PointerKind::Press,
            });
        } else {
            self.pressed = None;
            self.inputs.push(DialogInput::Pointer {
                hit,
                x,
                y,
                kind: PointerKind::Release,
            });
        }
        self.sync_pointer_shape();
        self.request_redraw();
    }

    fn refresh_hover(&mut self) {
        if let Some((x, y)) = self.cursor {
            self.hovered = Some(self.hit_at(x, y));
        }
    }

    /// What the dialog's own hit map finds at the client point.
    pub fn hit_at(&self, x: f32, y: f32) -> Hit {
        let Some(font) = self.font() else {
            return Hit::Nothing;
        };
        let m = crate::chrome::Measurer::new(font, self.cfg.font_px);
        let client = self.client();
        let mut hits = crate::chrome::HitMap::blank(0.0, client);
        crate::chrome::hit_dialog(&m, &self.cfg, &self.facts(), client, &mut hits);
        hits.hit_test(x, y)
    }

    /// Paint the panel into a framebuffer of the window's size (the CPU
    /// surface presents it).
    pub fn render(&mut self) -> Option<emuterra_termgpu::Framebuffer> {
        // A handle to the shared faces (no copy): the borrow of the panel's font
        // must not hold `self` while the renderer is borrowed mutably.
        let faces = self.env.as_ref()?.faces.clone();
        let font = faces.ui();
        let cfg = self.cfg.clone();
        let tint_cfg = cfg.clone();
        let interaction = DialogInteraction {
            hovered: self.hovered,
            pressed: self.pressed,
        };
        let size = self.size;
        let client = self.client();
        let view = self.view.clone();
        let facts = DialogFacts {
            modal: &view.modal,
            icon: view.icon.unwrap_or(IconId(NO_ICON_NAME)),
            scroll: view.scroll,
            help_visible: view.help_visible,
            kind: view.kind,
            title: &view.title,
        };
        let cache = &mut self.icon_cache;
        let renderer = self.renderer.as_mut()?;
        let mut resolve = |id: IconId, px: u32| {
            if let Some(hit) = cache.get(&(id, px)) {
                return Some(*hit);
            }
            let entry = crate::icons::manifest().get(id).copied()?;
            let image =
                crate::icons::rasterize(id, px, crate::icons::tint_of(&tint_cfg, entry.tint))
                    .ok()?;
            let handle = renderer.put_icon(&image);
            cache.insert((id, px), handle);
            Some(handle)
        };
        let m = crate::chrome::Measurer::new(font, cfg.font_px);
        let mut chrome = emuterra_termgpu::pipeline::Chrome::plain(cfg.surface_2, m.px, m.px, 1, 1);
        chrome.size = (size.0 as f32, size.1 as f32);
        chrome.font_px = m.px;
        crate::chrome::paint_dialog(
            &m,
            &mut chrome,
            &cfg,
            client,
            &facts,
            &interaction,
            &mut resolve,
        );
        let frame = emuterra_termgpu::SoftwareFrame {
            size,
            origin: (0.0, 0.0),
            background: chrome.background,
            cursor_rects: &[],
        };
        Some(renderer.render_window_grids(&[], &frame, &chrome))
    }

    fn paint(&mut self) {
        let Some(frame) = self.render() else {
            return;
        };
        if let Some(gfx) = self.gfx.as_mut() {
            if let Err(error) = gfx.surface.present(&frame) {
                tracing::warn!("the dialog window could not present a frame: {error}");
                return;
            }
        }
        self.frames = self.frames.saturating_add(1);
    }

    /// The dialog's tick and the deadline it wants. A dialog with nothing to
    /// animate wants none: it wakes for events only.
    pub fn on_about_to_wait(&mut self) -> Option<Instant> {
        None
    }
}

impl Drop for DialogWindow {
    fn drop(&mut self) {
        // Native file pickers parent to the owner again, then the fields drop:
        // the owner is enabled (guard) before the dialog window is destroyed.
        if self.gfx.is_some() {
            self.remember_place();
            if let Some(owner) = self.env.as_ref().and_then(|e| e.owner_window.as_ref()) {
                crate::file_dialog::remember_parent_of(owner);
            }
        }
    }
}
