# Renaming the product

One script changes the product name everywhere: crates, programs, environment
variables, the settings folder, installers, the desktop entry, interface text and
documentation. It can also change the displayed name and the command people type.

## Before you start

- Commit or discard your changes. The script refuses a dirty tree, except with `--dry-run`.
- Choose a technical name of 2 to 24 lower-case letters and digits, starting with a
  letter. The script refuses reserved names such as `core`, `std` and `test`.
- Check that the name is free as a trademark, a domain and a repository.

## The names

The current names are in the `[workspace.metadata.brand]` table of the root
[`Cargo.toml`](../../Cargo.toml):

| Key | Now | Meaning | Changed by |
|---|---|---|---|
| `name` | `emuterra` | Technical name: crates, paths, environment variables, settings folder | the first argument |
| `display` | `Emuterra` | The name people read in documentation and interface text | `--display` |
| `command` | `emt` | The command-line program | `--command` |

If you give a new name without `--display`, the display name is the new name. Without
`--command`, the command stays as it is. The command follows the same rules as the
name and must differ from it. The display name cannot contain quotes or backslashes.

To change only the display name or the command, pass the current `name` as the first
argument.

## Rename

1. Preview the change. The script prints how many files and paths would change, and
   writes nothing:

   ```sh
   python ci/rebrand.py newname --display "New Name" --command nn --dry-run
   ```

2. Run the same command without `--dry-run`. The script rewrites tracked text files,
   renames tracked paths, stages the result, updates the brand table, formats the
   code and refreshes the lock file. It needs `cargo`.
3. Build and test:

   ```sh
   cargo check --workspace --all-targets
   bash ci/test.sh
   ```

4. Review the changes and commit them.

A new name that is part of the current one is refused. Rename to a temporary name
first, then to the new one.

## Finish by hand

- **Icon:** replace the pictures in `assets/icons/` and `packaging/`.
- **Screenshots:** take the pictures in `docs/images/` again.
- **Repository:** rename the hosted repository. The links in the documentation
  already point to the new name.

## What is not migrated

A renamed program starts with an empty profile. Settings, bookmarks, the vault and
saved passwords stay under the old name. Rename the settings folder yourself to
keep settings and bookmarks; see [Configuration](../guide/configuration.md).

## See also

- [Building from source](building.md)
