# Manage the keys a server accepts

See, add and remove the public keys in a server account's `authorized_keys`, for one host or a whole folder, without touching keys you did not pick.

## Open it

- **Window:** right-click a host and choose **Server keys…** (also in the host panel), or right-click a folder and choose **Server keys for this folder…**.
- **Command line:** `emt key remote list|add|remove HOST`, or `--group FOLDER`. Edits accept `--dry-run`.

The connection checks the host key and asks for a password or passphrase as a session does. In the window, the question appears over the panel.

## One host

**Keys accepted by `host`** lists each key's type, size, full fingerprint, comment and options such as `from=`, `command=` or `restrict`. Server text is cleaned of control characters and capped. Signed in as root, an **Account** selector lists every account that can log in or already has keys (up to `ssh.remote_keys_max_accounts`, default 500); other users see only their own.

| Note | Meaning |
|---|---|
| weak key | DSA, or RSA under 3072 bits |
| ECDSA P-256 | accepted, but worth replacing |
| expired | `expiry-time` is past |
| CA (trusts certificates) | a `cert-authority` line |
| this session's key / may be this session's key | the key this connection used; uncertain when an agent is used |
| your key: NAME | a key of this computer |
| not your key (`unknown` in the command line) | not a key of this computer |

### Add a key

Press **Add key…** and pick one of this computer's keys, a public key file (**Browse…**) or the clipboard (**Paste key**). Options such as `from="192.0.2.0/24"` are optional. As root, the form has its own **Account** selector. A private key, more than one line, or a key already accepted is refused.

### Remove keys

Check keys, or put the cursor on one, and press **Remove selected** (or `Delete`). The confirmation lists type, fingerprint, comment, account and host. **Cancel** is the default. All lines holding the same key are removed; other lines are unchanged.

- Removing the last key of your own account is refused until you tick **I have another way to log in**.
- Removing the key you are connected with is allowed only if a second connection with another of your keys, still in the file, succeeds first.

### What an edit does

1. Rereads the file. If it changed since you saw it, nothing is written and the list reloads.
2. Writes a backup beside it and keeps the newest `ssh.remote_keys_backups` (default 5).
3. Replaces the file atomically, and only when the new file arrived whole. A connection lost during the write leaves the old file. It then reads the file back; a mismatch restores the backup.
4. Reports the result: unchanged, changed and verified, restored, or unknown.

Keys: `Up`/`Down` move, `Space` checks, `Delete` removes, `Ctrl+C` copies the line, `Esc` goes back and then closes.

### Limits

- Symbolic links, files larger than 4 MiB and keys from `AuthorizedKeysCommand` are never edited.
- A key file outside the account's home can be edited only through a root connection.
- `sudo` is never used. Editing another account's file requires a root connection.
- Accounts are never created.

## A folder

**Server keys for this folder…** covers the hosts of the folder and its subfolders.

1. Choose **Add a key to every host** or **Remove a key from every host** (by fingerprint).
2. Choose the **Account**: *The account each host connects as* (default) or *Another account* with a valid name.
3. Press **Preview**. Nothing is written. Each row says for example *will add*, *already present*, *skipped: would lock out*, *skipped: needs root*, *skipped: no such account* or *unreachable*.
4. Press **Run**. Only the previewed plan runs; a host that changed since the preview is skipped, and one failure does not stop the others.

With another account, a root connection edits that account; a connection as that account acts as the default; any other host is skipped. Removing another account's last key shows a warning, not a refusal. A folder run from the command line asks nothing, so hosts that need a password must have one saved. In the window, questions appear over the panel.

## Command line

```sh
emt key remote list HOST [--user NAME | --all-users] [--json]
emt key remote add HOST (--key FILE | --vault NAME | --line TEXT) [--options TEXT] [--user NAME] [--dry-run]
emt key remote remove HOST --fingerprint SHA256:... [--user NAME] [--allow-empty] [--dry-run]
```

Use `--group FOLDER` instead of `HOST` for a folder. `--allow-empty` is the same as the confirmation tick box. Skipped hosts report `needs-root` or `no-such-account`; JSON adds `connected_as` and `warning`.

## See also

- [Rotate or install a key](rotating-a-key.md)
- [Command line: keys and secrets](cli/keys-and-secrets.md)
