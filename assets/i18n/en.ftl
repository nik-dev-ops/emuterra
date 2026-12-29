# The English catalogue — the fallback every other catalogue falls back to.
#
# Format: Project Fluent (https://projectfluent.org/), in the subset the
# in-tree reader understands:
#
#   key = value            a message
#   key =                  a message whose value continues on the next lines
#       continued
#   # a comment
#
# A placeholder is written `{ $name }` and is filled with
# `tr!("key", "name" => "…")`. A placeholder with no argument is left as it is,
# so a sentence that says what is missing still says it.
#
# Every key of this file is in every catalogue — the test that says so is
# `crates/emuterra-session/tests/i18n.rs::every_key_is_in_every_catalogue`.

# The seven labels of the menu bar.
menu-terminal = Terminal
menu-sessions = Sessions
menu-view = View
menu-tools = Tools
menu-settings = Settings
menu-macros = Macros
menu-help = Help

# The toolbar's own buttons. A button's key is its **identity**: the hit map, the
# action table and the icon table key on it, and the sentence below is what the
# button **draws** — so the two cannot drift apart.
toolbar.session = Session
toolbar.sessions = Sessions
toolbar.view = View
toolbar.split = Split
toolbar.multi-exec = MultiExec
toolbar.tunneling = Tunnels
toolbar.close-all-tabs = Close all
toolbar.settings = Settings
toolbar.help = Help
toolbar.exit = Exit
toolbar.session-tooltip = Open a local terminal session.
toolbar.sessions-tooltip = Show saved sessions and recent connections.
toolbar.view-tooltip = Open display and pane view options.
toolbar.split-tooltip = Choose a split layout for the current terminal.
toolbar.multi-exec-tooltip = Select terminals for parallel command input.
toolbar.tunneling-tooltip = Manage SSH port forwards and tunnels.
toolbar.close-all-tabs-tooltip = Close every tab. The window stays open.
toolbar.settings-tooltip = Change application and terminal settings.
toolbar.help-tooltip = Open help, commands, and application information.
tab.new-local-shell = New local shell
tab.home = Home

# The rows of the bar's seven drop-downs. A row's key is `menu-<menu>.<row>` —
# beside its menu's own key and not a family of its own, so the menu and the rows
# it holds sort together. The key is the row's durable name: the parity table and
# the tests name the rows by it, and the painter reads the sentence from here.
menu-terminal.new-local-terminal = New local shell
menu-terminal.new-window = New window
menu-terminal.commands = Commands…
menu-terminal.shell-integration = Shell integration…
menu-terminal.close-tab = Close tab
menu-terminal.close-all-tabs = Close all tabs
menu-terminal.exit = Exit
menu-sessions.new-session = New session…
menu-sessions.manage-hosts = Manage hosts…
menu-sessions.import-from-ssh-config = Import from SSH config…
menu-sessions.import-from-another-program = Import from another program…
menu-sessions.session-browser = Session browser
menu-sessions.export-sessions = Export sessions…
menu-sessions.files = Files…
menu-view.show-sidebar = Show sidebar
menu-view.clear-scrollback-and-screen = Clear scrollback
menu-view.split-vertically = Split vertically
menu-view.split-horizontally = Split horizontally
menu-view.split-into-four = Split into four
menu-view.tile-tabs-2-columns = Tile tabs — 2 columns
menu-view.tile-tabs-2-rows = Tile tabs — 2 rows
menu-view.tile-tabs-2x2 = Tile tabs — 2×2
menu-view.tile-tabs-3x3 = Tile tabs — 3×3
menu-view.tile-tabs-4x4 = Tile tabs — 4×4
menu-view.multi-execution-mode = Multi-execution mode
menu-view.single-view = Single view
menu-view.ai-agent-activity = AI agent activity
menu-tools.command-palette = Command palette…
menu-tools.generate-a-key = Generate key…
menu-tools.ssh-config-diagnostics = SSH config diagnostics…
menu-tools.port-forwarding = Tunnels…
menu-tools.run-on-many-hosts = Run on many hosts…
menu-settings.preferences = Preferences…
menu-settings.keybindings = Keybindings…
menu-settings.technical-names = Show technical names
menu-settings.copy-key = Copy key
menu-macros.record-a-macro = Record macro…
menu-macros.open-library = Macro library…
menu-macros.stop-recording = Stop recording
menu-help.help = Help
menu-help.first-run = &Getting started
menu-help.about = About Emuterra
menu-help.check-for-updates = Check for updates…
menu-help.licences = Licenses

# The rows of the context menus. A row's key is `context.<row>`; a row that
# appears in more than one table (the splits, Rename…, Delete…) has one key
# and one sentence, because it is one row wherever it is drawn.
context.copy = Copy
context.paste = Paste
context.paste-and-import = Paste and import
context.select-all = Select all
context.select-word = Select word
context.select-line = Select line
# The **gesture** two rows print in the key column instead of a chord. The
# column is a person's column, so the words in it are the catalogue's.
context.select-word.hint = double click
context.select-line.hint = triple click
context.select-to-line-start = Select to line start
context.select-to-line-end = Select to line end
context.copy-as-html = Copy as HTML
context.clear-scrollback-and-screen = Clear scrollback
context.find = Find…
context.split-here = Split here
context.split-vertically = Split vertically
context.split-horizontally = Split horizontally
context.mark-prompt = Mark prompt
context.syntax-highlighting = Syntax highlighting
context.syntax-definitions = Syntax definitions…
context.re-run-last-command = Re-run last command
context.ask-ai = Ask AI…
context.copy-with-colours = Copy with colors
context.move-to-window = Move to window…
# The **reason** the row is greyed: the process has no other window, so
# there is nothing to move the pane into. The words are the row's **own**
# column — a menu says what is missing beside the row that needs it.
context.move-to-window.disabled = no other window
context.connect = Connect
context.duplicate = Duplicate
context.rename = Rename…
context.sftp-duplicate = Duplicate…
context.move-to-folder = Move to folder…
context.delete = Delete…
files-tool.more = More…
context.edit-host = Edit session…
context.rotate-key = Rotate key…
context.open-files = Open in Files
context.forget-password = Forget password
context.install-key = Install key…
context.new-session-in-this-folder = New session in this folder…
context.new-subfolder = New subfolder…
context.rotate-keys-in-group = Rotate keys in group…
context.install-key-in-group = Install key in group…
context.folder-key = Folder key…
context.new-session = New session…
context.new-folder = New folder…
context.import-from-ssh-config = Import from SSH config…
context.sort-manual = Sort by: Manual order
context.sort-name = Sort by: Name A–Z
context.sort-name-desc = Sort by: Name Z–A
context.sort-host = Sort by: Host
context.open = Open
context.download = Download…
context.upload = Upload…
context.upload-folder = Upload folder…
context.permissions = Permissions…
context.properties = Properties
context.copy-path = Copy path
context.go-to = Go to…
context.refresh = Refresh
context.up = Up
context.broadcast-to-this-tab = Broadcast to this tab
context.tab-move-to-new-window = Move to new window
context.close-tab = Close tab
context.close-all-tabs = Close all tabs
context.reopen-closed-tab = Reopen closed tab
context.rename-tab = Rename tab…
context.tab-colour = &Tab color
context.tab-colour-none = &None
context.tab-colour-red = &Red
context.tab-colour-orange = &Orange
context.tab-colour-yellow = &Yellow
context.tab-colour-green = &Green
context.tab-colour-teal = &Teal
context.tab-colour-blue = &Blue
context.tab-colour-indigo = &Indigo
context.tab-colour-gray = Gr&ay
status.tab-colour-cleared = Tab colour removed
status.tab-colour-set = Tab colour set to { $colour }
tab.tooltip-with-destination = { $title } — { $destination }
tab.shared-connection = shared connection
tab.agent-tooltip = AI agent: { $tool }
notice.run-finished = Run on many hosts finished: { $ok } succeeded, { $failed } did not.
notice.key-installed = The key was installed on { $host }.
notice.key-install-failed = Installing the key on { $host } failed. The details keep the reason.
notice.key-rotated = The key of { $host } was rotated.
notice.key-rotate-failed = Rotating the key of { $host } failed. The details keep the reason.
notice.deleted-undo = Deleted { $what } — Undo
notice.undo-complete = Restored { $what }
notice.undo-failed = Could not restore: { $reason }
notice.undo-conflict = An item with that name already exists.
context.tunnel-start = Start
context.tunnel-stop = Stop
context.tunnel-duplicate = Duplicate
context.tunnel-edit = Edit tunnel…
context.tunnel-delete = Delete tunnel…
context.macro-play = Play macro
context.macro-edit = Edit macro…
context.macro-rename = Rename macro…
context.macro-duplicate = Duplicate macro
context.macro-export = Export macro…
context.macro-delete = Delete macro…
context.single-terminal-mode = Single terminal mode
context.split-into-four = Split into four
context.split-with-same-host = New pane: same host
context.split-with-local = New pane: local shell
context.split-with-bookmark = New pane: bookmark…

# The six built-in rows of the Syntax highlighting submenu. The labels of
# `emt syntax ls` stay the termcore's English (a command's output);
# these are the window's, and a test pins the two texts equal.
syntax-preset.none = None
syntax-preset.standard = Standard keywords
syntax-preset.unix-shell = Unix shell script
syntax-preset.cisco = Cisco (network configuration)
syntax-preset.perl = Perl syntax
syntax-preset.sql = SQL syntax

# The tabs of the window: the home page and the four of the side strip.
tab-home = Home
tab-sessions = Sessions
tab-tools = Tools
tab-macros = Macros
tab-sftp = SFTP

# The buttons the panels share.
button-cancel = Cancel
button-copy = Copy
button-connect = Connect
button-save = Save
button-close = Close
button-quit = Quit
button-accept = Allow
button-apply = Apply
button-create = Create
button-edit = Edit…
button-export = Export
button-replace = Replace
button-import = Import
button-ok = OK
button-open = Open
button-unlock = Unlock
button-move = Move
button-split = Split

# The prompts the transport asks.
prompt.attempts-left-one = { $count } attempt left.
prompt.attempts-left-few = { $count } attempts left.
prompt.attempts-left-many = { $count } attempts left.
prompt.stored-in = Stored in { $where }.

# The panes that move between windows.
detach.choose-title = Move to window
detach.choose-first = Choose a window first.
detach.new-window = New window
detach.only-pane = This window has one pane — there is nothing to move.
detach.no-pane = There is no pane to move.

# The close question.
close.confirm-title = Close this window?
close.confirm-text = This window has open sessions. Closing it ends them.
close.transfers-one = { $count } unfinished transfer will be cancelled.
close.transfers-few = { $count } unfinished transfers will be cancelled.
close.transfers-many = { $count } unfinished transfers will be cancelled.
close.recording-text = A recording named { $name } is running. Closing saves it.
quit.confirm-title = Quit Emuterra?
quit.confirm-text = This window has open sessions. Quitting ends them.
quit.recording-text = A recording named { $name } is running. Quitting saves it.
session.connect-failed = Could not connect to { $name }.
session.connect-failed-bookmark = Could not connect to { $target } ({ $name }).
session.stopped = The session to { $name } stopped.
session.stopped-note = Session stopped: { $name } — press R to reconnect
session.disconnected-reason = The SSH connection closed.
# The forwards of the host's own configuration: what the window says when
# one of them could not be run.
session.forward-not-started = A forward of the configuration was not started: { $reason }
session.forwards-no-runtime = This window cannot run the forwards of a configuration — the program installs the tunnels' runtime.
session.dismissed-note = { $name } is disconnected. Press R or Enter to reconnect.
session.retry-countdown = Disconnected. Reconnecting in { $seconds } s — press R or Enter to retry, Esc to dismiss.
session.reconnect-failed = Reconnect to { $name } failed: { $reason }
tab.disconnected-tooltip = Disconnected: { $reason }
session.retry-hint = Press R, Enter or Space, or click the button, to try again.
session.retry-button = Retry
session.reconnect-button = Reconnect
session.connect-button = Connect
close-tab.confirm-title = Close this tab?
close-tab.confirm-text = The tab holds a live connection. Closing it ends the session.
close-all-tabs.confirm-title = Close all tabs?
close-all-tabs.confirm-text = At least one tab holds a live connection. Closing the tabs ends those sessions. The window stays open.

# The forwarding question.
agent-forward.heading = Forward your agent to { $host }?
agent-forward.risk = Forwarding means this: a program on that host can use your keys while you are connected.
agent-forward.forward = Forward the agent
agent-forward.title = Forward the agent
agent-forward.leave-heading = Leave this key in the agent?
agent-forward.leave-body = The key stays in your agent until you remove it, and every program that can reach the agent can use it.
agent-forward.leave = Leave it in the agent
agent-forward.add-title = Add the key to the agent
agent-forward.not-this-question = Not this question
agent-forward.not-this-question-body = This panel was asked to draw { $what } and given something else, so it has nothing to show. The request was refused.
agent-forward.what-forwarding = an agent-forwarding question
agent-forward.what-add-keys = an add-keys-to-agent question

# The AI panel.
ai-panel.title = Review the suggested command
ai-panel.edit-title = Edit the command
ai-panel.changes-system = The command changes the system.
ai-panel.why = Why: { $reason }.
ai-panel.command = Command
ai-panel.run-here = Run here
ai-panel.reject = Reject
ai-panel.origin-gone = AI: the session this suggestion came from is gone — the command was not run

# The AI palette.
ai-palette.title = AI palette
command-palette.title = Run a command
command-palette.query = Search commands
command-palette.empty = No command matches
command-palette.find-in-scrollback = Find in scrollback
command-palette.broadcast = Broadcast input to all panes
command-palette.kind-action = Action
command-palette.kind-host = Host · Connect
command-palette.kind-recent = Recent destination
command-palette.kind-tab = Open tab · Switch
command-palette.kind-pane = Open pane · Switch
command-palette.kind-setting = Setting · Jump
command-palette.tab-number = Tab { $n }
ai-palette.explain-last-command = Explain the last command
ai-palette.make-command = Make a command
ai-palette.fix-error = Fix an error
ai-palette.explain-selection = Explain the selection
ai-palette.translate = Translate
ai-palette.summarise = Summarise
ai-palette.strengthen-prompt = Strengthen the prompt
ai-palette.disabled = The AI assistant is off in the settings, so the palette is unavailable
ai-palette.chosen = { $action } is the action you chose — nothing has been sent yet
ai-palette.asking = Asking the model for { $action } — nothing is typed into the session
ai-palette.no-provider = No AI provider is available, so nothing was asked
ai-palette.no-profile-title = No AI profile
ai-palette.no-profile = No AI profile is set up — Settings → AI to add one.
ai-palette.no-profile-open = Open Settings → AI
ai-palette.no-action = There is no such action
ai-palette.no-selection = Ask AI needs a selection — select the text you want the assistant to see
ai-palette.invalid-selection = The selection is no longer valid — select the text again
ai-palette.empty-selection = The selection carries no text to send

# The shell-integration panel.
shell-integration.title = Install shell integration
shell-integration.copy = Copy snippet
shell-integration.install = Install
shell-integration.uninstall = Uninstall
shell-integration.status = Injection: { $mode } · block: { $block } · rc file: { $path } · backups: { $backups }.
shell-integration.block-yes = installed
shell-integration.block-no = not installed
shell-integration.status-problem = { $facts } — { $problem }
shell-integration.pending-install = The change Install would make to { $path }.
shell-integration.pending-uninstall = The change Uninstall would make to { $path }.
shell-integration.nothing-to-install = There is nothing to install — the block is already there.
shell-integration.nothing-to-remove = There is no block to remove.
shell-integration.nothing-to-remove-at = There is no block to remove in { $path }.
shell-integration.snippet-title = Snippet for a remote host (the program never writes to one)
shell-integration.no-settings = The settings file is not known, so the script cannot be written.
shell-integration.script-not-written = The script cannot be written to { $where }: { $why }.
shell-integration.already-installed = The shell integration is already installed in { $path }.
shell-integration.installed = The shell integration was installed in { $path }.
shell-integration.removed = The shell integration was removed from { $path }.

# The command list.
commands-dialog.title = Commands
commands-dialog.empty = no commands yet — the shell integration marks the prompts, and a shell without it marks nothing

# Tunnels and MultiExec pages.

# The **refusals** of the tunnels page: the sentence is the catalogue's, and
# the core's own wording stays in the log.

# The new-session form.
connect-dialog.title = New session
connect-dialog.save-title = Save session
connect-dialog.edit-title = Edit session
connect-dialog.name = Name
connect-dialog.host = Host
connect-dialog.port = Port
connect-dialog.user = User
connect-dialog.identity-file = Identity file
connect-dialog.browse = Browse…
connect-dialog.key-filter = Key files
connect-dialog.all-files = All files
connect-dialog.proxy-jump = Jump host (ProxyJump)
connect-dialog.password = Password
connect-dialog.auth-mode = Save password
connect-dialog.auth-mode-not-the-schema-s = The auth mode is not one of the schema's: { $why }.
connect-dialog.legacy-algorithms = Legacy algorithms
connect-dialog.save-as-bookmark = Save as bookmark
connect-dialog.bookmark-name = Bookmark name
connect-dialog.folder = Folder
local-shell.default = Default shell
local-shell.new = New local shell
local-shell.choice = Local shell choice
local-shell.cmd = Command Prompt
local-shell.powershell = PowerShell
local-shell.pwsh = PowerShell 7 (pwsh)
local-shell.wsl = WSL
local-shell.choice-unavailable = This local shell choice is not available on this system.

# The **bookmark extras**: the tags of a bookmark and the tag
# filter.

# The **bulk edit** of several bookmarks at once.

# The **import checklist** — the hosts of a source and the ones to import.

# The **presets** for new bookmarks.

# The ssh-config diagnostics.
diagnostics-dialog.title = SSH config diagnostics
diagnostics-dialog.clean = No problems in the ssh config.
diagnostics-dialog.copy-location = Copy location

# The **notices**: the facts with a lifetime.
notice.transfer-finished = { $name } — transferred
notice.key-saved = the key { $path } was saved
notice.host-key-pinned = the host key for { $host } was pinned

# The **Commands page**: the page's own words.
commands-page.tab-title = Commands
commands-page.summary-one = { $count } command — newest first
commands-page.summary-few = { $count } commands — newest first
commands-page.summary-many = { $count } commands — newest first
commands-page.detail = { $status } · { $age } lines ago
commands-page.exit = exit { $code }
commands-page.running = running
commands-page.finished = finished
commands-page.no-text = (no text)
commands-page.refusal = the history has { $rows } lines; the command list is bounded at { $bound } lines
commands-page.no-pane = there is no pane to list the commands of

# The **Diagnostics page**: the page's own words.
diagnostics-page.tab-title = Diagnostics
diagnostics-page.summary-one = { $count } problem — { $file }
diagnostics-page.summary-few = { $count } problems — { $file }
diagnostics-page.summary-many = { $count } problems — { $file }
diagnostics-page.start-up-note-one = { $count } problem in the ssh-config — Tools → SSH config diagnostics
diagnostics-page.start-up-note-few = { $count } problems in the ssh-config — Tools → SSH config diagnostics
diagnostics-page.start-up-note-many = { $count } problems in the ssh-config — Tools → SSH config diagnostics
diagnostics-page.opened = opened { $location }
diagnostics-page.copied = copied { $location }
diagnostics-page.no-such-finding = there is no such finding
diagnostics-page.nothing-to-open = there is no finding to open
diagnostics-page.nothing-to-copy = there is no finding to copy
diagnostics-page.no-config = this window does not know where the ssh config is
# The **renderer**'s own row: the fallback the window took when its GPU surface
# could not present. It is a **fact about the window** and not a problem in the
# config, so it has a row of its own and its own label. The row's own sentence
# is the window's (`software.surface-refused`), so the page, the log and the
# notice say the same thing.
diagnostics-page.renderer-row = Renderer

# The keybindings panel. The **Keybindings page**'s own title: the table of
# rebindable actions is a **tab** in the strip now.
keybindings-page.title = Keybindings
keybindings-page.col-action = Action
keybindings-page.col-shortcut = Shortcut
keybindings-page.col-scope = Scope
keybindings-page.scope-global = Everywhere
keybindings-page.scope-window = Window
keybindings-page.scope-pane = Terminal
keybindings-page.scope-dialog = Dialogs
keybindings-page.scope-files = Files
keybindings-page.shortcut-changed = { $shortcut } (changed)
# The **Keybindings page**'s search field — what it says when it is empty.
keybindings-page.search-placeholder = Search the actions
keybindings-dialog.summary-one = { $count } action — select one and press Record to bind a key
keybindings-dialog.summary-few = { $count } actions — select one and press Record to bind a key
keybindings-dialog.summary-many = { $count } actions — select one and press Record to bind a key
keybindings-dialog.detail = { $sequence } · { $context } · { $source }
keybindings-dialog.record = Record
keybindings-dialog.reset = Reset
# The **confirm** the *Reset* asks before a binding is thrown away.
keybindings-dialog.reset-confirm-title = Reset the shortcut
keybindings-dialog.reset-confirm-message = { $action } goes back to the default shortcut. The one it has now is lost.
keybindings-dialog.recording = press a key for { $action }…
keybindings-dialog.pending = { $step } … waiting for the second key of the chord
keybindings-dialog.recorded = { $action } = { $sequence }
keybindings-dialog.reset-done = { $action } is back to { $sequence }
keybindings-dialog.conflict = { $sequence } is already bound to { $owner }
keybindings-dialog.nothing-chosen = no action is chosen
keybindings-dialog.no-such-action = there is no action called { $action }
keybindings-dialog.cancelled = the recording is cancelled
keybindings-dialog.press-record = press Record to bind a key to the chosen action

# The export form.
export-dialog.replace-warning = { $file } is already there. Press Replace to write over it.
export-dialog.title = Export sessions
export-dialog.title-for-one = Export { $count } session
export-dialog.title-for-few = Export { $count } sessions
export-dialog.title-for-many = Export { $count } sessions
export-dialog.the-sessions-the-folder-tree = The sessions, the folder tree and — only when asked — the passwords.
export-dialog.format = Format
export-dialog.file = File
export-dialog.folder-empty-all = Folder (empty = all)
export-dialog.include-passwords = Include passwords
export-dialog.export-passphrase = Export passphrase
export-dialog.write-them-in-plain-text = Write them in plain text

# The **Export sessions** summary: the rows the panel shows before the file is
# written. The sentences are the **catalogue's**, so a Serbian window says them
# in Serbian — and the command line says them in English, from the same rows.
#
# The **counted** rows take the row the catalogue's plural rule names
# (`plural.rule`): one row for *one*, one for *few* and one for *many*. Every
# row of a group carries the **same placeholders** — the call fills the
# placeholders of the row it names. The **format's** name — a technical name,
# and the catalogue's: the window's summary says it in the reader's language
# and the command line says it in English, from the same row.
export-format.emuterra = Emuterra (.emtexport, encrypted)
export-format.json = JSON
export-format.csv = CSV
export-format.xlsx = Excel (.xlsx)
export-format.mxtsessions = .mxtsessions
export-format.mremoteng = mRemoteNG (confCons.xml)
export-format.putty = PuTTY (.reg)
export-summary.format = format: { $format }
export-summary.hosts-one = { $count } host
export-summary.hosts-few = { $count } hosts
export-summary.hosts-many = { $count } hosts
export-summary.passwords-none = without passwords
export-summary.passwords-one = { $with } with a password, { $without } without
export-summary.passwords-few = { $with } with a password, { $without } without
export-summary.passwords-many = { $with } with a password, { $without } without
export-summary.folders-one = { $count } folder — { $tree }
export-summary.folders-few = { $count } folders — { $tree }
export-summary.folders-many = { $count } folders — { $tree }
# What each format does with the folder tree. The `whole` and the `nested` ones
# keep the empty folders, so they carry no `{ $empty }` clause; the two that
# flatten the tree carry it.
export-summary.tree-whole = the whole tree: order, empty folders and each folder's key
export-summary.tree-nested-json = nested, empty folders and folder keys included
export-summary.tree-nested-mxtsessions = .mxtsessions folders, empty ones included; folder keys are not carried
export-summary.tree-nested-mremoteng = mRemoteNG containers, empty ones included; folder keys are not carried
export-summary.tree-column = flattened into a `folder` column with the full path{ $empty }
export-summary.tree-prefix = flattened: PuTTY has no folders, so the folder is a prefix of the name (`PROD/web-1`){ $empty }
# The clause that hangs off the two tree rows that drop the empty folders. It is
# a **clause** and not a sentence, and it says so with its own semicolon.
export-summary.empty-folders-one = ; { $count } empty folder not carried
export-summary.empty-folders-few = ; { $count } empty folders not carried
export-summary.empty-folders-many = ; { $count } empty folders not carried
# The **notes**: the warnings and the limits of the format, one row each.
export-summary.note-no-passwords-mxtsessions = no passwords: the .mxtsessions file has no password field, so stored passwords are not carried
export-summary.note-no-passwords-putty = no passwords: PuTTY stores no passwords
export-summary.note-plaintext = WARNING: the passwords are written in plain text — anyone who can read the file can read them
export-summary.note-mremoteng = the passwords are encrypted the way mRemoteNG does it; with mRemoteNG's default master password that is obfuscation, not protection
export-summary.note-encrypted = encrypted with an export passphrase (argon2id + XChaCha20-Poly1305); without the passphrase the file cannot be read
export-summary.note-aliases-one = { $count } host points at an ~/.ssh/config alias; the values written are the ones this machine's config gives
export-summary.note-aliases-few = { $count } hosts point at an ~/.ssh/config alias; the values written are the ones this machine's config gives
export-summary.note-aliases-many = { $count } hosts point at an ~/.ssh/config alias; the values written are the ones this machine's config gives
export-summary.note-mxtsessions-unverified = .mxtsessions export is best-effort: check the result after importing it
export-summary.note-mremoteng-key = mRemoteNG keeps an SSH key in a PuTTY session, so private key paths are not carried
export-summary.note-putty-key = PuTTY reads .ppk keys: a key path is written as it is, and an OpenSSH key has to be converted with PuTTYgen

# The folder's key.
folder-key-dialog.title = Folder key
folder-key-dialog.title-for = Folder key — { $path }
folder-key-dialog.its-hosts-get = Its hosts get { $target }.
folder-key-dialog.only-the-hosts-directly-in = Only the hosts directly in this folder; a sub-folder has its own key.
folder-key-dialog.key-file = Key file
folder-key-dialog.use-this-file = Use this file
folder-key-dialog.generate-for-this-folder = Generate for this folder
folder-key-dialog.clear = Clear
# The folder key panel's **Browse…** button.
folder-key-dialog.browse = Browse…

# The help and the about panel.
help.title = Help — keyboard and mouse
help.about-title = About Emuterra
help.keyboard-heading = Keyboard
help.mouse-heading = Mouse
help.the-window = The window
help.close-the-window = Quit Emuterra
help.this-panel = This panel
help-page.tab-title = Help
help-page.search-placeholder = Search the keys and the mouse
help-page.about = About this build: version, paths and licenses
help-page.about-header = About this build
help.notices-missing = The notices file was not found beside the program.
help.telemetry-off = telemetry is off: this program sends nothing
help.telemetry-on-crash-off = telemetry is on, the crash reporter is off: crash files stay on this machine
help.telemetry-on-crash-ask = telemetry is on, the crash reporter asks: every report is shown before anything would leave this machine
help-page.shortcuts = Keyboard shortcuts
help-page.more-rows-one = { $count } more row below
help-page.more-rows-few = { $count } more rows below
help-page.more-rows-many = { $count } more rows below
help-page.no-hits = Nothing matches “{ $query }”.
help.quit-the-window = closes every window and ends their sessions
help.open-this-page = this page opens
help.mouse.right-click = Right-click
help.mouse.right-click-what = pastes or opens the context menu, as Settings say; Ctrl+right always opens the menu, Shift+right always pastes
help.mouse.middle-click = Middle-click
help.mouse.middle-click-what = paste
help.mouse.ctrl-wheel = Ctrl+wheel
help.mouse.ctrl-wheel-what = the terminal's text size
help.mouse.shift-end = Shift+End
help.mouse.shift-end-what = back to the live bottom
help.mouse.shift-page = Shift+PageUp / Shift+PageDown
help.mouse.shift-page-what = scroll the history one page
help.mouse.shift-home = Shift+Home
help.mouse.shift-home-what = to the oldest line

# The key is the row's **identity**.
help.bindings.new-tab = New tab
help.bindings.close-tab = Close tab
help.bindings.split-vertically = Split vertically
help.bindings.split-horizontally = Split horizontally
help.bindings.focus-cycle = Focus cycle
help.bindings.focus-pane-cycle = Focus pane cycle
help.bindings.swap-pane = Swap pane
help.bindings.session-browser = Session browser
help.bindings.quick-connect = Quick connect
help.bindings.show-sidebar = Show sidebar
help.bindings.tunnels-panel = Tunnels panel
help.bindings.terminal-search = Terminal search
help.bindings.broadcast = Broadcast (input to all)
help.bindings.parallel-exec-dialog = Parallel exec dialog
help.bindings.copy = Copy
help.bindings.paste = Paste
help.bindings.clear-screen = Clear screen
help.bindings.zoom = Zoom in/out
help.bindings.font-size-reset = Font size reset
help.bindings.repeat-last-command = Repeat the last command
help.bindings.reload-ssh-config = Reload ssh config
help.bindings.profile-fps = Profile (FPS)
help.bindings.new-window = New window
help.bindings.detach-session = Detach the session
help.bindings.help = Help
help.bindings.open-menu-bar = Open the menu bar
help.bindings.focus-region-forward = Focus region forward
help.bindings.focus-region-back = Focus region back
# The one row with **no key yet**: the reason it has none is a sentence of its
# own, and it is read out of the catalogue like every other one.

# The **first-run steps**: the title of the step and the label of the button
# that opens the panel it names.
onboarding.import-hosts.title = Import hosts or add one
onboarding.import-hosts.button = Import or add host…
onboarding.import-hosts.detail = Import from SSH config, PuTTY, or a .mxtsessions export.
onboarding.connect.title = Connect to a host
onboarding.connect.button = Connect…
onboarding.connect.detail = Check the host key prompt before trusting a server.
onboarding.find-files.title = Find remote files
onboarding.find-files.button = Open SFTP
onboarding.find-files.detail = Browse and transfer files in the SFTP pane.
onboarding.done = Done
onboarding.skip-step = Skip
onboarding.do-not-show-again = Do not show again

image-menu.save-as = Save as…
image-menu.open-with = Open with…
image-menu.copy-png = Copy PNG
image-menu.zoom = Zoom

# The image menu's **note** — the status strip's line while the menu is not
# drawn yet, and the line that says the menu is off. The frame is a sentence of
# its own: an English frame around Serbian labels is a mixed-language sentence,
# and a sentence a person reads is one language.
#
# The placeholder is written the **Rust** way (`{names}`) and not the house way
# (`{ $names }`): the row is the sentence a `format!` wrote, byte for byte.
image-menu.note = image selected — {names}
image-menu.off = image actions are off (images.actions = none)

# The **accessibility tree**'s node names. A screen reader says these, so they
# are sentences like any other — and they are the reader's **only** name for
# the thing they are on.
#
# `a11y.close` writes its placeholder the **Rust** way (`{name}`) and not the
# house way (`{ $name }`): the row is the sentence the tree's `format!` wrote,
# byte for byte, and a row that is byte for byte the old sentence is a row no
# picture can move.
a11y.menu-bar = Menu bar
a11y.toolbar = Toolbar
a11y.sidebar = Sidebar
a11y.quick-connect = Quick connect
a11y.host-filter = Filter hosts
a11y.sessions = Sessions
a11y.connected = connected
a11y.connection-connected = Connected to { $endpoint }
a11y.connection-failed = Connection to { $endpoint } failed
a11y.tag-filter = Filter by tag { $tag }
a11y.tag-remove = Remove tag { $tag }
a11y.remote-path = Remote path
a11y.tunnels = Tunnels
a11y.macros = Macros
a11y.tabs = Tabs
a11y.list = List
a11y.scroll-tabs-left = Scroll tabs left
a11y.scroll-tabs-right = Scroll tabs right
a11y.sheet-prev = Previous
a11y.sheet-next = Next
a11y.close = Close {name}
a11y.session = Session
a11y.tiles = Tiles
a11y.previous-page-of-tiles = Previous page of tiles
a11y.next-page-of-tiles = Next page of tiles
a11y.home = Home
a11y.start-local-terminal = Start local terminal
a11y.skip-first-run-steps = Skip the first-run steps
a11y.terminal = Terminal
a11y.categories = Categories
a11y.search-settings = Search settings
a11y.settings = Settings
# The colour picker: the chip's own name and the
# sheet's three controls. The chip's value is the effective colour.
a11y.colour-chip = { $label } colour
a11y.colour-hue = Hue
a11y.colour-square = Saturation and brightness
a11y.colour-hex = Hex colour value
a11y.scroll-up = Scroll up
a11y.scroll-down = Scroll down
a11y.scroll = Scroll
a11y.regular-expression = Regular expression
a11y.case-sensitive = Case sensitive
a11y.search-pattern = Search pattern
# The scrollback search strip's three buttons. Each name says **which match** it
# goes to, because the strip's own count (`2 of 12`) is the list they walk and
# the arrows do not say older or newer.
a11y.search-prev = Previous match
a11y.search-next = Next match
a11y.search-close = Close search
a11y.sidebar-width = Sidebar width
a11y.pane-divider = Pane divider
a11y.scrollback = Scrollback
a11y.jump-to-the-bottom = Jump to the bottom
a11y.menu = Menu
a11y.syntax-highlighting = Syntax highlighting
a11y.previous-value = Previous value
a11y.next-value = Next value
a11y.choose-value = Choose a value
a11y.buttons = Buttons

# The **tile view**'s own two sentences: the *Exit* button of the grid's bar
# and the checkbox beside a tile. The tile view draws them and the
# accessibility tree names them, so both read these rows — one sentence, two
# readers, and the reader hears what is on the screen.
#
# The placeholder is written the **Rust** way (`{title}`) and not the house way
# (`{ $title }`): the row is the sentence the tile view's `format!` wrote, byte
# for byte.
tile-view.exit = Exit
tile-view.check-label = Exclude "{title}" from MultiExec mode

# The **plural rule** — how this language counts.
#
# The rule names the **row** a count takes, and the rows it names are *one*,
# *few* and *many*. English has one plural for "not one", so the *few* row
# says what the *many* row says — the rule still names the row, and a language
# that counts differently (Serbian does) writes its own rule and its own rows.
plural.rule = one=1;few=2-4;many=5+

# The **Home tab**'s own sentences. The host count and its source are values,
# and the sentences that carry them are six rows — one for each plural
# category and source the page can say. **Which** row a count takes is the
# catalogue's rule (`plural.rule`) and not the window's.
home.start = Start local terminal
home.recent = Recent connections
home.title = Emuterra
home.subtitle = Secure connections, sessions and file transfers in one workspace.
home.get-started = Get started
home.new-session = New session
home.clear = Clear
home.connect = Connect
home.time-now = just now
home.time-minutes = { $n } min ago
home.time-hours = { $n } hr ago
home.time-days = { $n } days ago
home.progress = ✓ { $n } of 3 complete
home.recent-empty = Connections you open will appear here.
home.no-hosts = No hosts yet — the sidebar lists the hosts you chose
home.hosts-one = { $n } host — double-click one in the sidebar
home.hosts-few = { $n } hosts — double-click one in the sidebar
home.hosts-many = { $n } hosts — double-click one in the sidebar
home.hosts-one-from = { $n } host from { $source } — double-click one in the sidebar
home.hosts-few-from = { $n } hosts from { $source } — double-click one in the sidebar
home.hosts-many-from = { $n } hosts from { $source } — double-click one in the sidebar
home.hosts-one-closed = { $n } host
home.hosts-few-closed = { $n } hosts
home.hosts-many-closed = { $n } hosts
home.hosts-one-from-closed = { $n } host from { $source }
home.hosts-few-from-closed = { $n } hosts from { $source }
home.hosts-many-from-closed = { $n } hosts from { $source }
home.show-hosts = Show hosts
home.quick-connect = Quick connect…

# The **Quick connect** row's own hint — the row in the sidebar, which is not
# the Home page's line.
quick-connect.enter-typed = Connect to { $text }

# The host's details.
host-details-dialog.title-for = Edit session — { $host }
host-details-dialog.change-title = Change the password
host-details-dialog.password = Password
host-details-dialog.keys = Keys
host-details-dialog.identity = identity
host-details-dialog.type = type
host-details-dialog.fingerprint = fingerprint
host-details-dialog.note = note
host-details-dialog.agent = agent
host-details-dialog.unknown = unknown
host-details-dialog.holds-this-key = holds this key
host-details-dialog.does-not-hold-this-key = does not hold this key
host-details-dialog.not-asked = not asked
host-details-dialog.hide = Hide
host-details-dialog.show = Show
host-details-dialog.forget = Forget
host-details-dialog.rotate-key = Rotate key…
host-details-dialog.install-key = Install key…
host-details-dialog.server-keys = Server keys…
host-details-dialog.save-as-preset = Save as preset…
host-details-dialog.new-password = New password
host-details-dialog.again = Again
host-details-dialog.saved = saved
host-details-dialog.change-the-password-of = Change the password of { $alias }
host-details-dialog.the-password-goes-into = The password goes into { $store }.

# The per-session property sheet.
session-sheet.tab-basic = Basic
session-sheet.tab-advanced = Advanced
session-sheet.tab-terminal = Terminal
session-sheet.tab-keys = Keys
session-sheet.group-basic = Connection and sign-in
session-sheet.group-advanced = Connection options
session-sheet.group-terminal = Terminal
session-sheet.group-keys = Shortcuts for every host
session-sheet.alias = Alias
session-sheet.hostname = Hostname
session-sheet.remember = Remember the password
session-sheet.identity-file = Identity file
session-sheet.sftp-mode = File transfer protocol
session-sheet.sftp-mode-auto = Automatic
session-sheet.sftp-mode-sftp = SFTP
session-sheet.sftp-mode-scp = SCP
session-sheet.host-key-checking = Host key checking
session-sheet.host-key-checking-inherit = From SSH config ({ $word })
session-sheet.host-key-checking-ask = Ask
session-sheet.host-key-checking-accept-new = Accept new
session-sheet.host-key-checking-yes = Yes (strict)
session-sheet.host-key-checking-no = No (insecure)
bookmark.strict-choice-invalid = `{ $word }` is not one of yes, no, accept-new, ask, inherit
session-sheet.startup-macro = Startup macro
session-sheet.startup-macro-none = None
session-sheet.startup-macro-missing = No longer on this machine.
session-sheet.startup-macro-help = Runs automatically when this host connects.
session-sheet.link-settings-terminal = Settings › Terminal
session-sheet.link-keybindings = Keyboard shortcuts (all hosts)…
session-sheet.no-bookmark = This host lives only in the ssh config — import it to edit it.
session-sheet.copied-the-typed = The password you typed was copied — OK is what saves it.
session-sheet.copied-the-saved = The saved password was copied; the clipboard is cleared in a while.
session-sheet.wrote = Written to { $files }.
session-sheet.wrote-password = The password was saved in the credential store.
session-sheet.wrote-password-moved = It is saved under the new address; the old one is still in the store.
session-sheet.not-a-port = { $value } is not a port — a port is a number from 1 to 65535
session-sheet.not-a-switch = { $value } is not a switch — a checkbox takes true or false
session-sheet.read-only = This row cannot be changed here.
session-sheet.identity-private-used = Using the private key { $name }; the .pub file is the public half.
session-sheet.identity-is-public = This is a public key (.pub). Choose the private key file (same name without .pub).
session-sheet.tags = Tags
session-sheet.note = Note
session-sheet.add-tag = Add tag…
session-sheet.tag-invalid = Tags must use letters, numbers, dot, underscore or hyphen, up to 32 characters

# The host key.
host-key.unknown-title = Verify the host key
host-key.changed-title = Verify the changed host key
host-key.changed-warning = The key this server offers does not match the recorded one.
host-key.authenticity = The authenticity of this host cannot be established.
host-key.replace = Replace the key
host-key.connect-anyway = Connect anyway
host-key.key-type-bits = Key type: { $algorithm } ({ $bits } bits).
host-key.key-type-unknown = Key type: { $algorithm } (the length is not known).
# The one instruction the changed-key panel asks the person to carry out. It is
# a row of its own, **before** the two values, and it is the sentence that was
# cut at its end in the capture (`Compare the fingerprint w…`).
host-key.verify = Verify the new fingerprint with the server administrator before replacing the saved key.
# The two labels of the changed-key panel's fingerprint table. Each label row
# carries its own **Copy** action (`button-copy`), because a value a person has
# to compare against a note they cannot open from this window is a value they
# must be able to **move**: a retyped base-64 character is a comparison that is
# quietly wrong. The value stands alone on the row under its label, so both
# values begin at the panel's own left edge and neither is ever cut.
host-key.saved-fingerprint = Saved fingerprint
host-key.new-fingerprint = New fingerprint
# The strip's sentence after each copy. The copy is not an answer: the same
# question stays on the screen.
host-key.copied-saved = The saved fingerprint was copied to the clipboard.
host-key.copied-new = The new fingerprint was copied to the clipboard.
host-key.recorded-bits = The recorded key is { $bits } bits.
host-key.recorded-length-unknown = The recorded key's length is not known.
host-key.offers = The key the server offers now:
host-key.changed-explain = Someone could be intercepting this connection, or the server was reinstalled.
# Where the recorded key lives. A profile with eight `Include`d files has exactly
# one answer to "which file says this", and that answer is the panel's provenance
# row — under Details, because it is not part of the comparison.
host-key.recorded-in = Recorded in { $file }, line { $line }.
host-key.fingerprint-label = Fingerprint
host-key.recorded-details = The recorded key:
host-key.policy-ask = Ask before trusting an unknown key; refuse a changed one.
host-key.policy-yes = Refuse every key that is not recorded.
host-key.policy-no = Connect whatever the key is.
host-key.policy-accept-new = Trust a new host without asking; refuse a changed key.
host-key.policy-other = A policy this window has no words for.
host-key.not-a-question = Not a host key question
host-key.not-a-question-body = This panel was asked to draw a host key question and given something else, so it has nothing to show. The connect was refused.

# The host manager. The **Hosts page**'s own title: the host list is a
# **tab** in the strip now, and the tab says the same word the page's title
# says.
hosts-page.title = Hosts
host-manager.filter = Filter
host-manager.import = Import…
host-manager.details = Details…
host-manager.new = New…
host-manager.keys-in-group = Keys in group…
# The checklist is an inline row of the manager's page, so its foot is the page's
# one foot and the manager's own buttons are off the screen while it is open. The
# sentence says that, and says the door.
host-manager.no-host-matches-filter = No host matches the filter.
host-manager.problems-one = { $count } line of the ssh config could not be read — Tools → SSH config diagnostics
host-manager.problems-few = { $count } lines of the ssh config could not be read — Tools → SSH config diagnostics
host-manager.problems-many = { $count } lines of the ssh config could not be read — Tools → SSH config diagnostics

# The one grouping by folder, shared by the host picker and the host manager.
host-groups.no-folder = No folder

host-picker.title = Choose the hosts
host-picker.filter = Filter
host-picker.select-all = Select all
host-picker.select-none = Select none
host-picker.use = Use these hosts

# The import wizards.
import-dialog.title = Import from another program
import-program.putty = PuTTY
import-program.rdm = Remote Desktop Manager
import-program.securecrt = SecureCRT
import-program.csv = CSV file
import-program.emuterra = Emuterra export
import-dialog.ssh-config-title = Import from SSH config
import-dialog.title-from = Import from { $source }
import-dialog.filter = Filter
import-dialog.column = { $role } column
import-dialog.no-host-here-that-is = No host here that is not imported yet.
import-dialog.skipped = Skipped { $name }: { $reason }.
import-dialog.import = Import
import-dialog.select-all-in-group = Select all in group
import-dialog.apply-mapping = Apply mapping
import-dialog.the-hosts-of-another-program = The hosts of another program: PuTTY, Remote Desktop Manager, SecureCRT or a CSV file.
import-dialog.program = Program
import-dialog.path = Path
import-dialog.load = Load

# The keyboard-interactive prompt.
kbdint-dialog.title-for = Answer { $host }’s question
kbdint-dialog.server = Server
kbdint-dialog.use-saved = Use the saved password
kbdint-dialog.send = Send
kbdint-dialog.not-a-question = Not a keyboard-interactive question
kbdint-dialog.not-a-question-body = This panel was asked to draw a keyboard-interactive question and given something else, so it has nothing to show. The connect was refused.

# The folder's keys, one host at a time.
key-batch-dialog.title = Rotate the keys in this folder
key-batch-dialog.made-by-the-first-run =  — made by the first run
key-batch-dialog.each-host-runs-only-when = Nothing runs by itself: Run acts on the ticked host, or on the next one that is not done, one at a time.
key-batch-dialog.no-host-is-directly-in = No host is directly in this folder.
key-batch-dialog.step = step { $number } ({ $step }): { $detail }; { $server }; { $files }
key-batch-dialog.run-button = Run
key-batch-dialog.col-host = Host
key-batch-dialog.col-state = State
key-batch-dialog.col-action = Action

# The key generator.
keygen-dialog.title = Generate a key
keygen-dialog.kind = Kind
keygen-dialog.kind-not-the-schema-s = The kind of key is not one of the schema's: { $why }.
keygen-dialog.comment = Comment
keygen-dialog.passphrase = Passphrase
keygen-dialog.confirm-passphrase = Confirm passphrase
keygen-dialog.file = File
keygen-dialog.generate = Generate

# The clipboard panel.
osc52.title = Clipboard
osc52.title-for = Allow the clipboard write?
osc52.text-label = Text

# The passphrase prompt. The title names the goal and its subject, and the heading
# is the **key's own state** — the title bar already says the goal, so the body
# must not say it a second time.
passphrase-dialog.title = Unlock the key with its passphrase
passphrase-dialog.label = Passphrase
passphrase-dialog.remember = Remember the passphrase
passphrase-dialog.not-a-passphrase-question = Not a passphrase question
passphrase-dialog.not-a-passphrase-question-body = This panel was asked to draw a passphrase question and given something else, so it has nothing to show. The connect was refused.

# The password prompt. The host, the port and the user are the body's heading; the
# title says what the panel is for.
password-dialog.title = Connect with a password
password-dialog.label = Password
password-dialog.wrong-password = Wrong password.
passphrase-dialog.wrong-passphrase = Wrong passphrase.
password-dialog.remember = Remember the password
password-dialog.host-key-warning = This host's key was confirmed in this session, so the password is kept for this session only and is not stored.
password-dialog.not-a-password-question = Not a password question
password-dialog.not-a-password-question-body = This panel was asked to draw a password question and given something else, so it has nothing to show. The connect was refused.

# The secret a program over the socket asks for.
secret-dialog.title = A program is asking for a secret
secret-dialog.label = Secret
secret-dialog.repeat = Type the secret again
secret-dialog.answer = Answer
secret-dialog.not-a-secret-question = Not a secret question
secret-dialog.not-a-secret-question-body = This panel was asked to draw a secret question and given something else, so it has nothing to show. The question was refused.

# The MCP confirmation panel. It shows a tool's exact text before it is typed
# into a live session, and its default button is *Refuse*.
ai-confirm.title = Confirm the AI tool's text
ai-confirm.heading = An AI tool wants to type into a session
ai-confirm.heading-request = An AI tool asks to use this window
ai-confirm.title-request = Confirm the AI tool's request
ai-confirm.tool = Tool
ai-confirm.host = Host
ai-confirm.reason = Rule
ai-confirm.local = the local machine
ai-confirm.exact = Exact text
ai-confirm.request = Request
ai-confirm.nothing-sent = Nothing has been sent yet.
ai-confirm.allow = Allow
ai-confirm.allow-session = Allow while connected
ai-confirm.allow-always = Always on this host
ai-confirm.remember = Remember as
ai-confirm.remember-tool = { $tool }, any session on this host
ai-confirm.refuse = Refuse
ai-confirm.too-long = the request is too long to be shown for approval
mcp-activity.title = AI agent activity
mcp-activity.empty = No AI agent calls yet.
mcp-activity.close = Close
mcp-activity.outcome-allowed = allowed
mcp-activity.outcome-refused = refused
mcp-activity.outcome-error = error
mcp-activity.no-target = this window
mcp-activity.detail = { $target } · { $outcome }
mcp-activity.with-text = { $head } — { $text }
mcp-activity.with-note = { $head } · { $note }

# The paste panel.
paste-dialog.title = Paste clipboard data
paste-dialog.paste = Paste
paste-dialog.paste-without-the-newlines = Paste without newlines
paste-dialog.check.homograph = Mixed-script word
paste-dialog.check.pipe-to-shell = Piped into a shell
paste-dialog.check.invisible = Invisible character
paste-dialog.check.redirect-profile = Redirect into a profile
paste-dialog.check.unpack-to-root = Unpacked over root
paste-dialog.check.newline = Multiple lines
paste-dialog.larger-than-the-warning = This paste is larger than the { $warning_kb } KB warning.
# The paste panel was answered, but every session it was asked for has closed
# in the meantime: nothing is typed, and the strip says why.
paste-dialog.session-gone = The session this paste was asked for is closed — nothing was pasted.

# The presets.
preset-dialog.save-title = Save as preset
preset-dialog.save-title-for = Save as preset — { $alias }
preset-dialog.new-title = New host
preset-dialog.the-preset-carries-the-session = The preset carries the session's settings: the authentication mode, and not the host.
preset-dialog.none-saved-yet = — (none saved yet)
preset-dialog.name = Name
preset-dialog.host = Host
preset-dialog.user = User
preset-dialog.port = Port
preset-dialog.preset = Preset

# The key rotation.
rotate-dialog.title = Rotate key
rotate-dialog.install-title = Install key
rotate-dialog.install-title-for = Install a key on { $host }
rotate-dialog.title-for = Rotate a key on { $host }
rotate-dialog.install-description = { $host } uses a password. A key is added to it and tested before the host switches to it.
rotate-dialog.install-new-key = New key for this host (default)
rotate-dialog.install-folder-key = Folder key: { $folder }
rotate-dialog.install-existing-key = Existing key file…
rotate-dialog.install-existing-file = the existing private key file you choose
rotate-dialog.path = Path
rotate-dialog.install-key-help = The file that will be created or used: { $file }.
rotate-dialog.the-old-key-is-removed-only-after = The old key is removed only after the new one has authenticated
rotate-dialog.the-host-is-pointed-at-the-new-key = The host is pointed at the new key only after it has authenticated; the password stays valid
rotate-dialog.done = Done
rotate-dialog.the-new-key-is = The new key is { $identity } ({ $origin })
rotate-dialog.the-old-key-was-retired-to = The old key was retired to { $retired }
rotate-dialog.the-old-key-was-kept = The old key was kept: { $users } still use it
rotate-dialog.the-old-key-was-kept-config = The old key was kept: the SSH config names it ({ $places })
rotate-dialog.the-old-key-was-kept-default = The old key was kept: it has a default name, which every host without an IdentityFile uses
rotate-dialog.the-old-key-was-kept-folder = The old key was kept: it is the chosen key of the folder { $folders }
rotate-dialog.the-old-key-was-kept-unread = The old key was kept: who else uses it cannot be checked ({ $problem })
rotate-dialog.failed = Failed
rotate-dialog.the-run-stopped-at-step = The run stopped at step { $number } ({ $step }): { $detail }
rotate-dialog.the-server = The server's authorized_keys holds { $server }
rotate-dialog.the-files = The files: { $files }
rotate-dialog.step-name-generate = generate
rotate-dialog.step-name-append = append
rotate-dialog.step-name-verify = verify
rotate-dialog.step-name-remove-old = remove old key
rotate-dialog.step-name-point-at = point the host at it
rotate-dialog.server-unknown = The server's authorized_keys was not read
rotate-dialog.server-neither = The server's authorized_keys holds neither key
rotate-dialog.server-old-only = only the old key
rotate-dialog.server-both = both the old and the new key
rotate-dialog.server-new-only = only the new key
rotate-dialog.server-new-and-password = the new key, and the password still works
rotate-dialog.files-untouched = nothing was written
rotate-dialog.files-new-written = the new private key was written; the old one is where it was
rotate-dialog.files-old-retired = the new private key was written and the old one was renamed
rotate-dialog.origin-generated = generated
rotate-dialog.origin-reused = reused
rotate-dialog.origin-chosen = chosen
rotate-dialog.note-key-ready = { $whose }, { $origin }: { $path } ({ $fingerprint })
rotate-dialog.note-whose-folder = the key of the folder { $folder }
rotate-dialog.note-whose-chosen = the chosen key
rotate-dialog.note-whose-own = a key of the host's own
rotate-dialog.note-key-already-there = the new key was already on the server
rotate-dialog.note-key-added = the new key was added to the server's authorized_keys
rotate-dialog.note-key-authenticated = the new key authenticated on a second connection
rotate-dialog.note-kept-without-bookmark = the host cannot be pointed at the new key, so the old key was kept
rotate-dialog.note-old-not-on-server = the old key was not on the server
rotate-dialog.note-old-removed = the old key was removed from the server's authorized_keys
rotate-dialog.note-old-to-be-kept = the old key was to be kept
rotate-dialog.note-no-old-key = there is no old key to remove; the password stays valid
rotate-dialog.note-no-bookmark-named = no bookmark was named, so the host was not pointed at the new key
rotate-dialog.note-host-uses = the host now uses { $path }
rotate-dialog.note-no-key-to-replace = the host has no private key to replace; a host that uses a password gets its first key with an install (emt key install { $host }, or Install key…)
rotate-dialog.note-old-unreadable = the key that is being replaced cannot be read, so its line on the server cannot be identified: { $problem }
rotate-dialog.note-host-has-key = the host already has a private key ({ $path }); a key is replaced with a rotation, not an install: emt key rotate { $host }, or Rotate key…
rotate-dialog.note-chosen-in-use = { $path } is the key the host already uses; choose another key, or `group` / `host` for a new one
rotate-dialog.note-chosen-missing = the chosen key { $path } does not exist
rotate-dialog.note-public-unreadable = the public half of { $path } cannot be read or derived: { $problem }
rotate-dialog.note-no-public-line = { $path } has no authorized_keys line
rotate-dialog.note-unreachable = the server could not be reached: { $problem }
rotate-dialog.note-not-authenticated = the new key did not authenticate: { $problem }
rotate-dialog.note-read-failed = the server's authorized_keys could not be read: { $problem }
rotate-dialog.note-read-exit = the server's authorized_keys could not be read: the command exited with { $status }: { $stderr }
rotate-dialog.note-write-failed = the server's authorized_keys could not be written: { $problem }
rotate-dialog.note-write-exit = the server's authorized_keys could not be written: the command exited with { $status }: { $stderr }
rotate-dialog.install-new-file = { $host }_{ $type }_{ $date } in ~/.ssh
rotate-dialog.key = Key
rotate-dialog.key-help = A group, a host, or a key file. Empty uses the default.
rotate-dialog.current-key = Current key
rotate-dialog.host-label = Host
rotate-dialog.folder-label = Folder
rotate-dialog.host-line = { $name } ({ $alias })
rotate-dialog.browse = Browse…
rotate-dialog.step-1 = 1. The new key is generated (or the key file you chose is used).
rotate-dialog.step-2 = 2. The new public key is added to the server.
rotate-dialog.step-2-install = 2. The public key is added to the server.
rotate-dialog.step-3 = 3. A test login with only the new key has to succeed.
rotate-dialog.step-4 = 4. Only then the old key is removed, and the host is pointed at the new one.
rotate-dialog.step-4-install = 4. Then the host is pointed at the key; the password stays valid.
rotate-dialog.picked-private = Using the private key next to it: { $path }
rotate-dialog.pub-without-private = There is no private key next to { $path }.
rotate-dialog.not-a-key = { $path } is not a private key file.
rotate-dialog.no-picker = There is no file picker on this machine — type the key path in the field.
rotate-dialog.default-own = a new key of the host's own ({ $host }_{ $type }_{ $date })
rotate-dialog.default-folder = the generated key of the folder { $folder }
rotate-dialog.default-file = the key file { $file }
rotate-dialog.by-default-the-host-gets = By default the host gets { $target }
rotate-dialog.install = Install
rotate-dialog.rotate = Rotate

# The settings page.
settings-page.default-label = Default: { $default }
settings-page.list-more = +{ $count } more entries, click to edit
settings-page.font-default = Default ({ $face })
settings-page.font-not-installed = { $name } (not installed)
settings-page.reset = Reset
settings-page.search-placeholder = Search settings
settings-page.clamped-max = { $used } is the maximum
settings-page.clamped-min = { $used } is the minimum
settings-page.number-range = A number, { $min } to { $max }
settings-page.number-min = A number, { $min } or more
settings-page.number-max = A number, { $max } or less
settings-page.number-any = A number
settings-page.foot-changed = { $changed } changed
# The armed shortcut capture: the field's own strip
# sentences. The panel's `keybindings-dialog.recording/pending/cancelled` are
# reused beside these — one machine, one vocabulary.
settings-page.capturing = press a shortcut for { $label } — Esc cancels
settings-page.captured = { $label } = { $sequence } — press Enter to keep it
settings-page.capture-refused = not recorded: { $why }
settings-page.unit-ms = ms
settings-page.unit-px = px
settings-page.unit-s = s
settings-page.unit-kb = KB
settings-page.unit-mb = MB

# The colour picker: the sheet's own sentences — its
# title, what it opened on, what *Reset* writes, and why a typed hex is not
# one. The window's common button words (*Cancel*, *OK*) are reused beside
# these — one word, one row.
colour-picker.title = Pick a colour — { $label }
colour-picker.opened = Colour picker — { $label }
colour-picker.inherit-theme = Use the theme's colour
colour-picker.inherit-palette = Use the palette's colour
colour-picker.inherit-default = Use the default colour
colour-picker.invalid-hex = not a colour — write #rgb or #rrggbb
settings-page.unit-bytes = bytes
settings-page.unit-lines = lines
settings-page.unit-pt = pt
settings-page.unit-hz = Hz
settings-page.unit-h = h
settings-page.unit-bps = B/s
settings-page.unit-em = em
settings-page.search-clear = Clear search
settings-page.keybindings-link = Edit shortcuts in the Keybindings dialog…
settings-page.help-disclosure = Help
settings-page.category-general = General
settings-page.category-appearance = Appearance
settings-page.category-terminal = Terminal
settings-page.category-mouse = Mouse & clipboard
settings-page.category-keyboard = Keyboard
settings-page.category-shell = Shell & sessions
settings-page.category-ssh = SSH
settings-page.category-transfer = File transfer
settings-page.category-tunnels = Tunnels
settings-page.category-ai = AI
settings-page.category-search = Search & filter
settings-page.category-advanced = Advanced
settings-page.about-build = This build
settings-page.about-as-configured = As this window is configured
settings-page.about-version = Version
settings-page.about-settings = Settings file
settings-page.about-ssh-config = SSH config
settings-page.about-bookmarks = Bookmarks
settings-page.about-logs = Logs
settings-page.about-crash-files = Crash files
settings-page.about-telemetry = Telemetry
settings-page.about-notices = Notices and licenses
settings-page.about-command-line = Command line
settings-page.about-command-line-value = emt config reads and writes every key in this file.
settings-page.about-theme = Theme
settings-page.about-terminal-font = Terminal font
settings-page.about-interface-font = Interface font
settings-page.tab-title = Settings

settings-page.group-general-startup = Startup
settings-page.group-general-updates = Updates
settings-page.group-general-privacy = Logs & privacy
settings-page.group-appearance-theme = Theme
settings-page.group-appearance-interface = Interface
settings-page.group-appearance-motion = Motion
settings-page.group-appearance-sidebar = Sidebar & tree
settings-page.group-appearance-chrome-colours = Window colours
settings-page.group-terminal-text = Text
settings-page.preview = Preview
settings-page.group-terminal-rendering = Text rendering
settings-page.group-terminal-cursor = Cursor
settings-page.group-terminal-colours = Colours
settings-page.group-terminal-syntax = Syntax highlighting
settings-page.group-terminal-scrollback = Scrollback
settings-page.group-terminal-bell = Bell
settings-page.group-terminal-behaviour = Behaviour
settings-page.group-mouse-selection = Selection
settings-page.group-mouse-mouse = Mouse
settings-page.group-mouse-clipboard = Clipboard
settings-page.group-mouse-links = Links
settings-page.group-keyboard-terminal-shortcuts = Terminal shortcuts
settings-page.group-keyboard-window-shortcuts = Window shortcuts
settings-page.group-keyboard-files-shortcuts = File shortcuts
settings-page.group-keyboard-behaviour = Behaviour
settings-page.group-shell-shell = Shell
settings-page.group-shell-bookmarks = Bookmarks
settings-page.group-shell-macros = Macros
settings-page.group-shell-serial = Serial
settings-page.group-shell-parallel = Parallel execution
settings-page.group-shell-export = Export
settings-page.group-ssh-connection = Connection
settings-page.group-ssh-authentication = Authentication
settings-page.group-ssh-compatibility = Compatibility
settings-page.group-ssh-credentials = Credentials
settings-page.group-ssh-security = Security
settings-page.group-transfer-browser = File browser
settings-page.group-transfer-queue = Queue
settings-page.group-transfer-performance = Performance
settings-page.group-transfer-reliability = Reliability
settings-page.group-transfer-verify = Verify
settings-page.group-tunnels-tunnels = Tunnels
settings-page.group-tunnels-reconnect = Reconnect
settings-page.group-ai-profile = Profile
settings-page.group-ai-budget = Budget
settings-page.group-ai-retry = Retry
settings-page.group-ai-mcp = MCP
settings-page.group-search-search = Search
settings-page.group-search-filter = Filter
settings-page.group-advanced-rendering = Rendering
settings-page.group-advanced-limits = Limits
settings-page.group-advanced-metrics = Interface metrics
settings-page.group-advanced-cli = CLI
settings-page.group-advanced-images = Images

# The syntax editor.
syntax-editor.title-for = Edit syntax definition — { $slot }
syntax-editor.slot = Slot "{ $slot }" — the file is { $file }
syntax-editor.definition = Definition
syntax-editor.name = Name
syntax-editor.matchers = Matchers
syntax-editor.regular-expressions = Regular expressions
syntax-editor.case-sensitive = Case sensitive
syntax-editor.file = File
syntax-editor.fill-with-samples = Fill with samples
# The **sections** of the editor: one selector, three local sections, every
# field reachable.
syntax-editor.section = Section
syntax-editor.tab-general = General
syntax-editor.tab-rules = Rules
syntax-editor.tab-colours = Colours

# The transfer queue's panel.
transfer-queue.files = Files
files.dragged = "{ $name }" is on its way to the other pane.
files.opened = "{ $path }" was opened.
files.open-failed = "{ $path }" could not be opened: { $reason }
transfer-queue.skipped = The destination was there and the transfer was skipped.
# The row asked its question, and the session the plan was queued for closed
# before the answer arrived: the row is cancelled and no other host's engine
# is started for it.
transfer-queue.session-gone = The session this transfer was queued for is closed — the row was cancelled.
transfer-queue.retry-session-gone = The session of { $host } is closed — nothing was sent.
transfer-queue.retry-unavailable = { $name } cannot be repeated — queue it again.
transfer-queue.overwrite = Overwrite
transfer-queue.skip = Skip
transfer-queue.rename = Rename
transfer-queue.transfers = Transfers
transfer-queue.column-name = Name
transfer-queue.column-size = Size
transfer-queue.column-modified = Modified
transfer-queue.column-type = Type
transfer-queue.sort-ascending = ascending
transfer-queue.sort-descending = descending
transfer-queue.sorted-by = sorted by { $column }, { $direction }
transfer-queue.local-label = Local
transfer-queue.remote-label = Remote
transfer-queue.copy = Copy (F5)
transfer-queue.move = Move (F6)
transfer-queue.pause = Pause
transfer-queue.resume = Resume
transfer-queue.cancel-all = Cancel all
# The queue's own *Cancel* stops **the chosen row**, and the word says so:
# beside *Cancel all* a plain *Cancel* is a question about which is which.
transfer-queue.cancel-selected = Cancel selected
# The failed row's own **Retry**: the transfer runs again, with the file it
# moved before and the conflict rule the settings carry.
transfer-queue.retry = Retry

# The vault. The title says the goal and its subject and works for both shapes of
# the panel — `vault-dialog.new-vault` and `vault-dialog.locked` say which one it
# is; the field's own label stays `vault-dialog.label-master`.
vault-dialog.title = Enter the master password for the vault
vault-dialog.new-vault = A new vault
vault-dialog.locked = The vault is locked
vault-dialog.label-master = Master password
vault-dialog.label-repeat = Repeat the master password
vault-dialog.remember = Remember on this computer
vault-dialog.remember-note = Any program running as you on this computer can then open the vault without the master password.
vault-dialog.remember-unavailable = The master password cannot be remembered here: the OS keyring is not available ({ $reason }).
vault-dialog.remembered-refused = The remembered master password could not be opened on this computer (another user or machine saved it, or the file was changed), so it was forgotten.
vault-dialog.remembered-wrong = The remembered master password no longer opens this vault (the master password was changed), so it was forgotten.
vault.delete = Delete
vault-dialog.reason-read = To read the saved password for { $what }, Emuterra needs the vault because no system keychain is running.
vault-dialog.reason-save = To save the password for { $what }, Emuterra needs a vault because no system keychain is running.
vault-dialog.reason-read-secret = To read the saved secret { $what }, Emuterra needs the vault because no system keychain is running.
vault-dialog.reason-save-secret = To save the secret { $what }, Emuterra needs a vault because no system keychain is running.
vault-dialog.not-a-vault-question = Not a vault question
vault-dialog.not-a-vault-question-body = This panel was asked to draw a vault question and given something else, so it has nothing to show. The vault was not unlocked.

# The parallel dialog.
parallel-dialog.title = Run a command on hosts
parallel-dialog.nothing-to-run = Enter the hosts to run the command on.
parallel-dialog.title-for-one = { $count } host
parallel-dialog.title-for-few = { $count } hosts
parallel-dialog.title-for-many = { $count } hosts
parallel-dialog.hosts = Hosts
parallel-dialog.choose = Choose…
parallel-dialog.command = Command
parallel-dialog.parallel = Hosts at once
parallel-dialog.timeout = Timeout
parallel-dialog.kill-on-failure = Stop the rest if one fails
parallel-dialog.preview-heading = The hosts it will run on
parallel-dialog.results-title = The run
parallel-dialog.detail-title = The whole output
parallel-dialog.running = The run is going on.
parallel-dialog.cancel-run = Cancel run
parallel-dialog.retry = Retry the failed rows
button-run = Run
parallel-dialog.confirm-one = This will run on { $hosts } host — press Run again to go ahead
parallel-dialog.confirm-few = This will run on { $hosts } hosts — press Run again to go ahead
parallel-dialog.confirm-many = This will run on { $hosts } hosts — press Run again to go ahead
parallel-dialog.mode = View
parallel-dialog.mode-table = Table
parallel-dialog.mode-stream = Stream
parallel-dialog.mode-unified = Unified
parallel-dialog.hosts-hint = One alias per space (web-1 db-1), or a query: group:PROD user:deploy.
parallel-dialog.hosts-comma-hint = Separate the aliases with spaces — a comma is not a separator
parallel-dialog.refusal-unknown = { $names } are not hosts
parallel-dialog.refusal-unknown-one = { $name } is not a host
parallel-dialog.refusal-empty = No host matches the selection.
parallel-dialog.refusal-too-many-one = The selection matches { $count } host, and the maximum is { $max }.
parallel-dialog.refusal-too-many-few = The selection matches { $count } hosts, and the maximum is { $max }.
parallel-dialog.refusal-too-many-many = The selection matches { $count } hosts, and the maximum is { $max }.

# The scrollback search.
search.still-searching = still searching: { $n } of { $m } so far for "{ $needle }"

# The updater's panel.
update.title = Check for updates
update.server = Update server
update.no-server = not configured
update.channel = Channel
update.automatic = Automatic check
update.on = on
update.off = off
update.available = Version { $version } is available.
update.nothing-new = There is nothing newer to install.
update.not-configured = Updates are not configured — set update.url to an update server.
update.checking = Checking for updates…
update.cannot-check = Cannot check for updates: { $why }
update.up-to-date = You are up to date.
update.staged = Version { $version } is waiting for the next start.
update.test-key = This build carries the published test key, so nothing can be installed.
update.install = Install…
update.confirm-title = Install the update?
update.confirm-body = Version { $version } will be installed at the next start.
update.confirm-button = Install
update.refused-test-key = This build carries the published test key, so nothing can be installed.
update.refused-in-the-window = The install is done by "emt update install".

# The licences panel.
licences.title = Licenses
licences.path-label = Notices file
folder-key-dialog.key-label = Key
folder-key-dialog.value-none = none of its own, its hosts use the global key setting
folder-key-dialog.value-generate = generates its own key
key-batch-dialog.folder-label = Folder
key-batch-dialog.key-label = Key
host-key.host-label = Host
licences.count = { $crates } crates, { $assets } assets
licences.missing = The notices file was not found beside the program.

# The tunnels panel.
tunnels.no-driver = The tunnels of this window need a driver — the binary installs the SSH-backed one.
tunnels.queue-full = The tunnel worker is busy. Commands not sent: { $count }. Try again in a moment.

# The serial console in the window.
serial.section = Serial
serial.disconnected = The serial port { $port } is disconnected.
serial.disconnected-reason = The serial port { $port } is disconnected: { $reason }
serial.open-failed = The serial port { $port } could not be opened: { $reason }
serial.unknown-device = There is no serial device called { $device }.
serial.device-back = The device { $port } is back.
serial.device-back-note = the device { $port } is back
serial.reconnect-failed = The device { $port } could not be opened again: { $reason }
serial.log-failed = The log of the device { $port } could not be opened: { $reason }
serial.log-stopped = The log of the device { $port } stopped: { $reason }
serial.backlog = The serial port { $port } is not accepting output: { $bytes } bytes are waiting.

# The tunnels' form and the two questions the panel asks.
tunnel-form.title = Add a tunnel
tunnel-form.kind = Kind
tunnel-form.name = Name
tunnel-form.session = Host
tunnel-form.bind = Bind
tunnel-form.port = Port
tunnel-form.target-host = Target host
tunnel-form.target-port = Target port
tunnel-form.autostart = Start it with the session
tunnel-form.kind-local = Local (-L)
tunnel-form.kind-remote = Remote (-R)
tunnel-form.kind-dynamic = SOCKS5 proxy (-D)
tunnel-form.add = Add
tunnel-form.save = Save
tunnel-form.edit-title = Edit the tunnel
tunnel-form.delete-title = Delete tunnel { $name }?
tunnel-form.delete = Delete
tunnel-form.delete-text = It will be removed from the tunnels file.
tunnel-form.delete-running = The tunnel is running. It will be stopped and removed from the tunnels file.
tunnel-form.restart-title = Restart this tunnel?
tunnel-form.restart = Restart it
tunnel-form.restart-text = The tunnel "{ $name }" is running. It will be restarted with the new settings.
tunnel-form.cancel = Cancel
tunnel-form.expose-title = Expose { $name } to the network?
tunnel-form.expose-confirm = Expose it
tunnel-form.conflict-title = That port is taken
tunnel-form.conflict = The port { $port } on { $bind } is already in use.
tunnel-form.change-port = Use port { $port }
tunnel-form.pick-free = Pick a free port
tunnel-form.no-name = The tunnel needs a name.
tunnel-form.no-session = The tunnel needs the host it rides.
tunnel-form.no-port = The tunnel needs a port.
tunnel-form.bad-port = "{ $port }" is not a port.
tunnel-form.zero-port = The tunnel needs a port of its own.
tunnel-form.no-target = The tunnel needs the address the traffic goes to.
tunnel-form.no-target-port = The tunnel needs the port the traffic goes to.
tunnels.added = The tunnel "{ $name }" was added.
tunnels.saved = The tunnel "{ $name }" was saved.
tunnels.deleted = The tunnel "{ $name }" was deleted.
tunnels.not-stored = The tunnel "{ $name }" is not in the tunnels file (it rides a bookmark), so it cannot be changed here.
tunnels.name-taken = A tunnel called "{ $name }" is already there.
tunnels.not-added = The tunnel was not added: { $reason }
tunnels.no-store = This window cannot write the tunnels file — the program installs the store.
tunnels.stored-not-read = The tunnels file could not be read: { $reason }
tunnels.stored-not-loaded = The stored tunnel "{ $name }" could not be loaded: { $reason }

# The tunnels panel's rows: the **reorder** and the **bookmark's**
# tunnels that start with their session.
tunnels.moved = The tunnel "{ $name }" was moved.
tunnels.not-moved = The tunnel is already at the end of the list.
tunnels.order-not-saved = The order of the tunnels was not saved: { $reason }
tunnels.autostart-started = The tunnels of the bookmark "{ $name }" started with the session.
tunnels.autostart-failed = The tunnel "{ $name }" of the bookmark did not start: { $reason }

# The macro recorder's name panel.
macro-dialog.title = Record macro
macro-dialog.name = Name
macro-dialog.name-help = Choose a short name for the saved macro.
macro-dialog.record = Record
macro-dialog.edit-title = Edit macro name

# The **macros panel**'s four actions — the sidebar's own row of buttons.
macro-panel.record = Record
macro-panel.stop = Stop
macro-panel.play = Play
macro-panel.delete = Delete
macro-steps.title = Edit macro steps
macro-steps.steps = Steps
macro-steps.value = Step content
macro-steps.ms = Delay or timeout
macro-steps.up = Move up
macro-steps.down = Move down
macro-steps.delete = Delete step
macro-steps.record-key = Record key
macro-steps.key-picker = Key
macro-steps.key-picker-help = Choose a key from the dropdown, then press Add key.
macro-steps.key = Key: { $key }
macro-steps.text = Text: { $text }
macro-steps.paste = Paste: { $text }
macro-steps.wait = Wait { $ms } ms
macro-steps.recording-key-help = Press the key chord to add it. Escape cancels capture.
macro-steps.escaped-help = Use \n or \t for tabs and line breaks, and byte escapes such as \x1b.
macro-steps.value-wait-for = Text to wait for
macro-steps.value-call = Macro to call
macro-steps.value-folder = Folder name
macro-steps.help-wait-for = The text to wait for, and how long to wait.
macro-steps.help-call = The name of the macro to run.
macro-steps.help-folder = The name of the group of steps.
macro-steps.help-mouse = A gesture is kept as it was recorded.
macro-steps.empty = This macro has no steps.
macro-steps.wait-for = Wait for "{ $text }" ({ $timeout })
macro-steps.wait-default = default timeout
macro-steps.wait-ms = { $ms } ms
macro-steps.mouse = Mouse { $kind } at row { $row }, column { $col }
macro-steps.call = Call macro { $name }
macro-steps.folder-one = Folder { $name } ({ $count } step)
macro-steps.folder-few = Folder { $name } ({ $count } steps)
macro-steps.folder-many = Folder { $name } ({ $count } steps)
macro-steps.paused = Paused: { $why }
macro-export.title = Export the macro
macro-export.path = File
macro-export.export = Export

# The macro playback's own sentences: the macro that is not there, the
# circle the calls go round and the text that did not appear.
macro-playback.no-macro-named = There is no macro named { $name }, and { $called_from } calls it.
macro-playback.macros-call-each-other = The macros call each other in a circle: { $chain }.
macro-playback.calls-too-deep = The calls are deeper than the limit of { $limit }: { $chain }.
macro-playback.expansion-too-large = The calls expand to more than { $limit } actions: { $chain }.
macro-playback.text-did-not-appear = The text { $text } did not appear within { $ms } ms.

# The broadcast's synchronised scrolling.
broadcast.scroll-detached = { $pane } was scrolled by hand and does not follow the broadcast any more

# The file-operation panels: rename, new folder, delete, properties and the
# permission editor.
file-ops.rename.title = Rename “{ $name }”
file-ops.rename.text = The entry is renamed in the folder it is in.
file-ops.rename.label = New name
file-ops.rename.button = Rename
file-ops.rename.empty = The new name may not be empty.
file-ops.rename.path = A name may not hold a path — that is a move, not a rename.
file-ops.rename.same = That is the name it already has.
file-ops.rename.exists = "{ $name }" is already there.
file-ops.duplicate.title-for = Duplicate “{ $name }”
file-ops.duplicate.text = The file is copied on the server, in the folder it is in.
file-ops.duplicate.label = Name of the copy
file-ops.duplicate.button = Duplicate
file-ops.duplicate.suffix = copy
file-ops.duplicate.not-a-file = Only a single file can be duplicated.
file-ops.duplicate.on-server = Copied on the server: "{ $path }".
file-ops.duplicate.through-client = Copied through this machine (the server has no copy-data): "{ $path }".
# The goal **and** the subject: the panel creates a folder, and the *Create*
# button names the same act. The folder has no name yet — the field is where it
# gets one — so the subject is *a new folder*.
file-ops.new-folder.title = Create a new folder
file-ops.new-folder.text = The folder is made in the folder the pane is in.
file-ops.new-folder.label = Folder name
file-ops.new-folder.button = Create
# The filter panel: the goal and the subject, the sentence that
# says what the filter does, the field's label and the button that applies
# it. The filter narrows the listing of the pane the keyboard is in.
file-ops.filter.title = Filter the listing
file-ops.filter.text = Only the entries whose name holds the text are shown. An empty text shows every entry.
file-ops.filter.label = Text
file-ops.filter.button = Filter
file-ops.delete.title-one = Delete { $count } file?
file-ops.delete.title-few = Delete { $count } files?
file-ops.delete.title-many = Delete { $count } files?
file-ops.delete.body = These will be deleted: { $names }.
file-ops.delete.and-more = { $names } and { $count } more
file-ops.delete.button = Delete
file-ops.properties.title = Properties
# The panel's title names the file; the heading inside keeps the bare word
# above, because it names the group of rows under it.
file-ops.properties.title-for = Properties of “{ $name }”
file-ops.properties.name = Name
file-ops.properties.kind = Kind
file-ops.properties.owner = Owner
file-ops.properties.size = Size
file-ops.properties.modified = Modified
file-ops.properties.mode = Mode
file-ops.kind.file = file
file-ops.kind.directory = directory
file-ops.kind.symlink = symbolic link
file-ops.kind.other = other
# The goal **and** the entry — the properties panel's `title-for` route above,
# for the same reason: the title names the entry, the name and not the path.
# The old bare word was also the builder's row-0 `Heading` under this same
# key, which `Modal::new` dropped before it was ever drawn; under a sentence
# title the bare word would only repeat the title bar, so the heading is gone
# with it.
file-ops.chmod.title-for = Change the permissions of “{ $name }”
file-ops.chmod.mode = Mode (octal)
file-ops.chmod.user = User
file-ops.chmod.group = Group
file-ops.chmod.other = Others
file-ops.chmod.read = Read
file-ops.chmod.write = Write
file-ops.chmod.execute = Execute
file-ops.chmod.button = Apply
file-ops.chmod.bad-octal = That is not a mode — three digits, each at most 7.
transfer-queue.properties = Properties…
transfer-queue.permissions = Permissions…
file-ops.no-entry = There is no entry under the cursor.
file-ops.no-remote = There is no remote side — the session is local.
file-ops.local-delete-failed = The entry was not removed: { $why }
file-ops.local-mkdir-failed = The folder could not be created: { $why }
file-ops.done = The { $operation } of "{ $path }" is done.
file-ops.refused = The { $operation } of "{ $path }" did not work: { $reason }
file-ops.refused-by-server = The server refused the request: { $detail }.
file-ops.remove-incomplete = The delete of "{ $path }" is incomplete: { $removed } removed, { $failed } could not be removed. Details lists each one.
file-ops.remove-failed-remove = Could not remove "{ $path }": { $reason }
file-ops.remove-failed-list = Could not read "{ $path }" to remove what is in it: { $reason }
file-ops.remove-more = … and { $count } more could not be removed.
file-ops.operation.mkdir = new folder
file-ops.operation.rename = rename
file-ops.operation.copy = copy
file-ops.operation.remove = delete
file-ops.operation.properties = properties
file-ops.operation.permissions = Permissions
file-ops.operation.move = move
file-ops.operation.filter = filter
file-ops.move.title-for = Move “{ $name }”
file-ops.move.text = Edit the path to say where the entry goes: another folder, another name, or both. A path ending in / is a folder the entry keeps its name in.
file-ops.move.label = New location
file-ops.move.button = Move
file-ops.move.empty = The new location may not be empty.
status.moved = moved to { $to }
status.local-files-gone = Nothing was removed: the local file worker has stopped.
status.move-failed = the move did not work: { $why }
status.renamed = renamed to { $to }
status.rename-failed = the rename did not work: { $why }
file-ops.operation.stat = stat

# The SFTP browser's **Download** panel: *Download…* in the menu and the
# toolbar, and the *Download* outcome of an *Open*. The folder is the question
# the old silent download never asked. The **counted** sentences take the row
# the catalogue's plural rule names (`plural.rule`): one row for *one*, one
# for *few* and one for *many*. The rule is the catalogue's and not the
# window's, so a Serbian window says *2 hosta* and not the English *2 hosts*.
# Every row of a group carries the **same placeholders** — the call fills the
# placeholders of the row it names.
sftp-download.queued-one = Queued { $count } download into "{ $folder }".
sftp-download.queued-few = Queued { $count } downloads into "{ $folder }".
sftp-download.queued-many = Queued { $count } downloads into "{ $folder }".
sftp-picker.asking-save = The download is asking where the file goes.
sftp-picker.asking-open = The upload is asking which files to send.
sftp-picker.cancelled = Nothing was queued — the file picker was closed.
# The dialog answered, but the session it was opened for has closed in the
# meantime: the files go nowhere, and the strip says which.
sftp-picker.session-gone = The session the files were asked for is closed — nothing was queued.
sftp-picker.busy = The file picker is already open.
sftp-picker.no-picker = There is no file picker on this machine — the Files page is open instead.
sftp-picker.nothing-selected = Nothing is selected — click a row first
sftp-picker.no-browser = The SFTP browser is not open.
sftp-picker.queued-upload-one = Queued { $count } upload.
sftp-picker.queued-upload-few = Queued { $count } uploads.
sftp-picker.queued-upload-many = Queued { $count } uploads.
sftp-download.opened = "{ $path }" was fetched and opened.
sftp-download.open-failed = "{ $path }" was fetched but could not be opened: { $reason }

# The edit of a remote file: the *Edit* row, the double click and the conflict
# that is asked about.
transfer-queue.edit = Edit…
transfer-queue.sync = Sync… (F9)
# The Files page's toolbar's **Rename** button: the word is the panel's own
# (*Rename*), and the key is the page's own (`F2`).
transfer-queue.rename-entry = Rename… (F2)
edit.session-gone = The session this was asked from is gone; nothing was done.
edit.downloaded = Downloaded to { $path }.
edit.conflict.file = { $path } on { $host }
edit.no-cache = This window has no folder for edit copies
edit.no-remote = There is no remote side — the session is local.
edit.no-local = There is no local pane to download into.
edit.started = The file is being edited — the private copy is in the cache directory.
edit.downloading = The file is being fetched.
edit.ask.title = Open the file
edit.ask.text = What should happen with this file?
edit.ask.open = Open in the editor
edit.ask.download = Download
edit.conflict.title = The file changed on the server
edit.conflict.text = The file on the server changed since it was fetched. What should happen with your copy?
edit.conflict.label = New name
edit.conflict.overwrite = Overwrite
edit.conflict.save-as = Save as…
edit.conflict.discard = Discard
edit.uploaded = The save of "{ $path }" is on the server.
edit.discarded = The save of "{ $path }" was discarded.
edit.saved-as = The save was written to "{ $path }".
edit.finished = The edit of "{ $path }" is over — the private copy is gone.
edit.failed = The edit did not work: { $reason }
edit.save-failed = The save did not reach the server: { $reason } Your copy is kept at { $path }
edit.copy-kept = The change is not on the server. Your copy is kept at { $path }
edit.kept = The last change of { $remote } is not on the server. Your copy is kept at { $path }
edit.cache-directory-failed = The cache directory { $path } could not be made: { $error }.
edit.launcher-refused = { $name } is a type the system would run, not open; set an editor in Settings (sftp.editor) to edit it
edit.editor-could-not-start = The editor { $program } could not be started: { $error }.
edit.private-dir-parent-failed = The private directory's parent { $path } could not be made: { $error }.
edit.private-dir-failed = The private directory { $path } could not be made: { $error }.
edit.private-dir-owner-only-failed = The private directory { $path } could not be made owner-only: { $error }.
edit.read-metadata-failed = { $path } could not be read: { $error }
edit.remove-dir-failed = The private directory { $path } could not be removed: { $error }.
edit.copy-unreadable-failed = The copy { $path } could not be read: { $error }.
edit.not-fetched = The file was not fetched: { $failures }.
edit.not-uploaded = The file was not uploaded: { $failures }.
edit.remote-failed = The server failed: { $detail }.

# The **command line's own sentences**.
#
# One key per sentence: `cli.<command path>.about` is the sentence that
# says what the command does, and `cli.<command path>.<flag>.help` is the
# sentence of the flag. The English row is the text the command has
# today — the doc comment clap reads (without the full stop clap drops
# from a short help) — and the Serbian row says it in Serbian.
command.json.help = Output as JSON (a stable contract for scripts)
command.window.help = Ask the running window (`transfer ls|pause|resume|cancel`, `put`, `get`, `tunnel ls|start|stop`)
command.config.help = Path to `settings.toml`
command.ssh_config.help = Path to the ssh config (`~/.ssh/config` by default)
command.bookmarks.help = Path to `bookmarks.toml` (`~/.config/emuterra/bookmarks.toml` by default)
command.vault.help = Path to the vault file (`~/.config/emuterra/vault.dat` by default)
command.profile.help = The settings profile to use — the `[profiles.<name>]` table
command.quiet.help = No notes on stderr — the data on stdout is unchanged
command.verbose.help = Say which settings file and which profile are in use
command.yes.help = Do not ask for a confirmation
command.timeout.help = The timeout of an IPC call to the window (and of one `run` host), in milliseconds
command.color.help = When to colour the output: `auto`, `always` or `never`
command.about = emuterra: cross-platform SSH terminal.
command.long-about =
    emuterra: cross-platform SSH terminal.

    Every feature also works from the command line.

command.hosts.about = List the hosts from the ssh config
command.hosts.query.help = Filter the list by a query
command.hosts.filter.help = The same filter, named
command.hosts.all.help = Also list the bookmarks, each row saying which file it is from
command.import.about = Import hosts into the bookmark store
command.import.aliases.help = The aliases to import — or, with `--from`, the path of the file to read and then the aliases to import
command.import.group.help = The group to put them in (the source's own group by default)
command.import.from.help = The program to import from: `putty`, `rdm`, `securecrt`, `csv` or `emuterra` (its own encrypted export)
command.import.map.help = The column mapping for a CSV: `host=2,port=3,user=4`
command.import.all.help = Import every host that was found
command.import.dry_run.help = List the hosts that were found and write nothing
command.import.passphrase_stdin.help = Read the export passphrase from standard input
command.export.about = Export the sessions — the folder tree and, only when asked, the passwords
command.export.format.help = The format: `emuterra`, `json`, `csv`, `xlsx`, `mxtsessions`, `mremoteng` or `putty`
command.export.path.help = The file to write
command.export.folder.help = Only this folder — and everything below it
command.export.host.help = Only these hosts (repeat the flag)
command.export.with_passwords.help = Include the passwords (off by default)
command.export.plaintext.help = Confirm that a plain-text format may hold the passwords
command.export.passphrase_stdin.help = Read the export passphrase from standard input
command.export.mremoteng_password_stdin.help = Read mRemoteNG's master password from standard input
command.export.force.help = Replace a file that is already there
command.show.about = Show the resolved profile for a host — with the origin of every value
command.connect.about = Validate a host's `ProxyJump` chain — without connecting
command.connect.alias.help = The host — an alias from the ssh config
command.connect.dry_run.help = Validate the chain and connect to nothing
command.validate.about = Check the ssh config and show the diagnostics
command.validate.file.help = File to check (`~/.ssh/config` by default)
command.config.about = Settings: read, set, list, generate the schema
command.config.get.about = The value of one key
command.config.set.about = Set a value and save
command.config.list.about = All the keys with their current values
command.config.list.section.help = The section to list: General, Appearance, Terminal, Mouse, Keyboard, Shell, SSH, Transfer, Tunnels, AI, Search or Advanced
command.config.dump-schema.about = The whole schema with type, default value and range
command.bookmark.about = Bookmarks: add, edit, ls, mv, rm and more
command.bookmark.add.about = Add a bookmark
command.bookmark.add.name.help = Bookmark name (this is `name` in `bookmarks.toml`, not an ssh alias)
command.bookmark.add.hostname.help = Host address — mandatory, a bookmark without a host has nothing to open
command.bookmark.add.user.help = User to log in as
command.bookmark.add.port.help = SSH port (22 by default)
command.bookmark.add.group.help = Group in the browser tree
command.bookmark.add.alias.help = Alias from `~/.ssh/config` that this bookmark overrides
command.bookmark.add.note.help = Free text
command.bookmark.add.tags.help = Tag; repeat for more (`--tag a --tag b`)
command.bookmark.add.password_save.help = Policy for saving the password: the default comes from `ssh.password_policy` and `ssh.save_passwords`; this is a switch, not a password input
command.bookmark.add.no_password_save.help = Do not save the password for this bookmark (overrides `--password-save`)
command.bookmark.add.preset.help = The preset whose settings the new bookmark starts from
command.bookmark.add.legacy_algorithms.help = Offer the legacy (weak) algorithms for this host: SHA-1, `3des-cbc` and the `ssh-rsa` host key
command.bookmark.add.startup_macro.help = The macro this host runs when it connects
command.bookmark.add.no_startup_macro.help = Do not run a macro when this host connects — it clears the sealed one the bookmark carries
command.bookmark.rm.about = Remove a bookmark by name (exit 5 if it does not exist)
command.bookmark.rm.name.help = Bookmark name
command.bookmark.tag.about = Manage one host's tags
command.bookmark.tag.add.about = Add one normalized tag to a bookmark
command.bookmark.tag.rm.about = Remove one tag, or all tags when TAG is omitted
command.bookmark.tag.ls.about = List a bookmark's tags
command.bookmark.mv.about = Move a bookmark into a folder — or out of every folder
command.bookmark.mv.name.help = Bookmark name
command.bookmark.mv.to.help = The folder to move it into (empty = no folder)
command.bookmark.mv.before.help = Put it just before this bookmark, in its folder
command.bookmark.mv.after.help = Put it just after this bookmark, in its folder
command.bookmark.rename.about = Rename a bookmark
command.bookmark.rename.from.help = The bookmark's current name
command.bookmark.rename.to.help = The bookmark's new name
command.bookmark.cp.about = Copy a bookmark under another name
command.bookmark.cp.name.help = The bookmark to copy
command.bookmark.cp.to.help = The name of the copy
command.bookmark.edit.about = Change the fields of a bookmark — only the ones that are named
command.bookmark.edit.name.help = The bookmark's name
command.bookmark.edit.group.help = The folder it is in (empty = no folder)
command.bookmark.edit.port.help = The SSH port
command.bookmark.edit.user.help = The user to log in as
command.bookmark.edit.note.help = The free text
command.bookmark.edit.hostname.help = The host address
command.bookmark.edit.startup_macro.help = The macro this host runs when it connects
command.bookmark.edit.no_startup_macro.help = Do not run a macro when this host connects — it clears the sealed one the bookmark carries
command.bookmark.restore.about = Restore `bookmarks.toml` from its newest backup that still parses
command.bookmark.restore.from.help = The backup slot to restore (`bookmarks.toml.N`); default: the newest one that parses
command.bookmark.ls.about = List bookmarks (optionally by group)
command.bookmark.ls.group.help = Only bookmarks from this group
command.bookmark.preset.about = The session presets — save, apply, ls, rm
command.bookmark.preset.save.about = Save a session's settings as a preset
command.bookmark.preset.save.name.help = The name of the preset
command.bookmark.preset.save.from.help = The host whose session settings are captured
command.bookmark.preset.apply.about = Use a preset for new sessions
command.bookmark.preset.apply.name.help = The name of the preset
command.bookmark.preset.ls.about = List the presets, and which one new sessions get
command.bookmark.preset.rm.about = Remove a preset (exit 5 if there is no such preset)
command.bookmark.preset.rm.name.help = The name of the preset
command.folder.about = The folders of the bookmark tree — add, rm, rename, ls
command.folder.add.about = Create a folder — even one that holds no host yet
command.folder.add.path.help = The folder's full path (`PROD/db`)
command.folder.rm.about = Remove a folder — and only an empty one
command.folder.rm.path.help = The folder's full path
command.folder.rename.about = Rename a folder — and the hosts in it
command.folder.rename.from.help = The folder's current path
command.folder.rename.to.help = The folder's new path
command.folder.mv.about = Move a folder into another folder — with its hosts and sub-folders
command.folder.mv.path.help = The folder's full path
command.folder.mv.to.help = The folder to move it into (empty = the top of the tree)
command.folder.ls.about = List the folders
command.known-hosts.about = The host keys this machine knows — ls, rm, add
command.known-hosts.ls.about = List the recorded host keys
command.known-hosts.ls.alias.help = Host (an alias from the ssh config, or a host name)
command.known-hosts.ls.file.help = The file to read (the user's `known_hosts` by default)
command.known-hosts.rm.about = Remove the entries of a host
command.known-hosts.rm.host.help = Host (an alias from the ssh config, or a host name)
command.known-hosts.rm.port.help = The port (22 by default)
command.known-hosts.rm.file.help = The file to remove from (the user's `known_hosts` by default)
command.known-hosts.add.about = Add the host key of a host, after comparing the fingerprint
command.known-hosts.add.alias.help = Host (an alias from the ssh config, or a host name)
command.known-hosts.add.accept_fingerprint.help = The fingerprint to accept, in the form `ssh-keygen -l` prints: `SHA256:…`
command.known-hosts.add.file.help = The file to write to (the user's `known_hosts` by default)
command.known-hosts.add.replace.help = Replace the entry the host already has with a key of the same type
command.secret.about = The stored secrets — ls, rm, set, unlock, get
command.secret.ls.about = List the stored secrets — the keys only, never the values
command.secret.ls.stdin.help = Read the master password from standard input instead of the terminal
command.secret.rm.about = Remove one stored secret
command.secret.rm.target.help = An alias from the ssh config, or the key itself (`v1/user@host:port`)
command.secret.rm.stdin.help = Read the master password from standard input instead of the terminal
command.secret.set.about = Save the password of a host
command.secret.set.target.help = An alias from the ssh config, or the key itself (`v1/user@host:port`)
command.secret.set.stdin.help = Read the password from standard input instead of the terminal
command.secret.unlock.about = Open the store and report which backend it is
command.secret.unlock.stdin.help = Read the master password from standard input instead of the terminal
command.secret.get.about = Print the value of a stored secret — only with `--reveal`
command.secret.get.target.help = An alias from the ssh config, or the key itself (`v1/user@host:port`)
command.secret.get.reveal.help = Print the value
command.secret.get.stdin.help = Read the master password from standard input instead of the terminal
command.ai.about = AI assistant: key, setup, actions, audit log and profile file
command.ai.key.about = The AI's key in the credential store — set, ls, rm
command.ai.key.set.about = Save the key of one field of one profile
command.ai.key.set.profile_name.help = The profile the key belongs to — `default`
command.ai.key.set.field.help = The field the key belongs to — `anthropic`
command.ai.key.set.stdin.help = Read the key from standard input instead of the terminal
command.ai.key.ls.about = List the AI's keys — the references only, never the values
command.ai.key.ls.stdin.help = Read the master password from standard input instead of the terminal
command.ai.key.rm.about = Remove one key of the AI
command.ai.key.rm.profile_name.help = The profile the key belongs to — `default`
command.ai.key.rm.field.help = The field the key belongs to — `anthropic`
command.ai.key.rm.stdin.help = Read the master password from standard input instead of the terminal
command.ai.test.about = Check the AI's own setup — the profile, the model, the key and the endpoint
command.ai.test.ai_profile.help = The profile of `ai.toml` to check — `default`
command.ai.models.about = List the models the endpoint lists
command.ai.models.ai_profile.help = The profile of `ai.toml` to list the models of — `default`
command.ai.explain.about = Explain the text of a file or of standard input
command.ai.fix.about = Suggest a fix for the error in a file or in standard input
command.ai.command.about = Turn a request in plain language into a command and print it
command.ai.command.request.help = The request, in plain language — `-` reads it from standard input
command.ai.command.file.help = Read the request from this file instead of from the argument
command.ai.command.ai_profile.help = The profile of `ai.toml` to use — the settings' `ai.profile` by default
command.ai.translate.about = Translate the text of a file or of standard input
command.ai.summarise.about = Summarise the text of a file or of standard input
command.ai.vision.about = Ask the model about an image file
command.ai.vision.image.help = The image file to send
command.ai.vision.prompt.help = The question about the picture (a description by default)
command.ai.vision.ai_profile.help = The profile of `ai.toml` to use — the settings' `ai.profile` by default
command.ai.audit.about = The decisions in the audit log — and never the content
command.ai.check-command.about = Say what the MCP command rules make of a command, an SQL text or a script
command.ai.check-command.sql.help = Read the text as SQL
command.ai.check-command.script.help = Read the text as the content of a script with this extension
command.ai.check-command.text.help = The text, or `@FILE` to read it from a file
command.ai.init.about = Write the default `ai.toml` — and never over a file that is there
command.ai.init.file.help = Write the profile file here instead of `<config>/ai.toml`
command.mcp.about = MCP server and client over standard input and output or the network
command.mcp.stdio.help = Speak on standard input and standard output — the server's transport
command.mcp.url.help = Talk to the MCP server over the network — the listener's URL
command.mcp.method.help = The JSON-RPC method the client sends — `initialize` by default
command.mcp.params.help = The parameters of the client's call, as JSON
command.vault.about = The vault file — init, status, passwd, remember, forget
command.vault.init.about = Create the vault
command.vault.init.stdin.help = Read the master password from standard input instead of the terminal
command.vault.status.about = Show the vault: where it is, whether it exists, and how many entries it holds
command.vault.status.stdin.help = Read the master password from standard input instead of the terminal
command.vault.passwd.about = Change the master password
command.vault.passwd.stdin.help = Read the master passwords from standard input instead of the terminal
command.vault.remember.about = Remember the master password on this computer
command.vault.remember.stdin.help = Read the master password from standard input instead of the terminal
command.vault.forget.about = Forget the remembered master password
command.crash.about = The crash files — list, show, and the draft that sends one
command.crash.ls.about = List the crash files, oldest first
command.crash.ls.dir.help = The directory to list — the program's own by default
command.crash.show.about = Print one report
command.crash.show.file.help = The report to print — a path, or a name `crash ls` listed
command.crash.draft.about = Print the draft that sends it
command.crash.draft.file.help = The report to draft — a path, or a name `crash ls` listed
command.update.about = The updater — check, install, rollback
command.update.check.about = Check whether a newer version is on offer
command.update.install.about = Download the newer version and stage it for the next start
command.update.rollback.about = Put the previous version back
command.launch.about = Start the window, apply a staged update, or roll back a build that fails to start
command.launch.args.help = The arguments for the window
command.licenses.about = The third-party notices — where they are and what is in them
command.licenses.notices.help = The notices file to read — the one beside the program by default
command.key.about = The private key of a host — rotate, install, a folder's key and status
command.key.rotate.about = Rotate the private key of a host
command.key.rotate.alias.help = The host — an alias from the ssh config
command.key.rotate.keep_old.help = Keep the old key on the server
command.key.rotate.key_type.help = The kind of key to generate (`ssh.keygen_type` by default)
command.key.rotate.key.help = Which key the host moves to: `group`, `host`, or a key file
command.key.rotate.remember.help = Remember the password the host asks for
command.key.rotate.stdin.help = Read the secrets from standard input instead of the terminal
command.key.install.about = Install a key on a host that uses a password
command.key.install.alias.help = The host — an alias from the ssh config
command.key.install.key_type.help = The kind of key to generate (`ssh.keygen_type` by default)
command.key.install.key.help = Which key: `group`, `host`, or a key file — as for `rotate`
command.key.install.remember.help = Remember the password the host asks for
command.key.install.stdin.help = Read the secrets from standard input instead of the terminal
command.key.status.about = Show whether each host in a sidebar folder uses the folder's key
command.key.status.group.help = The folder's full path — `B/C` for the sub-folder `C` of `B`
command.key.status.stdin.help = Read the master password of the vault from standard input
command.key.folder.about = Show or set the key of a sidebar folder
command.key.folder.path.help = The folder's full path — `B/C` for the sub-folder `C` of `B`
command.key.folder.set.help = Use this existing private key file for the folder's hosts
command.key.folder.generate.help = Generate one key for this folder
command.key.folder.clear.help = Forget the folder's choice
command.key.folder.stdin.help = Read the master password of the vault from standard input
command.key.generate.about = Generate a key pair
command.key.generate.path.help = Where the private key is written
command.key.generate.key_type.help = The kind of key (`ssh.keygen_type` by default)
command.key.generate.comment.help = The comment written into the public key
command.key.generate.no_passphrase.help = Write the key without a passphrase
command.key.generate.stdin.help = Read the passphrase from standard input instead of the terminal
command.version.about = Version and build information
command.syntax.about = The user's own syntax definitions — ls, import, export
command.syntax.ls.about = List the definitions — the built-in ones and the eight user slots
command.syntax.import.about = Import a `.msyn` file into a user slot
command.syntax.import.file.help = The `.msyn` file to import
command.syntax.import.slot.help = The slot to import into (the first empty one by default)
command.syntax.export.about = Export a definition to a `.msyn` file
command.syntax.export.name.help = The definition to export — a built-in preset or `custom-1`…`custom-8`
command.syntax.export.file.help = The file to write
command.macro.about = The macros — ls, show, rm, import, export, check, play
command.tunnel.about = The tunnels — ls, add, rm, start, status
command.put.about = Upload files to a host — `emt put LOCAL... HOST:REMOTE`
command.put.paths.help = The local files or folders — and the last one is `HOST:REMOTE`
command.put.verify.help = How far a file is verified
command.put.parallel.help = How many files are in flight at once
command.put.stdin.help = Read the password of the host from standard input
command.get.about = Download files from a host — `emt get HOST:REMOTE... LOCAL`
command.get.paths.help = The remote files — and the last one is the local directory
command.get.verify.help = How far a file is verified
command.get.parallel.help = How many files are in flight at once
command.get.stdin.help = Read the password of the host from standard input
command.transfer.about = The queue — ls, pause, resume, cancel
command.transfer.ls.about = List the transfers the journal knows about
command.transfer.pause.about = Pause a transfer
command.transfer.pause.id.help = The task — the path of the file
command.transfer.pause.all.help = Every task in the journal
command.transfer.resume.about = Run the paused transfers here
command.transfer.resume.id.help = The task — the path of the file
command.transfer.resume.all.help = Every task that can be resumed
command.transfer.cancel.about = Cancel a transfer
command.transfer.cancel.id.help = The task — the path of the file
command.transfer.cancel.all.help = Every task in the journal
command.transfer.sweep.about = Remove the part files the transfers left behind
command.transfer.rm.about = Remove a finished transfer from the journal
command.transfer.clear.about = Remove every done and cancelled transfer from the journal
command.sftp.about = Browse a host over SFTP — a REPL, or one command
command.sftp.host.help = The host — an alias from the ssh config
command.sftp.command.help = The command to run, and its arguments
command.sftp.batch.help = Run the commands of a file, one per line
command.sftp.stdin.help = Read the password of the host from standard input
command.sftp.scp.help = Use SCP instead of SFTP for this session
command.diff.about = Compare two folders — and, with `--text`, two files
command.diff.left.help = The left-hand side — a folder, or `HOST:PATH`
command.diff.right.help = The right-hand side — a folder, or `HOST:PATH`
command.diff.checksum.help = Compare the content, and not only the size and the time
command.diff.text.help = Compare two files as text, in the unified form `diff -u` prints
command.diff.stdin.help = Read the password of the host from standard input
command.sync.about = Copy a folder — one way, from the source to the destination
command.sync.source.help = The source folder — the truth
command.sync.destination.help = The destination folder — what is made to match
command.sync.delete.help = Remove what is only on the destination
command.sync.dry_run.help = Print the plan and write nothing
command.sync.checksum.help = Compare the content, and not only the size and the time
command.sync.stdin.help = Read the password of the host from standard input
command.edit.about = Edit a file on a host — `emt edit HOST:PATH [--editor PROG]`
command.edit.target.help = The file — `HOST:PATH`
command.edit.editor.help = The editor's program — for this run only
command.edit.stdin.help = Read the password of the host from standard input
command.keybinds.about = The table of rebindable actions — list
command.keybinds.list.about = List every rebindable action, with the sequence in force
command.keybinds.export.about = Write the binding keys to a file, in `settings.toml`'s shape
command.keybinds.export.out.help = The file to write; stdout when it is not named
command.keybinds.import.about = Read the binding keys from a file, into the settings
command.keybinds.import.file.help = The file to read
command.exec.about = Run a command on a host — `emt exec HOST [-- CMD…]`
command.exec.args.help = The flags, the host and the command
command.ssh.about = Open a session on a host — `emt ssh HOST [CMD…]`
command.ssh.args.help = The flags, the host and the command
command.run.about = Run one command on many hosts — a group, a query or a list
command.run.aliases.help = The hosts, by alias
command.run.group.help = A folder of the sidebar, or a group of the ssh config, with its sub-folders
command.run.filter.help = The sidebar's query — `user:`, `group:`, `port:`, `host:` or a term
command.run.targets.help = A file of aliases, one per line (`#` starts a comment)
command.run.jump_host.help = The jump host (`-J`)
command.run.parallel.help = How many hosts run at once
command.run.timeout.help = How long one host may take, in seconds
command.run.kill_on_failure.help = Stop the queued and the running hosts at the first failure
command.run.dry_run.help = Print each host and the command it would run — and run nothing
command.run.stream.help = The stream: one block per host (the default)
command.run.unified.help = The unified transcript: every line prefixed `host: `
command.run.csv.help = The CSV record, for a spreadsheet
command.run.command.help = The command, after `--`
command.serial.about = The serial console — `ls`, `open`, `send`, `recv`
command.serial.ls.about = List the serial ports of this machine
command.serial.open.about = Attach the terminal to a port, or to a saved serial profile
command.serial.open.target.help = The port path, or the name of a serial profile
command.serial.send.about = Write a file's bytes to a port, as they are
command.serial.send.port.help = The port path, or the name of a saved profile
command.serial.send.file.help = The file whose bytes are written
command.serial.recv.about = Read from a port and write the bytes to standard output
command.serial.recv.port.help = The port path, or the name of a saved profile
command.serial.recv.timeout.help = Stop after this many seconds, whatever has arrived
command.serial.recv.until.help = Stop when this text has arrived — and print it with the bytes before it
command.doctor.about = Say what this installation is — the build, the paths and the settings
command.askpass.about = Answer a question another program asks — the `SSH_ASKPASS` protocol
command.askpass.prompt.help = The question, exactly as the program that asked it wrote it
command.diagnostics.about = The files a person can attach to a support request
command.diagnostics.bundle.about = Write a diagnostics bundle — a zip with the report in it
command.diagnostics.bundle.path.help = The file to write
command.shell-integration.about = The shell integration — status, print, install, uninstall
command.shell-integration.status.about = What is installed, per shell
command.shell-integration.print.about = The snippet for a remote host
command.shell-integration.print.shell.help = The shell: `bash`, `zsh` or `fish`
command.shell-integration.install.about = Install the block into a local rc file
command.shell-integration.install.shell.help = The shell: `bash`, `zsh` or `fish`
command.shell-integration.uninstall.about = Remove the block from a local rc file
command.shell-integration.uninstall.shell.help = The shell: `bash`, `zsh` or `fish`
command.paste-check.about = Analyse a paste — the same analysis the window makes before a risky paste is confirmed
command.paste-check.file.help = The file to analyse — `-` or nothing means standard input
command.completions.about = The shell completion script — bash, zsh, fish or PowerShell
command.completions.shell.help = The shell to write for
command.docs.about = The user guide, offline — `emt docs [TOPIC]`
command.history.about = The commands this program ran
command.docs.topic.help = The topic (a page's slug, as the list shows it)
command.shim.about = The `ssh` wrapper — printed, never written
command.shim.shell.help = The shell to write for
command.open.about = Open a tab in the running window — `emt open HOST…`
command.open.hosts.help = The hosts — the ssh config's aliases
command.open.new_window.help = Open a new window of the running program with a fresh local shell, instead of a tab
command.open.wait.help = Wait until the tab is closed
command.open.layout.help = The layout of the new tab: `v`, `h` or `quad`
command.open.title.help = A title for the new tab
command.open.focus.help = Give the new tab the focus (the default)
command.open.no_focus.help = Leave the keyboard where it is
command.tabs.about = The tabs the running window has open
command.close.about = Close a tab of the running window
command.close.id.help = The id of the tab — the one `emt tabs` prints
command.broadcast.about = Write text into the running window's panes
command.broadcast.all.help = Write into every pane
command.broadcast.tab.help = Write into the panes of this tab
command.broadcast.text.help = The text to write
command.session.about = Run a command in a terminal session of the running window, or wait for its output
command.session.run.about = Run a command in a visible session and wait for it to finish
command.session.run.session.help = The id of the session — a tab or pane id
command.session.run.command.help = The command line — pass it after `--`
command.session.run.timeout_ms.help = The longest to wait, in milliseconds
command.session.screen.about = Show the screen of a session as it is now
command.session.screen.session.help = The id of the session — a tab or pane id
command.session.key.about = Press a key in a session, for example `ctrl+c`
command.session.key.session.help = The id of the session — a tab or pane id
command.session.key.key.help = The key: `enter`, `up`, `f10`, `ctrl+c`
command.session.wait.about = Wait for new output in a session
command.session.wait.session.help = The id of the session — a tab or pane id
command.session.wait.pattern.help = The text to wait for
command.session.wait.quiet_ms.help = How long the output must stay quiet, in milliseconds
command.session.wait.timeout_ms.help = The longest to wait, in milliseconds
command.daemon.about = Start the window and detach it
command.daemon.background.help = Start the window in the background
# The command line's own **faults and notes** — the sentences the commands
# print when something did not work.
command.edit.not-a-host-file = { $path } is not a file on a host
command.edit.usage-hint = emt edit HOST:PATH
command.edit.empty-path = the path is empty
command.edit.save-uploaded = the save was uploaded
command.edit.saved-as = the save was written to { $path }
command.edit.not-changed = the file was not changed
command.edit.uploaded.one = the file was uploaded ({ $count } save)
command.edit.uploaded.few = the file was uploaded ({ $count } saves)
command.edit.uploaded.many = the file was uploaded ({ $count } saves)
command.edit.save-discarded = the save was discarded
command.edit.save-not-uploaded = the save was not uploaded: { $outcome }
command.edit.conflict-question = the file changed on the server since it was fetched
command.edit.conflict-choices = overwrite / save as / discard?
command.edit.no-answer = the question was not answered
command.edit.new-name = the new name:
command.edit.answer-not-read = the answer could not be read: { $error }
command.progress.failed = { $name } — it did not make it

# The commands the tree had when the catalogue was written (the macro
# and the tunnel subcommands) — the same rule as the rows above.
command.macro.ls.about = List the macros that are there
command.macro.show.about = Show the steps of one macro
command.macro.show.name.help = The name of the macro
command.macro.rm.about = Remove a macro
command.macro.rm.name.help = The name of the macro
command.macro.import.about = Import a macro file into the store
command.macro.import.file.help = The file to read
command.macro.import.force.help = Replace a macro of the same name that is already there
command.macro.export.about = Export a macro to a file
command.macro.export.name.help = The name of the macro
command.macro.export.file.help = The file to write
command.macro.check.about = Check the calls of a macro — a missing one, a circle, a chain too deep
command.macro.check.name.help = The name of the macro
command.macro.play.about = Play a macro in the running window
command.macro.play.name.help = The name of the macro
command.macro.play.tab.help = The tab to play it on (default: the active tab)
command.tunnel.ls.about = List the tunnels that are stored — of the file and of the bookmarks
command.tunnel.add.about = Store a tunnel
command.tunnel.add.name.help = The name of the tunnel
command.tunnel.add.local.help = A local forward (`-L`): a listener here, a channel there
command.tunnel.add.remote.help = A remote forward (`-R`): the server listens, this program carries
command.tunnel.add.dynamic.help = A SOCKS5 proxy (`-D`): the client names its own target
command.tunnel.add.spec.help = The specification — `[bind:]port:host:hostport` (`[bind:]port` for `-D`)
command.tunnel.add.host.help = The host the tunnel rides — the alias of the session
command.tunnel.add.expose.help = The bind is outside the loopback and that is what is wanted
command.tunnel.rm.about = Remove a stored tunnel
command.tunnel.rm.name.help = The name of the tunnel
command.tunnel.start.about = Run a tunnel in the foreground, until it is interrupted
command.tunnel.start.name.help = The name of the tunnel
command.tunnel.start.expose.help = The bind is outside the loopback and that is what is wanted
command.tunnel.stop.about = Stop a tunnel of the running window (only with `--window`)
command.tunnel.stop.name.help = The name or the id of the tunnel
command.tunnel.status.about = Show a stored tunnel and whether its port is free now
command.tunnel.status.name.help = The name of the tunnel

# The **long help** of the command line — the paragraphs under the flags and
# the commands' own `--help` prose.
#
# One row per paragraph block: `command.<command path>.<flag>.long-help`
# and `command.<command path>.long-about`. The English row is the text
# clap has today, byte for byte; the Serbian row says it in Serbian. A
# **blank** line between two lines of a row is the paragraph break.

command.window.long-help =
    Ask the running window (`transfer ls|pause|resume|cancel`, `put`, `get`, `tunnel ls|start|stop`)

    Applies to `transfer`, `put`, `get` and `tunnel`: the request goes to the running window and its queue and Tunnels panel. Without a running window the command exits with code 9.

command.profile.long-help =
    The settings profile to use — the `[profiles.<name>]` table

    Keys named by the profile override `settings.toml`; `EMUTERRA_PROFILE` does the same and the flag wins. An unknown profile exits with code 8, and `config set` is refused under a profile (code 2).

command.quiet.long-help =
    No notes on stderr — the data on stdout is unchanged

    Errors are still reported. Environment variable: `EMUTERRA_QUIET`.

command.verbose.long-help =
    Say which settings file and which profile are in use

    Environment variable: `EMUTERRA_VERBOSE`.

command.yes.long-help =
    Do not ask for a confirmation

    Environment variable: `EMUTERRA_YES`.

command.timeout.long-help =
    The timeout of an IPC call to the window (and of one `run` host), in milliseconds

    Environment variable: `EMUTERRA_TIMEOUT`. The default for window calls is `cli.ipc_timeout_ms`; for opening an SSH connection it replaces `ssh.connect_timeout_ms`.

command.color.long-help =
    When to colour the output: `auto`, `always` or `never`

    Environment variable: `EMUTERRA_COLOR`.

command.hosts.query.long-help =
    Filter the list by a query

    A term matches part of the alias; with `ui.sidebar_filter_mode = "fuzzy"` it matches letters in order (`wb1` finds `web-1`). `user:`, `group:`, `port:` and `host:` match the resolved values.

command.hosts.all.long-help =
    Also list the bookmarks, each row saying which file it is from

    A host that is both in the ssh config and in the bookmarks is listed once for each.

command.import.long-about =
    Import hosts into the bookmark store

    `emt import <alias>…` bookmarks hosts of the ssh config. `--from <program> <path> [alias…]` reads `putty`, `rdm`, `securecrt`, `csv` or `emuterra` (`.emtexport`, passphrase asked) and writes nothing until you name hosts or pass `--all`. Already imported aliases are skipped.

command.import.map.long-help =
    The column mapping for a CSV: `host=2,port=3,user=4`

    A column is a number (from 1) or a header name; without it the mapping is guessed from the header row.

command.export.long-about =
    Export the sessions — the folder tree and, only when asked, the passwords

    Formats: `emuterra` (`.emtexport`, always encrypted), `json`, `csv`, `xlsx`, `mxtsessions`, `mremoteng` and `putty`. Passwords are left out unless you pass `--with-passwords`; `json`, `csv` and `xlsx` then also need `--plaintext`.

command.export.folder.long-help =
    Only this folder — and everything below it

    The full path, such as `PROD/db`.

command.export.plaintext.long-help =
    Confirm that a plain-text format may hold the passwords

    Anyone who opens a `json`, `csv` or `xlsx` file can read the passwords in it.

command.export.force.long-help =
    Replace a file that is already there
command.export.mremoteng_password_stdin.long-help =
    Read mRemoteNG's master password from standard input

    Without it the file uses mRemoteNG's default master password, which does not protect the contents.

command.connect.long-about =
    Validate a host's `ProxyJump` chain — without connecting

    The chain is resolved, checked for cycles and depth (`ssh.jump_max_depth`) and printed; nothing is connected. `--dry-run` is required.

command.bookmark.long-about =
    Bookmarks: add, edit, ls, mv, rm and more

    They are stored in `bookmarks.toml`; `--json` gives a stable schema.

command.bookmark.add.long-about =
    Add a bookmark

    A name that already exists is refused (exit 8).

command.bookmark.add.preset.long-help =
    The preset whose settings the new bookmark starts from

    It carries session settings only, not the host: authentication, password saving, legacy algorithms, key file and syntax. Without the flag the default preset set by `bookmark preset apply` is used.

command.bookmark.add.legacy_algorithms.long-help =
    Offer the legacy (weak) algorithms for this host: SHA-1, `3des-cbc` and the `ssh-rsa` host key

    The settings `ssh.legacy_algorithms` and `ssh.allow_legacy_algorithms_per_host` still decide whether the host may use them.

command.bookmark.add.startup_macro.long-help =
    The macro this host runs when it connects

    The name must exist in `macro.directory`. The bookmark stores the macro encrypted, never in clear text.

command.bookmark.mv.long-about =
    Move a bookmark into a folder — or out of every folder

    An empty `--to` moves it to the top of the tree. `--before` and `--after` place it next to another bookmark, in that bookmark's folder.

command.folder.mv.long-about =
    Move a folder into another folder — with its hosts and sub-folders

    An empty `--to` makes it top-level. A folder cannot be moved into itself or its own sub-folders.

command.bookmark.rename.long-about =
    Rename a bookmark

    A name that is taken is refused.

command.bookmark.cp.long-about =
    Copy a bookmark under another name

    The copy keeps the host, folder, tags and note.

command.bookmark.edit.long-about =
    Change the fields of a bookmark — only the ones that are named

    Fields you do not name keep their value. An empty `--group` removes the bookmark from its folder; an unknown name exits with code 5.

command.bookmark.edit.startup_macro.long-help =
    The macro this host runs when it connects

    The name must exist in `macro.directory`. The bookmark stores the macro encrypted, never in clear text.

command.bookmark.restore.long-about =
    Restore `bookmarks.toml` from its newest backup that still parses

    The replaced file is kept as `<file>.broken-<time>`. `--from N` picks `bookmarks.toml.N`; a backup that does not parse is refused (exit 8).

command.bookmark.preset.long-about =
    The session presets — save, apply, ls, rm

    A preset is a named set of session settings for new bookmarks. Presets are stored in `presets.toml`.

command.bookmark.preset.save.long-about =
    Save a session's settings as a preset

    It captures the settings that host would use.

command.bookmark.preset.apply.long-about =
    Use a preset for new sessions

    Only bookmarks added afterwards are affected.

command.folder.long-about =
    The folders of the bookmark tree — add, rm, rename, ls

    A folder is a path such as `PROD/db`. A folder that holds hosts is not removed.

command.folder.rm.long-about =
    Remove a folder — and only an empty one

    A folder with hosts in it is refused.

command.known-hosts.long-about =
    The host keys this machine knows — ls, rm, add

    The window uses the same `known_hosts` file. Global files are only read unless `--file` names one.

command.known-hosts.ls.long-about =
    List the recorded host keys

    Without a host, every entry is listed.

command.known-hosts.add.long-about =
    Add the host key of a host, after comparing the fingerprint

    The connection stops after the key exchange, so no credential is sent. Nothing is written unless the offered fingerprint matches `--accept-fingerprint`.

command.known-hosts.add.replace.long-help =
    Replace the entry the host already has with a key of the same type

    Without it, a host already recorded with a different key of the same type is refused.

command.secret.long-about =
    The stored secrets — ls, rm, set, unlock, get

    Entries are named `v1/user@host:port` (password) and `v1/passphrase:{fingerprint}` (key passphrase). Values are never printed, except by `secret get --reveal`. Secrets are read from the terminal; `--stdin` allows a pipe.

command.secret.ls.stdin.long-help =
    Read the master password from standard input instead of the terminal

    Only the encrypted vault needs a master password.

command.secret.unlock.long-about =
    Open the store and report which backend it is

    The store is the OS keyring or the encrypted vault file, chosen by `secrets.backend`. The unlock lasts only for this command.

command.secret.get.long-about =
    Print the value of a stored secret — only with `--reveal`

    The value goes to standard output only, so `--reveal` cannot be combined with `--json`. A program that asks for a password can use `emt askpass` instead.

command.secret.get.reveal.long-help =
    Print the value

    Without it the command is refused (exit 2).

command.ai.long-about =
    AI assistant: key, setup, actions, audit log and profile file

    The API key is kept in the OS keyring or the encrypted vault, never in `ai.toml`. Answers are printed and never executed.

command.ai.key.long-about =
    The AI's key in the credential store — set, ls, rm

    Keys are read from the terminal; `--stdin` allows a pipe.

command.ai.key.set.long-about =
    Save the key of one field of one profile

    It prints the reference that the profile's `api_key_ref` uses.

command.ai.test.long-about =
    Check the AI's own setup — the profile, the model, the key and the endpoint

    Reports whether the key is present and the endpoint answers; the key is never printed.

command.ai.models.long-about =
    List the models the endpoint lists

    Uses the OpenAI-compatible model list, so local servers work too.

command.ai.explain.long-about =
    Explain the text of a file or of standard input

    Text comes from a file (`--file` or the argument) or standard input (`-`).

command.ai.fix.long-about =
    Suggest a fix for the error in a file or in standard input

    The suggested command is printed for review.

command.ai.command.long-about =
    Turn a request in plain language into a command and print it

    A command that changes the system comes with a warning on standard error.

command.ai.vision.long-about =
    Ask the model about an image file

    PNG, JPEG, GIF and WebP up to `ai.image_max_bytes` are accepted.

command.ai.audit.long-about =
    The decisions in the audit log — and never the content

    The log is `ai.audit_path`, by default `<config>/logs/ai-audit.jsonl`. Text sent to a model is never recorded.

command.ai.check-command.long-about =
    Say what the MCP command rules make of a command, an SQL text or a script

    Prints `safe`, `destructive`, `deny` or `unknown` and the rule from `ai.mcp.rules.*`. `--sql` or `--script` sets how the text is read, `@FILE` reads it from a file. Nothing is run.

command.ai.init.long-about =
    Write the default `ai.toml` — and never over a file that is there

    An existing file is not overwritten (exit 8).

command.mcp.long-about =
    MCP server and client over standard input and output or the network

    `--stdio` runs the server; every call passes the permission check and is written to the audit log. `--url` sends a message to the window's listener (`ai.mcp.transport = "listen"`), using the token from the credential store.

command.vault.long-about =
    The vault file — init, status, passwd, remember, forget

    The vault stores credentials on machines without an OS keyring. It is encrypted with a master password, read from the terminal.

command.vault.init.long-about =
    Create the vault

    The master password is asked twice. An existing vault is not replaced.

command.vault.status.long-about =
    Show the vault: where it is, whether it exists, and how many entries it holds

    It asks for the master password to count the entries; values are never shown.

command.vault.passwd.long-about =
    Change the master password

    Every entry is re-encrypted and the file is replaced; no backup copy is kept.

command.vault.remember.long-about =
    Remember the master password on this computer

    The password is sealed for your user account on this computer and commands then run without asking. Any program running as you can unseal it.

command.vault.forget.long-about =
    Forget the remembered master password

    The vault itself is not changed.

command.crash.long-about =
    The crash files — list, show, and the draft that sends one

    Emuterra writes a report when it crashes. Nothing is sent anywhere.

command.crash.draft.long-about =
    Print the draft that sends it

    Paste the draft into an issue or an e-mail and attach the file.

command.update.long-about =
    The updater — check, install, rollback

    The update server is set in `update.url`; while it is empty, `check` contacts nobody. Downloads are verified against the signed manifest.

command.launch.long-about =
    Start the window, apply a staged update, or roll back a build that fails to start

    Arguments after `launch` go to the window. If the new version exits before drawing its first frame, the previous one is restored and started once.

command.key.long-about =
    The private key of a host — rotate, install, a folder's key and status

    The old key is removed from the server only after the new one has logged in, and `~/.ssh/config` is never edited; the new key is recorded in the bookmark.

command.key.rotate.long-about =
    Rotate the private key of a host

    Generates a key, adds it on the server, verifies it on a second connection, removes the old line and switches the host to the new key.

command.key.rotate.keep_old.long-help =
    Keep the old key on the server

    Use it for a key that is shared with something else.

command.key.rotate.key_type.long-help =
    The kind of key to generate (`ssh.keygen_type` by default)

    `ed25519`, `rsa-4096` or `ecdsa-p256`.

command.key.rotate.key.long-help =
    Which key the host moves to: `group`, `host`, or a key file

    `group` uses the folder's key, `host` creates a key for this host only, a path uses that private key. Without it the folder's choice, then `ssh.key_scope`, decide.

command.key.rotate.remember.long-help =
    Remember the password the host asks for

    Without it `ssh.password_policy` and `ssh.save_passwords` decide.

command.key.rotate.stdin.long-help =
    Read the secrets from standard input instead of the terminal

    For the vault's master password and the host's password.

command.key.install.long-about =
    Install a key on a host that uses a password

    The key is added to the server's `authorized_keys`, verified on a second connection and recorded in the bookmark; the password stays valid. A host that already has a key is refused; use `key rotate`.

command.key.status.long-about =
    Show whether each host in a sidebar folder uses the folder's key

    Only hosts directly in the folder are listed. Change one with `key install` or `key rotate`.

command.key.folder.long-about =
    Show or set the key of a sidebar folder

    Without an option the current choice is shown.

command.key.generate.long-about =
    Generate a key pair

    The private key gets mode `0600`, the `.pub` is written beside it, and an existing file is not overwritten. The passphrase is typed twice on the terminal.

command.key.generate.path.long-help =
    Where the private key is written

    `~/.ssh/id_<type>` if not given.

command.key.generate.key_type.long-help =
    The kind of key (`ssh.keygen_type` by default)

    `ed25519`, `rsa-4096` or `ecdsa-p256`.

command.key.generate.comment.long-help =
    The comment written into the public key

    `user@host` of this computer if not given.

command.key.generate.no_passphrase.long-help =
    Write the key without a passphrase

    Anyone who can read the file can then use the key.

command.key.remote.about = The keys a server accepts: list, add, remove
command.key.remote.list.about = List the keys a host accepts
command.key.remote.list.host.help = The host — an alias from the ssh config
command.key.remote.list.group.help = A folder's full path: every host in it and its sub-folders
command.key.remote.list.user.help = Another account (needs a connection as root)
command.key.remote.list.all_users.help = Every account of the server (needs a connection as root)
command.key.remote.list.stdin.help = Read the secrets from standard input instead of the terminal
command.key.remote.add.about = Add a public key to a host
command.key.remote.add.host.help = The host — an alias from the ssh config
command.key.remote.add.group.help = A folder's full path: add to every host in it and its sub-folders
command.key.remote.add.key.help = A public key file
command.key.remote.add.vault.help = A key of this machine, by name (`<name>.pub` beside the ssh config)
command.key.remote.add.line.help = The public key line itself
command.key.remote.add.options.help = Options for the key line, such as `from="192.0.2.0/24"`
command.key.remote.add.user.help = Another account (needs a connection as root)
command.key.remote.add.dry_run.help = Show what would happen and change nothing
command.key.remote.add.stdin.help = Read the secrets from standard input instead of the terminal
command.key.remote.remove.about = Remove a key from a host, by fingerprint
command.key.remote.remove.host.help = The host — an alias from the ssh config
command.key.remote.remove.group.help = A folder's full path: remove from every host in it and its sub-folders
command.key.remote.remove.fingerprint.help = The key's fingerprint, `SHA256:...` (repeat it for several keys)
command.key.remote.remove.user.help = Another account (needs a connection as root)
command.key.remote.remove.allow_empty.help = Allow removing the last key of the account you are connected as
command.key.remote.remove.dry_run.help = Show what would happen and change nothing
command.key.remote.remove.stdin.help = Read the secrets from standard input instead of the terminal
    Read the passphrase from standard input instead of the terminal

    A pipe is a script, and a script's standard input is usually the output of something else — so a pipe is read only when the person says so.

command.syntax.long-about =
    The user's own syntax definitions — ls, import, export

    Eight slots, `custom-1` to `custom-8`, hold `.msyn` files in the `syntax/` folder beside `settings.toml`.

command.syntax.import.long-about =
    Import a `.msyn` file into a user slot

    A file that does not parse is refused and nothing is written.

command.macro.long-about =
    The macros — ls, show, rm, import, export, check, play

    Uses the same files as the Macros tab. `check` rejects missing calls, loops and chains deeper than `macro.max_call_depth`; `play` needs a running window (exit 9 without one).

command.macro.play.long-about =
    Play a macro in the running window

    It plays on the active tab, or on `--tab ID` (see `emt tabs`).

command.tunnel.long-about =
    The tunnels — ls, add, rm, start, status

    Forwards use OpenSSH's form: `[bind:]port:host:hostport` for `-L` and `-R`, `[bind:]port` for `-D`. `start` runs in the foreground until Ctrl+C. A bind outside loopback needs `--expose`; a busy port gives exit 7.

command.put.long-about =
    Upload files to a host — `emt put LOCAL... HOST:REMOTE`

    The last argument is `HOST:REMOTE`; folders are copied as trees. Progress goes to standard error and the result to standard output.

command.put.verify.long-help =
    How far a file is verified

    `off`, `length`, `remote-hash`, `local` or `full`. Without a value `transfer.verify` is used.

command.put.parallel.long-help =
    How many files are in flight at once

    For this run only; replaces `transfer.parallel_files` and `transfer.max_files`.

command.get.long-about =
    Download files from a host — `emt get HOST:REMOTE... LOCAL`

    The last argument is a local folder; remote folders are copied as trees. Progress goes to standard error.

command.transfer.long-about =
    The queue — ls, pause, resume, cancel

    Works on the transfer journal: `resume` runs paused transfers in this process.

command.transfer.ls.long-about =
    List the transfers the journal knows about

    The id is the file path; `pause`, `cancel` and `resume` take it.

command.transfer.pause.long-about =
    Pause a transfer

    A paused transfer is not restarted after a restart.

command.transfer.resume.long-about =
    Run the paused transfers here

    Finished parts are kept. A source that changed since is not resumed.

command.transfer.cancel.long-about =
    Cancel a transfer

    The partial file is deleted and the destination is left as it was.

command.transfer.rm.long-about =
    Remove a finished transfer from the journal

    Only done, failed or cancelled transfers; cancel an active one first.

command.transfer.clear.long-about =
    Remove every done and cancelled transfer from the journal

    Failed transfers stay.

command.transfer.sweep.long-about =
    Remove the part files the transfers left behind

    Removes `.emuterra-part-*` files of finished, failed or cancelled transfers in the journal.

command.sftp.long-about =
    Browse a host over SFTP — a REPL, or one command

    Without a command it reads one command per line: `ls`, `cd`, `lcd`, `pwd`, `get`, `put`, `mkdir`, `rm`, `rmdir`, `mv`, `cp`, `touch`, `chmod`, `stat`, `ln -s`, `readlink`, `df`. `--batch FILE` stops at the first failure.

command.sftp.command.long-help =
    The command to run, and its arguments

    Everything after the host belongs to the command, flags included.

command.sftp.scp.long-help =
    Use SCP instead of SFTP for this session

    Without it the bookmark and `sftp.mode` decide. SCP cannot resume and checks the size only.

command.diff.long-about =
    Compare two folders — and, with `--text`, two files

    Nothing is changed. Exit code 1 means they differ.

command.sync.long-about =
    Copy a folder — one way, from the source to the destination

    The destination is made to match the source. Nothing is deleted without `--delete`; `--dry-run` only prints the plan.

command.edit.long-about =
    Edit a file on a host — `emt edit HOST:PATH [--editor PROG]`

    A private local copy is opened in your editor (`sftp.editor`, or `--editor`) and every save is uploaded. If the server file changed meanwhile, you are asked: overwrite, save as or discard.

command.keybinds.long-about =
    The table of rebindable actions — list

    The same table the window uses.

command.keybinds.list.long-about =
    List every rebindable action, with the sequence in force

    Shows the action, settings key, current and default sequence, context and source.

command.keybinds.export.long-about =
    Write the binding keys to a file, in `settings.toml`'s shape

    Without a file it writes to standard output.

command.keybinds.import.long-about =
    Read the binding keys from a file, into the settings

    Every entry is checked first; one bad entry means nothing is written.

command.exec.long-about =
    Run a command on a host — `emt exec HOST [-- CMD…]`

    Standard input, output and error are connected to the remote command, and its exit code is returned. OpenSSH flags `-p`, `-l`, `-i`, `-F`, `-J` and `-o` work (`cli.ssh_compat`); `-L`, `-R` and `-D` forward ports while the command runs.

command.ssh.long-about =
    Open a session on a host — `emt ssh HOST [CMD…]`

    OpenSSH flags `-p`, `-l`, `-i`, `-F`, `-J`, `-o`, `-t`, `-tt`, `-T` and `-N` work (`-N` needs a forward: `-L`, `-R` or `-D`). Also `--record FILE`, `--headless` and `--gui`.

command.run.long-about =
    Run one command on many hosts — a group, a query or a list

    Select hosts by alias, `--group`, `--filter` or `--targets`; `%h %u %p %n %d %%` are filled in per host. It never prompts: a host without a saved password fails its own row. Exit: 0 all succeeded, 1 a host failed, 2 usage, 5 no hosts, 130 interrupted.

command.run.aliases.long-help =
    The hosts, by alias

    Use only one of: this list, `--group`, `--filter` or `--targets`.

command.run.jump_host.long-help =
    The jump host (`-J`)

    Replaces each host's `ProxyJump` for this run.

command.run.parallel.long-help =
    How many hosts run at once

    The default is `parallel.default_parallel`.

command.run.timeout.long-help =
    How long one host may take, in seconds

    `0` means no limit. The default is `--timeout`, then `parallel.default_timeout_ms`.

command.run.kill_on_failure.long-help =
    Stop the queued and the running hosts at the first failure

    Same as `parallel.kill_on_failure`, for this run.

command.run.command.long-help =
    The command, after `--`

    One line, read by the server's shell.

command.serial.long-about =
    The serial console — `ls`, `open`, `send`, `recv`

    `open` attaches the terminal to a port or saved serial profile; `send` and `recv` are for scripts. `serial.ports`, if set, replaces the detected port list.

command.serial.open.long-about =
    Attach the terminal to a port, or to a saved serial profile

    Type `~.` on a new line to detach.

command.serial.send.long-about =
    Write a file's bytes to a port, as they are

    Bytes are sent unchanged.

command.serial.recv.long-about =
    Read from a port and write the bytes to standard output

    Reads until Ctrl+C unless `--until` or `--timeout` is given.

command.doctor.long-about =
    Say what this installation is — the build, the paths and the settings

    Shows version, renderer, credential store and the program's paths, with missing ones marked. Paths are written relative to your home folder.

command.askpass.long-about =
    Answer a question another program asks — the `SSH_ASKPASS` protocol

    Point `SSH_ASKPASS` at a script that runs `emt askpass "$1"`, and `ssh` asks through the Emuterra window, or on the terminal if none runs. The answer goes only to standard output. `SSH_ASKPASS_PROMPT=confirm` asks yes/no (exit 0 yes, 1 no).

command.shell-integration.long-about =
    The shell integration — status, print, install, uninstall

    The local shell loads the integration without editing your files. `install` shows the diff and backs up the rc file, and writes only with `--yes`. For remote hosts, `print` gives the snippet to add yourself.

command.paste-check.long-about =
    Analyse a paste — the same analysis the window makes before a risky paste is confirmed

    Reads a file, or standard input with `-`. Exit code 0 means nothing was found, 1 something was. It is a warning aid, not a security boundary.

command.completions.long-about =
    The shell completion script — bash, zsh, fish or PowerShell

    Load it with `eval "$(emt completions bash)"` (or `zsh`), `emt completions fish | source`, or `emt completions powershell | Out-String | Invoke-Expression`. Off when `cli.completions` is off.

command.docs.long-about =
    The user guide, offline — `emt docs [TOPIC]`

    Without a topic it lists the pages; with one it prints the page. The guide is built into the program, so no network is needed.

command.shim.long-about =
    The `ssh` wrapper — printed, never written

    The wrapper makes `ssh` open sessions through Emuterra. Nothing is edited: add the printed text to your shell profile yourself.

command.open.long-about =
    Open a tab in the running window — `emt open HOST…`

    Hosts are ssh config aliases. If no window runs, `cli.open_spawns` starts one; otherwise the exit code is 9.

command.broadcast.long-about =
    Write text into the running window's panes

    `--all` writes to every pane, `--tab ID` to one tab's panes. Ctrl+C goes only to the focused pane.

command.daemon.long-about =
    Start the window and detach it

    Only `--background` is available; for a foreground session use `emt ssh`.

# The sync panel. The two folders are the subject; the source and destination fields
# below name which is which.
sync-panel.title = Sync two folders
sync-panel.source = Source folder
sync-panel.destination = Destination folder
sync-panel.plan = The plan
sync-panel.no-plan = The two folders have not been compared yet.
sync-panel.delete-extras = Remove the files that are only on the destination
sync-panel.compare = Compare
sync-panel.run = Run
sync-panel.conflict = The kinds differ — nothing was done about it.
sync-panel.no-source = The source folder is needed.
sync-panel.no-destination = The destination folder is needed.
sync-panel.plan-not-shown = The plan has to be shown before anything is written.
sync-panel.done = { $copied } copied, { $removed } removed.
diff-view.title = Compare as text
diff-view.left = Left
diff-view.right = Right
diff-view.equal = The two files are the same.
sync-panel.plan-summary = { $copied } to copy, { $removed } to remove
sync-panel.compare-text = Compare as text…
sync-panel.no-pair = That row has no pair of files to compare.
sync-panel.session-gone = The session of this folder is gone; nothing was compared or changed.
file-ops.session-gone = The session this was asked from is gone; nothing was done.
file-ops.on-host = On the host { $host }
sync-panel.no-remote = There is no server to reach for this panel.
sync-panel.comparing = Comparing with the server…
sync-panel.running = Copying to the server…
drop.local-pane = This pane is a local shell — there is nothing to upload to.
drop.no-pane = There is no pane to drop the file onto.
drop.missing = The file is not there.
drop.bad-name = The name of the file cannot be used as a name on the server.
drop.bad-directory = The folder cannot be used: it has to be an absolute path without "..".
drop.ask-folder = The pane does not say where it is — the folder is asked for.
drop.uploading = "{ $name }" is being uploaded.
drop.progress = "{ $name }" — { $done } of { $total } bytes.
drop.uploaded = "{ $name }" is on the server.
drop.failed = The upload did not work: { $reason }
drop.no-remote = This session has no server to upload to.
drop.path-written-one = { $count } path is written into the shell's line — nothing runs until Enter.
drop.path-written-few = { $count } paths are written into the shell's line — nothing runs until Enter.
drop.path-written-many = { $count } paths are written into the shell's line — nothing runs until Enter.
drop.control-name = The name of the file holds a control character — nothing was written to the shell.
drop.folder.title = Upload to a folder
drop.folder.asked = The pane does not say where it is. Where should "{ $name }" go?
# One drag has one destination, so a set of dropped files is asked for **once**:
# the row counts the files the answer carries. A drag of **one** file is still
# asked about by name — the row above.
drop.folder.asked-set-one = The pane does not say where it is. Where should the { $count } dropped file go?
drop.folder.asked-set-few = The pane does not say where it is. Where should the { $count } dropped files go?
drop.folder.asked-set-many = The pane does not say where it is. Where should the { $count } dropped files go?
# The strip's sentence for a drop that carries a set: one plan, one sentence, and
# the number the person dropped.
drop.uploading-set-one = { $count } dropped file is being uploaded.
drop.uploading-set-few = { $count } dropped files are being uploaded.
drop.uploading-set-many = { $count } dropped files are being uploaded.
drop.folder.label = The folder on the server
# The **preview** of a drop: what the drag under the pointer will do when it is
# released. The rows are **counted** — the drag carries a set, and the set is
# counted the catalogue's way.
drop.preview.insert-one = Insert { $count } file path
drop.preview.insert-few = Insert { $count } file paths
drop.preview.insert-many = Insert { $count } file paths
drop.preview.upload-one = Upload { $count } file to { $target }
drop.preview.upload-few = Upload { $count } files to { $target }
drop.preview.upload-many = Upload { $count } files to { $target }
drop.preview.ask-folder = The folder is asked for when the file is released.

# The layout file.
#
# The pane of a restored host that is not connected says this, and the
# sentence names the host — a person with three restored panes has to know
# which one is waiting.
layout.placeholder = { $host } — not connected. Enter or click to connect.

# The copy mode.
#
# The mode's keys are vi's and they live in one `const` table
# (`crates/emuterra-ui/src/copy_mode.rs`); the sentences a person reads are
# here, and the help window reads them with `tr!`.
copy-mode.heading = Copy mode
copy-mode.enter = enter copy mode
copy-mode.note = copy mode — "y" copies, "q" or "Esc" leaves
copy-mode.left = copy mode left
copy-mode.off = Copy mode is off (terminal.copy_mode_keys)
copy-mode.move-char = move by one character or one line
copy-mode.move-word = move by one word (a run of letters, digits and _)
copy-mode.move-word-big = move by one word (a run of anything that is not a space)
copy-mode.line-start = the start of the line, its first character, its last
copy-mode.screen = the top, the middle and the bottom of the screen
copy-mode.buffer-start = the oldest line of the buffer
copy-mode.buffer-end = the newest line of the buffer
copy-mode.half-page = half a page up and down
copy-mode.page = a page up and down
copy-mode.select-stream = select a run of text
copy-mode.select-line = select whole lines
copy-mode.select-block = select a rectangle
copy-mode.yank = copy the selection and leave copy mode
copy-mode.search = search forwards and backwards
copy-mode.match = the next and the previous match
copy-mode.leave = leave copy mode without copying

# The Settings page's row names, one per key of the schema. The id is the schema
# key with its dots replaced by dashes: `ui.dark_title_bar` is
# `settings-label-ui-dark_title_bar`.
#
# The **catalogue is the source of a setting's name** — the schema key is not.
# The description under the name is the schema's own `Spec.doc`, so only the
# name lives here. A key with no entry here still gets a readable name built
# mechanically from its last segment (`crates/emuterra-ui/src/setting_labels.rs`),
# so a key added tomorrow is never shown raw and never shows nothing.

# general
settings-label-general-confirm_close_with_sessions = Confirm before closing with open sessions
settings-label-general-restore_layout_on_start = Restore the last layout at start
settings-label-general-start_tab = Tab to open at start
settings-label-general-single_instance = What a second instance does
settings-label-general-restore_connect = Connect a restored host pane automatically
settings-label-general-lock_wait_ms = How long a settings write waits for the lock
settings-label-general-lock_stale_ms = When another writer's lock is taken over

# bookmarks
settings-label-bookmarks-backup_count = How many bookmark backups are kept

# export
settings-label-export-default_format = Default export format
settings-label-export-mremoteng_kdf_iterations = mRemoteNG export key-stretching rounds
settings-label-export-min_passphrase_len = Shortest passphrase an export accepts

# ui
settings-label-ui-theme = Theme
settings-label-ui-language = Language
settings-label-ui-show_help = Show help text
settings-label-ui-dark_title_bar = Dark title bar
settings-label-ui-screen_reader = Screen reader support
settings-label-ui-ui_scale = Interface scale
settings-label-ui-dpi_aware = Follow the display's scale factor
settings-label-ui-follow_high_contrast = Follow Windows high contrast
settings-label-ui-renderer = Renderer
settings-label-ui-sidebar_width = Sidebar width
settings-label-ui-display_backend = Display backend
settings-label-ui-home_tab = Show the Home tab
settings-label-ui-background_activity = Mark activity on background tabs
settings-label-ui-overlay_key = Frame-time overlay key
settings-label-ui-session_browser_key = Session browser key
settings-label-ui-sidebar_toggle_key = Sidebar toggle key
settings-label-ui-tooltip_delay_ms = Tooltip delay
settings-label-ui-search_key = Search key
settings-label-ui-help_key = Help key
settings-label-ui-quick_connect_key = Quick connect key
settings-label-ui-parallel_key = Parallel execution key
settings-label-ui-tunnels_key = Tunnels key
settings-label-ui-reload_ssh_config_key = Reload ssh config key
settings-label-ui-command_palette_key = Command palette key
settings-label-ui-menu_bar_key = Menu bar key
settings-label-ui-focus_region_key = Move focus to the next region key
settings-label-ui-focus_region_back_key = Move focus to the previous region key
settings-label-ui-search_max_rows = History rows to search
settings-label-ui-search_regex = Search pattern is a regular expression
settings-label-ui-search_case_sensitive = Case-sensitive search
settings-label-ui-search_block_rows = Rows read per search frame
settings-label-ui-filter_max_rows = Filter result limit
settings-label-ui-split_min_cols = Smallest pane width in columns
settings-label-ui-split_min_rows = Smallest pane height in rows
settings-label-ui-layout_save_debounce_ms = Delay before a layout change is saved
settings-label-ui-dialog_list_rows = Rows in a dialog list
settings-label-ui-note_ms = How long a status message stays
settings-label-ui-rss_log_seconds = Memory log interval
settings-label-ui-animation_ms = Animation duration
settings-label-ui-show_unsupported_algo_banner = Warn when a server offers legacy algorithms
settings-label-ui-spacing_unit = Spacing unit
settings-label-ui-density = Density
settings-label-ui-type_scale = Type sizes
settings-label-ui-font_weights = Font weights
settings-label-ui-focus_ring = Always show the focus ring
settings-label-ui-focus_ring_px = Focus ring thickness
settings-label-ui-border_units = Panel border width
settings-label-ui-corner_radius = Panel corner radius
settings-label-ui-double_click_ms = Double-click interval
settings-label-ui-toolbar_icon_px = Toolbar icon size
settings-label-ui-toolbar_label_px = Toolbar label size
settings-label-ui-small_icon_px = Small icon size
settings-label-ui-side_tab_icon_px = Side tab icon size
settings-label-ui-tree_icon_px = Session tree icon size
settings-label-ui-side_tab_width = Side tab strip width
settings-label-ui-splitter_hit_px = Splitter grab width
settings-label-ui-scrollbar_width = Scrollbar width
settings-label-ui-sidebar_max_fraction = Largest share of the window the sidebar may take
settings-label-ui-sidebar_collapsed = Start with the sidebar collapsed
settings-label-ui-sidebar_auto_collapse = Collapse the sidebar automatically when narrow
settings-label-ui-sidebar_source = Where the sidebar's hosts come from
settings-label-ui-sidebar_sort = Sidebar order
settings-label-ui-sidebar_folders_first = Folders above hosts
settings-label-ui-sidebar_filter_mode = Sidebar filter mode
settings-label-ui-sidebar_import_offered = The one-time import offer was shown
settings-label-ui-onboarding_started = First-run guide started
settings-label-ui-onboarding_do_not_show = Hide first-run guide automatically
settings-label-ui-onboarding_import_hosts_done = Import hosts step completed
settings-label-ui-onboarding_connect_done = Connect step completed
settings-label-ui-onboarding_find_files_done = Find files step completed
settings-label-ui-recent_connections = Show recent connections on Home
settings-label-ui-password_reveal_s = How long a revealed password stays visible
settings-label-ui-menu_bar_height = Menu bar height
settings-label-ui-toolbar_height = Toolbar height
settings-label-ui-quick_connect_height = Quick connect bar height
settings-label-ui-tab_bar_height = Tab strip height
settings-label-ui-status_bar_height = Status bar height
settings-label-ui-tree_row_height = Session tree row height
settings-label-ui-tree_indent = Session tree indent
settings-label-ui-tree_badges = Show host badges in the session tree
settings-label-ui-tree_badges_max = Badges drawn before they are summarised
settings-label-ui-chrome_font_pt = Interface font size
settings-label-ui-text_gamma = Interface text gamma
settings-label-ui-tree_visible_rows = Session tree rows in view
settings-label-ui-quick_connect_bg = Quick connect background
settings-label-ui-tab_active_bg = Active tab background
settings-label-ui-status_date_bg = Date segment background
settings-label-ui-status_time_bg = Clock segment background
settings-label-ui-status_path_bg = Path segment background
settings-label-ui-font_family = Interface font family
settings-label-ui-text_on_accent = Text on an accent colour
settings-label-ui-accent = Accent colour

# terminal
settings-label-terminal-font_family = Terminal font family
settings-label-terminal-font_fallback = Terminal fallback fonts
settings-label-terminal-font_size = Terminal font size
settings-label-terminal-px_per_pt = Device pixels per point
settings-label-terminal-atlas_dim = Glyph atlas size
settings-label-terminal-line_height = Line height
settings-label-terminal-cell_aspect_ratio = Cell aspect ratio
settings-label-terminal-padding_px = Terminal padding
settings-label-terminal-subpixel_steps = Subpixel positioning steps
settings-label-terminal-fallback_advance_em = Width of a fallback character
settings-label-terminal-scrollback_lines = Scrollback length
settings-label-terminal-scrollback_spill_lines = Lines kept in memory before the spill file
settings-label-terminal-scrollback_hot_lines = Newest lines kept uncompressed
settings-label-terminal-shell_marks_max = Most lines that may carry a shell mark
settings-label-terminal-scrollback_block_lines = Lines in one compressed block
settings-label-terminal-scrollback_spill_dir = Spill file directory
settings-label-terminal-scroll_on_output = Scroll on output only when at the bottom
settings-label-terminal-scroll_on_keystroke = Return to the bottom when typing
settings-label-terminal-scrollbar = When the scrollbar is drawn
settings-label-terminal-scrollbar_fade_ms = Scrollbar fade delay
settings-label-terminal-cursor_style = Cursor style
settings-label-terminal-cursor_blink_ms = Cursor blink period
settings-label-terminal-copy_on_select = Copy when text is selected
settings-label-terminal-paste_checks = Checks made before a paste
settings-label-terminal-paste_confirm_risky = Ask before a risky paste
settings-label-terminal-paste_default_button = Paste question default button
settings-label-terminal-mouse_reporting = Let programs read the mouse
settings-label-terminal-mouse_bypass_modifier = Key that gives the mouse back to the window
settings-label-terminal-mouse_motion_max_hz = Mouse motion reports per second
settings-label-terminal-alt_scroll = Wheel scrolls a full-screen program
settings-label-terminal-focus_reporting = Tell programs when the window gains focus
settings-label-terminal-bell = What the bell does
settings-label-terminal-shell_login = Start the shell as a login shell
settings-label-terminal-shell_integration = Shell integration
settings-label-terminal-max_fps = Frame rate limit
settings-label-terminal-quit_key = Quit key
settings-label-terminal-italic_slant = Italic slant
settings-label-terminal-bold_offset_px = Bold weight offset
settings-label-terminal-underline_offset_px = Underline position
settings-label-terminal-decor_thickness_px = Underline thickness
settings-label-terminal-text_gamma = Terminal text gamma
settings-label-terminal-text_gamma_2x = Terminal text gamma at double size
settings-label-terminal-text_gamma_inverted = Terminal text gamma, dark on light
settings-label-terminal-text_gamma_inverted_2x = Terminal text gamma at double size, dark on light
settings-label-terminal-text_contrast = Terminal text contrast
settings-label-terminal-close_tab_key = Close tab key
settings-label-terminal-max_sequence_len = Longest control sequence accepted
settings-label-terminal-grapheme_clustering = Grapheme clustering
settings-label-terminal-osc_colors = What a program may do with the palette
settings-label-terminal-hyperlinks = Follow links a program opens
settings-label-terminal-hyperlink_table_max = Links remembered per session
settings-label-terminal-cwd_tracking = Follow the program's working directory
settings-label-terminal-osc52_max_bytes = Largest clipboard write from a program
settings-label-terminal-osc52_require_confirm = Ask before a program writes the clipboard
settings-label-terminal-osc52_allow_read = Let a program read the clipboard
settings-label-terminal-copy_max_bytes = Largest copy without asking
settings-label-terminal-reflow_budget_ms = Time allowed to re-wrap the scrollback
settings-label-terminal-double_click_word_chars = Characters a double click treats as one word
settings-label-terminal-selection_drag = What a plain drag selects
settings-label-terminal-copy_mode_keys = Copy mode
settings-label-terminal-copy_mode_key = Copy mode key
settings-label-terminal-right_click_action = Right-click action
settings-label-terminal-middle_click = Middle-click action
settings-label-terminal-wheel_lines = Lines per wheel notch
settings-label-terminal-wheel_multiplier = Wheel multiplier
settings-label-terminal-font_zoom_step = Zoom step
settings-label-terminal-min_font_size = Smallest font size
settings-label-terminal-max_font_size = Largest font size
settings-label-terminal-zoom_in_key = Zoom in key
settings-label-terminal-zoom_out_key = Zoom out key
settings-label-terminal-zoom_reset_key = Reset zoom key
settings-label-terminal-split_vertical_key = Split side by side key
settings-label-terminal-split_horizontal_key = Split one above the other key
settings-label-terminal-broadcast_key = Broadcast input key
settings-label-terminal-new_tab_key = New tab key
settings-label-terminal-next_tab_key = Next tab key
settings-label-terminal-prev_tab_key = Previous tab key
settings-label-terminal-next_pane_key = Next pane key
settings-label-terminal-prev_pane_key = Previous pane key
settings-label-terminal-swap_pane_next_key = Move pane forward key
settings-label-terminal-swap_pane_prev_key = Move pane backward key
settings-label-terminal-new_window_key = New window key
settings-label-terminal-detach_pane_key = Detach pane key
settings-label-terminal-paste_key = Paste key
settings-label-terminal-copy_key = Copy key
settings-label-terminal-select_all_key = Select all key
settings-label-terminal-select_to_line_start_key = Select to line start key
settings-label-terminal-select_to_line_end_key = Select to line end key
settings-label-terminal-clear_scrollback_key = Clear scrollback key
settings-label-terminal-prev_prompt_key = Previous prompt key
settings-label-terminal-next_prompt_key = Next prompt key
settings-label-terminal-rerun_key = Re-run last command key
settings-label-terminal-mark_prompt_key = Mark prompt key
settings-label-terminal-clipboard_timeout_ms = Clipboard read timeout
settings-label-terminal-clipboard_clear_s = How long a copied password stays on the clipboard
settings-label-terminal-underlines = Which underlines the terminal draws
settings-label-terminal-palette = Colour palette
settings-label-terminal-foreground = Default text colour
settings-label-terminal-background = Default background colour
settings-label-terminal-cursor_color = Cursor colour
settings-label-terminal-search_current = Current search match colour
settings-label-terminal-search_match = Other search match colour
settings-label-terminal-bold_is_bright = Bold text uses the bright colours
settings-label-terminal-syntax_on_alt_screen = Highlight a full-screen program
settings-label-terminal-syntax_overrides_colors = Highlighting overrides a program's own colours
settings-label-terminal-syntax_skip_first_line = Leave the first line unhighlighted
settings-label-terminal-syntax = Syntax highlighting
settings-label-terminal-url_underline = Underline the links the highlighting finds
settings-label-terminal-url_allow_file = Open file: links
settings-label-terminal-url_open_modifier = Modifier that opens a link

# ssh
settings-label-ssh-save_passwords = Remember passwords
settings-label-ssh-offer_save_typed = Offer to save typed SSH commands
typed-ssh-offer.title = Save { $host } as a session?
typed-ssh-offer.explanation = Save this successful SSH connection in your host list?
typed-ssh-offer.password-explanation = Save this session and the captured password in the vault?
typed-ssh-offer.save = Save
typed-ssh-offer.not-now = Not now
typed-ssh-offer.never = Never for this host
settings-label-ssh-password_policy = When a password is asked for
settings-label-ssh-max_auth_attempts = Maximum authentication attempts
settings-label-ssh-password_cache_idle_s = How long an unused password stays in memory
settings-label-ssh-connect_timeout_ms = Connection timeout
settings-label-ssh-connection_attempts = Connection attempts
settings-label-ssh-reconnect_base_ms = First reconnect delay
settings-label-ssh-reconnect_max_ms = Longest reconnect delay
settings-label-ssh-keepalive_interval_secs = Keepalive interval
settings-label-ssh-keepalive_retries = Keepalive retries
settings-label-ssh-allow_legacy_algorithms_per_host = Allow legacy algorithms per host
settings-label-ssh-legacy_algorithms = Offer legacy algorithms
settings-label-ssh-host_key_changed = When a host key changed
settings-label-ssh-accept_and_log_hosts = Hosts that may accept a changed key
settings-label-ssh-forward_agent = Forward the SSH agent
settings-label-ssh-x11_forwarding = X11 forwarding
settings-label-ssh-channel_window_size = Channel window size
settings-label-ssh-io_chunk_bytes = Read and write block size
settings-label-ssh-kbdint-max_exchanges = Keyboard-interactive exchange limit
settings-label-ssh-kbdint-max_prompts = Prompts per exchange
settings-label-ssh-kbdint-max_prompt_len = Longest prompt
settings-label-ssh-kbdint-reuse_saved_password = Reuse the saved password for keyboard-interactive
settings-label-ssh-kbdint-total_timeout_s = Keyboard-interactive time limit
settings-label-ssh-jump_max_depth = Deepest jump-host chain
settings-label-ssh-remote_keys_max_accounts = Most accounts listed in server keys
settings-label-ssh-remote_keys_backups = Server-key backups kept
settings-label-ssh-remote_keys_parallel = Hosts read at once in a folder's server keys
settings-label-ssh-keygen_type = Key type a rotation generates
settings-label-ssh-key_scope = Which hosts share a generated key

# secrets
settings-label-secrets-vault-idle_lock_seconds = Lock the vault after idle seconds
settings-label-secrets-vault-remember = Remember the vault master password on this computer
settings-label-secrets-backend = Where saved passwords go

# tunnels
settings-label-tunnels-default_bind = Default local bind address
settings-label-tunnels-max_parallel = Tunnels opened at once
settings-label-tunnels-auto_start_on_session = Start the tunnel with the session
settings-label-tunnels-reconnect_backoff_ms = First reconnect delay
settings-label-tunnels-reconnect_max_backoff_ms = Longest reconnect delay
settings-label-tunnels-metrics_window_s = Traffic graph window
settings-label-tunnels-expose_bind_warning = Warn on a bind outside the loopback
settings-label-tunnels-socks_auth = SOCKS5 client authentication
settings-label-tunnels-connect_timeout_ms = Tunnel connect timeout
settings-label-tunnels-max_connections_per_tunnel = Connections per tunnel
settings-label-tunnels-default_remote_bind = Default remote bind address

# transfer
settings-label-transfer-profile = Transfer profile
settings-label-transfer-max_files = Most files in flight
settings-label-transfer-global_max_files = Most files in flight across all hosts
settings-label-transfer-parallel_files = Files at the same time
settings-label-transfer-max_chunks_per_file = Chunks in flight per file
settings-label-transfer-max_channels = SFTP channels per session
settings-label-transfer-pipeline_depth = Requests in flight per channel
settings-label-transfer-max_ssh_connections = Extra SSH connections
settings-label-transfer-multiconn-server_budget = Extra connections per host
settings-label-transfer-chunk_size_kb = Chunk size
settings-label-transfer-small_file_kb = Size below which a file is a small job
settings-label-transfer-stream_threshold_kb = Size above which a file is streamed
settings-label-transfer-max_memory_mb = Memory ceiling
settings-label-transfer-max_packet_kb = Largest packet read
settings-label-transfer-request_kb = Largest request sent
settings-label-transfer-priority_levels = Priority levels
settings-label-transfer-rate_limit_bps = Rate limit
settings-label-transfer-rate_limit_scope = Rate limit shared or per session
settings-label-transfer-rate_limit_burst_kb = Rate limit burst
settings-label-transfer-retry-max_attempts = Retry attempts
settings-label-transfer-retry-base_delay_ms = First retry delay
settings-label-transfer-retry-max_delay_ms = Longest retry delay
settings-label-transfer-retry-jitter = Retry delay randomisation
settings-label-transfer-verify = Verification after a transfer
settings-label-transfer-checksum_algo = Checksum algorithm
settings-label-transfer-atomic_replace = Replace a file atomically
settings-label-transfer-atomic_replace_space_threshold_mb = Size above which a file is not replaced atomically
settings-label-transfer-journal_interval_ms = Journal write interval
settings-label-transfer-journal_path = Journal file
settings-label-transfer-dir_cache_entries = Directory cache entries
settings-label-transfer-dir_cache_ttl_ms = Directory cache lifetime
settings-label-transfer-cache_negative_ttl_ms = How long a missing name is remembered
settings-label-transfer-prefetch = Prefetch directory metadata
settings-label-transfer-prefetch_batch = Prefetch batch size
settings-label-transfer-list_batch_size = Directory listing batch size
settings-label-transfer-timeout-idle_ms = Idle timeout
settings-label-transfer-timeout-stall_ms = No-progress timeout
settings-label-transfer-timeout-connect_ms = Connect timeout
settings-label-transfer-adaptive-min_files = Smallest file count the controller adapts for
settings-label-transfer-adaptive-step_up = Adaptive increase step
settings-label-transfer-adaptive-interval_ms = Adaptive decision interval
settings-label-transfer-adaptive-rtt_window = Round-trip samples in the window
settings-label-transfer-auto-rtt_threshold_ms = Round trip above which more channels are used
settings-label-transfer-auto-multiconn_file_mb = Size above which more connections are used
settings-label-transfer-file_list_limit = Rows per directory listing
settings-label-transfer-show_throughput = Show transfer speed
settings-label-transfer-confirm_before_overwrite = Ask before overwriting
settings-label-transfer-max_depth = Deepest directory walked

# sftp
settings-label-sftp-double_click_action = Double-click action
settings-label-sftp-default_sort = Sort order of the remote list
settings-label-sftp-sort_key = Sort key
settings-label-sftp-view_mode = Remote list view
settings-label-sftp-local_start_dir = Starting local directory
settings-label-sftp-remote_start_dir = Starting remote directory
settings-label-sftp-copy_mode = What happens when the destination exists
settings-label-sftp-preserve_attributes = Preserve file attributes
settings-label-sftp-editor = Program that edits a remote file
settings-label-sftp-edit_poll_ms = How often an edited remote file is checked
settings-label-sftp-mode = How the remote side is reached
settings-label-sftp-transfer_mode = How the bytes are treated on the way
settings-label-sftp-follow_terminal_cwd = Follow the terminal's working directory
settings-label-sftp-diff_text_max_kb = Largest file shown in the text diff
settings-label-sftp-copy_key = Copy key
settings-label-sftp-move_key = Move key
settings-label-sftp-rename_key = Rename key
settings-label-sftp-new_folder_key = New folder key
settings-label-sftp-delete_key = Delete key
settings-label-sftp-refresh_key = Refresh key
settings-label-sftp-hidden_key = Show hidden files key
settings-label-sftp-select_all_key = Select all key
settings-label-sftp-filter_key = Filter key
settings-label-sftp-path_key = Path field key
settings-label-sftp-parent_key = Parent directory key
settings-label-sftp-sync_key = Synchronise key
settings-label-sftp-copy_selection_key = Copy paths key
settings-label-sftp-paste_key = Paste paths key

# parallel
settings-label-parallel-default_parallel = Hosts run at once
settings-label-parallel-default_timeout_ms = Command timeout
settings-label-parallel-kill_on_failure = Stop the others if one fails
settings-label-parallel-max_hosts = Most hosts in a run
settings-label-parallel-confirm_above = Ask before a run over this many hosts
settings-label-parallel-output_limit_bytes = Output kept per host

# macro
settings-label-macro-directory = Macro directory
settings-label-macro-wait_timeout_ms = Default wait timeout
settings-label-macro-max_call_depth = Deepest macro nesting
settings-label-macro-record_mouse = Record the mouse

# keyboard
settings-label-keyboard-broadcast_enter_only = Broadcast only Enter
settings-label-keyboard-chord_timeout_ms = Chord timeout
settings-label-keyboard-paste_warning_kb = Large-paste warning threshold

# images
settings-label-images-protocols = Image protocols
settings-label-images-max_width_cols = Largest image width
settings-label-images-max_decode_bytes = Largest image decoded
settings-label-images-max_concurrent = Images held at once
settings-label-images-max_memory_mb = Image memory ceiling
settings-label-images-remote_enabled = Let a program send images
settings-label-images-placeholder = Text drawn where an image is refused
settings-label-images-actions = What a click on an image does

# ai
settings-label-ai-palette_key = AI palette key
settings-label-ai-profile = AI profile
settings-label-ai-permission = When an agent asks
settings-label-ai-request_timeout_ms = Model request timeout
settings-label-ai-max_retries = Model request retries
settings-label-ai-retry-base_delay_ms = First retry delay
settings-label-ai-retry-max_delay_ms = Longest retry delay
settings-label-ai-retry-jitter = Retry delay randomisation
settings-label-ai-context_lines_default = Context lines sent with a request
settings-label-ai-context_max_bytes = Largest context sent
settings-label-ai-include_scrollback_search = Include the scrollback search in the context
settings-label-ai-audit_path = Audit log file
settings-label-ai-budget-max_tokens = Token budget
settings-label-ai-budget-max_calls_per_session = Calls per session
settings-label-ai-budget-max_cost_per_session_usd = Cost budget per session
settings-label-ai-mcp-transport = MCP transport
settings-label-ai-mcp-listen = MCP listen address
settings-label-ai-mcp-allow_remote_cleartext = Accept plain HTTP outside the loopback
settings-label-ai-mcp-allow_remote = Allow the MCP server outside the loopback
settings-label-ai-image_max_bytes = Largest image sent to a model

# serial
settings-label-serial-baud = Baud rate
settings-label-serial-parity = Parity
settings-label-serial-flow_control = Flow control
settings-label-serial-line_mode = How a serial line is buffered
settings-label-serial-log_format = Whether every serial line is timestamped
settings-label-serial-reconnect_delay_ms = Reconnect delay

# update
settings-label-update-url = Update server address
settings-label-update-channel = Update channel
settings-label-update-check = Check for updates on its own
settings-label-update-check_interval_h = Hours between update checks
settings-label-update-keep_previous = Keep the previous version

# telemetry
settings-label-telemetry-enabled = Telemetry
settings-label-telemetry-crash_reports = Crash reports

# cli
settings-label-cli-ssh_default = What "emt ssh" opens
settings-label-cli-ipc_timeout_ms = IPC timeout
settings-label-cli-ipc_retries = IPC retries
settings-label-cli-ipc_max_message_bytes = Largest IPC message
settings-label-cli-ipc_path = IPC endpoint
settings-label-cli-ipc_dedup_entries = IPC answers kept for a retry
settings-label-cli-io_chunk_bytes = CLI read and write block size
settings-label-cli-resize_poll_ms = Terminal size poll interval
settings-label-cli-pager = Pager
settings-label-cli-pager_threshold_lines = Lines above which output is paged
settings-label-cli-exit_codes = Exit-code set
settings-label-cli-history_limit = How much command history is read
settings-label-cli-open_spawns = "emt open" starts a window

# log
settings-label-log-level = Log level
settings-label-log-max_size_mb = Log size before rotation
settings-label-log-redact_secrets = Redact secrets in the log
settings-label-log-max_binary_mb = Largest CLI binary
settings-label-ai-audit = Audit AI actions
settings-label-ai-enabled = Enable AI
settings-label-ai-mcp-allow_hosts = Hosts the MCP server may reach
settings-label-ai-mcp-quiet_ms = MCP output quiet time (ms)
settings-label-ai-mcp-run_timeout_ms = MCP session wait timeout (ms)
settings-label-ai-mcp-badge_linger_ms = MCP badge linger (ms)
settings-label-ai-mcp-deny = Commands the MCP server refuses
settings-label-ai-mcp-rules-deny = Commands the assistant may never run
settings-label-ai-mcp-rules-destructive = Commands that always ask
settings-label-ai-mcp-rules-safe = Commands that run without asking
settings-label-ai-mcp-host_permission = Permission level per host or folder
settings-label-ai-mcp-grants = Allowed without asking again
settings-label-ai-mcp-enabled = Enable the MCP server
settings-label-ai-redact = Redact secrets before sending
settings-label-cli-completions = Shell completions
settings-label-cli-ssh_compat = OpenSSH compatibility
settings-label-images-enabled = Show inline images
settings-label-log-file = Log file
settings-label-log-max_files = Log files to keep
settings-label-log-profile_events = Log profiling events
settings-label-parallel-collect_stdout = Collect output of parallel commands
settings-label-serial-auto_reconnect = Reopen after a disconnect
settings-label-serial-data_bits = Data bits
settings-label-serial-echo = Local echo
settings-label-serial-log_enabled = Log the serial session
settings-label-serial-log_path = Serial log path
settings-label-serial-ports = Serial ports
settings-label-serial-scan_usb = Scan USB serial devices
settings-label-serial-stop_bits = Stop bits
settings-label-sftp-download_dir = Download folder
settings-label-sftp-follow_symlinks = Follow symbolic links
settings-label-sftp-hidden_files = Show hidden files
settings-label-sftp-invert_key = Invert selection key
settings-label-sftp-show_owner = Show the owner column
settings-label-ssh-auto_reconnect = Reconnect automatically
settings-label-ssh-compression = Compression
settings-label-ssh-control_master = Share SSH connections
settings-label-ssh-sftp_subsystem = Use the SFTP subsystem
settings-label-ssh-store_known_hosts = Store known hosts
settings-label-terminal-bracketed_paste = Bracketed paste
settings-label-terminal-cursor_blink = Cursor blink
settings-label-terminal-default_shell = Default shell
settings-label-terminal-drop_action = Dropping a file on the terminal
settings-value-terminal-drop_action-path = Insert the path into the terminal line
settings-value-terminal-drop_action-upload = Upload to the remote working folder
settings-label-terminal-dim_bold = Dim bold text
settings-label-terminal-font_ligatures = Font ligatures
settings-label-terminal-reflow = Reflow on resize
settings-label-terminal-selection_color = Selection colour
settings-label-terminal-sync_output_timeout_ms = Synchronised output timeout
settings-label-terminal-url_detection = Detect links
settings-label-transfer-adaptive-enabled = Adaptive transfers
settings-label-transfer-cache_strict = Strict transfer cache
settings-label-tunnels-reconnect = Reconnect tunnels
settings-label-ui-animations = Animations
settings-label-ui-chrome_bg = Window background
settings-label-ui-confirm_quit = Confirm before quitting
settings-label-ui-menu_bar_bg = Menu bar background
settings-label-ui-sidebar_bg = Sidebar background
settings-label-ui-status_bar = Show the status bar
settings-label-ui-status_bar_bg = Status bar background
settings-label-ui-tab_bar_bg = Tab bar background
settings-label-ui-tab_inactive_bg = Inactive tab background
settings-label-ui-text_muted = Muted text colour
settings-label-ui-text_primary = Primary text colour
settings-label-ui-toolbar_bg = Toolbar background

# The status strip's notes. A note is a **key**: the sentence the window
# draws today is the English row below, word for word, and the Serbian row is
# the same sentence in the other language. A note with a value in it is a row
# with a placeholder — `{ $name }` — and the call fills it.
clipboard.copied-characters-one = copied { $count } character
clipboard.copied-characters-few = copied { $count } characters
clipboard.copied-characters-many = copied { $count } characters
clipboard.copied-characters-colours-one = copied { $count } character with its colours
clipboard.copied-characters-colours-few = copied { $count } characters with their colours
clipboard.copied-characters-colours-many = copied { $count } characters with their colours
clipboard.copied-html-source = copied the HTML source ({ $count } characters)
clipboard.copy-over-html = the HTML
clipboard.copy-over-text = the plain text
clipboard.display-server = { $why } (is a display server running?)
clipboard.empty = the clipboard holds no text
clipboard.failed = the clipboard refused: { $why }
clipboard.handle-in-use = the clipboard handle is in use
clipboard.html-not-built = the formatted (HTML) copy could not be created
clipboard.no-thread = no thread for the clipboard: { $why }
clipboard.poisoned = the clipboard handle was left poisoned
clipboard.read-in-flight = another clipboard read is still in flight
clipboard.reader-stopped = the clipboard reader stopped without an answer
clipboard.refused = the copy was refused: { $why }
clipboard.selection-invalid = the selection is no longer valid: its rows were re-laid or trimmed
clipboard.timeout = the clipboard did not answer within { $ms } ms; the program that owns it may be busy
clipboard.unavailable = no clipboard here: { $why }
copy-limit.size-line = The selection is at least { $size }; the limit is { $limit }. Copy it anyway?
copy-limit.title = Copy large selection
file-picker.could-not-run = { $program } could not be run: { $why }
file-picker.exit-code = The picker ended with the exit code { $code }.
file-picker.failed = The file picker failed: { $why }.
file-picker.missing = There is no file picker on this machine.
file-picker.named-no-file = The picker named no file.
file-picker.named-no-file-there = The picker named no file that is there.
file-picker.no-exit-code = { $program } ended without an exit code
file-picker.said = { $why }: { $said }
file-picker.thread-ended = The picker thread ended without an answer.
file-picker.unusable = The file picker answered with nothing usable: { $why }.
key-batch-dialog.busy = { $name } is still running; one host at a time — the folder's key is made by the first run that needs it
key-batch-dialog.done = { $name } is done
key-batch-dialog.failed = { $name } failed at step { $step }
key-batch-dialog.operation-install = install
key-batch-dialog.operation-rotate = rotate
key-batch-dialog.running = { $name } — { $operation }
keygen-dialog.bad-kind = "{ $kind }" is not a kind of key this build has: it is one of { $kinds }
keygen-dialog.empty-file-name = The file is empty: a key needs a name.
keygen-dialog.fingerprint = { $fingerprint } written to { $path }
keygen-dialog.generating = The { $kind } key is being made: this takes a moment.
keygen-dialog.passphrase-mismatch = The two passphrases do not match — the key was not written.
osc52.ask = The server asked to set the clipboard ({ $bytes } bytes) — confirm or cancel.
osc52.clipboard-set-from-server = The clipboard was set from the server ({ $bytes } bytes)
osc52.no-selection = The server asked for a clipboard selection this terminal does not have.
osc52.not-base64 = The server's clipboard request was not base64 and was ignored.
osc52.refuse-read = The server asked for the clipboard's text and was refused.
osc52.server-given-clipboard = The server was given the clipboard's text.
osc52.too-large = The server's clipboard request was refused: { $bytes } bytes is over the limit of { $limit }.
search.count = { $n } of { $m } for { $needle }
search.idle = type what to find; Enter searches, Esc closes
search.no-match-all = no match for { $needle } in the whole scrollback. { $sentence }; { $action }
search.no-match = no match for { $needle } in the last { $cap } rows. { $sentence }; { $action }
status.ai-clipboard-refused = AI: the clipboard refused it: { $e }
status.ai-command-on-clipboard = AI: the command is on the clipboard
status.ai-edit-command = AI: edit the command, then Run here or Reject
status.ai-no-command = AI: there is no command to type
status.ai-no-session = AI: no session to type into
status.ai-rejected = AI: rejected — nothing was run
status.ai-session-refused = AI: the session refused it: { $e }
status.ai-typed = AI: typed { $bytes } bytes into the session — press Enter to run it
status.ai-unknown-answer = AI: unknown answer "{ $other }" — nothing was run
status.alias-no-bookmark = { $alias } has no bookmark, so a new key has nowhere to be recorded; import it first (Sessions -> Import from SSH config…)
status.bad-file-name = { $name } is not a name of a file: { $reason }
status.bad-font-size = a font size of { $pt } pt was asked for, which is not a size
status.binding-refused-many = the bindings { $keys } were refused; the schema's defaults are in force
status.chord-pending = { $key } — waiting for the second key
status.binding-refused-one = the binding "{ $one }" was refused; the schema's default is in force
status.bookmark-alias-saved = "{ $alias }" was saved
status.bookmark-copied = "{ $alias }" was copied as "{ $name }"
status.bookmark-empty-name = a name cannot be empty: nothing was written
status.bookmark-saved = "{ $name }" was saved
status.bookmark-saved-with-note = the bookmark "{ $name }" was saved; { $note }
status.bookmark-values-from-config = the values of "{ $alias }" come from the ssh config; saving them here copies them into the bookmark
status.bookmarks-not-readable = the bookmarks cannot be read: the window was not told where the bookmarks file is
status.bookmarks-not-writable = the bookmarks cannot be written: the window was not told where the bookmarks file is
status.bookmarks-read-failed = the bookmarks cannot be read: { $e }
status.broadcast-label-few = BROADCAST: { $tabs } tabs
status.broadcast-label-many = BROADCAST: { $tabs } tabs
status.broadcast-label-one = BROADCAST: { $tabs } tab
status.broadcast-no-tab = Broadcast: no tab is selected — right-click a tab to select it
status.broadcast-off = Broadcast is off: keystrokes go to this pane only
status.broadcast-on = { $label } · Esc or Ctrl+Shift+B stops it
status.broadcast-tab-off = broadcast: this tab no longer receives keystrokes
status.broadcast-tab-on = broadcast: this tab now receives keystrokes
status.cancel-nothing-yet = { $note } (nothing was cancelled yet)
status.checked-hosts-few = checked { $n } hosts in { $group }
status.checked-hosts-many = checked { $n } hosts in { $group }
status.checked-hosts-one = checked { $n } host in { $group }
status.clipboard-clear-failed = the clipboard could not be cleared: { $e }
status.clipboard-no-path = the clipboard holds no path
status.clipboard-read-failed = the clipboard could not be read: { $error }
status.clipboard-set-failed = the clipboard could not be set: { $e }
status.clipboard-unavailable-why = clipboard unavailable: { $why }
status.clipboard-write-failed = the clipboard could not be written: { $e }
status.close-panel-first = close the panel first
status.command-restored = put the command back ({ $count } bytes, no line ending) — press Enter to run it
status.connecting-to = connecting to { $name } …
status.copied-password-cleared = the copied password was cleared from the clipboard
status.copy-cancelled = the copy was cancelled
status.copy-failed = copy: { $e }
status.copy-key-failed = copy key: { $why }
status.copy-key-no-row = copy key: no row is selected
status.copy-no-session = copy: no session to copy from
status.copy-nothing-selected = copy: nothing is selected
status.copy-over-limit = { $name } is over the limit of { $limit } bytes — confirm or cancel
status.copy-selection-gone = copy: the selection is gone — nothing was copied
status.copy-selection-invalid = copy: the selection is no longer valid
status.copy-selection-invalid-nothing = copy: the selection is no longer valid — nothing was copied
status.copy-unknown-answer = the copy got an unknown answer "{ $other }"
status.cpu-no-inline-images = this window is drawn by the CPU, which cannot draw inline images
status.demo-selection = demo: a { $mode } selection over four rows
status.editing-syntax = editing the syntax definition in "{ $slot }"
status.exported-to = exported { $count } to { $path }
status.file-exported = exported to { $file }
status.file-imported = imported { $file }
status.file-parse-failed = { $file } does not parse: { $why }
status.file-read-failed = { $file } cannot be read: { $e }
status.filter-cleared = filter cleared
status.filter-no-match = no host matches { $text }
status.filter-open = search: type a name or address, Enter connects, Esc clears
status.filter-rows = { $shown } of { $total } rows
status.first-run-step-saved = first-run step saved
status.first-run-step-not-saved = step removed for this session, but its state could not be saved
status.first-run-hidden = first-run guide hidden on future starts
status.first-run-hide-not-saved = guide hidden for this session, but its state could not be saved
status.folder-checklist-cannot-run = the folder checklist cannot run: this window has no ssh config or cannot ask about a host key
status.folder-checklist-unavailable = the folder checklist is not available: the window was not told where the ssh config is
status.folder-holds-hosts-few = the folder "{ $path }" holds { $hosts } hosts; move them or delete them first
status.folder-holds-hosts-many = the folder "{ $path }" holds { $hosts } hosts; move them or delete them first
status.folder-holds-hosts-one = the folder "{ $path }" holds { $hosts } host; move them or delete them first
status.folder-key-unavailable = the folder key is not available: the window was not told where the ssh config is
status.folder-read-failed = the folder { $path } could not be read: { $e }
status.folder-read-failed-why = the folder { $path } could not be read: { $why }
status.history-offset = history −{ $n }
status.mcp-level = MCP level { $level }: the assistant acts without asking
status.mcp-listening = MCP: { $addr }
status.mcp-call = MCP: { $tool } on { $session }
status.home-cannot-close = the Home tab cannot be closed
status.home-no-menu = the Home tab has no menu of its own
status.home-no-pane = the Home tab has no pane to split
status.host-added = the host "{ $name }" was added
status.host-deleted = "{ $what }" was deleted
status.host-in-no-folder = the selected host is in no folder
status.host-manager-unavailable = the host manager is not available: the window was not told where the ssh config is
status.host-panel-unavailable = the host panel is not available: the window was not told where the ssh config is
status.host-renamed = "{ $what }" is the name now
status.split-with-local = a split of an ssh pane now opens a local shell
status.split-no-bookmarks = there are no bookmarks or ssh hosts to split to
split-bookmark.title = Split to a bookmark
split-bookmark.choose-first = Choose a bookmark first.
status.split-with-same-host = a split of an ssh pane now opens the same host
status.folder-created = Folder "{ $name }" created
status.folder-renamed = Folder renamed to "{ $name }"
status.host-moved = "{ $name }" moved to "{ $folder }"
status.host-moved-top = "{ $name }" moved to the top of the tree
tree-drag.moved-beside = "{ $name }" moved next to "{ $other }"
tree-drag.folder-moved = Folder "{ $name }" moved to "{ $folder }"
tree-drag.folder-moved-top = Folder "{ $name }" moved to the top of the tree
tree-drag.refused-into-itself = A folder cannot be moved into itself or one of its own folders: "{ $name }"
tree-drag.refused-taken = There is already a folder "{ $name }" there
tree-drag.not-movable = Only saved sessions and their folders can be moved; this one comes from the SSH config
tree-drag.refused-sorted = The sidebar is sorted, so items cannot be placed by hand. Right-click the sidebar's empty space and choose Sort by: Manual order. Moving into a folder still works.
tree-move.moved = "{ $name }" moved
tree-sort.changed = Sidebar order: { $order }
tree-sort.manual = manual
tree-sort.name = name A–Z
tree-sort.name-desc = name Z–A
tree-sort.host = host
host-tooltip.name = Name
host-tooltip.alias = Alias
host-tooltip.hostname = Hostname
host-tooltip.port = Port
host-tooltip.user = User
host-tooltip.auth = Authentication
host-tooltip.auth-password = Password
host-tooltip.auth-key = Key: { $path }
host-tooltip.note = Note
status.image-dropped = an image arrived before the window existed and was dropped
status.import-checklist-unavailable = the import checklist is not available: the window was not told where the ssh config is
status.import-failed = the import failed: { $e }
status.imported-hosts-few = imported { $n } hosts into the sidebar
status.imported-hosts-many = imported { $n } hosts into the sidebar
status.imported-hosts-one = imported { $n } host into the sidebar
status.item-nothing-selected = { $label }: nothing is selected
status.jumped-next-prompt = jumped to the next prompt
status.jumped-previous-prompt = jumped to the previous prompt
status.jumped-to-command = jumped to the command
status.key-copied = copied { $key }
status.keyboard-side-tabs = keyboard: side tabs
status.keyboard-status = keyboard: status strip
status.keyboard-tabs = keyboard: tabs
status.keyboard-terminal = keyboard: terminal
status.keyboard-tree = keyboard: tree
status.keyboard-macros-panel = keyboard: macros panel
status.keyboard-tunnels-panel = keyboard: tunnels panel
status.label-not-open = { $label } is not open
status.label-nothing-selected = { $label }: nothing is selected
status.latency = { $ms } ms
status.latency-under-1ms = <1 ms
status.layout-not-written = the layout file could not be written: { $why }
status.legacy = ⚠ legacy
status.legacy-name = legacy algorithm in use: { $algorithm }
status.local-shell-failed = a local shell did not start: { $e }
status.macro-needs-name = a macro needs a name
status.macro-mouse-outside = the macro stopped: a mouse gesture falls outside the pane
status.macro-name-taken = there is already a macro called { $name }
status.macro-not-loaded = the macro could not be read: { $e }
status.macro-play-no-macro = there is no macro named { $name }
status.macro-play-no-tab = there is no tab with the id { $id }
status.macro-not-played = the macro was not played: { $e }
status.macro-not-removed = the macro was not removed: { $e }
status.macro-not-saved = the macro was not saved: { $e }
status.macro-over = the macro is over
status.macro-renamed = the macro is now called { $name }
status.macro-saved = the macro { $name } is saved
status.macro-duplicated = copied to the macro { $name }
status.macro-exported = the macro { $name } is exported to { $path }
status.macro-not-exported = the macro was not exported: { $e }
status.macro-step-bad-text = this text cannot be sent: { $reason }
status.macro-step-bad-ms = the delay is not a whole number of milliseconds: { $value }
status.macro-session-gone = the macro stopped: the session it played into is gone
status.macro-stopped = the macro stopped: { $reason }
status.macro-stopped-bytes = the macro stopped: the pane did not take the bytes
status.macros-no-directory = the macros have no directory: the window does not know where they live
status.macros-not-listed = the macros cannot be listed: { $e }
status.mapping-applied = the mapping was applied
status.mapping-not-applied = the mapping was not applied: { $e }
status.marked-prompt = marked this line as a prompt
status.menu-closed = menu closed
status.menu-closed-nothing-highlighted = menu closed: nothing was highlighted
status.menu-no-point = the menu has no point to select at
status.menu-not-over-session = the menu was not opened over a session
status.multi-exec-off = multi-execution mode off — the selection and the tabs are kept
status.multi-exec-on = multi-execution mode: { $count } tabs, every keystroke goes to all of them
status.named-with-reason = { $name }: { $reason }
status.connect-failed-short = { $name }: connection failed ({ $reason })
status.reason-host-key-changed = host key changed, refused
status.reason-host-key = host key refused
status.no-action-for-button = { $name }: no action is defined for this button
status.no-command-to-jump = there is no command to jump to
status.no-command-to-restore = there is no command to put back
status.no-earlier-prompt = there is no earlier prompt
status.no-first-run-step = there is no first-run step { $index }
status.no-folder-selected = no folder is selected
status.no-syntax-directory = This window has no folder for syntax definitions
status.no-home-directory = the home directory is not known, so there is no rc file to edit
status.no-host-checked = no host is checked
status.no-host-selected = no host is selected
status.no-later-prompt = there is no later prompt
status.no-macro-to-edit = there is no macro to edit: choose one first
status.no-macro-to-play = there is no macro to play: choose one first
status.no-macro-to-remove = there is no macro to remove: choose one first
status.no-menus = the menu bar has no menus
status.no-pane-to-highlight = there is no pane to change the highlighting of
status.no-pane-to-split = there is no pane to split here
status.no-panel-here = this tab has no panel of its own to go into
status.no-prompt-to-mark = the alternate screen has no prompt to mark
status.no-recording = there is no recording to stop
status.no-row-selected = no row is selected
status.no-scrollback = no scrollback to clear
status.no-session = there is no session
status.no-session-for-macro = there is no session to play the macro into
status.no-session-to-jump = there is no session to jump in
status.no-session-to-mark = there is no session to mark a prompt in
status.no-session-to-restore = there is no session to put the command back in
status.no-such-bookmark = there is no bookmark named "{ $alias }"
status.no-such-command = there is no such command
status.no-such-menu = { $label }: there is no such menu
status.no-such-tab = there is no such tab
status.note-joined = { $note } · { $added }
status.note-with-reason = { $note } — { $why }
status.nothing-chosen = nothing was chosen
status.nothing-pasted = nothing could be pasted
status.nothing-selected = nothing is selected
status.nothing-selected-pick-row = nothing is selected — pick a row first
status.nothing-to-retry = there is nothing to retry
status.nothing-to-run = there is nothing to run
status.onboarding = the first-run steps are on the Home tab: import your hosts, choose the font size and see where the settings live
status.pane-not-cuttable = this pane cannot be cut here
status.pane-too-small = this pane is too small to split into four: { $cols }x{ $rows } cells, and the minimum is { $min_cols }x{ $min_rows }
status.panel-closed = panel closed
status.panel-nothing-else = there is nothing else in this panel to go to
status.host-picker-no-hosts = there are no hosts to choose
status.parallel-run-unavailable = the parallel run is not available: this window was not told how to reach the hosts
status.keygen-started = the key is being made: this takes a moment for an RSA key
status.keygen-cancelled = the key generation was cancelled: nothing was written
status.keygen-already-running = a key is already being made: wait for it or cancel it
status.parallel-run-cancelled = the run was cancelled: every target was stopped
status.password-forgotten = the saved password was forgotten
status.password-hidden = the password is hidden again
status.password-saved = the password was saved
status.password-stored = the password for { $target } is stored in { $store }
status.password-not-stored-host-key = the password for { $target } was not stored: this host's key was confirmed in this session, so the host is not known yet — it is kept for this session only
status.password-not-stored-policy = the password for { $target } was not stored: this profile never stores passwords — it is kept for this session only
status.password-store-failed = the password for { $target } was not stored — { $store } refused the write: { $reason } — it is kept for this session only, and the next connect asks again
status.vault-still-locked = the vault is still locked
status.vault-unlocked = the vault is unlocked
status.paste-analyser = { $note } — the analyser found { $count } and was not asked about
status.paste-cancelled = paste: cancelled
status.paste-clipboard-empty = paste: the clipboard holds no text
status.paste-failed = paste: { $e }
status.paste-no-session = paste: no session to paste into
status.paste-session-refused = paste: the session refused it: { $e }
status.paste-unknown-answer = paste: unknown answer "{ $other }" — nothing was sent
status.pasted-bytes = pasted { $count } bytes
status.path-copied = copied { $path }
status.path-copy-failed = the path could not be copied: { $error }
status.path-empty = a path cannot be empty
status.path-restored = the path was restored to { $path }
status.paths-copied-one = copied { $count } path
status.paths-copied-few = copied { $count } paths
status.paths-copied-many = copied { $count } paths
status.paths-copied-with-reason-one = copied { $count } path — { $reason }
status.paths-copied-with-reason-few = copied { $count } paths — { $reason }
status.paths-copied-with-reason-many = copied { $count } paths — { $reason }
status.paths-copy-failed = the paths could not be copied: { $error }
status.playing = playing { $name }
status.preset-paths-missing = the presets are not available: the window was not told where the bookmarks file is
status.preset-saved = the preset "{ $name }" was saved
status.queued-transfers-one = queued { $count } transfer — { $reason }
status.queued-transfers-few = queued { $count } transfers — { $reason }
status.queued-transfers-many = queued { $count } transfers — { $reason }
status.queued-transfers-only-one = queued { $count } transfer
status.queued-transfers-only-few = queued { $count } transfers
status.queued-transfers-only-many = queued { $count } transfers
status.queued-uploads-one = queued { $count } upload
status.queued-uploads-few = queued { $count } uploads
status.queued-uploads-many = queued { $count } uploads
status.recorded = recorded { $name }
status.recording = recording { $name }
status.recording-already-running = a recording is already running: stop it before starting another
status.play-while-recording = stop the recording first: a macro cannot be played while it is being recorded
status.recording-not-saved = the macros have no directory: the recording was not saved
status.rotation-no-host-key = the rotation is not available: this window cannot ask about a host key
status.rotation-unavailable = the rotation is not available: the window was not told where the ssh config is
status.row-not-built = { $label } is not available
status.saved-not-shown = saved to the file but not shown here: { $key } — { $why }
status.scrollback-cleared = cleared { $n } lines of scrollback
status.search-closed = search closed
status.search-no-session = this tab has no session to search
status.select-all-no-session = select all: there is no session
status.select-all-nothing = select all: there is nothing to select
status.selected-everything = selected everything
status.selected-line = selected the line
status.selected-rows-one = selected { $count } row
status.selected-rows-few = selected { $count } rows
status.selected-rows-many = selected { $count } rows
status.selected-to-line-end = selected to the end of the line
status.selected-to-line-start = selected to the start of the line
status.selected-word = selected the word
status.server-clipboard-cancelled = The server's clipboard request was cancelled
status.server-clipboard-no-session = the server asked for the clipboard and there is no session to answer it
status.server-clipboard-not-text = the server's clipboard request was not text and was ignored
status.server-clipboard-read-failed = the server asked for the clipboard and it could not be read: { $e }
status.server-clipboard-unknown = the server's clipboard request got an unknown answer "{ $other }"
status.session-ended = Session ended: { $reason }
status.session-refused-command = the session refused the command: { $e }
status.settings-not-saved = settings not saved: no settings file
status.settings-not-saved-key = settings not saved: { $key } — { $e }
status.settings-not-saved-tried = { $note } (tried { $path })
status.sftp-keyboard-back = the SFTP browser gave the keyboard back
status.sftp-open-failed = the SFTP browser could not be opened: { $error }
status.sftp-pick-local-file = pick a file in the local pane, then Upload again from the SFTP tab
status.sidebar-collapsed = sidebar collapsed — click its side tab, or Ctrl+Shift+S, to bring it back
status.single-mode-already-one = single terminal mode: this tab already has one pane
status.single-mode-no-panes = single terminal mode: the Home tab has no panes
status.single-mode-one-pane = single terminal mode: one pane in this tab
status.slot-not-user-definition = "{ $slot }" is not one of the eight user definitions: { $names }
status.slot-saved = saved { $slot } and put it in force in this pane
status.slot-saved-not-usable = saved { $slot }, but it cannot be used: { $why }
status.slots-filled = filled { $filled } empty slots with samples
status.snippet-copied = the snippet was copied to the clipboard
status.startup-macro-failed = { $name }: the startup macro did not run: { $e }
status.startup-macro-no-credentials = { $name }: the startup macro did not run: the credential store is not available
status.startup-macro-mouse-outside = the startup macro stopped: a mouse gesture falls outside the pane
status.startup-macro-stopped = the startup macro stopped: { $reason }
status.startup-macro-stopped-bytes = the startup macro stopped: the pane did not take the bytes
status.syntax-editor-closed = the syntax editor closed
status.syntax-highlighting-already = syntax highlighting: { $name } was already in use here
status.syntax-highlighting-set = syntax highlighting: { $name } in this pane
status.syntax-loaded = the definition in "{ $after }" is loaded
status.syntax-not-usable = "{ $name }" cannot be used: { $why }
status.submenu-closed = the submenu closed
status.submenu-closed-empty = the submenu closed: nothing was highlighted
status.technical-names-hidden = technical names: hidden
status.technical-names-shown = technical names: shown
status.thread-not-started = { $name }: no thread could be started ({ $e })
status.title-bar-failed = the title bar could not be changed: { $detail }
status.tile-view-label = tile view: { $label }
status.tile-view-off = tile view off
status.tile-view-on = tile view: { $label } — Ctrl+Shift+B broadcasts to the selected tiles
status.top-of-tree = this is the top of the tree
status.transfers-waiting-one = { $count } transfer is waiting — this session has no remote side to move it
status.transfers-waiting-few = { $count } transfers are waiting — this session has no remote side to move them
status.transfers-waiting-many = { $count } transfers are waiting — this session has no remote side to move them
status.transfers-waiting-no-remote-one = { $count } transfer is waiting — this session has no remote side
status.transfers-waiting-no-remote-few = { $count } transfers are waiting — this session has no remote side
status.transfers-waiting-no-remote-many = { $count } transfers are waiting — this session has no remote side
status.tunnels = tunnels: { $n }
status.tunnels-name = { $n } running tunnels; click to open the Tunnels panel
status.window-size-unknown = could not work out the window's size
split.axis-horizontal = stacked
split.axis-vertical = side by side
split.refused-columns = a split { $axis } needs { $needed } columns on each side and this pane has { $got }; make the window bigger or lower { $key }
split.refused-rows = a split { $axis } needs { $needed } rows on each side and this pane has { $got }; make the window bigger or lower { $key }

# --- The panels' own sentences ---

# The **empty states** of the window's lists: the sentence a list draws when
# it has nothing in it, the action a person can take, and the error and
# loading rows. The key is the row's identity; the sentence a person reads
# is the catalogue's.
empty-states.session-tree = No hosts yet — the sidebar lists the hosts you chose
empty-states.tools-tab = No tunnels yet — the panel lists the tunnels of this window
empty-states.macros-tab = No macros yet — the panel lists the macros you recorded
empty-states.sftp-tab = There is no remote side — this session is local
empty-states.sftp-not-connected = This session is not connected — connect it first, then open the Files tab again
empty-states.sftp-connecting = This session is still connecting — the files appear when it is connected
empty-states.remote-listing = This directory is empty — the server listed no files here
empty-states.host-manager = No host to show — the manager lists the hosts of your ssh config and your bookmarks
empty-states.keybindings = No action is rebindable — the panel lists every action this window has
empty-states.search-results = The search found nothing in the rows it read
empty-states.files-local = This folder has no files — the local pane lists the folder the tab opened in
empty-states.files-queue = No transfers yet — the queue lists the files you copy between the panes
empty-states.action.import-from-ssh-config = Import from SSH config…
empty-states.action.new-session = New session…
empty-states.action.add-a-tunnel = Add a tunnel…
empty-states.action.record-a-macro = Record macro…
empty-states.action.refresh-the-listing = Refresh the listing
empty-states.action.import-from-another-program = Import from another program…
empty-states.action.new-session-in-this-folder = New session in this folder…
empty-states.action.run-bookmark-preset = Run "emt bookmark preset" to make one
empty-states.action.run-diagnostics = Run "emt diagnostics" to check it again
empty-states.action.run-keybinds-list = Run "emt keybinds list" to see the table
empty-states.action.esc-clears-the-search = Esc clears the search; a shorter word finds more.
empty-states.action.install-the-shell-integration = Install the shell integration with "emt shell-integration install"
empty-states.action.change-the-local-start-dir = Change "sftp.local_start_dir" with "emt config", then open the Files tab again
empty-states.action.select-a-file = Select a file and press the copy key
empty-states.error.bookmarks = The bookmarks file could not be read: { $path }
empty-states.error.source = The source file could not be read: { $path }
empty-states.error.ssh-config = The ssh config could not be read: { $path }
empty-states.error.remote-listing = The remote listing of { $path } could not be read
empty-states.error.local-folder = The local folder could not be read: { $path }
empty-states.error-action.fix-or-diagnose = Fix the file, or run "emt diagnostics" to see what is wrong
empty-states.error-action.check-the-path = Check the path, then run "emt import" again
empty-states.error-action.fix-or-validate = Fix the file, or run "emt validate"
empty-states.error-action.fix-the-folder = Fix the folder or change "sftp.local_start_dir", then open the Files tab again
empty-states.loading.reading = Reading { $path }…
empty-states.loading.reading-ssh-config = Reading the ssh config at { $path }…
empty-states.loading.listing = Listing { $path }…

# The **host manager**'s own words.
host-manager.imported = imported
hosts.column-name = Name
hosts.column-address = Address
hosts.column-imported = Imported
hosts.column-source = Source

# The **serial port**'s own words.
serial-transport.nothing-yet = the serial port has nothing to say yet
serial-transport.disconnected = the serial port is disconnected
serial-transport.busy = the serial device is not accepting output

# The **tile view**'s own words.
tile-view.layout.single = single tile
tile-view.layout.two-columns = 2 columns
tile-view.layout.two-rows = 2 rows
tile-view.bar = Tile view — { $label } · page { $page }/{ $pages }
tile-view.multi-exec = Multi-execution mode: commands are typed to all terminals

# The **tunnel panel**'s own words.
tunnel-panel.port-taken = The port { $port } on { $bind } is already in use.

# The **update panel**'s own words.
update-panel.no-record = This window has nowhere to remember an update check
update-panel.bad-version = The version of this build is not a version: { $why }.

# The **syntax highlighting**'s own words.
syntax.unknown-definition = "{ $name }" is not a definition this build has (the built-in ones are { $names }, and the eight user definitions are custom-1…custom-8)
syntax.definition-cannot-be-used = terminal.syntax = "{ $name }" cannot be used: { $why }; "{ $default }" is in use instead

# The **new session** form's own words: the refusals it answers with when a
# value is not one it can use.
connect-dialog.host-empty = The host is empty: type the host name or the alias to connect to.
connect-dialog.not-a-port = "{ $raw }" is not a port: a port is a number between 1 and 65535
connect-dialog.port-zero = A port of 0 is not a port: a port is between 1 and 65535.
connect-dialog.not-an-auth-mode = "{ $raw }" is not an auth mode: it is one of { $modes }
connect-dialog.bookmark-exists = A bookmark named "{ $name }" already exists; it was not overwritten.
connect-dialog.no-such-bookmark = There is no bookmark named "{ $alias }"; nothing was written.

# The **new host** form's own words: the refusals it answers with when a
# value is not one it can use.
preset-dialog.needs-a-name = The bookmark needs a name.
preset-dialog.needs-a-host = The bookmark needs a host to connect to.
preset-dialog.not-a-port = "{ $port }" is not a port
preset-dialog.no-such-preset = There is no preset named "{ $preset }".

# The **paste panel**'s own words: what it says about the size of the paste
# it is about to send.
paste-dialog.size-label = Size
paste-dialog.size-value = { $bytes } bytes
paste-dialog.size-value-kb = { $bytes } bytes ({ $kb } KB)
paste-dialog.size = The paste holds { $bytes } bytes.
paste-dialog.size-kb = The paste holds { $bytes } bytes ({ $kb } KB).

# The **folder checklist**'s own words: the word a row carries — colour is
# never the only signal — the key a row has, and the operation a *Run* does.
key-batch-dialog.state.not-done = not done
key-batch-dialog.state.running = running
key-batch-dialog.state.done = done
key-batch-dialog.state.failed = failed
key-batch-dialog.no-key = no key

# The **keybindings panel**'s own words: what it says when a binding cannot
# be written.
keybindings-dialog.no-settings-file = settings not saved: no settings file
keybindings-dialog.not-saved = settings not saved: { $key } — { $why }
keybindings-dialog.saved-not-shown = saved to the file but not shown here: { $key } — { $why }

# The **key rotation panel**'s own words: what each step's row says while
# the rotation runs.
rotate-dialog.waiting = waiting
rotate-dialog.skipped = Skipped: { $reason }.
rotate-dialog.step-failed = Failed: { $detail }.
rotate-dialog.no-such-bookmark = There is no bookmark named "{ $alias }"

# The **host details panel**'s own words: what it says about the password it
# keeps, and where a value came from.
host-details-dialog.empty-password = A password may not be empty.
host-details-dialog.no-saved-password = no saved password
host-details-dialog.no-saved-password-to-copy = There is no saved password to copy.
host-details-dialog.no-saved-password-to-forget = There is no saved password to forget.
host-details-dialog.password-locked = The password is in the locked vault.
host-details-dialog.password-not-read = The password could not be read: { $why }.
host-details-dialog.password-not-saved = The password could not be saved: { $why }.
host-details-dialog.password-not-forgotten = The password could not be forgotten: { $why }.
host-details-dialog.passwords-differ = The two passwords are not the same.
host-details-dialog.nothing-to-copy = There is nothing to copy: the password field is empty.
host-details-dialog.clipboard-refused = The clipboard refused: { $why }.
host-details-dialog.source.default = default
host-details-dialog.source.runtime = runtime
host-details-dialog.source.bookmark = ← bookmarks.toml

# The **folder key panel**'s choice sentence and explanatory disclosure.
folder-key-dialog.details-label = How this folder's key is used
folder-key-dialog.type-the-path = Type the path of an existing private key first.
folder-key-dialog.file-does-not-exist = { $file } does not exist; the folder's key has to be an existing private key file
folder-key-dialog.now-get = The folder's hosts now get { $file }.
folder-key-dialog.now-share = The folder's hosts now share a key generated for it.
folder-key-dialog.was-cleared = The folder's choice was cleared.
folder-key-dialog.not-saved = The choice could not be saved: { $why }.

# The **clipboard panel**'s own words: what the server asked for, in the
# words a person reads.
osc52.size = The program in the session wants to put { $bytes } bytes on your clipboard.
osc52.size-kb = The program in the session wants to put { $bytes } bytes ({ $kb } KB) on your clipboard.
osc52.payload-not-read = The payload could not be read.
osc52.payload-not-text = The payload was not text.

# The **session sheet**'s own words: the marker a secret field shows instead
# of its value.
session-sheet.redacted = «redacted»
session-sheet.password-confirm = Confirm password

# The **software renderer**'s own words: what the status strip says when the
# window is drawn by the CPU, and what the renderer says when it cannot
# start.
software.cpu-setting-reason = the renderer was set to "cpu" ("ui.renderer")
# The **notice** the CPU fallback raises: the short fact, because a notice is
# drawn in the corner and a long sentence overflows the window. The **full**
# sentence — with the driver's own reason — is on the Diagnostics page
# (`software.surface-refused`).
software.cpu-fallback-notice = the window is drawn by the CPU
software.renderer-sentence = software rendering — no GPU adapter: { $detail }
software.surface-refused = the GPU surface could not be configured, so the window is drawn by the CPU. ({ $reason })
software.surface-refused-bare = the surface refused the configuration
software.gpu-drawn = The GPU draws this window
software.gpu-refusal = the GPU path could not start ({ $reason })
software.no-adapter = there is no GPU adapter on this machine
software.window-title = Emuterra (software)

# The **link handler**'s own words: what it says when a URL is refused and
# when the operating system's program cannot be started.
urls.too-long = the URL is { $length } characters long; the limit is { $limit }
urls.not-a-scheme = "{ $scheme }" is not a scheme this program opens (http, https, ftp, file)
urls.not-a-url = this is not a URL with an http, https, ftp or file scheme
urls.text-mismatch = the text says { $visible } but the link points at { $target }; it was not opened
urls.link-too-long = the link is { $length } characters long; the limit is { $limit }
urls.file-from-remote-session = a file link from a remote session names a path on this machine, so it was not opened
urls.not-own-host = "{ $host }" is not this session's own host, so the link was not opened
urls.launcher-refused = a file link to "{ $name }" would run a program on this machine, so it was not opened
urls.no-url-opener = this build has no URL opener installed
urls.no-file-opener = this build has no file opener installed
urls.xdg-open-not-started = "xdg-open" could not be started: { $why }
urls.open-not-started = "open" could not be started: { $why }
urls.windows-refused-the-file = Windows refused the file (ShellExecuteW returned { $code })
urls.windows-refused-the-url = Windows refused the URL (ShellExecuteW returned { $code })

# The **file picker**'s own words: what it says when the operating system's
# own dialog could not be opened or answered nothing.
file-picker.com-not-started = COM could not be started on this thread: { $code }
file-picker.not-opened = The file picker could not be opened: { $why }.
file-picker.not-set-up = The file picker could not be set up: { $why }.
file-picker.named-no-file-with-why = The file picker named no file: { $why }.
file-picker.named-no-file-plain = The file picker named no file.
file-picker.folder-not-opened = The folder { $folder } could not be opened: { $why }.
file-picker.folder-not-usable = The folder { $folder } could not be used: { $why }.

# The **session tree's** own sentences: the names the tree asks for, the
# questions it asks and the reasons it refuses. The key is the row's
# identity; the sentence a person reads is the catalogue's.
tree-menu.name-empty-message = A name cannot be empty.
tree-menu.folder-name-ends-with-separator = "{ $name }" ends with a separator; the folder is called "{ $plain }"
tree-menu.host-name-with-separator = "{ $name }" cannot be the name of a host: "/" separates a folder's path
tree-menu.duplicate-name = { $name } copy
tree-menu.duplicate-name-numbered = { $name } copy { $n }
tree-menu.new-folder = New folder
tree-menu.new-subfolder = New subfolder
tree-menu.folder = Folder
tree-menu.subfolder = Subfolder
tree-menu.rename-folder = Rename folder
tree-menu.rename-host = Rename host
tree-menu.rename-tab-title = Rename tab — { $name }
tree-menu.rename-tab-help = Leave empty to use the session name again.
tree-menu.rename-action = Rename
tree-menu.move-to-folder = Move to folder
tree-menu.top-of-tree = (no folder - the top of the tree)
tree-menu.existing-folders = Existing folders
tree-menu.name = Name
tree-menu.delete-folder = Delete folder "{ $path }"?
tree-menu.delete-host = Delete host "{ $alias }"?
tree-menu.delete = Delete
tree-menu.delete-empty-message = It will be deleted.
tree-menu.delete-folder-one = The { $hosts } host in it will be deleted too.
tree-menu.delete-folder-few = The { $hosts } hosts in it will be deleted too.
tree-menu.delete-folder-many = The { $hosts } hosts in it will be deleted too.
tree-menu.delete-host-message = The bookmark and its settings will be deleted.

# The **import checklist**'s own sentences: what the panel says when the
# file it was given cannot be read, and what the CSV's preview shows. The
# key is the row's identity; the sentence a person reads is the catalogue's.
import-dialog.role-name = Name
import-dialog.role-host = Host
import-dialog.role-port = Port
import-dialog.role-user = User
import-dialog.role-group = Group
import-dialog.not-a-csv = This list is not a CSV file.
import-dialog.column-not-in-file-one = The column { $n } is not in the file — it has { $count } column.
import-dialog.column-not-in-file-few = The column { $n } is not in the file — it has { $count } columns.
import-dialog.column-not-in-file-many = The column { $n } is not in the file — it has { $count } columns.
import-dialog.no-column-named = The file has no column named "{ $value }".
import-dialog.mapping-has-no-host = The mapping does not say which column holds the host.
import-dialog.not-a-program = "{ $program }" is not a program to import from — the ones that are: { $programs }
import-dialog.emuterra-export-from-the-shell = The Emuterra export is imported from the shell: emt import --from emuterra <path>.
import-dialog.csv-needs-a-path = The CSV import needs the path of the file.
import-dialog.preview = Preview: { $alias } → { $user }@{ $host }:{ $port }.
import-dialog.preview-no-host = Preview: the mapping gives no host.
import-dialog.preview-failed = Preview: { $why }.

# The **font resolver**'s own sentences: the note a fallback carries when a
# family is not installed, cannot be read or is not monospaced. The key is the
# note's identity; the sentence a person reads is the catalogue's.
fonts.not-installed = { $key } "{ $family }" is not installed; using { $fallback }
fonts.not-readable = { $key } "{ $family }" could not be read ({ $why }); using { $fallback }
fonts.not-monospaced = { $key } "{ $family }" is not monospaced; using { $fallback }

# The **override catalogues**' own sentences: a person's own file beside
# `settings.toml` that holds a line the reader could not use. The sentence
# names the file and the line, because that is what the person has to fix.
i18n.override-problem = the override catalogue { $file } has a problem on line { $line }: { $problem }

# The **syntax editor**'s own sentences: the eight slots' labels — the
# terminal's own English names, pinned by the gate — and the refusals the
# panel answers with.
syntax-editor.slot-underline = Underline
syntax-editor.slot-red = Red
syntax-editor.slot-green = Green
syntax-editor.slot-yellow = Yellow
syntax-editor.slot-blue = Blue
syntax-editor.slot-magenta = Magenta
syntax-editor.slot-cyan = Cyan
syntax-editor.slot-blinking = Blinking
syntax-editor.no-name = A definition has no name: it is what a menu shows.
syntax-editor.matchers-unknown = The matchers are not a list this build knows: { $e }.
syntax-editor.cannot-create = { $path } cannot be created: { $e }
syntax-editor.cannot-write = { $path } cannot be written: { $e }

# The **transfer queue**'s own sentences: the row's words, the aggregate
# line's counts, the question a row asks and the notes the status strip
# carries on the queue's behalf. The key is the sentence's identity; the
# sentence a person reads is the catalogue's.
transfer-queue.ascii-cost = ASCII: the line endings are converted here, so the sizes differ and the transfer cannot be resumed at a chunk
transfer-queue.ascii-mark = ASCII
transfer-queue.speed-pending = calculating speed
transfer-queue.eta-seconds = { $seconds } s left
transfer-queue.eta-minutes = { $minutes } min left
transfer-queue.eta-hours = { $hours } h left
transfer-queue.state.waiting = waiting
transfer-queue.state.transferring = transferring
transfer-queue.state.verifying = verifying
transfer-queue.state.paused = paused
transfer-queue.state.done = done
transfer-queue.state.failed = failed
transfer-queue.state.cancelled = cancelled
transfer-queue.count-active = { $count } active
transfer-queue.count-waiting = { $count } waiting
transfer-queue.count-done = { $count } done
transfer-queue.count-failed = { $count } failed
transfer-queue.count-paused = { $count } paused
transfer-queue.count-cancelled = { $count } cancelled
transfer-queue.conflict-question = { $name } — there already
transfer-queue.apply-all = Apply to all
transfer-queue.folder-of-files = { $name } — a folder of { $files } files
transfer-queue.folder = { $name } — a folder
transfer-queue.cancel-all-armed = cancel all: press again to cancel every transfer
transfer-queue.no-transfer-chosen = select a transfer first
transfer-queue.already-finished = { $name }: already finished, nothing to cancel
transfer-queue.paused-note = { $name }: paused
transfer-queue.started-again = { $name }: started again
transfer-queue.cancelled-note = { $name }: cancelled
transfer-queue.cancelled-many = cancelled { $count } transfers
transfer-queue.resume-paused = { $name } — paused
transfer-queue.resume-running = { $name } — was running
transfer-queue.resume-waiting = { $name } — was waiting
transfer-queue.no-queue = No transfers.
status.search-on = search: { $what } on for this window ("{ $key }" is the saved default)
status.search-off = search: { $what } off for this window ("{ $key }" is the saved default)
status.setting-said-with-why = { $said } — { $why }
status.no-session-bridge = { $name }: this build cannot open sessions
status.layout-set-aside = the layout file was set aside: { $path }
status.layout-not-readable = the layout file could not be read: { $why }

# The **window's own** sentences: the notes the status strip carries, the
# refusals the panels answer with, and the answers the window gives over the
# IPC. The key is the sentence's identity; the sentence a person reads is
# the catalogue's.
status.field-selected = selected { $count } characters
status.field-hidden = the field is hidden: its text was not copied
status.field-nothing-selected = nothing is selected
status.field-copied = copied { $count } characters
status.field-copy-failed = the clipboard could not be written: { $e }
status.field-cut-failed = the text was not cut: the clipboard could not be written ({ $e }); the text and the selection are unchanged
status.field-read-failed = the clipboard could not be read: { $e }
status.connect-panic = internal error while connecting to { $name }: { $words }
status.connect-panic-bare = internal error while connecting to { $name }
status.session-panic = it panicked: { $words }
status.session-panic-bare = it panicked
status.zoom-note = { $pt } pt ({ $reset } resets)
status.ui-zoom-note = interface { $scale }× ({ $reset } resets)
status.tunnel-runtime-refused = the tunnel runtime could not be built
status.clipboard-not-installed = no clipboard was installed
status.search-regex-label = regular expression
status.search-case-label = case sensitivity
status.rename-unchanged = { $name } (nothing changed)
status.bookmark-store-missing = the bookmark cannot be saved: the window was not told where the bookmarks file is
status.sheet-not-open = the sheet is not open
status.settings-store-missing = the window was not told where the settings file is
status.bookmarks-store-missing = the window was not told where the bookmarks file is
status.bookmark-missing-after-write = the bookmark file answered with no bookmark named "{ $name }"
status.password-not-committed = the password is not committed: the host panel is not open
status.preset-needs-name = the preset needs a name
status.export-plaintext-warning = the passwords would be written in plain text — confirm that before exporting
status.export-not-a-format = that is not an export format
status.export-needs-a-file = the export needs a file to write
status.export-not-available = the export is not available: the window was not told where the ssh config is
status.sessions-not-read = the sessions could not be read
status.export-passphrase-short = the export passphrase must be at least { $shortest } characters long
status.local-pane-not-open = the local pane is not open: open Sessions → Files… once
status.path-has-no-name = the path { $path } has no name that could be a file
status.local-pane-nothing-selected = nothing is selected in the local pane — open Sessions → Files… and pick a file
status.macro-recording-paused = recording: paused at a password prompt
status.macro-recording = recording { $name }
status.rec-cell = ● REC { $name }
status.recording-name = Recording the macro { $name } — click to stop
status.macro-playing = playing { $name }
status.url-opened = opened { $url }
status.no-host-named = no host was named
status.no-tab-with-id = no tab has the id { $id }
status.not-a-tab-or-pane = { $name } is not a tab or a pane id
status.no-tab-or-pane-id = no tab or pane has the id { $wanted }
status.lines-must-be-more = the number of lines must be more than zero, and it was { $lines }
status.search-no-query = the search has no query
status.unknown-key-name = `{ $key }` is not a key: use a name such as enter, up, f10 or ctrl+c
status.transfer-unknown-op = unknown transfer operation "{ $op }" (use ls, put, get, pause, resume or cancel)
status.transfer-needs-id = the transfer operation "{ $op }" needs a transfer id
status.no-transfer-with-id = no transfer has the id { $id }
status.transfer-needs-paths = "{ $op }" needs at least one source and a destination folder
status.transfer-no-remote = this session has no remote side, so nothing can be transferred
status.transfer-bad-path = cannot transfer "{ $path }": { $why }
status.tunnel-unknown-op = unknown tunnel operation "{ $op }" (use ls, start or stop)
status.tunnel-needs-target = the tunnel operation "{ $op }" needs a tunnel id or name
status.no-tunnel-named = no tunnel has the id or name "{ $name }"
status.tunnel-expose-needs-person = this tunnel binds outside the loopback, so only a person can start it from the Tunnels panel
status.remote-file-list-not-asked = the file list of a remote session belongs to the session's own worker, and this window could not start it
status.remote-file-list-no-side = this session has no remote side, so its directory cannot be listed
status.directory-not-readable = the directory "{ $path }" cannot be read: { $e }
status.directory-changed = the directory "{ $path }" changed while it was read: { $e }
status.unknown-layout = { $other } is not a layout this build knows; it is v, h or quad
status.session-not-a-tab-or-pane = "{ $session }" is not a tab or a pane id
export-dialog.the-file-you-name = The file you name.
export-dialog.plaintext-warning = The passwords will be written in plain text — anyone who can read { $file } can read them.
settings-page.bundled-terminal-face = the bundled JetBrains Mono
settings-page.bundled-ui-face = the bundled Inter
settings-page.schema-empty-value = none
pane.local = Local
pane.local-numbered = Local { $n }
pane.disconnected = Disconnected
status.font-at-limit = the font is already at its { $limit } pt limit
status.font-size-is = the font size is already { $current } pt
status.interface-at-limit = the interface is already at its { $limit }× limit
status.interface-is = the interface is already { $reached }×

# Each one is a key, and the English row is the sentence the window draws.
#
# The **count**'s plural is the catalogue's rule (`plural.rule`), as everywhere
# else: the English says *line* and *lines*, the Serbian says *red*, *reda* and
# *redova*.

# The SFTP strip's five buttons: the **short** word the button carries and the
# **full** name the screen reader and the tooltip say.
sftp-tool.up = Up
sftp-tool.refresh = Refresh
sftp-tool.get = Download
sftp-tool.put = Upload…
sftp-tool.put-folder = Upload folder…
sftp-tool.download = Download
sftp-tool.upload = Upload…
sftp-tool.upload-folder = Upload folder…
sftp-tool.new-folder = New folder
sftp-tool.new = New dir
sftp-tool.more = More…

# The tree's root row — the group every session hangs under.
tree-menu.user-sessions = User sessions

# The pill that says how much output arrived unseen.
status.new-lines-one = ↓ 1 new line
status.new-lines-few = ↓ { $count } new lines
status.new-lines-many = ↓ { $count } new lines

# The search bar's answer when it found nothing.
search.count-no-match = no match

# The note that says which rows the list shows.
status.rows-of = rows { $first }–{ $last } of { $total }

# The tooltip on the sidebar's edge.
status.sidebar-edge-tooltip = drag to resize · double-click to hide

# The sidebar's offer to fill itself with the hosts it showed before.
status.ssh-config-reloaded-hosts-one = ssh config reloaded: { $count } host
status.ssh-config-reloaded-hosts-few = ssh config reloaded: { $count } hosts
status.ssh-config-reloaded-hosts-many = ssh config reloaded: { $count } hosts
status.ssh-config-reloaded-problems-one = and { $count } problem
status.ssh-config-reloaded-problems-few = and { $count } problems
status.ssh-config-reloaded-problems-many = and { $count } problems
status.ssh-config-reload-unavailable = this window cannot re-read the ssh config
status.keyring-unavailable = no system keychain (Secret Service) is running; using the vault at { $path }
sidebar.bookmarks-root = Bookmarks
sidebar.import-offer-one = Import the { $hosts } host the sidebar showed before? (Sessions → Import from SSH config…)
sidebar.import-offer-few = Import the { $hosts } hosts the sidebar showed before? (Sessions → Import from SSH config…)
sidebar.import-offer-many = Import the { $hosts } hosts the sidebar showed before? (Sessions → Import from SSH config…)

# The SFTP pane's own two sentences.
sftp-pane.listing-cut = the listing was cut at { $count } entries — the directory holds more
sftp-pane.worker-gone = the SFTP worker is gone
sftp-pane.scp-badge = SCP
sftp-pane.sudo-badge = sudo
sftp-pane.one-item-only = Rename, Properties and Permissions work on one item. Select a single row.
status.scp-needs-sftp = This needs SFTP; the session is using SCP (sftp.mode)
status.scp-in-use = Files are reached over SCP (sftp.mode)
status.sudo-opening = Opening the SFTP channel through sudo
status.sudo-next-transfer = sudo applies to the next transfer: the queue is still running
status.sudo-off-next-transfer = Your own account applies to the next transfer: the queue is still running
status.sudo-on = Browsing through sudo
status.sudo-off = Browsing as your own account again
status.sudo-failed = sudo is off: { $reason }
status.sudo-off-failed = Could not go back to the plain SFTP channel: { $reason }
sudo-dialog.title = Password for sudo on { $host }
sudo-dialog.account = sudo runs for { $user }
sudo-dialog.remember = Remember the sudo password
sudo-dialog.answer = Use sudo
status.scp-fell-back = The server refused the SFTP subsystem, so files are reached over SCP
transfer-queue.scp-paused = Paused: SCP cannot resume, so this file starts again from the beginning
transfer-queue.scp-no-resume = SCP cannot resume a transfer: the file is sent again from the start
transfer-queue.scp-verify = SCP checks the size only: the other verification levels need SFTP

# The connect's refusal when the vault's question was not answered.
connect.vault-not-unlocked = the vault was not unlocked: the question was not answered

# The images' three refusals.
image-menu.images-off = images are turned off (images.enabled = false)
image-menu.remote-images-off = this host may not send images (images.remote_enabled = false)
image-menu.bad-base64 = the image's base64 did not decode: { $error }

# The AI provider's three refusals.
ai-panel.ai-off = the AI is turned off in the settings (ai.enabled = false)
ai-panel.no-api-key = there is no API key for the profile '{ $profile }' — save one with "emt ai key set"
ai-panel.unknown-provider = the provider '{ $provider }' is not one this build knows — the providers are anthropic and openai

# The notes the window's start-up puts on the status strip.
shell-integration.write-failed = The shell-integration scripts could not be written to { $dir }: { $error }.
status.config-problem = the config has a problem: { $detail }
status.config-problem-more = and { $count } more; "emt validate" lists them all
status.unknown-icon = the icon "{ $name }" of "{ $alias }" is not one this build has; the default icon is used
status.no-bookmarks-yet = no bookmarks yet; the sidebar lists the hosts you chose — import one with Sessions → Import from SSH config…, and a local shell is open meanwhile
status.no-hosts-yet = no hosts in { $path }; a local shell is open and the tree will fill itself when there are some

# The note the local shell's fallback carries.
status.default-shell-not-a-program = terminal.default_shell names "{ $shell }", which is not a program this machine has; the platform's shell is used instead
status.details = Details
status.renderer = Renderer: { $name }
status.details-name = the status details; click to read the whole message
status.details-title = Status messages
status.details-empty = There are no messages yet.
status.details-copied = The status messages were copied.
status.details-copy-failed = The status messages could not be copied: { $e }
status.details-count-one = { $count } message
status.details-count-few = { $count } messages
status.details-count-many = { $count } messages

# The two views the Files pane does not draw yet.
files.list-view-not-drawn = The list view is not available. Use the details view.
files.large-icons-view-not-drawn = The large-icons view is not available. Use the details view.

# The seven badges' **tooltip** sentences. A picture of a fact is a picture
# a person has to decode, and the tooltip is where the decoding happens.
badge.saved-password = a password for this host is saved in the keychain
badge.password-only = this host authenticates with a password only
badge.legacy = this host needs the legacy algorithms
badge.tunnels = this host has tunnel definitions
badge.proxy-jump = this host is reached through a ProxyJump
badge.sftp-notes = this host has notes or tags
badge.insecure-host-key = this host does not check host keys (StrictHostKeyChecking no, from the SSH config or the bookmark); change it under Host key checking in Edit session
badge.config-problem = this host's block in the ssh config has errors

# The Diagnostics page names the host a problem belongs to.
diagnostics-page.row-host = { $message } (host: { $hosts })

# The SFTP pane's **fault** sentences. The fault's kind is its identity; the
# words are the catalogue's.
sftp-pane.timeout-connect = the server did not answer the SFTP handshake
sftp-pane.timeout = the server stopped answering
sftp-pane.refused = the server refused the listing: { $detail }

# The server answered the file browser with **text** instead of SFTP (a
# ForceCommand, a login script that prints something). One row for the window
# and for the command line: the sentence names the cause and shows what came.
sftp-fault.not-sftp = The server answered the file browser with text instead of SFTP — usually a ForceCommand or a login script that prints something. The server sent: “{ $sample }”.

# The search bar's count of what it found: the sentence the bar draws when a
# search has found something.
search.count-of = { $n } of { $m }
# The **scope** of the search, shown in the bar when the bound is finite: a
# search that found nothing must not read as "the history has no such line" when
# the history was not read whole.
search.scope-newest = Newest { $rows } rows

# What the pointer is told when it rests on one of the search strip's three
# buttons: the button and the **key** it stands for, so the mouse is a way of
# learning the keyboard and not a way of avoiding it. The keys are the search
# field's own: `Enter` is the older match, `Shift+Enter` the newer one, and
# `Esc` closes.
search.tip-prev = Previous match — Shift+Enter
search.tip-next = Next match — Enter
search.tip-close = Close the search — Esc

# The About page's own sentences. The values are the window's — the path,
# the family, the number — and the words around them are the catalogue's.
help.notices-found = { $path } ({ $crates } crates, { $assets } assets)
help.font-at-size = { $family } at { $size } pt
help.family-bundled = { $family } (bundled)

# The **overlay's** own sentence. The F12 overlay is the developer's
# instrument, but the one sentence it can hold is drawn in the window and is
# the catalogue's — byte-for-byte the sentence the overlay drew before.
instrument.not-measured = { $label } — not measured

# The Settings page's row descriptions, one per key of the schema: the grey
# sentence under a row's name. Id = `settings-doc-` + the key with dots turned
# into dashes (the same suffix as `settings-label-`). The English text is the
# schema's `Spec.doc` word for word (a test compares them); the schema keeps
# its copy for the CLI and the settings reference.

# general
settings-doc-general-confirm_close_with_sessions = Ask before the window closes while a connection is still open, so a stray click does not drop it.
settings-doc-general-restore_layout_on_start = Reopen the tabs and panes the window had when it was closed.
settings-doc-general-start_tab = The tab the window opens on.
settings-doc-general-single_instance = What a second instance of the program does.
settings-doc-general-restore_connect = Whether a restored host pane connects by itself or waits to be asked.
settings-doc-general-lock_wait_ms = How long "config set" waits for another writer before giving up; 0 = immediately.
settings-doc-general-lock_stale_ms = Take over a lock older than this (abandoned after a process crash).

# bookmarks
settings-doc-bookmarks-backup_count = How many rotated versions of the bookmarks file are kept.

# export
settings-doc-export-default_format = The format the Export sessions dialog starts on.
settings-doc-export-mremoteng_kdf_iterations = PBKDF2 iterations an mRemoteNG export declares and encrypts its passwords with.
settings-doc-export-min_passphrase_len = The shortest passphrase a native (.emtexport) export accepts.

# ui
settings-doc-ui-theme = The window's colour theme; the values come from the window's own theme table.
settings-doc-ui-language = The language of the program's words: "auto" follows the OS locale, the other values are the languages the program comes with.
settings-doc-ui-show_help = Whether popup panels show their explanatory help text by default.
settings-doc-ui-dark_title_bar = The window's title bar on Windows: "auto" follows the theme's own darkness, "on" and "off" override it; no other platform has a title bar to draw.
settings-doc-ui-screen_reader = Whether the window publishes an accessibility tree: "auto" and "on" let a screen reader read the window, "off" publishes nothing.
settings-doc-ui-ui_scale = The whole interface's scale: the chrome's type and icons and its layout — the band heights, the tree's row and indent, the sidebar's width; 1.0 is the shipped size, and the window's own display factor multiplies it when the display scale is followed.
settings-doc-ui-follow_high_contrast = Draw the window's chrome and dialogs in the system colours when Windows high contrast is on; the terminal keeps its own palette. "false" ignores the operating system's setting.
settings-doc-ui-dpi_aware = Follow the display's scale factor; "false" draws at the interface's own scale alone.
settings-doc-ui-renderer = Which renderer draws the window: "auto", "gpu" or "cpu".
settings-doc-ui-sidebar_width = The width of the session tree, in pixels.
settings-doc-ui-display_backend = Which display server the window uses.
settings-doc-ui-status_bar = The strip at the bottom of the window with the connection, size and transfer status.
settings-doc-ui-home_tab = Show the pinned Home tab as the first tab.
settings-doc-ui-background_activity = Show a visible mark on background tabs that receive output or finish.
settings-doc-ui-overlay_key = The key that shows the frame-time / input->pixel / RSS overlay.
settings-doc-ui-session_browser_key = The sequence that focuses the session browser's filter; expands a collapsed sidebar first.
settings-doc-ui-sidebar_toggle_key = The sequence that collapses the sidebar and brings it back (View → Show sidebar).
settings-doc-ui-tooltip_delay_ms = How long the pointer rests on the sidebar's edge before its tooltip appears; 0 shows it at once.
settings-doc-ui-search_key = The sequence that opens the scrollback search.
settings-doc-ui-help_key = The key that opens the help panel; "Esc" closes it.
settings-doc-ui-quick_connect_key = The sequence that gives the sidebar's search box the keyboard.
settings-doc-ui-parallel_key = The sequence that opens the parallel-execution dialog (Tools → Run on many hosts…).
settings-doc-ui-tunnels_key = The sequence that opens the tunnels panel (Tools → Tunnels…).
settings-doc-ui-reload_ssh_config_key = The sequence that reads the ssh config and the bookmarks again and refreshes the sidebar.
settings-doc-ui-command_palette_key = The sequence that opens the command palette (every built action, searchable).
settings-doc-ui-menu_bar_key = The sequence that opens the menu bar with its first enabled row highlighted.
settings-doc-ui-focus_region_key = The sequence that moves the keyboard to the next focus region — Terminal, Tree, Tabs.
settings-doc-ui-focus_region_back_key = The sequence that moves the keyboard to the previous focus region.
settings-doc-ui-search_max_rows = Search the newest rows only. 0 searches all history.
settings-doc-ui-search_regex = Whether the scrollback search's pattern is a regular expression.
settings-doc-ui-search_case_sensitive = Whether the scrollback search is case sensitive.
settings-doc-ui-search_block_rows = How many rows one frame of the scrollback search reads.
settings-doc-ui-filter_max_rows = How many rows the session tree draws after a filter; the rest are counted, not hidden ("emt hosts" still lists every host).
settings-doc-ui-split_min_cols = How many columns the smaller half of a side-by-side split may have; the split is refused below this.
settings-doc-ui-split_min_rows = How many rows the smaller half of a stacked split may have; the split is refused below this.
settings-doc-ui-layout_save_debounce_ms = How long the window waits after a change before it writes the layout file.
settings-doc-ui-dialog_list_rows = How many items a list row of a panel shows at once; the rest are reached with the arrow keys.
settings-doc-ui-note_ms = How long a transient message (a zoom, a refusal, a fallback) stays on the bottom bar, in ms; 0 = until the next message.
settings-doc-ui-rss_log_seconds = How often RSS is written to the log; 0 turns the sampler off.
settings-doc-ui-animations = Whether the window plays short animations. The system's "reduce motion" setting always turns them off.
settings-doc-ui-animation_ms = How long interface transitions such as panel slides take, in milliseconds; 0 turns them off.
settings-doc-ui-confirm_quit = Whether the window asks before it closes.
settings-doc-ui-show_unsupported_algo_banner = Whether the window warns that a host offers only legacy algorithms.
settings-doc-ui-spacing_unit = The size of the window's spacing grid, in pixels.
settings-doc-ui-density = Changes the padding and the row height.
settings-doc-ui-type_scale = Three chrome text sizes in pt, small to large.
settings-doc-ui-font_weights = Two chrome font weights; only the largest type step is bold.
settings-doc-ui-focus_ring = Always-visible focus ring.
settings-doc-ui-focus_ring_px = The width of the focus ring, in pixels.
settings-doc-ui-border_units = Panel border width, in spacing units.
settings-doc-ui-corner_radius = Corner radius in px for rounded chrome surfaces; 0 = square corners.
settings-doc-ui-double_click_ms = The window in which two clicks on the same target are one gesture.
settings-doc-ui-toolbar_icon_px = Edge of a toolbar button's icon in px, before the interface's scale.
settings-doc-ui-toolbar_label_px = Size of a toolbar button's label in px, before the interface's scale.
settings-doc-ui-small_icon_px = Edge of an icon in a tab or a field, in px, before the interface's scale.
settings-doc-ui-side_tab_icon_px = Edge of an icon in the sidebar's side-tab strip, in px, before the interface's scale.
settings-doc-ui-tree_icon_px = Edge of an icon in a session tree row, in px, before the interface's scale.
settings-doc-ui-side_tab_width = Width of the side-tab strip at the left edge in px; 0 hides the strip; 32 is the folded default.
settings-doc-ui-splitter_hit_px = Width of the sidebar splitter's hit zone in px, centred on the edge.
settings-doc-ui-scrollbar_width = Width of a scrollbar in px; the terminal's is clamped to the terminal's own padding.
settings-doc-ui-sidebar_max_fraction = The widest the sidebar may be dragged, as a share of the window width (0.1 to 0.9).
settings-doc-ui-sidebar_collapsed = Collapse the sidebar to nothing; the side-tab strip stays.
settings-doc-ui-sidebar_auto_collapse = Collapse the sidebar by itself when the window is narrow, and restore the width you left when it grows back.
settings-doc-ui-sidebar_source = What the sidebar lists: the bookmarks you chose, or the bookmarks and every host of ~/.ssh/config.
settings-doc-ui-sidebar_sort = How the sidebar orders hosts and folders: your own order (drag and drop), by name A–Z or Z–A, or hosts by address.
settings-doc-ui-sidebar_folders_first = List a folder's sub-folders above its hosts in the sidebar.
settings-doc-ui-sidebar_filter_mode = How the sidebar's search matches: only the exact letters you type in a name or address, or also names that hold those letters with others between them.
settings-doc-ui-sidebar_import_offered = Whether the one-time offer to import the hosts the sidebar used to show has been made; the window writes it so the offer is made once.
settings-doc-ui-onboarding_started = Whether the optional first-run guide was started.
settings-doc-ui-onboarding_do_not_show = Whether the optional first-run guide is hidden automatically.
settings-doc-ui-onboarding_import_hosts_done = Whether the import-hosts first-run step was completed or skipped.
settings-doc-ui-onboarding_connect_done = Whether the connect first-run step was completed or skipped.
settings-doc-ui-onboarding_find_files_done = Whether the SFTP first-run step was completed or skipped.
settings-doc-ui-recent_connections = Whether recent connections appear on the Home page.
settings-doc-ui-password_reveal_s = How long the host panel shows a saved password before it masks it again. The password is never copied by showing it — only the Copy button does that.
settings-doc-ui-menu_bar_height = Height of the menu bar (Terminal, Sessions, View, …) in px; 0 hides it.
settings-doc-ui-toolbar_height = Height of the icon toolbar in px; 0 hides it.
settings-doc-ui-quick_connect_height = Height of the sidebar's search band in px; 0 hides it.
settings-doc-ui-tab_bar_height = Height of the session tab strip in px; 0 hides it.
settings-doc-ui-status_bar_height = Height of the status strip in px; 0 hides it.
settings-doc-ui-tree_row_height = Height of one row in the session tree in px.
settings-doc-ui-tree_indent = Indent per level of the session tree in px.
settings-doc-ui-tree_badges = Show the badges of a host in the session tree.
settings-doc-ui-tree_badges_max = How many badges one tree row draws before the rest are summarised as "+N".
settings-doc-ui-chrome_font_pt = Font size of menu, toolbar, tab and status text in pt.
settings-doc-ui-text_gamma = The coverage curve of the chrome's labels; 1.0 is the identity.
settings-doc-ui-tree_visible_rows = Rows of the session tree that fit; 0 = as many as the sidebar holds.
settings-doc-ui-chrome_bg = The colour behind the window's own chrome.
settings-doc-ui-menu_bar_bg = Colour behind the menu bar, as #rrggbb; empty uses the theme's colour.
settings-doc-ui-toolbar_bg = Colour behind the toolbar, as #rrggbb; empty uses the theme's colour.
settings-doc-ui-quick_connect_bg = The colour behind the sidebar's search band; empty uses the theme's colour.
settings-doc-ui-sidebar_bg = The colour behind the session tree.
settings-doc-ui-tab_bar_bg = The colour behind the session tabs; empty uses the theme's colour.
settings-doc-ui-tab_active_bg = The active tab, which matches the terminal.
settings-doc-ui-tab_inactive_bg = The colour of a session tab that is not in front; empty uses the theme's colour.
settings-doc-ui-status_bar_bg = Colour behind the status bar, as #rrggbb; empty uses the theme's colour.
settings-doc-ui-status_date_bg = The colour of the date in the status strip.
settings-doc-ui-status_time_bg = The colour of the clock in the status strip.
settings-doc-ui-status_path_bg = The colour of the path in the status strip.
settings-doc-ui-text_primary = The colour of the window's own text.
settings-doc-ui-text_muted = The colour of the window's secondary text.
settings-doc-ui-font_family = The font of menus, buttons and dialogs. When empty, Inter, which comes with the program.
settings-doc-ui-text_on_accent = The colour of text drawn on an accent colour.
settings-doc-ui-accent = The one accent colour: selection, active tab, focus.

# terminal
settings-doc-terminal-font_family = The terminal's font. Only fixed-width fonts can be used; when empty, JetBrains Mono, which comes with the program.
settings-doc-terminal-font_fallback = Fonts used for characters the terminal font does not have, separated by commas. When empty, the program chooses.
settings-doc-terminal-font_size = The terminal's font size, in points.
settings-doc-terminal-px_per_pt = Device pixels per point (96/72 at 100% scale).
settings-doc-terminal-atlas_dim = Glyph atlas edge in pixels; the texture is dim² R8.
settings-doc-terminal-line_height = The height of a row, as a multiple of the font's size.
settings-doc-terminal-font_ligatures = Join character pairs such as "->" and "==" into one symbol when the font supports it.
settings-doc-terminal-cell_aspect_ratio = Cell width/height ratio; a multiplier on the face's own advance, so 1.0 leaves no space between two glyphs.
settings-doc-terminal-padding_px = The margin around the grid, on all four sides; the first character stops touching the tab bar.
settings-doc-terminal-subpixel_steps = How many horizontal phases the terminal grid uses for subpixel positioning; 1 keeps every glyph on a whole pixel.
settings-doc-terminal-fallback_advance_em = How wide a character is, as a fraction of the font size, when the face has no "0" to measure; the value is written to the log when it is used.
settings-doc-terminal-scrollback_lines = How many lines of scrollback are kept in memory; 0 means as many as fit.
settings-doc-terminal-scrollback_spill_lines = Above this it goes to disk.
settings-doc-terminal-scrollback_hot_lines = How many of the newest scrollback lines stay as plain rows.
settings-doc-terminal-shell_marks_max = How many lines may carry "OSC 133" marks at most; 0 = no marks at all.
settings-doc-terminal-scrollback_block_lines = How many lines one compressed scrollback block holds.
settings-doc-terminal-scrollback_spill_dir = Where the scrollback file goes; empty = the state directory.
settings-doc-terminal-scroll_on_output = Autoscroll only if the user is at the bottom.
settings-doc-terminal-scroll_on_keystroke = A keystroke that reaches the shell returns the view to the bottom.
settings-doc-terminal-scrollbar = When the terminal's scrollbar is drawn.
settings-doc-terminal-scrollbar_fade_ms = How long the scrollbar stays after a scroll when the scrollbar setting is "auto"; 0 = never show it at the bottom.
settings-doc-terminal-cursor_style = The shape of the caret.
settings-doc-terminal-cursor_blink = Make the cursor blink; turn it off for a steady cursor.
settings-doc-terminal-cursor_blink_ms = How long the cursor is visible before it blinks, in milliseconds.
settings-doc-terminal-copy_on_select = Copy as soon as the selection changes.
settings-doc-terminal-bracketed_paste = Whether a paste is announced with the bracketed-paste markers.
settings-doc-terminal-drop_action = What dropping a file on the terminal does: write its path, or upload it.
settings-doc-terminal-paste_checks = Which paste checks are made before a risky paste is confirmed.
settings-doc-terminal-paste_confirm_risky = Ask before a paste the analyser found something in.
settings-doc-terminal-paste_default_button = Which button Enter presses in the paste question: Cancel or Paste.
settings-doc-terminal-mouse_reporting = Send 1006 events to the server.
settings-doc-terminal-mouse_bypass_modifier = The modifier key that gives the pointer back to the window while a program is asking for mouse reports; "none" means the program keeps the mouse and the window's own handling (the selection, the context menu) cannot be reached.
settings-doc-terminal-mouse_motion_max_hz = How many motion reports per second a program asking for every motion may receive; the reports are also de-duplicated to the cell (to the pixel in the 1016 encoding), because an unthrottled 1003 stream saturates the channel.
settings-doc-terminal-alt_scroll = A wheel over the alternate screen sends the cursor keys when the program did not ask for the mouse (xterm's mode 1007).
settings-doc-terminal-focus_reporting = Report the window's focus gained and lost to a program that asked for it (xterm's mode 1004).
settings-doc-terminal-bell = What happens when the terminal bell rings.
settings-doc-terminal-default_shell = The program a local terminal runs; empty uses $SHELL or COMSPEC.
settings-doc-terminal-shell_login = Start the shell with the login flag.
settings-doc-terminal-shell_integration = Start the local shell with the shell-integration scripts (auto = yes, off = no).
settings-doc-terminal-max_fps = The highest frame rate the terminal is redrawn at.
settings-doc-terminal-quit_key = The sequence that closes the window; Ctrl+C stays the program's interrupt.
settings-doc-terminal-italic_slant = How far a cell's top is sheared sideways, in cells; 0 disables the slant.
settings-doc-terminal-bold_offset_px = How far a bold glyph is drawn a second time to the right, in physical px; 0 disables synthetic bold.
settings-doc-terminal-underline_offset_px = How far below the cell's bottom an underline is drawn, in physical px.
settings-doc-terminal-decor_thickness_px = How thick a drawn rule (underline, strike, overline) is, in physical px.
settings-doc-terminal-text_gamma = The coverage curve of the terminal's glyphs; 1.0 is the identity and below 1 thins the stems.
settings-doc-terminal-text_gamma_2x = The coverage curve's gamma at twice the font's size; the curve falls between the two as the size grows.
settings-doc-terminal-text_gamma_inverted = The coverage curve's gamma for dark text on a light background.
settings-doc-terminal-text_gamma_inverted_2x = The coverage curve's gamma at twice the font's size, for dark text on a light background.
settings-doc-terminal-text_contrast = How much the coverage curve lifts its middle without moving either end.
settings-doc-terminal-close_tab_key = The sequence that closes the active tab (and the window when it was the last one); "ctrl+w" is readline's backward-kill-word, so it is not the default.
settings-doc-terminal-max_sequence_len = Anti-DoS limit for ESC/DCS.
settings-doc-terminal-grapheme_clustering = The terminal does grapheme cluster processing (mode 2027) and says so when a program asks.
settings-doc-terminal-osc_colors = What a program may do with the palette: set it, only answer questions about it, or nothing at all.
settings-doc-terminal-hyperlinks = Follow the links a program opens (OSC 8); false reads the sequence and ignores it.
settings-doc-terminal-hyperlink_table_max = How many links the session keeps at once; the oldest goes when the table is full.
settings-doc-terminal-cwd_tracking = Track the working directory a program reports (OSC 7); the quiet status line does not display the path.
settings-doc-terminal-osc52_max_bytes = Clipboard limit via OSC 52.
settings-doc-terminal-osc52_require_confirm = Ask before importing from the server.
settings-doc-terminal-osc52_allow_read = Let the server read the clipboard (OSC 52); false refuses every read.
settings-doc-terminal-copy_max_bytes = How much is copied without asking.
settings-doc-terminal-reflow = Whether the text is laid out again when the window changes size.
settings-doc-terminal-reflow_budget_ms = How much reflow per frame.
settings-doc-terminal-double_click_word_chars = Characters that are part of a word (a double click selects them with it).
settings-doc-terminal-selection_drag = What a plain drag selects: a stream of text or a rectangle.
settings-doc-terminal-copy_mode_keys = Whether the window's copy mode (vi's keys over the scrollback) is available.
settings-doc-terminal-copy_mode_key = The sequence that enters copy mode.
settings-doc-terminal-right_click_action = Ctrl+right always opens the menu and Shift+right always pastes, whatever this says.
settings-doc-terminal-middle_click = Alt+middle ALWAYS copies, whatever this says.
settings-doc-terminal-wheel_lines = Lines per notch step; Ctrl+wheel zooms the part of the window clicked last and Shift+wheel scrolls a page instead, and neither uses this.
settings-doc-terminal-wheel_multiplier = Scroll speed multiplier; 2.0 is a page per notch. Not used by Ctrl+wheel or Shift+wheel either.
settings-doc-terminal-font_zoom_step = The factor one Ctrl+wheel notch multiplies the font or the interface by; Out divides by it, so the same factor serves both directions and they cannot disagree.
settings-doc-terminal-min_font_size = The smallest font Ctrl+wheel may reach, in the same unit as the terminal's font size.
settings-doc-terminal-max_font_size = The largest font Ctrl+wheel may reach.
settings-doc-terminal-zoom_in_key = The sequence that makes the part of the window clicked last one step bigger: the terminal's font size when the terminal was clicked, the whole interface's scale when anything else was.
settings-doc-terminal-zoom_out_key = The sequence that makes the part of the window clicked last one step smaller: the font when the terminal was clicked, the interface otherwise.
settings-doc-terminal-zoom_reset_key = The sequence that returns the part of the window clicked last to its setting — the terminal's font size when the terminal was clicked, the interface's scale otherwise.
settings-doc-terminal-split_vertical_key = The sequence that cuts the active pane side by side; the cut is refused when either half would be under the minimum number of columns.
settings-doc-terminal-split_horizontal_key = The sequence that cuts the active pane into two stacked halves; the cut is refused when either half would be under the minimum number of rows.
settings-doc-terminal-broadcast_key = The sequence that toggles input broadcast. MultiExec also sends terminal keys, including Ctrl+C, to every selected tile.
settings-doc-terminal-new_tab_key = The sequence that opens a new tab, as the + button does.
settings-doc-terminal-next_tab_key = The sequence that moves to the next tab, wrapping round.
settings-doc-terminal-prev_tab_key = The sequence that moves to the previous tab, wrapping round.
settings-doc-terminal-next_pane_key = The sequence that moves the focus to the next pane of the tab, in reading order.
settings-doc-terminal-prev_pane_key = The sequence that moves the focus to the previous pane of the tab, in reading order.
settings-doc-terminal-swap_pane_next_key = The sequence that exchanges the focused pane with the next one, in reading order.
settings-doc-terminal-swap_pane_prev_key = The sequence that exchanges the focused pane with the previous one, in reading order.
settings-doc-terminal-new_window_key = The sequence that opens a new window of this process with a fresh local shell.
settings-doc-terminal-detach_pane_key = The sequence that moves the focused pane into a new window of this process, with its session running.
settings-doc-terminal-paste_key = The sequence that pastes the clipboard into the active terminal.
settings-doc-terminal-copy_key = The sequence that copies the selection to the clipboard.
settings-doc-terminal-select_all_key = The sequence that selects the whole history and the whole screen.
settings-doc-terminal-select_to_line_start_key = The sequence that selects from the cursor to the start of its line.
settings-doc-terminal-select_to_line_end_key = The sequence that selects from the cursor to the end of its line.
settings-doc-terminal-clear_scrollback_key = The sequence that clears the scrollback; the screen stays.
settings-doc-terminal-prev_prompt_key = The sequence that moves the view to the previous prompt.
settings-doc-terminal-next_prompt_key = The sequence that moves the view to the next prompt.
settings-doc-terminal-rerun_key = The sequence that puts the last command back on the line, without running it.
settings-doc-terminal-mark_prompt_key = The sequence that marks the cursor's line as a prompt, and sends nothing.
settings-doc-terminal-clipboard_timeout_ms = How long a clipboard read waits for the program that owns it before giving up, in milliseconds.
settings-doc-terminal-clipboard_clear_s = How long a password copied from the host panel stays on the clipboard before it is cleared.
settings-doc-terminal-underlines = Which underlines the terminal draws: "none", "distinct" (only underlines that differ from links) or "all".
settings-doc-terminal-url_detection = Whether a URL in the output is made clickable.
settings-doc-terminal-palette = The terminal's sixteen ANSI colours, its text, background and cursor; drawn from the window's own theme table.
settings-doc-terminal-foreground = Colour of ordinary text. When empty, the colour of the terminal's palette.
settings-doc-terminal-background = Colour behind the text. When empty, the colour of the terminal's palette.
settings-doc-terminal-cursor_color = Colour of the cursor. When empty, the colour of the terminal's palette.
settings-doc-terminal-selection_color = Background colour of selected text, as #rrggbb; empty uses the theme's colour.
settings-doc-terminal-search_current = Currently found search position.
settings-doc-terminal-search_match = How the other matches of a search are shown.
settings-doc-terminal-dim_bold = How a dimmed bold character is drawn.
settings-doc-terminal-bold_is_bright = SGR 1 on a colour 0-7 uses the bright column of the palette.
settings-doc-terminal-syntax_on_alt_screen = Highlight a full-screen program (vim, htop, less), which draws the alternate screen.
settings-doc-terminal-syntax_overrides_colors = Repaint cells the program coloured itself (ls --color, git diff, grep --color).
settings-doc-terminal-syntax_skip_first_line = Do not highlight the first visible line, so the prompt is not repainted under you.
settings-doc-terminal-syntax = The syntax highlighting definition a terminal uses; "none" turns it off, and a bookmark's own "syntax" overrides this for the session it opens.
settings-doc-terminal-url_underline = Underline the URLs the highlighting finds (the Underline slot; a definition that puts something else in that slot loses that as well).
settings-doc-terminal-url_allow_file = Whether a click on a file: link in the terminal may open that file on this machine; off by default, because remote output can name any local path.
settings-doc-terminal-url_open_modifier = The modifier a URL needs to be opened by a click: "ctrl", or "none" — which means a URL is never opened, because a plain click is a selection.
settings-doc-terminal-sync_output_timeout_ms = How long the terminal holds the frame while a program asks for synchronised output (DEC mode 2026), in milliseconds; 0 means it holds the frame until the program resets the mode.

# ssh
settings-doc-ssh-save_passwords = MAIN switch: asks the first time, not after that.
settings-doc-ssh-offer_save_typed = Offer to save an interactive SSH command typed in a local terminal as a session.
settings-label-ssh-typed_ssh_never_hosts = Never offer for these typed SSH hosts
settings-doc-ssh-typed_ssh_never_hosts = Hosts for which the typed SSH save offer was declined permanently.
settings-doc-ssh-password_policy = The default rule for a typed password on hosts without a choice of their own: "always" saves it, "ask" asks each time, "never" does not save it.
settings-doc-ssh-max_auth_attempts = How many times the authentication is tried before the session is dropped.
settings-doc-ssh-password_cache_idle_s = How long a remembered password stays in this session's memory without being used (0 = for ever).
settings-doc-ssh-connect_timeout_ms = Connection-establishment timeout.
settings-doc-ssh-connection_attempts = How many times a connection is tried before it is reported as failed.
settings-doc-ssh-auto_reconnect = Reconnect a dropped session on its own, keeping its tab open.
settings-doc-ssh-reconnect_base_ms = The first wait before a dropped session is tried again, in milliseconds.
settings-doc-ssh-reconnect_max_ms = The longest wait between two attempts to reconnect, in milliseconds.
settings-doc-ssh-keepalive_interval_secs = How often the session is kept alive, in seconds; 0 turns it off.
settings-doc-ssh-keepalive_retries = How many unanswered keepalives are sent before the session is dropped.
settings-doc-ssh-store_known_hosts = Whether a host key that is not known yet is written to the known-hosts file.
settings-doc-ssh-host_key_changed = What to do when a host's key changed.
settings-doc-ssh-accept_and_log_hosts = The hosts, by exact name, for which accept-and-log is allowed; every other host asks.
settings-doc-ssh-allow_legacy_algorithms_per_host = Whether a host may use SHA-1, set for that host alone.
settings-doc-ssh-legacy_algorithms = Whether the weak legacy algorithms are offered to the server.
settings-doc-ssh-forward_agent = Whether the agent is forwarded to a remote host.
settings-doc-ssh-x11_forwarding = Whether the X11 display is forwarded to the remote host.
settings-doc-ssh-control_master = Reuse one authenticated connection for matching terminal sessions, SFTP, and tunnels in this window.
settings-doc-ssh-sftp_subsystem = Whether the SFTP subsystem is asked for; false falls back to running sftp.
settings-doc-ssh-channel_window_size = The window size the channel asks for, as RFC 4254 says.
settings-doc-ssh-compression = Whether the session is compressed with zlib.
settings-doc-ssh-io_chunk_bytes = How many bytes are read from and written to the socket at a time.
settings-doc-ssh-kbdint-max_exchanges = Hard limit (GHSA-g9g7-5cgw-6v28).
settings-doc-ssh-kbdint-max_prompts = The most question rounds a server may ask during keyboard-interactive login before the attempt is given up.
settings-doc-ssh-kbdint-max_prompt_len = The longest text a keyboard-interactive prompt may carry.
settings-doc-ssh-kbdint-reuse_saved_password = Use the saved password for kbdint.
settings-doc-ssh-kbdint-total_timeout_s = How long a keyboard-interactive exchange may take before the connect gives up.
settings-doc-ssh-jump_max_depth = How many jump hosts a "ProxyJump" chain may have (a deeper chain is refused before the first connect).
settings-doc-ssh-remote_keys_max_accounts = How many accounts of a server the server-keys view lists when you are connected as root (the rest is counted, not shown).
settings-doc-ssh-remote_keys_backups = How many backups of an authorized_keys file Emuterra keeps on the server after an edit (only its own backups are ever removed).
settings-doc-ssh-remote_keys_parallel = How many hosts of a folder the server-keys preview reads at the same time.
settings-doc-ssh-keygen_type = The kind of key a rotation generates.
settings-doc-ssh-key_scope = Whether the hosts directly in one sidebar folder share one key, or each host has its own.

# secrets
settings-doc-secrets-vault-idle_lock_seconds = How many seconds an unlocked vault may sit unused before it locks itself; 0 never locks it.
settings-doc-secrets-vault-remember = Remember the vault master password on this computer, sealed for this user; turning it off forgets it.
settings-doc-secrets-backend = Where the saved passwords go: the OS keyring, the encrypted vault file, or whichever of the two this machine can use.

# tunnels
settings-doc-tunnels-default_bind = Bind address; never 0.0.0.0 by default.
settings-doc-tunnels-max_parallel = How many tunnels at the same time.
settings-doc-tunnels-auto_start_on_session = Tunnels start with the session.
settings-doc-tunnels-reconnect = Whether a dropped tunnel is opened again on its own.
settings-doc-tunnels-reconnect_backoff_ms = Backoff for reopening.
settings-doc-tunnels-reconnect_max_backoff_ms = The longest the reconnect backoff may wait.
settings-doc-tunnels-metrics_window_s = How many seconds of traffic the sparkline holds.
settings-doc-tunnels-expose_bind_warning = Warn on a bind outside 127.0.0.1.
settings-doc-tunnels-socks_auth = How a -D proxy authenticates its clients: none, or a user name and a password.
settings-doc-tunnels-connect_timeout_ms = How long a tunnel's channel may take to open.
settings-doc-tunnels-max_connections_per_tunnel = How many connections one tunnel serves at once.
settings-doc-tunnels-default_remote_bind = Bind address on the server for a -R tunnel; never 0.0.0.0 by default.

# transfer
settings-doc-transfer-profile = Which transfer profile a transfer uses.
settings-doc-transfer-max_files = Hard ceiling of files in flight.
settings-doc-transfer-global_max_files = Hard ceiling of files in flight across all hosts at once.
settings-doc-transfer-parallel_files = How many files the queue transfers at the same time.
settings-doc-transfer-max_chunks_per_file = How many parts of one file are transferred at the same time.
settings-doc-transfer-max_channels = SFTP channels per session.
settings-doc-transfer-pipeline_depth = Requests in flight per channel.
settings-doc-transfer-max_ssh_connections = Extra SSH connections.
settings-doc-transfer-multiconn-server_budget = Extra transports per host.
settings-doc-transfer-chunk_size_kb = Size of each piece a file is split into for transfer, in KiB; larger pieces suit fast links.
settings-doc-transfer-small_file_kb = The size below which a file is transferred as one small job.
settings-doc-transfer-stream_threshold_kb = The size above which a file is streamed instead of being downloaded first.
settings-doc-transfer-max_memory_mb = The most memory the transfers may take, in megabytes.
settings-doc-transfer-max_packet_kb = Largest SFTP packet this client reads.
settings-doc-transfer-request_kb = Largest SFTP request this client sends.
settings-doc-transfer-priority_levels = How many priority levels the transfer queue offers; a higher level is served first.
settings-doc-transfer-rate_limit_bps = The transfer rate limit, in bits per second; 0 means no limit.
settings-doc-transfer-rate_limit_scope = Whether the rate limit is per session or shared by all of them.
settings-doc-transfer-rate_limit_burst_kb = Burst before the limit.
settings-doc-transfer-retry-max_attempts = Per file and per chunk.
settings-doc-transfer-retry-base_delay_ms = The first wait before a failed transfer is tried again, in milliseconds.
settings-doc-transfer-retry-max_delay_ms = The longest wait between two attempts of a failed transfer, in milliseconds.
settings-doc-transfer-retry-jitter = How much the wait between two attempts is randomised.
settings-doc-transfer-verify = How far a transferred file is verified.
settings-doc-transfer-checksum_algo = The checksum algorithm a transfer is verified with ("blake3" or "crc32"); a settings file that still names the removed "xxh3" is read with the default.
settings-doc-transfer-atomic_replace = Upload via .part + rename.
settings-doc-transfer-atomic_replace_space_threshold_mb = Skip atomic above this.
settings-doc-transfer-journal_interval_ms = How often transfer progress is written to disk. Queue changes and final states are written immediately; this interval applies to progress updates.
settings-doc-transfer-journal_path = The journal location; empty = the default journal in the cache folder.
settings-doc-transfer-dir_cache_entries = How many directories the listing cache keeps.
settings-doc-transfer-dir_cache_ttl_ms = How long a directory listing is kept, in milliseconds; 0 means until the server says it changed.
settings-doc-transfer-cache_negative_ttl_ms = Caches "does not exist".
settings-doc-transfer-cache_strict = Whether the client asks the server about a file every time, even when the cache knows it.
settings-doc-transfer-prefetch = Background fetching of metadata.
settings-doc-transfer-prefetch_batch = How many directory entries are read ahead when a folder transfer is planned.
settings-doc-transfer-list_batch_size = How many entries are asked for in one directory listing.
settings-doc-transfer-timeout-idle_ms = How long a transfer may stand still, in milliseconds; 0 means it never times out.
settings-doc-transfer-timeout-stall_ms = Disconnect without progress.
settings-doc-transfer-timeout-connect_ms = Connection-establishment timeout.
settings-doc-transfer-adaptive-enabled = Whether the transfer controller adapts to the measured speed.
settings-doc-transfer-adaptive-min_files = The fewest files the adaptive controller is used for.
settings-doc-transfer-adaptive-step_up = How much the number of parallel streams grows after each healthy interval.
settings-doc-transfer-adaptive-interval_ms = How often the transfer controller looks at the measured speed, in milliseconds.
settings-doc-transfer-adaptive-rtt_window = Window for RTT statistics.
settings-doc-transfer-auto-rtt_threshold_ms = Above this round-trip time a transfer uses several channels.
settings-doc-transfer-auto-multiconn_file_mb = Files bigger than this use extra SSH connections.
settings-doc-transfer-file_list_limit = How many entries one directory listing may show.
settings-doc-transfer-show_throughput = Show the speed in the UI.
settings-doc-transfer-confirm_before_overwrite = Ask before a transfer replaces a file that already exists at the destination.
settings-doc-transfer-max_depth = How many levels a copied tree may be.

# sftp
settings-doc-sftp-hidden_files = List files whose names start with a dot in the file panel.
settings-doc-sftp-double_click_action = What a double click on a remote file does.
settings-doc-sftp-default_sort = The column the remote file list is sorted by.
settings-doc-sftp-view_mode = How the remote file list is drawn.
settings-doc-sftp-local_start_dir = Starting directory on the left.
settings-doc-sftp-remote_start_dir = The directory an SFTP session starts in.
settings-doc-sftp-copy_mode = What happens when the destination file exists. "newer" replaces it only when the source is newer; "resume" continues a shorter destination file (a transfer to or from a server).
settings-doc-sftp-preserve_attributes = Keep permissions and times.
settings-doc-sftp-follow_symlinks = Open the target of a symbolic link instead of the link itself when browsing and transferring.
settings-doc-sftp-show_owner = Whether the owner of a remote file is shown as its id and its name.
settings-doc-sftp-editor = The program that edits a remote file (empty uses the system's own opener).
settings-doc-sftp-edit_poll_ms = How often the edited file is looked at, in milliseconds.
settings-doc-sftp-download_dir = Where a download lands (empty asks).
settings-doc-sftp-mode = How the remote side is reached: SFTP, SCP, or SFTP with an SCP fallback.
settings-doc-sftp-transfer_mode = "binary" copies bytes unchanged; "ascii" converts line endings in transit.
settings-doc-sftp-follow_terminal_cwd = Follow the working directory the terminal reports.
settings-doc-sftp-diff_text_max_kb = The largest file compared as text (the text diff).
settings-doc-sftp-copy_key = The sequence that copies the selection to the other pane.
settings-doc-sftp-move_key = The sequence that moves the selection to the other pane.
settings-doc-sftp-rename_key = The sequence that renames the entry under the cursor.
settings-doc-sftp-new_folder_key = The sequence that makes a new folder.
settings-doc-sftp-delete_key = The sequence that deletes the selection.
settings-doc-sftp-refresh_key = The sequence that asks the server for the listing again.
settings-doc-sftp-hidden_key = The sequence that shows or hides the hidden entries.
settings-doc-sftp-select_all_key = The sequence that selects every row.
settings-doc-sftp-invert_key = The sequence that selects everything that is not selected; it may not be the AI palette's chord, which is global and overlaps this context.
settings-doc-sftp-filter_key = The sequence that filters the list by name.
settings-doc-sftp-path_key = The sequence that edits the full path.
settings-doc-sftp-parent_key = The sequence that goes to the parent directory.
settings-doc-sftp-sync_key = The sequence that syncs the pane with the other one.
settings-doc-sftp-sort_key = The sequence that sorts the listing by the next column and direction.
settings-doc-sftp-copy_selection_key = The sequence that puts the selection's paths on the clipboard.
settings-doc-sftp-paste_key = The sequence that puts the clipboard's paths into the pane.

# parallel
settings-doc-parallel-default_parallel = How many hosts are run on at the same time by default.
settings-doc-parallel-default_timeout_ms = How long a run may take, in milliseconds; 0 means it may run as long as it needs.
settings-doc-parallel-kill_on_failure = In a parallel run, cancel the commands still running on other hosts as soon as one host fails.
settings-doc-parallel-collect_stdout = Whether the output of each host is collected.
settings-doc-parallel-max_hosts = The most hosts one selection may hold.
settings-doc-parallel-confirm_above = A run over this many hosts needs a second Run; 0 = always confirm.
settings-doc-parallel-output_limit_bytes = Output limit per host.

# macro
settings-doc-macro-directory = The directory the macro files live in; empty = <config>/macros.
settings-doc-macro-wait_timeout_ms = How long a wait for a text may last when the step names no timeout.
settings-doc-macro-max_call_depth = How many calls a macro may nest before the playback refuses it.
settings-doc-macro-record_mouse = Record the mouse gestures as well as the keys.

# keyboard
settings-doc-keyboard-broadcast_enter_only = Only Enter goes to every pane.
settings-doc-keyboard-chord_timeout_ms = How long a pending chord prefix waits for the press that completes it.
settings-doc-keyboard-paste_warning_kb = Warning for a large paste.

# images
settings-doc-images-enabled = Whether images the server sends are drawn inline.
settings-doc-images-protocols = The order the image protocols are tried in.
settings-doc-images-max_width_cols = The widest an inline image may be drawn, in columns; 0 means no limit.
settings-doc-images-max_decode_bytes = The largest image that is decoded, in bytes.
settings-doc-images-max_concurrent = How many inline images may be drawn at once.
settings-doc-images-max_memory_mb = The most memory the inline images may take, in megabytes.
settings-doc-images-remote_enabled = Whether the server may send images.
settings-doc-images-placeholder = The text drawn where an image is refused; it is free text — the empty string draws nothing.
settings-doc-images-actions = What a click on an inline image does.

# ai
settings-doc-ai-enabled = Whether the AI assistant is available at all.
settings-doc-ai-palette_key = The sequence that opens the AI palette.
settings-doc-ai-profile = Active profile from the AI's own profile file.
settings-doc-ai-permission = When an agent has to ask. A host that is not open in the window is asked about at every level.
settings-doc-ai-request_timeout_ms = How long one request to the model may take, in milliseconds.
settings-doc-ai-max_retries = How many times a request that failed with 429 or 5xx is repeated.
settings-doc-ai-retry-base_delay_ms = The first wait before a failed request is tried again, in milliseconds.
settings-doc-ai-retry-max_delay_ms = The longest wait between two attempts of a failed request, in milliseconds.
settings-doc-ai-retry-jitter = How much the wait between two attempts is randomised.
settings-doc-ai-redact = Mask keys/passwords before sending.
settings-doc-ai-context_lines_default = How many lines of the terminal are sent with a request.
settings-doc-ai-context_max_bytes = How many bytes of context are sent with a request.
settings-doc-ai-include_scrollback_search = Send a search result to the AI as well.
settings-doc-ai-audit = Whether the assistant's decisions are written to the audit log.
settings-doc-ai-audit_path = The audit log's file; empty = the default audit log in the logs folder.
settings-doc-ai-budget-max_tokens = The most tokens the assistant may use in one session before it stops asking the model.
settings-doc-ai-budget-max_calls_per_session = The most requests the assistant may send to the model in one session.
settings-doc-ai-budget-max_cost_per_session_usd = Cost per session.
settings-doc-ai-mcp-enabled = Whether the MCP server is started with the window.
settings-doc-ai-mcp-transport = How an MCP server is reached: over stdio, or listening on the port the MCP setting names.
settings-doc-ai-mcp-listen = The address the MCP server listens on; only for the listen transport. Empty = no listener.
settings-doc-ai-mcp-allow_remote_cleartext = Acknowledges that a non-loopback MCP bind is plain HTTP (the token and the answers are readable on the network); required in addition to allow_remote.
settings-doc-ai-mcp-allow_remote = Whether the MCP server may bind an address that is not the loopback; such a bind also needs a bearer token.
settings-doc-ai-mcp-deny = The MCP tools that are refused outright.
settings-doc-ai-mcp-rules-deny = Commands the MCP server refuses without asking at every level except the one that ignores this list.
settings-doc-ai-mcp-rules-destructive = Commands that ask when only risky commands ask.
settings-doc-ai-mcp-rules-safe = Commands that run without a question when only risky commands ask.
settings-doc-ai-mcp-host_permission = Per-host or per-folder permission level, as host-or-folder=level entries; the most specific match wins over the general level.
settings-doc-ai-mcp-grants = What an agent may do without asking again, as host=rule entries. The confirmation panel's Always button adds them; remove an entry to be asked again.
settings-doc-ai-mcp-allow_hosts = The hosts the MCP server accepts; empty accepts every host. A session tool checks the host of the session, not a host argument. When the list is not empty, a session whose host cannot be resolved is refused, and a local session is accepted only when the list names local.
settings-doc-ai-mcp-quiet_ms = How long the MCP waits for output to stay quiet before a command in a session is considered finished, in milliseconds.
settings-doc-ai-mcp-run_timeout_ms = How long the MCP waits for a command in a session or for output to arrive, in milliseconds.
settings-doc-ai-mcp-badge_linger_ms = How long the AI agent badge stays on a tab after an MCP call finished, in milliseconds.
settings-doc-ai-image_max_bytes = The size an image file may carry.

# serial
settings-doc-serial-ports = The serial ports to open; empty detects them by itself.
settings-doc-serial-scan_usb = Whether the serial ports are looked for on the USB bus.
settings-doc-serial-baud = The serial port's speed, in bits per second.
settings-doc-serial-parity = Whether the serial port uses odd, even or no parity.
settings-doc-serial-data_bits = Number of data bits in each serial character (usually 8).
settings-doc-serial-stop_bits = Number of stop bits that end each serial character (usually 1).
settings-doc-serial-flow_control = The serial port's flow control.
settings-doc-serial-echo = Show typed characters locally, for devices that do not echo them back.
settings-doc-serial-line_mode = How typed input is sent: "auto" decides by the device, "raw" sends each key, "line" sends a line on Enter.
settings-doc-serial-log_enabled = Whether the serial session is written to a log file.
settings-doc-serial-log_path = Empty = <config>/serial-<port>.log.
settings-doc-serial-log_format = "raw" logs the bytes as they arrive; "timestamped" puts the time in front of every line.
settings-doc-serial-auto_reconnect = Open the port again by itself after the device disconnects and returns.
settings-doc-serial-reconnect_delay_ms = How long the window waits before it opens the port again, in milliseconds.

# update
settings-doc-update-url = The base URL of the update server; empty means no check and no request.
settings-doc-update-channel = Which versions the program looks for: finished ones, or also beta versions.
settings-doc-update-check = Whether the program checks for a new version on its own; a check you ask for is never blocked by it.
settings-doc-update-check_interval_h = The hours between two checks.
settings-doc-update-keep_previous = Whether the replaced version is kept, so that a version that never starts can be rolled back.

# telemetry
settings-doc-telemetry-enabled = Nothing is sent; the About panel states the position.
settings-doc-telemetry-crash_reports = The crash reporter: write the crash file locally and send nothing, or show every report before anything would leave the machine.

# cli
settings-doc-cli-ssh_default = What "emt ssh" opens: the CLI itself, the window, or by asking.
settings-doc-cli-ssh_compat = Which flags "emt ssh" passes on, as the OpenSSH client does.
settings-doc-cli-ipc_timeout_ms = How long a CLI call waits for the window's answer, in milliseconds.
settings-doc-cli-ipc_retries = How many times an IPC call is repeated before it is refused.
settings-doc-cli-ipc_max_message_bytes = The largest IPC frame that is read or written.
settings-doc-cli-ipc_path = Where the IPC endpoint is; empty means the default.
settings-doc-cli-ipc_dedup_entries = How many IPC answers are kept for a retry.
settings-doc-cli-io_chunk_bytes = How many bytes the CLI reads and writes at a time.
settings-doc-cli-resize_poll_ms = How often the terminal's size is polled on Windows.
settings-doc-cli-pager = Whether long output goes through a pager.
settings-doc-cli-pager_threshold_lines = Above this it paginates.
settings-doc-cli-exit_codes = Which set of exit codes the CLI returns.
settings-doc-cli-history_limit = How many lines of history the CLI reads.
settings-doc-cli-completions = Whether the shell completions are generated.
settings-doc-cli-open_spawns = Whether "emt open" starts a window when none runs.

# log
settings-doc-log-level = The lowest level written to the log file.
settings-doc-log-file = Whether the log is written to a file.
settings-doc-log-max_files = How many log files are kept before the oldest is removed.
settings-doc-log-max_size_mb = How large the log file may grow, in megabytes, before it is rotated.
settings-doc-log-redact_secrets = Released versions always redact secrets.
settings-doc-log-profile_events = Whether the log records the latency and the throughput of every transfer.
settings-doc-log-max_binary_mb = The largest the command line's own binary may be, in megabytes.

# Keybindings dialog: the human name of each action (the id stays in keybinds.toml).
keybind-label-quit = Quit
keybind-label-close-tab = Close tab
keybind-label-split-vertical = Split vertically
keybind-label-split-horizontal = Split horizontally
keybind-label-session-browser = Session browser
keybind-label-sidebar-toggle = Show or hide the sidebar
keybind-label-search = Search the terminal
keybind-label-broadcast = Broadcast input to all panes
keybind-label-parallel = Run on many hosts
keybind-label-tunnels = Tunnels
keybind-label-command-palette = Command palette
keybind-label-new-tab = New tab
keybind-label-next-tab = Next tab
keybind-label-prev-tab = Previous tab
keybind-label-next-pane = Next pane
keybind-label-prev-pane = Previous pane
keybind-label-swap-pane-next = Swap pane with the next
keybind-label-swap-pane-prev = Swap pane with the previous
keybind-label-new-window = New window
keybind-label-detach-pane = Detach pane
keybind-label-paste = Paste
keybind-label-copy = Copy
keybind-label-copy-mode = Copy mode
keybind-label-select-all = Select all
keybind-label-select-to-line-start = Select to line start
keybind-label-select-to-line-end = Select to line end
keybind-label-clear-scrollback = Clear scrollback
keybind-label-prev-prompt = Previous prompt
keybind-label-next-prompt = Next prompt
keybind-label-rerun = Re-run the last command
keybind-label-mark-prompt = Mark prompt
keybind-label-reload-ssh-config = Reload ssh config
keybind-label-quick-connect = Quick connect
keybind-label-zoom-in = Zoom in
keybind-label-zoom-out = Zoom out
keybind-label-zoom-reset = Reset zoom
keybind-label-overlay = Performance overlay
keybind-label-help = Help
keybind-label-files-copy = Files: copy
keybind-label-files-move = Files: move
keybind-label-files-rename = Files: rename
keybind-label-files-new-folder = Files: new folder
keybind-label-files-delete = Files: delete
keybind-label-files-refresh = Files: refresh
keybind-label-files-hidden = Files: show hidden files
keybind-label-files-select-all = Files: select all
keybind-label-files-invert = Files: invert selection
keybind-label-files-filter = Files: filter
keybind-label-files-path = Files: go to path
keybind-label-files-parent = Files: parent folder
keybind-label-files-sync = Files: synchronise
keybind-label-files-sort = Files: sort
keybind-label-files-copy-selection = Files: copy the selection
keybind-label-files-paste = Files: paste
keybind-label-ai-palette = AI palette
keybind-label-open-menu-bar = Open the menu bar
keybind-label-focus-region = Focus the next region
keybind-label-focus-region-back = Focus the previous region

# The crash-report panel: the report is shown, nothing is sent. The title names the
# goal and its subject; `crash.heading` is the body's own first line and says what
# happened, which the title bar does not.
crash.title = Review the crash report
crash.heading = The last run crashed.
crash.intro = This report stays on this computer. Nothing is sent; Save as draft writes a text you can paste into an issue.
crash.folder = Open folder
crash.draft = Save as draft…
crash.dismiss = Dismiss
crash.copied = The crash report was copied.
crash.draft-saved = Draft saved: { $path }
crash.draft-failed = The draft could not be saved: { $why }

# The readers of `ui.type_scale` and `ui.font_weights`: what the status strip says when
# a value could not be used as written.
ui.type-scale-invalid = ui.type_scale = { $value } needs three increasing sizes between { $min } and { $max } pt; using { $used }
ui.font-weights-snapped = ui.font_weights = { $value }: only weights 400 and 600 are bundled; using { $used }

# User themes (`themes.toml`): why a theme was not applied. The window stays on the
# previous theme and the strip says which pair or key was wrong.
themes.malformed = themes.toml could not be read ({ $why }); only the built-in themes are available
themes.not-a-table = themes.toml: "{ $theme }" must be a [{ $theme }] section of role = "#rrggbb" lines; the theme was not applied
themes.unknown-role = themes.toml: theme "{ $theme }" has "{ $key }", which is not a role name; the theme was not applied
themes.bad-value = themes.toml: theme "{ $theme }": "{ $key }" = { $value } is not a valid value (colours are #rrggbb, scrim-alpha is 0 to 255); the theme was not applied
themes.contrast = themes.toml: theme "{ $theme }" was not applied: { $fg } on { $bg } is { $got }:1 and needs { $need }:1

# The words a setting's **choices** are shown as in the Settings page.
settings-value-word-auto = Automatic
settings-value-word-on = On
settings-value-word-off = Off
settings-value-word-none = None
settings-value-word-always = Always
settings-value-word-never = Never
settings-value-word-ask = Ask
settings-value-word-yes = Yes
settings-value-word-no = No
settings-value-word-x11 = X11
settings-value-word-wayland = Wayland
settings-value-word-gpu = GPU
settings-value-word-cpu = CPU
settings-value-word-comfortable = Comfortable
settings-value-word-compact = Compact
settings-value-word-dense = Dense
settings-value-word-shift = Shift
settings-value-word-alt = Alt
settings-value-word-ctrl = Ctrl
settings-value-word-visual = Visual
settings-value-word-sound = Sound
settings-value-word-both = Both
settings-value-word-stream = Stream
settings-value-word-block = Block
settings-value-word-bar = Bar
settings-value-word-underline = Underline
settings-value-word-hollow = Hollow
settings-value-word-paste = Paste
settings-value-word-menu = Context menu
settings-value-word-copy = Copy
settings-value-word-distinct = Distinct
settings-value-word-all = All
settings-value-word-group = Folder
settings-value-word-host = Host
settings-value-word-keyring = System keyring
settings-value-word-vault = Vault file
settings-value-word-password = Password
settings-value-word-session = Per session
settings-value-word-global = Global
settings-value-word-custom = Custom
settings-value-ssh-host_key_changed-accept-and-log = Accept and log
settings-value-word-length = Length
settings-value-word-remote-hash = Remote hash
settings-value-word-local = Local
settings-value-word-full = Full
settings-value-word-preview = Preview
settings-value-word-download = Download
settings-value-word-name = Name
settings-value-word-size = Size
settings-value-word-date = Date
settings-value-word-type = Type
settings-value-word-details = Details
settings-value-word-list = List
settings-value-word-large-icons = Large icons
settings-value-word-cwd = Current folder
settings-value-word-home = Home folder
settings-value-word-prompt = Ask each time
settings-value-word-overwrite = Overwrite
settings-value-word-skip = Skip
settings-value-word-rename = Rename
settings-value-word-binary = Binary
settings-value-word-ascii = Text (ASCII)
settings-value-word-legacy = Legacy
settings-value-word-kitty = Kitty protocol
settings-value-word-click = On click
settings-value-word-default = Default
settings-value-word-vision = Vision
settings-value-word-auto-safe = Advanced: ask except for reading
settings-value-word-auto-nondestructive = Ask only for risky commands
settings-value-word-auto-all = Do not ask; refuse denied commands
settings-value-word-auto-all-destructive = Advanced: do not ask, ignore the denied list
settings-value-ai-permission-ask = Ask for everything
settings-value-ai-permission-auto = Advanced: ask only for commands
settings-value-word-even = Even
settings-value-word-odd = Odd
settings-value-word-raw = Raw
settings-value-word-line = Line
settings-value-word-timestamped = Timestamped
settings-value-word-stable = Stable
settings-value-word-beta = Beta
settings-value-word-headless = Without a window
settings-value-word-gui = Window
settings-value-word-standard = Standard
settings-value-word-switch = Switch screens
settings-value-word-separate = Keep separate
settings-value-word-query = Answer queries
settings-value-word-set = Allow changes
settings-value-word-browser = Session browser
settings-value-word-last = Last used tab
settings-value-word-empty = Empty window
settings-value-word-reuse = Reuse the running window
settings-value-word-spawn = Open a new window
settings-value-word-error = Refuse with an error
settings-value-word-placeholder = Wait for Enter
settings-value-word-connect = Connect at once
settings-value-word-fuzzy = Fuzzy
settings-value-word-substring = Substring
settings-value-word-bookmarks = Bookmarks only
settings-value-word-bookmarks_config = Bookmarks and ssh config
settings-value-word-en = English
settings-value-word-sr-latn = Serbian (Latin)
settings-value-word-unix-shell = Unix shell
settings-value-word-cisco = Cisco
settings-value-word-perl = Perl
settings-value-word-sql = SQL
settings-value-word-listen = Listen on a port
settings-value-word-classic-dark = Classic dark
settings-value-terminal-syntax-standard = Standard
settings-value-terminal-syntax-none = No highlighting
settings-value-ssh-legacy_algorithms-always = Always allow
settings-value-ssh-password_policy-always = Always save
settings-value-ssh-password_policy-ask = Ask each time
settings-value-ssh-password_policy-never = Never save
settings-value-ai-profile-local = Local model
settings-value-transfer-verify-local = Local hash
settings-value-transfer-verify-off = Off
settings-value-update-channel-stable = Stable
settings-value-terminal-shell_integration-auto = Automatic
settings-value-ui-language-auto = Follow the system
settings-value-ui-sidebar_source-bookmarks = Bookmarks only
settings-value-ui-sidebar_sort-manual = Manual order
settings-value-ui-sidebar_sort-name = Name A–Z
settings-value-ui-sidebar_sort-name-desc = Name Z–A
settings-value-ui-sidebar_sort-host = Host

# The **choices** of the settings the Settings page draws as a select, one row
# each.
#
# The lookup chain is `settings-value-<key>-<value>` first and the shared
# `settings-value-word-<value>` second, and **every id it asks for is recorded**
# when no catalogue has it — so a missing *first* row makes the window say on
# its status strip that the catalogue is missing a key, even though the second
# row answered it. The rows below are the ones the page asks for: with them
# the chain never asks for an id that no catalogue has, and the strip stays
# quiet.
settings-value-ai-palette_key-ctrl_alt_i = Ctrl+Alt+I
settings-value-ai-palette_key-ctrl_shift_i = Ctrl+Shift+I
settings-value-general-restore_connect-connect = Connect at once
settings-value-general-restore_connect-placeholder = Wait for Enter
settings-value-general-single_instance-error = Refuse with an error
settings-value-general-single_instance-reuse = Reuse the running window
settings-value-general-single_instance-spawn = Open a new window
settings-value-general-start_tab-browser = Session browser
settings-value-general-start_tab-empty = Empty window
settings-value-general-start_tab-last = Last used tab
settings-value-keyboard-key_protocol-auto = Automatic
settings-value-keyboard-key_protocol-kitty = Kitty protocol
settings-value-keyboard-key_protocol-legacy = Legacy
settings-value-log-level-debug = Debug
settings-value-log-level-error = Error
settings-value-log-level-info = Information
settings-value-log-level-trace = Trace
settings-value-log-level-warn = Warning
settings-value-secrets-backend-auto = Automatic
settings-value-secrets-backend-keyring = System keyring
settings-value-secrets-backend-vault = Vault file
settings-value-ssh-forward_agent-ask = Ask each time
settings-value-ssh-forward_agent-no = Never
settings-value-ssh-forward_agent-yes = Always
settings-value-ssh-host_key_changed-ask = Ask each time
settings-value-ssh-key_scope-group = Folder
settings-value-ssh-key_scope-host = Host
settings-value-ssh-keygen_type-ecdsa-p256 = ecdsa-p256
settings-value-ssh-keygen_type-ed25519 = ed25519
settings-value-ssh-keygen_type-rsa-4096 = rsa-4096
settings-value-ssh-legacy_algorithms-auto = Ask each time
settings-value-ssh-legacy_algorithms-off = Never
settings-value-telemetry-crash_reports-ask = Ask each time
settings-value-telemetry-crash_reports-off = Off
settings-value-terminal-alt_screen_mode-separate = Keep separate
settings-value-terminal-alt_screen_mode-switch = Switch screens
settings-value-terminal-bell-both = Both
settings-value-terminal-bell-off = Off
settings-value-terminal-bell-sound = Sound
settings-value-terminal-bell-visual = Visual
settings-value-terminal-cursor_style-bar = Bar
settings-value-terminal-cursor_style-block = Block
settings-value-terminal-cursor_style-hollow = Hollow
settings-value-terminal-cursor_style-underline = Underline
settings-value-terminal-osc_colors-off = Off
settings-value-terminal-osc_colors-query = Answer queries
settings-value-terminal-osc_colors-set = Allow changes
settings-value-terminal-palette-classic-dark = Classic dark
settings-value-terminal-scrollbar-always = Always
settings-value-terminal-scrollbar-auto = Automatic
settings-value-terminal-scrollbar-never = Never
settings-value-terminal-syntax-cisco = Cisco
settings-value-terminal-syntax-custom-1 = Custom 1
settings-value-terminal-syntax-custom-2 = Custom 2
settings-value-terminal-syntax-custom-3 = Custom 3
settings-value-terminal-syntax-custom-4 = Custom 4
settings-value-terminal-syntax-custom-5 = Custom 5
settings-value-terminal-syntax-custom-6 = Custom 6
settings-value-terminal-syntax-custom-7 = Custom 7
settings-value-terminal-syntax-custom-8 = Custom 8
settings-value-terminal-syntax-perl = Perl
settings-value-terminal-syntax-sql = SQL
settings-value-terminal-syntax-unix-shell = Unix shell
settings-value-terminal-underlines-all = All
settings-value-terminal-underlines-distinct = Distinct
settings-value-terminal-underlines-none = None
settings-value-ui-dark_title_bar-auto = Automatic
settings-value-ui-dark_title_bar-off = Off
settings-value-ui-dark_title_bar-on = On
settings-value-ui-density-comfortable = Comfortable
settings-value-ui-density-compact = Compact
settings-value-ui-density-dense = Dense
settings-value-ui-language-en = English
settings-value-ui-language-sr-latn = Serbian (Latin)
settings-value-ui-screen_reader-auto = Automatic
settings-value-ui-screen_reader-off = Off
settings-value-ui-screen_reader-on = On
settings-value-ui-sidebar_source-bookmarks_config = Bookmarks and ssh config
settings-value-ui-theme-dracula = Dracula
settings-value-ui-theme-emuterra-classic = Emuterra Classic
settings-value-ui-theme-emuterra-dark = Emuterra Dark
settings-value-ui-theme-emuterra-light = Emuterra Light
settings-value-ui-theme-one-dark = One Dark
settings-value-ui-theme-solarized = Solarized
settings-value-update-channel-beta = Beta
status.settings-ok-stays = The page stays open: a value was refused, see the red sentence under it
status.edit-copies-left = Copies of edited files are still here ({ $count }): { $path } Nothing was deleted.
status.settings-unusable = { $path } cannot be used: { $why } — the built-in defaults are in use. Saving from Settings keeps a copy of the file as settings.toml.broken-<time> first.
status.config-set-aside = { $file } is damaged ({ $why }) — it was set aside as { $aside } and the defaults are in use.
status.config-unreadable = A config file cannot be read: { $why }
empty-states.bookmarks-damaged = { $file } cannot be read: { $why }. Newest good backup: { $backup }.
empty-states.bookmarks-damaged-no-backup = { $file } cannot be read: { $why }. There is no backup that can be read.
empty-states.action.restore-bookmarks = Restore from backup
status.bookmarks-restored = Bookmarks restored from { $from } — the damaged file is kept as { $kept }.
status.bookmarks-not-restored = The bookmarks were not restored: { $why }
status.settings-write-failed = Cannot save settings: { $dir } is not writable
status.settings-broken-kept = The settings file was damaged — a copy is kept as { $kept }.
popup-help-toggle = Show or hide help
popup.steps-disclosure = What happens, step by step
status.no-closed-tab = There is no closed tab to reopen.
status.no-tabs-to-close = There are no tabs to close.
status.closed-tab-unavailable = This tab could not be restored.

# **clap's own words**.
#
# clap writes the headings of the help and the sentences of a usage fault in
# English and offers no way to change them, so the text is translated after
# clap wrote it. Every row here is one of clap's words; the English row is
# the word clap uses.
clap.usage = Usage:
clap.options = Options:
clap.commands = Commands:
clap.arguments = Arguments:
clap.error = error:
clap.try-help = For more information, try '
clap.tip = tip:
clap.similar-subcommand = a similar subcommand exists: '
clap.similar-subcommands = some similar subcommands exist: '
clap.similar-argument = a similar argument exists: '
clap.similar-arguments = some similar arguments exist: '
clap.similar-value = a similar value exists: '
clap.similar-values = some similar values exist: '
clap.possible-values = possible values:
clap.subcommands = subcommands:
clap.required-arguments = the following required arguments were not provided:
clap.unrecognized-subcommand = unrecognized subcommand '
clap.unexpected-argument = unexpected argument '
clap.found = ' found
clap.invalid-value = invalid value '
clap.for = ' for '
clap.value-required = a value is required for '
clap.none-supplied = ' but none was supplied
clap.the-argument = the argument '
clap.cannot-be-used-with = ' cannot be used with
clap.cannot-be-used-twice = ' cannot be used multiple times
clap.the-subcommand = the subcommand '
clap.requires-subcommand = requires a subcommand but one was not provided
clap.equal-sign = equal sign is needed when assigning values to '
clap.unexpected-value = unexpected value '
clap.no-more-expected = found; no more were expected
clap.values-required-by = values required by
clap.values-required-for = values required for
clap.was-provided = was provided
clap.were-provided = were provided
clap.one-or-more = one or more of the other specified arguments

# The **command line's own sentences** — the answers a command prints.
#
# One key per sentence: `cmd.<area>.<what the sentence says>`. The English
# row is the text the command prints today, so the English output does not
# change; the Serbian row says it in Serbian.
cmd.bookmark.needs-name = a bookmark needs a name (it cannot be empty or blank)
cmd.bookmark.exists = bookmark `{ $file }` already exists in { $where }
cmd.bookmark.never-overwrites = `bookmark add` never overwrites — remove it first:
cmd.bookmark.remove-first = emt bookmark rm { $name }
cmd.bookmark.bad-tag = tags must be 1–32 ASCII letters, digits, `.`, `_` or `-`
cmd.bookmark.saved = bookmark `{ $name }` saved to { $where }
cmd.bookmark.not-found = no bookmark named `{ $name }`
cmd.bookmark.list-hint = list bookmarks: emt bookmark ls
cmd.bookmark.list-all-hint = list all bookmarks: emt bookmark ls
cmd.bookmark.add-hint = add one: emt bookmark add --help
cmd.bookmark.restore-hint = restore the newest good backup: emt bookmark restore
cmd.bookmark.removed = bookmark `{ $name }` removed from { $where }
cmd.bookmark.moved-out = bookmark `{ $name }` moved out of its folder
cmd.bookmark.moved-to = bookmark `{ $name }` moved to `{ $folder }`
cmd.bookmark.moved-beside = bookmark `{ $name }` moved next to `{ $other }`
cmd.bookmark.not-moved = nothing changed: `{ $name }` is already there
cmd.bookmark.renamed = bookmark `{ $from }` renamed to `{ $to }`
cmd.bookmark.nothing-changed = nothing changed: `{ $from }` is already named `{ $to }`
cmd.bookmark.copied = bookmark `{ $name }` copied as `{ $to }`
cmd.bookmark.nothing-to-change = nothing to change — name at least one field
cmd.bookmark.edit-hint = emt bookmark edit { $name } --group --port --user --note --hostname
cmd.bookmark.bad-port = a port of 0 is not a port
cmd.bookmark.bad-identity-file = the key file path is empty
cmd.bookmark.identity-private-used = Using the private key { $name }; the .pub file is the public half.
cmd.bookmark.identity-is-public = This is a public key (.pub). Choose the private key file (same name without .pub).
cmd.bookmark.changed = bookmark `{ $name }` changed in { $where }
cmd.bookmark.restored = { $what } restored from { $where }
cmd.bookmark.replaced-kept = the file it replaced is kept as { $where }
cmd.bookmark.none = No bookmarks in { $where }
cmd.bookmark.count.one = { $count } bookmark from { $where }
cmd.bookmark.count.few = { $count } bookmarks from { $where }
cmd.bookmark.count.many = { $count } bookmarks from { $where }
cmd.completions.off = the shell completions are turned off in the settings
cmd.completions.turn-on = `cli.completions` is false — turn them on with:
cmd.completions.turn-on-how = emt config set cli.completions true
cmd.config.unknown-setting = unknown setting `{ $key }`
cmd.config.list-hint = list all settings: emt config list
cmd.config.no-path = cannot determine settings path
cmd.config.out-of-range = `{ $key }` = { $value } is out of range (allowed: { $range }) — nothing was written
cmd.config.unknown-section = unknown settings section `{ $name }`
cmd.config.sections-are = the sections are: { $sections }
cmd.config.warning = warning: { $warning }
cmd.config.profile-value = (profile { $name }: this value is the profile's)
cmd.docs.no-such-topic = error: no such topic: { $topic }
cmd.docs.list-hint = run `emt docs` for the list
cmd.docs.closest = closest: { $names }
cmd.history.empty = the history is empty
cmd.history.cannot-read = the history could not be read: { $why }
cmd.folder.exists = folder `{ $name }` already exists
cmd.folder.not-found = no such folder `{ $name }`
cmd.folder.list-hint = list them: emt folder ls
cmd.folder.create-hint = create one: emt folder add --help
cmd.folder.renamed = folder `{ $from }` renamed to `{ $to }`
cmd.folder.moved = folder `{ $name }` moved into `{ $to }`
cmd.folder.not-moved = nothing changed: folder `{ $name }` is already there
cmd.folder.removed = folder `{ $name }` removed from { $where }
cmd.folder.created = folder `{ $name }` created
cmd.folder.none = No folders in { $where }
cmd.folder.count.one = { $count } folder in { $where }
cmd.folder.count.few = { $count } folders in { $where }
cmd.folder.count.many = { $count } folders in { $where }
cmd.hosts.none = No hosts found in { $where }
cmd.hosts.not-readable = check that the file exists and is readable
cmd.hosts.count.one = { $count } host from { $where } ({ $files } { $file })
cmd.hosts.count.few = { $count } hosts from { $where } ({ $files } { $file })
cmd.hosts.count.many = { $count } hosts from { $where } ({ $files } { $file })
cmd.import.name-them = name the hosts to import — list them with: emt hosts
cmd.import.no-host = no host named `{ $alias }` in the ssh config
cmd.import.list-hosts = list available hosts: emt hosts
cmd.import.nothing-to-import = nothing to import: { $what } already in { $where }
cmd.import.not-a-program = `{ $name }` is not a program to import from — the ones that are: { $names }
cmd.import.already = (already imported)
cmd.import.imported.one = imported { $count } host into { $where }
cmd.import.imported.few = imported { $count } hosts into { $where }
cmd.import.imported.many = imported { $count } hosts into { $where }
cmd.import.no-host-in-file = no host named `{ $alias }` in the { $source } file
cmd.import.list-found = list the hosts that were found: emt import --from { $source } …
cmd.import.found.one = { $count } host found in { $where }
cmd.import.found.few = { $count } hosts found in { $where }
cmd.import.found.many = { $count } hosts found in { $where }
cmd.import.note = note: { $note }
cmd.import.skipped = skipped { $name }: { $why }
cmd.import.dry-run = dry run: nothing was written
cmd.import.needs-path = the Emuterra import needs the path of the .emtexport file
cmd.import.failed = { $what }: { $why }
cmd.import.imported-more.one = imported { $hosts } host and { $folders } { $folder } into { $where }
cmd.import.imported-more.few = imported { $hosts } hosts and { $folders } { $folder } into { $where }
cmd.import.imported-more.many = imported { $hosts } hosts and { $folders } { $folder } into { $where }
cmd.import.already-imported = already imported: { $names }
cmd.import.saved.one = { $count } password saved
cmd.import.saved.few = { $count } passwords saved
cmd.import.saved.many = { $count } passwords saved
cmd.macro.steps = { $name } — { $count } steps
cmd.macro.removed = removed { $name } ({ $total } left)
cmd.macro.imported = imported { $name } into { $where }
cmd.macro.imported-replacing = imported { $name } into { $where }, replacing the macro that was there
cmd.macro.exported = exported { $name } ({ $count } steps) to { $where }
cmd.macro.is-fine = { $name } is fine — { $count } steps{ $calls }
cmd.mcp.no-streams = the MCP server could not use its standard streams: { $why }
cmd.mcp.needs-transport = the MCP command needs a transport: `--stdio` for the server, `--url URL` for the client
cmd.mcp.no-token = the bearer token could not be read; the client goes on without one: { $why }
cmd.mcp.bad-params = the parameters are not JSON: { $why }
cmd.serial.port-taken = { $why } — `{ $target }` is taken as a port
cmd.serial.detach-hint = press Enter, then `~.` to detach
cmd.serial.no-raw = the terminal cannot be put into raw mode: { $why }
cmd.serial.cannot-read = cannot read { $what }: { $why }
cmd.serial.not-reached = the bytes did not reach { $name }: { $why }
cmd.serial.written = { $count } bytes written to { $name }
cmd.serial.opened = { $name } { $what }
cmd.serial.opened-with-profile = { $name } { $what } (profile { $profile })
cmd.serial.no-log = the log was not opened: { $why }
cmd.serial.log-stopped = the log stopped: { $why }
cmd.show.note = note: { $note }
cmd.show.legacy = ⚠ legacy algorithms requested by this host (SHA-1 / 3des)
cmd.show.weak = { $label }: { $names }
cmd.ssh.record-needs-file = --record needs a file name
cmd.ssh.identity-not-remembered = The key that logged in could not be saved in the bookmark: { $error }
cmd.ssh.short-flags-off = -{ $flags }: the short flags are off: `cli.ssh_compat` is false
cmd.ssh.record-failed = the record file { $file } could not be written: { $why }
cmd.ssh.forwards-stopped = the forwards are stopped
cmd.syntax.exported = exported { $name } ({ $what }) to { $where }
cmd.syntax.imported = imported { $name } into { $where } ({ $what })
cmd.syntax.imported-replacing = imported { $name } into { $where } ({ $what }), replacing the definition that was there
cmd.tunnel.stopped = the tunnel `{ $name }` is stopped
cmd.tunnel.up = the tunnel `{ $name }` is up — { $host }:{ $port }
cmd.tunnel.none = there are no tunnels
cmd.validate.two-configs = two different config files given: `{ $one }` as argument and `{ $two }` via --ssh-config
cmd.validate.only-one = pass only one of them
cmd.validate.no-config = no ssh config at { $where } — nothing to validate
cmd.validate.missing = { $what } does not exist
cmd.validate.create-it = create it, or point --ssh-config at an existing file
cmd.validate.problems = { $what } — { $count } { $problem } in { $files } { $file }
cmd.validate.clean = { $what } — { $files } { $file }, { $hosts } { $host }, no problems
cmd.main.no-json-form = `{ $name }` has no JSON form; --json is ignored
cmd.main.profile = profile: { $profile }
cmd.main.settings = settings: { $file }
cmd.main.crash-reporter = the crash reporter could not be installed: { $why }
cmd.main.one-display = one display at a time: --stream, --unified or --csv
cmd.lib.note = note: { $what }
cmd.passphrase.ask = Passphrase for { $what } ({ $where }):
cmd.passphrase.empty = the passphrase may not be empty
cmd.did-you-mean = did you mean: { $names }
cmd.table.name = NAME
cmd.table.hostname = HOSTNAME
cmd.table.port = PORT
cmd.table.user = USER
cmd.table.group = GROUP
cmd.table.alias = ALIAS
cmd.table.source = SOURCE
cmd.table.origin = ORIGIN
cmd.table.key = KEY
cmd.table.kind = KIND
cmd.table.definition = DEFINITION
cmd.config.value-with-profile = { $key } = { $value }  (profile: { $profile })
cmd.config.set-under-profile = `config set` writes the base value; edit `[profiles.{ $name }]` or drop `--profile`
settings.applies-restart = Applies after restart.
settings.applies-new-session = Applies to new sessions; open sessions keep their values.
cmd.import.needs-source-file = the { $source } import needs the path of the file to read
cmd.import.nothing-imported = nothing was imported — name the hosts to import, or give --all to import all { $count }
cmd.import.no-trust = this build of Emuterra cannot read an Emuterra export
cmd.import.no-trust-feature = this installation does not include it
cmd.import.no-trust-build = install the full release of Emuterra
cmd.macro.calls = , calls { $names }
cmd.show.not-supported = { $what } — not supported by this build
cmd.show.syntax-label = syntax
cmd.show.syntax-row = { $syntax }  ({ $source })
cmd.show.syntax-unknown = note: `{ $name }` is not a definition this build has; the terminal falls back to the default
cmd.show.kex = kex
cmd.show.host-keys = host keys
cmd.show.ciphers = ciphers
cmd.show.macs = macs
cmd.transfer.no-settings-path = cannot determine the settings path; pass --config with the path to settings.toml
cmd.transfer.not-a-level = `{ $name }` is not a verification level
cmd.transfer.levels-are = the levels are: { $levels }
cmd.transfer.parallel-zero = `--parallel 0` would move nothing at all
cmd.transfer.parallel-zero-how = the number is at least 1
cmd.transfer.need-destination = a file or a folder and a destination are needed
cmd.transfer.put-how = emt put LOCAL... HOST:REMOTE
cmd.transfer.get-how = emt get HOST:REMOTE... LOCAL
cmd.transfer.not-a-destination = `{ $name }` is not a destination
cmd.transfer.destination-how = the destination is HOST:REMOTE — for example web-1:/srv/logs
cmd.transfer.local-unreadable = { $what } could not be read: { $why }
cmd.transfer.remote-is-file = { $what } is a file, and { $count } things were given
cmd.transfer.remote-is-file-how = name a directory, or upload them one at a time
cmd.transfer.local-not-a-directory = { $what } is not a directory
cmd.transfer.local-not-a-directory-how = the files are downloaded into a directory
cmd.transfer.not-a-remote-file = `{ $name }` is not a remote file
cmd.transfer.remote-file-how = the remote file is HOST:REMOTE — for example web-1:/srv/logs/app.log
cmd.transfer.different-hosts = the files are on different hosts
cmd.transfer.different-hosts-how = one command moves the files of one host; run it once per host
cmd.transfer.server-read-failed = { $what } could not be read on the server: { $why }
cmd.transfer.no-sftp = the SFTP side was not opened
cmd.transfer.no-host = there is no host named { $name }
cmd.transfer.no-host-how = the hosts are the ones in { $where }
cmd.transfer.journal-note = note: the journal { $what }: { $why }
cmd.transfer.journal-unreadable = the journal { $what } could not be read: { $why }
cmd.tunnel.field.name = name
cmd.tunnel.field.kind = kind
cmd.tunnel.field.host = host
cmd.tunnel.field.bind = bind
cmd.tunnel.field.port = port
cmd.tunnel.field.target = target
cmd.tunnel.field.source = source
cmd.tunnel.field.state = state
cmd.history.trim-failed = emuterra: warning: cannot trim the history: { $error }
cmd.transfer.interrupted = interrupted — run the same command again or `emt transfer resume` to continue
cmd.tunnel.stop-needs-window = `tunnel stop` needs the running window
cmd.tunnel.stop-needs-window-how = run `emt tunnel stop NAME --window`; a foreground tunnel stops with Ctrl-C
cmd.tunnel.unknown-host = warning: `{ $host }` is not a host in the ssh config or a bookmark — the tunnel is stored, but `tunnel start` will fail until the host exists
cmd.kbdint.pipe-refusal = the answer is read from the terminal, and this is not one
cmd.passphrase.pipe-refusal = the passphrase is read from the terminal, and this is not one
cmd.pipe.secret-how = a secret on a pipe is in whatever produced the pipe; if that is what you want, say --stdin
clap.help-more = Print help (see more with '
clap.help-summary = Print help (see a summary with '
clap.help-short = Print help
clap.help-subcommand = Print this message or the help of the given subcommands
clap.help-subcommand-flag = Print help for the subcommands
clap.version = Print version
clap.env = [env:
clap.default = [default:
cmd.noun.folder.one = folder
cmd.noun.folder.few = folders
cmd.noun.folder.many = folders
cmd.noun.file.one = file
cmd.noun.file.few = files
cmd.noun.file.many = files
cmd.noun.problem.one = problem
cmd.noun.problem.few = problems
cmd.noun.problem.many = problems
cmd.noun.host.one = host
cmd.noun.host.few = hosts
cmd.noun.host.many = hosts
cmd.transfer.moved = { $what } — { $count } { $file } moved
cmd.transfer.moved-some = { $what } — { $done } of { $count } { $file } moved
cmd.known-hosts.not-built = this build of Emuterra has no `known-hosts` command
cmd.known-hosts.not-built-feature = this installation does not include it
cmd.known-hosts.not-built-build = install the full release of Emuterra
cmd.known-hosts.none = No host keys in { $where }
cmd.known-hosts.add-hint = add one: emt known-hosts add --help
cmd.known-hosts.count.one = { $count } entry in { $files } { $file }
cmd.known-hosts.count.few = { $count } entries in { $files } { $file }
cmd.known-hosts.count.many = { $count } entries in { $files } { $file }
cmd.known-hosts.no-key = no host key for { $host }:{ $port } in
cmd.known-hosts.list-hint = list the recorded keys: emt known-hosts ls
cmd.known-hosts.removed = removed { $where }:{ $line }
cmd.known-hosts.bad-fingerprint = the fingerprint must be in the form `SHA256:…` — the one `ssh-keygen -l` prints — and not `{ $fingerprint }`
cmd.known-hosts.fetch-failed = the host key of { $host }:{ $port } could not be fetched: { $why }
cmd.known-hosts.already = { $host }:{ $port } is already recorded with this key
cmd.known-hosts.changed = HOST KEY CHANGED for { $alias } ({ $host }:{ $port }) — this can be an attack
cmd.known-hosts.stored-key = stored key  { $old } ({ $file }:{ $line })
cmd.known-hosts.offered-key = offered key { $new }
cmd.known-hosts.nothing-written = nothing was written: adding it would trust both keys; if the server was reinstalled and you checked the new fingerprint, run again with --replace
cmd.known-hosts.added = { $host }:{ $port } added to { $file }:{ $line }
cmd.known-hosts.no-store = this profile has nowhere to store the host key
cmd.known-hosts.no-store-how = `ssh.store_known_hosts` is off, or `UserKnownHostsFile` is /dev/null
cmd.known-hosts.no-store-name = name the file yourself: emt known-hosts add --file <PATH>
cmd.table.file-line = FILE:LINE
cmd.table.host = HOST
cmd.table.key-type = KEY TYPE
cmd.table.fingerprint = FINGERPRINT
cmd.table.marker = MARKER

# The **AI commands'** own answers.
#
# The AI commands build their answers into an `Output` instead of printing
# them, and the answers are rows of both catalogues: `cmd.ai.<what the answer
# says>`. The English row is the text the command prints today.
cmd.ai.check-command-unreadable = the file { $path } could not be read: { $error }
cmd.ai.not-built = this build of Emuterra has no `ai` command
cmd.ai.not-built-detail = this installation does not include it
cmd.ai.not-built-how = install the full release of Emuterra
cmd.ai.key-empty = the AI key may not be empty
cmd.ai.keys.one = { $count } AI key in { $where }
cmd.ai.keys.few = { $count } AI keys in { $where }
cmd.ai.keys.many = { $count } AI keys in { $where }
cmd.ai.key-removed = the AI key for { $reference } was removed from { $where }
cmd.ai.name-empty = the { $what } may not be empty
cmd.ai.name-dot = the { $what } may not hold a dot: it is the dot of the reference that separates the profile from the field
cmd.ai.name-space = the { $what } may not hold a space
cmd.ai.key-in-store = in the credential store
cmd.ai.no-key = no key
cmd.ai.key-not-needed = none needed (a local profile)
cmd.ai.test.answered = answer:   the endpoint answered
cmd.ai.test.answered-model = answer:   the endpoint answered ({ $model })
cmd.ai.test.not-asked = answer:   not asked — there is no key
cmd.ai.models.listing = models:   { $count } — the endpoint's own listing
cmd.ai.models.not-asked = models:   not asked — there is no key
cmd.ai.not-a-prompt = this is not an AI action with a prompt
cmd.ai.no-text = there is no text to send
cmd.ai.no-text-hint = give a file, a pipe, or a request
cmd.ai.disabled = the AI is turned off (ai.enabled = false)
cmd.ai.vision-default-prompt = Describe this image.
cmd.ai.file-or-argument = give the file as the argument or with --file, not both
cmd.ai.request-or-argument = give the request as the argument or with --file, not both
cmd.ai.cannot-read = cannot read { $path }: { $error }
cmd.ai.cannot-read-stdin = cannot read standard input: { $error }
cmd.ai.directory-failed = the directory { $path } could not be made: { $error }
cmd.ai.profile-file-failed = the profile file could not be written: { $error }

# The **SFTP** commands' own answers — the REPL's own list and the faults of
# the commands (`cmd.sftp.<what the answer says>`).
cmd.sftp.help-title = the commands:
cmd.sftp.sudo-with-scp = --sudo needs SFTP: it cannot be combined with --scp
cmd.sftp.sudo-host-is-scp = --sudo needs SFTP, and this host is set to SCP (sftp.mode or its pin)
cmd.sftp.sudo-password-question = Password for sudo on { $user }@{ $host }:
cmd.sftp.ls.about = list a directory — `ls [-a] [-l] [PATH]`
cmd.sftp.cd.about = change the remote directory — `cd PATH`
cmd.sftp.lcd.about = change the local directory — `lcd PATH`
cmd.sftp.pwd.about = print the remote directory
cmd.sftp.get.about = download a file or a folder — `get REMOTE [LOCAL]`
cmd.sftp.put.about = upload a file or a folder — `put LOCAL [REMOTE]`
cmd.sftp.mkdir.about = make a directory — `mkdir PATH`
cmd.sftp.rm.about = remove a file — `rm [-r --yes] PATH`
cmd.sftp.rm-done = ✓ { $path } ({ $removed } removed)
cmd.sftp.rm-incomplete = { $path }: { $removed } removed, { $failed } could not be removed:
cmd.sftp.rm-needs-yes = `rm -r` removes { $path } and everything in it; add `--yes` to do it.
cmd.sftp.rmdir.about = remove a directory — `rmdir PATH`
cmd.sftp.mv.about = move a file — `mv OLD NEW`
cmd.sftp.cp.about = copy files into a folder, or one file to a new name — `cp SRC… DST`
cmd.sftp.chmod.about = change the permissions — `chmod MODE PATH`
cmd.sftp.stat.about = show what a file is — `stat PATH`
cmd.sftp.ln.about = make a symbolic link — `ln -s TARGET LINK`
cmd.sftp.readlink.about = print the target of a symbolic link — `readlink PATH`
cmd.sftp.df.about = show the free space — `df [PATH]`
cmd.sftp.compare.about = mark what differs between a local and a remote folder — `compare LOCAL REMOTE`
cmd.sftp.compare-usage = usage: `compare LOCAL REMOTE`
cmd.sftp.compare-summary = { $different } different · { $only } only on one side
cmd.sftp.help.about = print this list
cmd.sftp.quit.about = leave the REPL
cmd.sftp.unknown-command = `{ $command }` is not a command
cmd.sftp.not-a-directory = { $path } is not a directory
cmd.sftp.cannot-send-to-shell = { $path } cannot be sent to a shell
cmd.sftp.needs-argument = `{ $command }` needs { $what }
cmd.sftp.takes-one-argument = `{ $command }` takes one argument
cmd.sftp.usage-hint = { $command } { $what }
cmd.sftp.mv-needs-two = `mv` needs two arguments
cmd.sftp.mv-usage = mv OLD NEW
cmd.sftp.cp-needs-two = `cp` needs a source and a destination
cmd.sftp.cp-usage = cp SRC… DST
cmd.sftp.nothing-copied = nothing could be copied
cmd.sftp.copied = ✓ { $source } → { $destination } ({ $bytes } bytes{ $how })
cmd.sftp.copied-with-way = ✓ { $source } → { $destination } ({ $bytes } bytes, { $how })
cmd.sftp.copied-on-server = copied on the server
cmd.sftp.copied-through-client = copied through this machine
cmd.sftp.destination-there = `{ $destination }` is already there
cmd.sftp.moved = ✓ { $old } → { $new }
cmd.sftp.chmod-needs-two = `chmod` needs a mode and a path
cmd.sftp.chmod-usage = chmod MODE PATH
cmd.sftp.chmod-done = ✓ { $path } — { $mode }
cmd.sftp.ln-symbolic = `ln` makes a symbolic link
cmd.sftp.ln-usage = ln -s TARGET LINK
cmd.sftp.ln-done = ✓ { $link } → { $target }
cmd.sftp.get-needs-file = `get` needs a file or a folder
cmd.sftp.get-usage = get REMOTE [LOCAL]
cmd.sftp.put-needs-file = `put` needs a file or a folder
cmd.sftp.put-usage = put LOCAL [REMOTE]
cmd.sftp.local-unreadable = { $path } could not be read: { $error }
cmd.sftp.batch-unreadable = the batch file { $path } could not be read: { $error }
cmd.sftp.input-unreadable = the input could not be read: { $error }
cmd.sftp.all-done = ✓ { $command } — every file made it
cmd.sftp.some-failed = ✗ { $command } — { $done } of { $total } files made it
cmd.sftp.file-failed = ✗ { $name } — { $reason }
cmd.sftp.file-cancelled = ✗ { $name } — cancelled
cmd.sftp.scp-needs-sftp = `{ $command }` needs SFTP; this session uses SCP
cmd.sftp.scp-cp-one-file = over SCP `cp` copies one file: cp SRC DST
cmd.sftp.scp-cp-not-folders = over SCP `cp` copies files, not folders

# The **AI commands'** own answers — the ones the guard found.
cmd.ai.no-key-stored = no key is stored for the AI
cmd.ai.save-key-hint = save one with: emt ai key set <profile> <field>
cmd.ai.no-key-for = no key for { $reference }
cmd.ai.list-keys-hint = list the AI's keys: emt ai key ls
cmd.ai.unknown-reference = the key's reference '{ $reference }' is not one this program knows
cmd.ai.reference-shape = a reference is <service>.<user>, and the services are: { $services }
cmd.ai.other-namespace = the key's reference '{ $reference }' names another namespace ('{ $service }')
cmd.ai.ai-namespace = the AI's key lives in '{ $namespace }'
cmd.ai.unknown-provider = the provider '{ $provider }' is not one this build knows
cmd.ai.providers-hint = the providers are: anthropic, openai
cmd.ai.models.profile = models:   { $count } — the model the profile names (this protocol has no model list)
cmd.ai.no-api-key = there is no API key for the profile '{ $profile }'
cmd.ai.file-there = a file is already at { $path }
cmd.ai.file-there-hint = it is not replaced: edit it, or remove it and run `emt ai init` again
cmd.ai.wrote-profile = wrote the AI profile file { $path }
cmd.ai.store-key-hint = put the key in the store with: emt ai key set default anthropic

# The **SFTP** commands' own answers — the faults the guard found.
cmd.sftp.ls-option = `{ $option }` is not an option of `ls`
cmd.sftp.ls-options-hint = the options are: -a (hidden), -l (long)

# The **AI commands'** own answers — the last of the guard's findings.
cmd.ai.key-saved = the AI key for { $reference } was saved in { $where }
cmd.ai.key-saved-hint = put the reference in the profile's api_key_ref: { $reference }

# The **settings loader's** own faults.
cmd.settings.unknown-profile = no such profile `{ $name }`
cmd.settings.no-profiles = there are no profiles yet; add one with `[profiles.{ $name }]`
cmd.settings.profiles-are = the profiles are: { $profiles }

# The **secret commands'** own answers.
cmd.secret.none = No saved secrets in { $where }
cmd.secret.count.one = { $count } saved secret in { $where }
cmd.secret.count.few = { $count } saved secrets in { $where }
cmd.secret.count.many = { $count } saved secrets in { $where }
cmd.secret.not-found = no saved secret for { $name }
cmd.secret.list-hint = list the saved secrets: emt secret ls
cmd.secret.removed = the saved secret for { $name } was removed from { $where }
cmd.secret.needs-store = `secret { $command }` needs the chosen store
cmd.secret.password-prompt = Password for { $name }: 
cmd.secret.password-empty = the password may not be empty
cmd.secret.password-saved = the password for { $name } was saved in { $where }
cmd.secret.not-built = this build of Emuterra has no `secret` command
cmd.secret.not-built-detail = this installation does not include it
cmd.secret.not-built-how = install the full release of Emuterra
cmd.secret.unknown-target = `{ $target }` is neither a stored key nor an alias in the ssh config
cmd.secret.key-shape = a key looks like `v1/root@192.0.2.82:22`
cmd.secret.unlocked = unlocked yes
cmd.secret.unlock-note = the unlock lasts for this command only
cmd.secret.json-never-carries = the JSON form of `secret get` never carries the value
cmd.secret.json-never-carries-hint = the value goes to stdout, plain, and nowhere else
cmd.secret.needs-reveal = `secret get` prints a secret, so it needs --reveal
cmd.secret.needs-reveal-hint = the value stays in the store until you say so
cmd.secret.askpass-hint = for a program that asks for a password, use `emt askpass`
cmd.secret.printed-warning = warning: the secret is being printed to your terminal — it stays in the scrollback

# The **core crates'** own fault sentences.
#
# The core crates do not read the catalogue: they **name** the row and the
# data (`ConfigError::sentence`, `SecretError::sentence`,
# `ProviderError::sentence`, `TransferError::sentence`) and the front end that
# speaks the language reads the row where it shows the fault. One row per
# **kind** of fault.
fault.config.unknown-key = unknown setting `{ $key }` — see: emt config list
fault.config.bad-type = { $file }: `{ $key }` must be { $expected }, got { $got }
fault.config.bad-type-no-line = { $file }: line unavailable: `{ $key }` must be { $expected }, got { $got }
fault.config.bad-type-line = { $file }:{ $line }: `{ $key }` must be { $expected }, got { $got }
fault.config.bad-value = { $file }: `{ $key }` = `{ $value }` is not allowed; expected one of: { $allowed }
fault.config.bad-grammar = { $file }: `{ $key }` = `{ $value }` is refused — { $reason }
fault.config.parse = cannot parse { $file }: { $error }; fix or remove the file — nothing was changed
fault.config.unreadable = cannot read { $file }: { $error }; nothing was changed — fix the permissions and retry
fault.config.lock-held = cannot lock { $file } for writing: another writer holds it (waited { $waited_ms } ms); retry or raise general.lock_wait_ms
fault.config.profile-not-found = no such profile `{ $profile }`
fault.config.unknown-alias = no host named `{ $alias }` in the ssh config — list them with: emt hosts
fault.config.unknown-candidate = no host named `{ $alias }` in the file that was read — list them with: emt import --from <program> <path>
fault.config.unknown-preset = no preset named `{ $name }` — list them with: emt bookmark preset ls
fault.secrets.unavailable = credential store unavailable: { $detail }
fault.secrets.not-found = no stored secret
fault.secrets.denied = access denied by the credential store
fault.secrets.backend = credential store error: { $detail }
fault.ai.provider.endpoint-refused = the endpoint is refused: { $reason }
fault.ai.provider.endpoint-refused-named = the endpoint { $endpoint } is refused: { $reason }
fault.ai.provider.no-key = there is no API key for this profile
fault.ai.provider.transport = the call failed: { $detail }
fault.ai.provider.status = the provider answered with the status { $status }
fault.ai.provider.status-body = the provider answered with the status { $status }: { $body }
fault.ai.provider.malformed = the answer is not as expected: { $detail }
fault.ai.provider.malformed-stream = the stream is not as expected: { $detail }
fault.ai.provider.stream-error = the provider reported { $kind }: { $message }
fault.transfer.backend = the transfer could not run: { $detail }
fault.transfer.journal = the journal could not be written: { $detail }
fault.transfer.host-key = the host key was not accepted: { $detail }
fault.transfer.auth = the authentication was refused: { $detail }
fault.transfer.folder-incomplete = not everything was copied to { $destination }: { $reason }
fault.transfer.folder-refused = the folder was not copied to { $destination }: the files that are there already could not all be listed ({ $reason })

files.offer-heading = Can be resumed
files.offer-more = +{ $count } more
files.offer-forgotten = Removed transfers of hosts that no longer exist: { $count }

transfer-queue.finished-speed = done in { $duration } · { $speed }
transfer-queue.under-tenth = under 0.1 s
transfer-queue.finished = done in { $duration }
transfer-queue.progress-unit = { $done }/{ $total } { $unit }
transfer-queue.verification-sized = { $done }/{ $total } { $unit } verified
transfer-queue.row-speed-unit = { $speed } { $unit }/s
transfer-queue.throughput-unit = { $speed } { $unit }/s
transfer-queue.file-of = file { $index } of { $total }
diagnostics-page.summary-empty = No configuration problems

sidebar.search-sessions = Search by name or address

# Notices history and human error sentences.

# Reasons a row stays disabled.

# `emt key remote`: the answers of the command.
cmd.key-remote.need-target = give a host, or --group with a folder path
cmd.key-remote.need-source = give exactly one of --key, --vault or --line
cmd.key-remote.bad-fingerprint = { $value } is not a SHA256 fingerprint (SHA256: and 43 characters)
cmd.key-remote.group-one-fingerprint = a folder run removes one key at a time: give one --fingerprint
cmd.key-remote.bad-key-name = { $name } is not the name of a key of this machine
cmd.key-remote.key-refused = the key was not accepted: { $why }
cmd.key-remote.unreadable = cannot read { $path }: { $why }
cmd.key-remote.not-a-host = no host named `{ $host }` in the ssh config; list the hosts: emt hosts
cmd.key-remote.no-hosts = no host is in the folder `{ $path }`; list the bookmarks: emt bookmark list
cmd.key-remote.needs-root = --user and --all-users need a connection as root
cmd.key-remote.bad-account-name = { $account } is not a valid account name (lowercase letters, digits, _ . -, starting with a letter or _)
cmd.key-remote.no-such-account = the server has no account `{ $account }`
cmd.key-remote.host-line = { $host } — connected as { $user }
cmd.key-remote.host-error = { $host } — { $error }
cmd.key-remote.account-line = account { $account }: { $count } keys
cmd.key-remote.read-only-account =   this account cannot be edited by Emuterra (its name or home is not safe)
cmd.key-remote.managed =   its keys come from a command and are read-only: { $command }
cmd.key-remote.no-keys = no keys: this account accepts no key logins
cmd.key-remote.unparsed = Lines not understood: { $count } (lines { $lines }) — kept as they are
cmd.key-remote.permission = warning: { $path } is writable by others or owned by someone else; sshd with StrictModes ignores it
cmd.key-remote.more-accounts = { $count } more accounts not shown
cmd.key-remote.no-comment = no comment
cmd.key-remote.ca = CA (trusts certificates)
cmd.key-remote.flag-dsa = weak key: DSA
cmd.key-remote.flag-rsa-short = weak key: RSA { $bits }
cmd.key-remote.flag-ecdsa-p256 = ECDSA P-256
cmd.key-remote.flag-expired = expired
cmd.key-remote.session-key = this session's key
cmd.key-remote.your-key = your key: { $name }
cmd.key-remote.unknown-key = unknown: not a key of this machine
cmd.key-remote.added = added { $fingerprint } to { $account }@{ $host } ({ $path })
cmd.key-remote.removed = removed { $fingerprint } from { $account }@{ $host } ({ $path })
cmd.key-remote.dry-add = dry run: would add { $fingerprint } to { $account }@{ $host } ({ $path })
cmd.key-remote.dry-remove = dry run: would remove { $fingerprint } from { $account }@{ $host } ({ $path })
cmd.key-remote.backup = backup on the server: { $path }
cmd.key-remote.warn-other-account = warning: { $account } has no key left and may use a password
cmd.key-remote.warning-last-key = last key of this account
cmd.key-remote.outcome-will-add = will add
cmd.key-remote.outcome-will-remove = will remove
cmd.key-remote.outcome-already-present = already present
cmd.key-remote.outcome-not-present = not present
cmd.key-remote.outcome-skipped-would-lock-out = skipped: would lock out ({ $detail })
cmd.key-remote.outcome-unreachable = unreachable ({ $detail })
cmd.key-remote.outcome-failed = failed ({ $detail })
cmd.key-remote.outcome-added = added
cmd.key-remote.outcome-removed = removed
cmd.key-remote.outcome-skipped-changed = skipped: the file changed since the preview
cmd.key-remote.outcome-no-such-account = skipped: no such account
cmd.key-remote.outcome-needs-root = skipped: needs root
cmd.key-remote.outcome-skipped-identity = skipped: the connection or account changed since the preview

# Server keys dialog
context.remote-keys = &Server keys…
context.remote-keys-folder = &Server keys for this folder…
remote-keys.unavailable = Server keys are not available in this window
remote-keys.title = Keys accepted by { $host }
remote-keys.account = Account
remote-keys.account-option = { $name } — keys: { $keys }
remote-keys.connected-as = Connected as { $user }.
remote-keys.connected-as-root = Connected as { $user } · { $count } accounts.
remote-keys.col-type = Type
remote-keys.col-fingerprint = Fingerprint
remote-keys.col-comment = Comment
remote-keys.col-status = Status
remote-keys.options-line = Options: { $options }
remote-keys.no-comment = no comment
remote-keys.loading = Reading the keys of { $host }…
remote-keys.empty = No keys — this account accepts no key logins
remote-keys.empty-unreadable = The keys of this account could not be read — the error is below
remote-keys.select-to-remove = Select a key to remove it.
remote-keys.selected-one = { $count } key selected
remote-keys.selected-few = { $count } keys selected
remote-keys.selected-many = { $count } keys selected
remote-keys.add = Add key…
remote-keys.remove-selected = Remove selected
remote-keys.close = Close
remote-keys.retry = Retry
remote-keys.badge-weak = weak key
remote-keys.badge-weak-accessible = weak key: { $type }
remote-keys.badge-ecdsa = ECDSA P-256
remote-keys.badge-ecdsa-accessible = ECDSA P-256 key
remote-keys.badge-expired = expired
remote-keys.badge-expired-accessible = expired key
remote-keys.badge-ca = CA (trusts certificates)
remote-keys.badge-ca-accessible = certificate authority: trusts the certificates it signs
remote-keys.badge-session = this session's key
remote-keys.badge-session-accessible = the key this session is logged in with
remote-keys.badge-session-maybe = may be this session's key
remote-keys.badge-session-maybe-accessible = possibly the key this session is logged in with
remote-keys.badge-in-vault = your key: { $name }
remote-keys.badge-in-vault-accessible = a key of this machine: { $name }
remote-keys.badge-unknown = not your key
remote-keys.badge-unknown-accessible = accepted by the server, but not one of your keys
remote-keys.managed-by = The keys of this account come from a command and are read-only: { $command }
remote-keys.read-only-account = This account cannot be edited by Emuterra (its name or home is not safe).
remote-keys.file-error = The keys could not be read: { $error }
remote-keys.unparsed = Lines not understood: { $count } (lines { $lines }) — kept as they are
remote-keys.permissions = { $path } is writable by others or owned by someone else; sshd with StrictModes ignores it
remote-keys.more-accounts = { $count } more accounts not shown
remote-keys.add-title = Add a key to { $account }@{ $host }
remote-keys.add-loading = Reading the keys of { $account }…
remote-keys.add-source = Key
remote-keys.add-source-paste = Paste a public key…
remote-keys.add-needs-key = Choose or paste a public key.
remote-keys.add-paste = Public key
remote-keys.add-paste-help = One line: ssh-ed25519 AAAA… comment. A private key is never accepted.
remote-keys.add-browse = Browse…
remote-keys.add-clipboard = Paste key
remote-keys.add-clipboard-no-key = The clipboard does not hold a public key. Copy the ssh-ed25519 AAAA… line and try again.
remote-keys.add-filter-pub = Public key files (.pub)
remote-keys.add-filter-all = All files
remote-keys.add-file-unreadable = The file could not be read: { $error }
remote-keys.add-file-too-large = This file is too large to be a public key.
remote-keys.add-advanced = Advanced: restrict this key…
remote-keys.add-done = Done
remote-keys.add-advanced-title = Restrict this key
remote-keys.add-examples = What each choice does, with examples
remote-keys.add-advanced-help = Limits what the key may do on the server. Leave everything empty for an ordinary key that can do everything.
remote-keys.add-from = Only from these addresses
remote-keys.add-from-help = Comma separated; ! excludes one. Example: 192.0.2.10, 198.51.100.0/24. The key is refused from any other address.
remote-keys.add-restrict = Restrict everything
remote-keys.add-restrict-help = Turns off terminal, port, agent and X11 forwarding at once; then add back only what the key needs below.
remote-keys.add-command = Run only this command
remote-keys.add-command-help = The key can run nothing else. Example: /usr/local/bin/backup.sh
remote-keys.add-expires = Expires on
remote-keys.add-expires-help = The day the key stops being accepted, as YYYYMMDD. Example: 20270131
remote-keys.add-restrict-implied = Terminal, tunnels and agent / X11 forwarding are already off because of Restrict everything.
remote-keys.add-no-pty-help = (no-pty) For keys that only run commands or transfer files: no interactive terminal is given.
remote-keys.add-no-forwarding-help = The key cannot open tunnels through the server (no-port-forwarding).
remote-keys.add-no-agent = No agent / X11 forwarding
remote-keys.add-no-agent-help = The key cannot forward your agent or X11 windows (no-agent-forwarding, no-X11-forwarding).
remote-keys.add-preview = Written before the key: { $options }
remote-keys.add-preview-none = Written before the key: nothing
remote-keys.add-from-invalid = The addresses are not valid: use names, addresses or patterns separated by commas, with ! before one to exclude it.
remote-keys.add-command-invalid = The command cannot contain a double quote, a backslash or a control character.
remote-keys.add-expiry-invalid = The date must be YYYYMMDD, for example 20270131.
remote-keys.add-no-pty = No terminal
remote-keys.add-no-forwarding = No tunnels
remote-keys.legend-weak = Weak key: an old or short key that can be broken; replace it with an ED25519 key.
remote-keys.legend-ecdsa = ECDSA P-256: accepted, but ED25519 is preferred.
remote-keys.legend-expired = Expired: the key's expiry time has passed, so the server no longer accepts it.
remote-keys.legend-ca = CA (trusts certificates): this line trusts every certificate signed by this authority, not one key.
remote-keys.legend-session = This session's key: the key this connection logged in with. Removing it needs care.
remote-keys.legend-in-vault = Your key: a key of this computer (in your ~/.ssh or the vault), shown with its name.
remote-keys.legend-unknown = Not your key: the server accepts it, but it is not one of your keys (no matching public key in your ~/.ssh or the vault), so it is someone else's key or a deploy key.
remote-keys.add-options = Raw options
remote-keys.add-options-help = For experts: written before the key as typed, for example command="/bin/true".
remote-keys.add-ready = Ready to add { $fingerprint }
remote-keys.add-already = Already accepted: { $fingerprint }
remote-keys.add-private-key = This is a private key. Only a public key (ssh-ed25519 AAAA…) is accepted.
remote-keys.add-multiple-lines = Give one public key line at a time.
remote-keys.add-too-long = The key line is too long.
remote-keys.add-not-a-key = This is not an OpenSSH public key line.
remote-keys.add-button = Add
remote-keys.confirm-title-one = Remove { $count } key from { $account }@{ $host }?
remote-keys.confirm-title-few = Remove { $count } keys from { $account }@{ $host }?
remote-keys.confirm-title-many = Remove { $count } keys from { $account }@{ $host }?
remote-keys.confirm-line = { $type }  { $fingerprint }  { $comment }
remote-keys.confirm-more = and { $count } more.
remote-keys.confirm-remove = Remove
remote-keys.confirm-other-way = I have another way to log in
remote-keys.warn-session-key = This is the key you are connected with. A second connection with another key of yours is made first; if it fails nothing is removed.
remote-keys.warn-last-key = This is the last key of the account you are connected as. Tick the box below only if you can log in another way.
remote-keys.warn-other-account = { $account } will have no key left and may fall back to a password.
remote-keys.warn-duplicates = Lines with the same key are removed too: { $count } more.
remote-keys.result-added = Added { $fingerprint } to { $account }@{ $host }
remote-keys.result-removed = Removed { $fingerprint } from { $account }@{ $host }
remote-keys.result-would-add = Would add { $fingerprint } to { $account }@{ $host }
remote-keys.result-would-remove = Would remove { $fingerprint } from { $account }@{ $host }
remote-keys.result-backup = Backup on the server: { $path }
remote-keys.error-connect = The server could not be reached (step { $step }). { $detail }
remote-keys.error-server = The server did not do what was asked (step { $step }). { $detail }
remote-keys.error-changed = The file changed on the server since you opened it, so nothing was written (step { $step }). The list was reloaded.
remote-keys.error-verify = The written file did not read back as planned (step { $step }).
remote-keys.refused-not-root = Only root can edit the keys of another account.
remote-keys.refused-account-name = This account name cannot be edited safely.
remote-keys.refused-outside-home = This file is outside the account's home and needs root.
remote-keys.refused-symlink = The file or its directory is a symbolic link; it is not replaced.
remote-keys.refused-too-large = The file is larger than the limit.
remote-keys.refused-managed = The keys are managed by a command and are read-only.
remote-keys.refused-unsafe = A path contains characters that cannot be passed safely.
remote-keys.refused-plan = The planned edit failed its own check; nothing was written.
remote-keys.lockout-last-key = Refused: this would remove the last key of the account you are connected as. Confirm that you have another way in to do it.
remote-keys.lockout-session-key = Refused: this is the key you are connected with and no other key of yours would still work.
remote-keys.lockout-second = Refused: a second connection with the key that stays did not work. { $detail }
remote-keys.edit-already = This key is already accepted.
remote-keys.edit-missing = A selected key is no longer in the file.
remote-keys.state-unchanged = The file on the server is unchanged.
remote-keys.state-changed-verified = The file on the server was changed and verified.
remote-keys.state-restored = The file on the server was restored from the backup.
remote-keys.state-not-restored = The file on the server may be changed and could not be restored; the backup is on the server.
remote-keys.state-unknown = The state of the file on the server is not known; check it before trying again.
remote-keys.folder-hint = Preview first: nothing is written until you run the plan.
remote-keys.folder-needs-operation = Choose a key or enter the fingerprint to preview.
remote-keys.folder-nothing-to-run = Nothing to run: no host will change.
remote-keys.folder-operation = Operation
remote-keys.folder-op-add = Add a key to every host
remote-keys.folder-op-remove = Remove a key from every host
remote-keys.folder-key = Key to add
remote-keys.folder-fingerprint = Fingerprint to remove
remote-keys.folder-fingerprint-help = SHA256: and 43 characters, as the single-host dialog shows it.
remote-keys.folder-col-host = Host
remote-keys.folder-col-account = Account
remote-keys.folder-col-result = Result
remote-keys.folder-preview = Preview
remote-keys.folder-run = Run
remote-keys.folder-previewing = Reading the hosts…
remote-keys.folder-running = Running…
remote-keys.folder-no-hosts = No host is in this folder.
remote-keys.folder-summary = { $done } of { $total } hosts changed · { $failed } failed · { $skipped } skipped
remote-keys.folder-account = Account
remote-keys.folder-account-connected = The account each host connects as
remote-keys.folder-account-another = Another account
remote-keys.folder-account-name = Account name
remote-keys.folder-account-invalid = Use a valid account name: lowercase letters, digits, _ . - (it starts with a letter or _).
remote-keys.outcome-will-add = will add
remote-keys.outcome-will-remove = will remove
remote-keys.outcome-already-present = already present
remote-keys.outcome-not-present = not present
remote-keys.outcome-would-lock-out = skipped: would lock out ({ $detail })
remote-keys.outcome-unreachable = unreachable ({ $detail })
remote-keys.outcome-failed = failed ({ $detail })
remote-keys.outcome-added = added
remote-keys.outcome-removed = removed
remote-keys.outcome-skipped-changed = skipped: the file changed since the preview
remote-keys.outcome-no-such-account = skipped: no such account
remote-keys.outcome-needs-root = skipped: needs root
remote-keys.outcome-skipped-identity = skipped: the connection or account changed since the preview
remote-keys.outcome-last-key-warning = last key of this account
error.copy-details = Copy details

# The **state block** of the file browsers: a listing that could not be read, said with its
# cause, its remedy and its raw details (the Files redesign, part 1).
state-block.title-denied = Cannot open { $path }
state-block.title-unreachable = Cannot reach { $host }
state-block.title-not-sftp = { $host } does not offer SFTP here
state-block.title-other = Cannot read { $path }
state-block.remedy-denied = Ask an administrator for access, or open a folder you can read.
state-block.remedy-unreachable = Check the network and the server, then retry.
state-block.remedy-not-sftp = Ask the administrator to enable the SFTP subsystem, or use SCP for this host.
state-block.remedy-other = Retry. If it keeps failing, copy the details for support.
state-block.retry = Retry
state-block.details = Details
state-block.hide-details = Hide details
state-block.copy = Copy details
state-block.cancel = Cancel
state-block.still-waiting = Still waiting for { $host }
state-block.this-server = the server
state-block.details-path = Path: { $path }
state-block.details-host = Host: { $host }
state-block.copied = The details were copied.
sftp-pane.cancelled = The listing was cancelled.

# The transfer conflict dialog (Files redesign, part 6).
conflict-dialog.title = "{ $name }" already exists
passphrase-dialog.file-label = Key file
vault-dialog.file-label = Vault file
agent-forward.key-label = Key file
conflict-dialog.existing-label = In the destination
conflict-dialog.incoming-label = Arriving
preset-dialog.taken-label = Taken names
conflict-dialog.apply-all = Apply to all { $count } remaining
conflict-dialog.keep-both = Keep both
conflict-dialog.replace = Replace
conflict-dialog.skip = Skip

# The transfer dock's row buttons (Files redesign, part 5).
transfer-queue.details = Details
transfer-queue.clear-done = Clear finished
transfer-queue.details-copied = { $name }: the reason is copied

# The Commander keys of the Files page (Files redesign, part 7).
settings-label-sftp-page_new_folder_key = New folder key (Files page)
settings-doc-sftp-page_new_folder_key = The sequence that makes a new folder in the Files page's focused pane (Commander).
settings-label-sftp-page_delete_key = Delete key (Files page)
settings-doc-sftp-page_delete_key = The sequence that deletes the selection in the Files page's focused pane (Commander).
settings-label-sftp-select_next_key = Select and move down key
settings-doc-sftp-select_next_key = The sequence that selects the entry under the cursor and moves down.
keybind-label-files-page-new-folder = Files: new folder (page)
keybind-label-files-page-delete = Files: delete (page)
keybind-label-files-select-next = Files: select and move down
settings-label-sftp-download_key = Download key
settings-doc-sftp-download_key = The sequence that downloads the selection.
settings-label-sftp-upload_key = Upload key
settings-doc-sftp-upload_key = The sequence that uploads files into the current folder.
settings-label-sftp-new_file_key = New file key
settings-doc-sftp-new_file_key = The sequence that makes a new empty file in the current folder.
settings-label-sftp-copy_path_key = Copy path key
settings-doc-sftp-copy_path_key = The sequence that copies the full paths of the selection (the folder when nothing is selected).
settings-label-sftp-path_to_terminal_key = Path to terminal key
settings-doc-sftp-path_to_terminal_key = The sequence that types the quoted paths of the selection at the terminal prompt, without Enter.
settings-label-sftp-path_menu_key = Path drop-down key
settings-doc-sftp-path_menu_key = The sequence that opens the drop-down of the path box.
settings-label-sftp-path_history = Remembered folders per host
settings-doc-sftp-path_history = How many visited folders the path box remembers per host (0 = none).
settings-label-sftp-columns_sidebar = Sidebar columns
settings-doc-sftp-columns_sidebar = The columns the sidebar browser shows, in order: name, size, modified, permissions, owner, type.
settings-label-sftp-columns_page = Files page columns
settings-doc-sftp-columns_page = The columns the Files page's panes show, in order: name, size, modified, type.
settings-label-sftp-confirm_transfer = Confirm transfers
settings-doc-sftp-confirm_transfer = Ask where a download, upload or move goes, with its settings, before it starts.
settings-label-sftp-transfer_background = Transfer in the background
settings-doc-sftp-transfer_background = Run a confirmed transfer in the queue in the background, and keep working meanwhile.
settings-label-transfer-speed_limit_kib = Transfer speed limit (KiB/s)
settings-doc-transfer-speed_limit_kib = The ceiling on the bytes the transfer queue moves, in KiB per second; 0 means no limit.
settings-label-transfer-when_done = When the queue has finished
settings-doc-transfer-when_done = What happens when the transfer queue has finished: nothing, close the session, or show a notification.
keybind-label-files-download = Files: download
keybind-label-files-upload = Files: upload
keybind-label-files-new-file = Files: new file
keybind-label-files-copy-path = Files: copy path
keybind-label-files-path-to-terminal = Files: path to terminal
keybind-label-files-path-menu = Files: path drop-down

# The SFTP sidebar header's state word (Files redesign, defect 22).
sftp-header.connected = Connected
sftp-header.loading = Loading
sftp-header.failed = Failed
transfer-queue.restart = Restart
transfer-queue.remove = Remove
transfer-queue.cannot-pause = { $name }: it is not running, so it cannot be paused
transfer-queue.cannot-resume = { $name }: only a paused transfer can be resumed
transfer-queue.nothing-to-do = Nothing to do for the chosen transfer
transfer-queue.hint-pause = no running transfer is chosen
transfer-queue.hint-resume = no paused transfer is chosen
transfer-queue.hint-cancel = no unfinished transfer is chosen
transfer-queue.hint-cancel-all = nothing is running or waiting

# dialog-windows: lane A
settings-label-ui-dialog_windows = Dialog windows
settings-doc-ui-dialog_windows = Where dialogs and panels are shown: "auto" opens a window of its own on Windows and X11 and keeps the sheet inside the window on Wayland, "windows" always opens a window, "in_window" always keeps the sheet inside the window.
settings-value-ui-dialog_windows-auto = Automatic
settings-value-ui-dialog_windows-windows = Own window
settings-value-ui-dialog_windows-in_window = Inside the window

# dialog-windows: lane C2
session-sheet.tab-note = Note
session-sheet.group-note = Note about this host
session-sheet.section-connection = Connection
session-sheet.value-not-set = Not set
session-sheet.import-to-edit = Import to edit
session-sheet.section-sign-in = Sign-in
session-sheet.section-organization = Organization
session-sheet.section-options = Connection options
session-sheet.section-terminal = Terminal
session-sheet.section-shortcuts = Shortcuts
session-sheet.keys-explanation = The shortcuts are the same for every host, so they are edited once, in Keyboard shortcuts.
session-sheet.legacy-title = Legacy algorithms
session-sheet.legacy-on = On
session-sheet.legacy-off = Off
session-sheet.legacy-help = Allows older key exchange, cipher and host key algorithms, for a device that cannot use current ones. Turn it on only for that host.
session-sheet.note-help = Free text for you. It is shown as a tooltip on the host and is never sent to the server.
session-sheet.note-needs-bookmark = This host lives only in the SSH config, so it has no note. Import it to add one.
session-sheet.unsaved.one = { $count } change is not saved
session-sheet.unsaved.few = { $count } changes are not saved
session-sheet.unsaved.many = { $count } changes are not saved
# dialog-windows: lane C3
remote-keys.title-folder-goal = Add or remove a key on every host
remote-keys.folder-step-key = Key
remote-keys.folder-step-review = Review hosts
remote-keys.folder-step-result = Result
remote-keys.folder-section-key = Which key
remote-keys.folder-back = Back
remote-keys.folder-findings = Some hosts need attention. They are left as they are when you run the plan.
remote-keys.folder-run-add-one = Add to { $count } host
remote-keys.folder-run-add-few = Add to { $count } hosts
remote-keys.folder-run-add-many = Add to { $count } hosts
remote-keys.folder-run-remove-one = Remove from { $count } host
remote-keys.folder-run-remove-few = Remove from { $count } hosts
remote-keys.folder-run-remove-many = Remove from { $count } hosts
remote-keys.folder-status-one = { $hosts } host in { $folder } · { $changes } will change
remote-keys.folder-status-few = { $hosts } hosts in { $folder } · { $changes } will change
remote-keys.folder-status-many = { $hosts } hosts in { $folder } · { $changes } will change
remote-keys.folder-status-warning-one = · { $count } host left with no key
remote-keys.folder-status-warning-few = · { $count } hosts left with no key
remote-keys.folder-status-warning-many = · { $count } hosts left with no key
rotate-dialog.steps-title = What happens, step by step
rotate-dialog.steps-summary = 4 steps
rotate-dialog.steps-progress = { $done } of { $total } done
key-batch-dialog.footer-status = Done: { $done } of { $total }
parallel-dialog.footer-hosts = Hosts: { $count }
host-picker.footer-status = Selected: { $ticked } of { $total }
host-picker.tick-to-use = Tick at least one host.
mcp-activity.footer-status = Calls: { $count }
licences.count-label = Included
import-dialog.footer-status = Selected: { $ticked } of { $total }
import-dialog.tick-to-import = Tick the hosts to import.
# dialog-windows: lane C1
host-key.trust-title = Trust this host?
host-key.changed-goal-title = Trust the changed host key?
host-key.accept-and-save = Accept and save
host-key.accept-once = Accept this time only
host-key.reject = Reject
host-key.details-title = Details
host-key.nothing-saved = Nothing will be saved: there is no writable known_hosts file for this host.
tree-menu.move-action = Move
drop.folder.upload = Upload
host-key.strict-name = StrictHostKeyChecking is set to { $policy }.

# dialog-windows: lane C2, editors
connect-dialog.advanced-title = Advanced options
connect-dialog.advanced-defaults = Defaults
connect-dialog.advanced-jump = via { $host }
connect-dialog.advanced-legacy = legacy algorithms on
tunnel-form.section-tunnel = Tunnel
tunnel-form.section-local = This computer
tunnel-form.section-target = Destination
macro-steps.section-step = Selected step
macro-steps.add-step = Add step…
macro-steps.kind-choose = Choose…
macro-steps.kind-text = Text
macro-steps.kind-key = Key
macro-steps.kind-paste = Paste
macro-steps.kind-wait = Wait
macro-steps.kind-wait-for = Wait for
macro-steps.kind-call = Call macro
macro-steps.kind-folder = Folder
macro-steps.kind-mouse = Mouse
macro-steps.kind-paused = Paused
host-details-dialog.store-vault = the encrypted vault file
host-details-dialog.store-keychain = the system keychain
host-details-dialog.store-memory = this program's memory (nothing is written to disk)

# The sidebar browser's columns, status line and toolbar.
sidebar-columns.permissions = Permissions
sidebar-columns.owner = Owner
sidebar-columns.items-one = { $count } item
sidebar-columns.items-few = { $count } items
sidebar-columns.items-many = { $count } items
sidebar-columns.selected = { $count } selected
sidebar-columns.hidden = { $count } hidden
sidebar-columns.filter = Filter: { $filter }
sidebar-columns.reset = Reset columns
sftp-tool.new-file = New file
sftp-tool.delete = Delete
sftp-tool.hidden = Show hidden files
sftp-tool.sudo = Use sudo
sftp-tool.copy-path = Copy path
sftp-tool.path-to-terminal = Path to terminal
sftp-tool.follow = Follow terminal folder
sftp-tool.reason-root = Already at the top folder
sftp-tool.reason-no-selection = Select a file or folder first
sftp-tool.reason-no-remote = There is no remote side to browse
sftp-tool.reason-sudo-scp = sudo needs SFTP
sftp-tool.reason-sudo-busy = Waiting for sudo
sftp-tool.reason-no-terminal = There is no terminal to type into
path-box.completions = { $count } folders match
path-box.no-completion = No folder matches
status.path-to-terminal = typed { $count } at the prompt
status.path-to-terminal-none = nothing to type: no terminal is listening
file-ops.operation.create-file = new file
file-ops.new-file.title = Create a new file
file-ops.new-file.text = The empty file is made in the folder the pane is in, and opened for editing.
file-ops.new-file.label = File name
file-ops.new-file.button = Create
cmd.sftp.touch.about = make an empty file, refused when the name is taken — `touch PATH`
transfer-confirm.title-download-one = Download "{ $name }"
transfer-confirm.title-download-few = Download { $count } items
transfer-confirm.title-download-many = Download { $count } items
transfer-confirm.title-upload-one = Upload "{ $name }"
transfer-confirm.title-upload-few = Upload { $count } items
transfer-confirm.title-upload-many = Upload { $count } items
transfer-confirm.title-move-one = Move "{ $name }"
transfer-confirm.title-move-few = Move { $count } items
transfer-confirm.title-move-many = Move { $count } items
transfer-confirm.go-download = Download
transfer-confirm.go-upload = Upload
transfer-confirm.go-move = Move
transfer-confirm.to-folder = To folder
transfer-confirm.folder-help-local = A folder on this computer.
transfer-confirm.folder-help-remote = A folder on the server.
transfer-confirm.folder-empty = Type the folder the files go to.
transfer-confirm.browse = Browse…
transfer-confirm.settings = Transfer settings
transfer-confirm.change = Change…
transfer-confirm.mode-binary = Binary
transfer-confirm.mode-ascii = Text (ASCII)
transfer-confirm.keeps-attributes = keep permissions and times
transfer-confirm.drops-attributes = permissions and times not kept
transfer-confirm.background = Run in the background (queue)
transfer-confirm.dont-ask = Don't ask again
transfer-confirm.move-warning = The originals are deleted after the copy.
conflict-dialog.replace-newer = Replace if newer
conflict-dialog.resume = Resume
conflict-dialog.resume-why-not = Resume needs a file on the server whose copy here is shorter than the original.
transfer-confirm.originals-kept = Copied, but these originals could not be removed: { $why }
transfer-confirm.entry-not-copied = { $path } was not copied
transfer-confirm.entry-changed = { $path } changed after it was copied
transfer-confirm.session-gone = The session this transfer was asked for is closed or connected again — nothing was sent.
transfer-confirm.move-done = Moved: the originals are deleted.
transfer-confirm.move-kept = A copy did not finish, so the originals were kept.
transfer-queue.when-done-notice = All transfers are done.
transfer-queue.when-done-closed = All transfers are done: the session was closed.
transfer-queue.move-up = Move up
transfer-queue.move-down = Move down
transfer-queue.move-only-waiting = Only a waiting transfer can be moved in the queue.
files-command.rename = Rename
files-command.edit = Edit
files-command.copy = Copy
files-command.move = Move
files-command.new-folder = New folder
files-command.delete = Delete
files-command.properties = Properties
files-command.synchronize = Synchronize…
files-command.compare = Compare…
files-command.later-part = Comes in a later part
files-compare.status = { $different } different · { $only } only here
transfer-queue.speed-limit = Speed
transfer-queue.pause-all = Pause all
transfer-queue.resume-all = Resume all
transfer-queue.when-done = When done
transfer-queue.col-operation = Operation
transfer-queue.col-source = Source
transfer-queue.col-destination = Destination
transfer-queue.col-transferred = Transferred
transfer-queue.col-speed = Speed
transfer-queue.col-eta = Time left
transfer-queue.col-progress = Progress
transfer-queue.op-download = Download
transfer-queue.op-upload = Upload
transfer-queue.needs-answer = Needs an answer
transfer-queue.batch-files = { $count } files
transfer-queue.speed-unlimited = Unlimited
transfer-queue.speed-custom = Custom…
transfer-queue.speed-mib = { $mib } MiB/s
transfer-queue.when-nothing = Nothing
transfer-queue.when-close = Close the session
transfer-queue.when-notify = Notify
transfer-queue.speed-title = Speed limit
transfer-queue.speed-kib-label = Limit in KiB/s (0 = none)
transfer-queue.speed-bad = Type a whole number of KiB/s, or 0 for no limit.
transfer-queue.line = { $count } transfers · { $percent } % · { $speed }
settings-label-sftp-use_sudo = Use sudo in the browser
settings-doc-sftp-use_sudo = Run the browser's SFTP channel through sudo on every host that has no switch of its own.
settings-label-sftp-sudo_server_paths = sudo SFTP server paths
settings-doc-sftp-sudo_server_paths = The sftp-server programs tried for sudo, in order, comma separated.
sidebar-transfers.open = Open in Files
sidebar-transfers.open-short = Files
sidebar-transfers.more = +{ $count } more

command.key.remote.long-about =
    The keys a server accepts: list, add, remove

    Edits the account's `authorized_keys`: only the lines you pick change, the file is backed up and replaced atomically, and changes that could lock you out are refused.

command.key.remote.list.long-about =
    List the keys a host accepts

    As root, `--user` names another account and `--all-users` lists all. `--group` lists the hosts of a folder.

command.key.remote.add.long-about =
    Add a public key to a host

    Give the key with `--key` (file), `--vault` (a key of this computer) or `--line`. Private keys are refused.

command.key.remote.remove.long-about =
    Remove a key from a host, by fingerprint

    Other lines are kept byte for byte. Removing the last key of your account, or the key you connect with without another working one, is refused.

command.history.long-about =
    The commands this program ran

    Oldest first, at most `cli.history_limit`. Passwords and passphrases are never accepted on the command line, so none are in the file.

command.mcp.url.long-help =
    Talk to the MCP server over the network — the listener's URL

    For example `http://127.0.0.1:7737`. `https` is not supported.
command.bookmark.add.strict_host_key_checking.help = This host's own `StrictHostKeyChecking`: `yes`, `no`, `accept-new`, `ask`, or `inherit` to use the SSH config's
command.bookmark.edit.strict_host_key_checking.help = This host's own `StrictHostKeyChecking`: `yes`, `no`, `accept-new`, `ask`, or `inherit` to use the SSH config's
command.put.sudo.help = Write through sudo on the host; the password is asked on the terminal and never stored
command.sftp.sudo.help = Run the SFTP server under sudo on the host
command.sftp.sudo.long-help =
    Run the SFTP server under sudo on the host

    Put the flag before the host; it cannot be combined with `--scp`. The paths are `sftp.sudo_server_paths`, and a sudo password is asked on the terminal and never stored.

command.mcp.stdin.help = Read the vault's master password from standard input
transfer-queue.no-journal = This window has no transfer journal
