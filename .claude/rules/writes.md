---
paths:
  - "src/gui/edit.rs"
  - "src/gui/settings.rs"
  - "src/gui/device.rs"
  - "src/gui/service.rs"
  - "src/guard.rs"
---

# The window's write path

This is the code that changes the user's battery. Every rule here came out of a review; keep the tests
that pin them.

## One edit, one gate

- The window has one `Edit` (`gui/edit.rs`): a field write or a Service command. Stages: Editing → Sent →
  Accepted / Unsure (an answer that may be another request's, or a code the program does not know) /
  Refused / NoAnswer / Unknown → Done (the value read back; final, later frames do not change it).
- Every write and command, on every page (Settings, Device, Service), reaches `Hub::send` through
  `settings::write`, which calls `Edit::check` with the device's current frames at send time, the telemetry
  only while it is fresh (`settings::fresh`; a command is judged by it). That check is the real gate: the
  button's state lags one frame. Never add a second send path; the Device and Service pages build an `Act`
  and call `settings::apply`.
- The guards come from the library (`guard.rs`), never a copy: Careful and any warning need the tick;
  Service needs the advertised name typed exactly; a command needs `command_ok` and, for 0x6B,
  `toggle_ok`. A switch or an enumeration is chosen from `Field::choices`, never typed, and the choice
  still goes through the same check.
- An edit of a field starts from fresh settings: when the field's own frame (settings or info,
  `settings::last`) is older than 10 s, opening it sends one 0x96, as opening the page does, and Write waits
  for the answer (`busy`). Not for a command or the clock, nor where no edit opens. If the BMS sends no newer
  one (either of the two may be lost), the row says how old the settings are and any field needs the tick (`Edit::old`, a warning of the window's own); the growing age
  does not take the tick back. An edit that stays open reads nothing more.
- `settings::renew` brings the open edit up to its own device's state (`Edit::device`) before it is drawn and
  before it is sent. Another "Was" takes the tick back; an input nobody has touched (`Edit::touched`) follows
  it, a typed or chosen value stays. What sets the value for the user calls `Edit::typed`.
- The lock: while the edit is past Editing, no other row can start one, and Close appears only at a result
  (Done, Refused, NoAnswer, Unknown). An Accepted / Unsure edit waits for its read-back; without a link
  (`Edit::down`), or once that read is over and brought no value (`Edit::unread`, by `Device::ended`), it has
  Close too, and the row says that the value was not read back. Nothing is remembered after Close. The page
  says in a line that the rest waits (`window.md`, "For a screen reader").
- A BMS that is not written to (`guard::speaks_ours`: older, unknown or not told yet): `settings::closed` asks
  the library with a write that is never sent, and Edit, Run, the emergency buttons and Sync are all off. The
  reason, `Closed::text`, stands above the page once (`closed_note`) and on each button's hover
  (`settings::lock`); never a copy of the words. No "not listed by this BMS" there (an older BMS has no
  command map), and the help tells no write, code, register or range (`help::writes`): they are JK02_32S's,
  and the same code may do another thing.
- `Hub::send` drops a write of a field the BMS does not send without a word, so no such field may be left
  editable: it has no row, `settings::apply` opens no edit of it, and an edit that is open all the same (a
  link told anew) has Write off with the reason (`settings::off`). `edit_opens_what_the_lock_lets_through`
  compares every written field with `guard::writable` on five devices.
- A link drop while Sent → Unknown; the Write button is never re-armed for that edit (the user reads
  back). A device switch is refused while Sent (a few seconds) and cancels the edit otherwise. Closing the
  window while Sent is held until the answer or NoAnswer, `CLOSE_HOLD` at most (longer than the 11 s an answer
  may take on Windows); a second close closes at once.
- The read-back is matched by the hub's counters (`frame_no`, `answer_no`, `settings_at`): only a frame
  after the answer counts. The session reads back by itself, once, after every answer and after none
  (`protocol.md`), so a sure Refused goes on to Done too: an answer that came very late only looks sure (the
  owner's decision, issue #31). The Read back button is for when that read goes unanswered or the link
  dropped: it is offered in every stage between Sent and Done, and only the user's press sends it (each 0x96
  makes the BMS beep). Opening Settings re-reads once when the settings frame is older than 10 s and nothing
  is pending.
- A refusal the value bears out stays "Not written: …" beside the value read back; one it does not says both.
  A command reads nothing back into the edit: after an unknown answer nobody knows whether it was done, and
  the page says so.

## Passcodes (`gui/device.rs`)

- Masked "••••••" by default; Show / Hide per passcode (`Reveal`, pure and tested). Masked again on a page
  change, a device switch, a link drop, and when the passcode's edit opens or closes; Show is off while the
  link is not Ready. The edit input is a password field unless that passcode's Show is on.
- `Edit` / `Stage` have hand-written `Debug` that masks a secret field's text, `before` and `read_back`.
  A test draws the Device page and checks no passcode text appears unless shown. Never in a log or a CSV.

## Device and Service pages

- A BMS that does not send its clock (firmware before 14, the older protocols) has no BMS row and no drift on
  the Device page; Sync stays where the BMS can be written to, and where it cannot there is no Clock card.
- The clock's Sync on the Device page always sends the PC's time now (no input there); the Service page's
  own `clock` row takes a chosen time. The drift is shown against the PC's clock on the UTC+8 base
  (`fields.md`).
- The emergency start: On and Off side by side with the time left from telemetry; each enabled only in
  its direction (`toggle_ok`), both off without fresh telemetry, the reason on hover.
- After a request that may start or stop the emergency start (0x6B; a write of `emergency_duration`, 0xB5,
  which starts it at once) a reading from before its answer, or from before the link dropped, tells nothing
  of what it did: `Device::before_emergency` (`hub.md`), which `settings::fresh` asks, so neither button nor
  the send gate goes by it, also after Close and whatever else was asked since. «Залишилось» is «—» then.
  While that edit is open it shows only a fresh reading, and the command's outcome says to wait for one
  before it says to check «Залишилось».
- Every command shows "not verified" until verified on a device, and "not listed by this BMS" when the
  command map lacks it (a warning, never a refusal). 0x6D and 0x70 stay offered (the user's decision,
  2026-12-21), behind the name and the tick; V19.30 answered "not supported" to both.
- Calibration rows show the present reading beside the input (pack voltage mV, current mA, SOC, SOH,
  cycle capacity mAh), «—» when it is not fresh, and under it, before Run, what goes in the large unit too:
  "Will be sent: 5 mA = 0.005 A, now 5.020 A" (`Command::compared`, the CLI's line). A value out of its range
  and a zero point set under load need the tick (`fields.md`). A value the command does not take is told with
  the unit and the range of its table row (`hint`).
