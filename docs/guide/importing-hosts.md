# Import hosts from the SSH config

Add hosts from `~/.ssh/config` to the sidebar, choosing which ones.

## Import

1. Choose **Sessions → Import from SSH config…**, or press **Import…** in the [host manager](managing-hosts.md).
2. Press `Space` on each host you want. To check a whole folder, put the cursor on one of its rows and press **Select all in group**. Hosts without a folder have no group.
3. Press **Import**.

The list shows only hosts that are not imported yet, under their folder headers, with alias, `user@host:port` and `file:line`.

## What is written

One bookmark per host, in `bookmarks.toml` beside `settings.toml`. It stores only the alias and group, so the SSH config stays the source of the values. Importing a host twice changes nothing.

## From the shell

```sh
emt import web-1 db-1
emt import web-1 --group PROD
```

`--json` prints `path`, `imported` and `skipped`.

| Exit code | Meaning |
|---|---|
| `0` | Imported, or nothing to import |
| `2` | An alias is not a host of the config; nothing is written |

## Limits

- The bookmark uses the config's group; you cannot choose another during import.
- The checklist cannot remove imports. Delete the bookmark from the sidebar.

## See also

- [Import from another program](importing-from-other-programs.md)
- [Manage hosts](managing-hosts.md)
