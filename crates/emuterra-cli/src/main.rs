//! `emuterra` — the command line program.
//!
//! It is **thin**: it parses the arguments, calls [`emuterra_cli`] and returns an
//! exit code. Every command's logic lives in the library, and the library has
//! no business logic of its own — it calls `emuterra-session` / `emuterra-sshconf`
//! / `emuterra-core` and formats the output. It has no GUI dependencies and
//! **does not link** `wgpu`/`winit`.
//!
//! That claim is an **executable gate**, not a note: `crates/emuterra-cli/tests/budget.rs`
//! (`no_one_drags_in_gui_libraries`) derives the package set from `cargo metadata` and
//! fails if any workspace member pulls in those libraries.

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
#[cfg(feature = "ai")]
use emuterra_cli::cmd_ai;
use emuterra_cli::cmd_crash::CrashAction;
use emuterra_cli::cmd_doctor::DiagnosticsAction;
#[cfg(feature = "trust")]
use emuterra_cli::cmd_edit;
use emuterra_cli::cmd_history;
#[cfg(feature = "trust")]
use emuterra_cli::cmd_macro;
#[cfg(feature = "ai")]
use emuterra_cli::cmd_mcp;
#[cfg(feature = "trust")]
use emuterra_cli::cmd_run;
use emuterra_cli::cmd_serial::{self, SerialAction};
#[cfg(feature = "trust")]
use emuterra_cli::cmd_sftp;
#[cfg(feature = "trust")]
use emuterra_cli::cmd_sync;
#[cfg(feature = "trust")]
use emuterra_cli::cmd_transfer;
#[cfg(feature = "trust")]
use emuterra_cli::cmd_tunnel;
use emuterra_cli::cmd_update::UpdateAction;
#[cfg(feature = "ai")]
use emuterra_cli::AiAction;
#[cfg(feature = "trust")]
use emuterra_cli::TransferAction;
use emuterra_cli::{
    cmd_bookmark, cmd_completions, cmd_config, cmd_connect, cmd_crash, cmd_docs, cmd_doctor,
    cmd_export, cmd_folder, cmd_hosts, cmd_import, cmd_ipc, cmd_key, cmd_keybinds, cmd_known_hosts,
    cmd_launch, cmd_licenses, cmd_paste_check, cmd_secret, cmd_shell_integration, cmd_show,
    cmd_syntax, cmd_update, cmd_validate, BookmarkAction, ColorChoice, ConfigAction, Ctx,
    FolderAction, KeyAction, KeybindsAction, KnownHostsAction, SecretAction,
    ShellIntegrationAction, SyntaxAction, EXIT_OK, EXIT_USAGE,
};
use emuterra_cli::{cmd_vault, VaultAction};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "emt",
    // The version **and** the build's commit, its date and the SSH stack's
    // version — the four facts a bug report needs. The string is the crate's
    // own (`emuterra_cli::build_info`), so `--version` and `emt
    // version` cannot say different things.
    version = emuterra_cli::build_info::VERSION_DETAIL,
    about = "SSH terminal emulator — GUI and CLI from one core",
    long_about = "emuterra: cross-platform SSH terminal.

\
                  Every feature also works from the command line."
)]
struct Cli {
    /// Output as JSON (a stable contract for scripts)
    #[arg(long, global = true)]
    json: bool,

    /// Ask the running window (`transfer ls|pause|resume|cancel`, `put`, `get`, `tunnel ls|start|stop`)
    ///
    /// Applies to `transfer`, `put`, `get` and `tunnel`: the request goes to the running window and its queue and Tunnels panel. Without a running window the command exits with code 9.
    #[arg(long, global = true)]
    window: bool,

    /// Path to `settings.toml`
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Path to the ssh config (`~/.ssh/config` by default)
    #[arg(long, global = true, value_name = "PATH")]
    ssh_config: Option<PathBuf>,

    /// Path to `bookmarks.toml` (`~/.config/emuterra/bookmarks.toml` by default)
    #[arg(long, global = true, value_name = "PATH")]
    bookmarks: Option<PathBuf>,

    /// Path to the vault file (`~/.config/emuterra/vault.dat` by default)
    #[arg(long, global = true, value_name = "PATH")]
    vault: Option<PathBuf>,

    /// The settings profile to use — the `[profiles.<name>]` table
    ///
    /// Keys named by the profile override `settings.toml`; `EMUTERRA_PROFILE` does the same and the flag wins. An unknown profile exits with code 8, and `config set` is refused under a profile (code 2).
    #[arg(long, global = true, value_name = "NAME", env = "EMUTERRA_PROFILE")]
    profile: Option<String>,

