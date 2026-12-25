# Emuterra

**A native SSH terminal for Windows and Linux: sessions, file transfer, tunnels and keys in one fast window, with a command line for everything.**

[Download](https://github.com/nik-dev-ops/emuterra/releases) ·
[Get started](docs/guide/getting-started.md) ·
[Documentation](docs/README.md) ·
[Changelog](CHANGELOG.md)

![The session tree and a terminal with a search open over a highlighted log](docs/images/main-window.png)

> Emuterra is a pre-release. It is ready to try, and not yet recommended as your
> only terminal for production work.

## Why Emuterra

- **Open source.** Free to use, study, change and share under the
  [GNU GPL](LICENSE).
- **Fast and light.** Written in Rust and drawn on the GPU, with no browser engine
  and no runtime to install. Old scrollback is compressed, and very long scrollback
  moves to disk. Start-up time, memory and speed have
  [published limits](docs/budgets.md).
- **One window for the whole job.** Terminal, file browser, transfers, tunnels,
  key management and server-wide commands share one connection and one sign-in.
- **Configurable.** Colours, fonts, shortcuts, limits and timeouts are
  [settings](docs/guide/settings-reference.md). Change them in the window, in one
  text file or from the command line.
- **The same power in a script.** The window and the `emt` command use the
  same core.
- **Works with what you have.** Use the hosts in your `~/.ssh/config`, or import
  them from PuTTY, Remote Desktop Manager, SecureCRT or CSV.

## Features

| Area | What you get |
|---|---|
| **Terminal** | GPU rendering, 256 colours and truecolour, reflow, scrollback search, inline images, clickable links, syntax highlighting for logs, shells, SQL, Perl and network gear |
| **Sessions** | Local shells, SSH and serial consoles in tabs and split panes, typing into many sessions at once, layouts that survive a restart |
| **Hosts** | A tree with folders, import from `~/.ssh/config`, PuTTY, Remote Desktop Manager, SecureCRT and CSV, reusable session presets |
| **Files** | An SFTP side panel, a two-pane file manager, a transfer queue with resume, folder comparison and sync |
| **Tunnels** | Local, remote and dynamic (SOCKS) forwarding, saved and started by name |
| **Automation** | Run one command on many hosts, record and play macros, a scriptable command line |
| **Keys and passwords** | The system keychain or an encrypted vault, key generation, safe key rotation, management of the keys a server accepts |
| **Assistant (optional)** | Command suggestions that you approve, and an MCP server so an agent can work in a session you control |

![The file manager with a local and a remote pane and the transfer queue](docs/images/files.png)

## Install

Download a package from the [releases page](https://github.com/nik-dev-ops/emuterra/releases).

| Platform | Package |
|---|---|
| Windows 10 and 11, x64 | `emuterra-<version>-setup.exe`, or the portable `.zip` |
| Debian and Ubuntu, x64 | `emuterra-<version>-linux-x64.deb` |
| Other Linux, x64 | `.tar.gz`, or the portable `.zip` |

[Installing](docs/guide/installing.md) covers requirements, silent installation,
checksums and removal. To build it yourself, see
[Building from source](docs/contributing/building.md).

## Quick start

1. Start **Emuterra**. It opens with a local shell.
2. Choose hosts to import from your `~/.ssh/config`, or type `user@host` into
   **Quick connect**.
3. Double-click a host to connect.

The same from a shell:

```sh
emt hosts                      # list the hosts in ~/.ssh/config
emt show web-1                 # every value, and the file and line it comes from
emt import web-1 db-1          # add hosts to the session tree
emt ssh web-1                  # connect in the current terminal
```

Next: [Getting started](docs/guide/getting-started.md) and
[Using the terminal](docs/guide/using-the-terminal.md).

## Documentation

| | |
|---|---|
| [User guide](docs/guide/README.md) | Tasks, from the first connection to key rotation |
| [Command-line reference](docs/reference/cli.md) | Every command, option and exit code |
| [Settings reference](docs/guide/settings-reference.md) | Every setting, its default and its range |
| [Architecture](docs/architecture/README.md) | How Emuterra is built, and why |
| [Security model](docs/architecture/security.md) | What is protected, how, and the known limits |

## Contributing

Contributions are welcome: bug reports, ideas, documentation, translations and
code. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to report a problem, build the
project and propose a change. For help, see [SUPPORT.md](SUPPORT.md).

## Security

Please report vulnerabilities privately, as described in [SECURITY.md](SECURITY.md).

## License

Emuterra is free and open-source software under the
[GNU General Public License](LICENSE), version 3 or later. You may use, study,
change and share it; a changed version that you share must stay under the same
license. It comes with no warranty.

Bundled fonts, icons and libraries keep their own licenses, listed in
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
