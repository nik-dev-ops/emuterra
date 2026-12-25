//! Guard: **one** drop-down look in the whole window.
//!
//! The old "retro" list wore the raised, bevelled edge (`paint_edge` with
//! `Edge::Raised`) and a frame its rows were painted over. Every floating list
//! now goes through `chrome::paint_popup_panel` and every select's list through
//! `chrome::paint_dropdown`. This test reads the crate's source and fails if a
//! new code path brings the legacy look back.

use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("the source dir reads") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn all_sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("the source reads");
            let name = path
                .strip_prefix(&root)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            (name, text)
        })
        .collect()
}

/// Code lines only: `//` comments are where the history is told.
fn code_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .map(|(i, line)| (i + 1, line))
}

#[test]
fn no_code_path_draws_the_legacy_raised_list() {
    let mut found = Vec::new();
    for (name, text) in all_sources() {
        for (n, line) in code_lines(&text) {
            if line.contains("paint_dropdown_edge") {
                found.push(format!("{name}:{n}: paint_dropdown_edge"));
            }
            // The raised bevel is the retro list's frame; only the edge's own
            // definition (look.rs) and the painter (primitives.rs) may name it.
            if line.contains("Edge::Raised") && name != "look.rs" && name != "chrome/primitives.rs"
            {
                found.push(format!("{name}:{n}: Edge::Raised"));
            }
        }
    }
    assert!(
        found.is_empty(),
        "legacy drop-down / raised-bevel popup painting found — use \
         chrome::paint_popup_panel / chrome::paint_dropdown:\n{}",
        found.join("\n")
    );
}

#[test]
fn every_select_list_is_painted_by_the_one_painter() {
    // A file that lays a select's list out paints it with `paint_dropdown`
    // (or hands the layout to the file that does).
    let sources = all_sources();
    let painters: Vec<&str> = sources
        .iter()
        .filter(|(_, text)| code_lines(text).any(|(_, l)| l.contains("paint_dropdown(")))
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        {
            let mut p = painters.clone();
            p.sort();
            p
        },
        vec![
            "chrome/dropdown.rs",
            "chrome/modal_draw.rs",
            "chrome/pages/form.rs",
            "chrome/pages/settings.rs",
        ],
        "a new select-list painter appeared: route it through chrome::paint_dropdown"
    );
    // And no file pushes its own list panel: the panel is `paint_popup_panel`'s.
    for (name, text) in &sources {
        if name == "chrome/dropdown.rs" {
            continue;
        }
        for (n, line) in code_lines(text) {
            assert!(
                !(line.contains("dropdown") && line.contains("Rect::solid")),
                "{name}:{n}: a drop-down panel drawn by hand — use chrome::paint_popup_panel"
            );
        }
    }
}
