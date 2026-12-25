//! The **command line's own sentences**.
//!
//! ## What this is
//!
//! The window's words live in the **catalogue** (`assets/i18n/<language>.ftl`)
//! and this module is the command line's half of the same rule: a sentence a
//! person reads on the shell is a row of the catalogue, chosen by the **same**
//! `ui.language` setting and the **same** environment the window reads
//! (`emuterra_session::i18n`).
//!
//! Before this module the command line spoke **English only**: the window in
//! Serbian and the shell in English were two answers to one question, and the
//! `--help` a Serbian user asked for was in the wrong language.
//!
//! ## The rules
//!
//! 1. **One key per sentence.** The key says what the sentence is about:
//!    `command.hosts.about` is the sentence that says what `emt hosts` does,
//!    and `command.hosts.query.help` is the sentence of `--query`.
//! 2. **A row the catalogue does not have is not applied.** The command's own
//!    text (the doc comment clap reads) stays, so a command added later is
//!    still usable in every language — it just is not translated yet.
//! 3. **The English row is the text the command has today.** The English
//!    catalogue therefore says what the command says, and the Serbian one says
//!    it in Serbian; a row that drifts from the command is a bug the test
//!    `the_english_row_is_the_text_the_command_has` catches.
//! 4. **A key the catalogue does not have falls back to English and says so**
//!    — the reader's own rule (`emuterra_session::i18n`), not a second one.
//!
//! ## What is **not** here yet
//!
//! The **long** help (`--help`, the paragraphs under every flag) and the
//! commands' own `✗`/`✓` sentences are **English** so far, except for the
//! editor's faults (the `edit.*` rows the window already has).

use std::ffi::OsString;
use std::path::PathBuf;

use clap::Command;
use emuterra_session::i18n;

/// The catalogue's sentence for a key.
///
/// A key no catalogue has comes back as the key itself — the reader's rule,
/// and a person who sees it can say which key is missing.
pub fn t(key: &str) -> String {
    i18n::translate(key)
}

/// The catalogue's sentence for a key, with `{ $name }` placeholders filled in.
pub fn t_with(key: &str, args: &[(&str, &str)]) -> String {
    i18n::translate_with(key, args)
}

