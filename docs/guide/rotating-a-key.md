# Rotate or install a key

Give a host a new private key, proven to work before the old one is removed. The old key leaves the server only after the new one has authenticated on a second, separate connection. Your `~/.ssh/config` is never edited; the new key is recorded in the host's bookmark.

## Prerequisites

- A bookmark for the host (`emt import <alias>`).
- For rotation, a private key to replace. A host that uses a password needs an [install](#installing-a-key-on-a-password-host) instead.

## Rotate a key

In the window:

1. Right-click the host and choose **Rotate key…**, or use the host panel. A host without a key shows **Install key…** instead.
2. In the **Key** row, type `group`, `host` or a key file path, or use **Browse…** (it opens in the folder of your SSH config). A `.pub` file selects the private key next to it; a file that is not a private key is refused. Empty uses the default shown under the row.
3. Press **Rotate**, the default button.

Expand **What happens, step by step** to read the steps before you start.

The run can ask for a password, a passphrase or a host key; the question shows over the panel. If you close the panel, the run goes on and a notice says how it ended. Choose **Rotate key…** on the host again to see it. The same applies to **Install key…**.

From the shell:

```sh
emt key rotate web-1
```

| Option | Effect |
|---|---|
| `--keep-old` | leave the old key on the server |
| `--type ed25519\|rsa-4096\|ecdsa-p256` | key type (default `ssh.keygen_type`) |
| `--key group\|host\|<file>` | which key the host moves to |
| `--json` | machine-readable result |

Progress goes to stderr and the result to stdout.

## The five steps

| # | Step | What it does |
|---|---|---|
| 1 | generate | writes a new private key beside your config, mode `0600` |
| 2 | append | adds the new public key to the server's `authorized_keys` |
| 3 | verify | logs in on a second connection with the new key only |
| 4 | remove old | removes the old public key, only if step 3 succeeded |
| 5 | point at | sets the bookmark's `IdentityFile` to the new key |

Steps 2 and 4 replace `authorized_keys` only when the new file arrived whole. If the connection is lost during a write, the file stays as it was. A symbolic link stays a link, and its target is written.

The old private key is renamed `<name>.retired-<date>`, not deleted. It keeps its name when something else can still use it, and the result says what:

- you keep it on the server;
- another bookmark points at it;
- a folder chose it as the key of its hosts;
- any `IdentityFile` in your SSH config names it, included files and `Host *` too, the rotated host's own block as well;
- it has one of OpenSSH's default names, such as `id_ed25519` or `id_rsa`, which every host without an `IdentityFile` uses;
- the SSH config or the bookmarks cannot be read.

## If a step fails

The message names the step and both states.

| Failed at | Server holds | Local files | What to do |
|---|---|---|---|
| generate | the old key | nothing new | try again |
| append | the old key, maybe the new one | the new private key, if one was generated | connect with the old key; try again |
| verify | both keys | the new private key, if one was generated | the old key still works; fix the cause and retry |
| remove old | the new key, possibly the old one too | old and new private keys | the new key is proven; fix the cause, then remove the old line with [Server keys](server-keys.md) |
| point at | the new key, and the old one too with `--keep-old` | old and new private keys; bookmark unchanged | point the bookmark at the new key |

| Exit code | Meaning |
|---|---|
| `0` | finished |
| `1` | stopped for another reason |
| `2` | bad command line, or refused (install on a host that has a key, rotation of one that has none, chosen key already in use) |
| `3` | the server refused the new key |
| `4` | the server could not be reached |
| `5` | no such host or no bookmark |
| `8` | the SSH config or the bookmarks cannot be read |

## Installing a key on a password host

```sh
emt key install web-1
```

It generates a key (or reuses the folder's key), appends it using the password, verifies it with the new key alone, skips the removal step and updates the bookmark. Your password keeps working; disabling password logins on the server is up to you. If verification fails, the bookmark is unchanged.

The saved password is used first; otherwise you are asked. Save it with `emt secret set web-1` to avoid the question. Without a terminal, add `--stdin`, or the command exits `2`. `--remember` stores the typed password; without it `ssh.password_policy` decides.

An install on a host that already has a key is refused (exit `2`), unless that key is the one it would install, in which case nothing changes.

## One key per group

With `ssh.key_scope = group` (the default), the hosts **directly** in one sidebar folder share one key, `<ssh config directory>/group-<folder-path>_<type>`. The first run generates it and later runs reuse it. Subfolders have their own key: host in `B/C` does not use `B`'s. A bookmark's folder is its full path (`group = "B/C"`).

The key for a host is the first of:

1. this run's choice (`--key` or the **Key** row); `group` means the folder's key;
2. the folder's chosen key;
3. the folder's generated key, when `ssh.key_scope = group`;
4. the host's own key, `<host>_<type>_<date>`, when `ssh.key_scope = host` or the host has no folder.

Set a folder's choice with **Folder key…** on the folder, or:

```sh
emt key folder WEB                          # show
emt key folder WEB --set ~/.ssh/team_ed25519
emt key folder WEB --generate               # generated, even under ssh.key_scope = host
emt key folder WEB --clear                  # back to the default
```

Rotating a shared key creates a new generation (`group-web_ed25519-2`, `-3`, …). The old private key is retired only when nothing else can still use it, as above.

## Rotating a whole group

Right-click a folder and choose **Rotate keys in group…** (or **Install key in group…** when no host has a key), or use **Keys in group…** in the host manager. The panel lists the folder's direct hosts as `not done`, `running`, `done` or `failed`. **Run** acts on the ticked host, or on the next one that is not done. There is no run-all: one host runs at a time. A failed host can be run again.

```sh
emt key status --group WEB
```

It lists the same rows; run `emt key rotate` or `install` per host. A folder with no direct host exits `5`.

## Generate a key for yourself

**Tools → Generate key…** or:

```sh
emt key generate ~/.ssh/id_ed25519
```

The window's dialog starts with the key type in `ssh.keygen_type`. The passphrase is typed twice. An existing file is never overwritten and the private key gets mode `0600`. The command takes a passphrase only from the terminal, or with `--stdin`; `--no-passphrase` makes a key without one. See [the CLI](cli/keys-and-secrets.md#make-a-key-of-your-own--emt-key-generate).

## Limits

- Keys made by a rotation or install have no passphrase.
- There is no way to re-add an old key; use `--keep-old` if you want to keep it on the server.

## See also

- [Server keys](server-keys.md)
- [Encrypted keys and the agent](encrypted-keys-and-the-agent.md)
