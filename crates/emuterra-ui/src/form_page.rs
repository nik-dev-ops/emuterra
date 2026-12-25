//! ## What this module is
//!
//! The form page is the container the panel became: a **tab** in the strip,
//! drawn in the band over the terminal, with the panel's own rows as its
//! content.
//!
//! * the **content** is at most **760 px** wide and **left-aligned** in the page
//!   with a **24 px** page margin;
//!
//! ## Why the facts live **here** and not in the painter
//!
//! Because the painter and the hit map must agree: a field drawn at one x and
//! clicked at another is the defect this repository keeps finding. So every
//! number this module produces is read by **both** — the painter
//! ([`crate::chrome::paint_form_page`]) and the hit map
//! ([`crate::chrome::form_page_hits`]) — and there is exactly one place that
//! decides what they are.
//!
//! ## Why the Settings page's functions are **reused**
//!
//! [`crate::settings_page::section_label_column`] measures the label column of a
//! section and [`crate::settings_page::section_field_width`] measures the field
//! width. The form page measures the **same** two numbers over its **own** rows
//! — the rows of a [`crate::modal::ModalRow`], not of a
//! [`crate::settings_page::PageRow`] — so the two share the *rules* and not a
//! second copy of them: the tokens ([`crate::look::FormTokens`]) hold the
//! numbers, and the two measurements above hold the arithmetic.

use crate::chrome::{Band, ChromeConfig, Measurer};
use crate::look::FormTokens;

/// The **content's** widest width.
///
/// 760 logical pixels, scaled by the chrome's own scale like every other band
/// in the window — the reason a zoomed window's form page keeps its
/// proportions.
pub const CONTENT_MAX_W: f32 = 760.0;

/// The **page's** margin.
///
/// The content is **left-aligned** in the page with a 24 px margin, so a form
/// page in a wide window is a narrow column of fields on the left and empty
/// space on the right.
pub const PAGE_MARGIN: f32 = 24.0;

/// The **one** label column of a form.
///
/// The widest label of the form's **input**, **secret** and **select** rows,
/// plus the token's `label_col_gap` (sixteen pixels), clamped to
/// `[label_col_min, label_col_max]` — [140, 300] at the shipped scale.
pub fn form_label_column(
    rows: &[crate::modal::ModalRow],
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
) -> f32 {
    let tokens = FormTokens::from(cfg);
    let widest = rows
        .iter()
        .filter_map(|row| match row {
            crate::modal::ModalRow::Input { label, .. }
            | crate::modal::ModalRow::Secret { label, .. }
            | crate::modal::ModalRow::Select { label, .. }
            | crate::modal::ModalRow::Labelled { label, .. } => Some(m.width(label)),
            _ => None,
        })
        .fold(0.0f32, f32::max);
    (widest + tokens.label_col_gap).clamp(tokens.label_col_min, tokens.label_col_max)
}

/// The **one** field width of a form.
///
/// `clamp(available − label column, 280, 520)` — the **same** arithmetic the
/// Settings page uses ([`crate::settings_page::section_field_width`]), so a
/// form page and the Settings page draw their fields at the same width and a
/// person sees one column of fields in the whole program.
pub fn form_field_width(available: f32, label_col: f32, cfg: &ChromeConfig) -> f32 {
    crate::settings_page::section_field_width(available, label_col, cfg)
}

/// The columns a form page's rows share.
///
/// ## What is in here
///
/// The **label column**, the **field width** and whether the fields **stack**
/// under their labels.
///
/// ## Why a **stacked** row is a normal row and not a broken one
///
/// Because a control that does not fit is a control that is **not drawn** — the
/// row shows its label and nothing else, and the setting it names cannot be
/// changed. So when the window is too narrow for the label column **and** the
/// field's minimum width side by side, the field goes **under** its label, at
/// the label's own x and as wide as the row allows. This is the Settings
/// page's own rule ([`crate::settings_page`]) and the form page keeps it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormColumns {
    /// The **one** label column's width.
    pub label_col: f32,
    /// The **one** field width.
    pub field_w: f32,
    /// Whether the fields stand **under** their labels instead of beside them.
    pub stacked: bool,
    /// The **content's** width — at most [`CONTENT_MAX_W`], and never wider than
    /// the room the page has.
    pub content_w: f32,
    /// The **page's** margin — [`PAGE_MARGIN`] to the left of the content, and
    /// the same to its right when the page is wide enough to hold it.
    pub margin: f32,
}

impl FormColumns {
    /// Where the **content** starts: the page's left edge plus the margin.
    pub fn content_x(&self, page_x: f32) -> f32 {
        page_x + self.margin
    }

    /// The room the content has — its width less the label column.
    pub fn available(&self) -> f32 {
        (self.content_w - self.label_col).max(0.0)
    }

    /// Where the **controls** start, in the content's own coordinates.
    pub fn control_x(&self) -> f32 {
        if self.stacked {
            0.0
        } else {
            self.label_col
        }
    }

    /// The room a control has, from its own left edge to the content's right.
    pub fn control_room(&self) -> f32 {
        if self.stacked {
            self.content_w
        } else {
            self.available()
        }
    }
}

