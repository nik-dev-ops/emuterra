/// The **rows** of a note that counts something, in the plural categories'
/// order: *one*, *few*, *many*.
///
/// The tables hold **keys** and not sentences: the sentence is the
/// catalogue's, and the key is the row's identity. Which row a count takes is
/// the **catalogue's** rule (`plural.rule`) and not the window's arithmetic:
/// Serbian counts two to four as *few*, so a Serbian window says *2 hosta* and
/// not the English *2 hosts*.
pub const BROADCAST_LABEL_KEYS: [&str; 3] = [
    "status.broadcast-label-one",
    "status.broadcast-label-few",
    "status.broadcast-label-many",
];
pub const IMPORTED_HOSTS_KEYS: [&str; 3] = [
    "status.imported-hosts-one",
    "status.imported-hosts-few",
    "status.imported-hosts-many",
];
pub const CHECKED_HOSTS_KEYS: [&str; 3] = [
    "status.checked-hosts-one",
    "status.checked-hosts-few",
    "status.checked-hosts-many",
];
pub const FOLDER_HOSTS_KEYS: [&str; 3] = [
    "status.folder-holds-hosts-one",
    "status.folder-holds-hosts-few",
    "status.folder-holds-hosts-many",
];

/// The **rows** of the counted sentences the status strip says, in the plural
/// categories' order: *one*, *few*, *many*.
///
/// The same rule as everywhere else: the row a count takes is the
/// **catalogue's** rule (`plural.rule`) and not the window's arithmetic, and
/// every row of a group carries the **same placeholders** — the call fills the
/// placeholders of the row it names.
///
/// The tables are **`pub`** so that the test of the counted sentences uses the
/// window's own rows and not a copy of them: a copy is a table that drifts.
pub const PATHS_COPIED_KEYS: [&str; 3] = [
    "status.paths-copied-one",
    "status.paths-copied-few",
    "status.paths-copied-many",
];
pub const PATHS_COPIED_WITH_REASON_KEYS: [&str; 3] = [
    "status.paths-copied-with-reason-one",
    "status.paths-copied-with-reason-few",
    "status.paths-copied-with-reason-many",
];
pub const QUEUED_TRANSFERS_KEYS: [&str; 3] = [
    "status.queued-transfers-one",
    "status.queued-transfers-few",
    "status.queued-transfers-many",
];
pub const QUEUED_TRANSFERS_ONLY_KEYS: [&str; 3] = [
    "status.queued-transfers-only-one",
    "status.queued-transfers-only-few",
    "status.queued-transfers-only-many",
];
pub const QUEUED_UPLOADS_KEYS: [&str; 3] = [
    "status.queued-uploads-one",
    "status.queued-uploads-few",
    "status.queued-uploads-many",
];
pub const SELECTED_ROWS_KEYS: [&str; 3] = [
    "status.selected-rows-one",
    "status.selected-rows-few",
    "status.selected-rows-many",
];
pub const TRANSFERS_WAITING_KEYS: [&str; 3] = [
    "status.transfers-waiting-one",
    "status.transfers-waiting-few",
    "status.transfers-waiting-many",
];
pub const TRANSFERS_WAITING_NO_REMOTE_KEYS: [&str; 3] = [
    "status.transfers-waiting-no-remote-one",
    "status.transfers-waiting-no-remote-few",
    "status.transfers-waiting-no-remote-many",
];
pub const SFTP_DOWNLOAD_QUEUED_KEYS: [&str; 3] = [
    "sftp-download.queued-one",
    "sftp-download.queued-few",
    "sftp-download.queued-many",
];
pub const SFTP_PICKER_QUEUED_UPLOAD_KEYS: [&str; 3] = [
    "sftp-picker.queued-upload-one",
    "sftp-picker.queued-upload-few",
    "sftp-picker.queued-upload-many",
];

/// The **counted** rows of the sentence a terminal drop writes when it puts
/// the paths into the shell's line.
///
/// The count is the number of **paths**, because that is what the person
/// dropped and what is now sitting on the line — and the sentence is the
/// catalogue's plural rule, not a `(s)` marker
/// (`counted_sentences::neither_catalogue_carries_a_crude_plural`).
pub const DROP_PATHS_WRITTEN_KEYS: [&str; 3] = [
    "drop.path-written-one",
    "drop.path-written-few",
    "drop.path-written-many",
];

/// The **counted** rows of the sentence that says how many messages the
/// **details** panel holds.
///
/// The same rule as every other counted sentence: the row a count takes is
/// the **catalogue's** plural rule, and every row carries the same
/// placeholder.
pub const STATUS_DETAILS_COUNT_KEYS: [&str; 3] = [
    "status.details-count-one",
    "status.details-count-few",
    "status.details-count-many",
];

/// The **counted** rows of the sentence the status strip says while a drop of a
/// **set** is uploading.
///
/// One drag is one plan, and the plan carries every file of it — so the strip
/// counts the files rather than naming one of them and leaving the person to
/// wonder about the rest.
pub const DROP_UPLOADING_SET_KEYS: [&str; 3] = [
    "drop.uploading-set-one",
    "drop.uploading-set-few",
    "drop.uploading-set-many",
];

/// The **counted** rows of the reload notice's **hosts** half — *one*, *few*
/// and *many*.
///
/// The notice counts two things, so it is two sentences: the hosts it found
/// and the problems it found, and each of them is counted the **catalogue's**
/// way (`plural.rule`) — one host is "1 host" and not "1 hosts".
pub const SSH_CONFIG_RELOADED_HOSTS_KEYS: [&str; 3] = [
    "status.ssh-config-reloaded-hosts-one",
    "status.ssh-config-reloaded-hosts-few",
    "status.ssh-config-reloaded-hosts-many",
];

/// The **counted** rows of the reload notice's **problems** half — *one*,
/// *few* and *many*.
pub const SSH_CONFIG_RELOADED_PROBLEMS_KEYS: [&str; 3] = [
    "status.ssh-config-reloaded-problems-one",
    "status.ssh-config-reloaded-problems-few",
    "status.ssh-config-reloaded-problems-many",
];

/// The **key** a count takes: the row the catalogue's plural rule names.
///
/// One function for every counted sentence, because a count that two sentences
/// counted differently is two answers to "how does this language say it".
pub fn counted_key(keys: [&'static str; 3], count: usize) -> &'static str {
    keys[host_count_row(count)]
}

/// The row of a count's table that the catalogue's plural rule names.
pub fn host_count_row(count: usize) -> usize {
    match emuterra_session::i18n::plural_category(count as u64) {
        emuterra_session::i18n::PluralCategory::One => 0,
        emuterra_session::i18n::PluralCategory::Few => 1,
        emuterra_session::i18n::PluralCategory::Many => 2,
    }
}
