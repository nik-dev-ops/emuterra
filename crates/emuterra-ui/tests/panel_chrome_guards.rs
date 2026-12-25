//! Native UI polish guards.

use emuterra_session::Settings;
use emuterra_ui::modal::{button_paint_order, ButtonRole, Modal, ModalButton, ModalPurpose};
use emuterra_ui::settings_page::{ColourFoot, COLOUR_FOOT};

/// The colour picker's foot is in the window's one order, primary first.
#[test]
fn the_colour_foot_is_painted_in_the_window_s_button_order() {
    assert_eq!(COLOUR_FOOT[0], ColourFoot::Ok, "the primary stands first");
    let buttons: Vec<ModalButton> = COLOUR_FOOT
        .iter()
        .map(|button| {
            let mut b = ModalButton::new(button.name(), button.name());
            b.role = button.role();
            b
        })
        .collect();
    assert_eq!(
        COLOUR_FOOT[0].role(),
        ButtonRole::Primary,
        "OK is the primary"
    );
    assert_eq!(
        button_paint_order(&buttons),
        vec![0, 1, 2],
        "the colour foot is already in the painter's order, so no foot has a second rule"
    );
}

/// A panel without a purpose has its own help memory when it names one,
/// and the default is still the purpose's.
#[test]
fn a_panel_can_name_its_own_help_memory() {
    let plain = Modal::new("t", Vec::new());
    assert_eq!(plain.help_kind(), "info");
    let named = Modal::new("t", Vec::new()).with_help_kind("x-panel");
    assert_eq!(named.help_kind(), "x-panel");
    assert_eq!(named.purpose, ModalPurpose::Info);
    let purposeful = Modal::new("t", Vec::new()).with_purpose(ModalPurpose::Host);
    assert_eq!(purposeful.help_kind(), "host");
}

/// Every `Modal::new` of the library either names a purpose or its own
/// help kind, and no two different panels share a help kind literal.
#[test]
fn every_panel_without_a_purpose_has_its_own_help_kind() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("src is readable") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    // The kinds that name one panel built in several places on purpose.
    let shared = ["sync-dialog"];
    let mut seen: std::collections::BTreeMap<String, String> = Default::default();
    let mut unnamed = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path).expect("utf-8 source");
        let body = text.split("#[cfg(test)]").next().unwrap_or("");
        let file = path.file_name().unwrap().to_string_lossy().to_string();
        let mut from = 0;
        while let Some(at) = body[from..].find("Modal::new") {
            let start = from + at;
            from = start + 10;
            let line_start = body[..start].rfind('\n').map_or(0, |i| i + 1);
            if body[line_start..start].trim_start().starts_with("//") {
                continue;
            }
            let Some(open) = body[start..].find('(') else {
                continue;
            };
            let mut depth = 0;
            let mut end = start + open;
            for (i, c) in body[start + open..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = start + open + i + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let tail: String = body[end..].chars().take(400).collect();
            let chain = tail.split(';').next().unwrap_or("");
            let chain = chain.split("\n\n").next().unwrap_or("");
            if chain.contains(".with_purpose(") {
                continue;
            }
            match chain.find(".with_help_kind(\"") {
                Some(k) => {
                    let rest = &chain[k + 17..];
                    let kind = rest.split('"').next().unwrap().to_string();
                    if let Some(other) = seen.insert(kind.clone(), file.clone()) {
                        assert!(
                            shared.contains(&kind.as_str()),
                            "help kind {kind:?} is used in {other} and {file}"
                        );
                    }
                }
                None => unnamed.push(format!("{file}: {}", &body[start..end.min(start + 60)])),
            }
        }
    }
    assert!(
        unnamed.is_empty(),
        "panels with neither with_purpose nor with_help_kind share the memory of `info`: {unnamed:#?}"
    );
}

/// The tab's close target is at least 24 x 24 (WCAG 2.2 SC 2.5.8).
#[test]
fn the_tab_close_target_is_at_least_24_px() {
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&Settings::default());
    assert!(cfg.tab_bar_height >= 24.0);
    assert!(emuterra_ui::chrome::tab_close_hit_edge() >= 24.0);
}
