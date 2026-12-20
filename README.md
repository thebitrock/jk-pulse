# JK Pulse

Unofficial client, not affiliated with JK BMS / Jikong.

A desktop Bluetooth client for JK-BMS batteries (JK-PB family, the JK02 protocol) on Linux,
Windows and macOS. A command line now, a window later.

> **Pre-release, not verified on a device yet.** It can change a battery's settings. Start with
> the read-only commands (`scan`, `info`, `watch`, `get`) and keep `set` and `cmd` for a battery
> you can afford to experiment with. No warranty (MIT license).

## Usage

```
jkpulse scan                          the JK-BMS devices in range: name, RSSI, id
jkpulse keys                          every field key and command
jkpulse info NAME [--show-passcodes]  device info and settings, `key = value` per line
jkpulse watch NAME [--csv FILE]       a line per telemetry frame; connects and reconnects until
                                      Ctrl-C
jkpulse get NAME KEY...               the fields named
jkpulse set NAME KEY VALUE [--confirm KEY] [--service NAME]
                                      write one setting, then read it back
jkpulse cmd NAME KEY [VALUE] --service NAME
                                      send a command (`clock` with no VALUE: now)
```

- `NAME` is the device's advertised name or its id, as `scan` shows them; exactly one device must
  match, otherwise the command lists what it saw and does nothing. `info`, `get` and `watch` stop
  scanning as soon as the device is heard, so a second one with the same name may go unseen (use
  the id then); `set` and `cmd` listen the whole 20 s and refuse a name heard twice.
- `VALUE` takes `,` or `.` as the decimal point, and the unit may follow (`3,6` or `3.6V`).
- `--csv FILE` must be a new file: an existing one is refused, never overwritten.
- Passcodes stay masked except in `info --show-passcodes`.
- `info`, `get`, `set` and `cmd` try a failing connect up to 4 times, 2 s apart (a weak signal often
  kills the first seconds of a link); `watch` keeps trying until Ctrl-C. A `NAME` that matches no
  device or several ends any of them at once. A write is never sent before the link is up, so a
  retry cannot repeat one.
- The exit status is 0 only on success; for `set`: the BMS accepted the write and the value read
  back is the one written; for `cmd`: the BMS accepted it, and that answer is sure to be the
  command's (an acknowledgement carries no code, so after a request that got no answer in time
  the next one may be that request's: `cmd` then says so).

Guards on writes: a field marked Careful (and any write that carries a warning) needs
`--confirm KEY`, repeating the field's key; a Service field and every command need
`--service NAME`, the device's advertised name. Without the flag it needs, `set` and `cmd` show
what they would do and send nothing.

## Platforms

- **Linux:** works without root, with `bluetoothd` running. The program talks ATT itself over its
  own socket, because BlueZ's D-Bus GATT client shows no services of these modules.
- **macOS:** allow Bluetooth for the terminal you run it in (System Settings, Privacy & Security,
  Bluetooth). The id `scan` shows is a CoreBluetooth UUID, not an address. The binary is not signed
  or notarized: allow it once with `xattr -d com.apple.quarantine jkpulse`.
- **Windows:** nothing to note yet. The binary is not signed, so SmartScreen warns.

The Windows and macOS builds are made by CI and have not been run against a BMS yet.

## Download

[Releases](https://github.com/thebitrock/jk-pulse/releases): built by GitHub Actions from the tagged
source for Linux x86_64/arm64 (glibc 2.35 or newer), Windows x86_64 and macOS arm64/x86_64, with
`SHA256SUMS`.

## Build

`cargo build --release` (Rust stable). On Linux a C compiler is all it needs: libdbus is built
from its vendored source. Tests: `cargo test`.

Releases: push a tag `vX.Y.Z`; `.github/workflows/build.yml` tests and builds all targets and
publishes a pre-release only when every target succeeded.

## License

MIT, see [LICENSE](LICENSE).
