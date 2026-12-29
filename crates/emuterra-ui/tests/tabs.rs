//! The **Settings page's tab** in the strip's arithmetic.
//!
//! ## Why this file exists
//!
//! The tab list is asked what a tab *is* (`tabs::tab_at`), and every session in the
//! window is reached through that answer. A page that joined the strip in the
//! **middle** would shift every session tab by one, and nothing about that change
//! looks wrong: the window draws, the keys are typed, and they arrive at a session the
//! person cannot see. So the page's own place is a claim with tests on it, in the pure
//! arithmetic and not only through a window.
//!
//! The strip's arithmetic is also tested in `src/tabs.rs`'s own `mod tests` and in
//! `tests/panes.rs`. The claims here
//! — the page's kind, its **last** place, the sessions that do not move, and the tab
//! that is left showing when the page is closed.

use emuterra_ui::tabs::{
    active_after_close, tab_at, tab_count, tab_list, tab_of_session, Pages, TabKind,
};

/// Local, SSH, serial and telnet sessions all enter the same pane allocator.
/// Independent allocator handles therefore cannot give two session kinds the
/// same IPC session identity.
#[test]
fn local_and_ssh_sessions_never_share_a_pane_identity() {
    let mut local_sessions = emuterra_ui::pane_tree::PaneIds::new();
    let local = local_sessions.allocate();
    let mut ssh_sessions = emuterra_ui::pane_tree::PaneIds::new();
    let ssh = ssh_sessions.allocate();

    assert_ne!(local, ssh, "the session IDs must be process-wide");
}

/// **The page is a tab kind, and it owns no session.**
///
/// The claim is what `session()` answers, because that is the door every caller goes
/// through to reach a pane: a kind that answered a session index would hand the
/// window a pane that is not the page's, and the page owns none.
#[test]
fn the_page_is_a_tab_kind_and_owns_no_session() {
    assert_eq!(
        TabKind::Settings.session(),
        None,
        "the Settings page owns no session, exactly as Home and the Files tab do"
    );
    assert_eq!(TabKind::Home.session(), None);
    assert_eq!(TabKind::Files.session(), None);
    assert_eq!(TabKind::Session(0).session(), Some(0));
    assert_eq!(TabKind::Session(2).session(), Some(2));
}

/// **The page is last**: Home (when it is on), the session tabs, then the page.
#[test]
fn the_page_is_last_in_the_strip() {
    assert_eq!(
        tab_list(
            true,
            2,
            Pages {
                settings: true,
                ..Pages::default()
            }
        ),
        vec![
            TabKind::Home,
            TabKind::Session(0),
            TabKind::Session(1),
            TabKind::Settings
        ],
        "the page follows every session tab"
    );
    assert_eq!(
        tab_list(
            false,
            2,
            Pages {
                settings: true,
                ..Pages::default()
            }
        ),
        vec![TabKind::Session(0), TabKind::Session(1), TabKind::Settings],
        "and with Home off it is still last"
    );
    // A window whose only tab is the page still counts it, and nothing else.
    assert_eq!(
        tab_list(
            true,
            0,
            Pages {
                settings: true,
                ..Pages::default()
            }
        ),
        vec![TabKind::Home, TabKind::Settings]
    );
    assert_eq!(
        tab_count(
            true,
            2,
            Pages {
                settings: true,
                ..Pages::default()
            }
        ),
        4
    );
    assert_eq!(tab_count(false, 2, emuterra_ui::tabs::Pages::default()), 2);
}

/// **The Files page is in the strip**, **after** the sessions and **after**
/// the Settings page.
///
/// The order is the rule: opening the Files page moves no session tab, and
/// opening the Settings page moves no session tab either — the two pages sit
/// behind the sessions and are counted by their own flags.
#[test]
fn the_files_page_is_in_the_strip_after_the_settings_page() {
    assert_eq!(
        tab_list(
            true,
            2,
            Pages {
                settings: true,
                files: true,
                ..Pages::default()
            }
        ),
        vec![
            TabKind::Home,
            TabKind::Session(0),
            TabKind::Session(1),
            TabKind::Settings,
            TabKind::Files,
        ],
        "the Files page follows the sessions and the Settings page"
    );
    assert_eq!(
        tab_list(
            true,
            2,
            Pages {
                files: true,
                ..Pages::default()
            }
        ),
        vec![
            TabKind::Home,
            TabKind::Session(0),
            TabKind::Session(1),
            TabKind::Files,
        ],
        "and with the Settings page closed it takes its place"
    );
    assert_eq!(
        tab_count(
            true,
            2,
            Pages {
                settings: true,
                files: true,
                ..Pages::default()
            }
        ),
        5
    );
    assert_eq!(
        tab_count(
            true,
            2,
            Pages {
                settings: true,
                ..Pages::default()
            }
        ),
        4
    );
}

