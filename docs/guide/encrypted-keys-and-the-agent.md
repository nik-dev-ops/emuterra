# Encrypted keys and the SSH agent

How Emuterra asks for a key's passphrase, and when it uses or forwards your SSH agent.

## Unlock an encrypted key

When a configured key is encrypted, the dialog **Unlock the key with its passphrase** shows the key file, its `SHA256:` fingerprint and the attempts left (`NumberOfPasswordPrompts`). Type the passphrase and press **Unlock**.

A wrong passphrase reopens the dialog with the reason. When attempts run out, the connection fails with *Passphrase for …: the passphrase was refused after 3 attempt(s)*.

**Remember the passphrase** appears only when `ssh.password_policy` allows it; `ssh.save_passwords = false` means never. The passphrase is stored, only after it opened the key, under the key's fingerprint:

```text
v1/passphrase:SHA256:…
```

So a moved key still finds its passphrase, and a replaced key does not reuse the old one.

List or remove stored entries:

```sh
emt secret ls
emt secret rm v1/passphrase:SHA256:…
```

`emt key install` and `key rotate` also read a passphrase from the terminal, or from a pipe with `--stdin`. Values are never printed, except by [`secret get --reveal`](cli/keys-and-secrets.md#secret-get--one-value-on-request).

## Add keys to the agent

In the window, `AddKeysToAgent` in your SSH config controls what happens after a successful login with a key file:

| Value | Effect |
|---|---|
| `no` or absent | nothing is added |
| `yes` | the key is added |
| `confirm` | added; the agent asks before every use |
| `ask` | Emuterra asks first; **Cancel** is the default |

A key that has a passphrase is not added. `emt` commands never add keys.

## Forward your agent

Forwarding lets programs on the remote host ask your agent to sign anything, for as long as the session lasts. Only the window forwards the agent. Both the host's config and `ssh.forward_agent` must allow it.

| Config `ForwardAgent` | `ssh.forward_agent` | Result |
|---|---|---|
| `no` | any | not forwarded |
| any | `no` | not forwarded |
| `yes` | `yes` | forwarded without asking |
| `yes` or `ask` | `ask` | you are asked |
| `ask` | `yes` | you are asked |

The dialog **Forward your agent to web-1?** defaults to **Cancel**; only **Forward the agent** agrees.

Emuterra uses an agent only when the `SSH_AUTH_SOCK` variable is set. On Linux it names the agent's socket. On Windows Emuterra then connects to `\\.\pipe\openssh-ssh-agent`, so set the variable (to any value) to use the OpenSSH agent. Without an agent the session continues, and forwarding requests are refused.

## Limits

- With `IdentitiesOnly yes`, the agent's keys are not tried at login.
- The window does not list the agent's keys. The host panel only marks a configured key that the agent holds.

## See also

- [Security](../architecture/security.md)
- [Command line: keys and secrets](cli/keys-and-secrets.md)
