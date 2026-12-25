//! The **counted** sentences are counted the **language's** way.
//!
//! ## What was wrong
//!
//! Ten catalogue rows carried a crude plural — *"1 transfer(s) are waiting"*,
//! *"copied 3 path(s)"* — and a sentence with "(s)" in it is a sentence no
//! language can say properly: the Serbian window said the same
//! *prenos(a)* that the English one said, and a Serbian speaker reads *dva
//! prenosa* and *pet prenosa*, not *2 prenos(a)*.
//!
//! ## What is claimed
//!
//! Every counted sentence has **three** rows — *one*, *few* and *many* — and
//! the row a count takes is the **catalogue's** rule (`plural.rule`), so the
//! window's own selector ([`emuterra_ui::app::counted_key`]) and the catalogue
//! agree. The test reads **both** catalogues and says what each count is
//! called in each language, for the counts a person meets first: **1**, **2**
//! and **5**.
//!
//! The tables are the window's **own** ([`emuterra_ui::app`]), so a table that
//! drifts from the code is a table this test would not see.

use emuterra_session::i18n::{self, PluralCategory, Translator};

use emuterra_ui::app;

/// The English catalogue, as it is on disk.
const EN_FTL: &str = include_str!("../../../assets/i18n/en.ftl");

/// The Serbian (Latin) catalogue, as it is on disk.
const SR_FTL: &str = include_str!("../../../assets/i18n/sr-Latn.ftl");

