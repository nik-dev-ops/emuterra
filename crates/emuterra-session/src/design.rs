//! Spacing, density, the focus ring and the type scale.
//!
//! | Row | Rule |
//! |-----|------|
//! | Grid | "All distances are multiples of 4 px (`ui.spacing_unit`)" |
//! | Density | "Three modes … it changes the padding and the row height" |
//! | Focus | "An always-visible focus ring (a 2 px accent)" |
//! | Typography | "3 sizes (`ui.type_scale = [11, 13, 15]`) + weights 400/600" |
//!
//! ## The interaction that is easy to get wrong
//!
//! "Every distance is a multiple of the spacing unit" and "density changes the padding and
//! the row height" pull against each other if density is a **multiplier**: 20 px × 0.833 is
//! 16.66, and the layout is then off the grid in one mode and on it in another, which is
//! exactly the sort of thing nobody notices until a row of text is one pixel taller in
//! `dense` than in `compact`.
//!
//! So density moves the row height by a **whole number of spacing units**, computed in
//! units and multiplied back out at the end:
//!
//! ```text
//! base 20 px = 5 units of 4
//! compact = floor(5 * 5/6) = 4 units = 16 px
//! dense   = floor(5 * 2/3) = 3 units = 12 px
//! ```
//!
//! Every mode is on the grid, and the modes are monotone: `comfortable > compact > dense`.
//! `tests/theme_contrast.rs` asserts both, so a future factor that breaks either fails the
//! build rather than shipping a layout that is off the grid in one density.

use std::fmt;

use crate::defaults::{default_bool, default_f64};
use crate::Settings;

/// The three density modes the design names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
    Dense,
    /// A name the schema does not accept.
    ///
    /// Carries **no** payload so that `Density` stays `Copy` and can live in a `const`
    /// table. The name that was asked for is not lost: [`Density::parse`] returns it in
    /// its `problem`, the same shape as [`crate::themes::resolve`], so a config saying
    /// `ui.density = "cosy"` says so rather than silently drawing `comfortable`.
    Unknown,
}

impl Density {
    /// Every mode the schema accepts, in the order a menu would list them.
    pub const ALL: [Density; 3] = [Density::Comfortable, Density::Compact, Density::Dense];

