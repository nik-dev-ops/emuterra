//! The window's own last state.
//!
//! ## What this file proves
//!
//! 1. `a_size_of_zero_is_ignored` — a window closed while minimised stores a
//!    size of zero, and a zero-sized window is not restored.
//! 2. `a_size_bigger_than_the_display_is_clamped` — a stored `1920×1200` on a
//!    `1280×800` display is made to fit, and is never zero.
//! 3. `a_clamp_is_never_zero` — a display that reports a size of zero still
//!    gives a one-pixel window, which is the only shape that exercises the
//!    "never zero" half of the clamp.
//! 4. `a_position_off_every_display_is_moved_back` — a stored corner that lands
//!    inside no display comes back inside one.
//! 5. `a_position_on_a_display_that_is_gone_falls_back_to_the_primary` — the
//!    display the window was on was unplugged, so the primary one answers.
//! 6. `the_primary_display_answers_when_several_could` — every display could
//!    receive a window whose corner is on none of them, and the primary one
//!    does — with the secondary display first in the list.
//! 7. `the_size_is_clamped_to_the_display_the_corner_is_on` — the corner is on
//!    a non-primary display and the clamp uses **that** display's size.
//! 8. `a_position_inside_a_display_is_kept` — where the person left the window
//!    is where it comes back, to the pixel.
//! 9. `a_maximised_window_is_remembered_as_maximised` — the flag survives the
//!    file.
//! 10. `the_round_trip_is_equal_and_the_file_is_private` — what was written is
//!     read back equal, and the file is not world-readable.
//! 11. `a_missing_file_is_no_geometry` — a program that has never run has no
//!     file, and that is not a fault.
//! 12. `a_file_that_cannot_be_read_is_reported` — a file that is there and
//!     cannot be looked at is an error, not "the first run".
//! 13. `a_file_that_does_not_parse_is_set_aside` — a broken file is renamed and
//!     reported, and the bytes are still there.
//! 14. `the_window_reads_the_stored_geometry_and_writes_it_back` — a **real**
//!     software window opens at the stored size and place, is moved back to the
//!     primary display when the stored corner is on none, and writes its own
//!     geometry when it closes, so the next window opens where it was.
//!
//! The rules are **pure**: the displays are an argument, so a test gives them a
//! display that is not on this machine and a window that is zero pixels wide. A
//! rule that needed a real screen to test is a rule that would never be tested.
//!
//! Test 14 is the exception, and deliberately: it asks the **window** whether
//! it uses the rules, and that question needs a window. It runs against the
//! CPU-drawn window and is Linux-only, because it pins the X11
//! display so a position is one the server honours.

use std::path::{Path, PathBuf};

use emuterra_ui::geometry::{
    placement, read, write, Display, GeometryError, Placement, Position, WindowGeometry,
};

#[path = "support/private_display.rs"]
mod private_display;

/// The display the tests place windows on.
fn a_display() -> Display {
    Display {
        x: 0,
        y: 0,
        width: 1280,
        height: 800,
        primary: true,
    }
}

/// A window big enough to see and inside [`a_display`].
fn a_geometry() -> WindowGeometry {
    WindowGeometry {
        width: 1024,
        height: 720,
        position: Some(Position { x: 100, y: 80 }),
        maximised: false,
    }
}

/// The position a placement asks for, for the rules that have one.
fn placed_position(placed: &Placement) -> Position {
    placed
        .position
        .expect("a stored position gives a placement with one")
}

/// Whether a window's top-left corner is inside `display`.
///
/// `i64` like the implementation: the rule adds a display's origin to its size
/// to find the far edge, and a virtual desktop's coordinates can overflow `i32`.
fn inside(display: &Display, x: i32, y: i32) -> bool {
    let right = i64::from(display.x) + i64::from(display.width);
    let bottom = i64::from(display.y) + i64::from(display.height);
    i64::from(x) >= i64::from(display.x)
        && i64::from(x) < right
        && i64::from(y) >= i64::from(display.y)
        && i64::from(y) < bottom
}

/// A temporary directory with a `window.toml` path in it.
fn a_file() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("window.toml");
    (dir, path)
}

