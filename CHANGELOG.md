# Changelog

What is new in each release of JK Pulse, newest first. The part of a released version is put in front of
the text of its GitHub release.

## 0.3.2

- **The Overview shows the cells too:** each cell's voltage, its deviation from the average and its balance wire stand under the charge, so there is no separate Cells page to switch to.
- **A battery whose search heard no name is shown by its model:** once connected, the window, the tray and the search take the Bluetooth name from the battery's own Info frame, and fall back to its model when that has none either, instead of "(no name)". Before that it is an "Unnamed battery", and the search says how to learn its model and where to give it a name.

## 0.3.1

- On Windows the warning sign "⚠" is drawn again; there was an empty box in its place.

## 0.3.0

- **Alarms are seen on every page:** "⚠" and their number stand beside the battery's name, for the other connected batteries too, and a new alarm asks for attention even while the window is minimized.
- **Old readings are told as old:** on every page once a battery has been silent for 5 seconds, after a lost link and after the computer slept. The emergency start never goes by them.
- **Dangerous values are warned about first:** a calibration outside its range or a zero point set while current flows, and temperature limits that contradict each other. Such a value needs the tick "I understand" or `--confirm KEY`.
- **The window works without a mouse and with a screen reader:** every field and button is reached by the keyboard and has a name, and the result of a write is read out.
- **An icon in the tray tells the charge:** point at it to see whether each connected battery is charging or discharging and its percent. On Windows a minimized window hides there. Off at first: switch it on at the foot of the Devices page.
- **Windows needs nothing else installed:** Microsoft's Visual C++ runtime is no longer required.

### The window

- The batteries used before are remembered: after a restart Connect needs no search. Nothing connects by itself, and Forget takes a battery off the list.
- It opens in the language and the size it was left with, and has its own icon, in the Linux menu too.
- Small texts, buttons and both themes have more contrast, and a MOSFET that is off is said in words, no longer by the colour alone.
- Reasons and details stand in a line, no longer only under the mouse: why a link was lost, why a connect failed for good, where a recording is saved.
- A battery that is not connected or cannot be reached says so on every page and points to the Devices page, where the reason stands, instead of "Waiting for the first readings…".
- The charts say when the last readings are older than the two hours they show.
- The Overview counts the alarms of the BMS's second alarm word too. The time to full and "x of y Ah" go by the capacity the BMS measured, not by the one that was set.
- The Status page shows the uptime and the time to sleep in days, hours and minutes, and the BMS's clock as a date and time.
- The BMS's clock and this PC's are shown in the computer's time zone, no longer in UTC. What is sent to the BMS has not changed.
- Esc closes a help or cancels an edit that was not sent; Page Up, Page Down, Home and End scroll the page.
- The Ukrainian texts read naturally, and the usual Bluetooth errors are in Ukrainian.
- The help names the source of what it says, such as "from the firmware", and the mark "not verified" is gone, on the command line too.
- The help says how a BMS wakes after it switched itself off, and more about battery addresses and protocols.
- The foot of the Devices page says the version, that JK Pulse is unofficial, and where the repository is.

### Settings and commands

- After an emergency start, or a new duration of it, the window shows "Time left" only from a reading that came after the BMS's answer. Before, it could still say "not running" from an older reading.
- A value can be typed as the program shows it, in the window and on the command line: `−10`, `3,6 В`, a calibration with its unit (`53200 mV`). Another unit is refused, never converted.
- A calibration is shown before it is sent in the large unit too, beside the reading it replaces: `5 mA = 0.005 A, now 5.020 A`.
- An edit starts from fresh settings. When the setting changes elsewhere meanwhile, the edit shows the new value and asks for the tick again.
- A setting the BMS refused is read back too, and an answer the program does not know is told as unknown, no longer as a refusal.
- A Bluetooth name changed to a shorter one stays as it was typed.
- A write that was answered no longer locks the other settings when its value could not be read back.

### The command line

- What is wrong with a command is said in one line, with what the command takes and how to type it. An option of another command is refused, no longer ignored.
- `jkpulse --version` prints the version.
- `jkpulse set NAME bt_passcode -` reads the new passcode from the standard input: typed as an argument it stays in the shell's history and shows in the list of processes.
- `set` and `cmd` say that they are looking for the device, which takes 20 seconds, and how to read a value whose read-back was lost.
- `jkpulse watch` stays with the battery it began with, also when another has the same name, and leaves no empty CSV file.
- `jkpulse keys | head -1` and an argument that is not UTF-8 no longer end in a crash.

### Bluetooth

- A search ends in time and says why when the system's Bluetooth does not answer. It never switches an adapter on.
- On Linux a battery out of range, or an adapter that is off, is said in words within 15 seconds.
- On a weak link on Windows a write that the BMS accepted is no longer told as not answered.
- A battery never has two links at once.
- Values no longer shift when the Bluetooth module sends a line of its own in the middle of a reading.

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
