//! The one lock over the **process-wide translator**, for the tests that
//! change it.
//!
//! ## Why the lock exists
//!
//! The installed catalogue is a single process-wide value — `i18n::install`
//! writes the `GLOBAL` translator that every `tr!` in the workspace reads. A
//! test that swaps it for the duration of its own body therefore changes what
//! every **other thread in the same binary** sees: a sibling that measures a
//! panel's width, walks a mnemonic letter or compares a sentence reads the
//! foreign catalogue and fails, and which sibling fails depends on the thread
//! schedule.
//!
//! The rule this file makes possible, and the one the `language` target's own
//! header states:
//!
//! * a module that **installs** a catalogue and puts it back lives in the
//!   `language` binary,
//! * **every** test in that binary takes this lock before it reads or writes
//!   the translator and holds it until the test returns, so a swap is never
//!   seen by a sibling, and
//! * a binary that never installs — `serial`, `model`, … — has nothing to
//!   leak, which is why its readers take no lock at all.
//!
//! Holding the lock is what makes the swap safe: `--test-threads=1` is not the
//! mechanism, and a parallel walk of `language` is green because of that.
//!
//! ## Use
//!
//! Include the module with the target's other support files:
//!
//! ```ignore
//! #[path = "../support/language.rs"]
//! mod language;
//! ```
//!
//! and in each test:
//!
//! ```ignore
//! let _language = language::hold();
//! let _serbian = _language.install(Translator::for_language("sr-Latn"));
//! ```
//!
//! `install` returns a guard that puts the previous translator back when it
//! drops, so a panic inside the test cannot leave a foreign catalogue
//! installed for the next test — the hand-written `i18n::install(previous)`
//! line at the end of a body could, and did.

use emuterra_session::i18n::{self, Translator};
use std::sync::{Mutex, MutexGuard};

/// One lock for the whole process. Every test of the binary that reads or
/// writes the installed catalogue holds it.
static LANGUAGE: Mutex<()> = Mutex::new(());

/// The translator an `install` put in place, and the one it puts back.
pub struct Installed {
    previous: Option<Translator>,
}

impl Drop for Installed {
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            i18n::install(previous);
        }
    }
}

/// The language lock, held.
pub struct Language(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Language {
    /// Installs `translator` for the returned guard's lifetime. It takes
    /// `&self` as the proof that the caller holds the lock, so a test cannot
    /// swap the catalogue without serialising against the others.
    pub fn install(&self, translator: Translator) -> Installed {
        let previous = i18n::current();
        i18n::install(translator);
        Installed {
            previous: Some(previous),
        }
    }
}

/// Takes the process-wide language lock for the guard's whole lifetime.
#[must_use = "the lock protects the catalogue only while it is held"]
pub fn hold() -> Language {
    // A poisoned lock is taken anyway: a test that panicked while holding it
    // left the translator restored by its own `Installed` guard, and a sibling
    // that refused to run would hide the real failure behind a lock error.
    Language(
        LANGUAGE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

/// The rule this file exists for, guarded in the build.
///
/// **No module of the `serial` binary installs a catalogue.** The installed
/// translator is one value for the whole process, so a single swap there can
/// redden any sibling that only *reads* a sentence — a panel's width is its
/// text's width and a mnemonic letter is the language's own — and which sibling
/// fails is the thread schedule's choice.
///
/// The scan is over the sources of the group, not over a list written here: a
/// module added tomorrow is checked the day it is added.
#[test]
fn the_serial_group_installs_no_catalogue() {
    let installers = ["i18n::install", "install_from_settings", "install_language"];
    // Both halves of the old `serial` group: the one-thread `serial` and the
    // eight-thread `window_parallel`.
    let mut checked: Vec<std::path::PathBuf> = Vec::new();
    for group in ["serial", "window_parallel"] {
        let main = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join(group)
            .join("main.rs");
        let own_dir = main.parent().expect("the group's directory exists");
        let source = std::fs::read_to_string(&main).expect("the group's main.rs");

        let mut rest = source.as_str();
        while let Some(at) = rest.find("#[path = \"") {
            rest = &rest[at + "#[path = \"".len()..];
            let Some(end) = rest.find('"') else { break };
            let module = own_dir.join(&rest[..end]);
            rest = &rest[end..];
            if !module.is_file() {
                continue;
            }
            let body = std::fs::read_to_string(&module).expect("the module reads");
            for spelling in installers {
                assert!(
                    !body.contains(spelling),
                    "`{}` installs the process-wide catalogue (`{spelling}`): a module                      that swaps the translator belongs to the `language` group, not to                      `serial` or `window_parallel`, where a reader would take the swap                      as its own failure",
                    module.display()
                );
            }
            checked.push(module);
        }
    }

    assert!(
        checked.len() >= 20,
        "the scan found {} modules of the serial and window_parallel groups; the walk          is meaningless if their main.rs stopped naming the modules with `#[path]`",
        checked.len()
    );
}

/// The **model group** installs no catalogue either.
///
/// The model group is the one that reads: thousands of tests that measure a
/// panel's width, walk a mnemonic letter or compare a sentence. A swap that is
/// up while one of them reads is a red that depends on the thread schedule —
/// the menu chords read the state line and found `meni je zatvoren` (the
/// Serbian sentence) where the English one belonged.
///
/// The scan is over the sources of the group, not over a list written here: a
/// module added tomorrow is checked the day it is added, and a module that
/// **must** swap the catalogue belongs to the `language` group, where every
/// test holds the one lock.
#[test]
fn the_model_group_installs_no_catalogue() {
    let installers = ["i18n::install", "install_from_settings", "install_language"];
    let model_main = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/model/main.rs");
    let own_dir = model_main.parent().expect("tests/model exists");
    let source = std::fs::read_to_string(&model_main).expect("the model group's main.rs");

    let mut checked: Vec<std::path::PathBuf> = Vec::new();
    let mut rest = source.as_str();
    while let Some(at) = rest.find("#[path = \"") {
        rest = &rest[at + "#[path = \"".len()..];
        let Some(end) = rest.find('"') else { break };
        let module = own_dir.join(&rest[..end]);
        rest = &rest[end..];
        if !module.is_file() {
            continue;
        }
        let body = std::fs::read_to_string(&module).expect("the module reads");
        for spelling in installers {
            assert!(
                !body.contains(spelling),
                "`{}` installs the process-wide catalogue (`{spelling}`): a module \
                 that swaps the translator belongs to the `language` group, where \
                 every test holds the one lock — in the model group a reader would \
                 take the swap as its own failure",
                module.display()
            );
        }
        checked.push(module);
    }

    assert!(
        checked.len() >= 50,
        "the scan found {} modules of the model group; the walk is meaningless if \
         the group's own main.rs stopped naming its modules with `#[path]`",
        checked.len()
    );
}