#[test]
fn a_size_of_zero_is_ignored() {
    let zero_width = WindowGeometry {
        width: 0,
        ..a_geometry()
    };
    assert!(
        placement(&zero_width, &[a_display()]).is_none(),
        "a zero width must leave the window to the OS"
    );
    let zero_height = WindowGeometry {
        height: 0,
        ..a_geometry()
    };
    assert!(
        placement(&zero_height, &[a_display()]).is_none(),
        "a zero height must leave the window to the OS"
    );
}

#[test]
fn a_size_bigger_than_the_display_is_clamped() {
    let geometry = WindowGeometry {
        width: 1920,
        height: 1200,
        position: Some(Position { x: 0, y: 0 }),
        ..a_geometry()
    };
    let placed = placement(&geometry, &[a_display()]).expect("a placement");
    assert_eq!((placed.width, placed.height), (1280, 800));
    assert!(
        placed.width > 0 && placed.height > 0,
        "a clamped window is never zero: {placed:?}"
    );
}

#[test]
fn a_clamp_is_never_zero() {
    // A display that reports a size of zero is the shape `.max(1)` exists for:
    // with any real display `min` already decides, so this is the only case in
    // which the "never zero" half of the rule can fail.
    let empty = Display {
        width: 0,
        height: 0,
        ..a_display()
    };
    let placed = placement(&a_geometry(), &[empty]).expect("a placement");
    assert_eq!(
        (placed.width, placed.height),
        (1, 1),
        "a clamp of zero is one pixel, not nothing"
    );
}

#[test]
fn a_position_off_every_display_is_moved_back() {
    let geometry = WindowGeometry {
        position: Some(Position { x: 4000, y: 3000 }),
        ..a_geometry()
    };
    let placed = placement(&geometry, &[a_display()]).expect("a placement");
    let display = a_display();
    let at = placed_position(&placed);
    assert!(
        inside(&display, at.x, at.y),
        "({}, {}) is not inside the display: {placed:?}",
        at.x,
        at.y
    );
}

#[test]
fn a_position_on_a_display_that_is_gone_falls_back_to_the_primary() {
    // The window was on the second display, at `(2000, 100)`, and that display
    // is no longer in the list — it was unplugged.
    let geometry = WindowGeometry {
        position: Some(Position { x: 2000, y: 100 }),
        ..a_geometry()
    };
    let primary = a_display();
    let placed = placement(&geometry, &[primary]).expect("a placement");
    let at = placed_position(&placed);
    assert_eq!(
        (at.x, at.y),
        (primary.x, primary.y),
        "a gone display's window falls back to the primary display's origin"
    );
}

#[test]
fn the_primary_display_answers_when_several_could() {
    // The corner is on none of them, so every display could receive the
    // window; the primary one is the one that does. The secondary display is
    // **first in the list and not primary**, so a rule that took the first
    // display would answer with the wrong origin.
    let primary = a_display();
    let second = Display {
        x: 1280,
        primary: false,
        ..a_display()
    };
    let geometry = WindowGeometry {
        position: Some(Position { x: 4000, y: 3000 }),
        ..a_geometry()
    };
    let placed = placement(&geometry, &[second, primary]).expect("a placement");
    let at = placed_position(&placed);
    assert_eq!(
        (at.x, at.y),
        (primary.x, primary.y),
        "the primary display answers, not the first display in the list"
    );
}

#[test]
fn the_size_is_clamped_to_the_display_the_corner_is_on() {
    // The corner is inside the **secondary** display — first in the list, not
    // primary — and the stored size is bigger than it. The clamp must use the
    // display the corner is on, not the primary one.
    let primary = a_display();
    let second = Display {
        x: 1280,
        width: 800,
        height: 600,
        primary: false,
        ..a_display()
    };
    let geometry = WindowGeometry {
        width: 1920,
        height: 1200,
        position: Some(Position { x: 1300, y: 100 }),
        ..a_geometry()
    };
    let placed = placement(&geometry, &[second, primary]).expect("a placement");
    assert_eq!(
        placed.position, geometry.position,
        "a corner inside a display is kept"
    );
    assert_eq!(
        (placed.width, placed.height),
        (800, 600),
        "the clamp uses the display the corner is on"
    );
}

#[test]
fn a_position_inside_a_display_is_kept() {
    let geometry = a_geometry();
    let placed = placement(&geometry, &[a_display()]).expect("a placement");
    assert_eq!(placed.position, geometry.position);
    assert_eq!(
        (placed.width, placed.height),
        (geometry.width, geometry.height)
    );
}