    /// No notes on stderr — the data on stdout is unchanged
    ///
    /// Errors are still reported. Environment variable: `EMUTERRA_QUIET`.
    #[arg(
        long,
        global = true,
        env = "EMUTERRA_QUIET",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "true",
        default_value = "false",
        value_parser = clap::builder::BoolishValueParser::new(),
        action = clap::ArgAction::Set,
    )]
    quiet: bool,

    /// Say which settings file and which profile are in use
    ///
    /// Environment variable: `EMUTERRA_VERBOSE`.
    #[arg(
        long,
        global = true,
        env = "EMUTERRA_VERBOSE",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "true",
        default_value = "false",
        value_parser = clap::builder::BoolishValueParser::new(),
        action = clap::ArgAction::Set,
    )]
    verbose: bool,

    /// Do not ask for a confirmation
    ///
    /// Environment variable: `EMUTERRA_YES`.
    #[arg(
        long,
        global = true,
        env = "EMUTERRA_YES",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "true",
        default_value = "false",
        value_parser = clap::builder::BoolishValueParser::new(),
        action = clap::ArgAction::Set,
    )]
    yes: bool,

    /// The timeout of an IPC call to the window (and of one `run` host), in milliseconds
    ///
    /// Environment variable: `EMUTERRA_TIMEOUT`. The default for window calls is `cli.ipc_timeout_ms`; for opening an SSH connection it replaces `ssh.connect_timeout_ms`.
    #[arg(long, global = true, value_name = "MS", env = "EMUTERRA_TIMEOUT")]
    timeout: Option<u64>,

    /// When to colour the output: `auto`, `always` or `never`
    ///
    /// Environment variable: `EMUTERRA_COLOR`.
    #[arg(
        long,
        global = true,
        value_name = "WHEN",
        env = "EMUTERRA_COLOR",
        default_value = "auto",
        value_parser = clap::builder::PossibleValuesParser::new(["auto", "always", "never"]),
    )]
    color: String,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the hosts from the ssh config
    Hosts {
        /// Filter the list by a query
        ///
        /// A term matches part of the alias; with `ui.sidebar_filter_mode = "fuzzy"` it matches letters in order (`wb1` finds `web-1`). `user:`, `group:`, `port:` and `host:` match the resolved values.
        query: Option<String>,
        /// The same filter, named
        #[arg(long, value_name = "QUERY")]
        filter: Option<String>,
        /// Also list the bookmarks, each row saying which file it is from
        ///
        /// A host that is both in the ssh config and in the bookmarks is listed once for each.
        #[arg(long)]
        all: bool,
    },
    /// Import hosts into the bookmark store
    ///
    /// `emt import <alias>…` bookmarks hosts of the ssh config. `--from <program> <path> [alias…]` reads `putty`, `rdm`, `securecrt`, `csv` or `emuterra` (`.emtexport`, passphrase asked) and writes nothing until you name hosts or pass `--all`. Already imported aliases are skipped.
    Import {
        /// The aliases to import — or, with `--from`, the path of the file to read and then the aliases to import
        #[arg(value_name = "ALIAS")]
        aliases: Vec<String>,
        /// The group to put them in (the source's own group by default)
        #[arg(long, value_name = "NAME")]
        group: Option<String>,
        /// The program to import from: `putty`, `rdm`, `securecrt`, `csv` or `emuterra` (its own encrypted export)
        #[arg(long, value_name = "PROGRAM")]
        from: Option<String>,
        /// The column mapping for a CSV: `host=2,port=3,user=4`
        ///
        /// A column is a number (from 1) or a header name; without it the mapping is guessed from the header row.
        #[arg(long, value_name = "MAP")]
        map: Option<String>,
        /// Import every host that was found
        #[arg(long)]
        all: bool,
        /// List the hosts that were found and write nothing
        #[arg(long)]
        dry_run: bool,
        /// Read the export passphrase from standard input
        #[arg(long)]
        passphrase_stdin: bool,
    },
    /// Export the sessions — the folder tree and, only when asked, the passwords
    ///
    /// Formats: `emuterra` (`.emtexport`, always encrypted), `json`, `csv`, `xlsx`, `mxtsessions`, `mremoteng` and `putty`. Passwords are left out unless you pass `--with-passwords`; `json`, `csv` and `xlsx` then also need `--plaintext`.
    Export {
        /// The format: `emuterra`, `json`, `csv`, `xlsx`, `mxtsessions`, `mremoteng` or `putty`
        #[arg(long, value_name = "FORMAT")]
        format: String,
        /// The file to write
        #[arg(value_name = "PATH")]
        path: PathBuf,
        /// Only this folder — and everything below it
        ///
        /// The full path, such as `PROD/db`.
        #[arg(long, value_name = "PATH")]
        folder: Option<String>,
        /// Only these hosts (repeat the flag)
        #[arg(long, value_name = "NAME")]
        host: Vec<String>,
        /// Include the passwords (off by default)
        #[arg(long)]
        with_passwords: bool,
        /// Confirm that a plain-text format may hold the passwords
        ///
        /// Anyone who opens a `json`, `csv` or `xlsx` file can read the passwords in it.
        #[arg(long)]
        plaintext: bool,
        /// Read the export passphrase from standard input
        #[arg(long)]
        passphrase_stdin: bool,
        /// Read mRemoteNG's master password from standard input
        ///
        /// Without it the file uses mRemoteNG's default master password, which does not protect the contents.
        #[arg(long)]
        mremoteng_password_stdin: bool,
        /// Replace a file that is already there
        #[arg(long)]
        force: bool,
    },
    /// Show the resolved profile for a host — with the origin of every value
    Show { alias: String },
    /// Validate a host's `ProxyJump` chain — without connecting
    ///
    /// The chain is resolved, checked for cycles and depth (`ssh.jump_max_depth`) and printed; nothing is connected. `--dry-run` is required.
    Connect {
        /// The host — an alias from the ssh config
        alias: String,
        /// Validate the chain and connect to nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Check the ssh config and show the diagnostics
    Validate {
        /// File to check (`~/.ssh/config` by default)
        file: Option<PathBuf>,
    },
    /// Settings: read, set, list, generate the schema
    #[command(subcommand, visible_alias = "cfg")]
    Config(ConfigAction),
    /// Bookmarks: add, edit, ls, mv, rm and more
    ///
    /// They are stored in `bookmarks.toml`; `--json` gives a stable schema.
    #[command(subcommand, visible_alias = "bm")]
    Bookmark(BookmarkAction),
    /// The folders of the bookmark tree — add, rm, rename, ls
    ///
    /// A folder is a path such as `PROD/db`. A folder that holds hosts is not removed.
    #[command(subcommand, visible_alias = "dir")]
    Folder(FolderAction),
    /// The host keys this machine knows — ls, rm, add
    ///
    /// The window uses the same `known_hosts` file. Global files are only read unless `--file` names one.
    #[command(subcommand, visible_alias = "kh")]
    KnownHosts(KnownHostsAction),
    /// The stored secrets — ls, rm, set, unlock, get
    ///
    /// Entries are named `v1/user@host:port` (password) and `v1/passphrase:{fingerprint}` (key passphrase). Values are never printed, except by `secret get --reveal`. Secrets are read from the terminal; `--stdin` allows a pipe.
    #[command(subcommand, visible_aliases = ["password", "pw"])]
    Secret(SecretAction),
    /// AI assistant: key, setup, actions, audit log and profile file
    ///
    /// The API key is kept in the OS keyring or the encrypted vault, never in `ai.toml`. Answers are printed and never executed.
    #[cfg(feature = "ai")]
    #[command(subcommand)]
    Ai(AiAction),
    /// MCP server and client over standard input and output or the network
    ///
    /// `--stdio` runs the server; every call passes the permission check and is written to the audit log. `--url` sends a message to the window's listener (`ai.mcp.transport = "listen"`), using the token from the credential store.
    #[cfg(feature = "ai")]
    Mcp {
        /// Speak on standard input and standard output — the server's transport
        #[arg(long)]
        stdio: bool,
        /// Talk to the MCP server over the network — the listener's URL
        ///
        /// For example `http://127.0.0.1:7737`. `https` is not supported.
        #[arg(long, value_name = "URL")]
        url: Option<String>,
        /// The JSON-RPC method the client sends — `initialize` by default
        #[arg(long, value_name = "METHOD")]
        method: Option<String>,
        /// The parameters of the client's call, as JSON
        #[arg(long, value_name = "JSON")]
        params: Option<String>,
        /// Read the vault's master password from standard input
        #[arg(long)]
        stdin: bool,
    },
    /// The **vault file** — init, status, passwd
    ///
    /// The vault is the credential store of the machines that have no OS
    /// keyring: a headless Linux, a container, a session without a Secret
    /// Service. It is encrypted with a **master password**, which is read from
    /// the terminal and never from the command line.
    ///
    /// The commands need the `trust` feature of this build; the shipped binary
    /// has it.
    #[command(subcommand, visible_alias = "vlt")]
    Vault(VaultAction),
    /// The crash files — list, show, and the draft that sends one
    ///
    /// Emuterra writes a report when it crashes. Nothing is sent anywhere.
    #[command(subcommand)]
    Crash(CrashAction),
    /// The updater — check, install, rollback
    ///
    /// The update server is set in `update.url`; while it is empty, `check` contacts nobody. Downloads are verified against the signed manifest.
    #[command(subcommand)]
    Update(UpdateAction),
    /// Start the window, apply a staged update, or roll back a build that fails to start
    ///
    /// Arguments after `launch` go to the window. If the new version exits before drawing its first frame, the previous one is restored and started once.
    Launch {
        /// The arguments for the window
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// The third-party notices — where they are and what is in them
    Licenses {
        /// The notices file to read — the one beside the program by default
        #[arg(long, value_name = "PATH")]
        notices: Option<PathBuf>,
    },
    /// The private key of a host — rotate, install, a folder's key and status
    ///
    /// The old key is removed from the server only after the new one has logged in, and `~/.ssh/config` is never edited; the new key is recorded in the bookmark.
    #[command(subcommand, visible_alias = "k")]
    Key(KeyAction),
    /// Version and build information
    Version,
    /// The user's own syntax definitions — ls, import, export
    ///
    /// Eight slots, `custom-1` to `custom-8`, hold `.msyn` files in the `syntax/` folder beside `settings.toml`.
    #[command(subcommand, visible_alias = "syn")]
    Syntax(SyntaxAction),
    /// The macros — ls, show, rm, import, export, check, play
    ///
    /// Uses the same files as the Macros tab. `check` rejects missing calls, loops and chains deeper than `macro.max_call_depth`; `play` needs a running window (exit 9 without one).
    #[cfg(feature = "trust")]
    #[command(subcommand)]
    Macro(cmd_macro::MacroAction),
    /// The tunnels — ls, add, rm, start, status
    ///
    /// Forwards use OpenSSH's form: `[bind:]port:host:hostport` for `-L` and `-R`, `[bind:]port` for `-D`. `start` runs in the foreground until Ctrl+C. A bind outside loopback needs `--expose`; a busy port gives exit 7.
    #[cfg(feature = "trust")]
    #[command(subcommand)]
    Tunnel(cmd_tunnel::TunnelAction),
    /// Upload files to a host — `emt put LOCAL... HOST:REMOTE`
    ///
    /// The last argument is `HOST:REMOTE`; folders are copied as trees. Progress goes to standard error and the result to standard output.
    #[cfg(feature = "trust")]
    Put {
        /// The local files or folders — and the last one is `HOST:REMOTE`
        #[arg(value_name = "LOCAL", num_args = 1..)]
        paths: Vec<String>,
        /// How far a file is verified
        ///
        /// `off`, `length`, `remote-hash`, `local` or `full`. Without a value `transfer.verify` is used.
        #[arg(long, value_name = "LEVEL", num_args = 0..=1, default_missing_value = "settings")]
        verify: Option<String>,
        /// How many files are in flight at once
        ///
        /// For this run only; replaces `transfer.parallel_files` and `transfer.max_files`.
        #[arg(long, value_name = "N")]
        parallel: Option<usize>,
        /// Read the password of the host from standard input
        #[arg(long)]
        stdin: bool,
        /// Write through sudo on the host; the password is asked on the terminal and never stored
        #[arg(long)]
        sudo: bool,
    },
    /// Download files from a host — `emt get HOST:REMOTE... LOCAL`
    ///
    /// The last argument is a local folder; remote folders are copied as trees. Progress goes to standard error.
    #[cfg(feature = "trust")]
    Get {
        /// The remote files — and the last one is the local directory
        #[arg(value_name = "HOST:REMOTE", num_args = 1..)]
        paths: Vec<String>,
        /// How far a file is verified
        ///
        /// `off`, `length`, `remote-hash`, `local` or `full`. Without a value `transfer.verify` is used.
        #[arg(long, value_name = "LEVEL", num_args = 0..=1, default_missing_value = "settings")]
        verify: Option<String>,
        /// How many files are in flight at once
        ///
        /// For this run only; replaces `transfer.parallel_files` and `transfer.max_files`.
        #[arg(long, value_name = "N")]
        parallel: Option<usize>,
        /// Read the password of the host from standard input
        #[arg(long)]
        stdin: bool,
        /// Read through sudo on the host (see `emt put --sudo`)
        #[arg(long)]
        sudo: bool,
    },
    /// The queue — ls, pause, resume, cancel
    ///
    /// Works on the transfer journal: `resume` runs paused transfers in this process.
    #[cfg(feature = "trust")]
    #[command(subcommand, visible_alias = "tr")]
    Transfer(TransferAction),
    /// Browse a host over SFTP — a REPL, or one command
    ///
    /// Without a command it reads one command per line: `ls`, `cd`, `lcd`, `pwd`, `get`, `put`, `mkdir`, `rm`, `rmdir`, `mv`, `cp`, `touch`, `chmod`, `stat`, `ln -s`, `readlink`, `df`. `--batch FILE` stops at the first failure.
    #[cfg(feature = "trust")]
    Sftp {
        /// The host — an alias from the ssh config
        #[arg(value_name = "HOST")]
        host: String,
        /// The command to run, and its arguments
        ///
        /// Everything after the host belongs to the command, flags included.
        #[arg(
            value_name = "CMD",
            trailing_var_arg = true,
            allow_hyphen_values = true
        )]
        command: Vec<String>,
        /// Run the commands of a file, one per line
        #[arg(long, value_name = "FILE")]
        batch: Option<PathBuf>,
        /// Read the password of the host from standard input
        #[arg(long)]
        stdin: bool,
        /// Use SCP instead of SFTP for this session
        ///
        /// Without it the bookmark and `sftp.mode` decide. SCP cannot resume and checks the size only.
        #[arg(long)]
        scp: bool,
        /// Run the SFTP server under sudo on the host
        ///
        /// Put the flag before the host; it cannot be combined with `--scp`. The paths are `sftp.sudo_server_paths`, and a sudo password is asked on the terminal and never stored.
        #[arg(long)]
        sudo: bool,
    },
    /// Compare two folders — and, with `--text`, two files
    ///
    /// Nothing is changed. Exit code 1 means they differ.
    #[cfg(feature = "trust")]
    Diff {
        /// The left-hand side — a folder, or `HOST:PATH`
        #[arg(value_name = "A")]
        left: String,
        /// The right-hand side — a folder, or `HOST:PATH`
        #[arg(value_name = "B")]
        right: String,
        /// Compare the content, and not only the size and the time
        #[arg(long)]
        checksum: bool,
        /// Compare two files as text, in the unified form `diff -u` prints
        #[arg(long)]
        text: bool,
        /// Read the password of the host from standard input
        #[arg(long)]
        stdin: bool,
    },
    /// Copy a folder — one way, from the source to the destination
    ///
    /// The destination is made to match the source. Nothing is deleted without `--delete`; `--dry-run` only prints the plan.
    #[cfg(feature = "trust")]
    Sync {
        /// The source folder — the truth
        #[arg(value_name = "SRC")]
        source: String,
        /// The destination folder — what is made to match
        #[arg(value_name = "DST")]
        destination: String,
        /// Remove what is only on the destination
        #[arg(long)]
        delete: bool,
        /// Print the plan and write nothing
        #[arg(long)]
        dry_run: bool,
        /// Compare the content, and not only the size and the time
        #[arg(long)]
        checksum: bool,
        /// Read the password of the host from standard input
        #[arg(long)]
        stdin: bool,
    },
    /// Edit a file on a host — `emt edit HOST:PATH [--editor PROG]`
    ///
    /// A private local copy is opened in your editor (`sftp.editor`, or `--editor`) and every save is uploaded. If the server file changed meanwhile, you are asked: overwrite, save as or discard.
    #[cfg(feature = "trust")]
    Edit {
        /// The file — `HOST:PATH`
        #[arg(value_name = "HOST:PATH")]
        target: String,
        /// The editor's program — for this run only
        #[arg(long, value_name = "PROG")]
        editor: Option<String>,
        /// Read the password of the host from standard input
        #[arg(long)]
        stdin: bool,
    },
    /// The table of rebindable actions — list
    ///
    /// The same table the window uses.
    #[command(subcommand, visible_alias = "kb")]
    Keybinds(KeybindsAction),
    /// Run a command on a host — `emt exec HOST [-- CMD…]`
    ///
    /// Standard input, output and error are connected to the remote command, and its exit code is returned. OpenSSH flags `-p`, `-l`, `-i`, `-F`, `-J` and `-o` work (`cli.ssh_compat`); `-L`, `-R` and `-D` forward ports while the command runs.
    #[cfg(feature = "trust")]
    Exec {
        /// The flags, the host and the command
        #[arg(
            value_name = "ARG",
            trailing_var_arg = true,
            allow_hyphen_values = true
        )]
        args: Vec<String>,
    },
    /// Open a session on a host — `emt ssh HOST [CMD…]`
    ///
    /// OpenSSH flags `-p`, `-l`, `-i`, `-F`, `-J`, `-o`, `-t`, `-tt`, `-T` and `-N` work (`-N` needs a forward: `-L`, `-R` or `-D`). Also `--record FILE`, `--headless` and `--gui`.
    #[cfg(feature = "trust")]
    Ssh {
        /// The flags, the host and the command
        #[arg(
            value_name = "ARG",
            trailing_var_arg = true,
            allow_hyphen_values = true
        )]
        args: Vec<String>,
    },
    /// Run one command on many hosts — a group, a query or a list
    ///
    /// Select hosts by alias, `--group`, `--filter` or `--targets`; `%h %u %p %n %d %%` are filled in per host. It never prompts: a host without a saved password fails its own row. Exit: 0 all succeeded, 1 a host failed, 2 usage, 5 no hosts, 130 interrupted.
    #[cfg(feature = "trust")]
    Run {
        /// The hosts, by alias
        ///
        /// Use only one of: this list, `--group`, `--filter` or `--targets`.
        #[arg(value_name = "ALIAS", num_args = 0..)]
        aliases: Vec<String>,
        /// A folder of the sidebar, or a group of the ssh config, with its sub-folders
        #[arg(long, value_name = "GROUP")]
        group: Option<String>,
        /// The sidebar's query — `user:`, `group:`, `port:`, `host:` or a term
        #[arg(long, value_name = "QUERY")]
        filter: Option<String>,
        /// A file of aliases, one per line (`#` starts a comment)
        #[arg(long, value_name = "FILE")]
        targets: Option<PathBuf>,
        /// The jump host (`-J`)
        ///
        /// Replaces each host's `ProxyJump` for this run.
        #[arg(short = 'J', long = "jump-host", value_name = "HOP")]
        jump_host: Option<String>,
        /// How many hosts run at once
        ///
        /// The default is `parallel.default_parallel`.
        #[arg(long, value_name = "N")]
        parallel: Option<usize>,
        /// How long one host may take, in seconds
        ///
        /// `0` means no limit. The default is `--timeout`, then `parallel.default_timeout_ms`.
        #[arg(long, value_name = "SECONDS")]
        timeout: Option<u64>,
        /// Stop the queued and the running hosts at the first failure
        ///
        /// Same as `parallel.kill_on_failure`, for this run.
        #[arg(long)]
        kill_on_failure: bool,
        /// Print each host and the command it would run — and run nothing
        #[arg(long)]
        dry_run: bool,
        /// The stream: one block per host (the default)
        #[arg(long)]
        stream: bool,
        /// The unified transcript: every line prefixed `host: `
        #[arg(long)]
        unified: bool,
        /// The CSV record, for a spreadsheet
        #[arg(long)]
        csv: bool,
        /// The command, after `--`
        ///
        /// One line, read by the server's shell.
        #[arg(
            last = true,
            value_name = "CMD",
            num_args = 0..,
            allow_hyphen_values = true
        )]
        command: Vec<String>,
    },
    /// The serial console — `ls`, `open`, `send`, `recv`
    ///
    /// `open` attaches the terminal to a port or saved serial profile; `send` and `recv` are for scripts. `serial.ports`, if set, replaces the detected port list.
    #[command(subcommand)]
    Serial(SerialAction),

    /// Say what this installation is — the build, the paths and the settings
    ///
    /// Shows version, renderer, credential store and the program's paths, with missing ones marked. Paths are written relative to your home folder.
    Doctor,
    /// Answer a question another program asks — the `SSH_ASKPASS` protocol
    ///
    /// Point `SSH_ASKPASS` at a script that runs `emt askpass "$1"`, and `ssh` asks through the Emuterra window, or on the terminal if none runs. The answer goes only to standard output. `SSH_ASKPASS_PROMPT=confirm` asks yes/no (exit 0 yes, 1 no).
    #[cfg(feature = "trust")]
    Askpass {
        /// The question, exactly as the program that asked it wrote it
        #[arg(value_name = "PROMPT")]
        prompt: String,
    },
    /// The files a person can attach to a support request
    #[command(subcommand)]
    Diagnostics(DiagnosticsAction),
    /// The shell integration — status, print, install, uninstall
    ///
    /// The local shell loads the integration without editing your files. `install` shows the diff and backs up the rc file, and writes only with `--yes`. For remote hosts, `print` gives the snippet to add yourself.
    #[command(subcommand, visible_alias = "si")]
    ShellIntegration(ShellIntegrationAction),
    /// Analyse a paste — the same analysis the window makes before a risky paste is confirmed
    ///
    /// Reads a file, or standard input with `-`. Exit code 0 means nothing was found, 1 something was. It is a warning aid, not a security boundary.
    PasteCheck {
        /// The file to analyse — `-` or nothing means standard input
        #[arg(value_name = "FILE")]
        file: Option<PathBuf>,
    },
    /// The shell completion script — bash, zsh, fish or PowerShell
    ///
    /// Load it with `eval "$(emt completions bash)"` (or `zsh`), `emt completions fish | source`, or `emt completions powershell | Out-String | Invoke-Expression`. Off when `cli.completions` is off.
    Completions {
        /// The shell to write for
        #[arg(value_name = "SHELL")]
        shell: cmd_completions::Shell,
    },
    /// The user guide, offline — `emt docs [TOPIC]`
    ///
    /// Without a topic it lists the pages; with one it prints the page. The guide is built into the program, so no network is needed.
    Docs {
        /// The topic (a page's slug, as the list shows it)
        #[arg(value_name = "TOPIC")]
        topic: Option<String>,
    },
    /// The commands this program ran
    ///
    /// Oldest first, at most `cli.history_limit`. Passwords and passphrases are never accepted on the command line, so none are in the file.
    History,
    /// The `ssh` wrapper — printed, never written
    ///
    /// The wrapper makes `ssh` open sessions through Emuterra. Nothing is edited: add the printed text to your shell profile yourself.
    Shim {
        /// The shell to write for
        #[arg(value_name = "SHELL")]
        shell: cmd_completions::Shell,
    },
    /// Open a tab in the running window — `emt open HOST…`
    ///
    /// Hosts are ssh config aliases. If no window runs, `cli.open_spawns` starts one; otherwise the exit code is 9.
    Open {
        /// The hosts — the ssh config's aliases
        #[arg(value_name = "HOST", required_unless_present = "new_window")]
        hosts: Vec<String>,
        /// Open a new window of the running program with a fresh local shell, instead of a tab
        #[arg(long, conflicts_with_all = ["hosts", "wait", "layout", "title"])]
        new_window: bool,
        /// Wait until the tab is closed
        #[arg(long)]
        wait: bool,
        /// The layout of the new tab: `v`, `h` or `quad`
        #[arg(long, value_name = "LAYOUT", value_parser = clap::builder::PossibleValuesParser::new(
            emuterra_cli::cmd_ipc::LAYOUTS
        ))]
        layout: Option<String>,
        /// A title for the new tab
        #[arg(long, value_name = "TITLE")]
        title: Option<String>,
        /// Give the new tab the focus (the default)
        #[arg(long)]
        focus: bool,
        /// Leave the keyboard where it is
        #[arg(long, conflicts_with = "focus")]
        no_focus: bool,
    },
    /// Run a command in a terminal session of the running window, or wait for its output
    #[command(subcommand)]
    Session(SessionAction),
    /// The tabs the running window has open
    Tabs,
    /// Close a tab of the running window
    Close {
        /// The id of the tab — the one `emt tabs` prints
        #[arg(value_name = "ID", required_unless_present = "all")]
        id: Option<u64>,
        /// Close every session tab; the window stays open
        #[arg(long, conflicts_with = "id")]
        all: bool,
    },
    /// Write text into the running window's panes
    ///
    /// `--all` writes to every pane, `--tab ID` to one tab's panes. Ctrl+C goes only to the focused pane.
    Broadcast {
        /// Write into every pane
        #[arg(long, conflicts_with = "tab")]
        all: bool,
        /// Write into the panes of this tab
        #[arg(long, value_name = "ID")]
        tab: Option<u64>,
        /// The text to write
        #[arg(value_name = "TEXT")]
        text: String,
    },
    /// Start the window and detach it
    ///
    /// Only `--background` is available; for a foreground session use `emt ssh`.
    Daemon {
        /// Start the window in the background
        #[arg(long)]
        background: bool,
    },
}

