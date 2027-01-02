---
paths:
  - "src/gui/**"
  - "tools/shots.sh"
---

# The window (`src/gui/`)

## Structure

- `mod.rs`: the app, the pages, `App::logic` (polls the hub and feeds the edit, before any page
  draws). `bar.rs`: the top bar (tabs, the device's name and signal; the title bar on Linux).
  `shots.rs` (debug builds only): the demo data (hubs from the vectors) and the shot mode.
  `prefs.rs`: the file of what is remembered. `testing.rs`: what the tests share (drawing a frame, clicking,
  the older devices). A test goes into the file of the page or part it tests; only one over several pages
  goes into `mod.rs`.
  Pages:
  Пристрої / Devices (`devices.rs`), Огляд / Overview (`overview.rs`; its card of cells `cells.rs`),
  Стан / Status (`status.rs`), Налаштування / Settings (`settings.rs`), Пристрій / Device (`device.rs`),
  Сервіс / Service (`service.rs`), Графіки / Charts (`charts.rs`). The write path is `writes.md`.
- `model.rs`: what Overview and Status show, as plain data with no egui, tested on the V19.30
  vectors. Keep page logic there and the page files thin.
- The window never waits on Bluetooth: the search runs on its own thread, connections on the hub's; the
  window repaints at least every 250 ms while a device is connected. It starts on Devices when nothing is
  connected. A stale frame is shown as stale, never as live.
- Old data (`old_data`, `stale` in `mod.rs`): one notice, drawn by `App::ui` above the page's scroll area, so
  it stays while the page scrolls. It stands on every page of a device while its link is not up, and with the
  link up while the telemetry is not `fresh`. Settings, Device and Service have values of all three frames and
  tell the age of the oldest; an unknown protocol has no age. It is a live region (`Role::Status`) named without the age,
  the text with the age not live: else a screen reader would read it out every second. The page's widgets keep
  their ids whether it is there or not (`skip_ahead_auto_ids`): a field typed into keeps the focus.
- A page with nothing to show yet says so by `waiting`, which knows a device that is off and one whose last
  connect failed (`Device::connect_error`: from the first failed try until a link opens, also while the next
  try goes on): "could not connect", the reason is on Devices; and "link lost" for one whose link dropped
  before its first frame. The pill and the bar's dot (`link_words`) go by
  the same: "not connected", not "link lost", for a remembered battery may never have had a link. Charts
  whose history has run empty (`hub::HISTORY`) say that the last readings are older than that.

## Alarms

- `model::alarms` reads both alarm words (0x12A0 and 0x12C2, `user_alarms_2`), with the library's names
  (`Field::word`), "bit 9" for a bit without one. A fault both words name alike, in either language, counts
  once. "Fully charged" is a state, not a fault. No word sent (JK04) is `None`: no mark, «—».
- `model::faults(d)`: what the marks count; none of a device that is off or of an unknown protocol. The
  marks (`bar.rs`, `Faults`, `mark`): "⚠ N" beside the name of the battery shown, in the bar and in its
  row on Devices; "⚠ name" for each other battery, on a line of its own in the bar (at 1152 pt the
  Ukrainian tabs leave it no room). A click opens that battery's Status by `App::switch`, so a write that
  waits holds it. Readings that are not live (`old_data`) make a mark grey, with «старі дані» beside it.
- A mark is a live region (`Live::Assertive`), named by the battery and its faults without the age, with an
  id of the battery's own: it is read out when a fault comes, not when a page or another battery is shown.
  From old readings it is not live, so a weak link does not repeat an old alarm; back to fresh ones, it is
  read out once.
- `App::raise`, in `logic` (a hidden window's too): a fault that the battery's readings before did not have
  asks for attention once and is not new after a reconnect; old readings (`Device::fresh`) raise nothing,
  and their fault is new once a fresh one has it. The window's title has "⚠" while a mark is there.

## The tray (`tray.rs`)

- `tray-icon` with its `ksni` backend: no GTK on Linux. Off at first; switched on at the foot of Devices.
- `HIDES` is Windows only: Wayland cannot hide a window, a desktop without a tray would leave no way back,
  and eframe does not tell on macOS that the window was minimized. Elsewhere Minimize only minimizes.
- One `Tray` a run, shown or not: the crates keep the first event handlers they are given. An ask from the
  icon goes through a channel and wakes the window (`request_repaint`).
- `hint`: a number only from fresh readings; at most 127 UTF-16 units (Windows cuts there), faults first.
- A test never runs `logic` with `tray_on`: it would put an icon into the computer's own tray.

## For a screen reader

- What can be pressed or typed into has a name of its own on its page: `called(ui, name, |ui| …)` names the
  first widget it draws. A button that repeats says its row, "Connect: JK-TEST", the visible word first; the
  same battery found by a search has "Connect from the search: …", the Close of a result "Close the edit: …".
  A text field in `add_sized` is not `ui`'s own widget: `Response::accessible_name`.
  `every_control_has_a_name_of_its_own` (`mod.rs`) goes over every page, group, kind of device and edit in both
  languages, by `testing::each_control_has_its_name`: no control without a name, no two with the same.
- A live region is `settings::status` (the notice of old data, the result of a write or a command): one node by a
  name, read out when it comes and when the name changes, so nothing that counts goes into the name.
- A chart is a `Role::Image` named by each line's last, least and greatest value (`charts::in_words`): only a
  name, no line on the page.
- A reason stands in a line, not only on a hover, which the keyboard cannot open: why a link is lost (under
  its row, in place of it the failed connect's line, which has the same reason), why Show and Forget wait
  (below the rows, so that nothing moves under the pointer), why Start of a recording is off, its file's path,
  why nothing else can be changed while a sent edit is open (by its result, `settings::result`; above the
  cards of a page or a group that does not have its row, `elsewhere_note`, under the group tabs: they keep their
  place and the focus).

## The keyboard

- What is pressed and has colours of its own (`fill`, `stroke`: egui then draws neither focus nor hover) gets its
  line from `theme::edge` (`outline` round a button on the page): 2 px of the accent with the keyboard's focus,
  1 px under the mouse; a click's focus has no ring. `each_shows_mouse_and_focus` (`testing.rs`) draws a thing
  at rest, under the mouse and with the focus: a new kind of button gets a test with it.
- A stop of the focus is what can be pressed or typed into, each with a name. `Sense::click()` and `drag()`
  take the focus too: a surface that is only dragged takes `Sense::DRAG` (the title bar, the resize bands).
  Things that do the same are one stop.
- The window buttons are drawn after the page, in the room `top_bar` keeps for them: the focus goes in the
  order of drawing, and Close was once the second stop.
- `App::ui`: Page Down, Page Up, Home and End scroll the page unless a text field has the focus; the page follows
  the focus when the keyboard (or a screen reader) moves it (`follow`), never a click. Esc closes an open help
  alone; else it cancels the edit that is not sent (`settings::confirm`, where Cancel is); a sent one stays.
- `tab_walks_over_every_page_in_sight` goes over every page at 900 × 600, there and back.

## What the BMS does not send

An older BMS and an older firmware send only a part of the field table; the rest is 0 in the frame.

- The pages take a `Frame`, not its bytes: only a frame knows what the device sends (`Frame::reports`), and
  one made of bytes reports everything. Ask before showing a value, with `model.rs`'s `sent`; plain `num` is
  for what every protocol sends (the cells, pinned by a test).
- Settings, Status, Device, Service: no row for such a field, no tab or card without rows; the note of a
  group's rules (`fields::rules`) names the links there are. The Overview of a BMS keeps its rows and has
  «—»: `None` in `model::Overview` is "not sent", and `Some(None)` of a temperature is a sensor that is not
  connected ("NA"). No alarm word is not "no alarms", and an OVP that is not sent gives no "likely LFP".
- A device that sends no charge level (JK04) has another Overview, with no «—»: the large number is the
  difference between the cells, beside it whether it balances and which way, under it the pack voltage, the
  average cell and the balance current; right the highest and the lowest cell (`spread`, `extremes`); its card
  of cells has no line of the spread, the average and the extremes. Charts
  need no rule of their own: the hub's history has NaN for what is not sent, and a plot without a value is
  not drawn.
- The highest and the lowest cell are found among the voltages shown (`values::extremes`, `watch` too), not
  taken from the device's indexes, which may name others (10.07, 11.17); `get` and the CSV keep the indexes.
  The difference stays the device's own number, so it may differ from them by a few mV. The balance current
  is worded in one place, with its sign, in A (`Cells::balance_amps`).
- The Overview's "x of y Ah" and the time to full count with `full_charge_capacity`, the capacity
  the BMS measured; not sent or 0, with the setting (`Overview::full_ah`). The JK app counts with the
  setting. The line with the rated capacity is always the setting.
- The balancer at rest reads «Balancer off» when `balancer_enable` is 0, else "idle"
  (`model::Cells::balancer_off`): both Overviews take it from there. What the device does
  wins over its switch, and without the settings, or the field in them, it is "idle".
- The model's line (Overview, Device) names an older protocol: «JK02_24S», «JK04» (`model::older`); nothing for
  the usual one.
- An unknown protocol has an info frame only: the Device page shows it with the reason, every other page says
  so; all with the address of the repository's issues (plain text: eframe is built without what opens
  links, and the feature would bring a crate). Charts stay reachable while a CSV is recorded, for its Stop.
- `Hub::demo` tells and translates raw vectors as `drive` does it: `vector_hub!("jk02_24s-10.07")` in
  `gui/shots.rs`. `pages_show_only_what_the_device_sends` draws every page for 10.07, 7.1, JK04 3.3 and 8.0
  (`balancer_hub`) and 11.17: a new row needs nothing more. Seen on the vectors only, not on an older device.

## The look

- The approved mock-up (`~/Projects/rea/docs/jkble-mockup/`, FlatJack's style): the light and dark palettes
  of `theme.rs` (exact RGB; some shades moved from the mock-up's for contrast), page content 48 px from the sides and at most 1180 px wide, two columns 58 / 42
  with a 14 px gap, rows 34 px with a 1 px separator, the SOC numeral 86 px. Window 1280 × 860, minimum
  900 × 600 (tabs may wrap there).
- Contrast (#41): every text has 4.5 on what is behind it, buttons that are off apart.
  `every_text_has_enough_contrast` (`theme.rs`) holds the list of pairs in use, egui's own included (field,
  hint, selected text, hover): a new pair of colours goes into it. A main button's text is `Pal::on_accent`
  (white; dark in the dark theme). egui's selection fill stays its own: the accent was unreadable behind
  selected text. The chart axes' `label_spacing` is one number, not egui_plot's range: it
  fades the numbers inside the range (`no_text_of_the_charts_is_faded`).
- The cells are on the Overview, under the charge, not on a page of their own (a user's wish, 2027-01-02):
  rows of 28 px, in two columns from `cells::TWO_COLUMNS` on, one below it (the 900 px window).
- Corner radii, nested (the user, 2026-12-21): cards 12, tabs and buttons 8, pills / chips / small buttons
  6; the own frame's window buttons stay round.
- A tab never changes size or text position when selected, hovered, pressed or focused: every tab reserves
  the width of its bold text, the text is centred, every tab has the same stroke width (transparent when not
  selected). The selected tab has the card fill and a 1 px border; hover a subtle fill; focus a ring inside.
- `tabs_need` is the exact measure of the top bar's tab row; the device name in the chip gets the space left
  (68 pt floor), truncated with "…" and the full name on hover. The Ukrainian bar must stay on one row at the
  1152 pt this screen gives the default window. When the row does not fit, it steps its padding down
  (7 → 4), then its text (14.5 → 12.5 pt), before it wraps. The test loads egui's font, Adwaita, DejaVu,
  Noto and Ubuntu by path (skipping absent ones): CI's Ubuntu runners have DejaVu, which once wrapped the
  bar and kept CI red for three pushes.
- The font is the platform's UI font (`system_font()`: Segoe UI, SF, Adwaita Sans, Cantarell, Ubuntu,
  Noto, DejaVu; a variable font gets weight 400 and 650). Light or dark follows the system: on Linux from the XDG
  portal (`color-scheme` 1 → dark, 0 or 2 → light).
- A sign the system's font lacks comes from the fonts egui brings: `monochrome_emoji_fonts` (Segoe UI has no
  "⚠": Windows showed an empty box up to 0.3.0) and Hack. A new sign goes into
  `no_sign_depends_on_the_systems_font` (`theme.rs`); this machine's Adwaita Sans hides what is missing.
- Row values that may be long are truncated with "…" (the whole text on hover); bitmask values wrap.

## Own window frame on Linux (`frame.rs`)

The user's choice (2026-12-20; winit's client-side title bar looks foreign on GNOME): no system decorations,
the top bar is the title bar (a drag on its empty area moves the window, a double-click maximizes), GNOME's
round minimize / maximize / close buttons (the last stops of the keyboard's focus), resize bands along the
edges (none while maximized) kept clear of the scroll bar. Windows and macOS keep the system frame. The user tried it: "everything works".

## Language (`i18n.rs`)

- Every visible text is an `(en, uk)` pair through `Lang::t`; the field table carries both labels. The
  language: `LC_ALL` / `LC_MESSAGES` / `LANG`, else the OS locale (`sys-locale`; Windows and macOS);
  `uk` or `ru` → Ukrainian, else English; «Укр» / «Eng» in the top bar switches it, also for the next
  starts (`prefs.rs`).
- The Ukrainian must read as a Ukrainian writes it, in the window's own terms (Підключити, Записати,
  «Я розумію», балансувальний дріт). The user approved the settings group names
  (Коротке замикання; Тривоги, аварійний пуск; Заводські; Опір дротів) and the Overview's texts.
- One word for the state of a Bluetooth link: «підключено», «підключений», «Підключаюся…», «не підключено»,
  «відключено»; not «з'єднано» or «під'єднаний» (those are for wires and a charger). The link itself is
  «з'єднання» or «зв'язок».

## What is remembered (`prefs.rs`)

- One text file, `jkpulse/remembered.txt` in the user's configuration folder, a line per fact: the language
  once chosen by hand, the window's size and "maximized", and each battery a link has opened for
  (`Device::known`): address type (Linux cannot connect without it), id, advertised name. Nothing else of a
  BMS goes into it (the owner's yes of 2026-12-23 names just these). The README lists what is in it: keep
  the two in step.
- `App::remember`, in `logic`, says what is to be kept; `Keeper` writes it once it has not changed for 1 s
  (a window being resized), `on_exit` at once. Through a temporary file and a rename, mode 0600.
- What cannot be read is left out, a newer version's line too, and the next write drops it. A file that is
  there and cannot be opened is not written over. A write that fails is silent in the window (stderr).
- The size is without egui's zoom, else each start would shrink the window; maximized, the size before stays.
  The window's place is not kept: Wayland does not tell it.
  On macOS "maximized" is not kept either: egui-winit tells it there at the start only.
- Only `run` opens the user's file, never in a shot run; `App::with` has no keeper. A test takes a
  `prefs::tests::Temp` and `App::start`.

## Devices page

The batteries used before are there after a start, off, with Connect and Forget; nothing connects by itself.
Forget is on every device that is off and does not record; the one shown leaves the pages with no device.

The search lasts up to 12 s; Connect or Reconnect stops it. An empty search explains, first, that the module
takes one connection at a time (close the JK phone app), then distance and `bluetoothd` (`scan_message`).
Several devices can be connected; Show makes one current, and so does Connect when the one shown is off
(`App::connected`; a write that waits holds the page). Two devices with the same name get a
distinguishing tail (their `device_name`, else the end of the id). A device whose scan heard no name is
shown by its model from the Info frame, in the bar, on this page and in the tray (`devices::names`); a
scan row of a battery known from before takes its stored name, else its model (`nearby_name`). A scan
itself carries no model: a battery never connected is "Unnamed battery" (`UNNAMED`) until it is, and under
the rows stands how to learn its model and where to give it a name (`CONNECT_IT`, `NAME_IT`; the JK app renames with the same 0x9B). The RSSI shown is the
search's, greyed with "at the search" on hover. Under a device's row, the last failed connect in words («Не вдалося
підключитися: …»): a passing failure muted with the transport's own English text; a lasting one (the hub
gave up: the device is Disconnected, Connect tries again) red, a sentence of ours in both languages
(`failure`; the two-FFE1 case, matched on `bt::SEPARATE_FFE1` as `LOST` is, macOS only now, says it
should work on Linux and Windows; any other says JK Pulse cannot use the
module or adapter as it is, blaming neither (a raw OS error can be lasting too)), under it
the transport's text in a muted line, unless the sentence says the same. Never the library's name. Shots `connect-…`.
Bluetooth's usual errors (failed connect, lost link, failed search) read in Ukrainian with the system's words
on hover (`devices.rs` `system`, matched on the transports' words: keep the two in step); the recording's
errors the same way, by their kind (`charts.rs` `refused`).

## Screenshots (shot mode, debug builds only)

- `tools/shots.sh DIR [NAME...]` builds and runs them off the desktop, in a headless `mutter` of its own
  (four at once without a NAME), and leaves PNGs. A shot's name ends in theme and language: the split
  into four counts on it. Without `mutter`: `JKPULSE_SHOTS=DIR` by hand, in a window on the desktop.
- The mode itself: `JKPULSE_SHOTS=DIR ./target/debug/jkpulse` walks `shot_list()` with a demo hub built from the vectors
  (dummies only) and writes one PPM per shot; `JKPULSE_SHOTS_ONLY=a,b` narrows it. Names: page, state,
  theme, language (`busy-overview-light-uk`, `min-…` at 900 × 600, `stale-…` old data (`stale-up-…` with the
  link up, `stale-none-…` an off device that sent nothing), `alarm-…` the marks of two batteries,
  `remembered-…` the batteries of an earlier run, `unreached-…` one of them that cannot be reached,
  `night-…` the charts 8 hours after the link was lost,
  `stage-…` the edit's stages, `svc-…` the Service states, `show-…` the README's fault-free showcase,
  `old24-…` a JK02_24S device,
  `focus-…` the keyboard's focus on "Run…" and on an open edit's Cancel (also `min-…`),
  `unknown-…` one of an unknown protocol, `jk04-…` a JK04 balancer, `off-…` / `jk04-off-…` a
  balancer switched off, these also `min-…`). Clicks are ignored during a shot run.
- After a change to a page, take its shots (`tools/shots.sh DIR NAME`) and look at them
  before saying it is done: cut text, wrapped tabs and overlaps are only seen there.
- Tests that drive the UI build an `egui::Context`, run frames with synthetic input and read the shapes
  (e.g. the passcode draw test, the tab width tests).