    /// The spelling in `settings.toml`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Density::Comfortable => "comfortable",
            Density::Compact => "compact",
            Density::Dense => "dense",
            Density::Unknown => "unknown",
        }
    }

    /// Parses a `settings.toml` value, falling back to `comfortable`.
    ///
    /// The **fallback** is `comfortable` rather than an error: a window that refuses to
    /// open over a typo is worse than one drawn a little loosely. Use [`Density::parse`]
    /// when the name is needed for a message.
    pub fn from_str_value(value: &str) -> Density {
        Density::parse(value).0
    }

    /// Parses a `settings.toml` value and keeps the reason if it was not a mode.
    ///
    /// Same shape as [`crate::themes::resolve`] — the value, and `None` or a sentence —
    /// because a config that names something that does not exist and is told nothing is
    /// the defect this whole refactor started from (`ui.theme` named five themes out of a
    /// file that was not there).
    pub fn parse(value: &str) -> (Density, Option<String>) {
        match value {
            "comfortable" => (Density::Comfortable, None),
            "compact" => (Density::Compact, None),
            "dense" => (Density::Dense, None),
            other => (
                Density::Unknown,
                Some(format!(
                    "density `{other}` is not one of comfortable, compact, dense. Drawn as \
                     comfortable."
                )),
            ),
        }
    }

    /// The row-height numerator: `base * NUM / DEN`, in **spacing units**.
    ///
    /// Written as pairs rather than floats because the result is floored to a whole unit
    /// anyway, and three rationals say "these are ratios, not pixel measurements" in a way
    /// that `0.833` does not.
    const fn row_ratio(self) -> (usize, usize) {
        match self {
            Density::Comfortable => (1, 1),
            Density::Compact => (5, 6),
            Density::Dense => (2, 3),
            Density::Unknown => (1, 1),
        }
    }

    /// How many spacing units a row is tall in this density.
    ///
    /// `base_px` is the **comfortable** row height — `ui.tree_row_height`. It is read in
    /// units, floored, so the result is on the grid whatever the base was:
    ///
    /// ```text
    /// spacing_unit 4, ui.tree_row_height 20 -> 5 units
    ///   comfortable -> 5 units -> 20 px
    ///   compact     -> 4 units -> 16 px
    ///   dense       -> 3 units -> 12 px
    /// ```
    ///
    /// Never below [`MIN_ROW_UNITS`]: a row shorter than three units cannot show a line of
    /// text plus its padding, and a tree row you cannot read is worse than a dense one.
    pub fn row_units(self, base_px: f32, spacing_unit: f32) -> usize {
        if spacing_unit <= 0.0 {
            // A zero unit cannot divide anything; the caller is misconfigured and
            // `tests/theme_contrast.rs` already asserts `spacing_unit >= 1`.
            return MIN_ROW_UNITS;
        }
        let base_units = (base_px / spacing_unit).floor().max(1.0) as usize;
        let (num, den) = self.row_ratio();
        let scaled = (base_units * num) / den;
        scaled.max(MIN_ROW_UNITS)
    }

    /// The row height in pixels for this density.
    ///
    /// A **zero** `spacing_unit` returns `base_px` rather than 0. It is a misconfiguration
    /// — `tests/theme_contrast.rs` asserts `ui.spacing_unit >= 1` — but the answer to a
    /// misconfiguration is the value that was asked for, not a row that has no height and
    /// draws nothing at all.
    pub fn row_px(self, base_px: f32, spacing_unit: f32) -> f32 {
        if spacing_unit <= 0.0 {
            return base_px.max(0.0);
        }
        self.row_units(base_px, spacing_unit) as f32 * spacing_unit
    }

    /// Padding on a band's inside edge, in **pixels**.
    ///
    /// The unit count is what density changes, so the padding is on the grid in every mode
    /// for the same reason the row height is.
    pub fn pad_px(self, spacing_unit: f32) -> f32 {
        (self.pad_units() as f32) * spacing_unit.max(0.0)
    }

    /// Padding, in whole spacing units.
    pub const fn pad_units(self) -> usize {
        match self {
            Density::Comfortable => 2,
            Density::Compact => 1,
            Density::Dense => 1,
            Density::Unknown => 2,
        }
    }

    /// The gap between two rows of the tree, in pixels.
    pub fn gap_px(self, spacing_unit: f32) -> f32 {
        ((self.gap_units()) as f32) * spacing_unit.max(0.0)
    }

    /// The gap, in whole spacing units.
    pub const fn gap_units(self) -> usize {
        match self {
            Density::Comfortable => 1,
            Density::Compact => 1,
            Density::Dense => 0,
            Density::Unknown => 1,
        }
    }

    /// `comfortable >= compact >= dense`, which **always** holds.
    ///
    /// Not `>`. The row height is clamped at [`MIN_ROW_UNITS`], and a base already at the
    /// clamp collapses the three modes onto one value — see [`Density::are_distinct`]. The
    /// ordering is the part that must never break, because it is the part a person relies
    /// on: `dense` is never *taller* than `comfortable`.
    pub fn ordering_holds(base_px: f32, spacing_unit: f32) -> bool {
        let comfortable = Density::Comfortable.row_units(base_px, spacing_unit);
        let compact = Density::Compact.row_units(base_px, spacing_unit);
        let dense = Density::Dense.row_units(base_px, spacing_unit);
        comfortable >= compact && compact >= dense
    }

    /// Whether the three modes give **three different** row heights.
    ///
    /// ## When this is false, and why that is not a defect
    ///
    /// It is false when the base row is so short that clamping has collapsed the modes.
    /// `ui.tree_row_height = 12` with `ui.spacing_unit = 4` is three units, which is
    /// [`MIN_ROW_UNITS`], so `floor(3 * 5/6) = 2` and `floor(3 * 2/3) = 2` both clamp
    /// back to 3 and all three densities are 12 px. **There is no fourth height available**:
    /// making `dense` 8 px would clip the text.
    ///
    /// That is a configuration worth saying out loud rather than pretending about, so the
    /// function exists: the density menu can show that `compact` and `dense` will be the
    /// same here, instead of offering a choice that does nothing.
    pub fn are_distinct(base_px: f32, spacing_unit: f32) -> bool {
        let comfortable = Density::Comfortable.row_units(base_px, spacing_unit);
        let compact = Density::Compact.row_units(base_px, spacing_unit);
        let dense = Density::Dense.row_units(base_px, spacing_unit);
        comfortable > compact && compact > dense
    }

    /// The fewest base units from which the three modes are all distinct.
    ///
    /// Four units: `floor(4 * 5/6) = 3` and `floor(4 * 2/3) = 2`, and 2 clamps to 3, so
    /// compact and dense are still equal. Five: 5, 4, 3 — distinct. **Five**, and that is
    /// also why the shipped `ui.tree_row_height = 20` at `ui.spacing_unit = 4` gives
    /// 20/16/12 px.
    pub const MIN_DISTINCT_BASE_UNITS: usize = 5;
}