/// The terminal-session commands of the running window.
#[derive(Subcommand)]
enum SessionAction {
    /// Run a command in a visible session and wait for it to finish
    Run {
        /// The id of the session — a tab or pane id
        #[arg(value_name = "SESSION")]
        session: String,
        /// The command line — pass it after `--`
        #[arg(last = true, required = true, value_name = "COMMAND")]
        command: Vec<String>,
        /// The longest to wait, in milliseconds
        #[arg(long, value_name = "MS")]
        timeout_ms: Option<u64>,
    },
    /// Show the screen of a session as it is now
    Screen {
        /// The id of the session — a tab or pane id
        #[arg(value_name = "SESSION")]
        session: String,
    },
    /// Press a key in a session, for example `ctrl+c`
    Key {
        /// The id of the session — a tab or pane id
        #[arg(value_name = "SESSION")]
        session: String,
        /// The key: `enter`, `up`, `f10`, `ctrl+c`
        #[arg(value_name = "KEY")]
        key: String,
    },
    /// Wait for new output in a session
    Wait {
        /// The id of the session — a tab or pane id
        #[arg(value_name = "SESSION")]
        session: String,
        /// The text to wait for
        #[arg(long, value_name = "TEXT")]
        pattern: Option<String>,
        /// How long the output must stay quiet, in milliseconds
        #[arg(long, value_name = "MS")]
        quiet_ms: Option<u64>,
        /// The longest to wait, in milliseconds
        #[arg(long, value_name = "MS")]
        timeout_ms: Option<u64>,
    },
}

