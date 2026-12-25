# SSH config handling

`emuterra-sshconf` reads `~/.ssh/config` the way OpenSSH does and never writes to it. It depends on no other workspace crate. This page records the rules a change to it must preserve.

## Reading order

The parser produces one stream of items in file order. `Include` is resolved in place during resolution, not appended at the end. Order decides which value wins, so any structure that loses order is wrong.

Parsing never panics. A fault becomes a diagnostic and the line is skipped.

## Value precedence

| Kind of directive | Rule |
|---|---|
| Most directives | The first obtained value wins, not the most specific block |
| Algorithm lists (`Ciphers`, `KexAlgorithms`, `HostKeyAlgorithms`, `PubkeyAcceptedAlgorithms`, `MACs`) | Applied in order so that `+` and `-` see earlier values |
| List directives such as `IdentityFile` | Accumulate |
| `ProxyJump` | The first chain wins, but `none` clears an inherited chain |

`Match host other final` is a set of criteria that must all hold. A bare `Match` behaves as `Match all`. `Match exec` is never executed, because a config file must not be able to start programs. It is reported as unsupported.

## Command-line layer

Options given with `-o` and flags such as `-p` or `-J` are obtained before the file, so they win over it.

- `-o Port=2222`, `-o "Port 2222"` and `-o "Port = 2222"` mean the same. The same lexer reads config lines and options.
- An unknown directive or a missing value is refused by name.
- Algorithm lists from the command line are applied after the file's, so the file cannot override them.
- List entries from the command line come first.
- `ProxyJump none` in a file cannot clear a chain named on the command line.

Values from this layer report `<command line>` as their source.

## Include

- An included file is resolved as a file of its own. The including file's `Host` or `Match` state, current host name and group are restored afterwards.
- An `Include` inside a block that does not match the alias is skipped.
- Glob patterns do not cross `/`. `*`, `?`, `[abc]`, `[a-z]` and `[!abc]` are supported. Matches are sorted.
- A file that includes itself is a cycle. A chain deeper than five is a separate depth error.

## Tokens and paths

`%` tokens (`%%`, `%d`, `%h`, `%i`, `%l`, `%L`, `%n`, `%p`, `%r`, `%u`) are expanded during resolution, with whatever context is known by then. `Include` paths and `HostName` are expanded; `User` and `Port` keep the text as written. An unknown token stays literal. A user or port that is not yet known expands to an empty string.

`IdentityFile`, `IdentityAgent`, `ProxyJump` and `ProxyCommand` are kept as written; token expansion for them is not done here. `~user` paths are not supported.

## ProxyJump chains

`ProxyJump` is a comma-separated list of `[user@]host[:port]` hops. A hop that names an alias is resolved like any host, and parts written in the hop override the alias's values. A hop that names no alias is used as a host name. A hop that cannot be read is a diagnostic, never a silent skip.

Expansion, cycle detection and the depth limit (`ssh.jump_max_depth`) live in this crate. Connecting through the chain is the job of `emuterra-core`.

## Unsupported directives

Directives that are recognised but not implemented (`ProxyCommand`, `LocalCommand` and `PermitLocalCommand`) are reported, and a connection to a host that sets one is refused before dialing. One table lists them, and the resolver, diagnostics and command line all read it. See [security](security.md#directives-that-are-not-honoured).

## Origins

Every resolved value carries its origin: file, line and block. Keys are lower-cased when recorded, so `HostName` and `hostname` are one key. `emt show` and the window display the origin, which tells a user which line decided a value.

## Diagnostics

| Kind | Meaning |
|---|---|
| Unknown directive | Not an OpenSSH directive |
| Bad value | The value does not fit the type |
| Missing include | An included file does not exist |
| Include cycle | A file includes itself |
| Include depth | The chain is too deep |
| Unsupported match | A `Match` condition that is not evaluated |
| Unreadable file | No read permission |
| Unterminated quote | A quote without an end |
| Empty pattern | `Host` without a pattern |
| Unsupported authentication method | A method in `PreferredAuthentications` that is not implemented |

Diagnostics cover included files too, and carry the real file and line; an unknown line is `null` in JSON. `emuterra-session` collects them once for both `emt validate` and **Tools** → **SSH config diagnostics…**, so the two cannot disagree. The command output is a stable contract for scripts.

## Testing changes

Compare behaviour with `ssh -G` on the same fixture rather than with your reading of the manual. Use fixtures with fictional names. A test against your own configuration is optional and ignored by default.

## See also

- [Settings and bookmarks](settings.md)
- [Security model](security.md)
- [Command reference](../reference/cli.md)
