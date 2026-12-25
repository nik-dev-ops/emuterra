//! The **import from another program** in the window.
//!
//! ## What this file is for
//!
//! Three claims about a person whose hosts live in another program:
//!
//! * the **Sessions** menu has a row that opens the step that asks where the
//!   hosts come from — a menu row that is drawn and does nothing is the
//!   defect this repository keeps finding;
//! * the hosts of that program come to the **same checklist** the ssh
//!   config's hosts come to, and the sessions that are **not** SSH hosts are
//!   listed with the reason;
//! * the import writes **through the product's own import**, so the window and
//!   `emt import --from …` cannot disagree about what a host of another
//!   program is.
//!
//! ## No real file and no real host
//!
//! The file is written by the test, into a temporary directory, with RFC
//! 5737's addresses (`192.0.2.0/24`) and example names.

use std::path::PathBuf;

use emuterra_ui::import_dialog::{self, ImportDialog};

/// The fixture: a temporary directory with an RDM file and a CSV file.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The RDM file, written by hand.
    fn rdm(&self) -> PathBuf {
        let path = self.path("hosts.rdm");
        std::fs::write(
            &path,
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <ArrayOfConnection>\n\
             \x20 <Connection>\n\
             \x20   <Name>web-1</Name>\n\
             \x20   <Group>PROD</Group>\n\
             \x20   <Host>192.0.2.10</Host>\n\
             \x20   <Port>2222</Port>\n\
             \x20   <UserName>root</UserName>\n\
             \x20   <Protocol>SSH</Protocol>\n\
             \x20 </Connection>\n\
             \x20 <Connection>\n\
             \x20   <Name>rdp-1</Name>\n\
             \x20   <Host>192.0.2.40</Host>\n\
             \x20   <Protocol>RDP</Protocol>\n\
             \x20 </Connection>\n\
             </ArrayOfConnection>\n",
        )
        .expect("the file is written");
        path
    }

    /// The CSV file, written by hand.
    fn csv(&self) -> PathBuf {
        let path = self.path("hosts.csv");
        std::fs::write(
            &path,
            "name,host,port,user,group\nweb-1,192.0.2.10,2222,root,PROD\n",
        )
        .expect("the file is written");
        path
    }
}

/// The **Sessions** menu has the row, and the row has the action.
#[test]
fn the_sessions_menu_has_the_row_that_opens_the_step() {
    let menu = emuterra_ui::menu_bar::menu("Sessions").expect("the Sessions menu");
    let row = menu
        .entries
        .iter()
        .find(|r| r.label_key == "menu-sessions.import-from-another-program")
        .expect("Sessions holds Import from another program…");
    assert_eq!(
        row.action,
        emuterra_ui::chrome::ChromeAction::ImportFromOther,
        "the row carries the action and not a label the window has to look up"
    );
}

/// The step reads the file **through the product's own importers**.
#[test]
fn the_step_reads_the_file_through_the_product_s_importers() {
    let fixture = Fixture::new();
    let path = fixture.rdm();
    let loaded =
        import_dialog::load_source("rdm", &path.display().to_string()).expect("the file is read");
    assert_eq!(loaded.imported.candidates.len(), 1);
    assert_eq!(loaded.imported.candidates[0].alias, "web-1");
    assert_eq!(loaded.imported.skipped.len(), 1);
    assert_eq!(loaded.imported.skipped[0].name, "rdp-1");
}

/// The hosts of another program come to the **same** checklist.
#[test]
fn the_hosts_of_another_program_come_to_the_same_checklist() {
    let fixture = Fixture::new();
    let path = fixture.rdm();
    let loaded =
        import_dialog::load_source("rdm", &path.display().to_string()).expect("the file is read");
    let mut dialog = loaded.checklist();
    let modal = dialog.modal();
    let text: Vec<String> = modal.rows.iter().map(|r| r.text()).collect();
    let joined = text.join("\n");
    assert!(joined.contains("web-1"), "{joined}");
    assert!(joined.contains("192.0.2.10"), "{joined}");
    assert!(
        joined.contains("rdp-1"),
        "the skipped one is named: {joined}"
    );
    assert!(joined.contains("RDP"), "and the reason is given: {joined}");
}

/// The import of another program writes the **values** into the bookmark.
///
/// The config's import copies nothing; this one has to copy everything,
/// because there is no `~/.ssh/config` behind a host of another program.
#[test]
fn the_import_writes_the_values_and_not_a_pointer() {
    let fixture = Fixture::new();
    let path = fixture.rdm();
    let loaded =
        import_dialog::load_source("rdm", &path.display().to_string()).expect("the file is read");
    let mut dialog = loaded.checklist();
    dialog.set_checked(0, true);

    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        fixture.path("bookmarks.toml"),
        fixture.path("settings.toml"),
    );
    let created = dialog
        .import(&store, &fixture.path("config"))
        .expect("the import passes");

    assert_eq!(created.len(), 1);
    assert_eq!(created[0].name, "web-1");
    assert_eq!(created[0].hostname, "192.0.2.10");
    assert_eq!(created[0].port, 2222);
    assert_eq!(created[0].user, "root");
    assert_eq!(created[0].group.as_deref(), Some("PROD"));
    assert_eq!(created[0].alias, None, "there is no config alias behind it");
}

/// The CSV's checklist carries the **mapping step**.
#[test]
fn the_csv_gets_the_mapping_step_and_the_preview() {
    let fixture = Fixture::new();
    let path = fixture.csv();
    let loaded =
        import_dialog::load_source("csv", &path.display().to_string()).expect("the file is read");
    let mut dialog = loaded.checklist();
    let modal = dialog.modal();
    let keys: Vec<String> = modal
        .rows
        .iter()
        .filter_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    assert!(
        keys.contains(&"mapping.host".to_string()),
        "the mapping step names the host's column: {keys:?}"
    );
    let text: Vec<String> = modal.rows.iter().map(|r| r.text()).collect();
    assert!(
        text.iter().any(|t| t.contains("Preview: web-1")),
        "the preview says what the mapping produces: {text:?}"
    );
}

/// A program that does not exist is refused, with the names that do.
#[test]
fn the_step_refuses_a_program_that_does_not_exist() {
    let e = import_dialog::load_source("unknown-app", "/tmp/whatever")
        .unwrap_err()
        .to_string();
    assert!(e.contains("putty"), "{e}");
    assert!(e.contains("rdm"), "{e}");
}

/// The config's checklist is **not** the other program's checklist.
///
/// The two are different imports, and the panel says which one it is: the
/// title names the source.
#[test]
fn the_two_checklists_say_which_source_they_are() {
    let fixture = Fixture::new();
    let path = fixture.rdm();
    let loaded =
        import_dialog::load_source("rdm", &path.display().to_string()).expect("the file is read");

    let mut external = loaded.checklist();
    assert_eq!(
        external.modal().title,
        emuterra_session::i18n::Translator::for_language("en").t_with(
            "import-dialog.title-from",
            &[("source", "Remote Desktop Manager")]
        ),
        "the title is the catalogue's sentence with the source's name"
    );

    let mut config = ImportDialog::new(&[]);
    assert_eq!(
        config.modal().title,
        emuterra_session::i18n::Translator::for_language("en").t(import_dialog::TITLE),
        "the title is the catalogue's sentence, not a literal"
    );
    assert_eq!(config.modal().title, "Import from SSH config");
}
