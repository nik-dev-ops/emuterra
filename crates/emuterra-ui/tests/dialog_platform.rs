//! **The dialog window's platform half**: which attributes a dialog is created
//! with on each platform, where it is put and how big it is, and the owner
//! window's enabled/disabled sequence. The attributes are read through the
//! `DialogSink` trait (winit's `WindowAttributes` hides its platform half), and
//! the owner through `OwnerControl`, so no window is needed.

use std::sync::{Arc, Mutex};

use emuterra_ui::dialog_window::{dialog_geometry, OwnerControl, OwnerGuard, Rect};
use emuterra_ui::window::{dialog_attributes_into, DialogSink, DialogSpec};

/// A sink that records the calls it was given, in order.
#[derive(Default)]
struct Recorded(Vec<String>);

impl DialogSink for Recorded {
    fn title(mut self, title: &str) -> Self {
        self.0.push(format!("title {title}"));
        self
    }
    fn size(mut self, size: (u32, u32)) -> Self {
        self.0.push(format!("size {}x{}", size.0, size.1));
        self
    }
    fn position(mut self, position: (i32, i32)) -> Self {
        self.0
            .push(format!("position {},{}", position.0, position.1));
        self
    }
    fn resizable(mut self, resizable: bool) -> Self {
        self.0.push(format!("resizable {resizable}"));
        self
    }
    fn min_size(mut self, size: (u32, u32)) -> Self {
        self.0.push(format!("min_size {}x{}", size.0, size.1));
        self
    }
    fn buttons(mut self, close: bool, maximize: bool, minimize: bool) -> Self {
        self.0.push(format!(
            "buttons close={close} max={maximize} min={minimize}"
        ));
        self
    }
    fn icon(mut self) -> Self {
        self.0.push("icon".into());
        self
    }
    fn owner_hwnd(mut self, hwnd: isize) -> Self {
        self.0.push(format!("owner {hwnd}"));
        self
    }
    fn skip_taskbar(mut self) -> Self {
        self.0.push("skip_taskbar".into());
        self
    }
    fn x11_dialog(mut self) -> Self {
        self.0.push("x11_dialog".into());
        self
    }
}

fn spec(resizable: bool) -> DialogSpec {
    DialogSpec {
        title: "Delete host lab-1".into(),
        size: (480, 240),
        position: Some((360, 330)),
        resizable,
        min_size: Some((400, 200)),
        owner_hwnd: Some(4242),
    }
}

#[test]
fn every_dialog_has_the_panels_title_size_position_and_icon() {
    let calls = dialog_attributes_into(Recorded::default(), &spec(false)).0;
    for wanted in [
        "title Delete host lab-1",
        "size 480x240",
        "position 360,330",
        "resizable false",
        "icon",
    ] {
        assert!(calls.iter().any(|c| c == wanted), "{wanted} in {calls:?}");
    }
}

#[cfg(windows)]
#[test]
fn on_windows_a_dialog_is_owned_and_has_no_taskbar_entry() {
    let calls = dialog_attributes_into(Recorded::default(), &spec(false)).0;
    assert!(calls.contains(&"owner 4242".to_string()), "{calls:?}");
    assert!(calls.contains(&"skip_taskbar".to_string()), "{calls:?}");
    assert!(!calls.contains(&"x11_dialog".to_string()), "{calls:?}");
}

#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn on_x11_a_dialog_has_the_dialog_window_type() {
    let calls = dialog_attributes_into(Recorded::default(), &spec(false)).0;
    assert!(calls.contains(&"x11_dialog".to_string()), "{calls:?}");
    assert!(!calls.iter().any(|c| c.starts_with("owner")), "{calls:?}");
}

#[test]
fn a_fixed_dialog_has_neither_maximise_nor_minimise_and_a_resizable_one_has_maximise() {
    let fixed = dialog_attributes_into(Recorded::default(), &spec(false)).0;
    assert!(
        fixed.contains(&"buttons close=true max=false min=false".to_string()),
        "{fixed:?}"
    );
    let resizable = dialog_attributes_into(Recorded::default(), &spec(true)).0;
    assert!(
        resizable.contains(&"buttons close=true max=true min=false".to_string()),
        "{resizable:?}"
    );
}

