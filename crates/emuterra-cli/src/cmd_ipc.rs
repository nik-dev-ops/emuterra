//! `emt open`, `emt tabs`, `emt close`, `emt broadcast` and
//! `emt daemon` — the **command line's half** of the IPC.
//!
//! # What these commands are
//!
//! The **socket** is how a second program tells a running window to open a tab, close
//! one, write into its panes and quit.
//!
//! | command | what it says to the window |
//! |---|---|
//! | `open HOST…` | `OpenTab { hosts, layout, focus, title }` |
//! | `session run SESSION -- CMD` | `RunInSession { session, command, timeout_ms }` |
//! | `session screen SESSION` | `ReadScreen { session }` |
//! | `session key SESSION KEY` | `SendKey { session, key }` |
//! | `session wait SESSION` | `WaitOutput { session, pattern, quiet_ms, timeout_ms }` |
//! | `tabs` | `ListTabs` |
//! | `close ID` | `CloseTab { id }` |
//! | `broadcast --all\|--tab ID TEXT` | `Broadcast { target, text }` |
//! | `macro play NAME [--tab ID]` | `PlayMacro { name, tab }` |
//!
//! `daemon` speaks **no** protocol: it starts `emuterra-gui` and detaches it.
//!
//! # The three rules this module keeps
//!
//! 1. **The request's id is unique per request.**
//!    3) — that is what makes a **retry** safe. But the table is **shared by
//!    every client of the socket**, and a client's own counter starts at one
//!    in **every process**: two `emt open` runs would both carry the id
//!    `1`, and the second one would be answered with the **first** one's
//!    answer — and would open **no tab at all**. So the id here is
//!    [`emuterra_ipc::unique_request_id`], and a **retry** of the same request
//!    reuses it (which is what makes the retry safe).
//! 2. **A request that acts twice never does.** Every call carries the same
//!    id through all of its attempts, so a timeout that was really a lost
//!    answer is retried into the dedup table and not into a second tab.
//! 3. **No window is exit `9`, and it is a sentence.**
//!
//! # The window that is not there
//!
//! What `emt open` does when no window runs is **its own question**, and
//! it has **its own key**: `cli.open_spawns` (new, `true`). With it on, the
//! window is started (`emuterra-gui`, detached) and the request is retried
//! once the socket answers; with it off, the command answers exit `9` and
//! says that no window is running.
//!
//! The **spawner** is a **trait** and not a call, because a test must not
//! start a window: the test's own spawner counts the attempts, and the
//! product's spawner starts the binary.
//!
//! # What is **not** here
//!
//! * **No secret is ever printed.** None of these five commands carries one,
//!   and the protocol's one command that does (`SecretPrompt`) is the
//!   `askpass` command's.
//! * **The interrupt never reaches everybody.** `Ctrl+C` over the socket goes to the
//!   **one** pane the keyboard is in — the window's own rule, and this module does not
//!   have a second one.
//! * **The window's own paths are the window's.** The socket is named by
//!   `cli.ipc_path` and the session crate's `Paths`; this module reads both
//!   and names neither.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use emuterra_ipc::{
    Answer, Client, Command as IpcCommand, Endpoint, ErrorCode, IpcError, Response, ResponseData,
};
use emuterra_session::{IpcSettings, Paths, Settings};
use serde_json::Value;

use crate::{
    Ctx, Output, EXIT_CONFIG, EXIT_GENERAL, EXIT_NOT_FOUND, EXIT_NO_INSTANCE, EXIT_OK, EXIT_USAGE,
};

/// The layouts a tab may be opened in.
///
/// The window's own three shapes: a split **v**ertically, a split
/// **h**orizontally and a **quad**. The list is here so that the command line
/// can refuse a layout the window would refuse too — a client that asked for
/// a layout and got none cannot tell it apart from a window that ignored it.
pub const LAYOUTS: [&str; 3] = ["v", "h", "quad"];

/// How long the command waits for a window that is **starting**.
///
/// The window is a program with a display to open, and a machine that is
/// busy takes its time; the bound is generous and it is a bound all the same,
/// because a command that waits for ever is a command a script cannot leave.
const SPAWN_WAIT: Duration = Duration::from_secs(20);

/// How often the waiting commands ask the window again.
///
/// **Short**, because the window's list is the only thing there is to watch
/// (see [`wait_for_the_tabs`]): a tab that is closed quickly must still be
/// **seen** while it is open.
const POLL: Duration = Duration::from_millis(20);

/// How long a tab may take to **appear** after the window accepted the
/// request.
///
/// The window answers `OpenTab` as soon as the connection is **started**; the
/// tab is there when the connection is **made**, and a slow host takes its
/// time. After this bound the command says that the tab did not open.
const APPEAR_WAIT: Duration = Duration::from_secs(60);

/// How long the command waits for the **other** tabs of a request that named
/// several hosts, after the last one appeared.
///
/// A host whose connection fails never gets a tab, and a command that waited
/// for one for ever would be a command nobody can leave.
const GRACE: Duration = Duration::from_secs(5);

/// The arguments of `emt open`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenArgs {
    /// The hosts to open — their **aliases**.
    pub hosts: Vec<String>,
    /// Whether the command waits until the tab is closed.
    pub wait: bool,
    /// The layout of the new tab (`v`, `h` or `quad`).
    pub layout: Option<String>,
    /// A title for the new tab
    pub title: Option<String>,
    /// Whether the new tab takes the focus.
    pub focus: bool,
    /// Open a **new window** of the running process with a fresh local shell instead of a tab
    /// (`--new-window`).
    pub new_window: bool,
}

