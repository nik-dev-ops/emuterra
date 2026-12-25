//! `emuterra-termcore` must not pull in a window, a GPU or an async runtime.
//!
//! "`emuterra-core` must be free of GUI dependencies, and the CI test fails if
//! any operation has no CLI equivalent". Termcore is the deepest crate on that
//! path: if it pulls in `wgpu`, then **every** consumer (GUI, CLI,
//! `emuterra-core`, tests) pulls it along, and whether something has a window
//! stops being the consumer's decision.
//!
//! Like `crates/emuterra-fsutil/tests/no_dependencies.rs`, this too reads the
//! **real `Cargo.toml`**, not a written list.

use std::path::Path;

/// Packages that would bring a window, a GPU, images, font rasterisation or an
/// async runtime into a crate that by definition has neither.
const FORBIDDEN: &[&str] = &[
    // window and image
    "winit",
    "glutin",
    "glium",
    "wgpu",
    "sdl2",
    "gtk",
    "tao",
    "raw-window-handle",
    "softbuffer",
    "tiny-skia",
    "image",
    // Font rasterisation.
    "fontdue",
    "rustybuzz",
    "ab_glyph",
    "swash",
    // async runtime
    "tokio",
    "async-std",
    "smol",
    "async-io",
    "async-executor",
    "futures",
    "async-trait",
];

/// The packages this crate **may** and does use. The list is closed: a new
/// package has to be added here together with a reason, not quietly.
///
/// It adds **no** package to `Cargo.lock` — `regex`, `regex-automata`,
/// `regex-syntax`, `aho-corasick` and `memchr` were all already there through
/// `criterion` and `windows-native-keyring-store` — and it brings none of the
/// forbidden list: it is a pattern matcher, pure Rust, no window, no GPU, no
/// font, no async runtime. Its `default-features = false` variant was measured
/// out (`cargo tree -e features` shows only `std` compiled anywhere else in the
/// tree), so the crate takes the defaults, which is also what the highlighter's
/// Unicode word rule needs.
///
/// It adds **no** package to `Cargo.lock` — `miniz_oxide 0.9.1` was already
/// there through `flate2` — and it brings none of the forbidden list: it is a
/// compression library, pure Rust, no window, no GPU, no font, no async
/// runtime. `flate2` was measured against it and lost on the **closure**: it
/// is `miniz_oxide`'s own back end with a wrapper around it, so taking it
/// directly puts one package into this crate's closure where `flate2` would
/// put two.
const ALLOWED: &[&str] = &[
    "vte",
    "unicode-width",
    "unicode-segmentation",
    "regex",
    "miniz_oxide",
];

/// `dev-dependencies` do not enter the closed window: they do not enter the
/// binary nor `emuterra-core`. They still pass through the forbidden list —
/// so that `wgpu` as a `dev-dependency` would still fail this test.
///
/// `emuterra-ptyx` is here for **`examples/capture.rs` alone**: the golden-fixture
/// recorder has to run a real program under a real PTY, and the project already has
/// the PTY code. `emuterra-ptyx` depends on neither `termcore` nor anything on the
/// forbidden list, and it is a **dev** dependency, so the library still builds with
/// `vte`, `unicode-width` and `unicode-segmentation` and nothing else — which is what
/// this file exists to keep true.
///
/// It was added because the capture needed it and **this test failed**, which is the
/// guard working: a new dependency has to be written down here with a reason rather
/// than added quietly.
/// Dev-dependencies, allowed one by one and for a stated reason.
///
/// It is here rather than in the workspace because nothing else needs it. It is
/// declared `default-features = false`, which keeps `plotters` and `rayon` out of the
/// closure: a plotting convenience and a thread pool are not needed to time a
/// function, and every crate in the closure is something to audit.
const ALLOWED_DEV: &[&str] = &["tempfile", "emuterra-ptyx", "criterion"];

const TABLES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

fn section_is_a_dependency(section: &str) -> bool {
    section.split('.').any(|part| TABLES.contains(&part))
}

fn manifest() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    std::fs::read_to_string(&p).unwrap_or_else(|e| {
        panic!(
            "{} must exist for the check to have something to look at: {e}",
            p.display()
        )
    })
}