impl fmt::Display for Density {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The shortest row the tree may have, in spacing units.
///
/// Three: one unit of padding above, one of text, one below — with `spacing_unit = 4` that
/// is 12 px, which fits an 11 px line at the smallest size in [`TYPE_SCALE`]. Below it a
/// row clips its own text, so [`Density::row_units`] clamps here rather than trusting the
/// ratio table.
pub const MIN_ROW_UNITS: usize = 3;

/// The three type sizes the design gives, in points: `[11, 13, 15]`. `[11, 13, 15]`.
///
/// **A `const`, not a read from `ui.type_scale`.** The schema key exists so a person can
/// override it, and `tests/theme_contrast.rs` asserts the override has three ascending
/// values — but a `const` cannot ask the schema, so this array is the fallback and the
/// duplication is deliberate. `render_metrics_uses_the_schema_type_scale` is the test that
/// would fail if the two ever diverged.
pub const TYPE_SCALE: [f32; 3] = [11.0, 13.0, 15.0];

/// The smallest and largest chrome size `ui.type_scale` may hold, in points.
pub const TYPE_SCALE_RANGE_PT: (f32, f32) = (8.0, 24.0);

/// The weights the bundled Inter faces have: Regular and SemiBold.
pub const BUNDLED_WEIGHTS: [u16; 2] = [400, 600];

fn list_text(items: &[String]) -> String {
    format!("[{}]", items.join(", "))
}

/// Parses `ui.type_scale`: exactly three numbers, strictly increasing, each inside
/// [`TYPE_SCALE_RANGE_PT`]. `None` when the list is not that.
pub fn parse_type_scale(items: &[String]) -> Option<[f32; 3]> {
    if items.len() != 3 {
        return None;
    }
    let mut out = [0.0_f32; 3];
    for (slot, item) in out.iter_mut().zip(items) {
        let v: f32 = item.trim().parse().ok()?;
        if !v.is_finite() || v < TYPE_SCALE_RANGE_PT.0 || v > TYPE_SCALE_RANGE_PT.1 {
            return None;
        }
        *slot = v;
    }
    (out[0] < out[1] && out[1] < out[2]).then_some(out)
}

/// The chrome's three sizes in points, read from `ui.type_scale`.
///
/// An invalid value gives [`TYPE_SCALE`] and a note for the status strip that says so
/// (catalogue key "type-scale-invalid" under ui). The const stays the one default the schema
/// and this fallback share.
pub fn type_scale_from(s: &Settings) -> ([f32; 3], Option<String>) {
    let Some(items) = s.get_list("ui.type_scale") else {
        return (TYPE_SCALE, None);
    };
    match parse_type_scale(&items) {
        Some(scale) => (scale, None),
        None => (
            TYPE_SCALE,
            Some(crate::tr!(
                "ui.type-scale-invalid",
                "value" => list_text(&items).as_str(),
                "min" => "8",
                "max" => "24",
                "used" => "11, 13, 15"
            )),
        ),
    }
}

/// The two chrome weights (regular, strong), read from `ui.font_weights`.
///
/// Only 400 and 600 are bundled, so each slot is snapped to the nearest of the two (a
/// tie goes to 400) and the note (catalogue "font-weights-snapped" under ui) names what was used. A list
/// that is not two numbers gives [`FONT_WEIGHTS`] and the same note.
pub fn font_weights_from(s: &Settings) -> ([u16; 2], Option<String>) {
    let Some(items) = s.get_list("ui.font_weights") else {
        return (FONT_WEIGHTS, None);
    };
    let parsed: Option<Vec<u32>> = items.iter().map(|i| i.trim().parse::<u32>().ok()).collect();
    let snapped = match parsed {
        Some(v) if v.len() == 2 => {
            let snap = |w: u32| if w <= 500 { 400 } else { 600 };
            Some([snap(v[0]), snap(v[1])])
        }
        _ => None,
    };
    let used = snapped.unwrap_or(FONT_WEIGHTS);
    let exact = snapped.is_some()
        && items
            .iter()
            .zip(used)
            .all(|(i, u)| i.trim().parse::<u16>() == Ok(u));
    let note = (!exact).then(|| {
        crate::tr!(
            "ui.font-weights-snapped",
            "value" => list_text(&items).as_str(),
            "used" => format!("{}, {}", used[0], used[1]).as_str()
        )
    });
    (used, note)
}

/// The two weights the design gives.
///
/// 400 and 600, and not 500: 600 is the first weight that is reliably distinguishable from
/// 400 at 11 px on a low-density panel, and a third weight would be one more thing to get
/// right for no reading it needs.
pub const FONT_WEIGHTS: [u16; 2] = [400, 600];

/// Which of the three type sizes a piece of chrome asks for.
///
/// Named rather than numbered, because "the row's own text at 13 pt" and "the same text as
/// a heading at 15 pt" are different intents and a `0` does not say which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeStep {
    /// The smallest: a hint, a path under a name, the status strip's secondary text.
    Small,
    /// The default: chrome labels, tree rows, tab names.
    Body,
    /// The largest: the window's own title, an onboarding heading.
    Large,
}

