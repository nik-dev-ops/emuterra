# Keys, passwords and secrets

Manage SSH keys, host keys, saved passwords and the encrypted vault.

## Rotate a key — `emt key rotate`

Replaces a host's private key. The new public key is added to the server and tested on a separate connection before the old one is removed. The host needs a bookmark (import it first).

```bash
emt key rotate web-1
```

The five steps (generate, append, verify, remove old, point the bookmark) print on standard error; the result prints on standard output. The old private key file is renamed to `<name>.retired-<date>`, never deleted. It also keeps its name in these cases:

- you keep the old key on the server;
- another bookmark or a folder still uses it;
- the SSH config names it, or it has a default name such as `id_ed25519`;
- Emuterra cannot read who else uses it.

The result says why, and `--json` carries it in `old_key_kept_for`. `~/.ssh/config` is never edited. If the connection is lost while `authorized_keys` is written, the file on the server stays unchanged.

| Flag | Meaning |
|---|---|
| `--keep-old` | Leave the old key on the server |
| `--type ed25519\|rsa-4096\|ecdsa-p256` | Key type; default `ssh.keygen_type` |
| `--key group\|host\|FILE` | The folder's key, a key of its own, or an existing file. Default: the folder's choice, then `ssh.key_scope` |
| `--remember` | Save the password if asked |
| `--stdin` | Read secrets from a pipe |

| Code | Meaning |
|---|---|
| `2` | Unknown type, or no key to rotate (use `key install`) |
| `3` | The server refused the new key |
| `4` | The server is unreachable |
| `5` | Not a config host, or no bookmark |

A failure names the step and says what the server and your files hold. See [rotating a key](../rotating-a-key.md).

## Install a key on a password host — `emt key install`

Like `ssh-copy-id`: gives a host without a key a new one, using password sign-in. The password stays valid.

```bash
emt secret set web-2     # optional: otherwise you are asked
emt key install web-2
```

