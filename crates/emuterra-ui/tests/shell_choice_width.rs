//! The **shell selector's** width follows its own text.
//!
//! ## The defect
//!
//! The selector in the tab strip's right-hand end — *Default shell*, or
//! whatever the person chose — had a **fixed** width of 144 px. That number
//! is a number of **pixels at 96 dpi**: it is not scaled with the interface,
//! so at 150 % and 200 % the label did not fit and the painter **ellipsized**
//! it — *Default …* — while the same window had room for it.
//!
//! ## What is pinned here
//!
//! * the selector is **wide enough for its own longest option** at 100 %,
//!   150 % and 200 % — the width the painter measures the label with, plus
//!   the same air around it that the painter leaves;
//! * the **dropdown's rows** are the same width as the selector, so an option
//!   is not cut in the list either;
//! * and the width is the **one** function's answer, so the hit map's target
//!   and the painted plate cannot disagree about it.

use emuterra_session::Settings;
use emuterra_ui::chrome::{self, ChromeConfig, Measurer, ShellChoiceState};

/// The face the chrome's labels are measured with — Inter, the face the
/// window draws.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled Inter");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The window's **logical** size.
const SIZE: (u32, u32) = (1169, 635);

/// The three scales the row names.
const SCALES: [f32; 3] = [1.0, 1.5, 2.0];

/// The options a person can choose — the shortest and the longest.
fn labels() -> Vec<String> {
    vec![
        emuterra_session::tr!("local-shell.default").to_string(),
        "A shell with a much longer name than the default".to_string(),
    ]
}

#[test]
fn the_shell_selector_is_wide_enough_for_its_own_longest_option_at_every_scale() {
    let font = a_font();
    for scale in SCALES {
        let settings = Settings::default();
        let cfg = ChromeConfig::from_settings_with_scale(&settings, scale);
        let measurer = Measurer::new(&font, cfg.font_px);
        let layout = chrome::layout(SIZE, &cfg);
        let options = labels();
        let plan = chrome::tab_strip_with_shell_choice(
            &layout,
            &cfg,
            &measurer,
            &[],
            0,
            ShellChoiceState {
                labels: &options,
                open: false,
            },
        );
        let band = plan
            .shell_choice
            .expect("the shell selector is always planned")
            .band;
        for label in &options {
            let needed = chrome::shell_choice_label_width(&cfg, &measurer, label);
            assert!(
                band.w >= needed,
                "at {} % the shell selector is {} px wide and the label {:?} needs {} px — \
                 the text is cut",
                (scale * 100.0) as i32,
                band.w,
                label,
                needed
            );
        }
    }
}

#[test]
fn the_dropdowns_rows_are_the_same_width_as_the_selector() {
    let font = a_font();
    let settings = Settings::default();
    let cfg = ChromeConfig::from_settings_with_scale(&settings, 2.0);
    let measurer = Measurer::new(&font, cfg.font_px);
    let layout = chrome::layout(SIZE, &cfg);
    let options = labels();
    let plan = chrome::tab_strip_with_shell_choice(
        &layout,
        &cfg,
        &measurer,
        &[],
        0,
        ShellChoiceState {
            labels: &options,
            open: true,
        },
    );
    let selector = plan.shell_choice.expect("the selector").band;
    for row in &plan.shell_options {
        assert_eq!(
            row.band.w, selector.w,
            "an option row is {} px wide and the selector is {} px — the option is cut in the \
             list but not in the selector",
            row.band.w, selector.w
        );
    }
}
