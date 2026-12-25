//! The "when does a write apply" metadata names only keys the schema has, and
//! no key is in both lists.

use emuterra_session::defaults::{
    applies, spec_for, Applies, APPLIES_AFTER_RESTART, APPLIES_TO_NEW_SESSIONS,
};

#[test]
fn every_listed_key_is_a_schema_key_and_in_one_list_only() {
    for key in APPLIES_AFTER_RESTART.iter().chain(APPLIES_TO_NEW_SESSIONS) {
        assert!(spec_for(key).is_some(), "{key} is not in the schema");
    }
    for key in APPLIES_AFTER_RESTART {
        assert!(
            !APPLIES_TO_NEW_SESSIONS.contains(key),
            "{key} is in both lists"
        );
        assert_eq!(applies(key), Applies::Restart);
    }
    assert_eq!(applies("terminal.scrollback_lines"), Applies::NewSession);
    assert_eq!(applies("ui.theme"), Applies::Live);
}
