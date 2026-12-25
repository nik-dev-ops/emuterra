//! The two bevel derivations: [`highlight`] and [`shadow`].
//!
//! They live in `colour.rs` because they are **colour arithmetic** — the one
//! home the tree has for it — and the tests here are the arithmetic's own
//! contract. What a bevel *looks* like, and which line goes on which side, is
//! `emuterra-ui`'s: `crates/emuterra-ui/tests/look.rs` draws it and reads the
//! colours back.
//!
//! ## The amount is a parameter, so these tests name their own
//!
//! The chrome ships one step (`emuterra_ui::look::EDGE_STEP`), and a session
//! test cannot read it: `emuterra-session` is below `emuterra-ui` and must not
//! gain a dependency on it. So the tests take `0.25` — the shipped value — as
//! their own number, and the ui side is where the constant is pinned. If the
//! chrome's step changes, these tests still describe the arithmetic; only the
//! byte table in the ui test moves with the constant.

use emuterra_session::colour::{
    hex_to_rgba, highlight, hsv_to_rgb, is_colour, is_colour_key, linear_to_srgb, rgb_to_hsv,
    shadow, COLOUR_KEYS,
};

/// A colour the tests can read without remembering what linear is.
fn colour(hex: &str) -> [f32; 4] {
    hex_to_rgba(hex).unwrap_or_else(|| panic!("{hex} is not a colour"))
}

/// The three channels as the bytes the display shows.
fn bytes(c: [f32; 4]) -> [u8; 3] {
    [
        linear_to_srgb(c[0]),
        linear_to_srgb(c[1]),
        linear_to_srgb(c[2]),
    ]
}