#[test]
fn a_geometry_without_a_position_keeps_its_size_on_the_primary_display() {
    // Wayland: the client may not ask where its window is, so the geometry
    // holds no position. The **size** is still the part a Wayland client can
    // know and the part the person asked to remember; it is clamped to the
    // primary display, and the OS is left to place the window.
    let primary = a_display();
    let second = Display {
        x: 1280,
        width: 800,
        height: 600,
        primary: false,
        ..a_display()
    };
    let geometry = WindowGeometry {
        width: 1920,
        height: 1200,
        position: None,
        ..a_geometry()
    };
    let placed = placement(&geometry, &[second, primary]).expect("a placement");
    assert_eq!(
        (placed.width, placed.height),
        (1280, 800),
        "the size is clamped to the primary display"
    );
    assert_eq!(
        placed.position, None,
        "no position was stored, so none is invented"
    );
}

#[test]
fn a_maximised_window_is_remembered_as_maximised() {
    let (_dir, path) = a_file();
    let geometry = WindowGeometry {
        maximised: true,
        ..a_geometry()
    };
    write(&path, &geometry).expect("the geometry is written");
    let read_back = read(&path).expect("the geometry is read").expect("a file");
    assert!(read_back.maximised);
}

#[test]
fn the_round_trip_is_equal_and_the_file_is_private() {
    let (_dir, path) = a_file();
    let geometry = a_geometry();
    write(&path, &geometry).expect("the geometry is written");
    let read_back = read(&path).expect("the geometry is read").expect("a file");
    assert_eq!(read_back, geometry);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mode = std::fs::metadata(&path)
            .expect("the file's metadata")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o077,
            0,
            "the geometry file must not be readable by anyone else: {mode:o}"
        );
    }
}

#[test]
fn a_missing_file_is_no_geometry() {
    let (_dir, path) = a_file();
    assert_eq!(
        read(&path).expect("a missing file is not a fault"),
        None,
        "a program that has never run has no geometry"
    );
}

#[test]
fn a_file_that_cannot_be_read_is_reported() {
    // A directory where the file should be: there, and not readable as a file.
    // What matters is that this is **not** answered with `None` — "the first
    // run" would discard the stored geometry at the next write.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let error = read(dir.path()).expect_err("a directory is not a geometry file");
    assert!(
        matches!(error, GeometryError::Io { .. }),
        "a file that cannot be looked at is an I/O error, and it was {error:?}"
    );
}

#[test]
fn a_file_that_does_not_parse_is_set_aside() {
    let (_dir, path) = a_file();
    std::fs::write(&path, "this is not a geometry\n").expect("a broken file");

    let error = read(&path).expect_err("a broken file is reported");
    let set_aside = match error {
        GeometryError::Parse { path, .. } => path,
        other => panic!("a broken file must be a parse error, and it was {other:?}"),
    };

    assert!(
        !path.exists(),
        "the broken file is not left where it would be read again"
    );
    assert!(
        set_aside.exists(),
        "the bytes are kept at {}",
        set_aside.display()
    );
    assert!(
        file_name(&set_aside).contains(".bad-"),
        "the set-aside file is named after the moment: {}",
        set_aside.display()
    );
}

/// A path's file name, for an assertion about the set-aside name.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The window's own half of the feature, against a **real** window.
///
/// ## Why this is one test and not three
///
/// Winit allows **exactly one event loop per process** (`EVENT_LOOP_CREATED` is
/// a process-wide flag), so a second `#[test]` that built a window would fail
/// with *"EventLoop can't be recreated"* — a red test about winit, not about
/// the window.
///
/// 1. a stored corner that is on no display opens the window on the primary
///    display;
/// 2. a stored geometry on a display that has room opens the window at that
///    size and place;
/// 3. a window that is asked to close writes its geometry — after the test has
///    moved and resized it, so the file must have changed — and the next
///    window opens where the first one was left, at its size;
/// 4. a window that **quits** (`Ctrl+Q`'s arm) writes the same fact before it
///    drops the window.
///
/// ## Why the test brings its own display
///
/// Because a **window manager** is entitled to place a new window wherever it
/// likes, and several do: a request of `(40, 50)` is observable as `(67, 50)`
/// under this machine's `:0`, and the number is not stable between runs. The
/// claim under test is the window's **own request**, so the test runs on a
/// private `Xvfb` with **no window manager** — the same server `ci/test.sh`
/// starts for the other window test — and `build_event_loop_with(X11)` names
/// that backend even though this machine also has `WAYLAND_DISPLAY` set. The
/// window is still the **CPU-drawn** one : the software path is
/// the path this machine can create in a test, and the geometry is above the
/// backing's sum type — both paths have a platform window.
#[cfg(target_os = "linux")]
mod a_real_window {