fn rect(x: i32, y: i32, w: u32, h: u32) -> Rect {
    Rect { x, y, w, h }
}

#[test]
fn a_dialog_is_centred_on_its_owner() {
    let (size, position) = dialog_geometry(
        (480, 240),
        (420, 200),
        rect(100, 100, 1000, 700),
        rect(0, 0, 1920, 1080),
        None,
    );
    assert_eq!(size, (480, 240));
    assert_eq!(position, (360, 330));
}

#[test]
fn a_dialog_never_leaves_the_screen_and_never_goes_below_its_minimum_when_it_fits() {
    // Content bigger than the screen: the screen wins.
    let area = rect(0, 0, 1920, 1000);
    let (size, position) =
        dialog_geometry((3000, 2000), (760, 560), rect(0, 0, 800, 600), area, None);
    assert_eq!(size, (1920, 1000));
    assert_eq!(position, (0, 0));

    // Content smaller than the minimum: the minimum wins.
    let (size, _) = dialog_geometry((300, 100), (760, 560), rect(0, 0, 1920, 1000), area, None);
    assert_eq!(size, (760, 560));

    // An owner near the right edge: the dialog is pushed back inside.
    let (size, position) = dialog_geometry(
        (480, 240),
        (420, 200),
        rect(1800, 900, 400, 300),
        area,
        None,
    );
    assert!(
        position.0 >= 0 && position.0 + size.0 as i32 <= 1920,
        "{position:?}"
    );
    assert!(
        position.1 >= 0 && position.1 + size.1 as i32 <= 1000,
        "{position:?}"
    );
}

#[test]
fn a_remembered_place_is_used_and_clamped_to_the_screen() {
    let area = rect(0, 0, 1920, 1000);
    let (size, position) = dialog_geometry(
        (480, 240),
        (420, 200),
        rect(0, 0, 800, 600),
        area,
        Some(rect(500, 400, 520, 300)),
    );
    assert_eq!((size, position), ((520, 300), (500, 400)));

    // Remembered on a monitor that is gone: clamped back inside.
    let (size, position) = dialog_geometry(
        (480, 240),
        (420, 200),
        rect(0, 0, 800, 600),
        area,
        Some(rect(5000, 4000, 520, 300)),
    );
    assert!(position.0 + size.0 as i32 <= 1920 && position.1 + size.1 as i32 <= 1000);
}

/// An owner that records every enable and disable, and what happens after.
#[derive(Clone, Default)]
struct FakeOwner(Arc<Mutex<Vec<String>>>);

impl OwnerControl for FakeOwner {
    fn set_enabled(&self, enabled: bool) {
        self.0
            .lock()
            .expect("log")
            .push(if enabled { "enable" } else { "disable" }.into());
    }
}

/// A fake dialog: its guard is declared **before** the thing that stands for
/// the OS window, so the guard drops first.
struct FakeDialog {
    _guard: OwnerGuard<FakeOwner>,
    _window: Destroyed,
}

struct Destroyed(Arc<Mutex<Vec<String>>>);
impl Drop for Destroyed {
    fn drop(&mut self) {
        self.0.lock().expect("log").push("destroy".into());
    }
}

#[test]
fn the_owner_is_disabled_while_the_dialog_is_open_and_enabled_before_it_is_destroyed() {
    let owner = FakeOwner::default();
    let log = owner.0.clone();

    let dialog = FakeDialog {
        _guard: OwnerGuard::new(owner),
        _window: Destroyed(log.clone()),
    };
    assert_eq!(*log.lock().expect("log"), vec!["disable"]);
    drop(dialog);

    assert_eq!(
        *log.lock().expect("log"),
        vec!["disable", "enable", "destroy"]
    );
}