/// How the window is started when **no** window runs.
///
/// A trait and not a call, because a test must not start a window: the
/// test's own spawner counts the attempts, and the product's spawner starts
/// the binary.
pub trait Spawner {
    /// Starts the window and hands back its **pid**.
    ///
    /// `Err` is a sentence about why the window could not be started.
    fn spawn(&mut self) -> Result<u32, String>;
}

/// The **real** spawner: the `emuterra-gui` binary, detached.
///
/// The program is looked for **next to this one** first and on the `PATH`
/// after that: an installation puts the two binaries in the same directory,
/// and a person who put Emuterra on the `PATH` has put the window there too.
#[derive(Clone, Copy, Debug, Default)]
pub struct GuiSpawner;

impl Spawner for GuiSpawner {
    fn spawn(&mut self) -> Result<u32, String> {
        let program = the_window_program()?;
        let mut command = std::process::Command::new(&program);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // **Detached**: the window is not this command's child in any way that
        // matters — a `Ctrl+C` at this shell must not reach it, and this
        // command's exit must not close it.
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // `DETACHED_PROCESS` and `CREATE_NEW_PROCESS_GROUP` — the window's
            // own group, so that a `Ctrl+C` at this console does not reach it.
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        }
        let child = command
            .spawn()
            .map_err(|e| format!("the window could not be started: {e}"))?;
        Ok(child.id())
    }
}

/// The `emuterra-gui` program, and where it was found.
fn the_window_program() -> Result<PathBuf, String> {
    let name = if cfg!(windows) {
        "emuterra-gui.exe"
    } else {
        "emuterra-gui"
    };
    // **Next to this program**: the two binaries of one installation.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    // **On the PATH**: a person who put Emuterra there put the window there.
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(format!(
        "the `{name}` program was not found next to this one nor on the PATH"
    ))
}

/// The running window, over the IPC socket.
struct Window {
    client: Client,
}

impl Window {
    /// The window this program's settings name.
    ///
    /// The settings are read through the **lenient** loader: a settings file
    /// that exists and cannot be read is not a reason to refuse a request —
    /// the person asked for a tab, and the defaults name a socket like any
    /// other file.
    fn of(ctx: &Ctx, settings: &Settings) -> Self {
        let paths = Paths::resolve();
        let ipc = IpcSettings::from_settings(&paths, settings);
        let endpoint = Endpoint::resolve(settings.str_or_default("cli.ipc_path"), &ipc.socket);
        let timeout = ctx
            .timeout
            .map(Duration::from_millis)
            .unwrap_or_else(|| ipc.timeout());
        Window {
            client: Client::new(endpoint, timeout, ipc.retries, ipc.max_message_bytes),
        }
    }

    /// Sends a command **with the id of the request**.
    ///
    /// The id is the caller's, and it is the **same** for every attempt: a
    /// retry that carries a new id would be a second request and not a retry.
    fn call(&mut self, id: u64, command: IpcCommand) -> Result<Answer, IpcError> {
        self.client.call_with_id(id, command)
    }
}

/// Whether **a window is running** and answers.
///
/// The question is asked with a `Ping` and a **short** timeout: the fact is
/// "is anybody there", and a window that is not there must not make the
/// caller wait for the whole client timeout.
pub fn a_window_runs(ctx: &Ctx) -> bool {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let paths = Paths::resolve();
    let ipc = IpcSettings::from_settings(&paths, &settings);
    let endpoint = Endpoint::resolve(settings.str_or_default("cli.ipc_path"), &ipc.socket);
    let mut client = Client::new(
        endpoint,
        Duration::from_millis(1000),
        0,
        ipc.max_message_bytes,
    );
    matches!(
        client.call(IpcCommand::Ping),
        Ok(answer) if matches!(answer.response, Response::Ok(_))
    )
}

/// Whether the failure means **no window answered**.
fn no_window_answered(error: &IpcError) -> bool {
    matches!(error, IpcError::Io(_) | IpcError::Timeout { .. })
}

/// The value of an answer, or the fault it carries.
fn value_of(answer: &Answer) -> Result<Value, (ErrorCode, String)> {
    match &answer.response {
        Response::Ok(ResponseData::Json(value)) => Ok(value.clone()),
        // The window answered with a secret: the command asked for no secret,
        // and an answer that is not the answer is refused rather than shown.
        Response::Ok(ResponseData::Secret(_)) => Err((
            ErrorCode::Internal,
            "the window answered with something that is not an answer".to_string(),
        )),
        Response::Err { code, message } => Err((code.clone(), message.clone())),
    }
}

/// The exit code of a fault the window reported.
///
/// The code is chosen from the window's **kind** of failure and not from the
/// English of its message: "there is no such tab" is `5`, and everything
/// else is `1`.
fn exit_of(code: &ErrorCode) -> u8 {
    match code {
        ErrorCode::NotFound => EXIT_NOT_FOUND,
        ErrorCode::Version => EXIT_CONFIG,
        _ => EXIT_GENERAL,
    }
}

// ---------------------------------------------------------------------------
// `emt open`
// ---------------------------------------------------------------------------

/// `emt open HOST…` — what the binary calls.
pub fn open(ctx: &Ctx, args: &OpenArgs) -> u8 {
    open_with(ctx, args, &mut GuiSpawner).print()
}

/// The same, without printing — the shape a test reads.
pub fn open_output(ctx: &Ctx, args: &OpenArgs) -> Output {
    open_with(ctx, args, &mut GuiSpawner)
}

