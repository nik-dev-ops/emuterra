# Security policy

## Supported versions

Security fixes go into the latest release. Older pre-releases are not updated.

## Report a vulnerability

Do not open a public issue. Use
[private vulnerability reporting](https://github.com/nik-dev-ops/emuterra/security/advisories/new)
and include:

- the version (`emt --version`) and the operating system;
- the steps or a proof of concept;
- what an attacker gains.

Leave out real credentials, host names and private keys. You will be told when the
report is confirmed, and credited in the release notes unless you prefer otherwise.
Please allow time for a fix before you publish details.

## Verify a download

Every release has a `SHA256SUMS` file, and a signed release also has its minisign
signature, `SHA256SUMS.minisig`. See [Installing](docs/guide/installing.md) for the
commands.

## How Emuterra protects you

The [security model](docs/architecture/security.md) describes host-key checks,
password storage, file permissions and the known limits.