impl TypeStep {
    /// Its index into [`TYPE_SCALE`].
    pub const fn index(self) -> usize {
        match self {
            TypeStep::Small => 0,
            TypeStep::Body => 1,
            TypeStep::Large => 2,
        }
    }

    /// Its size in points, from the **overridden** scale when one is supplied.
    ///
    /// The `scale` argument is `Option<&[f32]>` and not a `&[f32]`: a person's
    /// `ui.type_scale` with three entries and one with none are both possible, and a
    /// wrong-length list falls back to the constant rather than indexing past its end.
    pub fn pt(self, scale: Option<&[f32]>) -> f32 {
        scale
            .filter(|s| s.len() == TYPE_SCALE.len())
            .and_then(|s| s.get(self.index()).copied())
            .unwrap_or(TYPE_SCALE[self.index()])
    }

    /// Its weight, from the overridden weight list when one is supplied.
    pub fn weight(self, weights: Option<&[u16]>) -> u16 {
        match self {
            // Only the largest step is bold, and that is the whole reason there are two
            // weights rather than one: a window full of 600-weight labels has no emphasis
            // anywhere in it.
            TypeStep::Large => weights
                .filter(|w| w.len() == FONT_WEIGHTS.len())
                .and_then(|w| w.last().copied())
                .unwrap_or(FONT_WEIGHTS[1]),
            _ => weights
                .filter(|w| w.len() == FONT_WEIGHTS.len())
                .and_then(|w| w.first().copied())
                .unwrap_or(FONT_WEIGHTS[0]),
        }
    }
}

