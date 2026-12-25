# Contributing to Emuterra

Thank you for helping. This page covers problem reports, suggestions and changes.

## Report a problem

1. Search the [existing issues](https://github.com/nik-dev-ops/emuterra/issues).
2. Update to the latest release and check that the problem is still there.
3. Open a bug report. Include the output of `emt --version`, your operating
   system, the steps, what you expected and what happened.

Remove host names, user names, addresses and keys from anything you attach. Report
security problems privately; see [SECURITY.md](SECURITY.md).

## Suggest a change

Open a feature request that describes the task you want to do, not only the
solution. Discuss larger changes in an issue before you write code.

## Set up the project

[Building from source](docs/contributing/building.md) lists the tools for Windows
and Linux. The [architecture overview](docs/architecture/README.md) explains which
crate owns what.

## Make a change

1. Create a branch from `main`.
2. Write a test that fails without your change.
3. Make the change, and keep it to one purpose.
4. Update the documentation in the same pull request. Follow
   [Writing documentation](docs/contributing/documentation.md).
5. Add a line under **Unreleased** in [CHANGELOG.md](CHANGELOG.md) if a user can
   notice the change.
6. Commit, then run every check:

   ```sh
   bash ci/gate.sh
   ```

   On Windows, run it from Git Bash. It also needs Python 3, `cargo-deny` and Docker,
   which runs the Linux lint on the committed files.

7. Open a pull request that says what changed, why, and how you tested it.

## Project rules

- **Formatting and lints:** `cargo fmt --all --check` and
  `cargo clippy --workspace --all-targets --features emuterra-cli/trust,emuterra-cli/ai -- -D warnings`
  are clean on Windows and Linux.
- **One core:** a feature lives in a crate without a GUI dependency and is
  reachable from the command line as well as the window.
- **Settings, not constants:** limits, timeouts, colours and shortcuts are settings
  with one documented default.
- **Secrets:** a password or key is held in the `Secret` type, and never logged,
  printed or serialised.
- **`unsafe`:** only with a `// SAFETY:` comment that states the invariant.
- **Interface text:** goes through the catalogues in `assets/i18n/`, in English and
  Serbian.
- **Examples:** use fictional names and documentation addresses such as
  `192.0.2.10`.
- **Commits:** small, with a
  [Conventional Commits](https://www.conventionalcommits.org/) subject, for example
  `fix(sftp): keep the queue after a reconnect`.

## License of contributions

Emuterra is licensed under the [GNU GPL, version 3 or later](LICENSE). By opening a
pull request you agree that your contribution is available under the same terms, and
you confirm that you have the right to submit it.

## Conduct

Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).
