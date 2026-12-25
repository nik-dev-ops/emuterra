# Update Emuterra

Emuterra checks a server that you configure, verifies what it downloads against a signed manifest, and installs it at the next start. It rolls back a new build that does not start.

No update server is configured by default. Until you set `update.url`, Emuterra sends no request.

## Check and install

In the window, open **Help → Check for updates…**. The window only checks; installing is done on the command line:

```sh
emt update check       # read and verify the manifest; downloads nothing
emt update install     # download, verify and stage
emt update rollback    # settle an update whose first start did not finish
```

`emt update install` does not ask for confirmation. With no server configured, `check` and `install` print `no update server is configured` and exit `8`.

The **Check for updates** page shows one of these:

| Message | Meaning |
|---|---|
| *Updates are not configured — set update.url…* | `update.url` is empty |
| *Checking for updates…* | the check is running |
| *Cannot check for updates: <why>* | the download, signature or manifest failed |
| *You are up to date.* | nothing newer is available |
| *Version X is available.* | a newer version was found |
| *Version X is waiting for the next start.* | an update is staged |

## The check the program makes by itself

With a server configured, the window checks on start if `update.check_interval_h` hours have passed since the last check, including the first start. It then repeats at that interval while open. The time of the last attempt is stored in `updates/update-check` in the data directory.

A scheduled check never opens a window, writes to the status strip or installs anything. A found version waits in the update panel. A failure is logged and retried at the next interval.

The request is a `GET` of `<update.url>/<channel>/manifest.json`. It carries no version or platform. See [Security](../architecture/security.md).

To stop automatic checks, set `update.check = false`. A check you start yourself still runs. `update.check_interval_h` accepts 1 to 720.

## The settings

| Key | Default | Effect |
|---|---|---|
| `update.url` | `""` | base URL of the update server; empty means no requests |
| `update.channel` | `stable` | `stable` or `beta` |
| `update.check` | `true` | check automatically |
| `update.check_interval_h` | `24` | hours between automatic checks, 1–720 |
| `update.keep_previous` | `true` | keep the replaced version for rollback |

```sh
emt config set update.url https://updates.example.com/emuterra/
emt config set update.channel beta
```

The signature key is built into the program and is not a setting.

## How an update is applied

1. Fetch the manifest, verify its minisign signature, and compare version and channel.
2. Download to a `.part` file.
3. Check the size, then the SHA-256. A mismatch discards the file.
4. Move the file to `staged/<version>/`.
5. At the next start, swap it in and keep the old version in `previous/`.

The downloaded file replaces `emuterra-gui` as it is. Nothing is unpacked, and `emt` is not updated. The `manifest.json` that `ci/release.sh` writes points at the installer and the archive, which cannot be applied this way. A server must publish the `emuterra-gui` program itself.

The launcher, `emt launch [arguments]`, performs step 5. It starts `emuterra-gui` and waits up to 30 seconds for its first frame. If the new build exits or hangs before drawing, it restores the previous build and starts that once.

The Windows installer's window shortcut uses the launcher. Portable copies start `emuterra-gui` directly, so run `emt launch` to apply a staged update there.

`emt update rollback` cannot undo an update that has already started successfully.

## The manifest

A server publishes one `manifest.json` per channel.

```json
{
  "version": "1.2.0",
  "channel": "stable",
  "artefacts": [
    {
      "name": "x86_64-pc-windows-msvc",
      "sha256": "<64 hex digits>",
      "size": 17691690,
      "url": "https://updates.example.com/releases/1.2.0/emuterra-gui.exe"
    }
  ]
}
```

| Field | Rule |
|---|---|
| `version` | a pre-release such as `1.2.0-rc1` sorts below `1.2.0` |
| `channel` | `stable` or `beta`; any other value is refused. Pre-releases use `beta` |
| `minimum_version` | optional; absent means no constraint |
| `artefacts[].name` | Rust target triple; with no matching entry, nothing is offered |
| `artefacts[].url` | where the file is downloaded from |
| `artefacts[].size` | checked before hashing |
| `artefacts[].sha256` | required hash of the download |

Unknown fields are ignored.

## See also

- [Install Emuterra](installing.md)
- [Security](../architecture/security.md)