/// The focus ring the design requires: "An always-visible focus ring (a 2 px accent),
/// never `outline: none` without a replacement". "An always-visible focus ring (a 2 px
/// accent), never `outline: none` without a replacement".
///
/// Two claims and both are checkable:
///
/// * **2 px** — [`DEFAULT_WIDTH_PX`], overridable through `ui.focus_ring_px`.
/// * **always-visible** — [`DEFAULT_ENABLED`] is `true`, and `ui.focus_ring` exists as a
///   bool so that a person can turn it off deliberately. A ring that is off by default is
///   not always visible, and that is the case `tests/theme_contrast.rs` asserts against.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusRing {
    pub enabled: bool,
    pub width_px: f32,
}

impl Default for FocusRing {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_ENABLED,
            width_px: DEFAULT_WIDTH_PX,
        }
    }
}

/// 2 px, from the design's "(a 2 px accent)".
pub const DEFAULT_WIDTH_PX: f32 = 2.0;

/// `true`, because the design says *always*-visible.
pub const DEFAULT_ENABLED: bool = true;

/// Motion, the design: "120–180 ms, `ease-out`; it respects `prefers-reduced-motion`".
/// "120–180 ms, `ease-out`; it respects `prefers-reduced-motion`".
///
/// ## The two readers of the two keys
///
/// This struct is the **schema's** half and it is where the two keys are read:
/// [`Motion::from_settings`] reads `ui.animations` and `ui.animation_ms`, and the
/// **ceiling** motion allows ([`Motion::POLISH_MAX_MS`]) is applied by
/// [`Motion::effective_duration_ms`] — the value *as it is used*, not the value as it
/// was written down.
///
/// The **platform's** half — the OS's own `prefers-reduced-motion` — is not here: it is
/// a door into the window (`emuterra_ui::motion::ReducedMotion`), and the window owns
/// the clock and the drawing. The rule it produces is the same wherever it is asked:
/// reduced motion turns the motion **off** and can never turn it **on**.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub enabled: bool,
    pub duration_ms: f32,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            enabled: default_bool("ui.animations"),
            duration_ms: default_f64("ui.animation_ms") as f32,
        }
    }
}

impl Motion {
    /// The design's window, as a range a caller can assert against.
    ///
    /// The **range**, not the default.
    pub const MIN_MS: f32 = 120.0;
    pub const MAX_MS: f32 = 180.0;

    /// The **ceiling** motion allows.
    ///
    /// `ui.animation_ms` accepts up to 2000 ms, so a person who wrote 1000 would
    /// otherwise get an animation the bar forbids. The bound is applied where the
    /// value goes through ([`Motion::effective_duration_ms`]), not where it is
    /// written down, so the file still says what the person asked for.
    pub const POLISH_MAX_MS: f32 = 200.0;

    /// The two keys the schema owns, read.
    ///
    /// This is the **first reader** of `ui.animations` and `ui.animation_ms`: until
    /// this method existed the two keys were in the schema and nothing read them,
    /// which is a promise the program did not keep.
    ///
    /// The value is read **as it was written**.
    pub fn from_settings(settings: &Settings) -> Motion {
        Motion {
            enabled: settings.bool_or_default("ui.animations"),
            duration_ms: settings.num_or_default("ui.animation_ms"),
        }
    }