`--type`, `--key`, `--remember` and `--stdin` work as for `rotate`. A host that already has a key exits `2`. See [installing a key](../rotating-a-key.md#installing-a-key-on-a-password-host).

## Make a key of your own — `emt key generate`

Writes a private key and a `.pub` file beside it, by default `~/.ssh/id_<type>`.

```console
$ emt key generate
Passphrase:
Passphrase again:
private key:  /home/user/.ssh/id_ed25519
public key:   /home/user/.ssh/id_ed25519.pub
fingerprint:  SHA256:…
```

| Flag | Meaning |
|---|---|
| `--type` | Key type (as for `rotate`) |
| `--comment` | Public key comment (default `user@host`) |
| `--no-passphrase` | Create an unencrypted key |
| `--stdin` | Read the passphrase from a pipe |
| `--json` | Print paths and fingerprint |

The passphrase is typed hidden and twice; it cannot be given on the command line, and an empty one is refused. Existing files are never overwritten (exit `8`).

## When the CLI asks for a password

1. A saved password is used without a prompt.
2. Otherwise you are asked on the terminal, with host, port, user and attempts left.
3. After a refused password, the question says *wrong password*.

Without a terminal and without `--stdin`, the command does not prompt. It tells you to run `emt password set HOST` or to use `--stdin`. The `key` commands exit `2`.

Whether a typed password is saved follows `ssh.password_policy`: `always` saves, `ask` does not unless you pass `--remember`, `never` does not offer it. `ssh.save_passwords = false` means `never`. A bookmark added with `--no-password-save` never saves.

Hidden input uses the terminal's echo control; if the terminal cannot hide typing, the command refuses to read. With `--stdin`, the secret is visible to whatever produces the pipe.

```bash
printf 'the-master-password\n' | emt key install web-2 --stdin
```

## When the server asks a question of its own (keyboard-interactive)

Prompts such as two-factor codes are shown as the server sends them, hidden when the server asks. Without a terminal or `--stdin`, the command does not prompt.

### What the command line remembers, and what it says about it

One-time codes are never saved. This applies to prompts such as `Verification code:`, `OTP:`, `Token:`, `PIN:`, `Passcode:`, `Kod za verifikaciju:` and similar. In a password plus code exchange, only the password is kept.

After sign-in, a note on standard error says where a password was stored, or why it was not (policy `never`, host key confirmed in this same connection, or the store refused). It never contains the password.

## A folder's hosts and its key — `key status`, `key folder`

```bash
emt key status --group WEB           # one row per host directly in WEB
emt key status --group WEB --json
emt key folder WEB                   # the folder's chosen key
emt key folder WEB --set ~/.ssh/team_ed25519
emt key folder WEB --generate
emt key folder WEB --clear
```

Name a folder by its full path (`B/C`). There is no batch mode: run `key install` or `key rotate` per host. An empty folder or a missing `--set` file exits `5`. See [rotating a group](../rotating-a-key.md#rotating-a-whole-group).

## What a server accepts — `key remote`

```bash
emt key remote list web-1
emt key remote list web-1 --all-users --json    # as root
emt key remote add web-1 --line 'ssh-ed25519 AAAA... laptop@example'
emt key remote add web-1 --vault id_ed25519 --options 'from="192.0.2.0/24"' --dry-run
emt key remote remove web-1 --fingerprint SHA256:...
emt key remote add --group WEB --key ~/.ssh/team.pub --dry-run
emt key remote list --group WEB --user deploy --json
```

Only the chosen lines of `authorized_keys` change, and an existing file is backed up first. A removal that could lock you out of the account you connect as is refused (`--allow-empty` lets you remove its last key). With `--group`, `--user` targets that account on every host where you connect as that user or as root. Hosts that cannot do it are skipped (`needs-root`, `no-such-account`); accounts are never created. See the [full reference](../../reference/cli/keys-and-secrets.md#emt-key-remote-list).

## The host keys — `known-hosts`

```console
$ emt known-hosts ls
  FILE:LINE                  HOST     KEY TYPE     FINGERPRINT   MARKER
  ~/.ssh/known_hosts:2       web-1    ssh-ed25519  SHA256:…      —
  ~/.ssh/known_hosts:4       old-1    ssh-ed25519  SHA256:…      @revoked
```

`ls NAME` shows entries for one alias or host name. `--file` reads another file. Hashed entries show as `|1|… (hashed)`.

### Take an entry out

```bash
emt known-hosts rm web-1
```

Only matching lines are removed; comments and line endings stay. A missing entry exits `5`. Global files such as `/etc/ssh/ssh_known_hosts` are never changed unless you name them with `--file`.

### Put an entry in

Get the fingerprint from the server itself (`ssh-keygen -l -f /etc/ssh/ssh_host_ed25519_key.pub`) or your provider, then:

```bash
emt known-hosts add web-1 --accept-fingerprint SHA256:…
```

No credential is sent. A different offered fingerprint writes nothing and exits `8`. If a different key of the same type is already recorded, you see `HOST KEY CHANGED … this can be an attack` and exit `8`. After verifying with the server's owner, add `--replace` to remove the old line. A missing `~/.ssh` is created (`0700`, file `0600`).

## The stored secrets — `secret`

Secrets are in the system keyring, or in [the vault](#the-vault--vault). `password` and `pw` are aliases of `secret`.

| Kind | Key | Holds |
|---|---|---|
| `password` | `v1/user@host:port` | A host password |
| `passphrase` | `v1/passphrase:SHA256:…` | A private key passphrase, found by fingerprint, so it follows a moved key but not a rotated one |

```bash
emt secret ls                                 # keys and kinds, never values
emt secret rm web-1                           # alias or key
emt secret rm v1/deploy@192.0.2.10:22
```

A missing key exits `5`; an unavailable store exits `8` with the store's reason.

### `secret set` — putting a password in the store

```console
$ emt secret set web-1
Password for v1/deploy@192.0.2.10:2222:
✓ the password for v1/deploy@192.0.2.10:2222 was saved in the system keychain
```

Typing is hidden. A password on the command line is refused, a pipe needs `--stdin`, and an empty password is refused.

### `secret unlock` — which store is in use

Prints the store, its path and whether it opened. The unlock lasts for this command only.

### `secret get` — one value, on request

```bash
emt secret get web-1 --reveal > secret.txt
```

- `--reveal` is required; without it the command exits `2`.
- The value goes only to standard output, without a newline.
- On a terminal, a warning says the value stays in the scrollback.
- `--reveal` cannot be combined with `--json`.

To give a password to another program, prefer `askpass`.

## The `askpass` program — `emt askpass`

OpenSSH can ask its questions through Emuterra. `SSH_ASKPASS` must name a program that takes the question as its only argument, so create a small wrapper (Linux):

```bash
printf '#!/bin/sh\nexec emt askpass "$@"\n' > ~/emt-askpass
chmod +x ~/emt-askpass
SSH_ASKPASS=~/emt-askpass SSH_ASKPASS_REQUIRE=prefer ssh web-1
```

The question appears in a masked panel in the running window, or else on the terminal with hidden input. The answer goes only to the asking program.

- Standard output on a terminal is refused (exit `2`).
- With no window and no terminal, nothing is printed (exit `1`).
- A saved password is never used to answer.
- `SSH_ASKPASS_PROMPT=confirm` asks yes or no: exit `0` is yes, `1` is no.

## The vault — `vault`

Use the vault where there is no system keyring, such as headless Linux. It is an encrypted file (Argon2id and XChaCha20-Poly1305), `vault.dat` in the configuration directory by default (`%APPDATA%\emuterra` on Windows, `~/.config/emuterra` on Linux; `--vault` changes it), with its own master password.

```bash
emt config set secrets.backend vault
```

| `secrets.backend` | Meaning |
|---|---|
| `auto` (default) | System keyring if it works, otherwise the vault |
| `keyring` | Always the keyring |
| `vault` | Always the vault |

When `auto` falls back, a message says so (`--verbose` shows the keyring's error). If there is no vault yet, create one.

| Command | Effect |
|---|---|
| `vault init` | Create the vault (asks twice; refuses an existing one). `--stdin` reads two lines |
| `vault status` | Path, existence and entry count. Without the password, entries show as locked (`"locked": true` in JSON) |
| `vault passwd` | Change the master password; every entry is re-encrypted |

Several running programs can share one vault: each sees what the others saved. If the master password is changed elsewhere, you are asked for it again.

### The master password, and the three refusals

It is read from the terminal. It is refused on the command line, from a pipe without `--stdin`, and when empty.

```bash
printf 'the-master-password\n' | emt secret ls --stdin
```

A `wrong master password` error can also mean the vault file was altered.

### The vault in the window

The window asks in a panel once per process and keeps the password in memory only.

### Remember the master password on this computer — `vault remember`, `vault forget`

Off by default. Useful for the portable copy, which never uses the system keyring.

```bash
emt vault remember
emt vault forget
```

In the window, use **Remember on this computer** in the password panel, or **Settings → Secrets → Remember the vault master password on this computer** (`secrets.vault.remember`). Turning it off forgets the password at once.

- **Windows:** sealed with DPAPI for your user, in `vault.remember` beside `vault.dat`.
- **Linux:** stored in your keyring; unavailable without one.
- It is used at every unlock, including scripts and after the idle lock (`secrets.vault.idle_lock_seconds`). Lock your computer when you leave.
- If the vault moves to another computer or user, its password changes elsewhere, or `vault.remember` is damaged, that file is deleted (never the vault) and you are asked again.
- Any program running as you can unseal the password. The master password still protects a copied vault elsewhere.

## See also

- [Rotating a key](../rotating-a-key.md)
- [Encrypted keys and the agent](../encrypted-keys-and-the-agent.md)
- [Security](../../architecture/security.md#askpass-a-password-another-program-asked-for)