#[test]
fn the_owner_is_enabled_again_when_the_dialog_panics() {
    let owner = FakeOwner::default();
    let log = owner.0.clone();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _dialog = FakeDialog {
            _guard: OwnerGuard::new(owner),
            _window: Destroyed(log.clone()),
        };
        panic!("the dialog failed");
    }));

    assert!(result.is_err());
    assert_eq!(
        *log.lock().expect("log"),
        vec!["disable", "enable", "destroy"]
    );
}

#[test]
fn releasing_the_guard_twice_enables_the_owner_once() {
    let owner = FakeOwner::default();
    let log = owner.0.clone();
    let mut guard = OwnerGuard::new(owner);

    guard.release();
    guard.release();
    drop(guard);

    assert_eq!(*log.lock().expect("log"), vec!["disable", "enable"]);
}

// ---- the remembered size and place of each kind ----

use emuterra_ui::dialog_window::{
    read_dialog_geometry, read_ui_state, remembered_rect, write_dialog_geometry, write_ui_state,
};
use emuterra_ui::geometry::Display;

fn a_settings_path() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    (dir, path)
}

#[test]
fn a_remembered_place_round_trips_per_kind() {
    let (_dir, path) = a_settings_path();
    assert_eq!(read_dialog_geometry(&path, "editor"), None, "no file yet");

    write_dialog_geometry(&path, "editor", rect(40, 50, 900, 640));
    write_dialog_geometry(&path, "prompt", rect(-10, 20, 480, 240));

    assert_eq!(
        read_dialog_geometry(&path, "editor"),
        Some(rect(40, 50, 900, 640))
    );
    assert_eq!(
        read_dialog_geometry(&path, "prompt"),
        Some(rect(-10, 20, 480, 240)),
        "a second kind does not replace the first, and negative places are kept"
    );
}

#[test]
fn an_unknown_kind_and_a_damaged_entry_are_ignored() {
    let (_dir, path) = a_settings_path();
    std::fs::write(
        path.with_file_name("ui-state.json"),
        r#"{"dialog_geometry":{"editor":{"w":900,"h":"tall","x":1,"y":2},"prompt":7}}"#,
    )
    .expect("the state file");

    assert_eq!(read_dialog_geometry(&path, "wizard"), None, "unknown kind");
    assert_eq!(
        read_dialog_geometry(&path, "editor"),
        None,
        "not four integers"
    );
    assert_eq!(read_dialog_geometry(&path, "prompt"), None, "not an object");

    std::fs::write(path.with_file_name("ui-state.json"), "not json").expect("the state file");
    assert_eq!(
        read_dialog_geometry(&path, "editor"),
        None,
        "not JSON at all"
    );
}

#[test]
fn the_geometry_and_the_help_overrides_share_the_file_without_losing_each_other() {
    let (_dir, path) = a_settings_path();
    std::fs::write(
        path.with_file_name("ui-state.json"),
        r#"{"editor":false,"info":true}"#,
    )
    .expect("an older state file: help overrides only");

    write_dialog_geometry(&path, "editor", rect(1, 2, 700, 500));
    let state = read_ui_state(&path);
    assert_eq!(state["editor"], serde_json::json!(false));
    assert_eq!(state["info"], serde_json::json!(true));

    // The help overrides are rewritten (a toggle): the geometry stays.
    let mut next = state.clone();
    next.insert("editor".into(), serde_json::json!(true));
    write_ui_state(&path, &next);
    assert_eq!(
        read_dialog_geometry(&path, "editor"),
        Some(rect(1, 2, 700, 500))
    );
}

fn display(x: i32, y: i32, width: u32, height: u32, primary: bool) -> Display {
    Display {
        x,
        y,
        width,
        height,
        primary,
    }
}

