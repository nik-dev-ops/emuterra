# Import hosts from another program

Bring hosts from PuTTY, Remote Desktop Manager, SecureCRT, a CSV file or an Emuterra export into Emuterra. You choose which ones.

## Import in the window

1. Choose **Sessions → Import from another program…**.
2. Choose the **Program** (**PuTTY**, **Remote Desktop Manager**, **SecureCRT** or **CSV file**) and enter the **Path**. The path is typed; there is no file picker. PuTTY on Windows needs no path.
3. Press **Load**.
4. For CSV, check the column mapping and press **Apply mapping**.
5. Check the hosts and press **Import**. **Cancel** writes nothing.

| Program | Source read |
|---|---|
| PuTTY | Windows: registry `HKCU\Software\SimonTatham\PuTTY\Sessions`. Linux: `~/.putty/sessions` or the directory you name. Percent-encoded names are decoded. |
| Remote Desktop Manager | An `.rdm` (XML) file or the JSON export |
| SecureCRT | A session `.ini` file or the XML export of the session folder |
| CSV | The file, with your column mapping |

The list shows only hosts not imported yet, with **Select all in group**. Non-SSH sessions (such as telnet or RDP) are listed at the bottom with the reason they are skipped.

For CSV, map **Name**, **Host**, **Port**, **User** and **Group** to a 1-based column number or a header name. The mapping is guessed from the header row and shown with a preview. It is not remembered for the next import.

An Emuterra export cannot be imported in the window. Use `emt import --from emuterra <path>`.

## What is written

Unlike the [SSH config import](importing-hosts.md), each bookmark stores the values: host, port, user, private key and note. Importing a host twice changes nothing.

Data with no bookmark field goes into the note:

| Source | Note |
|---|---|
| PuTTY `ProxyHost`, `ProxyPort`, `ProxyMethod` | `proxy 192.0.2.1:3022 (PuTTY method 1, ssh)` |
| PuTTY host certificate authorities | `host CA <name>` |
| SecureCRT `Description` | The description |

Host CAs are not added to `known_hosts`; you are asked about the host key on first connect. Port forwarding and terminal settings are not imported.

## From the shell

```sh
emt import --from rdm ~/exports/hosts.rdm                  # list only
emt import --from rdm ~/exports/hosts.rdm --all
emt import --from rdm ~/exports/hosts.rdm web-1
emt import --from csv ~/hosts.csv --map host=2,port=3,user=4 --all
emt import --from putty 'C:\Program Files\PuTTY\sessions' --dry-run
```

The first argument after `--from <program>` is the path; the rest are host names. Nothing is written unless you name hosts or pass `--all`. `--dry-run` never writes. `--json` prints `source`, `path`, `candidates` and `skipped`.

| Exit code | Meaning |
|---|---|
| `0` | Imported, or nothing to do |
| `2` | Usage error (unknown program, bad mapping, unknown host); nothing written |
| `8` | File unreadable or invalid; the message gives file and line |

For Emuterra's own export files, see [Export sessions](exporting-sessions.md).

## See also

- [Import from the SSH config](importing-hosts.md)
- [Manage hosts](managing-hosts.md)