/// The columns of a form page, for a content of `content_w` pixels.
///
/// The **available** width is the content's own width less the label column.
///
/// The **stacked** answer is asked of the **narrowest** the content can be: the
/// content is at most 760 px wide, and a window narrower than that makes it
/// narrower — so a page that shrinks past the label column **and** the field's
/// minimum width puts the fields under their labels.
pub fn form_columns(content_w: f32, label_col: f32, cfg: &ChromeConfig) -> FormColumns {
    let tokens = FormTokens::from(cfg);
    let stacked = content_w < label_col + tokens.field_min_w;
    let field_w = if stacked {
        // A **stacked** field is as wide as the row allows — up to the same
        // maximum, so a stacked form still has one column of fields and not a
        // ragged one.
        (content_w - tokens.label_col_gap).clamp(tokens.field_min_w, tokens.field_max_w)
    } else {
        form_field_width(content_w, label_col, cfg)
    };
    FormColumns {
        label_col,
        field_w,
        stacked,
        content_w,
        margin: PAGE_MARGIN * cfg.scale,
    }
}

/// The **content's** band: at most [`CONTENT_MAX_W`] wide, **left-aligned** in
/// the page with a [`PAGE_MARGIN`] margin.
///
/// A page narrower than the margin has no content: the band is empty and the
/// page draws nothing rather than a column off its own left edge.
pub fn content_band(page: &Band, cfg: &ChromeConfig) -> Band {
    let margin = PAGE_MARGIN * cfg.scale;
    let max_w = CONTENT_MAX_W * cfg.scale;
    let w = (page.w - margin * 2.0).min(max_w).max(0.0);
    Band::at(page.x + margin, page.y, w, page.h)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tokens of the shipped settings, and the face they measure with.
    fn a_face() -> (ChromeConfig, fontdue::Font) {
        let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
        (cfg, font)
    }

    /// The label column is the **one** column of the form, and it is clamped.
    #[test]
    fn the_label_column_is_the_widest_label_plus_the_gap() {
        let (cfg, font) = a_face();
        let m = Measurer::new(&font, cfg.font_px);
        let tokens = FormTokens::from(&cfg);
        let rows = vec![
            crate::modal::ModalRow::Input {
                key: "a".into(),
                label: "Host".into(),
                field: crate::field::Field::default(),
            },
            crate::modal::ModalRow::Input {
                key: "b".into(),
                label: "A much longer label here".into(),
                field: crate::field::Field::default(),
            },
        ];
        let column = form_label_column(&rows, &m, &cfg);
        let widest = m.width("A much longer label here");
        assert!(
            (column - (widest + tokens.label_col_gap).min(tokens.label_col_max)).abs() < 0.51,
            "the column {column} is not the widest label plus the gap"
        );
        assert!(
            column >= tokens.label_col_min - 0.01 && column <= tokens.label_col_max + 0.01,
            "the column {column} is outside [{}, {}]",
            tokens.label_col_min,
            tokens.label_col_max
        );
    }

    /// The field width is clamped, and it is the **same** clamp the Settings
    /// page uses.
    #[test]
    fn the_field_width_is_the_settings_pages_field_width() {
        let (cfg, _) = a_face();
        for available in [200.0, 400.0, 600.0, 900.0] {
            assert_eq!(
                form_field_width(available, 200.0, &cfg),
                crate::settings_page::section_field_width(available, 200.0, &cfg),
                "the two answers differ for {available}"
            );
        }
    }

    /// A narrow page **stacks**: the field goes under its label, so it is
    /// still drawn.
    #[test]
    fn a_page_too_narrow_for_the_column_stacks_its_fields() {
        let (cfg, _) = a_face();
        let tokens = FormTokens::from(&cfg);
        let columns = form_columns(tokens.label_col_min, tokens.label_col_min, &cfg);
        assert!(columns.stacked, "the page stacks");
        assert_eq!(
            columns.control_x(),
            0.0,
            "and the field is at the label's x"
        );
    }

    /// A wide page does **not** stack, and its field is at the maximum width.
    #[test]
    fn a_wide_page_keeps_its_fields_beside_their_labels() {
        let (cfg, _) = a_face();
        let tokens = FormTokens::from(&cfg);
        let columns = form_columns(CONTENT_MAX_W * cfg.scale, tokens.label_col_min, &cfg);
        assert!(!columns.stacked, "the page does not stack");
        assert!(
            (columns.field_w - tokens.field_max_w).abs() < 0.51,
            "the field is {} and not the maximum {}",
            columns.field_w,
            tokens.field_max_w
        );
    }

    /// The content is at most 760 px and left-aligned with a 24 px margin.
    #[test]
    fn the_content_is_capped_and_left_aligned() {
        let (cfg, _) = a_face();
        let page = Band::at(0.0, 0.0, 1600.0, 900.0);
        let content = content_band(&page, &cfg);
        assert!(
            (content.w - CONTENT_MAX_W * cfg.scale).abs() < 0.51,
            "the content is {} wide",
            content.w
        );
        assert!(
            (content.x - PAGE_MARGIN * cfg.scale).abs() < 0.51,
            "the content starts at {} and not at the margin",
            content.x
        );
    }
}