#[test]
fn a_remembered_place_off_every_display_comes_back_to_the_primary_one() {
    let displays = [display(0, 0, 1920, 1080, true)];

    // On a display: kept.
    assert_eq!(
        remembered_rect(rect(100, 100, 800, 600), &displays),
        Some(rect(100, 100, 800, 600))
    );
    // A monitor that is gone: the primary display's origin, size kept.
    assert_eq!(
        remembered_rect(rect(4000, 3000, 800, 600), &displays),
        Some(rect(0, 0, 800, 600))
    );
    // Bigger than the display: the size is clamped.
    let clamped = remembered_rect(rect(0, 0, 5000, 5000), &displays).expect("placed");
    assert!(clamped.w <= 1920 && clamped.h <= 1080, "{clamped:?}");
    // Nothing to place on.
    assert_eq!(remembered_rect(rect(0, 0, 800, 600), &[]), None);
}

/// A resizable dialog carries its minimum size to the platform; a fixed
/// one has none to give.
#[test]
fn a_resizable_dialog_has_a_minimum_size_and_a_fixed_one_has_none() {
    let resizable = dialog_attributes_into(Recorded::default(), &spec(true)).0;
    assert!(
        resizable.iter().any(|c| c == "min_size 400x200"),
        "{resizable:?}"
    );
    let fixed = dialog_attributes_into(Recorded::default(), &spec(false)).0;
    assert!(
        !fixed.iter().any(|c| c.starts_with("min_size")),
        "{fixed:?}"
    );
}

/// A dialog's caption has no minimise button (the style bit is cleared,
/// not only greyed out), and no maximise button when it is fixed.
#[test]
fn the_caption_style_clears_minimise_and_maximise_when_fixed() {
    use emuterra_ui::dialog_platform::{dialog_caption_style, WS_MAXIMIZEBOX, WS_MINIMIZEBOX};
    let all = WS_MINIMIZEBOX | WS_MAXIMIZEBOX | 0x00C0_0000;
    let fixed = dialog_caption_style(all, false);
    assert_eq!(fixed & (WS_MINIMIZEBOX | WS_MAXIMIZEBOX), 0);
    assert_eq!(fixed & 0x00C0_0000, 0x00C0_0000, "the caption itself stays");
    let resizable = dialog_caption_style(all, true);
    assert_eq!(resizable & WS_MINIMIZEBOX, 0);
    assert_eq!(resizable & WS_MAXIMIZEBOX, WS_MAXIMIZEBOX);
}

/// A size is kept in proportion to the display it opens on; an entry without a
/// scale keeps its pixels.
#[test]
fn a_remembered_size_follows_the_scale_of_its_display() {
    use emuterra_ui::dialog_window::{restored_place, write_dialog_place};
    let dir = tempfile::tempdir().expect("a temp dir");
    let settings = dir.path().join("settings.toml");
    let display = |x: i32, primary: bool| emuterra_ui::geometry::Display {
        x,
        y: 0,
        width: 3840,
        height: 2160,
        primary,
    };
    let displays = [(display(0, true), 1.0), (display(3840, false), 2.0)];
    let at = |x: i32, w: u32, h: u32| emuterra_ui::dialog_window::Rect { x, y: 100, w, h };

    // Sized on the second display, opened again there and on the first.
    write_dialog_place(&settings, "a", at(4000, 1600, 1200), 2.0);
    assert_eq!(
        restored_place(&settings, "a", &displays),
        Some(at(4000, 1600, 1200))
    );
    assert_eq!(
        restored_place(&settings, "a", &displays[..1]).map(|r| (r.w, r.h)),
        Some((800, 600)),
        "half the scale, half the pixels"
    );
    write_dialog_place(&settings, "b", at(100, 800, 600), 1.0);
    assert_eq!(
        restored_place(&settings, "b", &[(display(0, true), 1.5)]).map(|r| (r.w, r.h)),
        Some((1200, 900))
    );

    // An entry written before the scale was kept.
    write_dialog_geometry(&settings, "old", at(100, 800, 600));
    assert_eq!(
        restored_place(&settings, "old", &displays),
        Some(at(100, 800, 600))
    );
}
