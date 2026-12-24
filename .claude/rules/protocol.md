---
paths:
  - "src/lib.rs"
  - "src/frame.rs"
  - "src/session.rs"
  - "src/link.rs"
  - "src/att.rs"
  - "src/gatt.rs"
  - "src/bt.rs"
  - "src/win.rs"
  - "src/proto/**"
  - "tests/vectors/**"
---

# JK02 over Bluetooth: frames, the session, the transports

The facts below were found on the bench (a JK-PB2A16S20P, hardware 19A, firmware V19.30) or in the
jkbms docs (`~/Projects/jkbms/docs/bluetooth-jk02.md`, `register-map.md`); the design's section 5 has the
history.

## Frames (`frame.rs`)

- A request is 20 bytes: `AA 55 90 EB`, the code at byte 4, the length at byte 5, the value from byte 6,
  zero padding, sum8 at byte 19. `Request` is opaque; only `frame.rs` builds one, and `build` refuses a
  code that is not in the field / command table and the codes in `NEVER` (0xFF, 0xA3, 0xC4, 0xFE). The
  bulk frames 0x07 / 0x04 are never sent either.
- A frame is 300 bytes: `55 AA EB 90`, the type at byte 4 (1 settings from 0x1000, 2 telemetry from
  0x1200, 3 info from 0x1400), a counter at byte 5, sum8 at byte 299. A field's byte is 6 + address − base.
  A frame arrives in two notifications; `Reassembler` joins them and drops the BMS's own `AT\r\n`: a
  notification that is only the line never reaches the buffer (with the line inside, the one-byte sum is
  good one time in 256 and every value after it is shifted), a line glued to a piece is taken out when the
  sum is wrong. On the bench the line came alone (290 times of 293) or glued to another piece.
- An ack is `AA 55 90 EB C8 01 <status>`: 1 accepted, 0 out of range, 2 not supported (`C8 02 00` is also
  "not supported"). An ack carries no code: which request it answers is the session's inference, and an
  answer that may belong to an earlier request is marked `certain: false` and said so to the user. So is
  any other code after a write or a command (`AckStatus::Other`): nobody knows whether it was done. After a
  read it changes nothing.
- The command-support map at 0x1490–0x14AF (bit `code % 8` of byte `code / 8`) is not a refusal list:
  0xC0 is absent from it yet works. An unlisted code gets a warning, never a refusal.

## Which protocol a device speaks (`src/proto/`)

The map above is JK02_32S. Older devices speak JK02_24S (BMSes, firmware 7 to 10) or JK04 (active
balancers), with the same header, sum and requests and another map, and a code may mean another
thing there. The program tells and translates in one place, `link::drive` ("Where it is wired", below).

- `proto::tell(info, settings)` takes the raw frames and answers `Known(Protocol)`, `Older` (the settings
  frame is still to come) or `Unknown(reason)`, whose `text(uk)` is the reason in words.
- The info frame first: the command map (bytes 150..181), the firmware's major number (offset 30) and byte
  298. A map that is not empty with firmware 11 or newer is JK02_32S; an empty one with firmware below 11
  is an older device. Byte 298 is 2 on 19.27 and 19.30 and 0 on all others (19.05 and 19.07 too): a 2
  must not meet the older signs, and any other number is unknown. The model and the hardware version do
  not tell: JK-B2A8S20P exists in both kinds.
- The settings frame then parts the older two by bytes 6..9: `00 00 80 3F` (1.0 as a float) is JK04, 1 to
  5000 (mV; 600 on every capture) is JK02_24S.
- Signs that disagree, an unreadable version, a first settings value that is neither: unknown, never the
  likelier one. A wrong guess could end in a write with the wrong code.
- The signs agree on all 13 pairs of device and firmware whose info frame is in syssi/esphome-jk-bms (commit
  `aeb83c2`); not run on an older device.

The three translators (`jk02_24s.rs`, `jk04.rs`, `jk02_32s.rs`) have one shape, and each changes only its
own file; the program calls them through `Protocol`:

