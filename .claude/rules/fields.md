---
paths:
  - "src/fields.rs"
  - "src/values.rs"
  - "src/guard.rs"
---

# The field table, values in words, guards

## `fields.rs`

- `FIELDS`: every value of frames 1 / 2 / 3 with its address, kind, scale, unit, `(en, uk)` label and
  group (the settings groups in the JK app's order); a writable one has `Write { code, enc, guard, range,
  verified }`. `COMMANDS`: the Service commands; a calibration has a `range` (the JK app's) and the
  `reading` it corrects, of which its unit is one step. Sources: the jkbms docs' `register-map.md` and
  `bluetooth-jk02.md`, plus the JK app 6.3.01 for what the docs lack (cited per entry).
- `Guard`: Normal; Careful `{ why }` (the consequence in red and the «Я розумію / I understand» tick);
  Service `{ why }` (the device's advertised name typed). Passcode and cell-count writes are Careful by the
  user's decision.
- `Field::warnings` returns `Warning`s, values the window and the CLI word themselves: out of the BMS's range,
  a broken rule (`RULES`: the voltage chain, the temperature protections against their recoveries, heating
  start < stop; between the nearest places this BMS sends: 11.17 has UVP < UVP recovery, as it sends no
  SOC 0 %; one that reads 0 V is passed over too, 0 °C is a value and is compared), a code this BMS's
  command map does not list, above the board's `max_cells`, a wire slot past the cell count, a protocol
  value the port's bitmap does not offer (`NotOffered`). Any warning needs the same tick / `--confirm KEY`; the tick belongs to the set of warnings
  it was given under (a new Info frame that changes them takes it back).
- `Command::warnings` gives the same `Warning`s: out of range, a code not listed, and `ZeroPoint`: 0x67 with 0
  to 50 mA while more than 0.5 A flows, either way, or while no fresh telemetry says what flows (`None`). That
  text has no live number: the tick would fall off with every frame. `Command::compared` is the line shown
  before a calibration goes, in both languages: "5 mA = 0.005 A, now 5.020 A".
- `RULES` is the one source of an order between settings, with its places' `(en, uk)` names: a new rule there
  gives the warning and the line under the group's title (`rules`). A field stands in one rule only.
- What is typed becomes a value in one place, for the CLI and the window: `Field::parse` and
  `Command::parse`, both through `number`. It takes `−`, `,` and the unit as `unit` or `unit_uk` writes it;
  any other unit is refused with the expected one named, never converted. A command's `unit` is the one its
  label names (a test holds it). A read only field says so before its value is looked at.
- A command's value is whole: `Command::parse` refuses a `,` or `.` in it (`53,000 mV` would go as 53 mV).
- Every refusal begins with the key and says what is taken, in the unit it is typed in: a switch 0 or 1,
  whatever was typed; a number the request cannot hold its range (`encode`'s `misfit`; the raw number is
  never shown); the clock unix time.
- A number in a text has the field's decimals (`Field::digits`, `Field::shown`) and the sign `−`: the
  warnings and `Command::compared`. `Warning` keeps no field: `Warning::field` finds it by the range or the
  rule. The CLI turns the sign back into `-` (`plain`), as `get` prints it.
- `parse` refuses a value that is not a whole number of steps (never rounded or clamped); a read-back is
  compared in whole steps (`Field::same`).
- `verified: true` (a record for us, shown nowhere) marks a write whose encoding was exercised on the bench: 0x06, 0x13, 0x23, 0x2B, 0x30,
  0x37, 0xA2 (seven; a test pins the list). No command is verified: 0x6D, 0x6E, 0x6F and 0x70 answered "not supported" on
  V19.30 (an answer that exercises no encoding verifies nothing).
- The clock: `CLOCK_EPOCH` = 1577808000 (2020-01-01 00:00 at UTC+8). On the bench unit the BMS clock
  matched it to 2 s (2026-12-21); the stored zone is whoever set it last (the JK phone app uses UTC+8).

## `values.rs`

- One source for the window and the CLI: a coded value's name (`N — name`), a switch's On / Off, a bitmask's
  set bits, and the values an edit may choose from (`Field::choices`).
- Every list cites its source file and section. Protocol lists: `serial-ports-and-can.md` §2–3, the enable
  bitmaps 0x14B4 (first serial port), 0x14D5 (second), 0x14C4 (CAN), 0x1509 (third); no bitmap known →
  the whole list. Empty vendor slots (serial 17–20, CAN 14–20) are never offered; 21 is set by the BMS on
  the second port when the pack address is 0 and is never offered either. Protocol names stay as the
  vendor writes them.
- Nothing invented: a value with no documented name reads `N — unknown` / `N — невідомо`. A label phrased
  as a negative stays as it is (its value reads «Так» / «Ні») unless the register's meaning is verified.
  `pack_balance_bit3` / `bit4` stay plain numbers: no source names them.
- `balance_state` follows the JK app's own marking (inventory §1.5): 1 «Розряджає найвищу комірку», 2
  «Заряджає найнижчу комірку», 3 On; `register-map.md` §3 words 1 / 2 the other way. Not seen on a device:
  check on the bench while the balancer runs before trusting either.

## `guard.rs`

- The rules both the CLI and the window call (one source, ruling P2): `guard_ok` (Careful / warnings),
  `service_ok` (the name typed exactly, no trimming), `command_ok` (a command: Service name, the tick for any
  of `Command::warnings`), `toggle_ok`, `pick` (one device by name; a name heard twice is refused by the CLI).
- `writable` is the lock, before every other rule and with no flag or tick round it: reads (0x96, 0x97) go to
  any device, the rest only to one known to speak JK02_32S, and a write only if the device reports every field
  of its code (0x23 is all the wires), judged with its frames. `Closed::text(uk)` is the reason in words.
  Who asks it: `protocol.md`, "Where it is wired".
- `toggle_ok`: 0x6B (emergency start) may toggle (jkbms docs: a second command cancels it), so "On" goes
  only while the time left from fresh telemetry is 0 and "Off" only while it is above 0; missing or stale
  telemetry refuses both.
