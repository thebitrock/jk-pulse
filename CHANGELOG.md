# Changelog

What is new in each release of JK Pulse, newest first. The part of a released version is put in front of
the text of its GitHub release.

## Unreleased

- JK Pulse has its own icon: in the window, in the Windows .exe (with its name and version) and in a Linux menu entry that comes in the archive.
- The foot of the Devices page says the version, that JK Pulse is unofficial, and where the repository is.
- The pale small texts are readable: greys, green, red and the blue of both themes have more contrast, and the main buttons of the dark theme have dark text.
- Windows: the program no longer needs Microsoft's Visual C++ runtime to be installed.
- Old readings are told as old on every page of a battery, also while it stays connected but has sent nothing for 5 seconds, and after a reconnect until a fresh reading is there.
- The notice about old data stays in sight while the page is scrolled, and a screen reader reads it out.
- With the link lost, the pages Settings, Device and Service tell the age of the settings they show, not only of the readings.
- The time a computer slept counts: last night's readings are no longer "12 s ago", and the emergency start does not go by them.
- A battery that is disconnected and has sent nothing says so and where to connect it, instead of "Waiting for the first readings…".
- Connect shows the battery just connected when the one on the pages is off.
- In Ukrainian a battery being connected reads «Підключаюся…».
- A value can be typed as the program shows it, in the window and on the command line: `−10`, `3,6 В`, a calibration with its unit (`53200 mV`). Another unit is refused, never converted.
- A calibration is shown before it is sent in the large unit too, beside the reading it replaces: `5 mA = 0.005 A, now 5.020 A`.
- A calibration outside its range, and 0 to 50 mA while current flows (it sets the zero point), needs the tick "I understand" or `--confirm KEY`.
- The command line says in one line what is wrong with a command, and shows that command's usage. An option that does not belong to the command is refused, no longer ignored.
- `jkpulse --version` prints the version.
- `jkpulse set NAME bt_passcode -` reads the new passcode from the standard input: typed as an argument it stays in the shell's history and shows in the list of processes.
- `set` and `cmd` say that they are looking for the device, which takes 20 seconds.
- `jkpulse keys | head -1` and an argument that is not UTF-8 no longer end in a crash.
- An alarm is seen on every page: "⚠" and the number of alarms beside the battery's name in the top bar and on the Devices page, "⚠" and the name for another connected battery. A click in the bar opens the Status page of that battery.
- A new alarm of any connected battery asks for attention, also while the window is minimized, and "⚠" stands in front of the window's title while there is one. A screen reader reads the alarm out.
- The Overview counts the alarms of the BMS's second alarm word too, as the Status page does; an alarm that both words have counts once.
- A MOSFET that is off reads "Charge off" or "Discharge off" on the Overview, no longer told by the colour alone.
- The window opens in the language and the size it was left with.
- The batteries used before are listed on the Devices page after a restart: Connect needs no search, Forget takes one off the list. Nothing connects by itself. The README says which file keeps this and what is in it.
- An answer the program does not know is told as unknown, no longer as a refusal: the value read back decides, and of a command it says that nobody knows whether it was done.
- A setting the BMS refused is read back by itself, in the window and by `set`, and its value stands beside the refusal.
- A screen reader tells every button and field by its row or battery, reads out the result of a write and of a command, and says the last, least and greatest value of each chart.
- While the result of a write or a command is open, the page says that nothing else can be changed until it is closed, and other pages say what to close first.
- Why a link was lost, the details of a connect that failed for good, and the whole path of a CSV recording, stand in a line, no longer only under the mouse.
- On a weak link on Windows a write that the BMS accepted is no longer told as not answered.
- Editing a setting starts from fresh settings: older than 10 seconds, they are read again before Write can be pressed. If the BMS does not send them, the edit says how old they are and needs the tick "I understand".
- When a setting was changed elsewhere meanwhile, the open edit shows the new value under "Was" and asks for the tick again.
- A write that was answered can be closed when the link drops before its value is read back: the edit says that the value was not read back, and the other settings are no longer locked.
- A window that is closed while a write waits stays open up to 12 seconds, no longer 10, so that a slow answer on Windows still comes.
- The window works from the keyboard: the button that Enter will press has a blue ring, and the page follows it. The window's own buttons come last; on Linux Tab, Tab, Enter no longer closes the window.
- Page Down, Page Up, Home and End scroll the page. Esc closes an open help, then cancels an edit that was not sent.
- A button shows that the mouse is over it, and a typed value stands in the middle of its box.
- A search ends in time and says why when the system's Bluetooth does not answer, and Stop ends it at any moment. It takes the adapter that is on and never switches one on.
- On Linux a battery out of range, or an adapter that is off, is said in words within 15 seconds.
- Temperature limits that contradict each other are warned about, like the voltage limits.
- A battery never has two links at once, and a Bluetooth name changed to a shorter one stays.
- A line the Bluetooth module sends between the halves of a reading no longer shifts the values.
- `jkpulse watch` stays with the battery it began with, also when another has the same name, and leaves no empty CSV file when it finds none.
- The time to full, and "x of y Ah" on the Overview, count with the capacity the BMS measured, not with the one that was set.
- The Ukrainian texts read naturally, and a failed recording or a usual Bluetooth error is said in Ukrainian, with the system's words on the hover.
- The Status page shows the uptime and the time to sleep in days, hours and minutes, and the BMS's clock as a date and time.
- The help says how a BMS wakes after it switched itself off, what an inverter showed for two battery addresses, and why `uart4_protocol` may read 161.

## 0.2.0

- Older BMSes (firmware 10 and older, JK02_24S) and JK's active balancers (JK04) are read, in the window and on the command line. They are only read: nothing is written to them.
- The protocol of a device is told from its own frames; a device whose protocol is not known shows its model and versions and the reason.
- Only what a BMS sends is shown, compared with and set: no more zeros or foreign values from older firmware. On firmware 11 to 13 the settings it does not report can no longer be written.
- A voltage threshold that reads 0 V is shown and can be set (firmware 14 and newer).
- A balancer's Overview shows how far its cells are apart and what it does about it; a balancer that is switched off says so, and the numbers and words on the pages agree with one another.
- Telemetry that does not start by itself is asked for again.
- `JKPULSE_NO_BLUETOOTH` keeps the program off the radio.
- New pages: [which devices work](https://github.com/thebitrock/jk-pulse/blob/main/docs/devices.md), in English and Ukrainian.

## 0.1.1

- Windows: the program talks to the BMS through its own GATT link, so a module with two `FFE1` characteristics works there.
- A failed connect says why, and a failure that will not pass is no longer retried.

## 0.1.0

The first release.

- A window and a command line for JK-PB BMSes (JK02) over Bluetooth, for Linux, Windows and macOS, in English and Ukrainian, light and dark.
- Live readings, every cell, alarms in words, settings in the BMS's own groups, with a help text for every field.
- Guarded writes: the BMS's answer in words, then the value read back.
- Several batteries at once, charts of the last two hours, CSV recording.