/// The same, with the spawner handed in — the shape a test drives.
pub fn open_with(ctx: &Ctx, args: &OpenArgs, spawner: &mut dyn Spawner) -> Output {
    open_inner(ctx, args, Some(spawner))
}

/// Opens a tab in the window that is **already running**.
///
/// The command does **not** start a window: `emt open` does that (with
/// `cli.open_spawns`), and a command that opened a window behind the
/// person's back would be a second way of saying the same thing. This is the
/// path `emt ssh --gui` takes.
pub fn open_in_the_running_window(ctx: &Ctx, args: &OpenArgs) -> Output {
    open_inner(ctx, args, None)
}

/// The `open` command, with the spawner optional.
fn open_inner(ctx: &Ctx, args: &OpenArgs, spawner: Option<&mut dyn Spawner>) -> Output {
    if args.hosts.is_empty() && !args.new_window {
        return Output::fault(
            "✗ no host was named\n  `emt open HOST…` opens a tab for each host\n",
            EXIT_USAGE,
        );
    }
    if let Some(layout) = args.layout.as_deref() {
        if !LAYOUTS.contains(&layout.trim().to_ascii_lowercase().as_str()) {
            return Output::fault(
                format!("✗ {layout} is not a layout this build knows\n  it is v, h or quad\n"),
                EXIT_USAGE,
            );
        }
    }
    let settings = ctx.settings_lenient().unwrap_or_default();
    let id = emuterra_ipc::unique_request_id();
    let command = if args.new_window {
        IpcCommand::NewWindow
    } else {
        IpcCommand::OpenTab {
            hosts: args.hosts.clone(),
            layout: args.layout.clone(),
            focus: args.focus,
            title: args.title.clone(),
        }
    };

    // The tabs that are open **now**: the ones this request opens are the
    // ones that are not in this set.
    let before = tab_ids(ctx, &settings);

    let mut window = Window::of(ctx, &settings);
    let answer = match window.call(id, command.clone()) {
        Ok(answer) => answer,
        Err(error) if no_window_answered(&error) => {
            // **No window.** What happens now is `cli.open_spawns`'s decision
            // — and the command's own: a command that opens a tab in a window
            // it did not start does not start one either.
            let Some(spawner) = spawner else {
                return Output::fault(
                    "✗ no Emuterra window is running\n  \
                     `emt open` starts one; this command does not\n",
                    EXIT_NO_INSTANCE,
                );
            };
            if !settings.bool_or_default("cli.open_spawns") {
                return Output::fault(
                    "✗ no Emuterra window is running\n  \
                     `cli.open_spawns` is off, so the command does not start one\n",
                    EXIT_NO_INSTANCE,
                );
            }
            if let Err(why) = spawner.spawn() {
                return Output::fault(
                    format!(
                        "✗ no Emuterra window is running, and none could be started\n  {why}\n"
                    ),
                    EXIT_NO_INSTANCE,
                );
            }
            match wait_for_the_window(ctx, &settings, id, command) {
                Ok(answer) => answer,
                Err(why) => return Output::fault(format!("✗ {why}\n"), EXIT_NO_INSTANCE),
            }
        }
        Err(error) => {
            return Output::fault(
                format!("✗ the window could not be asked: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };

    let value = match value_of(&answer) {
        Ok(value) => value,
        Err((code, message)) => {
            return Output::fault(format!("✗ {message}\n"), exit_of(&code));
        }
    };

    if args.new_window {
        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                ),
                EXIT_OK,
            );
        }
        return Output::data("opened a new window\n".to_string(), EXIT_OK);
    }
    if args.wait {
        // `--wait`: the command stays until the tab it opened is closed.
        match wait_for_the_tabs(ctx, &settings, &before, args.hosts.len()) {
            Waited::Closed => {}
            Waited::NeverOpened => {
                return Output::fault(
                    format!(
                        "✗ the tab for {} did not open within {} seconds\n",
                        args.hosts.join(", "),
                        APPEAR_WAIT.as_secs()
                    ),
                    EXIT_GENERAL,
                )
            }
        }
    }

    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    let opened = value.get("opened").and_then(Value::as_u64).unwrap_or(0);
    let names = args.hosts.join(", ");
    Output::data(
        format!(
            "opened {opened} tab{} for {names} in the window\n",
            plural(opened)
        ),
        EXIT_OK,
    )
}

/// The `s` of a count.
fn plural(count: u64) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

/// Waits for the window that is **starting** and sends the request again.
///
/// The **same id** is used, so a window that answered the first attempt and
/// lost the answer is answered from its dedup table — and the tab is opened
/// **once**.
fn wait_for_the_window(
    ctx: &Ctx,
    settings: &Settings,
    id: u64,
    command: IpcCommand,
) -> Result<Answer, String> {
    let deadline = Instant::now() + SPAWN_WAIT;
    loop {
        let mut window = Window::of(ctx, settings);
        match window.call(id, command.clone()) {
            Ok(answer) => return Ok(answer),
            Err(error) if no_window_answered(&error) => {
                if Instant::now() >= deadline {
                    return Err(format!(
                        "the window was started, but it did not answer within {} seconds",
                        SPAWN_WAIT.as_secs()
                    ));
                }
                std::thread::sleep(POLL);
            }
            Err(error) => return Err(format!("the window could not be asked: {error}")),
        }
    }
}

/// The ids of the tabs that are open right now.
///
/// `None` when no window answers — the caller decides whether that is a
/// fault or an empty list.
fn tab_ids(ctx: &Ctx, settings: &Settings) -> BTreeSet<u64> {
    let mut window = Window::of(ctx, settings);
    let Ok(answer) = window.call(emuterra_ipc::unique_request_id(), IpcCommand::ListTabs) else {
        return BTreeSet::new();
    };
    let Ok(value) = value_of(&answer) else {
        return BTreeSet::new();
    };
    ids_of(&value)
}

/// The tab ids of a `ListTabs` answer.
fn ids_of(value: &Value) -> BTreeSet<u64> {
    value
        .get("tabs")
        .and_then(Value::as_array)
        .map(|tabs| {
            tabs.iter()
                .filter_map(|tab| tab.get("id").and_then(Value::as_u64))
                .collect()
        })
        .unwrap_or_default()
}

/// What the wait ended with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waited {
    /// The tab was opened and closed again.
    Closed,
    /// The tab **never opened** — the connection did not finish in time.
    NeverOpened,
}