/// The package names Cargo reads out of the manifest, one element per key.
fn packages(manifest: &str) -> Vec<(String, String)> {
    let mut section = String::new();
    let mut depth = 0u32;
    let mut found: Vec<(String, String)> = Vec::new();
    for row in manifest.lines() {
        let t = row.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if depth > 0 {
            depth =
                depth.saturating_sub(t.chars().filter(|c| matches!(c, '}' | ']')).count() as u32);
            continue;
        }
        if let Some(name) = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            section = name.trim().to_string();
            continue;
        }
        if !section_is_a_dependency(&section) {
            continue;
        }
        // `name = { … }`, `name = "1.0"`, `name.workspace = true`
        if let Some(key) = t.split('=').next() {
            let name = key
                .trim()
                .trim_start_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
            if !name.is_empty() {
                found.push((section.clone(), name.to_string()));
            }
        }
        depth = (t.matches('{').count() as u32).saturating_sub(t.matches('}').count() as u32);
    }
    found
}

#[test]
fn no_dependency_brings_in_gui_gpu_font_or_async() {
    let m = manifest();
    let culprits: Vec<String> = packages(&m)
        .into_iter()
        .filter(|(_, p)| FORBIDDEN.contains(&p.as_str()))
        .map(|(sec, p)| format!("{sec}: {p}"))
        .collect();
    assert!(
        culprits.is_empty(),
        "termcore must not depend on a window/GPU/async — not even as a \
         `dev-dependency`; the manifest has: {culprits:?}"
    );
}

#[test]
fn the_dependency_set_is_exactly_the_declared_one() {
    let m = manifest();
    let mut actual: Vec<String> = packages(&m)
        .into_iter()
        .filter(|(sec, _)| !sec.contains("dev-dependencies"))
        .map(|(_, p)| p)
        .collect();
    actual.sort();
    let mut expected: Vec<String> = ALLOWED.iter().map(|s| (*s).to_string()).collect();
    expected.sort();
    assert_eq!(
        actual, expected,
        "every dependency of this crate must be in `ALLOWED` with a reason; a new one is \
         not added quietly"
    );

    let mut actual_dev: Vec<String> = packages(&m)
        .into_iter()
        .filter(|(sec, _)| sec.contains("dev-dependencies"))
        .map(|(_, p)| p)
        .collect();
    actual_dev.sort();
    let mut expected_dev: Vec<String> = ALLOWED_DEV.iter().map(|s| (*s).to_string()).collect();
    expected_dev.sort();
    assert_eq!(
        actual_dev, expected_dev,
        "`dev-dependencies` have their own list"
    );
}

#[test]
fn the_check_catches_a_dependency_it_would_otherwise_miss() {
    // A gate that cannot be fooled: without it `packages` could return nothing
    // and the test above would be green because the check does not work.
    let dirty =
        "[dependencies]\nwgpu = \"30\"\ntokio = { version = \"1\", features = [\"full\"] }\n";
    assert_eq!(
        packages(dirty),
        vec![
            ("dependencies".to_string(), "wgpu".to_string()),
            ("dependencies".to_string(), "tokio".to_string()),
        ]
    );
    assert!(packages("[package]\nname = \"x\"\n").is_empty());
}

#[test]
fn the_crate_forbids_unsafe() {
    let m = manifest();
    assert!(
        m.contains("unsafe_code = \"forbid\""),
        "termcore must `forbid` `unsafe` in `Cargo.toml`, not only in the convention: {m}"
    );
}

#[test]
fn the_source_contains_no_unsafe_blocks() {
    // `forbid` in the manifest is enough for the compiler, but only for `src/` of
    // this crate. The test reads the files so that the claim is executable also
    // for a file that would be added later.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<_> = std::fs::read_dir(&src)
        .unwrap_or_else(|e| panic!("{} must exist: {e}", src.display()))
        .map(|e| e.expect("a readable entry").path())
        .filter(|p| p.extension().is_some_and(|e| e.to_string_lossy() == "rs"))
        .collect();
    files.sort();
    assert!(
        !files.is_empty(),
        "`src/` must have `.rs` files that this test scans"
    );

    let mut found: Vec<String> = Vec::new();
    for f in &files {
        let name = f
            .file_name()
            .expect("a file name")
            .to_string_lossy()
            .into_owned();
        let text = std::fs::read_to_string(f)
            .unwrap_or_else(|e| panic!("{} must exist: {e}", f.display()));
        for (i, row) in text.lines().enumerate() {
            let t = row.trim_start();
            if t.starts_with("//") {
                continue;
            }
            if t.contains("unsafe ") || t.contains("unsafe{") || t.contains("unsafe fn") {
                found.push(format!("{name}:{}", i + 1));
            }
        }
    }
    assert!(
        found.is_empty(),
        "`unsafe` is forbidden in this crate: {found:?}"
    );
}
