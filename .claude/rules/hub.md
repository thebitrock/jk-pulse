---
paths:
  - "src/hub.rs"
  - "src/csv.rs"
---

# The hub and the CSV

## `hub.rs`

- The window's devices. Each connected device has a thread that opens its link through the `Opener`
  (the real one: `bt::open`; tests and the shot mode: a fake), runs `link::drive` on a second thread and
  reconnects when the link drops. `poll` takes in what came and never waits; `send` queues one request for
  the session (one in flight).
- A device's slot is never removed: `disconnect` keeps it (`LinkState::Off`), `reconnect(i)` reuses it, so
  an index held by the window stays valid (an earlier index shift sent a write to the wrong device).
- `remember(f)` adds a battery of an earlier run, `Off` and with no thread. `Device::known`: a link has opened
  for it, in this run or an earlier one; the window keeps those for the next start. It is not `opened`, which
  is this run's: a module remembered from another computer may be one this system cannot use. `forget(i)`
  disconnects, ends the recording and sets `forgotten`: the window does not show the slot, which stays, until
  `connect` or `reconnect`.
- One link per device at a time (a BMS takes one connection): `start` hands the new thread the old one's
  handle (`Device::worker`, kept after a stop), and it joins the old one before anything else, stopped
  meanwhile or not, so quick Disconnect / Connect presses make a chain and not a pile. The window does not
  wait; the state is `Connecting`. It holds as long as dropping a `Link` closes it before it returns.
- A frame's age has one source, `Came::age`: the larger of the ages by `Instant` (it stands still while a
  Linux computer sleeps) and by the wall clock (set back, it counts as 0). Ask `Device::telemetry_age`,
  `settings_age`, `info_age` and `fresh` (telemetry younger than `FRESH`, 5 s: the window's notice and the emergency
  start go by it), never `elapsed()` of a frame's time. The two-hour history alone counts the time awake.
- Kept per device: the last frame of each type with its time (`telemetry_at`, `settings_at`, `info_at`), the
  counters `frame_no` and `answer_no` that match a read-back to its write, the write's state, the request that
  ended last (`ended`; the session's own too: 0x96 after a write's answer ends its read-back), the end of
  the last one that may have started or stopped the emergency start (`emergency_no`: a new code that does goes
  into `EMERGENCY`; the telemetry of before it tells nothing of it, `before_emergency`), and a history
  of the `HISTORY_KEYS` (pack V / A / W, SOC, cell spread, MOS, T1, T2) bounded to 2 hours (a test pins it).
- The advertised name: after a Bluetooth-name write the next Info frame renames the device, keeping a
  `-NN` suffix (`renamed`); a later Connect from an older search does not bring the old name back: a search's
  name is taken only when it is the Info frame's or that with `-NN` (`suffix`, the one rule for both), or
  when there is no such name to compare or none stored. One case cannot be told apart: a battery renamed from
  "JK-2" to "JK", whose old name reads as the new one with a pack address. A scan with no name keeps the stored
  one. A stored name that is empty is repaired by the Info frame's Bluetooth name, as a search's name repairs
  an empty one in `connect`; with no Bluetooth name in the frame either the name stays empty and
  `devices::names` shows the model instead of "(no name)". Not yet seen on a device (rename on the bench needs
  the user's yes).
- A failed open is kept per device as `Device::connect_error` (`ConnectError { reason, lasting }`, the
  transport's own English text): set by the thread's `Msg::Failed`, kept through `Lost` and `Connecting`,
  cleared when a link opens (`Opened`), on `disconnect` and on `connect` / `reconnect`. A session that drops
  after the link opened is no connect error (its `Lost` says `LOST`). A lasting failure
  (`link::lasting`) ends the thread, unless a link has opened for this device before (`Device::opened`,
  kept across Disconnect and Connect: a module that worked cannot become unsupported, so the failure is
  passing and the hub keeps reconnecting): the device is `Off` (chosen over a new `LinkState`: `Off` already means
  no thread and no link, so Connect, the one-connection note and the repaint rule stay right; the reason is
  one field for the passing case too, which `Lost` alone would lose in `Connecting`), and `reconnect` tries
  once more by hand.
- `Device::protocol`: what the device speaks, or why that is not known, from the frames that came
  (`protocol.md`); `None` from each `Opened` until they tell it. Ask it, not the frames: `Frame::reports` of a
  kept frame says which fields the device sends.
- `send` returns `Refused` (`text(uk)` is the reason in words): not connected, the write before still waits,
  or `Closed`, the lock of `guard::writable`: a device that is not known to speak JK02_32S gets reads only,
  and a field it does not report is not written.
- A reading the device does not send goes into the history as NaN, like a missing sensor.
- `Hub::demo` (tests and debug shots only) builds a hub from raw vectors, told, translated and locked as
  `drive` does it: a demo of the 10.07 vectors is an older BMS. Its frames stay fresh until a test gives
  them an age (`Came::ago`): a test that waits on real time fails on a loaded computer.

## `csv.rs` and recording

- One row per telemetry frame: `time`, then every telemetry field. Nothing from the settings or the Info
  frame, so never a passcode, serial or name. The columns are the same for every BMS: an empty cell is a
  field it does not send (`Frame::reports`), `NA` a sensor that is not connected. A new file only: an existing one is refused, never overwritten.
- Each row is formatted first and written with one `write_all`. The window's recording picks the file with
  rfd's save dialog (parented to the window; no portal and no zenity → a note under the button), shows the
  file and Stop, and a recording of an Off / Lost device shows that state and can still be stopped.