    /// The duration an animation **actually uses**.
    ///
    /// Three rules, and each is a refusal:
    ///
    /// * **motion off → nothing**: the duration is zero, so there is no animation to
    ///   time.
    /// * **never above [`Motion::POLISH_MAX_MS`]**: the upper bound, and the
    ///   reason a person's 2000 ms does not become a two-second fade.
    /// * **never below zero**: a negative duration is not a duration.
    pub fn effective_duration_ms(&self) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        self.duration_ms.clamp(0.0, Self::POLISH_MAX_MS)
    }

    /// The OS's own answer about reduced motion.
    ///
    /// It turns the motion **off** and it can never turn it **on**: a person who
    /// asked for animations has asked for them *on this machine*, and the machine's
    /// answer is the one that says "no motion, please".
    pub fn reduced_motion(self, reduced: bool) -> Motion {
        if reduced {
            Motion {
                enabled: false,
                ..self
            }
        } else {
            self
        }
    }

    /// The easing, named so it is not re-derived per call site.
    ///
    /// `ease-out` is the cubic `1 - (1 - t)^3`. It is written out because a caller that
    /// wants "the standard easing" should not have to know which standard.
    pub fn ease_out(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    /// Whether a duration is inside the design's window.
    pub fn duration_is_in_range(ms: f32) -> bool {
        (Self::MIN_MS..=Self::MAX_MS).contains(&ms)
    }
}

