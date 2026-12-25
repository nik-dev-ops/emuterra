//! The readers of `ui.type_scale` and `ui.font_weights`.
//!
//! The schema keys existed with no reader; these tests pin the validation rules and the
//! one-sentence notes a refused value leaves on the status strip.

use emuterra_session::design::{font_weights_from, type_scale_from, TYPE_SCALE};
use emuterra_session::Settings;

fn with(key: &str, value: &str) -> Settings {
    let mut s = Settings::default();
    s.set(key, value).expect("the schema takes a string list");
    s
}

#[test]
fn the_default_scale_is_the_const_and_says_nothing() {
    let (scale, note) = type_scale_from(&Settings::default());
    assert_eq!(scale, TYPE_SCALE);
    assert_eq!(note, None);
}

#[test]
fn a_valid_custom_scale_is_used() {
    let (scale, note) = type_scale_from(&with("ui.type_scale", r#"["10", "12.5", "18"]"#));
    assert_eq!(scale, [10.0, 12.5, 18.0]);
    assert_eq!(note, None);
}

#[test]
fn an_invalid_scale_falls_back_and_says_so() {
    for bad in [
        r#"["11", "13"]"#,             // two
        r#"["11", "13", "15", "17"]"#, // four
        r#"["13", "13", "15"]"#,       // not strictly increasing
        r#"["15", "13", "11"]"#,       // descending
        r#"["6", "13", "15"]"#,        // below the range
        r#"["11", "13", "40"]"#,       // above the range
        r#"["small", "13", "15"]"#,    // not a number
    ] {
        let (scale, note) = type_scale_from(&with("ui.type_scale", bad));
        assert_eq!(scale, TYPE_SCALE, "{bad}");
        let note = note.unwrap_or_else(|| panic!("{bad} gave no note"));
        assert!(note.contains("ui.type_scale"), "{note}");
    }
}

#[test]
fn the_default_weights_are_regular_and_semibold() {
    let (w, note) = font_weights_from(&Settings::default());
    assert_eq!(w, [400, 600]);
    assert_eq!(note, None);
}

#[test]
fn a_bundled_weight_pair_is_accepted_as_written() {
    for (given, want) in [
        (r#"["400", "400"]"#, [400, 400]),
        (r#"["600", "600"]"#, [600, 600]),
        (r#"["600", "400"]"#, [600, 400]),
    ] {
        let (w, note) = font_weights_from(&with("ui.font_weights", given));
        assert_eq!(w, want, "{given}");
        assert_eq!(note, None, "{given}");
    }
}

#[test]
fn a_weight_that_is_not_bundled_snaps_to_the_nearest_and_says_which() {
    let (w, note) = font_weights_from(&with("ui.font_weights", r#"["300", "700"]"#));
    assert_eq!(w, [400, 600]);
    let note = note.expect("a snapped weight is said");
    assert!(note.contains("ui.font_weights"), "{note}");
    assert!(note.contains("400") && note.contains("600"), "{note}");
}

#[test]
fn a_malformed_weight_list_falls_back_and_says_so() {
    for bad in [r#"["400"]"#, r#"["a", "b"]"#, r#"["400", "600", "700"]"#] {
        let (w, note) = font_weights_from(&with("ui.font_weights", bad));
        assert_eq!(w, [400, 600], "{bad}");
        assert!(note.is_some(), "{bad}");
    }
}