/// A **usage fault**: what the program prints and the code it exits with.
///
/// The function is the one place that decides, because clap delivers `--help`,
/// `-h`, `--version` and `-V` through the **same** `Err` channel as a real
/// fault, and the two must not end the same way.
fn usage_fault(e: clap::Error, json_requested: bool) -> ExitCode {
    if json_requested && e.use_stderr() {
        let message = redaction_of_unknown_argument(&e).unwrap_or_else(|| e.to_string());
        println!("{}", emuterra_cli::json_error(EXIT_USAGE, &message));
        return ExitCode::from(EXIT_USAGE);
    }
    // `try_parse` instead of `parse`: clap would print a message by itself
    // and exit with code 2, and here we have to decide **which** message
    // we print (see `redaction_of_unknown_argument`). The exit code is
    // the same as with `Cli::parse` — a usage fault is 2 in both cases.
    match redaction_of_unknown_argument(&e) {
        Some(message) => eprint!("{message}"),
        // Everything else goes through clap so that it decides where it
        // goes (`--help` on stdout, the rest on stderr) —
        // `Error::use_stderr` knows that, and repeating the logic here
        // would be a second place for the same truth.
        //
        // A write failure on `stderr` (a broken pipe, a closed fd) cannot
        // be reported anywhere the user would see it, and the exit has
        // to stay 2 because it is a usage fault regardless of whether the
        // message arrived.
        None => {
            // clap's **own words** are English and cannot be changed from the
            // outside, so they are translated after clap wrote them — and the
            // English text is printed by clap itself, byte for byte as it has
            // always been.
            if emuterra_cli::i18n::is_english() {
                let _ = e.print();
            } else {
                let text = emuterra_cli::i18n::clap_output(&e.render().ansi().to_string());
                if e.use_stderr() {
                    eprint!("{text}");
                } else {
                    print!("{text}");
                }
            }
        }
    }
    // **Not every `Err` from clap is a usage fault.** clap delivers
    // `--help`, `-h`, `--version` and `-V` through the *same* `Err` channel
    // (`ErrorKind::DisplayHelp` / `DisplayVersion`), because from the
    // parser's point of view nothing was asked of it. Mapping all of them
    // to 2 made `emt --help` and `emt --version` print the right
    // thing and then report a usage fault — which breaks every script of
    // the form `--version || fail`, and stopped `ci/measure.py` from
    // completing at all.
    //
    // `use_stderr()` is the honest discriminator and not a name match: it
    // is **false** exactly for the variants clap writes to stdout (help,
    // version, help-on-missing-subcommand) and **true** for everything
    // that is a real fault. Naming the kinds instead would be a second
    // place where a new clap variant has to be remembered, and clap is the
    // one that decides.
    //
    // Note the ordering: the message is printed **before** this decision,
    // so the branch above still handles where the text goes.
    //
    // The proof is a pair of tests in `tests/cli.rs`:
    // `help_and_version_exit_zero_and_not_a_usage_fault` and
    // `a_real_usage_fault_still_exits_two`. The second one exists so that
    // the first cannot be satisfied by returning 0 for every `Err`.
    ExitCode::from(if e.use_stderr() { EXIT_USAGE } else { EXIT_OK })
}

/// The **version**, printed without reading anything.
///
/// `None` when the arguments do not ask for the version: then the program goes
/// the ordinary way, and the settings and the catalogue are read as they
/// always were.
///
/// The decision is **clap's own**: the parse runs on a tree that carries no
/// catalogue, and only clap's `DisplayVersion` ends the program here. A
/// `--version` behind a subcommand (`emt hosts --version`) is a usage
/// fault, and clap is the one that says so — the early path never decides
/// that a thing clap would have accepted is a fault.
///
/// **Nothing is read on this path**: no settings file, no catalogue, no
/// credential store, no window's socket. The version line is a fact about the
/// build, and the build is what the binary carries.
fn version_start(args: &[std::ffi::OsString]) -> Option<ExitCode> {
    // The cheap pre-scan: clap is asked only when an argument says `--version`
    // or `-V` at all, so an ordinary command does not pay for a second parse.
    if !args
        .iter()
        .any(|a| a.as_os_str() == "--version" || a.as_os_str() == "-V")
    {
        return None;
    }
    let command = Cli::command();
    match command.try_get_matches_from(args.iter().cloned()) {
        Err(e) if e.kind() == clap::error::ErrorKind::DisplayVersion => {
            // clap's own words: the version line is not a sentence of the
            // catalogue, so it is printed exactly as clap wrote it.
            let _ = e.print();
            Some(ExitCode::from(EXIT_OK))
        }
        _ => None,
    }
}

fn main() -> ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    run(args, &|ctx| ctx.settings_lenient().ok())
}

/// Whether the arguments ask for the **help**.
///
/// The clap tree is **localised** only when the help is going to be printed:
/// the walk asks the catalogue for about six hundred sentences, and a command
/// that prints its own answer never shows them. The **help** is the one place
/// the tree's sentences are read, and the completions are generated from the
/// tree **without** the walk (`cmd_completions`), so nothing else loses a
/// sentence by this.
///
/// A usage fault is not the help: `clap`'s own error text carries the
/// command's **name** and its usage line, and not the tree's `about` — so the
/// fault reads the same with and without the walk.
fn help_is_asked_for(args: &[std::ffi::OsString]) -> bool {
    args.iter().skip(1).any(|argument| {
        let argument = argument.to_string_lossy();
        argument == "-h" || argument == "--help" || argument == "help"
    })
}

/// Whether a scripted host inventory needs no settings at all.
///
/// Its JSON success output is locale independent. Filtering, profiles, verbose
/// reporting and interactive history each need their ordinary settings
/// behavior and therefore rule out this shortcut. A trust build still reads
/// settings once when the host command selects the credential store backend.
fn piped_json_hosts(cli: &Cli, stdout_is_terminal: bool) -> bool {
    cli.json
        && !cli.verbose
        && cli.profile.is_none()
        && !stdout_is_terminal
        && matches!(
            &cli.command,
            Command::Hosts {
                query: None,
                filter: None,
                ..
            }
        )
}