- `translate(raw: Frame) -> Option<Frame>`: the raw frame, its type at byte 4, as one with the JK02_32S map,
  so that `Field::read` reads it. Build a `[u8; 300]` with bytes 0..5 of the raw one and end with
  `super::sealed`, which makes the sum good. `None`: the frame cannot be read and is dropped whole.
  JK02_32S passes byte for byte.
- `reports(f: &Field, frame: &[u8; 300]) -> bool`: whether the device sends the field at all; `frame` is the
  translated frame of the field's block. JK02_32S also gets the firmware's major number, which
  `Protocol::Jk02_32s` carries. What is not sent is 0 in the translated frame, so ask before showing it.
- All three are written. The two older ones read no frame whose type is not 1, 2 or 3 (`None`).
- Their tests take the raw frames with `super::tests::vector("jk02_24s-10.07-telemetry")`.

### Where it is wired (`link.rs`)

- `drive` gives each raw frame to a `Reader` (one per link; the `Session` keeps seeing the raw ones) and
  hands on what it returns. Until the protocol is told every frame waits; then the newest of each type goes
  (info, settings, telemetry), and after that each frame as it comes, translated. JK02_32S is told by the
  info frame alone, the older two need the settings frame too.
- A frame handed on carries what the device speaks: `Frame::protocol()`, `Some(Ok(Protocol))` or
  `Some(Err(Unknown))`; `None` is a frame made of bytes (tests). `Frame::reports(field)` asks the translator.
- Unknown protocol: only the info frame is handed on, cut to the bytes all three protocols have in the same
  place (`Protocol::COMMON_INFO`: model, versions, run time, starts, Bluetooth name and passcode), so that no
  passcode at an unknown place shows in an unmasked field. The device still gets Ready.
- What is not handed on is said with `DeviceEvent::Withheld`: a frame that waits, one a translator refuses
  (dropped alone, the last good one gets older), a settings or telemetry frame of an unknown protocol.
- The link is given up, to be opened and told anew, when the signs change within it (whichever way) and
  when the session is Ready without an info frame.
- The lock, `guard::writable`: to a device not known to speak JK02_32S nothing goes but 0x96 and 0x97, and
  on JK02_32S no field it does not report is written. `Hub::send` and the CLI ask it first, with words for a
  person; `drive` asks it again for each request it takes (they wait until Ready; a refused one comes back as
  `DeviceEvent::Refused`); and `put`, the only caller of `Link::send`, asks its first half (`speaks_ours`)
  once more. A new way to send goes through `put`; the tests in `link.rs` run it with a V19.30 beside the
  locked devices, so that their silence is the lock's.
- Run with the vectors on scripted links only, not on an older device.

### JK02_32S by firmware (`jk02_32s.rs`)

What a firmware does not send is 0 in the frame, or something else: on 11.17 a heater current of
-7.722 A, and 0.6 V (the cell recognition voltage) where `smart_sleep_voltage` stands. By the major number:

- From 14: `heater_current`, `temperature_3` to `_5`, `rtc`, `detailed_log_count`, `sleep_time_left`,
  `smart_sleep_voltage`, `smart_sleep_delay`, `soc_100_voltage`, `soc_0_voltage`, `cell_rcv`, `cell_rfv`,
  `discharge_utp`, `discharge_utp_recovery`, `heating_start`, `heating_stop`; `max_cells` and every info
  field from byte 182 on (`INFO_TAIL`: ports and protocols, dry contacts and buzzer, `logging_period`,
  `rcv_time`, `rfv_time`, `rebulk_soc`, `emergency_duration`, `distributor_id`, library versions).