/// The catalogue's sentence for a **counted** thing.
///
/// The language decides which of the **three** rows it is — one, few or many
/// — and the row says the thing in that language's own number. The English
/// row and the Serbian row therefore differ in more than the words: the
/// number of the noun is the language's business, not the code's.
pub fn t_counted(keys: [&'static str; 3], count: usize, args: &[(&str, &str)]) -> String {
    i18n::translate_counted_with(keys, count, args)
}

/// The catalogue's **word** for a counted thing — the noun of a sentence that
/// counts two things at once.
pub fn t_word(keys: [&'static str; 3], count: usize) -> String {
    i18n::translate_counted_with(keys, count, &[])
}

/// The catalogue's sentence for a **core fault** that names its row.
///
/// The core crates do not read the catalogue: they **name** the row and the
/// data ([`emuterra_core::edit::EditFault::sentence`] and its kin), and the
/// front end that speaks the language reads the row here. A fault that names
/// no row keeps its own sentence — the fallback is the error's `Display`.
pub fn fault_sentence(
    sentence: Option<(&'static str, Vec<(&'static str, String)>)>,
    fallback: &str,
) -> String {
    match sentence {
        Some((key, args)) => {
            let borrowed: Vec<(&str, &str)> = args
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            t_with(key, &borrowed)
        }
        None => fallback.to_string(),
    }
}

/// Whether the catalogue speaks **English** — the language clap's own words
/// are in.
pub fn is_english() -> bool {
    i18n::current().language() == "en"
}

/// **clap's own words** — the headings of the help and the sentences of a
/// usage fault.
///
/// clap writes them in English and offers no way to change them: the
/// headings of the help are strings inside clap, and so is the `error:` of a
/// fault. So the text is translated **after** clap wrote it — the phrase is
/// the one clap uses, and the row is the catalogue's.
///
/// The list is deliberately made of **fragments** and not of whole sentences:
/// clap writes the parts a person reads around the value it fills in
/// (`unexpected argument '--x' found`), and the value is styled, so only the
/// plain parts can be matched.
const CLAP_WORDS: &[(&str, &str)] = &[
    ("Usage:", "clap.usage"),
    ("Options:", "clap.options"),
    ("Commands:", "clap.commands"),
    ("Arguments:", "clap.arguments"),
    ("error:", "clap.error"),
    ("For more information, try '", "clap.try-help"),
    ("tip:", "clap.tip"),
    ("a similar subcommand exists: '", "clap.similar-subcommand"),
    (
        "some similar subcommands exist: '",
        "clap.similar-subcommands",
    ),
    ("a similar argument exists: '", "clap.similar-argument"),
    ("some similar arguments exist: '", "clap.similar-arguments"),
    ("a similar value exists: '", "clap.similar-value"),
    ("some similar values exist: '", "clap.similar-values"),
    ("possible values:", "clap.possible-values"),
    ("subcommands:", "clap.subcommands"),
    (
        "the following required arguments were not provided:",
        "clap.required-arguments",
    ),
    ("unrecognized subcommand '", "clap.unrecognized-subcommand"),
    ("unexpected argument '", "clap.unexpected-argument"),
    ("' found", "clap.found"),
    ("invalid value '", "clap.invalid-value"),
    ("' for '", "clap.for"),
    ("a value is required for '", "clap.value-required"),
    ("' but none was supplied", "clap.none-supplied"),
    ("the argument '", "clap.the-argument"),
    ("' cannot be used with", "clap.cannot-be-used-with"),
    (
        "' cannot be used multiple times",
        "clap.cannot-be-used-twice",
    ),
    ("the subcommand '", "clap.the-subcommand"),
    (
        " requires a subcommand but one was not provided",
        "clap.requires-subcommand",
    ),
    (
        "equal sign is needed when assigning values to '",
        "clap.equal-sign",
    ),
    ("unexpected value '", "clap.unexpected-value"),
    (" found; no more were expected", "clap.no-more-expected"),
    (" values required by ", "clap.values-required-by"),
    (" values required for ", "clap.values-required-for"),
    (" was provided", "clap.was-provided"),
    (" were provided", "clap.were-provided"),
    (
        " one or more of the other specified arguments",
        "clap.one-or-more",
    ),
    // The **help of the flags and of the `help` command** — clap's own words
    // again. The longer ones come first: `Print help` is the beginning of the
    // two longer ones.
    ("Print help (see more with '", "clap.help-more"),
    ("Print help (see a summary with '", "clap.help-summary"),
    (
        "Print help for the subcommand(s)",
        "clap.help-subcommand-flag",
    ),
    ("Print help", "clap.help-short"),
    ("Print version", "clap.version"),
    (
        "Print this message or the help of the given subcommand(s)",
        "clap.help-subcommand",
    ),
    // The **annotations** of a flag: where its value comes from.
    ("[env:", "clap.env"),
    ("[default:", "clap.default"),
];

/// The **Serbian** rendering of clap's own words.
///
/// The English text is returned **unchanged** — the English help is the help
/// the program has always printed, byte for byte — and the escape codes clap
/// wrote around its words are taken away, so the Serbian text is the plain
/// text a person reads.
pub fn clap_output(text: &str) -> String {
    if is_english() {
        return text.to_string();
    }
    let mut out = strip_ansi(text);
    for (english, key) in CLAP_WORDS {
        if !out.contains(english) {
            continue;
        }
        out = out.replace(english, &t(key));
    }
    out
}

/// The escape codes taken out of a text.
///
/// clap writes its words with the terminal's colours; the colours are a
/// presentational layer over the sentence, and the sentence is what the
/// catalogue has.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        // An escape sequence: `ESC [ … final byte`.
        if chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        }
    }
    out
}

/// The sentence of a key, when **a** catalogue has it.
///
/// `None` when no catalogue has the key: the command's own text stays, and the
/// command is still usable in every language.
fn sentence(translator: &i18n::Translator, key: &str) -> Option<String> {
    if translator.has(key) || translator.english_text(key).is_some() {
        // `t` records the fallback, so a row the Serbian catalogue does not
        // have is **said** and not silently English.
        Some(translator.t(key))
    } else {
        None
    }
}

/// The language the catalogue speaks.
fn language(translator: &i18n::Translator) -> &str {
    translator.language()
}

/// Applies the catalogue's sentences to a clap command tree.
///
/// The tree is walked the way a person reads it: the program's own sentence,
/// then every flag's, then every subcommand's and its flags'. The key of a
/// command is its **path** — `command.hosts.about`, `command.bookmark.add.name.help`
/// — so two commands may say the same thing and still have two rows.
pub fn localise_command(command: Command) -> Command {
    // **One** translator for the whole walk. The walk asks the catalogue for
    // about six hundred sentences, and `i18n::current()` **copies** the
    // translator every time — five reference counts and a `String` per call.
    // The copy is taken **once** here, and the walk reads through it: the
    // catalogue does not change while the tree is being walked, so the copy
    // cannot be a stale one.
    let translator = i18n::current();
    localise_tree(command, "", &translator)
}