/// A conservative pre-parse check for the exact scripting form we can answer
/// without settings. Accept only `hosts`, `--json` and an optional explicit
/// SSH config path; any other token goes through the normal localized parser.
fn piped_json_hosts_args(args: &[std::ffi::OsString], stdout_is_terminal: bool) -> bool {
    if stdout_is_terminal
        || args.get(1).is_none_or(|arg| arg != "hosts")
        || std::env::var_os("EMUTERRA_PROFILE").is_some()
        || std::env::var_os("EMUTERRA_VERBOSE").is_some()
        || std::env::var_os("EMUTERRA_QUIET").is_some()
        || std::env::var_os("EMUTERRA_YES").is_some()
        || std::env::var_os("EMUTERRA_TIMEOUT").is_some()
        || std::env::var_os("EMUTERRA_COLOR").is_some()
        || std::env::var_os("EMUTERRA_CONFIG").is_some()
    {
        return false;
    }
    let mut json = false;
    let mut ssh_config = false;
    let mut expect_ssh_config = false;
    for arg in args.iter().skip(2) {
        if expect_ssh_config {
            if arg.to_string_lossy().starts_with('-') {
                return false;
            }
            expect_ssh_config = false;
            continue;
        }
        match arg.to_str() {
            Some("--json") if !json => json = true,
            Some("--ssh-config") if !ssh_config => {
                ssh_config = true;
                expect_ssh_config = true;
            }
            Some(value)
                if value.starts_with("--ssh-config=")
                    && !ssh_config
                    && !value["--ssh-config=".len()..].is_empty() =>
            {
                ssh_config = true;
            }
            _ => return false,
        }
    }
    json && !expect_ssh_config
}

/// Build the one parsed command the conservative JSON shortcut admits.
///
/// This keeps the command's normal execution path while avoiding construction
/// of every command and help string for a process that can only run this
/// inventory. Anything outside that exact argument and environment shape
/// still goes through Clap.
fn piped_json_hosts_cli(args: &[std::ffi::OsString], stdout_is_terminal: bool) -> Option<Cli> {
    if !piped_json_hosts_args(args, stdout_is_terminal) {
        return None;
    }
    let mut ssh_config = None;
    let mut arguments = args.iter().skip(2);
    while let Some(arg) = arguments.next() {
        if arg == "--ssh-config" {
            // The argument shape was checked above, including the following
            // value; keeping it as an OsString preserves non-Unicode paths.
            ssh_config = arguments.next().cloned().map(PathBuf::from);
            continue;
        }
        if let Some(value) = arg.to_str().and_then(|s| s.strip_prefix("--ssh-config=")) {
            ssh_config = Some(PathBuf::from(value));
        }
    }
    Some(Cli {
        json: true,
        window: false,
        config: None,
        ssh_config,
        bookmarks: None,
        vault: None,
        profile: None,
        quiet: false,
        verbose: false,
        yes: false,
        timeout: None,
        color: "auto".to_string(),
        command: Command::Hosts {
            query: None,
            filter: None,
            all: false,
        },
    })
}

/// Runs the parsed subcommand and returns its exit code.
#[cfg_attr(not(feature = "trust"), allow(unused_variables))]
fn dispatch(command: Command, ctx: &Ctx, ask_the_window: bool) -> u8 {
    match command {
        Command::Hosts { query, filter, all } => {
            cmd_hosts::run(ctx, filter.as_deref().or(query.as_deref()), all)
        }
        Command::Import {
            aliases,
            group,
            from,
            map,
            all,
            dry_run,
            passphrase_stdin,
        } => cmd_import::run(
            ctx,
            &cmd_import::ImportArgs {
                targets: &aliases,
                group: group.as_deref(),
                from: from.as_deref(),
                map: map.as_deref(),
                all,
                dry_run,
                passphrase_stdin,
            },
        ),
        Command::Export {
            format,
            path,
            folder,
            host,
            with_passwords,
            plaintext,
            passphrase_stdin,
            mremoteng_password_stdin,
            force,
        } => cmd_export::run(
            ctx,
            &cmd_export::ExportArgs {
                format: &format,
                path: &path,
                folder: folder.as_deref(),
                hosts: &host,
                with_passwords,
                plaintext,
                passphrase_stdin,
                mremoteng_password_stdin,
                force,
            },
        ),
        Command::Show { alias } => cmd_show::run(ctx, &alias),
        Command::Connect { alias, dry_run } => cmd_connect::run(ctx, &alias, dry_run),
        Command::Validate { file } => cmd_validate::run(ctx, file.as_deref()),
        Command::Version => version(ctx),
        #[cfg(feature = "trust")]
        Command::Askpass { prompt } => emuterra_cli::cmd_askpass::run(ctx, &prompt),
        Command::Serial(action) => cmd_serial::run(ctx, action),
        Command::Doctor => cmd_doctor::run(ctx),
        Command::Diagnostics(action) => cmd_doctor::run_diagnostics(ctx, &action),
        Command::Config(action) => cmd_config::run(ctx, action),
        Command::Bookmark(action) => cmd_bookmark::run(ctx, action),
        Command::Folder(action) => cmd_folder::run(ctx, action),
        Command::KnownHosts(action) => cmd_known_hosts::run(ctx, action),
        Command::Secret(action) => cmd_secret::run(ctx, action),
        #[cfg(feature = "ai")]
        Command::Ai(action) => cmd_ai::run(ctx, action),
        #[cfg(feature = "ai")]
        Command::Mcp {
            stdio,
            url,
            method,
            params,
            stdin,
        } => match url {
            Some(url) => {
                cmd_mcp::run_client(ctx, &url, method.as_deref(), params.as_deref(), stdin)
            }
            None if stdio => cmd_mcp::run(ctx),
            // A server that waits on a terminal is a program that looks
            // stuck, so the transport has to be named.
            None => {
                eprintln!("{}", emuterra_cli::i18n::t("cmd.mcp.needs-transport"));
                crate::EXIT_USAGE
            }
        },
        Command::Vault(action) => cmd_vault::run(ctx, action),
        Command::Crash(action) => cmd_crash::run(ctx, &action),
        Command::Update(action) => cmd_update::run(ctx, &action),
        Command::Launch { args } => cmd_launch::run(ctx, &args),
        Command::Licenses { notices } => cmd_licenses::run(ctx, notices.as_deref()),
        Command::Key(action) => cmd_key::run(ctx, action),
        Command::Syntax(action) => match action {
            SyntaxAction::Ls => cmd_syntax::ls(ctx),
            SyntaxAction::Import { file, slot } => cmd_syntax::import(ctx, &file, slot.as_deref()),
            SyntaxAction::Export { name, file } => cmd_syntax::export(ctx, &name, &file),
        },
        Command::Keybinds(action) => match action {
            KeybindsAction::List => cmd_keybinds::list(ctx),
            KeybindsAction::Export { out } => cmd_keybinds::export(ctx, out.as_deref()),
            KeybindsAction::Import { file } => cmd_keybinds::import(ctx, &file),
        },
        #[cfg(feature = "trust")]
        Command::Macro(action) => cmd_macro::run(ctx, &action),
        #[cfg(feature = "trust")]
        Command::Tunnel(action) if ask_the_window => cmd_ipc::window_tunnel(ctx, &action),
        #[cfg(feature = "trust")]
        Command::Tunnel(action) => cmd_tunnel::run(ctx, &action),
        Command::ShellIntegration(action) => {
            cmd_shell_integration::run(ctx, &action, emuterra_sshconf::home_dir().as_deref())
        }
        Command::PasteCheck { file } => cmd_paste_check::run(ctx, file.as_deref()),
        // The completions are generated from **the tree the parser builds** —
        // the same one `--help` prints. `build()` is what puts `clap`'s own
        // `help` subcommand into it; the generator leaves that one out (it
        // has a child for every command of its parent), and the test
        // compares the two sides without it.
        Command::Completions { shell } => {
            let mut tree = Cli::command();
            tree.build();
            cmd_completions::completions(ctx, shell, &tree)
        }
        Command::Shim { shell } => cmd_completions::shim(shell),
        Command::Docs { topic } => cmd_docs::run(ctx, topic.as_deref()),
        Command::History => cmd_history::run(ctx),
        Command::Open {
            hosts,
            new_window,
            wait,
            layout,
            title,
            focus,
            no_focus,
        } => cmd_ipc::open(
            ctx,
            &cmd_ipc::OpenArgs {
                hosts,
                wait,
                layout,
                title,
                // The **new tab takes the focus** unless the person said
                // otherwise: `open` is a request to look at something, and
                // `--no-focus` is the way to say "not here".
                focus: !no_focus || focus,
                new_window,
            },
        ),
        Command::Session(action) => match action {
            SessionAction::Run {
                session,
                command,
                timeout_ms,
            } => cmd_ipc::session_run(ctx, &session, &command.join(" "), timeout_ms),
            SessionAction::Screen { session } => cmd_ipc::session_screen(ctx, &session),
            SessionAction::Key { session, key } => cmd_ipc::session_key(ctx, &session, &key),
            SessionAction::Wait {
                session,
                pattern,
                quiet_ms,
                timeout_ms,
            } => cmd_ipc::session_wait(ctx, &session, pattern.as_deref(), quiet_ms, timeout_ms),
        },
        Command::Tabs => cmd_ipc::tabs(ctx),
        Command::Close { id, .. } => match id {
            Some(id) => cmd_ipc::close(ctx, id),
            None => cmd_ipc::close_all(ctx),
        },
        Command::Broadcast { all, tab, text } => {
            // `--all` and `--tab` are the two ways to say where, and they
            // cannot be given together: `--all` is every pane, `--tab ID` is
            // the panes of one tab.
            let target = if all { None } else { tab };
            cmd_ipc::broadcast(ctx, target, &text)
        }
        Command::Daemon { background } => cmd_ipc::daemon(ctx, background),
        #[cfg(feature = "trust")]
        Command::Put { paths, .. } if ask_the_window => cmd_ipc::window_put_get(ctx, true, &paths),
        #[cfg(feature = "trust")]
        Command::Get { paths, .. } if ask_the_window => cmd_ipc::window_put_get(ctx, false, &paths),
        #[cfg(feature = "trust")]
        Command::Put {
            paths,
            verify,
            parallel,
            stdin,
            sudo,
        } => cmd_transfer::put(
            ctx,
            &cmd_transfer::PutArgs {
                paths: &paths,
                verify: verify.as_deref(),
                parallel,
                stdin,
                sudo,
            },
        ),
        #[cfg(feature = "trust")]
        Command::Get {
            paths,
            verify,
            parallel,
            stdin,
            sudo,
        } => cmd_transfer::get(
            ctx,
            &cmd_transfer::GetArgs {
                paths: &paths,
                verify: verify.as_deref(),
                parallel,
                stdin,
                sudo,
            },
        ),
        #[cfg(feature = "trust")]
        Command::Diff {
            left,
            right,
            checksum,
            text,
            stdin,
        } => cmd_sync::run_diff(
            ctx,
            &cmd_sync::DiffArgs {
                left,
                right,
                checksum,
                text,
                stdin,
            },
        ),
        #[cfg(feature = "trust")]
        Command::Sync {
            source,
            destination,
            delete,
            dry_run,
            checksum,
            stdin,
        } => cmd_sync::run_sync(
            ctx,
            &cmd_sync::SyncArgs {
                source,
                destination,
                delete,
                dry_run,
                checksum,
                stdin,
            },
        ),
        #[cfg(feature = "trust")]
        Command::Edit {
            target,
            editor,
            stdin,
        } => cmd_edit::run(
            ctx,
            &cmd_edit::EditArgs {
                target,
                editor,
                stdin,
            },
        ),
        #[cfg(feature = "trust")]
        Command::Transfer(action) if ask_the_window => cmd_ipc::window_transfer(ctx, &action),
        #[cfg(feature = "trust")]
        Command::Transfer(action) => cmd_transfer::run(ctx, action),
        #[cfg(feature = "trust")]
        Command::Sftp {
            host,
            command,
            batch,
            stdin,
            scp,
            sudo,
        } => cmd_sftp::run(
            ctx,
            &cmd_sftp::SftpArgs {
                host,
                command,
                batch,
                stdin,
                scp,
                sudo,
            },
        ),
        #[cfg(feature = "trust")]
        Command::Exec { args } => match emuterra_cli::cmd_exec::parse_args(ctx, &args) {
            Ok(emuterra_cli::cmd_exec::Parsed::Help) => {
                print!("{}", emuterra_cli::cmd_exec::usage());
                emuterra_cli::EXIT_OK
            }
            Ok(emuterra_cli::cmd_exec::Parsed::Args(args)) => {
                emuterra_cli::cmd_exec::run(ctx, &args)
            }
            Err(code) => code,
        },
        #[cfg(feature = "trust")]
        Command::Ssh { args } => match emuterra_cli::cmd_ssh::parse_args(ctx, &args) {
            Ok(emuterra_cli::cmd_ssh::Parsed::Help) => {
                print!("{}", emuterra_cli::cmd_ssh::usage());
                emuterra_cli::EXIT_OK
            }
            Ok(emuterra_cli::cmd_ssh::Parsed::Args(args)) => {
                emuterra_cli::cmd_ssh::run(ctx, args.as_ref())
            }
            Err(code) => code,
        },
        #[cfg(feature = "trust")]
        Command::Run {
            aliases,
            group,
            filter,
            targets,
            jump_host,
            parallel,
            timeout,
            kill_on_failure,
            dry_run,
            stream,
            unified,
            csv,
            command,
        } => {
            // **One display at a time.** The three flags are the three text
            // and record views; `--json` is the CLI's global flag and is
            // refused beside them by the command itself, because the parser
            // cannot see the two together (there is one `--json` in the
            // tree).
            let chosen = [stream, unified, csv].into_iter().filter(|on| *on).count();
            if chosen > 1 {
                eprintln!("✗ {}", emuterra_cli::i18n::t("cmd.main.one-display"));
                emuterra_cli::EXIT_USAGE
            } else {
                let mode = if csv {
                    cmd_run::Mode::Csv
                } else if unified {
                    cmd_run::Mode::Unified
                } else if stream {
                    cmd_run::Mode::Stream
                } else if ctx.json {
                    // `--json` is the CLI's global flag; beside the run it is
                    // the run's record view.
                    cmd_run::Mode::Json
                } else {
                    cmd_run::Mode::Stream
                };
                let args = cmd_run::RunArgs {
                    aliases,
                    group,
                    filter,
                    targets_file: targets,
                    jump_host,
                    parallel,
                    timeout_s: timeout,
                    kill_on_failure,
                    dry_run,
                    mode,
                    command,
                };
                cmd_run::run(ctx, &args)
            }
        }
    }
}

