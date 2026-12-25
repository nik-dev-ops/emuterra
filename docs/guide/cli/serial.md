# The serial console

Use serial ports from the command line: list them, open a terminal, send a file or read an answer.

## The serial console — `emt serial`

### The ports — `emt serial ls`

```console
$ emt serial ls
NAME             KIND        PATH
ttyUSB0          usb         /dev/ttyUSB0
ttyS0            builtin     /dev/ttyS0
```

The list comes from the system (`/dev`, or the Windows registry). A non-empty `serial.ports` setting replaces it, for ports a driver hides. Kinds are `configured` (from `serial.ports`), `usb` (`ttyUSB*`, `ttyACM*`) and `builtin` (`ttyS*`). `--json` returns `ports` with `name`, `path` and `kind`.

### The terminal — `emt serial open`

```console
$ emt serial open /dev/ttyUSB0
serial: /dev/ttyUSB0 115200 8N1
serial: press Enter, then `~.` to detach
```

The terminal is in raw mode until you detach. To detach, type `Enter`, `~`, `.` on a line of its own.

The line settings come from `serial.baud`, `serial.parity`, `serial.data_bits`, `serial.stop_bits` and `serial.flow_control`.

A name from `serial_profiles.toml` (beside `bookmarks.toml`) opens that profile. Anything else is treated as a port path.

To log the session, use the same keys as the window: `serial.log_enabled`, `serial.log_path` and `serial.log_format`.

```toml
[serial]
log_enabled = true
log_format = "timestamped"
```

Logging is off by default. `raw` writes bytes as received; `timestamped` writes one stamped line per received line. Log errors are reported on standard error and the session continues.

### The scripted doors — `send` and `recv`

`send` writes a file's bytes unchanged: no modem protocol and no line endings.

```bash
emt serial send /dev/ttyUSB0 frame.bin
```

`recv` writes received bytes to standard output; notes go to standard error.

```bash
emt serial recv /dev/ttyUSB0 --timeout 5 --until OK
```

| Flag | Meaning |
|---|---|
| `--until TEXT` | Stop as soon as the text arrives (it is included) |
| `--timeout S` | Limit the whole read, in seconds (unlike the global `--timeout`, which is milliseconds) |

Without both, `recv` reads until `Ctrl+C`.

A port that does not exist exits `5` and names the device.

## See also

- [The serial console](../serial-console.md)
- [The command line](../cli.md)