/// **The Files page does not shift the sessions** — the same rule the
/// Settings page has, and the reason the flag is a flag of its own.
#[test]
fn the_files_page_does_not_shift_the_session_tabs() {
    for home in [false, true] {
        for tabs in 0..5 {
            for s in 0..tabs {
                let index = tab_of_session(home, s);
                assert_eq!(
                    tab_at(home, tabs, Pages::default(), index),
                    Some(TabKind::Session(s)),
                    "home={home} tabs={tabs} session={s}, no page"
                );
                assert_eq!(
                    tab_at(
                        home,
                        tabs,
                        Pages {
                            settings: true,
                            files: true,
                            ..Pages::default()
                        },
                        index
                    ),
                    Some(TabKind::Session(s)),
                    "home={home} tabs={tabs} session={s}, both pages open — the same \
                     session at the same tab index"
                );
            }
        }
    }
}

/// **Closing the Files page leaves the sessions where they were** — the tab
/// **before** it takes its place, and that is a session tab (or Home).
#[test]
fn closing_the_files_page_leaves_the_sessions_where_they_were() {
    for home in [false, true] {
        for tabs in 1..4 {
            let page = tab_count(
                home,
                tabs,
                Pages {
                    settings: false,
                    files: true,
                    ..Pages::default()
                },
            ) - 1;
            let now = active_after_close(
                home,
                tabs,
                Pages {
                    settings: false,
                    files: true,
                    ..Pages::default()
                },
                page,
                page,
            );
            assert_eq!(
                now,
                page - 1,
                "home={home} tabs={tabs}: the tab before the Files page took its place"
            );
            assert_eq!(
                tab_at(home, tabs, Pages::default(), now),
                Some(TabKind::Session(tabs - 1)),
                "and it is the last session tab, not the page"
            );
        }
    }
}

/// **Closing the Settings page leaves the Files page in its place** — the
/// Files tab moves down into the gap, and it is the tab that shows.
#[test]
fn closing_the_settings_page_leaves_the_files_page_in_its_place() {
    for home in [false, true] {
        for tabs in 0..4 {
            let settings = tab_count(
                home,
                tabs,
                Pages {
                    settings: true,
                    files: true,
                    ..Pages::default()
                },
            ) - 2;
            let now = active_after_close(
                home,
                tabs,
                Pages {
                    settings: true,
                    files: true,
                    ..Pages::default()
                },
                settings,
                settings,
            );
            assert_eq!(
                now, settings,
                "home={home} tabs={tabs}: the Files page moved into the gap and shows"
            );
            assert_eq!(
                tab_at(
                    home,
                    tabs,
                    Pages {
                        settings: false,
                        files: true,
                        ..Pages::default()
                    },
                    now
                ),
                Some(TabKind::Files),
                "and the index the tab now has is the Files page's"
            );
        }
    }
}

/// **The page does not shift the sessions**: `tab_of_session` is the same number with
/// the page in the strip or not, and `tab_at` names the same session at that number.
///
/// This is the whole reason the page is last. A page inserted second would make every
/// `tab_of_session` answer one too small, and the window would type into the tab before
/// the one the person clicked.
#[test]
fn the_page_does_not_shift_the_session_tabs() {
    for home in [false, true] {
        for tabs in 0..5 {
            for s in 0..tabs {
                let without = tab_of_session(home, s);
                let with = tab_of_session(home, s);
                assert_eq!(without, with, "the conversion takes no page");
                assert_eq!(
                    tab_at(home, tabs, Pages::default(), without),
                    Some(TabKind::Session(s)),
                    "home={home} tabs={tabs} session={s}, no page"
                );
                assert_eq!(
                    tab_at(
                        home,
                        tabs,
                        Pages {
                            settings: true,
                            files: false,
                            ..Pages::default()
                        },
                        with
                    ),
                    Some(TabKind::Session(s)),
                    "home={home} tabs={tabs} session={s}, page open — the same session \
                     at the same tab index"
                );
            }
            // And the page's own index is exactly where the sessions stop.
            let page = tab_count(
                home,
                tabs,
                Pages {
                    settings: true,
                    files: false,
                    ..Pages::default()
                },
            ) - 1;
            assert_eq!(
                tab_at(
                    home,
                    tabs,
                    Pages {
                        settings: true,
                        files: false,
                        ..Pages::default()
                    },
                    page
                ),
                Some(TabKind::Settings)
            );
            assert_eq!(
                tab_at(home, tabs, Pages::default(), page),
                None,
                "without the page, that index names no tab"
            );
        }
    }
}