/// The program's body, with the **settings reader** as a parameter.
///
/// The reader is a parameter so that the test can prove what the **version**
/// does not do: a reader that panics is a reader that was not called, and the
/// version path must not call it (`the_version_reads_nothing`).
fn run(
    args: Vec<std::ffi::OsString>,
    read_settings: &dyn Fn(&Ctx) -> Option<emuterra_session::Settings>,
) -> ExitCode {
    // A closed stdout pipe (`| head`) ends the process quietly, as in coreutils.
    emuterra_ptyx::restore_default_sigpipe();
    // The `--json` failure contract: with `--json` a failure is one
    // `{"error":{"code","message"}}` object on stdout with the same exit code.
    // It is switched on **here**, before the parse, so a usage fault is
    // covered too.
    let json_requested = args
        .iter()
        .skip(1)
        .take_while(|a| a.as_os_str() != "--")
        .any(|a| a.as_os_str() == "--json");
    emuterra_cli::set_json_errors(json_requested);
    // The **version is answered before anything is read**.
    //
    // The version line is not a sentence of the catalogue and the settings
    // file has nothing to say about it: a program that answers `--version`
    // must not read the settings, must not parse the catalogue, must not
    // touch the credential store and must not look for the window's socket.
    // That is not a nicety — it is what makes `emt --version` the fast
    // way to ask what the program is, and the fast way is the one a script
    // and a person both use.
    if let Some(code) = version_start(&args) {
        return code;
    }
    // The **catalogue before the parse**: `--help` is a sentence a person
    // reads, and it is printed while the arguments are parsed — so the
    // catalogue has to be in place before the parse. The language is the one
    // the settings name, as in the window.
    //
    // The settings that named it are **handed back**: the file is read once
    // for one command, not once before the parse and once after it.
    let stdout_is_terminal = emuterra_cli::pager::stdout_is_a_terminal();
    let fast_hosts_cli = piped_json_hosts_cli(&args, stdout_is_terminal);
    let defer_hosts_settings = fast_hosts_cli.is_some();
    let settings_before_parse = if defer_hosts_settings {
        None
    } else {
        emuterra_cli::i18n::install_before_parse_with(&args, read_settings)
    };
    // The command's own sentences come from the catalogue: the program's, the
    // flags' and the subcommands'. The ordinary path builds the full tree so
    // its sentences can be installed before clap reads them. The exact JSON
    // inventory shortcut above has no help text to localise.
    let history_line = if defer_hosts_settings {
        String::new()
    } else {
        args.iter()
            .skip(1)
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let cli = match fast_hosts_cli {
        Some(cli) => cli,
        None => {
            let mut command = Cli::command();
            // The tree's sentences are the **help's** sentences: the walk that
            // asks the catalogue for them runs only when help will be printed.
            if help_is_asked_for(&args) {
                command = emuterra_cli::i18n::localise_command(command);
            }
            match command.try_get_matches_from(args) {
                Ok(matches) => match Cli::from_arg_matches(&matches) {
                    Ok(c) => c,
                    Err(e) => return usage_fault(e, json_requested),
                },
                Err(e) => return usage_fault(e, json_requested),
            }
        }
    };
    let skip_settings = defer_hosts_settings && piped_json_hosts(&cli, stdout_is_terminal);
    #[cfg_attr(not(feature = "trust"), allow(unused_variables))]
    let ask_the_window = cli.window;
    let paths = emuterra_cli::paths();
    let settings_path = cli.config.clone().or_else(|| Some(paths.settings_file()));
    let bookmarks_path = if defer_hosts_settings {
        None
    } else {
        cli.bookmarks
            .clone()
            .or_else(|| Some(paths.bookmarks_file()))
    };

    let ctx = Ctx {
        json: cli.json,
        ssh_config: cli.ssh_config,
        settings_path,
        bookmarks_path,
        vault_path: cli.vault.clone(),
        profile: cli.profile.clone(),
        quiet: cli.quiet,
        verbose: cli.verbose,
        yes: cli.yes,
        timeout: cli.timeout,
        color: color_choice(&cli.color),
    };

    // The **crash reporter**: a panic writes a file the person can send to
    // somebody else, and the file holds **no home path** and **no host
    // name**.
    //
    // **Nothing is sent.** The file stays on this machine; sending it is a
    // separate, explicit act (`telemetry.crash_reports`, `off` by default).
    //
    // The hook is behind the `trust` feature, because the crash module is
    // `emuterra-core`'s and the **fast** build of the command line does not
    // link that crate. The shipped build has the feature.
    #[cfg(feature = "trust")]
    {
        let mut redactor = emuterra_core::crash::Redactor::new();
        redactor.hide_configured_hosts(
            ctx.ssh_config
                .clone()
                .unwrap_or_else(|| paths.ssh_config_file()),
        );
        let build = emuterra_core::crash::BuildInfo::new(
            env!("CARGO_PKG_VERSION"),
            emuterra_cli::build_info::GIT_SHA,
        );
        if let Err(e) = emuterra_core::crash::install(&paths.crashes_dir(), build, redactor) {
            eprintln!(
                "{}",
                emuterra_cli::i18n::t_with("cmd.main.crash-reporter", &[("why", &e.to_string())])
            );
        }
    }

    // `--verbose` says which settings file and which profile are in use. It is
    // **here** and not in the loader: the loader is a library function, and a
    // library that prints is a library that cannot be tested.
    if ctx.verbose && !ctx.quiet {
        if let Some(path) = &ctx.settings_path {
            eprintln!(
                "{}",
                emuterra_cli::i18n::t_with(
                    "cmd.main.settings",
                    &[("file", &path.display().to_string())]
                )
            );
        }
        if let Some(profile) = &ctx.profile {
            eprintln!(
                "{}",
                emuterra_cli::i18n::t_with("cmd.main.profile", &[("profile", profile)])
            );
        }
    }

    // The profile is checked **once**, here, so that every command answers a
    // profile that is not there the same way — with exit `8` and the names of
    // the profiles that are. The check goes through **the one loader**
    // (`Ctx::settings_lenient`), so it reads the file the same way every
    // other read does; and it happens only when a profile was named, so that
    // a command that never looks at the settings does not read them.
    if ctx.profile.is_some() {
        if let Err(e) = ctx.settings_lenient() {
            let code = emuterra_cli::settings_fault(&e);
            return ExitCode::from(code);
        }
    }

    // The catalogue the person's settings name, installed **before any command
    // prints**. The command line's own messages are English today; installing
    // here is what makes `ui.language` one decision for the whole program and
    // keeps a command added later from inventing a second language. The override
    // directory is `i18n/` beside the settings file, as in the window.
    //
    // The settings are the ones read **before the parse** — the same file, the
    // same profile — so the file is read **once** for one command.
    let settings = if skip_settings {
        None
    } else {
        settings_before_parse.or_else(|| read_settings(&ctx))
    };
    if let Some(settings) = &settings {
        emuterra_session::i18n::install_from_settings(settings, Some(&paths.i18n_dir()));
    }

    // A command with no JSON form says so **once**, on stderr: a script that
    // asked for JSON must not wait for a document that never comes.
    if ctx.json {
        let name = match &cli.command {
            #[cfg(feature = "trust")]
            Command::Exec { .. } => Some("exec"),
            #[cfg(feature = "trust")]
            Command::Ssh { .. } => Some("ssh"),
            #[cfg(feature = "trust")]
            Command::Edit { .. } => Some("edit"),
            Command::Launch { .. } => Some("launch"),
            _ => None,
        };
        if let Some(name) = name {
            if !ctx.quiet {
                eprintln!(
                    "{}",
                    emuterra_cli::i18n::t_with("cmd.main.no-json-form", &[("name", name)])
                );
            }
        }
    }

    // The **one place** the `--json` failure contract is applied: the commands
    // print their faults as plain text (`eprintln!`), and when the command
    // exits non-zero having written nothing to stdout, the text it wrote
    // becomes the object `{"error":{"code","message"}}` on stdout with the same
    // exit code. The plain text still reaches stderr (a tee, not a capture).
    // The interactive or long-running commands are not teed: a pipe in place of
    // their terminal would change what they do.
    let tees = ctx.json && emuterra_cli::json_errors() && !is_interactive(&cli.command);
    let (tee_out, tee_err) = if tees {
        (
            emuterra_ptyx::FdTee::start(1),
            emuterra_ptyx::FdTee::start(2),
        )
    } else {
        (None, None)
    };

    let code = dispatch(cli.command, &ctx, ask_the_window);

    // The **history**: the command is recorded **after** it ran, so that a
    // command that failed is in the history too — a person wants to see what
    // failed.
    emuterra_cli::history::record(&ctx, &history_line);

    if let (Some(out), Some(err)) = (tee_out, tee_err) {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        let wrote_stdout = !out.finish().is_empty();
        let text = String::from_utf8_lossy(&err.finish()).into_owned();
        if code != EXIT_OK && !wrote_stdout {
            let message = if text.trim().is_empty() {
                format!("the command failed (exit {code})")
            } else {
                text
            };
            println!("{}", emuterra_cli::json_error(code, &message));
        }
    }

    // The **catalogue's** own gap: a key that **no** catalogue has is shown
    // as the key itself, and the guide promises that the program **says so**,
    // naming the key — so a missing translation is a fact a person can act on
    // and not a silent change of language.
    //
    // The sentence goes to **stderr**, so a script that reads stdout is not
    // disturbed, and `--quiet` silences it like every other note.
    if !ctx.quiet {
        if let Some(note) = emuterra_session::i18n::fallback_note() {
            eprintln!("{note}");
        }
    }

    ExitCode::from(code)
}

/// The commands that talk to a terminal or run until they are stopped: their
/// output is not teed for the `--json` failure contract.
fn is_interactive(command: &Command) -> bool {
    // `mcp` exists only in a build with the `ai` feature, and a `cfg` cannot sit
    // inside an or-pattern.
    #[cfg(feature = "ai")]
    if matches!(command, Command::Mcp { .. }) {
        return true;
    }
    // The same for the commands that need the `trust` feature.
    #[cfg(feature = "trust")]
    if matches!(
        command,
        Command::Exec { .. }
            | Command::Ssh { .. }
            | Command::Edit { .. }
            | Command::Askpass { .. }
            | Command::Sftp { .. }
            | Command::Tunnel(cmd_tunnel::TunnelAction::Start { .. })
    ) {
        return true;
    }
    matches!(
        command,
        Command::Launch { .. }
            | Command::Daemon { .. }
            | Command::Serial(_)
            | Command::Completions { .. }
            | Command::Shim { .. }
    )
}

/// The word of `--color` and the value it means.
///
/// The parser has already refused every word that is not one of the three
/// (`PossibleValuesParser`), so the fallback is the **default** and not an
/// error: a value that cannot be there is not a fault the command has to
/// answer.
fn color_choice(word: &str) -> ColorChoice {
    match word {
        "always" => ColorChoice::Always,
        "never" => ColorChoice::Never,
        _ => ColorChoice::Auto,
    }
}

fn version(ctx: &Ctx) -> u8 {
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string(&emuterra_cli::build_info::version_json()).unwrap_or_default()
        );
    } else {
        println!("{}", emuterra_cli::build_info::version_line());
    }
    EXIT_OK
}

