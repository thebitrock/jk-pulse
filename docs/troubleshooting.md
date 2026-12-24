# JK Pulse: troubleshooting

[Українська](troubleshooting.uk.md) · [Which devices work](devices.md) · [Field reference](fields.md)

JK Pulse finds no battery, will not connect, or the link keeps dropping. Go from the top: the first
cause is the most common one.

## One connection at a time

A JK BMS takes **one** Bluetooth connection. While the JK phone app (or any other client, or a second
JK Pulse) is connected to it, the BMS stops advertising (seen on the bench module) and the search does not
show it. Close the
other client and search again. The other way round too: while JK Pulse is
connected, the JK app cannot connect.

## The search finds nothing

The window says so under the search, and `jkpulse scan` says `no JK-BMS seen`. Check, in this order:

1. The other client is closed (above).
2. The battery is on, and this computer is close to it: bring it closer.
3. Bluetooth is on in the system settings, and the computer has an adapter.
4. Your system's notes below.

## "Could not connect"

The Devices page says under the battery's row why the last connect failed. The usual reasons are in
words: the BMS is out of range or another program holds it, the adapter is off, there was no answer
in time, the link dropped. Any other reason is the system's own text, in English. (The Ukrainian
window translates the usual ones and keeps the system's text on the hover.)

Grey is a failure that may pass (not found in time, a timeout, a dropped link, a discovery that came
back empty): JK Pulse tries again by itself, after 3 s, 10 s, then every 30 s. Red is one that will not:
the module itself shows that this program cannot use it as it stands (an `FFE0` service with no
characteristic `FFE1`, or no `FFE1` to write with or to notify with), or the system says the adapter
does not support what is asked. JK Pulse then says so in words, with the system's own text under
them after "Details:" where it adds something, stops trying, and the battery shows Disconnected;
Connect tries once more. A battery that has connected since the window was opened is always retried. On the command line
`jkpulse` stops at such an error at once and prints the system's words, unless a link to the battery
opened in an earlier try of the same command (`watch` keeps trying after its first session).

## "The protocol of this BMS is not known"

JK Pulse tells the protocol from the device's own frames. When they do not agree, or name a protocol
it does not know, it reads the model and the versions and nothing more, and changes nothing: a value
read by the wrong protocol would be a wrong value. In the window only the Device page has something to
show, and `jkpulse info` prints the model, the versions and the reason.

Please tell us about such a BMS at <https://github.com/thebitrock/jk-pulse/issues>: the model, the
versions and the reason. Leave out its Bluetooth name and address: `jkpulse info` prints them in its
first line, "connecting to …".

## Linux

- `bluetoothd` must be running (`systemctl status bluetooth`) and the adapter on: `bluetoothctl show`
  says `Powered: yes`. No root is needed, and the window needs a desktop session (X11 or Wayland)
  with OpenGL.
- JK Pulse does not use BlueZ's D-Bus GATT client. With BlueZ 5.88 it connected to the bench module
  and listed **no services** for it, so JK Pulse speaks ATT itself over its own socket (a
  normal user may open it). It still needs `bluetoothd` for the adapter and for the search.
- **A link that drops in its first seconds** is a weak signal meeting a short timeout: the kernel opens
  a Bluetooth LE link with a supervision timeout of 420 ms, and the BMS asks for 5 s only about three
  seconds after the connection. Raising the default in `/etc/bluetooth/main.conf` may help the link
  through its first seconds:

  ```ini
  [LE]
  ConnectionSupervisionTimeout=500
  ```

  (500 is 5 s, in units of 10 ms), then restart `bluetoothd` (`sudo systemctl restart bluetooth`).
  JK Pulse also retries a failed connect or an early drop by itself.
- **A weak signal is the likely cause of drops.** The search list shows each battery's RSSI. On the
  bench a link at about −65 dBm held for a 75 s run without a drop; at about −86 dBm it did not hold. Bring the computer (or a
  USB Bluetooth adapter) closer to the battery.

## Windows

- The program is not signed, so SmartScreen warns: choose to run it anyway.
- Bluetooth must be on in the system settings.
- Tell us how scanning, connecting and reading work on your computer, and what fails:
  <https://github.com/thebitrock/jk-pulse/issues>.
- JK Pulse talks to the module through Windows' own Bluetooth GATT interface, so a module with two
  `FFE1` characteristics (some newer ones: one to write to, one to notify with) should work as on
  Linux. If you have such a module, tell us how it works there.

## macOS

- Allow Bluetooth for the terminal you start JK Pulse from (System Settings, Privacy & Security,
  Bluetooth).
- The program is not signed or notarized: allow it once with `xattr -d com.apple.quarantine jkpulse`.
- The id `scan` shows is a CoreBluetooth UUID, not an address.
- Tell us how scanning, connecting and reading work on your Mac, and what fails:
  <https://github.com/thebitrock/jk-pulse/issues>.
- A module with two `FFE1` characteristics (some newer ones) does not work on macOS yet: the
  Bluetooth library JK Pulse uses there keeps one characteristic per UUID. It says "this module has
  separate write and notify FFE1 characteristics", the row turns red with an explanation and JK
  Pulse stops trying. On Linux and Windows such a module should work.

## Still stuck

Open an issue at <https://github.com/thebitrock/jk-pulse/issues> with your system, the BMS model and firmware (the Overview page shows them), and what
the window or `jkpulse scan` said. Leave out the BMS's serial number and passcodes, its
Bluetooth name and address.

The protocol itself, with what was seen on a device, is written down at
[github.com/thebitrock/jkbms](https://github.com/thebitrock/jkbms).
