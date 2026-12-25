//! Native Windows high-contrast support.
//!
//! The OS call sits behind [`HighContrastSource`]; these tests inject "high
//! contrast on" and a fake palette, so they run on every platform.

use emuterra_session::themes::Role;
use emuterra_session::Settings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::high_contrast::{self, HighContrastSource, SysPalette};

const WHITE: [u8; 3] = [255, 255, 255];
const BLACK: [u8; 3] = [0, 0, 0];

fn fake() -> SysPalette {
    SysPalette {
        window: BLACK,
        window_text: WHITE,
        highlight: [0x1a, 0xeb, 0xff],
        highlight_text: BLACK,
        btn_face: BLACK,
        btn_text: WHITE,
        gray_text: [0x3f, 0xf2, 0x3f],
        hot_light: [0xff, 0xff, 0],
    }
}

struct On(SysPalette);
impl HighContrastSource for On {
    fn palette(&self) -> Option<SysPalette> {
        Some(self.0)
    }
}
struct Off;
impl HighContrastSource for Off {
    fn palette(&self) -> Option<SysPalette> {
        None
    }
}

fn srgb(c: [u8; 3]) -> [f32; 4] {
    emuterra_session::colour::hex_to_rgba(&format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]))
        .expect("hex")
}

#[test]
fn high_contrast_on_draws_chrome_in_system_colours() {
    let s = Settings::default();
    let pal = high_contrast::active(&On(fake()), &s).expect("on and followed");
    let c = ChromeConfig::from_settings_with_high_contrast(&s, 1.0, Some(&pal));
    assert_eq!(c.text_primary, srgb(WHITE));
    assert_eq!(c.surface_2, srgb(BLACK));
    assert_eq!(c.accent, srgb([0x1a, 0xeb, 0xff]), "focus ring = highlight");
    assert_eq!(c.text_on_accent, srgb(BLACK));
    assert_eq!(
        c.role_colour(Role::TextMuted),
        Some(srgb([0x3f, 0xf2, 0x3f]))
    );
}

#[test]
fn high_contrast_off_changes_nothing() {
    let s = Settings::default();
    assert!(high_contrast::active(&Off, &s).is_none());
    let plain = ChromeConfig::from_settings_with_high_contrast(&s, 1.0, None);
    let normal = ChromeConfig::from_settings_with_scale(&s, 1.0);
    assert_eq!(plain.surface_0, normal.surface_0);
    assert_ne!(plain.accent, srgb([0x1a, 0xeb, 0xff]));
}

#[test]
fn setting_false_ignores_the_os() {
    let mut s = Settings::default();
    s.set("ui.follow_high_contrast", "false").expect("key");
    assert!(high_contrast::active(&On(fake()), &s).is_none());
}

#[test]
fn terminal_keeps_the_users_palette() {
    let s = Settings::default();
    let pal = fake();
    let on = ChromeConfig::from_settings_with_high_contrast(&s, 1.0, Some(&pal));
    let off = ChromeConfig::from_settings_with_high_contrast(&s, 1.0, None);
    assert_eq!(on.terminal_background, off.terminal_background);
}

#[test]
fn schema_has_the_key_default_true() {
    let spec = emuterra_session::defaults::spec_for("ui.follow_high_contrast").expect("spec");
    assert_eq!(spec.default, "true");
}
