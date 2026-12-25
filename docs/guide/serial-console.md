# Use the serial console

Open a serial device in a tab, save device settings as named profiles and log the session.

## Open a device

The sidebar's **Serial** section lists every profile (by name) and every port found on the machine whose path no profile names. On Windows a profile with `port = "COM3"` does not hide the detected `COM3` row. Double-click a row to open it in a new tab.

The status bar shows the device and line settings, for example `COM3 115200 8N1`, with a dot showing whether the port is open. If the device is unplugged, the tab and its history stay. The bar reports *The serial port COM3 is disconnected:* and the reason, and the pane offers **Reconnect** (or press `R`, `Enter` or `Space`). With `serial.auto_reconnect` on, the program also retries every `serial.reconnect_delay_ms` until the device is back.

Ports are detected from `/dev` (`ttyUSB*`, `ttyACM*`, and `ttyS*` with a device) on Linux and from the registry's `SERIALCOMM` list on Windows. On Linux, `serial.scan_usb = false` hides the `ttyUSB*` and `ttyACM*` ports. If `serial.ports` in `settings.toml` is not empty, it replaces detection.

From the shell, use `emt serial`; see [the CLI](cli/serial.md). `emt serial open` sends what you type as it is: it has no local echo, line mode or reconnect. Type `~.` at the start of a line to detach.

## Profiles

Write profiles by hand in `serial_profiles.toml`, beside `settings.toml`. Start the file with `schema = 1`. The window reads it whenever it rebuilds the sidebar, and `emt serial` reads it for each command.

| Platform | Path |
|---|---|
| Windows | `%APPDATA%\emuterra\serial_profiles.toml` |
| Linux | `~/.config/emuterra/serial_profiles.toml` |
| Portable copy | `<program>/data/config/serial_profiles.toml` |

```toml
schema = 1

[[profile]]
name = "switch-1"
port = "/dev/ttyUSB0"
baud = 9600
parity = "even"
data_bits = 7
stop_bits = 2
flow = "rts/cts"

[[profile]]
name = "ups"
port = "COM3"
```

| Key | Values | Setting used when absent | Default |
|---|---|---|---|
| `name` | unique | required | |
| `port` | `/dev/ttyUSB0`, `/dev/ttyACM0`, `COM3` | required | |
| `baud` | 50–4000000 bits per second | `serial.baud` | `115200` |
| `parity` | `none`, `even`, `odd` | `serial.parity` | `none` |
| `data_bits` | 5–8 | `serial.data_bits` | `8` |
| `stop_bits` | 1 or 2 | `serial.stop_bits` | `1` |
| `flow` | `none`, `rts/cts`, `xon/xoff` | `serial.flow_control` | `none` |

A number out of range is clamped. An unknown word such as `parity = "mark"` is treated as absent. Echo, line mode, logging and reconnect are not per-profile; set them in `settings.toml`.

A missing file means no profiles. A file that does not parse, or has no `schema` line, is renamed `serial_profiles.toml.bad-<timestamp>` and the error names it. A file with another schema number is refused and left in place.

## The log

Logging is off by default.

| Key | Meaning |
|---|---|
| `serial.log_enabled` | turn logging on |
| `serial.log_path` | file path; empty means `<config>/serial-<port>.log`, with characters that do not suit a file name replaced by `_` |
| `serial.log_format` | `raw` (bytes as received) or `timestamped` (one stamped line per line) |

The window and `emt serial open` write to the same file and append to it. A log that cannot be opened or stops is reported (in the status strip, or on stderr), and the session continues.

## See also

- [Command line: serial](cli/serial.md)
- [Settings reference](settings-reference.md)