/// The border width, in whole spacing units.
///
/// A border is a **UI component boundary** rather than a decoration, so it is drawn with
/// the width of one spacing unit rather than a hairline of a pixel: a 1 px line between two
/// surfaces of `#1e1e1e` and `#252526` measures 1.15:1, which is invisible, and the
/// `border` role exists precisely so that the line is at least
/// [`crate::themes::DECORATIVE`]-visible.
pub const BORDER_UNITS: usize = 1;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_densities_are_ordered_and_on_the_grid() {
        for unit in [2.0f32, 4.0, 6.0, 8.0] {
            for base in [4.0f32, 8.0, 12.0, 16.0, 20.0, 24.0, 32.0, 48.0] {
                assert!(
                    Density::ordering_holds(base, unit),
                    "comfortable < compact or compact < dense for base {base} and unit \
                     {unit}: {:?}",
                    Density::ALL.map(|d| d.row_px(base, unit))
                );
                for d in Density::ALL {
                    let px = d.row_px(base, unit);
                    let n = (px / unit).round();
                    assert!(
                        (px / unit - n).abs() < 1e-4,
                        "{d} gives {px} px, which is not a whole number of {unit} px units"
                    );
                }
            }
        }
    }

    #[test]
    fn the_three_modes_are_distinct_whenever_there_is_room_for_three() {
        // `MIN_DISTINCT_BASE_UNITS` is the claim, and this is the measurement of where it
        // starts holding. Written as a **search** over the boundary rather than a list of
        // values, because a list would be the same three numbers as the assert above and
        // would not notice the boundary moving.
        let unit = 4.0f32;
        let first_distinct = (1usize..=12)
            .find(|units| Density::are_distinct(*units as f32 * unit, unit))
            .expect("some base gives three distinct heights");
        assert_eq!(
            first_distinct,
            Density::MIN_DISTINCT_BASE_UNITS,
            "the boundary at which the modes become distinct moved to {first_distinct} units; \
             either the constant is stale or a ratio in the table changed"
        );
    }

    #[test]
    fn a_base_too_short_for_three_modes_says_so_rather_than_pretending() {
        // 12 px at a 4 px unit is three units, which is the clamp, so compact and dense
        // collapse onto comfortable. The function that reports this exists so the density
        // menu can say "these two are the same here" instead of offering a choice that
        // does nothing.
        assert!(!Density::are_distinct(12.0, 4.0));
        assert_eq!(
            Density::ALL.map(|d| d.row_px(12.0, 4.0)),
            [12.0, 12.0, 12.0]
        );
        assert!(
            Density::are_distinct(20.0, 4.0),
            "the shipped default (ui.tree_row_height 20, ui.spacing_unit 4) must give three \
             distinct heights"
        );
    }

    #[test]
    fn the_documented_numbers_are_the_numbers() {
        assert_eq!(Density::Comfortable.row_px(20.0, 4.0), 20.0);
        assert_eq!(Density::Compact.row_px(20.0, 4.0), 16.0);
        assert_eq!(Density::Dense.row_px(20.0, 4.0), 12.0);
    }

    #[test]
    fn a_row_never_shrinks_below_what_it_can_show() {
        // A base of one unit: `dense` would be `floor(1 * 2/3) = 0`, which is a tree with
        // no rows at all.
        for base in [0.0f32, 1.0, 4.0, 8.0, 11.0] {
            let px = Density::Dense.row_px(base, 4.0);
            assert!(
                px >= MIN_ROW_UNITS as f32 * 4.0,
                "a base of {base} px gave a dense row of {px} px, below the {MIN_ROW_UNITS}-unit \
                 floor"
            );
        }
    }

    #[test]
    fn a_zero_spacing_unit_does_not_divide_by_zero() {
        for d in Density::ALL {
            // A zero unit is a misconfiguration; the answer is the base that was asked
            // for, not a row that has no height.
            assert_eq!(
                d.row_px(20.0, 0.0),
                20.0,
                "{d} produced something other than the base"
            );
            assert_eq!(d.pad_px(0.0), 0.0, "{d} invented padding from no unit");
            assert_eq!(d.gap_px(0.0), 0.0);
            assert_eq!(d.row_units(20.0, 0.0), MIN_ROW_UNITS);
        }
    }

    #[test]
    fn motion_is_inside_the_window_9_10_gives_it() {
        assert!(Motion::duration_is_in_range(120.0));
        assert!(Motion::duration_is_in_range(150.0));
        assert!(Motion::duration_is_in_range(180.0));
        assert!(!Motion::duration_is_in_range(119.0));
        assert!(!Motion::duration_is_in_range(181.0));
    }

    #[test]
    fn ease_out_starts_at_zero_ends_at_one_and_is_monotone() {
        assert_eq!(Motion::ease_out(0.0), 0.0);
        assert_eq!(Motion::ease_out(1.0), 1.0);
        let mut last = f32::MIN;
        for i in 0..=100 {
            let v = Motion::ease_out(i as f32 / 100.0);
            assert!(v >= last, "ease_out went backwards at t={i}");
            last = v;
        }
        // Out-of-range input is clamped rather than extrapolated, because a caller
        // computing `ease_out(elapsed / duration)` past the end would otherwise get a
        // value above 1 and animate an alpha past 1.
        assert_eq!(Motion::ease_out(2.0), 1.0);
        assert_eq!(Motion::ease_out(-1.0), 0.0);
    }

    #[test]
    fn the_focus_ring_is_on_by_default_and_two_pixels_wide() {
        let ring = FocusRing::default();
        assert!(
            ring.enabled,
            "the focus ring is off by default, so it is not *always* visible"
        );
        assert_eq!(ring.width_px, 2.0);
    }

    #[test]
    fn only_the_largest_type_step_is_bold() {
        let small = TypeStep::Small.weight(None);
        let body = TypeStep::Body.weight(None);
        let large = TypeStep::Large.weight(None);
        assert_eq!(small, FONT_WEIGHTS[0]);
        assert_eq!(body, FONT_WEIGHTS[0]);
        assert_eq!(large, FONT_WEIGHTS[1]);
        // An override of the wrong length falls back rather than indexing past its end.
        assert_eq!(TypeStep::Large.weight(Some(&[700])), FONT_WEIGHTS[1]);
        assert_eq!(TypeStep::Body.weight(Some(&[])), FONT_WEIGHTS[0]);
    }

    #[test]
    fn an_overridden_type_scale_of_the_wrong_length_falls_back() {
        assert_eq!(TypeStep::Body.pt(Some(&[10.0, 12.0])), TYPE_SCALE[1]);
        assert_eq!(TypeStep::Body.pt(Some(&[10.0, 12.0, 14.0])), 12.0);
        assert_eq!(TypeStep::Body.pt(None), TYPE_SCALE[1]);
    }
}