/// A fault message, but **without the value** of the unknown argument.
///
/// Measured on `clap` 4.6.7: `emt bookmark add web --password-save hunter2`
/// gives on `stderr`
///
/// ```text
/// error: unexpected argument 'hunter2' found
/// ```
///
/// So the parser **unmasks** the value the user passed by mistake. That is
/// exactly the path a password would end up on screen by (and in the
/// `scrollback`, and in the output of CI steps, and in a terminal capture). Since
/// `emt secret set` is the command that will read the password, that surface
/// has to be closed **before** the command exists.
///
/// Why only arguments **without** a leading `-`: an argument that starts with a
/// dash is a flag name, and the user needs that to fix a typo (`--grup` for
/// `--group`). A bare token where nothing fits is not a flag name — that is a
/// value, and that is exactly where the user pastes the password when they forget
/// that the secret goes in on `stdin`. The flag name stays in the message, the
/// value does not.
///
/// `None` means "let clap print its own message" — `--help`, `--version` and
/// everything else go through `Error::print`, because `clap` itself knows where
/// what goes (`--help` on stdout) and that decision should not be duplicated.
fn redaction_of_unknown_argument(e: &clap::Error) -> Option<String> {
    use clap::error::{ContextKind, ContextValue, ErrorKind};

    if e.kind() != ErrorKind::UnknownArgument {
        return None;
    }
    let Some(ContextValue::String(arg)) = e.get(ContextKind::InvalidArg) else {
        return None;
    };
    if arg.starts_with('-') {
        return None;
    }
    let usage = e
        .get(ContextKind::Usage)
        .map(std::string::ToString::to_string)
        .unwrap_or_default();
    Some(format!(
        "✗ unexpected value on the command line (not shown: command lines end up in \
         shell history and in `ps` output)\n{usage}\n  \
         run the same command with --help for the accepted arguments\n"
    ))
}

#[cfg(test)]
mod tests {
    //! The **default** build has no transfer command.
    //!
    //! The transfer commands are behind the `trust` feature, and a build
    //! without the feature does not have them **at all** — its help does not
    //! advertise them and the parser calls them unknown. This is the half of
    //! the claim that the integration test in `tests/transfer.rs` cannot make:
    //! that test runs in the build **with** the feature and checks the source,
    //! and this one runs in the build **without** it and checks the command
    //! tree itself.

    use clap::{CommandFactory, Parser};

    use super::Cli;

    /// The **version** reads nothing at all — not the settings, not the
    /// catalogue, not the credential store, not the window's socket.
    ///
    /// The reader is handed in as a **parameter** (`run`), and the reader in
    /// this test **panics**: a reader that was not called cannot panic, and a
    /// reader that was called takes the test down. So the test is green only
    /// while the version is answered **before** the settings are read.
    ///
    /// The integration test in `tests/cli.rs` is the other half: it runs the
    /// real binary and says what a person sees.
    #[test]
    fn the_version_reads_nothing() {
        let args: Vec<std::ffi::OsString> = vec![
            std::ffi::OsString::from("emt"),
            std::ffi::OsString::from("--version"),
        ];
        let code = super::run(args, &|_| panic!("the version read the settings"));
        assert_eq!(
            code,
            std::process::ExitCode::from(super::EXIT_OK),
            "the version exits 0 — and it read nothing on the way"
        );
    }

    /// The **names** of the commands this build has.
    fn command_names() -> Vec<String> {
        Cli::command()
            .get_subcommands()
            .map(|command| command.get_name().to_string())
            .collect()
    }

