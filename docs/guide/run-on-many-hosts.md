# Run a command on many hosts

Run one command on many hosts at once and compare the results, from the window or with `emt run`.

## Run from the window

1. Open **Tools → Run on many hosts…** or press `Ctrl+Shift+X` (`ui.parallel_key`).
2. Fill in the form.
3. Check the preview, which lists each host and the exact command it will get.
4. Press **Run**. More than `parallel.confirm_above` hosts (default 10; `0` asks every time) need a second **Run**. If the hosts or the command change in between, you are asked again.

| Field | Meaning | Default |
|---|---|---|
| **Hosts** | aliases separated by spaces, or a query; **Choose…** picks saved hosts from a list | — |
| **Command** | the command | — |
| **Hosts at once** | concurrency | `parallel.default_parallel` |
| **Timeout** | per host, in ms; `0` means none | `parallel.default_timeout_ms` |
| **Stop the rest if one fails** | cancel queued and running tasks after the first failure | `parallel.kill_on_failure` |

Text with a `user:`, `group:`, `port:` or `host:` prefix is read as a whole sidebar query, for example `group:PROD user:deploy`. Commas are not separators: `web-1,db-1` is one (unknown) alias. An unknown name, or more than `parallel.max_hosts` hosts, refuses the run.

### Tokens

| Token | Replaced by |
|---|---|
| `%h` | host name |
| `%u` | user |
| `%p` | port |
| `%n` | alias |
| `%d` | directory |
| `%%` | a literal `%` |

Values are inserted verbatim, without quoting.

## Results

| View | Shows |
|---|---|
| **Table** | host, state, exit code, time and first line of output; click a row for all output |
| **Stream** | one block per host under `host$` |
| **Unified** | every line prefixed with its host |

If you close the panel while a run is going on, the run goes on. A notice says how many hosts succeeded and how many did not, and **Run on many hosts…** shows the run again.

**Cancel run** stops a running command. To rerun every host that did not succeed, press **Retry the failed rows**.

A run never asks for a host's password or key passphrase, or whether to trust a host key. It can ask for the vault's master password, over the panel. A host with an untrusted key or no saved password fails its row with the reason. A host with a `ProxyJump` is reached through it; a failed hop is named in the row.

## Run from the command line

`emt run` needs the `trust` feature (included in release builds).

```sh
emt run web-1 db-1 -- echo %h
emt run --group prod -J bastion -- uptime -p
```

`-J` / `--jump-host` replaces the configured `ProxyJump` for every host of the run.

| Option | Output |
|---|---|
| none | table |
| `--stream` | one block per host |
| `--unified` | host-prefixed lines in arrival order |
| `--json` | hosts, final commands, exit codes, times and output |
| `--csv` | one row per host, with a header |

Long output is cut, keeping head and tail, with a `… N bytes omitted …` marker and the count in exports. In CSV, cells starting with `=`, `+`, `-` or `@` are neutralised so spreadsheets do not read them as formulas.

See [Command line: run and exec](cli/run-and-exec.md).

## Settings

| Key | Controls |
|---|---|
| `parallel.default_parallel` | hosts at once |
| `parallel.default_timeout_ms` | per-host timeout |
| `parallel.kill_on_failure` | stop others after a failure |
| `parallel.collect_stdout` | keep output |
| `parallel.output_limit_bytes` | output cap per host |
| `parallel.max_hosts` | maximum hosts |
| `parallel.confirm_above` | second-**Run** threshold |
| `ui.parallel_key` | the dialog's chord |

## See also

- [Settings reference](settings-reference.md)
- [Managing hosts](managing-hosts.md#the-query-language)