- Why the info fields (issue #62): bytes 182..286 are all 0 on 11.17, and its command map lists none of the
  codes that write them (0xA4 to 0xB8; of 0xA0 to 0xB8 only 0xA0 and 0xA1), while 14.20 has values there and
  lists most of them. syssi (`aeb83c2`) reads them on every JK02_32S without asking the firmware, aiobmsble
  (`4810c26`) does not read them: neither says that the 0 is a value. ○: one info frame of 11.x.
- `max_cells` is 0 on 14.20 and 15.38 too and still reported there; 16 on 19.27 and 19.30.
- From 15: `charge_stage`, `charge_stage_time`. Every other field: always.
- `soc_100_voltage`, `soc_0_voltage`, `cell_rcv` and `cell_rfv` go by the firmware alone: from 14 a 0 is shown
  as 0.000 V and can be written over (the owner's decision of 2026-12-24, issue #63).
- Seen: ✔ telemetry of 11.17, 14.20, 15.38, 19.27, 19.30; ✔ settings of 11.17, 11.26, 19.27, 19.30.
  ○ The settings from 14 (no settings frame of 14.20 or 15.38 was published) and the charge stage from
  15 (0 on the 15.38 capture; aiobmsble reads it from there). ? Firmware 12 and 13: no capture.

### JK02_24S (`jk02_24s.rs`)

24 cells instead of 32, so what follows the voltages sits 16 bytes earlier than in JK02_32S and what follows
the lead resistances 32 bytes earlier. From the captures of firmware 7.1 and 10.07 (the cells add up to the
pack voltage to 2 mV on both); not run on a device. Offsets are bytes of the raw frame; one table of runs
in the module serves `translate` and `reports`.

| Telemetry, raw | Goes to | What |
|---|---|---|
| 6..53 | same | cells 1..24, u16 mV |
| 54..63 | +16 | cell mask, average, difference, highest and lowest index |
| 64..111 | +16 | lead resistances 1..24, u16 mOhm |
| 114..133 | +32 | lead resistance alarms, pack voltage, power, current (i32, + is charging), T1, T2 |
| 134 | 144 | MOS temperature, i16 0.1 °C |
| 136 | 166 | alarms, u16, into the low half of the u32: the same bits 0..15 |
| 138..159 | +32 | balance current and state, SOC, remaining and full capacity, cycles, cycle capacity, SOH, pre-charge |
| 162..167 | +32 | run time, charge and discharge MOS |
| 182 | +32 | which temperature sensors are there |

- Settings: 10..29 and 46..141 are the same; the wire resistances 1..24 (u32) are at 158..253 and go to
  142..237. Offset 6 is a cell recognition voltage (0.6 V), not the smart sleep voltage. 30..45 (SOC 100 % and
  0 %, RCV, RFV in JK02_32S) are always 0. Nothing after 253.
- The wire resistances are 0 on every capture and are reported: 0 is a real value, "no compensation" and the
  default (jkbms `register-map.md` 2.5), and V19.30, which does send them, holds 0 too. syssi reads the 24 on
  JK02_24S whatever the firmware.
- Info: 6..133 are the same (to the setup passcode), nothing after them. Byte 21, `max_cells` in JK02_32S,
  belongs to the model string: it is not copied, or a long name would read as a cell count.
- Only what stands here is reported. Other bytes that are not 0 on the captures (raw 168..220) are left out.
- A pack of 16 cells reports cells and leads 17..24 too, as 0: the cell mask says which are there, as in
  JK02_32S.

### JK04 (`jk04.rs`)

The active balancers JK-B2A16S and JK-B5A24S: values are IEEE-754 floats, and there is no current, charge
level, capacity, cycles, temperature or alarm word. ○: read from two captures (3.3 and 8.0), not run on a
device. "To" is the byte in the translated frame; the keys behind these places are all that `reports` says.

| Frame | Raw | Type | To | What |
|---|---|---|---|---|
| telemetry | 6 + 4i, i < 24 | f32 V | 6 + 2i | cells, u16 mV |
| | 102 + 4i, i < 24 | f32 Ω | 80 + 2i | lead resistances, u16 mΩ |
| | 202, 206 | f32 V | 74, 76 | average, difference, u16 mV |
| | 210, 214 | u32 | 146, 70 | lead resistance alarms, cell mask |
| | 220 | u8 | 172 | balancer: 0 off; 1 and 2 change places (below) |
| | worked out | | 78, 79 | highest and lowest cell, from 0 (below) |
| | 222 | f32 A | 170 | balance current, i16 mA |
| | 230 | f64 V | 150 | pack voltage, u32 mV |
| | 286 | u32 s | 194 | run time |
| settings | 34 | u8 | 114 | cell count |
| | 38, 106 | f32 V | 46, 26 | power-off voltage, balance trigger difference, u32 mV |
| | 110 | f32 A | 78 | largest balance current, u32 mA |
| | 114 | u8 | 126 | balancer switch |
| info | 6..77 | | same | model, versions, run time, starts, Bluetooth name and passcode |

- The translator gives the map's meaning, not the raw byte, in two places (decided in issue #5, 2026-12-23):
  - The balancer's 1 charges a cell and 2 discharges one (syssi; the 8.0 capture agrees: 2 with -2.60 A), and
    `BALANCE_STATES` in `values.rs` has them the other way round, so 1 and 2 are swapped; any other number
    passes as it is. If those words are ever turned (the open question in `CLAUDE.md`), the swap goes too.
  - The highest and the lowest cell are worked out in mV from the cells the mask names, the first of equal
    ones; with no cell in the mask the two keys are not reported. Bytes 218 and 219 are not copied: they are
    the cells being discharged and charged, and syssi notes that only the one of the current direction is
    fresh (on the 8.0 capture, discharging, 219 names cell 3 while cell 1 is the lowest).
- The balance start voltage is not reported: the sources name offset 94 and offset 98, and the captures hold
  0.0 and 4.25 there. The manufacturing date is empty. `max_cells` reads a byte of the model string.
- The whole frame is refused for a cell voltage (the average, the difference and the two settings in V too)
  outside 0 to 5 V, and for any float that is no number or does not fit its place: never a zero, never cut.
- Writes are closed: 0x20, 0x64, 0x68 and 0x6C are other things here than in JK02.

## The session (`session.rs`)

- Exactly one request in flight. The handshake: wait 300 ms after connecting, send 0x97 (answers with frame
  3 and an ack), and 0x96 only after 0x97's ack (frames 1 and 3, then an ack); a 0x96 sent before that ack
  was dropped on the bench. Telemetry then streams about every 0.37 s.
- 3 s without an answer is NoAnswer, counted from the moment the send has returned (`Session::sent`; on
  Windows a send may take 5 s); 20 s of silence is a lost link, and so is a send that failed. Only 0x97 and
  0x96 are ever resent; a write is never resent (its fate after a drop is "unknown, read back").
- Every write and command is read back once with a 0x96, before anything queued behind it, whatever the
  answer was, a refusal too: an answer later than the session waits for is taken for sure as the next
  request's (in a simulation with answers up to 5 s late, 85 of 62767; none within 3 s).
- Telemetry that does not start by itself is asked for: no type-2 frame 5 s after Ready sends 0x96, again
  10 s after the last 0x96 that went (a read-back counts; each makes the BMS beep), until the first type-2
  frame and never after it. It goes only with nothing queued or in flight and is itself never
  resent. syssi and aiobmsble ask the same way; V19.30 streams by itself; not run on a device that does not.
- The session has no I/O and no clock: the driver feeds it what came and `Instant`s, and sends what it
  returns. Test it that way, with the vectors.

## Linux: an own ATT client (`att.rs`, the Linux half of `bt.rs`)

- BlueZ 5.88's D-Bus GATT client (so btleplug and bluer) shows no services of this module. JK Pulse opens
  an L2CAP socket on CID 4 as a normal user (`bluetoothd` must run) and speaks ATT itself: discovery,
  the FFE1 characteristic, notifications.
- Never answer the BMS's own ATT requests: it asks for MTU 512 twice right after connecting, nobody answers
  (the btmon trace showed `bluetoothd` does not either) and the link is fine; an answer from us killed the
  link in about 1.3 s.
- A parser never panics: an error response or a short PDU gives what parsed cleanly.
- The connect has 15 s (`SO_SNDTIMEO`; the kernel's own default is 40 s). What ends it is said in words
  before the system's text and keeps its `ErrorKind` (`link::lasting`). The codes, from the kernel's source
  (`net/bluetooth`), not seen on a device: at the limit EINPROGRESS, or ECONNREFUSED when the kernel's
  channel timer of the same length fires first, so the time that passed tells "out of range", not the code;
  EHOSTUNREACH ("No route to host") is no adapter that is up, not a BMS out of range; ECONNREFUSED before the
  limit is LE switched off on the adapter, or the module.

## Scanning and opening (`bt.rs`)

- A scan lasts up to 12 s and stops early once the wanted name is heard; an error from `stop_scan` is
  ignored. The whole of it, the system's answers included, has 10 s more (`bt::limited`), then it is a
  passing error; `done` (the window's Stop) is asked every 100 ms whatever the scan waits for, and
  `stop_scan` has 2 s. Tested with futures that never end, not on a computer whose BlueZ hangs.
- The adapter (`bt::pick_on`): of those not reported as off, the lowest name (`hci0` first); BlueZ lists
  them in any order. "Unknown" counts as on (macOS without the permission: its own error follows). All off
  is "Bluetooth is switched off", a passing error: btleplug's `start_scan` on Linux powers an adapter on, so
  it is never called on one that is off. Not run with two adapters.
- An advertised name loses its control characters in `bt::keep`, the one place that makes a `Found`.
- The first connect often fails on a weak signal: the CLI tries 4 times, 2 s apart.
- One central at a time: while the JK phone app (or another client) holds the module, it stops advertising
  and a search finds nothing. Seen on the bench 2026-12-21.
- btleplug keeps one characteristic per UUID in every backend (0.13.7 too), so it opens no link
  where that matters: Linux has its own ATT client, Windows its own GATT link (`win.rs`, below).
  Only macOS still opens through btleplug: a module with two FFE1 cannot be reached there yet.
- One pick for every transport (`gatt::pick_ffe1`, pure): over the FFE1 characteristics of FFE0 as
  property bits (write without response 0x04, write 0x08, notify 0x10; read and indicate are not
  used), it returns the indices of the one to write to (the first that writes without response, else
  the first that writes) and the one to notify with (the first that notifies); one characteristic may
  be both. The layouts: old module, one FFE1 0x1c; new module, FFE1 0x0c at handle 0x03 and 0x12 at
  0x05 (CCCD 0x06), both from syssi's `jk_bms_ble.cpp`, neither seen on the bench; bench module, one
  FFE1 0x14. `att::pick_ffe1` maps the indices to handles;
  `bt::pick_btleplug` maps a failure onto `bt::no_ffe1_pair` (below: with FFE1s it says "the library
  cannot use separate ones", true only of btleplug); `bt::pick_complete`, for a discovery that shows
  every FFE1 (the Windows GATT link), says what the module lacks ("FFE1 has no write / notify
  property", lasting) and never blames the library.
- A connect error that retrying cannot change is made with `link::unsupported` (`ErrorKind::Unsupported`)
  and told by `link::lasting`, never by its text. Lasting: on Linux an FFE0 with characteristics and no
  FFE1, none to write or to notify with, no CCCD (a complete ATT answer); on Windows FFE1s with none to
  write or none to notify
  with, or an FFE0 with characteristics and no FFE1 (`bt::pick_complete`); on macOS only what btleplug's
  discovery shows of the module itself (`bt::no_ffe1_pair`: FFE1s of which not one writes and one
  notifies, or an FFE0 with characteristics and no FFE1). Passing: timeouts, "not seen", a lost link, an
  ATT error, "no Bluetooth adapter", a discovery with no FFE0 or an empty one, on every system (it
  contradicts the scan, which lists only FFE0 advertisers: a GATT server not ready yet on Linux; WinRT
  and CoreBluetooth give it when the OS stack fails), and every WinRT GATT status (Unreachable,
  AccessDenied, ProtocolError). Raw OS errors of that kind (ENOSYS, EOPNOTSUPP) count as lasting too: the window's
  sentence for them blames neither the module nor the adapter. The hub stops reconnecting on a lasting
  error and the CLI stops trying, but neither for a device a link has opened for before (the module
  worked: the hub within a run, a CLI command within its tries; `hub.md`, `cli.md`).

## Windows: an own GATT link (`win.rs`)

Written 2026-12-22 for a tester's JK-B2A8S20P on Windows (found, never connected); compiled, not yet run
on Windows. Every decision is a pure function tested on Linux (`address`, `char_of`, `status`, `next`,
`winrt_error`, `wait_or_cancel`, `still_up`); the WinRT glue (`win::winrt`, `windows` 0.62 = the copy
btleplug pulls in) only calls them.

- The address: btleplug's Windows id is the address as text; WinRT takes a u64, first byte highest.
  `BluetoothLEDevice::FromBluetoothAddressAsync` (the overload with `BluetoothAddressType::Random` when
  the scan saw a random one). A null result (Windows may know an unpaired address only once it has
  heard it lately, e.g. a reconnect minutes later; not verified): a scan for it of up to 10 s, as the
  btleplug link did before every open, then once more; still null is "nothing found", passing.
- `ConnectionStatusChanged` is watched from then on, before the `GattSession` (whose
  `MaintainConnection` may connect at once; ignored if the adapter cannot): anything but Connected sets a
  lost flag that is never cleared (MaintainConnection may bring the link back, but the BMS's session
  starts over).
- FFE0 by UUID, uncached (that connects); `OpenAsync(SharedReadAndWrite)` on it, at most 5 s, outcome
  ignored (btleplug: some services refuse discovery until opened); then every characteristic of FFE0,
  uncached, and the FFE1 among them (by `Uuid()`) picked by `pick_complete` over the low byte of
  `GattCharacteristicProperties` (ATT's bits). The unfiltered list gives the true count: an empty FFE0
  is passing, one with others and no FFE1 lasting. One query, as btleplug does; the brief's
  `GetCharacteristicsForUuid…(FFE1)` was dropped for it (review M-5).
- Notifications: the `ValueChanged` handler is registered before the CCCD write (Notify) and sends each
  value into an mpsc channel (it runs on a WinRT thread). `recv`: what came first, then lost; the
  channel with the timeout. A link that dropped during the open is not returned (`still_up`, the flag
  only: a stale `ConnectionStatus` after a CCCD write that worked would fail every open): "the link
  dropped while opening", passing.
- Every async call is waited with `when` + a channel until a deadline, then `Cancel` (`wait_or_cancel`):
  windows-future 0.3's blocking `join()` (there is no `.get()`) waits forever, and some drivers never
  answer an uncached query (btleplug issue 325). The open's WinRT calls and the scan's listening share
  one deadline of about 45 s; the scan's adapter setup (btleplug's manager, `start_scan`) may add
  10 s (`bt::SPARE`). A write has 5 s. Past it: "Windows did not answer in time", passing.
  No cached fallback for a query that hangs (btleplug has one); add it if a driver needs it.
- Drop: both handlers removed, then the service, the session and the device closed (Windows keeps the
  link while any of them lives).
- A risk not yet seen: the BMS asks for MTU 512 right after connecting and an answer from us killed the
  link on Linux (above); Windows' stack answers it by itself and JK Pulse cannot stop that. A Windows
  link that drops about a second after connecting: look there first.

## Radio

Drops in the first seconds were radio, not protocol (btmon, 2026-12-20): the kernel's LE default is a
45 ms interval with a 420 ms supervision timeout until the BMS itself asks for 10 ms / 5 s about 2.9 s after
connecting. At −65 dBm a 75 s run had no drop; at −86 dBm there were many. Ask the user to bring the PC
closer before suspecting code.

## Test vectors (`tests/vectors/`)

`v19.30-{info,settings,telemetry}.bin` are real V19.30 frames with every identifier replaced by a dummy
(Bluetooth name `JK-TEST`, passcode `1111`, serial `TESTSERIAL0`, setup passcode `222222`, user data
`JK-BMS`); `notifications.raw` is 583 raw notifications (148 telemetry frames) for the reassembler. Never
add a frame with a real identifier: redact it the same way first. The frames of the other firmwares and
protocols are syssi/esphome-jk-bms's (Apache-2.0); `tests/vectors/README.md` names each source and what was
replaced. A test in `src/proto/mod.rs` reads every `*.bin` and fails on an identifier that is no dummy.
