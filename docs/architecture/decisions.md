# Technology decisions

The main technology choices, why they were made and what follows from them.

| Choice | Reason | Consequence |
|---|---|---|
| Rust workspace of small crates | Memory safety and clear boundaries between protocol, core and front ends | Each layer can be tested without the ones above it |
| One GUI-independent core | The window and the command line must behave the same | New product operations go into a core crate and get a command |
| No system OpenSSL, libssh2 or vcpkg | Reproducible builds on Windows and Linux | Cryptography comes from Rust crates, with AWS-LC where TLS or SSH needs it |
| `russh` for SSH | A Rust SSH implementation that builds everywhere | The library is isolated inside `emuterra-sshcore` |
| Own parser for SSH configuration | Users keep their existing `~/.ssh/config` | The file is read, never rewritten; unsupported directives are reported |
| Sans-IO state machines for transfers, tunnels and parallel runs | Timing-dependent behaviour must be testable | Drivers perform I/O and feed events and time back in |
| `vte` as tokenizer, own terminal state | Control over the grid, scrollback and reflow | Emulation behaviour is this project's to implement and test |
| `wgpu` renderer with a CPU fallback | Fast drawing, and a window on machines without a usable GPU | Two drawing paths, `wgpu` and `softbuffer`, must stay equivalent |
| `winit` and own widgets | One lightweight native window on both platforms | Dialogs, menus and text fields are part of the codebase |
| `fontdue`, `harfrust` and bundled fonts | No dependency on system font libraries | `harfrust` shapes ligatures; font fallback is limited |
| TOML files for settings and bookmarks | Readable, diffable and editable by hand | Writes are atomic and locked; the schema owns every default |
| OS keyring, with an encrypted vault as the alternative | Use the platform store where one exists, and still work without it | Secrets never go into settings or bookmark files |
| Local socket IPC with peer checks | Scripts and the assistant can drive a running window | Requests are versioned JSON frames; other users are refused |
| Signed updates (minisign) | An update must be verifiable without trusting the server | The public key is compiled into the build |

See also [Architecture](README.md) and [Security model](security.md).