/// One group of counted rows: the window's own table and the two languages'
/// sentences for the counts **1**, **2** and **5**.
struct Group {
    /// What the group is — the sentence's own name, for the failure message.
    name: &'static str,
    /// The window's own table of rows.
    keys: [&'static str; 3],
    /// The English sentences for 1, 2 and 5.
    english: [&'static str; 3],
    /// The Serbian sentences for 1, 2 and 5.
    serbian: [&'static str; 3],
}

/// Every counted sentence the status strip says.
fn groups() -> Vec<Group> {
    vec![
        Group {
            name: "sftp-download.queued",
            keys: app::SFTP_DOWNLOAD_QUEUED_KEYS,
            english: [
                "Queued 1 download into \"/tmp/gallery\".",
                "Queued 2 downloads into \"/tmp/gallery\".",
                "Queued 5 downloads into \"/tmp/gallery\".",
            ],
            serbian: [
                "U redu za preuzimanje: 1 preuzimanje u \"/tmp/gallery\".",
                "U redu za preuzimanje: 2 preuzimanja u \"/tmp/gallery\".",
                "U redu za preuzimanje: 5 preuzimanja u \"/tmp/gallery\".",
            ],
        },
        Group {
            name: "sftp-picker.queued-upload",
            keys: app::SFTP_PICKER_QUEUED_UPLOAD_KEYS,
            english: ["Queued 1 upload.", "Queued 2 uploads.", "Queued 5 uploads."],
            serbian: [
                "U redu za slanje: 1 otprema.",
                "U redu za slanje: 2 otpreme.",
                "U redu za slanje: 5 otprema.",
            ],
        },
        // The sentence a **terminal drop** writes: the count is the number of
        // paths that went onto the shell's line.
        Group {
            name: "drop.path-written",
            keys: app::DROP_PATHS_WRITTEN_KEYS,
            english: [
                "1 path is written into the shell's line — nothing runs until Enter.",
                "2 paths are written into the shell's line — nothing runs until Enter.",
                "5 paths are written into the shell's line — nothing runs until Enter.",
            ],
            serbian: [
                "1 putanja je upisana u liniju shella — ništa se ne izvršava dok ne pritisnete Enter.",
                "2 putanje su upisane u liniju shella — ništa se ne izvršava dok ne pritisnete Enter.",
                "5 putanja je upisano u liniju shella — ništa se ne izvršava dok ne pritisnete Enter.",
            ],
        },
        Group {
            name: "drop.folder.asked-set",
            keys: emuterra_ui::drop_upload::DROP_FOLDER_SET_KEYS,
            english: [
                "The pane does not say where it is. Where should the 1 dropped file go?",
                "The pane does not say where it is. Where should the 2 dropped files go?",
                "The pane does not say where it is. Where should the 5 dropped files go?",
            ],
            serbian: [
                "Panel ne zna gde je. Gde da ide 1 prevučeni fajl?",
                "Panel ne zna gde je. Gde da idu 2 prevučena fajla?",
                "Panel ne zna gde je. Gde da ide 5 prevučenih fajlova?",
            ],
        },
        Group {
            name: "drop.uploading-set",
            keys: app::DROP_UPLOADING_SET_KEYS,
            english: [
                "1 dropped file is being uploaded.",
                "2 dropped files are being uploaded.",
                "5 dropped files are being uploaded.",
            ],
            serbian: [
                "Šalje se 1 prevučeni fajl.",
                "Šalju se 2 prevučena fajla.",
                "Šalje se 5 prevučenih fajlova.",
            ],
        },
        // The **preview** of a drop: the label the pointer shows before the
        // drag is released.
        Group {
            name: "drop.preview.insert",
            keys: emuterra_ui::drop_upload::DROP_PREVIEW_INSERT_KEYS,
            english: [
                "Insert 1 file path",
                "Insert 2 file paths",
                "Insert 5 file paths",
            ],
            serbian: [
                "Ubaci 1 putanju fajla",
                "Ubaci 2 putanke fajlova",
                "Ubaci 5 putanki fajlova",
            ],
        },
        Group {
            name: "drop.preview.upload",
            keys: emuterra_ui::drop_upload::DROP_PREVIEW_UPLOAD_KEYS,
            english: [
                "Upload 1 file to demo:/incoming",
                "Upload 2 files to demo:/incoming",
                "Upload 5 files to demo:/incoming",
            ],
            serbian: [
                "Otpremi 1 fajl na demo:/incoming",
                "Otpremi 2 fajla na demo:/incoming",
                "Otpremi 5 fajlova na demo:/incoming",
            ],
        },
        Group {
            name: "status.paths-copied",
            keys: app::PATHS_COPIED_KEYS,
            english: ["copied 1 path", "copied 2 paths", "copied 5 paths"],
            serbian: [
                "kopirana 1 putanja",
                "kopirane 2 putanje",
                "kopirano 5 putanja",
            ],
        },
        Group {
            name: "status.paths-copied-with-reason",
            keys: app::PATHS_COPIED_WITH_REASON_KEYS,
            english: [
                "copied 1 path — a reason",
                "copied 2 paths — a reason",
                "copied 5 paths — a reason",
            ],
            serbian: [
                "kopirana 1 putanja — a reason",
                "kopirane 2 putanje — a reason",
                "kopirano 5 putanja — a reason",
            ],
        },
        Group {
            name: "status.queued-transfers",
            keys: app::QUEUED_TRANSFERS_KEYS,
            english: [
                "queued 1 transfer — a reason",
                "queued 2 transfers — a reason",
                "queued 5 transfers — a reason",
            ],
            serbian: [
                "u redu je 1 prenos — a reason",
                "u redu je 2 prenosa — a reason",
                "u redu je 5 prenosa — a reason",
            ],
        },
        Group {
            name: "status.queued-transfers-only",
            keys: app::QUEUED_TRANSFERS_ONLY_KEYS,
            english: [
                "queued 1 transfer",
                "queued 2 transfers",
                "queued 5 transfers",
            ],
            serbian: [
                "u redu je 1 prenos",
                "u redu je 2 prenosa",
                "u redu je 5 prenosa",
            ],
        },
        Group {
            name: "status.queued-uploads",
            keys: app::QUEUED_UPLOADS_KEYS,
            english: ["queued 1 upload", "queued 2 uploads", "queued 5 uploads"],
            serbian: [
                "u redu je 1 otpremanje",
                "u redu je 2 otpremanja",
                "u redu je 5 otpremanja",
            ],
        },
        Group {
            name: "status.selected-rows",
            keys: app::SELECTED_ROWS_KEYS,
            english: ["selected 1 row", "selected 2 rows", "selected 5 rows"],
            serbian: ["izabrano 1 red", "izabrano 2 reda", "izabrano 5 redova"],
        },
        Group {
            name: "status.transfers-waiting",
            keys: app::TRANSFERS_WAITING_KEYS,
            english: [
                "1 transfer is waiting — this session has no remote side to move it",
                "2 transfers are waiting — this session has no remote side to move them",
                "5 transfers are waiting — this session has no remote side to move them",
            ],
            serbian: [
                "1 prenos čeka — ova sesija nema udaljenu stranu koja bi ga prebacila",
                "2 prenosa čeka — ova sesija nema udaljenu stranu koja bi ih prebacila",
                "5 prenosa čeka — ova sesija nema udaljenu stranu koja bi ih prebacila",
            ],
        },
        Group {
            name: "status.transfers-waiting-no-remote",
            keys: app::TRANSFERS_WAITING_NO_REMOTE_KEYS,
            english: [
                "1 transfer is waiting — this session has no remote side",
                "2 transfers are waiting — this session has no remote side",
                "5 transfers are waiting — this session has no remote side",
            ],
            serbian: [
                "1 prenos čeka — ova sesija nema udaljenu stranu",
                "2 prenosa čeka — ova sesija nema udaljenu stranu",
                "5 prenosa čeka — ova sesija nema udaljenu stranu",
            ],
        },
        // The sentences that used to count **nothing**: one row that said "1
        // problems" and "1 hosts" and "1 attempts", and no row for the language
        // that counts two to four differently.
        Group {
            name: "diagnostics-page.start-up-note",
            keys: emuterra_ui::diagnostics_page::START_UP_NOTE_KEYS,
            english: [
                "1 problem in the ssh-config — Tools → SSH config diagnostics",
                "2 problems in the ssh-config — Tools → SSH config diagnostics",
                "5 problems in the ssh-config — Tools → SSH config diagnostics",
            ],
            serbian: [
                "1 problem u ssh konfiguraciji — Alati → Dijagnostika SSH konfiguracije",
                "2 problema u ssh konfiguraciji — Alati → Dijagnostika SSH konfiguracije",
                "5 problema u ssh konfiguraciji — Alati → Dijagnostika SSH konfiguracije",
            ],
        },
        Group {
            name: "diagnostics-page.summary",
            keys: emuterra_ui::diagnostics_page::SUMMARY_KEYS,
            english: [
                "1 problem — /etc/ssh/ssh_config",
                "2 problems — /etc/ssh/ssh_config",
                "5 problems — /etc/ssh/ssh_config",
            ],
            serbian: [
                "1 problem u /etc/ssh/ssh_config",
                "2 problema u /etc/ssh/ssh_config",
                "5 problema u /etc/ssh/ssh_config",
            ],
        },
        Group {
            name: "commands-page.summary",
            keys: emuterra_ui::commands_page::SUMMARY_KEYS,
            english: [
                "1 command — newest first",
                "2 commands — newest first",
                "5 commands — newest first",
            ],
            serbian: [
                "1 komanda — najnovija prva",
                "2 komande — najnovije prve",
                "5 komandi — najnovije prve",
            ],
        },
        Group {
            name: "keybindings-dialog.summary",
            keys: emuterra_ui::keybindings_page::SUMMARY_KEYS,
            english: [
                "1 action — select one and press Record to bind a key",
                "2 actions — select one and press Record to bind a key",
                "5 actions — select one and press Record to bind a key",
            ],
            serbian: [
                "1 radnja — izaberi jednu i pritisni Snimi da vežeš taster",
                "2 radnje — izaberi jednu i pritisni Snimi da vežeš taster",
                "5 radnji — izaberi jednu i pritisni Snimi da vežeš taster",
            ],
        },
        Group {
            name: "export-dialog.title-for",
            keys: emuterra_ui::export_dialog::TITLE_FOR_KEYS,
            english: ["Export 1 session", "Export 2 sessions", "Export 5 sessions"],
            serbian: ["Izvoz 1 sesije", "Izvoz 2 sesije", "Izvoz 5 sesija"],
        },
        Group {
            name: "help-page.more-rows",
            keys: emuterra_ui::chrome::MORE_ROWS_KEYS,
            english: ["1 more row below", "2 more rows below", "5 more rows below"],
            serbian: ["još 1 red ispod", "još 2 reda ispod", "još 5 redova ispod"],
        },
        Group {
            name: "parallel-dialog.title-for",
            keys: emuterra_ui::parallel_dialog::TITLE_FOR_KEYS,
            english: ["1 host", "2 hosts", "5 hosts"],
            serbian: [
                "1 hosta",
                "2 hosta",
                "5 hostova",
            ],
        },
        Group {
            name: "parallel-dialog.confirm",
            keys: emuterra_ui::parallel_dialog::CONFIRM_KEYS,
            english: [
                "This will run on 1 host — press Run again to go ahead",
                "This will run on 2 hosts — press Run again to go ahead",
                "This will run on 5 hosts — press Run again to go ahead",
            ],
            serbian: [
                "Ovo će se pokrenuti na 1 hostu — pritisnite Pokreni ponovo da nastavite",
                "Ovo će se pokrenuti na 2 hosta — pritisnite Pokreni ponovo da nastavite",
                "Ovo će se pokrenuti na 5 hostova — pritisnite Pokreni ponovo da nastavite",
            ],
        },
        Group {
            name: "parallel-dialog.refusal-too-many",
            keys: emuterra_ui::parallel_dialog::REFUSAL_TOO_MANY_KEYS,
            english: [
                "The selection matches 1 host, and the maximum is 50.",
                "The selection matches 2 hosts, and the maximum is 50.",
                "The selection matches 5 hosts, and the maximum is 50.",
            ],
            serbian: [
                "Izbor pokriva 1 host, a najviše je 50.",
                "Izbor pokriva 2 hosta, a najviše je 50.",
                "Izbor pokriva 5 hostova, a najviše je 50.",
            ],
        },
        Group {
            name: "macro-steps.folder",
            keys: emuterra_ui::macro_steps::FOLDER_KEYS,
            english: [
                "Folder PROD (1 step)",
                "Folder PROD (2 steps)",
                "Folder PROD (5 steps)",
            ],
            serbian: [
                "Fascikla PROD (1 korak)",
                "Fascikla PROD (2 koraka)",
                "Fascikla PROD (5 koraka)",
            ],
        },
        Group {
            name: "file-ops.delete.title",
            keys: emuterra_ui::file_ops_dialog::DELETE_TITLE_KEYS,
            english: ["Delete 1 file?", "Delete 2 files?", "Delete 5 files?"],
            serbian: ["Obrisati 1 fajl?", "Obrisati 2 fajla?", "Obrisati 5 fajlova?"],
        },
        Group {
            name: "clipboard.copied-characters",
            keys: emuterra_ui::clipboard::COPIED_CHARACTERS_KEYS,
            english: [
                "copied 1 character",
                "copied 2 characters",
                "copied 5 characters",
            ],
            serbian: ["kopirano 1 znak", "kopirano 2 znaka", "kopirano 5 znakova"],
        },
        Group {
            name: "clipboard.copied-characters-colours",
            keys: emuterra_ui::clipboard::COPIED_CHARACTERS_COLOURS_KEYS,
            english: [
                "copied 1 character with its colours",
                "copied 2 characters with their colours",
                "copied 5 characters with their colours",
            ],
            serbian: [
                "kopirano 1 znak sa bojama",
                "kopirano 2 znaka sa bojama",
                "kopirano 5 znakova sa bojama",
            ],
        },
        Group {
            name: "status.ssh-config-reloaded-hosts",
            keys: app::SSH_CONFIG_RELOADED_HOSTS_KEYS,
            english: [
                "ssh config reloaded: 1 host",
                "ssh config reloaded: 2 hosts",
                "ssh config reloaded: 5 hosts",
            ],
            serbian: [
                "SSH konfiguracija je ponovo učitana: 1 host",
                "SSH konfiguracija je ponovo učitana: 2 hosta",
                "SSH konfiguracija je ponovo učitana: 5 hostova",
            ],
        },
        Group {
            name: "status.ssh-config-reloaded-problems",
            keys: app::SSH_CONFIG_RELOADED_PROBLEMS_KEYS,
            english: ["and 1 problem", "and 2 problems", "and 5 problems"],
            serbian: ["i 1 problem", "i 2 problema", "i 5 problema"],
        },
        Group {
            name: "prompt.attempts-left",
            keys: emuterra_ui::prompt::ATTEMPTS_LEFT_KEYS,
            english: ["1 attempt left.", "2 attempts left.", "5 attempts left."],
            serbian: [
                "Preostao je 1 pokušaj.",
                "Preostala su 2 pokušaja.",
                "Preostalo je 5 pokušaja.",
            ],
        },
        Group {
            name: "host-manager.problems",
            keys: emuterra_ui::hosts_page::PROBLEMS_KEYS,
            english: [
                "1 line of the ssh config could not be read — Tools → SSH config diagnostics",
                "2 lines of the ssh config could not be read — Tools → SSH config diagnostics",
                "5 lines of the ssh config could not be read — Tools → SSH config diagnostics",
            ],
            serbian: [
                "1 red SSH konfiguracije se nije mogao pročitati — Alati → Dijagnostika SSH konfiguracije",
                "2 reda SSH konfiguracije se nije moglo pročitati — Alati → Dijagnostika SSH konfiguracije",
                "5 redova SSH konfiguracije se nije moglo pročitati — Alati → Dijagnostika SSH konfiguracije",
            ],
        },
    ]
}

/// The **row** of a group a count takes, by the catalogue's own rule.
fn row_of(translator: &Translator, keys: &[&'static str; 3], count: usize) -> &'static str {
    keys[index_for(translator, keys, count)]
}

/// The sentence a row says, with the placeholders the window fills in.
fn say(row: &str, count: usize) -> String {
    row.replace("{ $count }", &count.to_string())
        .replace("{ $hosts }", &count.to_string())
        .replace("{ $reason }", "a reason")
        .replace("{ $folder }", "/tmp/gallery")
        .replace("{ $file }", "/etc/ssh/ssh_config")
        .replace("{ $max }", "50")
        .replace("{ $target }", "demo:/incoming")
        .replace("{ $name }", "PROD")
}

/// The counted sentences say what the language calls the count.
#[test]
fn every_counted_sentence_is_counted_the_catalogues_way() {
    let english = Translator::for_language("en");
    let serbian = Translator::for_language("sr-Latn");
    for group in groups() {
        for (index, count) in [1usize, 2, 5].into_iter().enumerate() {
            // The **window's** selector and the **catalogue's** rule agree.
            assert_eq!(
                app::counted_key(group.keys, count),
                row_of(&english, &group.keys, count),
                "{}: the window's row for {count} is not the catalogue's",
                group.name
            );
            assert_eq!(
                row_of(&serbian, &group.keys, count),
                row_of(&english, &group.keys, count),
                "{}: the two catalogues count {count} differently, and the shipped \
                 rule is one row for both",
                group.name
            );
            // The English sentence.
            let row = english.t(row_of(&english, &group.keys, count));
            assert_eq!(
                say(&row, count),
                group.english[index],
                "{}: the English sentence for {count}",
                group.name
            );
            // The Serbian sentence — a translation, and not a copy.
            let row = serbian.t(row_of(&serbian, &group.keys, count));
            assert_eq!(
                say(&row, count),
                group.serbian[index],
                "{}: the Serbian sentence for {count}",
                group.name
            );
            assert_ne!(
                group.serbian[index], group.english[index],
                "{}: the Serbian row is a copy of the English one",
                group.name
            );
        }
    }
}

/// The row's **index** in the table a count takes.
fn index_for(translator: &Translator, _keys: &[&'static str; 3], count: usize) -> usize {
    match translator.plural_category(count as u64) {
        PluralCategory::One => 0,
        PluralCategory::Few => 1,
        PluralCategory::Many => 2,
    }
}

/// The catalogues carry **no crude plural**.
///
/// The defect this file is about was a row that said *"1 transfer(s)"*: the
/// "(s)" is not a plural, it is a **marker** that says the row does not know
/// how to count. Neither catalogue may hold one.
#[test]
fn neither_catalogue_carries_a_crude_plural() {
    for (language, text) in [("en", EN_FTL), ("sr-Latn", SR_FTL)] {
        for (number, line) in text.lines().enumerate() {
            let row = line.trim();
            if row.is_empty() || row.starts_with('#') {
                continue;
            }
            assert!(
                !row.contains("(s)"),
                "{language}.ftl:{}: the row has a crude plural: {row}",
                number + 1
            );
            assert!(
                !row.contains("(a)"),
                "{language}.ftl:{}: the row has a crude plural: {row}",
                number + 1
            );
            assert!(
                !row.contains("(ova)"),
                "{language}.ftl:{}: the row has a crude plural: {row}",
                number + 1
            );
        }
    }
}

/// The **base** key of a counted sentence is gone.
///
/// A row named `status.transfers-waiting` would be a second spelling of the
/// same sentence — one that counts nothing and says "(s)". The groups are
/// named by their rows.
#[test]
fn a_counted_sentence_has_no_base_row() {
    let english = i18n::builtin("en").expect("the English catalogue");
    for group in groups() {
        let base = group.name;
        assert!(
            english.get(base).is_none(),
            "{base}: the base row is still there, and it is the one that counted \
             nothing"
        );
        for key in group.keys {
            assert!(
                english.get(key).is_some(),
                "{key}: the row is missing from the English catalogue"
            );
        }
    }
}