/// Waits until the tabs this request opened are **closed**.
///
/// The window answers `OpenTab` as soon as the connection is **started**, so
/// the tab is not there yet when the answer comes: the command waits for the
/// tab to **appear** and then for it to **go away**. The tabs that were open
/// before the request are the ones it does not wait for.
///
/// ## The limit, stated
///
/// The window's **list** is what the command watches, and the list is read
/// every [`POLL`]. A tab that is closed **within one poll** of its opening can
/// therefore be missed — the command would then wait for the deadline and say
/// that the tab did not open. The window's protocol has no "this tab is
/// closed" message, so the list is the only thing there is to watch.
fn wait_for_the_tabs(
    ctx: &Ctx,
    settings: &Settings,
    before: &BTreeSet<u64>,
    wanted: usize,
) -> Waited {
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut last_seen = Instant::now();
    let deadline = Instant::now() + APPEAR_WAIT;
    loop {
        let mut window = Window::of(ctx, settings);
        let Ok(answer) = window.call(emuterra_ipc::unique_request_id(), IpcCommand::ListTabs)
        else {
            // **The window is gone**: the tab is gone with it, and a command
            // that waited for a window that is not there any more would wait
            // for ever.
            return Waited::Closed;
        };
        let Ok(value) = value_of(&answer) else {
            return Waited::Closed;
        };
        let now = ids_of(&value);
        let extra: BTreeSet<u64> = now.difference(before).copied().collect();
        if !extra.is_empty() {
            seen.extend(extra);
            last_seen = Instant::now();
        } else if !seen.is_empty() {
            // Nothing this request opened is open any more. Every tab that
            // was asked for has been seen — or the last one appeared long
            // enough ago that the others are not coming.
            if seen.len() >= wanted || last_seen.elapsed() > GRACE {
                return Waited::Closed;
            }
        } else if Instant::now() > deadline {
            // The tab never appeared: the window took the request and the
            // connection did not finish.
            return Waited::NeverOpened;
        }
        std::thread::sleep(POLL);
    }
}

// ---------------------------------------------------------------------------
// `emt session run` / `emt session wait`
// ---------------------------------------------------------------------------

/// `emt session run <session> -- <command>` — what the binary calls.
pub fn session_run(ctx: &Ctx, session: &str, command: &str, timeout_ms: Option<u64>) -> u8 {
    session_run_output(ctx, session, command, timeout_ms).print()
}