/// **Closing the page leaves the sessions where they were**: the tab that was active
/// was the page, so the answer is the tab **before** it — a session tab — and not the
/// page's own index.
///
/// The answer is asked again with the page gone, and it must name the same session:
/// a page that left the strip a session short would answer a tab that closed with it.
#[test]
fn closing_the_page_leaves_the_sessions_where_they_were() {
    for home in [false, true] {
        for tabs in 1..4 {
            let page = tab_count(
                home,
                tabs,
                Pages {
                    settings: true,
                    files: false,
                    ..Pages::default()
                },
            ) - 1;
            let now = active_after_close(
                home,
                tabs,
                Pages {
                    settings: true,
                    files: false,
                    ..Pages::default()
                },
                page,
                page,
            );
            assert_eq!(
                now,
                page - 1,
                "home={home} tabs={tabs}: the tab before the page took its place"
            );
            assert_eq!(
                tab_at(home, tabs, Pages::default(), now),
                Some(TabKind::Session(tabs - 1)),
                "and it is the last session tab, not the page"
            );
            assert_ne!(
                tab_at(home, tabs, Pages::default(), now),
                Some(TabKind::Settings),
                "the page is gone, and nothing answers with its index"
            );
        }
    }
    // With no session tabs at all, Home is what is left showing.
    assert_eq!(
        active_after_close(
            true,
            0,
            Pages {
                settings: true,
                ..Pages::default()
            },
            1,
            1
        ),
        0
    );
}

/// **A session close while the page is open never answers the page's index.**
///
/// The page is last, so a clamp over "the tabs that are left" would land on it the day
/// the last session closes — and a page with no session behind it is exactly the state
/// the window must not be left in. The clamp counts the tabs that are still
/// **sessions**.
#[test]
fn closing_the_last_session_with_the_page_open_shows_home_or_the_session_before() {
    // Two sessions and the page; the second session is active and closes.
    assert_eq!(
        active_after_close(
            true,
            2,
            Pages {
                settings: true,
                ..Pages::default()
            },
            2,
            1
        ),
        1,
        "the first session takes its place; the page is not a session"
    );
    // One session and the page, Home off: the only session closes, so the answer is
    // the window's last index — the window itself closes through `close_pane`'s own
    // return value, not through this number.
    assert_eq!(
        active_after_close(
            false,
            1,
            Pages {
                settings: true,
                ..Pages::default()
            },
            0,
            0
        ),
        0
    );
    // Home on: Home is the floor, and it is not the page.
    assert_eq!(
        active_after_close(
            true,
            1,
            Pages {
                settings: true,
                ..Pages::default()
            },
            1,
            0
        ),
        0
    );
}

/// The strip's sizes follow the interface's scale: at twice the scale a tab is
/// twice as wide, its cross twice the target, and the same words fit in it.
#[test]
fn the_tab_strip_follows_the_interface_scale() {
    use emuterra_ui::chrome::{self, ChromeConfig, Hit, Measurer, SessionKind, Tab};
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let tab = |title: &str, home: bool| Tab {
        title: title.into(),
        color: None,
        active: false,
        kind: SessionKind::Local,
        connected: true,
        home,
        broadcast: false,
        agent: false,
    };
    let tabs = [
        tab("", true),
        tab(
            "deploy@a-rather-long-host-name.example: /srv/www/releases",
            false,
        ),
        tab("x", false),
    ];
    let strip_at = |scale: f32| {
        let cfg = ChromeConfig::from_settings_with_scale(&Default::default(), scale);
        let size = ((1400.0 * scale) as u32, (900.0 * scale) as u32);
        let layout = chrome::layout(size, &cfg);
        chrome::tab_strip(&layout, &cfg, &Measurer::new(&font, cfg.font_px), &tabs, 0)
    };
    let one = strip_at(1.0);
    for scale in [1.5f32, 2.0] {
        let many = strip_at(scale);
        for (a, b) in one.tabs.iter().zip(&many.tabs) {
            assert_eq!(a.hit, b.hit);
            // The label's own width is not exactly linear in the type size.
            assert!(
                (b.band.w - a.band.w * scale).abs() <= a.band.w * scale * 0.02,
                "{:?} at {scale}: {} px, not {} px",
                a.hit,
                b.band.w,
                a.band.w * scale
            );
        }
        let close = |plan: &chrome::TabStripPlan| {
            plan.closes
                .iter()
                .find(|s| s.hit == Hit::TabClose(1))
                .expect("a cross")
                .band
        };
        assert!(
            (close(&many).w - close(&one).w * scale).abs() < 0.01,
            "the cross's target at {scale} is {} px",
            close(&many).w
        );
    }
    // Squeezed to the minimum, the strip's narrowest tab and its arrows.
    let many_tabs: Vec<Tab> = (0..30).map(|_| tab("x", false)).collect();
    for scale in [1.0f32, 1.5, 2.0] {
        let cfg = ChromeConfig::from_settings_with_scale(&Default::default(), scale);
        let size = ((1400.0 * scale) as u32, (900.0 * scale) as u32);
        let layout = chrome::layout(size, &cfg);
        let plan = chrome::tab_strip(
            &layout,
            &cfg,
            &Measurer::new(&font, cfg.font_px),
            &many_tabs,
            0,
        );
        let arrow = plan.left_arrow.expect("thirty tabs overflow").band.w;
        assert!(
            (arrow - 20.0 * scale).abs() < 0.01,
            "arrow {arrow} at {scale}"
        );
        let w = plan.tabs[0].band.w;
        assert!((w - 96.0 * scale).abs() < 0.01, "tab {w} at {scale}");
    }
}