/// The walk of [`localise_command`].
fn localise_tree(mut command: Command, path: &str, translator: &i18n::Translator) -> Command {
    // The key of a command is its **path** — the root's path is empty, so the
    // root's own rows are `command.about` and `command.<flag>.help`, the same
    // shape every other command has.
    let prefix = if path.is_empty() {
        "command".to_string()
    } else {
        format!("command.{path}")
    };

    let about = sentence(translator, &format!("{prefix}.about"));
    let long_about = sentence(translator, &format!("{prefix}.long-about"));
    if let Some(about) = about.clone() {
        command = command.about(about);
    }
    // The **long** text of a command is the catalogue's own row when it has
    // one. When the catalogue has **no** long row and the language is not
    // English, the long text is the **short** sentence: an English paragraph
    // under a Serbian sentence is a worse answer than a short Serbian one.
    if let Some(long) = long_about {
        command = command.long_about(long);
    } else if language(translator) != "en" {
        if let Some(about) = about.clone() {
            command = command.long_about(about);
        }
    }

    // The flags of the command — **one pass** over them. The walk used to
    // take every flag out of the command (`mut_arg`), put the sentence in and
    // put it back, once per flag; that is a rebuild of the command's flag
    // list per flag. `mut_args` walks the list **once** and hands each flag
    // to the closure.
    let fallback_long = language(translator) != "en";
    command = command.mut_args(|argument| {
        let id = argument.get_id().to_string();
        let Some(help) = sentence(translator, &format!("{prefix}.{id}.help")) else {
            return argument;
        };
        let long_help = sentence(translator, &format!("{prefix}.{id}.long-help"));
        // clap's builders **take** the argument and give it back, so the
        // argument is handed on with the catalogue's sentence in it.
        let mut updated = argument;
        updated = updated.help(help.clone());
        updated = match long_help.clone() {
            Some(long) => updated.long_help(long),
            None => {
                if fallback_long {
                    updated.long_help(help.clone())
                } else {
                    updated
                }
            }
        };
        updated
    });

    // The subcommands.
    let names: Vec<String> = command
        .get_subcommands()
        .map(|subcommand| subcommand.get_name().to_string())
        .collect();
    for name in names {
        let sub_path = if path.is_empty() {
            name.clone()
        } else {
            format!("{path}.{name}")
        };
        command = command.mut_subcommand(name.as_str(), |subcommand| {
            localise_tree(subcommand, &sub_path, translator)
        });
    }
    command
}

/// The settings file and the profile **before** the arguments are parsed.
///
/// The command line's `--help` is a sentence too, and a sentence is printed
/// while the arguments are parsed — so the catalogue has to be in place before
/// the parse, and the catalogue's language comes from the settings. The two
/// flags that name the settings are read from the **arguments as they are**,
/// which is what the parse would have said.
pub fn settings_hint(args: &[OsString]) -> (Option<PathBuf>, Option<String>) {
    let mut config = None;
    let mut profile = None;
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].to_string_lossy().to_string();
        if argument == "--" {
            break;
        }
        if let Some(value) = argument.strip_prefix("--config=") {
            config = Some(PathBuf::from(value));
        } else if argument == "--config" {
            config = args.get(index + 1).map(PathBuf::from);
            index += 1;
        } else if let Some(value) = argument.strip_prefix("--profile=") {
            profile = Some(value.to_string());
        } else if argument == "--profile" {
            profile = args
                .get(index + 1)
                .map(|value| value.to_string_lossy().to_string());
            index += 1;
        }
        index += 1;
    }
    let profile = profile.or_else(|| std::env::var("EMUTERRA_PROFILE").ok());
    (config, profile)
}

/// Puts the catalogue in place **before** the arguments are parsed.
///
/// The settings are read through the **one loader** (`Ctx::settings_lenient`),
/// the way every other read in this crate is: a settings file that cannot be
/// read is the default values and not a fault, and a profile that is not there
/// leaves the catalogue in English.
///
/// The settings that were read are **handed back**, so that the command does
/// not read the same file a second time after the parse: one command, one
/// read. `None` when the file could not be read — the catalogue stays in
/// English, and the caller decides what a missing settings file means.
///
/// The **reader is a parameter**: the version path reads nothing at all, and
/// the test that says so hands in a reader that panics — a reader that was
/// not called.
pub fn install_before_parse_with(
    args: &[OsString],
    read: &dyn Fn(&crate::Ctx) -> Option<emuterra_session::Settings>,
) -> Option<emuterra_session::Settings> {
    let paths = crate::paths();
    let (config, profile) = settings_hint(args);
    let ctx = crate::Ctx {
        settings_path: config.or_else(|| Some(paths.settings_file())),
        profile,
        ..crate::Ctx::default()
    };
    let settings = read(&ctx)?;
    i18n::install_from_settings(&settings, Some(&paths.i18n_dir()));
    Some(settings)
}

/// Puts the catalogue in place **before** the arguments are parsed, reading
/// the settings through the **one loader**.
///
/// The arguments are the program's own — the version path never gets here.
pub fn install_before_parse() -> Option<emuterra_session::Settings> {
    let args: Vec<OsString> = std::env::args_os().collect();
    install_before_parse_with(&args, &|ctx| ctx.settings_lenient().ok())
}
