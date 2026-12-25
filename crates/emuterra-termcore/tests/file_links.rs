//! `file:` links are opt-in. Own test binary: the switch is process-wide.

use emuterra_termcore::url::{scheme_is_allowed, set_file_links_allowed};

#[test]
fn file_links_are_refused_until_the_person_opts_in() {
    assert!(!scheme_is_allowed("file:///C:/Users/x/a.exe"));
    set_file_links_allowed(true);
    assert!(scheme_is_allowed("file:///tmp/a"));
    set_file_links_allowed(false);
    assert!(!scheme_is_allowed("file:///tmp/a"));
}