    /// The clap tree is **localised** only when the help is going to be
    /// printed.
    ///
    /// The walk asks the catalogue for about six hundred sentences, and a
    /// command that prints its own answer never shows them: the sentences are
    /// the help's sentences. This test is the decision itself — the arguments
    /// that ask for the help, and the ones that do not.
    #[test]
    fn the_tree_is_localised_for_the_help_only() {
        let asked = |args: &[&str]| {
            let args: Vec<std::ffi::OsString> =
                args.iter().map(|a| std::ffi::OsString::from(*a)).collect();
            super::help_is_asked_for(&args)
        };
        assert!(asked(&["emt", "--help"]), "the root's help");
        assert!(asked(&["emt", "-h"]), "the root's help, short");
        assert!(asked(&["emt", "show", "--help"]), "a command's help");
        assert!(asked(&["emt", "hosts", "-h"]), "a command's help, short");
        assert!(asked(&["emt", "help"]), "the help subcommand");
        assert!(!asked(&["emt", "hosts", "--json"]), "a command");
        assert!(!asked(&["emt", "show", "web-1"]), "a command with a value");
        assert!(
            !asked(&["emt", "config", "get", "ui.theme"]),
            "a command with a value that is not the help"
        );
    }

    #[test]
    fn only_a_piped_unfiltered_json_hosts_command_skips_settings() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from(args.iter().copied())
                .unwrap_or_else(|error| panic!("could not parse fixture CLI: {error}"))
        };
        assert!(super::piped_json_hosts(
            &parse(&["emt", "hosts", "--json"]),
            false
        ));
        assert!(!super::piped_json_hosts(
            &parse(&["emt", "hosts", "--json", "--filter", "db"]),
            false
        ));
        assert!(!super::piped_json_hosts(
            &parse(&["emt", "hosts", "--json", "--profile", "work"]),
            false
        ));
        assert!(!super::piped_json_hosts(
            &parse(&["emt", "hosts", "--json"]),
            true
        ));
        let raw = |args: &[&str], terminal| {
            let args: Vec<std::ffi::OsString> = args
                .iter()
                .map(|arg| std::ffi::OsString::from(*arg))
                .collect();
            super::piped_json_hosts_args(&args, terminal)
        };
        assert!(raw(
            &["emt", "hosts", "--ssh-config", "fixture", "--json"],
            false
        ));
        let fast = |args: &[&str]| {
            let args: Vec<std::ffi::OsString> = args
                .iter()
                .map(|arg| std::ffi::OsString::from(*arg))
                .collect();
            super::piped_json_hosts_cli(&args, false)
        };
        assert!(matches!(
            fast(&["emt", "hosts", "--ssh-config", "fixture", "--json"]),
            Some(super::Cli {
                json: true,
                ssh_config: Some(path),
                command: super::Command::Hosts {
                    query: None,
                    filter: None,
                    all: false
                },
                ..
            }) if path == std::path::Path::new("fixture")
        ));
        assert!(fast(&["emt", "hosts", "--ssh-config=fixture", "--json"]).is_some());
        assert!(fast(&["emt", "hosts", "--json", "--json"]).is_none());
        assert!(!raw(&["emt", "hosts", "--json", "--filter", "db"], false));
        assert!(!raw(&["emt", "hosts", "--json", "--nonsense"], false));
        assert!(!raw(&["emt", "hosts", "--json"], true));
    }

    #[cfg(not(feature = "trust"))]
    #[test]
    fn the_default_build_has_no_transfer_command() {
        let names = command_names();
        for command in ["put", "get", "transfer", "sftp", "sync", "diff", "edit"] {
            assert!(
                !names.iter().any(|name| name == command),
                "the default build must not have `{command}`: {names:?}"
            );
        }
    }

    #[cfg(feature = "trust")]
    #[test]
    fn the_shipped_build_has_the_transfer_commands() {
        let names = command_names();
        for command in ["put", "get", "transfer", "sftp", "sync", "diff", "edit"] {
            assert!(
                names.iter().any(|name| name == command),
                "the build with the `trust` feature must have `{command}`: {names:?}"
            );
        }
    }

    /// The **default** build has no `exec`.
    ///
    /// The same claim the transfer commands make (above), for the same reason:
    /// `exec` opens a connection, so it needs the SSH stack and the credential
    /// store, and a build without the `trust` feature does not have them. A
    /// command that exists and cannot do what it says is worse than a command
    /// that is not there — the parser's "unrecognized subcommand" is an
    /// honest answer, and the help does not advertise what is not built.
    #[cfg(not(feature = "trust"))]
    #[test]
    fn the_default_build_has_no_exec_command() {
        let names = command_names();
        assert!(
            !names.iter().any(|name| name == "exec"),
            "the default build must not have `exec`: {names:?}"
        );
    }

    #[cfg(feature = "trust")]
    #[test]
    fn the_shipped_build_has_the_exec_command() {
        let names = command_names();
        assert!(
            names.iter().any(|name| name == "exec"),
            "the build with the `trust` feature must have `exec`: {names:?}"
        );
    }

    /// The **default** build has no `run`.
    ///
    /// `run` opens connections and reads the credential store, so it needs
    /// the SSH stack — and a build without the `trust` feature does not have
    /// it. The command is **not there at all**: the help does not advertise
    /// it and the parser calls it an unknown subcommand, which is an honest
    /// answer.
    #[cfg(not(feature = "trust"))]
    #[test]
    fn the_default_build_has_no_run_command() {
        let names = command_names();
        assert!(
            !names.iter().any(|name| name == "run"),
            "the default build must not have `run`: {names:?}"
        );
    }

    /// **The shipped build has `run`** — the other half of the same claim.
    #[cfg(feature = "trust")]
    #[test]
    fn the_shipped_build_has_the_run_command() {
        let names = command_names();
        assert!(
            names.iter().any(|name| name == "run"),
            "the build with the `trust` feature must have `run`: {names:?}"
        );
    }

    /// **The default build has no AI commands at all**.
    ///
    /// The `ai` feature carries the AI's crate — the providers, the HTTP
    /// client and the store — and the fast CLI must stay fast. So a build
    /// without the feature does not have the commands **at all**: the help
    /// does not advertise them and the parser calls them unknown. That is the
    /// same rule the `trust` commands obey, and this is the half of the claim
    /// an integration test in the build **with** the feature cannot make.
    #[cfg(not(feature = "ai"))]
    #[test]
    fn the_default_build_has_no_ai_commands() {
        let names = command_names();
        for command in ["ai", "mcp"] {
            assert!(
                !names.iter().any(|name| name == command),
                "the default build must not have `{command}`: {names:?}"
            );
        }
    }

    /// **The shipped build has the AI commands** — the other half.
    #[cfg(feature = "ai")]
    #[test]
    fn the_shipped_build_has_the_ai_commands() {
        let names = command_names();
        for command in ["ai", "mcp"] {
            assert!(
                names.iter().any(|name| name == command),
                "the build with the `ai` feature must have `{command}`: {names:?}"
            );
        }
    }

    /// The **default build has no `askpass`**.
    ///
    /// The command needs the echo guard (`emuterra-ptyx`) and the IPC client,
    /// and a build without the `trust` feature does not have them — so it does
    /// not have the command at all: the help does not advertise it and the
    /// parser calls it unknown.
    #[cfg(not(feature = "trust"))]
    #[test]
    fn the_default_build_has_no_askpass_command() {
        let names = command_names();
        assert!(
            !names.iter().any(|name| name == "askpass"),
            "the default build must not have `askpass`: {names:?}"
        );
    }

    /// **The shipped build has `askpass`** — the other half.
    #[cfg(feature = "trust")]
    #[test]
    fn the_shipped_build_has_the_askpass_command() {
        let names = command_names();
        assert!(
            names.iter().any(|name| name == "askpass"),
            "the build with the `trust` feature must have `askpass`: {names:?}"
        );
    }

    /// **The default build has no `macro`**.
    ///
    /// The macro commands are behind the `trust` feature — `macro` opens
    /// connections or reads the credential store — so a build without the
    /// feature does not have the command **at all**: the help does not
    /// advertise it and the parser calls it unknown.
    #[cfg(not(feature = "trust"))]
    #[test]
    fn the_default_build_has_no_macro_command() {
        let names = command_names();
        assert!(
            !names.iter().any(|name| name == "macro"),
            "the default build must not have `macro`: {names:?}"
        );
    }

    /// **The shipped build has `macro`** — the other half.
    #[cfg(feature = "trust")]
    #[test]
    fn the_shipped_build_has_the_macro_command() {
        let names = command_names();
        assert!(
            names.iter().any(|name| name == "macro"),
            "the build with the `trust` feature must have `macro`: {names:?}"
        );
    }

    /// **The default build has no `tunnel`**.
    ///
    /// A tunnel opens a connection and reads the credential store, so the
    /// command needs the `trust` feature — and a build without the feature
    /// does not have the command **at all**: the help does not advertise it
    /// and the parser calls it an unknown subcommand, which is an honest
    /// answer.
    #[cfg(not(feature = "trust"))]
    #[test]
    fn the_default_build_has_no_tunnel_command() {
        let names = command_names();
        assert!(
            !names.iter().any(|name| name == "tunnel"),
            "the default build must not have `tunnel`: {names:?}"
        );
    }

    /// **The shipped build has `tunnel`** — the other half.
    #[cfg(feature = "trust")]
    #[test]
    fn the_shipped_build_has_the_tunnel_command() {
        let names = command_names();
        assert!(
            names.iter().any(|name| name == "tunnel"),
            "the build with the `trust` feature must have `tunnel`: {names:?}"
        );
    }

    /// **The doctor is in every build**.
    ///
    /// It reads the paths and the settings and **not** the credential store,
    /// so the fast build — the one without the keyring — can answer it. This
    /// is the half of the claim the integration test in `tests/doctor.rs`
    /// cannot make: that test runs in the build **with** the feature, and
    /// this one asks the command tree of the build **without** it.
    #[test]
    fn every_build_has_the_doctor() {
        let names = command_names();
        for command in ["doctor", "diagnostics", "version"] {
            assert!(
                names.iter().any(|name| name == command),
                "every build must have `{command}`: {names:?}"
            );
        }
    }
}