/// The linear luminance the eye integrates — the channel weights are WCAG's.
fn luminance(c: [f32; 4]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// An amount of zero is the colour itself, on both sides.
///
/// The identity arm is what a painter takes when a person sets the bevel's
/// strength off: the edge is still drawn, and it is drawn in exactly the fill —
/// so the picture is byte-for-byte the picture without it. **Exactly**, not
/// approximately: `c + (1 - c) * 0.0` is `c` in IEEE 754, and an implementation
/// that went through a conversion and back would not be.
#[test]
fn an_amount_of_zero_changes_nothing() {
    for hex in ["#2b2b2b", "#e2e2e8", "#4fc3f7", "#000000", "#ffffff"] {
        let c = colour(hex);
        assert_eq!(highlight(c, 0.0), c, "highlight changed {hex} at 0.0");
        assert_eq!(shadow(c, 0.0), c, "shadow changed {hex} at 0.0");
    }
}

/// An amount of one reaches the two ends: white and black.
#[test]
fn an_amount_of_one_reaches_white_and_black() {
    for hex in ["#2b2b2b", "#e2e2e8", "#4fc3f7"] {
        let c = colour(hex);
        let up = highlight(c, 1.0);
        assert_eq!(
            [up[0], up[1], up[2]],
            [1.0; 3],
            "highlight {hex} stopped short of white"
        );
        let down = shadow(c, 1.0);
        assert_eq!(
            [down[0], down[1], down[2]],
            [0.0; 3],
            "shadow {hex} stopped short of black"
        );
    }
}

/// The alpha is the caller's, untouched.
///
/// A bevel line inherits the alpha of the surface it is drawn on; a mix that
/// pulled it toward white's or black's `1.0` would silently make a translucent
/// surface's edge opaque, which is a second change nobody asked for.
#[test]
fn the_alpha_is_carried_through_untouched() {
    let c = [0.2, 0.35, 0.5, 0.5];
    for amount in [0.0, 0.1, 0.25, 0.5, 1.0] {
        assert_eq!(highlight(c, amount)[3], 0.5, "highlight alpha at {amount}");
        assert_eq!(shadow(c, amount)[3], 0.5, "shadow alpha at {amount}");
    }
}

/// An amount outside `0..=1` is clamped, not extrapolated.
///
/// `highlight(c, 2.0)` has no colour to give: white is the end of the line. A
/// channel past 1.0 would be clamped by the GPU anyway, so the two would agree
/// on screen — but the rect a test reads would say `1.4` for a 255, and a colour
/// that is not a colour is a value no caller can compare.
#[test]
fn an_amount_outside_the_unit_interval_is_clamped() {
    let c = colour("#2b2b2b");
    assert_eq!(highlight(c, 2.0), highlight(c, 1.0));
    assert_eq!(shadow(c, 2.0), shadow(c, 1.0));
    assert_eq!(highlight(c, -1.0), highlight(c, 0.0));
    assert_eq!(shadow(c, -1.0), shadow(c, 0.0));
}

/// The two lines are **not** inverses, and the test says by how much.
///
/// A round trip through the two ends of the range cannot be the identity: the
/// highlight moves the colour `a` of the way to white, and the shadow then moves
/// *that* colour `a` of the way to black, which is a **different** distance from
/// the first one whenever the colour is not at one end. Writing the algebra out,
/// the error after `shadow(highlight(c, a), a)` is
///
/// ```text
/// c * ((1 - a)^2 - 1) + a * (1 - a)
/// ```
///
/// which is linear in `c` and changes sign: at black it is `+a * (1 - a)` — the
/// round trip comes back **lighter** — and at white it is `-a` — it comes back
/// **darker**. In magnitude the larger end is white, `a`, and the smaller is
/// black, `a * (1 - a)`; at the shipped `a = 0.25` that is 0.25 and 0.1875.
///
/// The measured bytes on the two fills a control actually sits on:
///
/// | fill | `highlight` | `shadow(highlight)` | it came back |
/// |---|---|---|---|
/// | `#2b2b2b` (dark `surface_2`) | `#8d8d8d` (141) | `#7c7c7c` (124) | **lighter** than `#2b2b2b` |
/// | `#e2e2e8` (light `surface_2`) | `#eaeaee` (234) | `#ceced2` (206) | **darker** than `#e2e2e8` |
///
/// which is why this is a test and not an invariant: a painter that "undid" a
/// highlight with a shadow would land on a colour nobody chose.
#[test]
fn the_round_trip_does_not_return_and_the_test_says_by_how_much() {
    const A: f32 = 0.25;
    // The formula above, at the two ends of the channel range: positive at
    // black, negative at white.
    let at_black = A * (1.0 - A);
    let at_white = -A;
    assert!(
        (at_black - 0.1875).abs() < 1e-6 && (at_white + 0.25).abs() < 1e-6,
        "the closed form is wrong: {at_black} and {at_white}"
    );

    for hex in ["#000000", "#2b2b2b", "#e2e2e8", "#ffffff"] {
        let c = colour(hex);
        let back = shadow(highlight(c, A), A);
        // The formula above is the **error**; the round trip's value is the
        // colour plus it.
        let error = c[0] * ((1.0 - A) * (1.0 - A) - 1.0) + A * (1.0 - A);
        let expected = c[0] + error;
        assert!(
            (back[0] - expected).abs() < 1e-6,
            "{hex}: the round trip's channel is {} and the formula says {expected}",
            back[0]
        );
        assert!(
            (back[0] - c[0]).abs() <= A + 1e-6,
            "{hex}: the round trip missed by {}, more than the amount {A}",
            (back[0] - c[0]).abs()
        );
    }

    // And the direction, measured rather than assumed: a dark fill comes back
    // **lighter** and a light one **darker**, because the first move has more
    // room than the second.
    let dark = colour("#2b2b2b");
    let light = colour("#e2e2e8");
    let dark_back = shadow(highlight(dark, A), A);
    let light_back = shadow(highlight(light, A), A);
    assert!(
        luminance(dark_back) > luminance(dark),
        "the dark fill came back darker: {} vs {}",
        luminance(dark_back),
        luminance(dark)
    );
    assert!(
        luminance(light_back) < luminance(light),
        "the light fill came back lighter: {} vs {}",
        luminance(light_back),
        luminance(light)
    );
    // The measured bytes, so a change to the arithmetic cannot pass unnoticed.
    assert_eq!(bytes(highlight(dark, A)), [141, 141, 141]);
    assert_eq!(bytes(shadow(dark, A)), [37, 37, 37]);
    assert_eq!(bytes(highlight(light, A)), [234, 234, 238]);
    assert_eq!(bytes(shadow(light, A)), [199, 199, 204]);
    assert_eq!(bytes(dark_back), [124, 124, 124]);
    assert_eq!(bytes(light_back), [206, 206, 210]);
}

/// The inventory holds **the 22** hex keys and nothing else.
///
/// The claim has three halves, and the third is the one that caught the old
/// pattern: every listed key is a real schema key, no key is listed twice, and
/// **a key that merely looks like a colour is not in it** — the window used to
/// add any `ui.*_bg` name to the swatch list, which swept in keys that had no
/// reader and could sweep in a fifth one tomorrow. `is_colour_key` is
/// read back against `SPECS`: a schema key gets a swatch exactly when it is on
/// this list, so the pattern cannot come back without this test going red.
#[test]
fn the_inventory_holds_the_22_and_nothing_else() {
    assert_eq!(COLOUR_KEYS.len(), 22, "the inventory is the 22");
    for key in COLOUR_KEYS {
        let spec = emuterra_session::defaults::spec_for(key)
            .unwrap_or_else(|| panic!("`{key}` is on the inventory and not in the schema"));
        assert_eq!(
            spec.kind,
            emuterra_session::defaults::Kind::Str,
            "`{key}` is a colour and the schema says it is a {:?}",
            spec.kind
        );
    }
    // No key twice: an index into this list is a key's identity in the picker,
    // and a list that holds one key twice has two answers to which row is which.
    for (index, key) in COLOUR_KEYS.iter().enumerate() {
        assert!(
            !COLOUR_KEYS[..index].contains(key),
            "`{key}` is listed at {index} and again before it"
        );
    }
    // The schema side: a string key is a colour exactly when the list says so.
    // This is the arm that refuses the `ui.*_bg` pattern — a future `ui.foo_bg`
    // would fit the pattern and be a swatch that lies, and the sweep says a
    // key outside the inventory gets no swatch (AC-1's mutation is exactly
    // "fall back to the `ui.*_bg` pattern").
    for spec in emuterra_session::defaults::SPECS {
        assert_eq!(
            is_colour_key(spec.key),
            COLOUR_KEYS.contains(&spec.key),
            "`{}` is not answered from the inventory",
            spec.key
        );
    }
    // `terminal.palette` names colours and holds an **enum**; it
    // is a Select and no picker, and the name proves the point — it ends in a
    // colour noun and is not on the list.
    assert!(
        !is_colour_key("terminal.palette"),
        "the palette's enum got swept into the colour inventory"
    );
    // And the four keys the picker opened on while they had no reader stay on
    // the list: the picker opens on them because the row shows a colour.
    for dead in [
        "ui.quick_connect_bg",
        "ui.tab_bar_bg",
        "ui.tab_inactive_bg",
        "ui.status_bar_bg",
    ] {
        assert!(
            is_colour_key(dead),
            "the picker opens on every colour key, including `{dead}`"
        );
    }
}

/// The HSV round trip is the identity **at the corners**.
///
/// Black, white, the three primaries and the three secondaries are the eight
/// vertices of the RGB cube, and they are where a conversion that rounds, wraps
/// or branches wrongly first disagrees with itself. A grey keeps hue 0 by the
/// convention the module documents, and comes back the same grey.
#[test]
fn the_hsv_round_trip_is_stable_at_the_corners() {
    for rgb in [
        [0u8, 0, 0],     // black
        [255, 255, 255], // white
        [255, 0, 0],     // red
        [0, 255, 0],     // green
        [0, 0, 255],     // blue
        [255, 255, 0],   // yellow
        [255, 0, 255],   // magenta
        [0, 255, 255],   // cyan
        [128, 128, 128], // grey — hue undefined, convention 0
        [43, 43, 43],    // the shipped chrome's own dark grey
    ] {
        let hsv = rgb_to_hsv(rgb);
        assert!(
            hsv[0] >= 0.0 && hsv[0] < 360.0,
            "hue out of the circle: {hsv:?} from {rgb:?}"
        );
        assert!(
            hsv[1] >= 0.0 && hsv[1] <= 1.0 && hsv[2] >= 0.0 && hsv[2] <= 1.0,
            "saturation or value out of the unit interval: {hsv:?} from {rgb:?}"
        );
        if hsv[1] == 0.0 {
            assert_eq!(hsv[0], 0.0, "a grey carries the convention's hue 0");
        }
        assert_eq!(
            hsv_to_rgb(hsv),
            rgb,
            "the corner {rgb:?} did not come back: its hsv is {hsv:?}"
        );
    }
}

/// A hue **past the circle** wraps, and a saturation or value dragged off the
/// square's edge clamps — the picker hands over whatever the pointer reached,
/// and a channel that wrapped to a wrong colour is the defect this module's own
/// hex comment exists for, one layer further along.
#[test]
fn hue_wraps_and_the_square_clamps() {
    let red = [255u8, 0, 0];
    assert_eq!(hsv_to_rgb([360.0, 1.0, 1.0]), red, "hue 360 wraps");
    assert_eq!(
        hsv_to_rgb([120.0, 1.0, 1.0]),
        [0, 255, 0],
        "hue 120 is green"
    );
    // Clamped, never extrapolated: `value 2.0` is the value `1.0`'s colour.
    assert_eq!(hsv_to_rgb([210.0, 1.0, 2.0]), hsv_to_rgb([210.0, 1.0, 1.0]));
    assert_eq!(
        hsv_to_rgb([210.0, -3.0, 1.0]),
        hsv_to_rgb([210.0, 0.0, 1.0])
    );
    // A NaN becomes a black, and is not propagated into a colour nobody chose.
    assert_eq!(hsv_to_rgb([f32::NAN, 0.5, 0.5]), [0, 0, 0]);
}

/// The **alpha forms** are still refused by the parser — the picker's grammar
/// has no alpha slider because `hex_to_rgba` has no alpha, and a picker that
/// could write `#rrggbbaa` would write a value the parser refuses and the
/// grammar (`is_colour`) refuses with it.
#[test]
fn the_alpha_form_is_still_refused() {
    for hex in ["#80808080", "#8888", "#ff0000ff"] {
        assert!(
            hex_to_rgba(hex).is_none(),
            "{hex} parsed; the grammar would have to refuse it and does not"
        );
    }
}

/// The colour **grammar** (`is_colour`) is the one the schema now runs on every key
/// of the inventory, and every key's own schema
/// default is a value it **accepts**. "for every colour key, `inherit` **is** the
/// schema's default, a hex or `""`", so Reset writes a default and the writer must
/// not turn around and refuse it.
///
/// The 19 keys whose default is a hex accept `#rgb` and `#rrggbb` (and the
/// uppercase spelling, which the parser reads) and refuse everything else; the
/// three keys that inherit from the palette (`terminal.foreground`,
/// `terminal.background`, `terminal.cursor_color`) also accept the empty string.
/// `#rgba` and `#rrggbbaa` are refused everywhere because there is no alpha.
#[test]
fn every_colour_keys_default_is_a_value_the_grammar_accepts() {
    let colour_grammar: fn(&str) -> bool = is_colour;
    for key in COLOUR_KEYS {
        let spec = emuterra_session::defaults::spec_for(key).expect("the key is in the schema");
        assert!(
            spec.grammar
                .is_some_and(|g| std::ptr::fn_addr_eq(g, colour_grammar)),
            "`{key}` is a colour key and is not on the colour grammar"
        );
        assert!(
            is_colour(spec.default),
            "`{key}`'s default `{}` is refused by its own grammar",
            spec.default
        );
    }
    // The two hex spellings and their refusal of everything else.
    for value in ["#abc", "#2b2b2b", "#2B2B2B"] {
        assert!(is_colour(value), "{value} is a colour");
    }
    for value in ["zzz", "#rgba", "#80808080", "2b2b2b", "#12345", "#1234567"] {
        assert!(
            !is_colour(value),
            "`{value}` is not a colour the grammar holds"
        );
    }
    // Only the three palette-inheriting keys **spell** the empty string as
    // their default; `""` is legal on every colour key because an unreadable
    // chrome override already yields the theme's role (`ChromeConfig`'s rule,
    // and the sentence `ui.menu_bar_bg` has carried for a year), so `""` means
    // "the colour I inherit" on a chrome key too — the same drawn colour as the
    // default hex, one of the two honest spellings of inherit.
    assert!(
        is_colour(""),
        "the empty inherit value is a legal colour value"
    );
}