    use emuterra_termgpu::pipeline::Faces;
    use emuterra_termgpu::RenderMetrics;
    use emuterra_ui::app::{Action, Bindings};
    use emuterra_ui::chrome::ChromeConfig;
    use emuterra_ui::geometry::{self, Position, WindowGeometry};
    use emuterra_ui::session::Session;
    use emuterra_ui::window::{DisplayBackend, Window};
    use emuterra_ui::windows::Windows;
    use emuterra_ui::TerminalApp;

    /// A size and a place, as read back from a live window.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct SizeAndPlace {
        width: u32,
        height: u32,
        x: i32,
        y: i32,
    }

    impl SizeAndPlace {
        fn of(window: &Window) -> Self {
            let geometry = window
                .geometry()
                .expect("the platform answered where the window is");
            let position = geometry
                .position
                .expect("this platform answered where the window is");
            SizeAndPlace {
                width: geometry.width,
                height: geometry.height,
                x: position.x,
                y: position.y,
            }
        }
    }

    /// What the probe saw, carried out of the event loop.
    struct Answer {
        /// The window whose stored corner was on no display.
        off_display: SizeAndPlace,
        /// The primary display's origin, which the off-display window must use.
        primary: (i32, i32),
        /// The window created at the stored geometry.
        first: SizeAndPlace,
        /// The same window after the test moved it, which is what the close
        /// must write.
        moved: SizeAndPlace,
        /// The window created for the **Quit** arm, after the test moved it.
        quit_moved: SizeAndPlace,
        /// The file after the Quit arm ran.
        quit_saved: WindowGeometry,
        /// The window created from the file the close wrote.
        reopened: SizeAndPlace,
        /// The geometry the close wrote, read back before the file changes.
        saved: WindowGeometry,
    }

    struct Probe {
        metrics: RenderMetrics,
        faces: Faces,
        answer: Option<Answer>,
    }

    impl winit::application::ApplicationHandler for Probe {
        fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
            let path = emuterra_session::paths::Paths::resolve().window_geometry_file();

            // (1) A corner on no display is moved back to the primary display.
            let nowhere = WindowGeometry {
                width: 700,
                height: 500,
                position: Some(Position { x: 4000, y: 3000 }),
                maximised: false,
            };
            geometry::write(&path, &nowhere).expect("the stored geometry");
            let off_display = Window::new(event_loop, "emuterra", self.metrics, self.faces.clone())
                .expect("the CPU-drawn window opens");
            let off_display_size = SizeAndPlace::of(&off_display);
            let primary_monitor = event_loop
                .primary_monitor()
                .expect("this display has a primary monitor");
            let primary = primary_monitor.position();

            // (2) A geometry that fits its display is the one the window opens
            // with.
            let room = WindowGeometry {
                width: 800,
                height: 600,
                position: Some(Position { x: 40, y: 50 }),
                maximised: false,
            };
            geometry::write(&path, &room).expect("the stored geometry");
            let first = Window::new(event_loop, "emuterra", self.metrics, self.faces.clone())
                .expect("the CPU-drawn window opens");
            let first_size = SizeAndPlace::of(&first);

            // (3) The window is **moved after it opened**, so the file the
            // close writes cannot be the file the creation read: without the
            // close's write the assertions below would see the stored
            // `800x600@(40,50)` and could not tell a save from no save.
            first
                .window()
                .set_outer_position(winit::dpi::PhysicalPosition::new(120, 140));
            let _ = first
                .window()
                .request_inner_size(winit::dpi::PhysicalSize::new(900, 640));
            let moved = SizeAndPlace::of(&first);
            assert_ne!(
                moved, first_size,
                "the window did not move or resize, so the close would save what the creation read"
            );

            // (4) The close writes the geometry, and a second window opens at
            // it. The window is put into the **product's** router with its
            // window already made: `open_window` keeps the existing one and
            // answers its id, so no second window is created here.
            let settings = emuterra_session::Settings::default();
            let app = TerminalApp::with_session(
                "hosts",
                Session::spawn_local(80, 24).expect("a local shell"),
                self.metrics,
                self.faces.clone(),
                Bindings::from_settings(&settings).expect("the bindings parse"),
                0,
                ChromeConfig::from_settings(&settings),
            )
            .with_window(first);
            let mut app = app;
            app.request_close();
            let mut router: Windows<winit::window::WindowId, TerminalApp> = Windows::new();
            router.open(app);
            router.open_pending(event_loop);
            assert_eq!(router.len(), 1, "the window under test is in the router");
            assert!(
                router.close_asked_windows(),
                "the window was the last one, so the program is finished"
            );
            let saved = geometry::read(&path)
                .expect("the file the close wrote")
                .expect("the close wrote a file");

            let reopened = Window::new(event_loop, "emuterra", self.metrics, self.faces.clone())
                .expect("the CPU-drawn window opens");
            let reopened_size = SizeAndPlace::of(&reopened);

            // (4) `Ctrl+Q` is a **different door** into the same close: the
            // Quit arm saves before it drops the window. The window is moved to
            // a geometry the file does not hold, so a Quit arm that forgot to
            // save would leave the close's geometry behind.
            let quit_window = Window::new(event_loop, "emuterra", self.metrics, self.faces.clone())
                .expect("the CPU-drawn window opens");
            quit_window
                .window()
                .set_outer_position(winit::dpi::PhysicalPosition::new(150, 160));
            let _ = quit_window
                .window()
                .request_inner_size(winit::dpi::PhysicalSize::new(950, 700));
            let quit_moved = SizeAndPlace::of(&quit_window);
            assert_ne!(
                quit_moved, reopened_size,
                "the Quit window must not sit at the geometry the file already holds"
            );
            let settings = emuterra_session::Settings::default();
            let mut quit_app = TerminalApp::with_session(
                "hosts",
                Session::spawn_local(80, 24).expect("a local shell"),
                self.metrics,
                self.faces.clone(),
                Bindings::from_settings(&settings).expect("the bindings parse"),
                0,
                ChromeConfig::from_settings(&settings),
            )
            .with_window(quit_window);
            assert!(quit_app.apply(Action::Quit), "Quit is handled");
            let quit_saved = geometry::read(&path)
                .expect("the file the Quit arm wrote")
                .expect("the Quit arm wrote a file");

            // (5) The app hands **its own** geometry path to the window: this is
            // the `--capture-dir` contract. The platform's file must not be
            // read or written by this window; the capture's own file must be.
            let capture_dir = tempfile::tempdir().expect("a temporary capture directory");
            let capture_geometry = capture_dir.path().join("window.toml");
            let platform_before = std::fs::read(&path).expect("the platform file");
            let settings = emuterra_session::Settings::default();
            let mut capture_app = TerminalApp::with_session(
                "hosts",
                Session::spawn_local(80, 24).expect("a local shell"),
                self.metrics,
                self.faces.clone(),
                Bindings::from_settings(&settings).expect("the bindings parse"),
                0,
                ChromeConfig::from_settings(&settings),
            )
            .with_geometry_path(&capture_geometry);
            assert!(
                capture_app.open_window(event_loop).is_some(),
                "the app opened its window"
            );
            capture_app
                .save_window_geometry()
                .expect("the handed path is writable");
            let captured = geometry::read(&capture_geometry)
                .expect("the capture's geometry file")
                .expect("the app wrote to the path it was handed");
            assert!(
                captured.width > 0 && captured.height > 0,
                "the capture's window has no size: {captured:?}"
            );
            assert_eq!(
                std::fs::read(&path).expect("the platform file"),
                platform_before,
                "the app wrote the platform's own geometry file instead of the handed one"
            );

            self.answer = Some(Answer {
                off_display: off_display_size,
                primary: (primary.x, primary.y),
                first: first_size,
                moved,
                quit_moved,
                quit_saved,
                reopened: reopened_size,
                saved,
            });
            event_loop.exit();
        }

        fn window_event(
            &mut self,
            _event_loop: &winit::event_loop::ActiveEventLoop,
            _id: winit::window::WindowId,
            _event: winit::event::WindowEvent,
        ) {
            // The whole scenario runs in `resumed`; there is nothing to wait
            // for and no reason to keep the loop turning.
        }
    }

    fn font() -> fontdue::Font {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
    }

    #[test]
    fn the_window_reads_the_stored_geometry_and_writes_it_back() {
        let data = tempfile::tempdir().expect("a temporary data directory");

        // A **Wayland** window cannot report where it is (`outer_position` is
        // `NotSupported` there), and a window manager is entitled to place a
        // new window where it likes — so the position half needs an X server
        // with no manager. The private server below provides one, and
        // `build_event_loop_with(DisplayBackend::X11)` **forces** it: this
        // machine also has `WAYLAND_DISPLAY` set, and before the display-backend
        // fix that variable won. The guard holds the environment lock, so the
        // `XDG_DATA_HOME` below is set while no other test can change it.
        let mut display = crate::private_display::PrivateDisplay::start().expect(
            "the geometry test needs an X server without a window manager: install Xvfb \
             (`apt-get install -y xvfb`), which `ci/test.sh` also uses for the other \
             window test",
        );
        display.set_env("XDG_DATA_HOME", data.path());

        // `Window::new` — a window made without an application — reads the
        // **platform's** file, which is why the test moves `XDG_DATA_HOME` and
        // asks for the path this way. The app's own way is step 5 below: it
        // hands its window the path `main.rs` composed.
        let path = emuterra_session::paths::Paths::resolve().window_geometry_file();
        assert_eq!(
            path,
            data.path().join("emuterra").join("window.toml"),
            "the geometry is the window's own file beside the layout's"
        );

        emuterra_ui::software::force_cpu_path("the geometry test asks for the CPU path");
        let mut probe = Probe {
            metrics: RenderMetrics::for_test(),
            faces: Faces::single(font()),
            answer: None,
        };
        let event_loop = emuterra_ui::window::build_event_loop_with(DisplayBackend::X11)
            .expect("the event loop");
        event_loop
            .run_app(&mut probe)
            .expect("the application runs on the CPU path");

        let answer = probe.answer.expect("the window was opened");

        // (1) The stored corner was on no display; the window is on the
        // primary one, and its size is the stored one.
        assert_eq!(
            (answer.off_display.width, answer.off_display.height),
            (700, 500),
            "a stored size on a display that has room is the window's size"
        );
        assert_eq!(
            (answer.off_display.x, answer.off_display.y),
            answer.primary,
            "a corner on no display is moved to the primary display's origin"
        );

        // (2) The stored geometry that fits is kept to the pixel.
        assert_eq!(
            (
                answer.first.width,
                answer.first.height,
                answer.first.x,
                answer.first.y
            ),
            (800, 600, 40, 50),
            "a stored geometry on a display that has room is the one the window opens with"
        );

        // (3) The close wrote **that** window's geometry, and the next window
        // came up at it. The moved window is what makes this a proof of the
        // write: without it the file would still hold the creation's geometry.
        let saved_position = answer
            .saved
            .position
            .expect("the close saved a position on this platform");
        assert_eq!(
            (
                answer.saved.width,
                answer.saved.height,
                saved_position.x,
                saved_position.y
            ),
            (
                answer.moved.width,
                answer.moved.height,
                answer.moved.x,
                answer.moved.y
            ),
            "the close wrote a geometry other than the window's own at the close"
        );
        assert!(!answer.saved.maximised, "the window was not maximised");
        assert_eq!(
            answer.reopened, answer.moved,
            "a second window opens where the first one was left, and at its size"
        );

        // (4) The Quit arm wrote the window it was about to drop.
        let quit_saved_position = answer
            .quit_saved
            .position
            .expect("the Quit arm saved a position on this platform");
        assert_eq!(
            (
                answer.quit_saved.width,
                answer.quit_saved.height,
                quit_saved_position.x,
                quit_saved_position.y
            ),
            (
                answer.quit_moved.width,
                answer.quit_moved.height,
                answer.quit_moved.x,
                answer.quit_moved.y
            ),
            "the Quit arm did not save the window's geometry before dropping it"
        );
        assert!(!answer.quit_saved.maximised);
    }
}