/// Runs a command in a visible session and prints the window's answer.
pub fn session_run_output(
    ctx: &Ctx,
    session: &str,
    command: &str,
    timeout_ms: Option<u64>,
) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let mut window = Window::of(ctx, &settings);
    let answer = match window.call(
        emuterra_ipc::unique_request_id(),
        IpcCommand::RunInSession {
            session: session.to_string(),
            command: command.to_string(),
            timeout_ms,
        },
    ) {
        Ok(answer) => answer,
        Err(error) if no_window_answered(&error) => {
            return Output::fault(
                "✗ no Emuterra window is running\n  \
                 there is no session to run the command in\n",
                EXIT_NO_INSTANCE,
            )
        }
        Err(error) => {
            return Output::fault(
                format!("✗ the window could not be asked: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };
    let value = match value_of(&answer) {
        Ok(value) => value,
        Err((code, message)) => {
            return Output::fault(format!("✗ {message}\n"), exit_of(&code));
        }
    };
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    let text = value.get("output").and_then(Value::as_str).unwrap_or("");
    let mut printed = text.to_string();
    if !printed.is_empty() && !printed.ends_with('\n') {
        printed.push('\n');
    }
    Output::data(printed, EXIT_OK)
}

/// Asks the window one thing about a session, and gives its answer.
fn ask_session(ctx: &Ctx, command: IpcCommand) -> Result<Value, Output> {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let mut window = Window::of(ctx, &settings);
    let answer = window
        .call(emuterra_ipc::unique_request_id(), command)
        .map_err(|error| {
            if no_window_answered(&error) {
                Output::fault("✗ no Emuterra window is running\n", EXIT_NO_INSTANCE)
            } else {
                Output::fault(
                    format!("✗ the window could not be asked: {error}\n"),
                    EXIT_GENERAL,
                )
            }
        })?;
    value_of(&answer)
        .map_err(|(code, message)| Output::fault(format!("✗ {message}\n"), exit_of(&code)))
}

/// `emt session screen <session>` — the rows, without the blank ones below.
pub fn session_screen(ctx: &Ctx, session: &str) -> u8 {
    let command = IpcCommand::ReadScreen {
        session: session.to_string(),
    };
    let output = match ask_session(ctx, command) {
        Err(fault) => fault,
        Ok(value) if ctx.json => Output::data(format!("{value:#}\n"), EXIT_OK),
        Ok(value) => {
            let rows: Vec<&str> = value["rows"]
                .as_array()
                .map(|rows| rows.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            Output::data(format!("{}\n", rows.join("\n").trim_end()), EXIT_OK)
        }
    };
    output.print()
}

/// `emt session key <session> <key>` — silent when the key was pressed.
pub fn session_key(ctx: &Ctx, session: &str, key: &str) -> u8 {
    let command = IpcCommand::SendKey {
        session: session.to_string(),
        key: key.to_string(),
    };
    let output = match ask_session(ctx, command) {
        Err(fault) => fault,
        Ok(value) if ctx.json => Output::data(format!("{value:#}\n"), EXIT_OK),
        Ok(_) => Output::data(String::new(), EXIT_OK),
    };
    output.print()
}

/// `emt session wait <session> [--pattern P]` — what the binary calls.
pub fn session_wait(
    ctx: &Ctx,
    session: &str,
    pattern: Option<&str>,
    quiet_ms: Option<u64>,
    timeout_ms: Option<u64>,
) -> u8 {
    session_wait_output(ctx, session, pattern, quiet_ms, timeout_ms).print()
}

/// Waits for new output in a session and prints the window's answer.
pub fn session_wait_output(
    ctx: &Ctx,
    session: &str,
    pattern: Option<&str>,
    quiet_ms: Option<u64>,
    timeout_ms: Option<u64>,
) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let mut window = Window::of(ctx, &settings);
    let answer = match window.call(
        emuterra_ipc::unique_request_id(),
        IpcCommand::WaitOutput {
            session: session.to_string(),
            pattern: pattern.map(str::to_string),
            quiet_ms,
            timeout_ms,
        },
    ) {
        Ok(answer) => answer,
        Err(error) if no_window_answered(&error) => {
            return Output::fault(
                "✗ no Emuterra window is running\n  \
                 there is no session to wait on\n",
                EXIT_NO_INSTANCE,
            )
        }
        Err(error) => {
            return Output::fault(
                format!("✗ the window could not be asked: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };
    let value = match value_of(&answer) {
        Ok(value) => value,
        Err((code, message)) => {
            return Output::fault(format!("✗ {message}\n"), exit_of(&code));
        }
    };
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    let text = value.get("output").and_then(Value::as_str).unwrap_or("");
    let mut printed = text.to_string();
    if !printed.is_empty() && !printed.ends_with('\n') {
        printed.push('\n');
    }
    Output::data(printed, EXIT_OK)
}

// ---------------------------------------------------------------------------
// `emt tabs`
// ---------------------------------------------------------------------------

/// `emt tabs` — what the binary calls.
pub fn tabs(ctx: &Ctx) -> u8 {
    tabs_output(ctx).print()
}

/// The tabs the window has open.
pub fn tabs_output(ctx: &Ctx) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let mut window = Window::of(ctx, &settings);
    let answer = match window.call(emuterra_ipc::unique_request_id(), IpcCommand::ListTabs) {
        Ok(answer) => answer,
        Err(error) if no_window_answered(&error) => {
            return Output::fault(
                "✗ no Emuterra window is running\n  \
                 there are no tabs to list\n",
                EXIT_NO_INSTANCE,
            )
        }
        Err(error) => {
            return Output::fault(
                format!("✗ the window could not be asked: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };
    let value = match value_of(&answer) {
        Ok(value) => value,
        Err((code, message)) => {
            return Output::fault(format!("✗ {message}\n"), exit_of(&code));
        }
    };
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    let mut text = String::new();
    if let Some(tabs) = value.get("tabs").and_then(Value::as_array) {
        for tab in tabs {
            let id = tab.get("id").and_then(Value::as_u64).unwrap_or(0);
            let panes = tab.get("panes").and_then(Value::as_u64).unwrap_or(0);
            let title = tab.get("title").and_then(Value::as_str).unwrap_or("");
            text.push_str(&format!("{id:>5}  {panes:>3}  {title}\n"));
        }
    }
    if text.is_empty() {
        text.push_str("no tabs are open\n");
    }
    Output::data(text, EXIT_OK)
}

// ---------------------------------------------------------------------------
// `emt close`
// ---------------------------------------------------------------------------

/// `emt close ID` — what the binary calls.
pub fn close(ctx: &Ctx, id: u64) -> u8 {
    close_output(ctx, id).print()
}

/// `emt close --all` — what the binary calls.
pub fn close_all(ctx: &Ctx) -> u8 {
    close_all_output(ctx).print()
}

/// Closes every session tab the window lists, one request per tab.
///
/// A tab that went away between the list and its turn is not a failure: it is
/// closed, which is what was asked for.
pub fn close_all_output(ctx: &Ctx) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let mut window = Window::of(ctx, &settings);
    let fault = |error| {
        if no_window_answered(&error) {
            Output::fault(
                "✗ no Emuterra window is running\n  \
                 there are no tabs to close\n",
                EXIT_NO_INSTANCE,
            )
        } else {
            Output::fault(
                format!("✗ the window could not be asked: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };
    let answer = match window.call(emuterra_ipc::unique_request_id(), IpcCommand::ListTabs) {
        Ok(answer) => answer,
        Err(error) => return fault(error),
    };
    let listed = match value_of(&answer) {
        Ok(value) => value,
        Err((code, message)) => return Output::fault(format!("✗ {message}\n"), exit_of(&code)),
    };
    let ids: Vec<u64> = listed
        .get("tabs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|tab| tab.get("id").and_then(Value::as_u64))
        .collect();
    let mut closed = Vec::new();
    for id in ids {
        let answer = match window.call(
            emuterra_ipc::unique_request_id(),
            IpcCommand::CloseTab { id },
        ) {
            Ok(answer) => answer,
            Err(error) => return fault(error),
        };
        match value_of(&answer) {
            Ok(_) => closed.push(id),
            Err((ErrorCode::NotFound, _)) => {}
            Err((code, message)) => return Output::fault(format!("✗ {message}\n"), exit_of(&code)),
        }
    }
    if ctx.json {
        let value = serde_json::json!({ "closed": closed });
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    Output::data(format!("closed {} tabs\n", closed.len()), EXIT_OK)
}

/// Closes the tab with this id.
pub fn close_output(ctx: &Ctx, id: u64) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let mut window = Window::of(ctx, &settings);
    let answer = match window.call(
        emuterra_ipc::unique_request_id(),
        IpcCommand::CloseTab { id },
    ) {
        Ok(answer) => answer,
        Err(error) if no_window_answered(&error) => {
            return Output::fault(
                "✗ no Emuterra window is running\n  \
                 there is no tab to close\n",
                EXIT_NO_INSTANCE,
            )
        }
        Err(error) => {
            return Output::fault(
                format!("✗ the window could not be asked: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };
    let value = match value_of(&answer) {
        Ok(value) => value,
        Err((code, message)) => {
            return Output::fault(format!("✗ {message}\n"), exit_of(&code));
        }
    };
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    Output::data(format!("closed the tab {id}\n"), EXIT_OK)
}

// ---------------------------------------------------------------------------
// `emt broadcast`
// ---------------------------------------------------------------------------

/// `emt broadcast --all|--tab ID TEXT` — what the binary calls.
pub fn broadcast(ctx: &Ctx, tab: Option<u64>, text: &str) -> u8 {
    broadcast_output(ctx, tab, text).print()
}

/// Writes text into the window's panes.
///
/// `tab` is the id of the tab to write into (`None` = **every** pane of the
/// window). The window's own rule applies: an **interrupt** goes to the one
/// pane the keyboard is in and to nobody else.
pub fn broadcast_output(ctx: &Ctx, tab: Option<u64>, text: &str) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let mut window = Window::of(ctx, &settings);
    let answer = match window.call(
        emuterra_ipc::unique_request_id(),
        IpcCommand::Broadcast {
            target: tab.map(|id| id.to_string()),
            text: text.to_string(),
        },
    ) {
        Ok(answer) => answer,
        Err(error) if no_window_answered(&error) => {
            return Output::fault(
                "✗ no Emuterra window is running\n  \
                 there is no pane to write into\n",
                EXIT_NO_INSTANCE,
            )
        }
        Err(error) => {
            return Output::fault(
                format!("✗ the window could not be asked: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };
    let value = match value_of(&answer) {
        Ok(value) => value,
        Err((code, message)) => {
            return Output::fault(format!("✗ {message}\n"), exit_of(&code));
        }
    };
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    let panes = value.get("panes").and_then(Value::as_u64).unwrap_or(0);
    Output::data(
        format!("wrote into {panes} pane{}\n", plural(panes)),
        EXIT_OK,
    )
}

// ---------------------------------------------------------------------------
// `emt macro play`
// ---------------------------------------------------------------------------

/// `emt macro play NAME [--tab ID]` — what the binary calls.
pub fn macro_play(ctx: &Ctx, name: &str, tab: Option<u64>) -> u8 {
    macro_play_output(ctx, name, tab).print()
}

/// Plays a macro of the window's store on a tab (`None` = the active tab).
///
/// The window looks the macro up and starts it through the same function its
/// *Play* button calls; an unknown macro or tab is exit code `5`.
pub fn macro_play_output(ctx: &Ctx, name: &str, tab: Option<u64>) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let mut window = Window::of(ctx, &settings);
    let answer = match window.call(
        emuterra_ipc::unique_request_id(),
        IpcCommand::PlayMacro {
            name: name.to_string(),
            tab,
        },
    ) {
        Ok(answer) => answer,
        Err(error) if no_window_answered(&error) => {
            return Output::fault(
                "✗ no Emuterra window is running\n  \
                 there is no tab to play the macro on\n",
                EXIT_NO_INSTANCE,
            )
        }
        Err(error) => {
            return Output::fault(
                format!("✗ the window could not be asked: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };
    let value = match value_of(&answer) {
        Ok(value) => value,
        Err((code, message)) => {
            return Output::fault(format!("✗ {message}\n"), exit_of(&code));
        }
    };
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    Output::data(format!("started the macro {name}\n"), EXIT_OK)
}

// ---------------------------------------------------------------------------
// `emt daemon`
// ---------------------------------------------------------------------------

/// `emt daemon --background` — what the binary calls.
pub fn daemon(ctx: &Ctx, background: bool) -> u8 {
    daemon_with(ctx, background, &mut GuiSpawner).print()
}

/// The same, with the spawner handed in.
pub fn daemon_with(ctx: &Ctx, background: bool, spawner: &mut dyn Spawner) -> Output {
    if !background {
        return Output::fault(
            "✗ `daemon` has one mode\n  \
             `emt daemon --background` starts the window and detaches it\n",
            EXIT_USAGE,
        );
    }
    match spawner.spawn() {
        Ok(pid) => {
            if ctx.json {
                return Output::data(
                    format!(
                        "{}\n",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "started": true,
                            "pid": pid,
                        }))
                        .unwrap_or_default()
                    ),
                    EXIT_OK,
                );
            }
            Output::data(format!("started the window (pid {pid})\n"), EXIT_OK)
        }
        Err(why) => Output::fault(format!("✗ {why}\n"), EXIT_GENERAL),
    }
}

// ---------------------------------------------------------------------------
// `emt transfer --window` and `emt tunnel --window`
// ---------------------------------------------------------------------------

/// `emt transfer ls|pause|resume|cancel --window` — what the binary calls.
#[cfg(feature = "trust")]
pub fn window_transfer(ctx: &Ctx, action: &crate::TransferAction) -> u8 {
    window_transfer_output(ctx, action).print()
}

/// The window's own transfer queue, asked over the IPC socket.
#[cfg(feature = "trust")]
pub fn window_transfer_output(ctx: &Ctx, action: &crate::TransferAction) -> Output {
    use crate::TransferAction;
    let (op, id) = match action {
        TransferAction::Ls => ("ls", None),
        TransferAction::Pause { id, .. } => ("pause", id.clone()),
        TransferAction::Resume { id, .. } => ("resume", id.clone()),
        TransferAction::Cancel { id, .. } => ("cancel", id.clone()),
        TransferAction::Sweep => {
            return Output::fault(
                "✗ `transfer sweep` has no window form\n  run it without --window\n",
                EXIT_USAGE,
            )
        }
        TransferAction::Rm { .. } | TransferAction::Clear => {
            return Output::fault(
                "✗ `transfer rm` and `transfer clear` have no window form\n  \
                 run them without --window (the window's dock has Remove and Clear finished)\n",
                EXIT_USAGE,
            )
        }
    };
    window_ask(
        ctx,
        IpcCommand::Transfer {
            op: op.to_string(),
            args: id.into_iter().collect(),
        },
        render_transfers,
    )
}

/// The window's arguments for `put` / `get --window`: the optional `@TAB`
/// first, the sources, then the destination directory.
///
/// The remote side is `@TAB:PATH` (or `@:PATH` for the active Files tab): the
/// window uses the connection of its own Files tab, so a host alias has no
/// meaning there and is refused rather than ignored.
#[cfg(feature = "trust")]
pub fn window_transfer_args(upload: bool, paths: &[String]) -> Result<Vec<String>, String> {
    use crate::cmd_transfer::split_host_path;
    if paths.len() < 2 {
        return Err("✗ a transfer needs at least a source and a destination\n".to_string());
    }
    let mut tab: Option<String> = None;
    let mut out = Vec::new();
    let remote_of = |text: &str, tab: &mut Option<String>| -> Result<String, String> {
        let bad = || {
            format!(
                "✗ `{text}` is not a window path\n  with --window the remote side is @TAB:PATH \
                 (or @:PATH for the active Files tab)\n"
            )
        };
        let parts = split_host_path(text).ok_or_else(bad)?;
        let Some(id) = parts.host.strip_prefix('@') else {
            return Err(bad());
        };
        if !id.is_empty() {
            match tab {
                Some(seen) if seen != id => {
                    return Err("✗ the remote paths name different window tabs\n".to_string())
                }
                _ => *tab = Some(id.to_string()),
            }
        }
        Ok(parts.path)
    };
    let (sources, last) = paths.split_at(paths.len() - 1);
    if upload {
        out.extend(sources.iter().cloned());
        out.push(remote_of(&last[0], &mut tab)?);
    } else {
        for source in sources {
            out.push(remote_of(source, &mut tab)?);
        }
        out.push(last[0].clone());
    }
    if let Some(id) = tab {
        out.insert(0, format!("@{id}"));
    }
    Ok(out)
}

/// `emt put|get ... --window` — what the binary calls.
#[cfg(feature = "trust")]
pub fn window_put_get(ctx: &Ctx, upload: bool, paths: &[String]) -> u8 {
    window_put_get_output(ctx, upload, paths).print()
}

/// The same, without printing — the shape a test reads.
#[cfg(feature = "trust")]
pub fn window_put_get_output(ctx: &Ctx, upload: bool, paths: &[String]) -> Output {
    let args = match window_transfer_args(upload, paths) {
        Ok(args) => args,
        Err(message) => return Output::fault(message, EXIT_USAGE),
    };
    window_ask(
        ctx,
        IpcCommand::Transfer {
            op: if upload { "put" } else { "get" }.to_string(),
            args,
        },
        render_queued,
    )
}

/// The ids a `put` / `get` queued, as text.
#[cfg(feature = "trust")]
fn render_queued(value: &Value) -> String {
    let ids: Vec<String> = value
        .get("queued")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_u64().map(|id| id.to_string()))
        .collect();
    if ids.is_empty() {
        "nothing was queued\n".to_string()
    } else {
        format!("queued in the window: {}\n", ids.join(", "))
    }
}

/// `emt tunnel ls|start|stop --window` — what the binary calls.
#[cfg(feature = "trust")]
pub fn window_tunnel(ctx: &Ctx, action: &crate::cmd_tunnel::TunnelAction) -> u8 {
    window_tunnel_output(ctx, action).print()
}

/// The window's own Tunnels panel, asked over the IPC socket.
#[cfg(feature = "trust")]
pub fn window_tunnel_output(ctx: &Ctx, action: &crate::cmd_tunnel::TunnelAction) -> Output {
    use crate::cmd_tunnel::TunnelAction;
    let (op, name) = match action {
        TunnelAction::Ls => ("ls", None),
        TunnelAction::Start { name, .. } => ("start", Some(name.clone())),
        TunnelAction::Stop { name } => ("stop", Some(name.clone())),
        other => {
            let _ = other;
            return Output::fault(
                "✗ only `tunnel ls`, `tunnel start` and `tunnel stop` have a window form here\n  \
                 run the other commands without --window\n",
                EXIT_USAGE,
            );
        }
    };
    window_ask(
        ctx,
        IpcCommand::Tunnel {
            op: op.to_string(),
            args: name.into_iter().collect(),
        },
        render_tunnels,
    )
}

/// Sends one command to the window and prints its answer.
#[cfg(feature = "trust")]
fn window_ask(ctx: &Ctx, command: IpcCommand, render: fn(&Value) -> String) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let mut window = Window::of(ctx, &settings);
    let answer = match window.call(emuterra_ipc::unique_request_id(), command) {
        Ok(answer) => answer,
        Err(error) if no_window_answered(&error) => {
            return Output::fault("✗ no Emuterra window is running\n", EXIT_NO_INSTANCE)
        }
        Err(error) => {
            return Output::fault(
                format!("✗ the window could not be asked: {error}\n"),
                EXIT_GENERAL,
            )
        }
    };
    let value = match value_of(&answer) {
        Ok(value) => value,
        Err((code, message)) => return Output::fault(format!("✗ {message}\n"), exit_of(&code)),
    };
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    Output::data(render(&value), EXIT_OK)
}

/// The queue's rows as text: id, state, bytes and name.
#[cfg(feature = "trust")]
fn render_transfers(value: &Value) -> String {
    let rows = value.get("transfers").and_then(Value::as_array);
    let mut text = String::new();
    for row in rows.into_iter().flatten() {
        let id = row.get("id").and_then(Value::as_u64);
        let name = row.get("name").and_then(Value::as_str).unwrap_or("");
        let state = row.get("state").and_then(Value::as_str).unwrap_or("");
        let done = row.get("done").and_then(Value::as_u64).unwrap_or(0);
        let total = row.get("total").and_then(Value::as_u64).unwrap_or(0);
        // An answer without an id is a `pause`/`resume`/`cancel` result.
        if let Some(id) = id {
            text.push_str(&format!("{id:>5}  {state:<9}  {done}/{total}  {name}\n"));
        }
    }
    if text.is_empty() {
        match value.get("note").and_then(Value::as_str) {
            Some(note) => text.push_str(&format!("{note}\n")),
            None if rows.is_some() => text.push_str("the window's transfer queue is empty\n"),
            None => text.push_str("done\n"),
        }
    }
    text
}

/// The panel's rows as text: id, state, kind, bind, target and name.
#[cfg(feature = "trust")]
fn render_tunnels(value: &Value) -> String {
    let rows = value.get("tunnels").and_then(Value::as_array);
    let mut text = String::new();
    for row in rows.into_iter().flatten() {
        let field = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or("");
        let id = row.get("id").and_then(Value::as_u64).unwrap_or(0);
        text.push_str(&format!(
            "{id:>5}  {:<8}  {}  {} -> {}  {}\n",
            field("state"),
            field("kind"),
            field("bind"),
            field("target"),
            field("name"),
        ));
    }
    if text.is_empty() {
        if rows.is_some() {
            text.push_str("the window has no tunnels\n");
        } else {
            text.push_str("done\n");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spawner that counts and never starts anything.
    struct Counting {
        started: usize,
    }

    impl Spawner for Counting {
        fn spawn(&mut self) -> Result<u32, String> {
            self.started += 1;
            Ok(4242)
        }
    }

    /// A context with no settings and no window.
    fn a_context() -> Ctx {
        Ctx::default()
    }

    #[test]
    fn a_layout_the_window_does_not_know_is_refused_before_anything_is_sent() {
        let args = OpenArgs {
            hosts: vec!["web-1".to_string()],
            layout: Some("triangle".to_string()),
            ..OpenArgs::default()
        };
        let mut spawner = Counting { started: 0 };
        let output = open_with(&a_context(), &args, &mut spawner);
        assert_eq!(output.code, EXIT_USAGE);
        assert!(output.stdout.is_empty(), "the refusal writes no data");
        assert_eq!(spawner.started, 0, "nothing was started");
    }

    #[test]
    fn no_host_is_a_usage_fault() {
        let args = OpenArgs::default();
        let mut spawner = Counting { started: 0 };
        let output = open_with(&a_context(), &args, &mut spawner);
        assert_eq!(output.code, EXIT_USAGE);
        assert_eq!(spawner.started, 0, "nothing was started");
    }

    #[test]
    fn the_daemon_without_its_only_mode_is_refused() {
        let mut spawner = Counting { started: 0 };
        let output = daemon_with(&a_context(), false, &mut spawner);
        assert_eq!(output.code, EXIT_USAGE);
        assert_eq!(spawner.started, 0, "nothing was started");
    }

    #[test]
    fn the_daemon_with_its_mode_starts_the_window() {
        let mut spawner = Counting { started: 0 };
        let output = daemon_with(&a_context(), true, &mut spawner);
        assert_eq!(output.code, EXIT_OK);
        assert_eq!(spawner.started, 1, "the window was started");
    }
}
