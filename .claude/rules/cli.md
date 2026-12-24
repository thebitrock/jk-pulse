---
paths:
  - "src/main.rs"
  - "tests/cli.rs"
---

# The CLI (`main.rs`)

- `jkpulse` with no arguments opens the window; otherwise `scan | keys [KEY] | info NAME [--show-passcodes] |
  watch NAME [--csv FILE] | get NAME KEY... | set NAME KEY VALUE [--confirm KEY] [--service NAME] |
  cmd NAME KEY [VALUE] [--confirm KEY] --service NAME`. `--help` prints the usage, `--version` the version;
  keep the usage, README and this file in step when a command changes.
- `USAGE` is also what a command line is judged by: `usage` takes a command's own lines from it, an option
  they do not name is refused (`run`), and so is a wrong number of arguments (`miscounted`). So a new option
  or argument goes into those lines, in their form: names in capitals, `[…]` for what may be left out, two
  spaces before the explanation. What is wrong is one line, then that usage (`wrong`). Too many arguments
  and one that is not UTF-8 are told without repeating them: one may be a passcode.
- For a passcode (`Field::secret`) `-` is one line of the standard input (`typed_for`), read before the
  search; a space at an end of it is refused, as nothing would show it. Of any other field `-` is the value.
- A line goes to stdout through `print` and to stderr through `note`, never `println!` / `eprintln!`: those
  panic when nobody reads them (`| head -1`). `print` ends the program then, quietly, with 1; `note` goes on.
- A key of the other table is told with the command that takes it (`known`, `known_command`), `get` of a
  command's key only with the field to read (`readable`: never how to send), and a write
  that ends without its read-back with the way to read it (`read_back`: `get`, for a passcode
  `info --show-passcodes`, as `get` masks it).
- NAME is the advertised name or the id `scan` shows; exactly one device must match (`set` and `cmd` listen
  the whole 20 s and refuse a name heard twice). A failing connect is tried 4 times, 2 s apart; `watch`
  retries until Ctrl-C. A lasting failure (`link::lasting`: `ErrorKind::Unsupported`, a module this
  transport can never use) ends at once, printing the reason (`Failed`, `with_retries`), unless a link
  opened in an earlier try of the same command (`connect_with_ready`, as the hub's `Device::opened`); in
  `watch` only the first connect: after a session that worked every failure is retried
  (`reconnect_with`), and the device is looked for by its id alone (`find_again`), never by NAME: another
  battery of that name is passed by.
- `watch --csv FILE`: a FILE that exists or cannot be made is refused before the search; it is made with its
  first row, so a `watch` that ends without one leaves none.
- Without a flag it needs, `set` or `cmd` shows what it would do and sends nothing. The guards are the
  window's, from `guard.rs`: `--confirm KEY` for Careful and for any warning (incl. an unlisted command code,
  a calibration out of its range and a protocol the port does not offer), `--service NAME` for Service
  fields and every command; `emergency_on` / `emergency_off` read the time left first and refuse the wrong
  direction. A calibration waits for telemetry too: the reading it replaces stands in its line `to send: …`
  and the zero point's warning goes by the current.
- The lock before the guards (`Dev::may_send`, `guard::writable`): `set` and `cmd` to a BMS that is not known
  to speak JK02_32S, or `set` of a field it does not report, end with "not sent: …" and the reason, whatever
  flags are given, and ask for none. `--help`, the README (both languages) and `docs/` say the same as
  these refusals.
- A value or nothing, never a 0 that means "not sent": every reading is asked for with `Frame::reports`
  (`Dev::line`, `info_lines`, `watch_line`). `info` begins with `protocol = JK02_24S` (`JK04`, `JK02_32S`; a
  line of its own, no key for `get`) and leaves out what is not sent; `watch` leaves out the part; `get`
  fails with "KEY: this BMS does not report it (JK02_24S, firmware 10.07)" and prints none of its keys.
  Cells the cell mask does not name are sent, as 0, and are printed.
- A BMS of an unknown protocol hands on no settings and no telemetry (`protocol.md`): `info` prints `model`,
  `hardware_version` and `firmware_version`, then ends with the reason and 1; `watch` and `get` of a reading
  end with the reason and 1 instead of waiting. `get model` works. Behind the reason, of `set` and `cmd`
  too, stands where to write (`ISSUES`, `tell_us`): a test holds it. A text that asks for
  what `info` or `scan` prints says to leave out the Bluetooth name and address: an issue is public.
- Output: `key = value (name)` for a coded value; a script takes the first word after `= `. Passcodes are
  masked except in `info --show-passcodes`, which only the user runs (never in a session's transcript).
- Exit status 0 only on success: for `set`, the BMS accepted and the value read back (in whole steps) is the
  one written; for `cmd`, the BMS accepted and that answer is sure to be the command's. `set` waits for the
  read-back after a refusal and an unknown answer too, prints the value and still ends with 1.
- What only a process shows (its streams, exit status, arguments) is tested in `tests/cli.rs`, which runs the
  program with Bluetooth switched off; never without an argument, that opens the window.
- The commands that reach a battery take a `Radio` (the scan and the link: `Bluetooth`, or a test's `Air`)
  and an `Out` (stdout, or a test's list): a new one takes them too, never `bt::` or `println!`. Its test types
  the whole line: `typed("set JK-TEST …", &[vectors("v19.30")])` gives what was printed, how it ended and each
  request it made. They are noted on their way to the driver, not at the battery (`Bms`): the driver of a
  command that has ended stops at the next frame, so a second copy of a command reached the battery only in
  some runs. What must stay held: a refused write is not sent, one let through goes once, no passcode is
  printed unasked, two of one name are refused, the emergency start goes by its time left, `watch` writes a row
  per frame and stays with the battery it began with. What is in the air changes from scan to scan in
  `InTurn`, a list of `Air`s.
- Windows: started with no arguments by a double click (the console belongs only to this process), the
  program lets go of the console (`FreeConsole`); from a terminal the CLI keeps its output. Not yet seen on
  Windows.
