<p align="center">
  <img src="docs/img/readme/hero-en.png" alt="JK Pulse: the Overview page of the window, a battery charging, in front of the Cells page in the dark theme" width="100%">
</p>

<h3 align="center">Your JK BMS on your computer, over Bluetooth<br>Ваша JK BMS на комп'ютері, через Bluetooth</h3>

<p align="center">
JK Pulse reads JK BMS batteries and active balancers from a Linux, Windows or Mac computer:<br>every reading the device sends, charts and CSV. Settings can be changed on the newer ones (JK02_32S). A window and a command line. Open source, no account, no cloud.
</p>
<p align="center">
JK Pulse читає BMS і активні балансири JK з комп'ютера на Linux, Windows чи macOS:<br>кожен показник, який надсилає пристрій, графіки й CSV. Налаштування змінює на новіших (JK02_32S). Вікно й командний рядок. Відкритий код, без облікового запису, без хмари.
</p>

<p align="center">
  <a href="LICENSE"><img alt="MIT licence" src="https://img.shields.io/badge/licence-MIT-2ea44f?style=for-the-badge"></a>
  <a href="https://github.com/thebitrock/jk-pulse/actions/workflows/build.yml"><img alt="Build" src="https://img.shields.io/github/actions/workflow/status/thebitrock/jk-pulse/build.yml?branch=main&style=for-the-badge&label=build"></a>
  <a href="https://github.com/thebitrock/jk-pulse/releases"><img alt="Latest pre-release" src="https://img.shields.io/github/v/release/thebitrock/jk-pulse?include_prereleases&style=for-the-badge&label=pre-release&color=3c8cdc"></a>
  <img alt="Linux, Windows, macOS" src="https://img.shields.io/badge/Linux%20%C2%B7%20Windows%20%C2%B7%20macOS-6b7a89?style=for-the-badge">
</p>

<p align="center">
  <b><a href="#english">English</a></b> &nbsp;·&nbsp; <b><a href="#українська">Українська</a></b> &nbsp;·&nbsp; <b><a href="https://github.com/thebitrock/jk-pulse/releases">⬇️ Download / Завантажити</a></b> &nbsp;·&nbsp; <a href="LICENSE">Licence / Ліцензія</a>
</p>

> [!IMPORTANT]
> **Unofficial:** not affiliated with JK BMS / Jikong. **Pre-release:** it can change a battery's
> settings. Start by reading. No warranty (MIT licence).
>
> **Found an error, or your device behaves differently?**
> [Open an issue](https://github.com/thebitrock/jk-pulse/issues) with the model, the firmware and
> what you saw; no serial number, no passcodes, no Bluetooth name or address.
>
> **Неофіційний:** не пов'язаний з JK BMS / Jikong. **Попередня версія:** програма може змінювати
> налаштування батареї. Почніть із читання. Без гарантій (ліцензія MIT).
>
> **Знайшли помилку або ваш пристрій поводиться інакше?**
> [Відкрийте issue](https://github.com/thebitrock/jk-pulse/issues): модель, прошивка й що ви
> побачили; без серійного номера, паролів, назви в Bluetooth і адреси.

---

## English

**JK Pulse** connects to a **JK BMS** over Bluetooth LE, the same link the JK phone app uses,
and shows everything it says in a desktop window: the charge, every cell, every alarm, every
setting. It is developed against a JK-PB2A16S20P with firmware 19.30. It also reads BMSes with
firmware 10 and older and JK's active balancers, but only reads them;
[which devices work](docs/devices.md).

### What it does

<table>
<tr>
<td width="33%" valign="top"><b>🔋 Every parameter</b><br>Live readings, every cell with its balance wire, alarms in words, and over a hundred settings in the BMS's own groups.</td>
<td width="33%" valign="top"><b>🛡️ Guarded writes</b><br>Risky settings ask "I understand", service actions the device's name. The BMS's answer is shown in words, then the value is read back.</td>
<td width="33%" valign="top"><b>🔀 Several batteries</b><br>Connect several BMSes at once and choose which one to show. Each keeps its link, reconnects by itself and keeps two hours of history.</td>
</tr>
<tr>
<td valign="top"><b>📈 Charts and CSV</b><br>Voltage, current, SOC, cell spread and temperatures over the last two hours; every reading recorded to a CSV file if you like.</td>
<td valign="top"><b>💻 Linux, Windows, macOS</b><br>One program: a window, and a command line for scripts. On Linux no root is needed, only <code>bluetoothd</code> and a desktop with OpenGL.</td>
<td valign="top"><b>🌐 Ukrainian and English</b><br>Taken from your system's language, or as you last chose in the top bar. Light or dark, as your system is set.</td>
</tr>
</table>

### 🖥️ Every page

<p align="center"><img src="docs/img/readme/pages-en.gif" width="820" alt="The window's pages in turn: Overview, Cells, Status, Settings with a guarded edit, Device, Service with a command waiting for the device's name, Charts and Devices"></p>

**Overview** for a glance: the charge, the current and the time to full, the switches, the alarms.
**Cells**: each cell's deviation from the average and its balance wire. **Status**: every reading
and every alarm in words. **Settings** in the BMS's groups, each change checked against the
firmware's range, the voltage chain and the order of the temperature limits before it goes.
**Device**: names, passcodes (masked), the BMS's clock against your PC's. **Service**: the BMS's
commands, behind its name. **Charts** and the CSV recording. **Devices**: the search and your
batteries.

### 🌗 Light or dark

<p align="center">
  <img src="docs/img/readme/en/light.png" width="49%" alt="The Settings page, light theme: an edit of the charge voltage with its warning and the &quot;I understand&quot; tick">
  <img src="docs/img/readme/en/dark.png" width="49%" alt="The Device page, dark theme: the names, the passcodes masked, the BMS's clock against the PC's, the model and versions">
</p>

<sub>Every picture is the window's demo mode: the test data of the source, with dummy names (JK-TEST), no real device.</sub>

### ⬇️ Install

Download the archive for your system from [Releases](https://github.com/thebitrock/jk-pulse/releases)
(pre-releases for now), unpack it and start `jkpulse` (`jkpulse.exe` on Windows): with no
arguments it opens the window. Archives: Linux x86_64 and arm64 (glibc 2.35 or newer), Windows
x86_64, macOS arm64 and x86_64, with `SHA256SUMS`. GitHub Actions builds them from the tagged
source. What each release brings:
[the changelog](https://github.com/thebitrock/jk-pulse/blob/main/CHANGELOG.md).

- **Linux:** works without root, with `bluetoothd` running, in a desktop session (X11 or Wayland)
  with OpenGL. The program talks ATT itself over its
  own socket, because BlueZ's D-Bus GATT client shows no services of these modules.
- **Linux menu entry:** in the unpacked folder (`~/.local/bin` must be in the desktop's `PATH`):
  ```sh
  mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
  cp jkpulse ~/.local/bin/
  cp jkpulse.desktop ~/.local/share/applications/
  cp jkpulse.png ~/.local/share/icons/hicolor/256x256/apps/
  ```
- **macOS:** allow Bluetooth for the terminal you start it from (System Settings → Privacy &
  Security → Bluetooth). The binary is not signed or notarized: allow it once with
  `xattr -d com.apple.quarantine jkpulse`. The id `scan` shows is a CoreBluetooth UUID, not an
  address. A module with two `FFE1` characteristics (some newer ones) does not work on macOS yet.
- **Windows:** the binary is not signed, so SmartScreen warns. The program talks GATT through
  Windows' own interface, so a module with two `FFE1` characteristics should work, as on Linux.
- **One connection:** a BMS takes one Bluetooth connection at a time. Close the JK app (or another
  client) before you search: while it is connected the BMS does not show up. While JK Pulse is
  connected, the app cannot connect.

**Build from source** with Rust stable:

```sh
cargo build --release      # the program: target/release/jkpulse
cargo test
```

On Linux a C compiler is all it needs besides Rust: libdbus is built from its vendored source, and
CI installs no packages. Releases: push a tag `vX.Y.Z`; `.github/workflows/build.yml` tests and
builds every target and publishes a pre-release only when all of them succeeded.

### 📖 Field reference and troubleshooting

- **Every field and command**, with the help the window shows behind its "i" button, by page and
  group: [English](docs/fields.md) · [Українська](docs/fields.uk.md). It is generated from the
  source, and a test fails when it is out of date.
- **Which devices work**, by protocol, with what is read and changed:
  [English](docs/devices.md) · [Українська](docs/devices.uk.md).
- **Troubleshooting** (nothing found, a link that drops, Linux, Windows, macOS):
  [English](docs/troubleshooting.md) · [Українська](docs/troubleshooting.uk.md).

### ⌨️ Command line

```
jkpulse                               the window
jkpulse scan                          the JK-BMS devices in range: name, RSSI, id
jkpulse keys                          every field key and command
jkpulse keys KEY                      one key's help, range, write guard, register and code
jkpulse --version                     the version of this program
jkpulse info NAME [--show-passcodes]  `protocol = JK02_32S` (or JK02_24S, JK04), then device
                                      info and settings, a line each: `key = value`,
                                      a code with its name: `port_switch = 0 (CAN)`; the
                                      value is the first word after `= `
jkpulse watch NAME [--csv FILE]       a line per telemetry frame; reconnects to the same
                                      device until Ctrl-C
jkpulse get NAME KEY...               the fields named, as `info` shows them
jkpulse set NAME KEY VALUE [--confirm KEY] [--service NAME]
                                      write one setting, then read it back
jkpulse cmd NAME KEY [VALUE] [--confirm KEY] --service NAME
                                      send a command (`clock` with no VALUE: now)
```

The guards are the window's. A Careful field and any write or command with a warning (a value outside
the range, a code the BMS does not list) need `--confirm KEY` (the key again); a Service field and
every command need `--service NAME`, the device's advertised name. A calibration is shown first,
beside the reading it replaces: `5 mA = 0.005 A, now 5.020 A`. `emergency_on` and `emergency_off` print the time
left first and go only while it is 0 (On) or above 0 (Off): 0x6B may toggle, so a second one
could cancel a running start. Without the flag it needs, `set` or `cmd` shows what it would do
and sends nothing.

`set` and `cmd` work on a BMS that speaks JK02_32S (firmware 11 and newer), and `set` only on a
field it sends. An older device (JK02_24S, JK04) is only read: whatever the flags, they send nothing
and end with the reason. `jkpulse --help` has the rest.

<details>
<summary>The details</summary>

- `NAME` is the device's advertised name or its id, as `scan` shows them; exactly one device must
  match, otherwise the command lists what it saw and does nothing. `info`, `get` and `watch` stop
  scanning as soon as the device is heard, so a second one with the same name may go unseen (use
  the id then); `set` and `cmd` listen the whole 20 s and refuse a name heard twice.
- `VALUE` takes `,` or `.` as the decimal point and `-` or `−` as the minus sign, and the unit may
  follow, in English or in Ukrainian (`3,6`, `3.6V` or `3,6В`). Another unit is refused, never
  converted. `jkpulse keys` lists the units of the fields; a calibration's unit is in its name. A
  value with a space in it goes in quotes. The value of a command is a whole number, without `,`
  and `.` (`53200`, not `53,200`).
- What a BMS does not send (an older one sends less) is never printed as 0: `info` and `watch` leave
  it out, and `get` of it prints nothing and fails.
- A cell that is not there is sent, as 0.000 V (from 17 on with a 16-cell device): `get` and the CSV
  have it so. `cell_mask` names the cells that exist: `cell_mask = 65535 (1–16)`; in the CSV the
  number alone, where bit 0 is cell 1.
- Of a BMS whose protocol is not known, `info` prints the model, the versions and the reason, with
  exit status 1; `watch`, `get` of a reading, `set` and `cmd` end with the reason and 1 too. Please
  [tell us about it](https://github.com/thebitrock/jk-pulse/issues): the model, the versions and the
  reason, without the device's Bluetooth name and address.
- Passcodes stay masked except in `info --show-passcodes`. A new passcode typed as an argument
  stays in the shell's history and shows in the list of processes. With `-` as the value `set`
  reads it from the standard input instead, one line:
  `jkpulse set NAME bt_passcode - --confirm bt_passcode`.
- `info`, `get`, `set` and `cmd` try a failing connect up to 4 times, 2 s apart (a weak signal often
  kills the first seconds of a link); `watch` keeps trying until Ctrl-C. A `NAME` that matches no
  device or several ends any of them at once, and so does a module this program cannot use (it
  has `FFE0` but no `FFE1` to write and to notify with): it is reported at once, with no retry,
  unless a link to it opened in an earlier try. A write is never sent before the link is up, so a
  retry cannot repeat one.
- The exit status is 0 only on success; for `set`: the BMS accepted the write and the value read
  back is the one written; for `cmd`: the BMS accepted it, and that answer is sure to be the
  command's (an acknowledgement carries no code, so after a request that got no answer in time
  the next one may be that request's: `cmd` then says so).

</details>

### 📄 The CSV file

The window records from the **Charts** page (CSV recording), the command line with
`jkpulse watch NAME --csv FILE`. The file must be new: an existing one is refused, never
overwritten. `watch` makes it with the first row, so one that found no battery leaves no file.

- **One row for each telemetry frame.** Nothing of the settings, the names, the serial number or the
  passcodes goes in.
- **Columns:** `time`, then every telemetry value under its key, in the order `jkpulse keys` lists
  them (the Cells group, then Status). They are the same for every BMS.
- **`time`** is the computer's clock in seconds since 1970 (UTC), to the millisecond.
- **Values** are plain numbers with a dot as the decimal point, without units. The unit is the one
  `jkpulse keys` shows: V, A, W, Ah, %, °C, mΩ, mV, s. On / off is 1 / 0; a code or a set of alarm
  bits is its number.
- **An empty cell** is a value this BMS does not send; **`NA`** is a temperature sensor that is not
  connected.
- **Size:** with firmware 19.30 a row is about 540 bytes and comes about every 0.4 s, so a recording
  grows by about 125 MB a day. An older BMS writes less.
- **In a spreadsheet:** import it with the comma as the separator and the dot as the decimal point
  (LibreOffice: language English (USA) in the import window). The date and time (UTC) of a row:
  `=A2/86400+DATE(1970,1,1)`, formatted as date and time. A sheet holds about a million rows, some
  four days of recording.

### 🔋 Icon in the tray

Switch it on at the foot of the **Devices** page. Point at the icon to see whether each connected
battery is charging or discharging and its charge in percent; a red dot on it means a fault. Its menu
opens the window and quits. On Windows a minimized window hides in the tray, and JK Pulse goes on
there; on Linux and macOS it is minimized as usual. Some Linux desktops (GNOME) show tray icons only with
an extension.

### 💾 What the window remembers

The window opens in the language and the size it was left with, and lists the batteries used before
on the **Devices** page: Connect needs no search. Nothing connects by itself. This is kept in one
small text file on your computer:

- **Linux:** `~/.config/jkpulse/remembered.txt` (or in `$XDG_CONFIG_HOME`)
- **Windows:** `%APPDATA%\jkpulse\remembered.txt`
- **macOS:** `~/Library/Application Support/jkpulse/remembered.txt`

In it: the language, once you have chosen one; the window's size and (not on macOS) whether it was
maximized; whether the tray icon is on; and for each battery that was connected its Bluetooth name, its address (on macOS an id)
and the address's type. No passcodes, no readings, no settings of the battery. The serial number is
in it only if the battery's Bluetooth name holds it. On Linux and macOS only you can read the file.
**Forget** beside a disconnected battery takes it out; delete the file while JK Pulse is closed to
start afresh. The command line does not use it.

### 🛡️ Safe by design

- **Only JK02_32S is changed** (firmware 11 and newer). An older BMS, an active balancer and a
  device whose protocol is not known are only read: they get the two requests for data and nothing
  else. A setting the BMS does not send is not changed either. No confirmation opens this lock.
- **Careful settings** (a wrong value can stop charging or discharging) need the tick "I
  understand", and so does any value with a warning: outside the firmware's range, breaking the
  voltage chain (UVP < … < RCV < OVP) or the order of the temperature limits (a protection and its
  recovery, the heater's start and stop), a code this BMS does not list, the zero point of the
  current set while current flows.
- **Service actions** (commands such as restart or factory reset, and fields such as the emergency
  start's duration) need the device's Bluetooth name typed.
- **Nothing is rounded or clamped:** a value between two steps of a field is refused; a value
  outside the range goes as you typed it, and only after its warning is ticked.
- **One request at a time** per battery, and a write is never sent twice. If the link drops while
  a write waits for its answer, the window says the result is unknown and offers Read back.
- **Four codes are never sent** (0xFF, 0xA3, 0xC4, 0xFE): the request builder refuses them, with no
  override.
- **The BMS's answer in words** (accepted, out of range, not supported), then the value read back
  and compared with the one written.
- **Passcodes** are masked until you press Show, and masked again when the page or the device
  changes or the link drops. They are never logged, and the CSV holds only telemetry: no settings,
  names, serial or passcodes.

### 🤝 Contributing

- **Bug reports:** open an issue with what you did, what you expected and what happened, the BMS's
  model and firmware (the Overview shows them), the version of JK Pulse (`jkpulse --version`) and
  your system. Leave out your BMS's serial number and passcodes, its Bluetooth name and address.
- **Other JK models and firmware:** the most useful reports. Tell us how reading works on yours, and
  what a write or a command did on a battery you can afford to experiment with.
- **Windows and macOS:** tell us how scanning, connecting and reading work on your computer.
- **Translations:** every text is an English and Ukrainian pair in the source; better wording in
  either is welcome.

### Licence

MIT, see [LICENSE](LICENSE). JK Pulse is an unofficial client, not affiliated with JK BMS / Jikong.
Each release archive also holds `THIRD-PARTY-NOTICES.txt`: the licences of the open-source
crates, fonts and (on Linux) libdbus the program is built from, written by `tools/notices.py`.

---

## Українська

<p align="center">
  <img src="docs/img/readme/hero-uk.png" alt="JK Pulse: сторінка «Огляд» вікна, батарея заряджається, перед сторінкою «Комірки» в темній темі" width="100%">
</p>

**JK Pulse** з'єднується з **BMS JK** через Bluetooth LE, той самий зв'язок, що й у застосунку
JK на телефоні, і показує все, що вона повідомляє, у вікні на комп'ютері: заряд, кожну комірку,
кожну тривогу, кожне налаштування. Розробляється на JK-PB2A16S20P з прошивкою 19.30. BMS із прошивкою
10 і старішою й активні балансири JK вона теж читає, але лише читає;
[які пристрої працюють](docs/devices.uk.md).

### Що вона робить

<table>
<tr>
<td width="33%" valign="top"><b>🔋 Усі параметри</b><br>Показники наживо, кожна комірка з балансувальним дротом, тривоги словами й понад сотня налаштувань у групах самої BMS.</td>
<td width="33%" valign="top"><b>🛡️ Захищений запис</b><br>Ризиковані налаштування питають «Я розумію», службові дії — назву пристрою. Відповідь BMS показано словами, потім значення перечитується.</td>
<td width="33%" valign="top"><b>🔀 Кілька батарей</b><br>Підключіть кілька BMS одночасно й виберіть, яку показувати. Кожна тримає свій зв'язок, сама з'єднується знову й зберігає дві години історії.</td>
</tr>
<tr>
<td valign="top"><b>📈 Графіки й CSV</b><br>Напруга, струм, SOC, розкид комірок і температури за останні дві години; за бажанням кожен показник записується у файл CSV.</td>
<td valign="top"><b>💻 Linux, Windows, macOS</b><br>Одна програма: вікно й командний рядок для скриптів. На Linux права root не потрібні, лише <code>bluetoothd</code> і робочий стіл з OpenGL.</td>
<td valign="top"><b>🌐 Українська й англійська</b><br>Мова береться із системи або та, яку ви востаннє вибрали у верхній панелі. Світла чи темна тема, як у системі.</td>
</tr>
</table>

### 🖥️ Усі сторінки

<p align="center"><img src="docs/img/readme/pages-uk.gif" width="820" alt="Сторінки вікна по черзі: «Огляд», «Комірки», «Стан», «Налаштування» із захищеною зміною, «Пристрій», «Сервіс» з командою, що чекає на назву пристрою, «Графіки» й «Пристрої»"></p>

**Огляд** з першого погляду: заряд, струм і час до повного заряду, ключі, тривоги. **Комірки**:
відхилення кожної від середнього та її балансувальний дріт. **Стан**: кожен показник і кожна
тривога словами. **Налаштування** в групах BMS; кожну зміну перед записом звіряють із межами
прошивки, ланцюжком напруг і порядком температурних порогів. **Пристрій**: назви, паролі
(приховані), годинник BMS проти годинника комп'ютера. **Сервіс**: команди BMS (потрібна її назва).
**Графіки** й запис у CSV. **Пристрої**: пошук і ваші батареї.

### 🌗 Світла чи темна

<p align="center">
  <img src="docs/img/readme/uk/light.png" width="49%" alt="Сторінка «Налаштування», світла тема: зміна напруги заряду з попередженням і позначкою «Я розумію»">
  <img src="docs/img/readme/uk/dark.png" width="49%" alt="Сторінка «Пристрій», темна тема: назви, приховані паролі, годинник BMS проти годинника комп'ютера, модель і версії">
</p>

<sub>Усі зображення — демонстраційний режим вікна: тестові дані з коду, вигадані назви (JK-TEST), жодного справжнього пристрою.</sub>

### ⬇️ Встановлення

Завантажте архів для своєї системи з [Releases](https://github.com/thebitrock/jk-pulse/releases)
(поки що попередні версії), розпакуйте й запустіть `jkpulse` (`jkpulse.exe` на Windows): без
аргументів відкривається вікно. Архіви: Linux x86_64 і arm64 (glibc 2.35 або новіша), Windows
x86_64, macOS arm64 і x86_64, із `SHA256SUMS`. Їх збирає GitHub Actions з коду, позначеного тегом.
Що нового в кожному випуску:
[журнал змін](https://github.com/thebitrock/jk-pulse/blob/main/CHANGELOG.md) (англійською).

- **Linux:** працює без root, коли запущено `bluetoothd`, у сеансі робочого столу (X11 або Wayland)
  з OpenGL. Програма сама працює напряму через ATT на власному
  сокеті, бо клієнт GATT у BlueZ через D-Bus не бачить сервісів цих модулів.
- **Пункт меню на Linux:** у розпакованій теці (`~/.local/bin` має бути в `PATH` робочого столу):
  ```sh
  mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
  cp jkpulse ~/.local/bin/
  cp jkpulse.desktop ~/.local/share/applications/
  cp jkpulse.png ~/.local/share/icons/hicolor/256x256/apps/
  ```
- **macOS:** дозвольте Bluetooth терміналу, з якого запускаєте (Системні параметри → Приватність і
  безпека → Bluetooth). Програма не підписана й не нотаризована: дозвольте її один раз командою
  `xattr -d com.apple.quarantine jkpulse`. Ідентифікатор, який показує `scan`, — це UUID
  CoreBluetooth, а не адреса. Модуль із двома характеристиками `FFE1` (деякі новіші) на macOS поки
  не працює.
- **Windows:** програма не підписана, тож SmartScreen попереджає. Програма працює напряму через GATT
  (власний інтерфейс Windows), тож модуль із двома характеристиками `FFE1` має працювати, як і на
  Linux.
- **Одне з'єднання:** BMS приймає лише одне з'єднання Bluetooth. Закрийте застосунок JK (чи інший
  клієнт), перш ніж шукати: поки він підключений, BMS не видно. Поки підключений JK Pulse,
  застосунок підключитися не може.

**Збирання з коду** на Rust stable:

```sh
cargo build --release      # програма: target/release/jkpulse
cargo test
```

На Linux, крім Rust, потрібен лише компілятор C: libdbus збирається з вбудованого коду, а CI не
встановлює жодних пакетів. Випуск: надішліть тег `vX.Y.Z`; `.github/workflows/build.yml` тестує й
збирає всі цілі та публікує попередню версію, лише коли всі вдалися.

### 📖 Довідник полів і усунення несправностей

- **Усі поля й команди** з довідкою, яку вікно показує за значком «i», за сторінками й групами:
  [English](docs/fields.md) · [Українська](docs/fields.uk.md). Його створюють з коду, а тест
  падає, коли він застарів.
- **Які пристрої працюють**, за протоколами, що читається й змінюється:
  [English](docs/devices.md) · [Українська](docs/devices.uk.md).
- **Усунення несправностей** (нічого не знайдено, зв'язок обривається, Linux, Windows, macOS):
  [English](docs/troubleshooting.md) · [Українська](docs/troubleshooting.uk.md).

### ⌨️ Командний рядок

```
jkpulse                               вікно
jkpulse scan                          пристрої JK-BMS поруч: назва, RSSI, ідентифікатор
jkpulse keys                          усі ключі полів і команди
jkpulse keys KEY                      довідка про ключ, його межі, захист запису,
                                      регістр і код
jkpulse --version                     версія програми
jkpulse info NAME [--show-passcodes]  `protocol = JK02_32S` (або JK02_24S, JK04), далі дані
                                      пристрою й налаштування, по рядку `ключ = значення`,
                                      код із назвою: `port_switch = 0 (CAN)`; значення —
                                      перше слово після `= `
jkpulse watch NAME [--csv FILE]       рядок на кадр телеметрії; після обриву з'єднується
                                      з тим самим пристроєм, до Ctrl-C
jkpulse get NAME KEY...               названі поля, як їх показує `info`
jkpulse set NAME KEY VALUE [--confirm KEY] [--service NAME]
                                      записати одне налаштування й перечитати його
jkpulse cmd NAME KEY [VALUE] [--confirm KEY] --service NAME
                                      надіслати команду (`clock` без VALUE: зараз)
```

Захист той самий, що й у вікні. Полю «Обережно» й будь-якому запису чи команді з попередженням
(значення поза межами, код, якого немає у списку BMS) потрібен `--confirm KEY` (ще раз ключ);
службовому полю й кожній команді — `--service NAME`, назва, яку пристрій оголошує. Калібрування
спершу показується поруч із показом, який воно замінить: `5 mA = 0.005 A, now 5.020 A`. `emergency_on` і `emergency_off` спершу
друкують залишок часу й ідуть, лише коли він 0 (увімкнення) або більший за 0 (вимкнення): 0x6B
може перемикати, тож друга команда могла б скасувати аварійний пуск, що вже діє. Без потрібного
прапорця `set` чи `cmd` показує, що зробив би, і нічого не надсилає.

`set` і `cmd` працюють із BMS, яка говорить протоколом JK02_32S (прошивка 11 і новіша), а `set` —
лише з полем, яке вона надсилає. Старіший пристрій (JK02_24S, JK04) можна лише читати: з будь-якими
прапорцями вони нічого не надсилають і завершуються поясненням причини. Решта в `jkpulse --help`
(англійською).

<details>
<summary>Подробиці</summary>

- `NAME` — назва, яку оголошує пристрій, або його ідентифікатор, як їх показує `scan`; має
  збігтися рівно один пристрій, інакше команда перелічує, що побачила, і нічого не робить. `info`,
  `get` і `watch` припиняють пошук, щойно почують пристрій, тож другий з тією самою назвою може
  лишитися непоміченим (тоді вкажіть ідентифікатор); `set` і `cmd` слухають усі 20 с і
  відмовляються від назви, почутої двічі.
- `VALUE` приймає `,` або `.` як десятковий знак і `-` або `−` як мінус, а після числа може стояти
  одиниця, англійською чи українською (`3,6`, `3.6V` або `3,6В`). Іншу одиницю команда відхиляє й
  ніколи не перераховує. Одиниці полів показує `jkpulse keys`, одиниця калібрування стоїть у його
  назві. Значення з пробілом беріть у лапки. Значення команди — ціле число, без `,` і `.` (`53200`,
  а не `53,200`).
- Те, чого BMS не надсилає (старіші надсилають менше), ніколи не друкується як 0: `info` і `watch`
  це пропускають, а `get` такого поля нічого не друкує й завершується помилкою.
- Комірку, якої немає, BMS надсилає як 0.000 V (на пристрої з 16 комірками — від 17-ї): так її
  показують `get` і CSV. Наявні комірки називає `cell_mask`: `cell_mask = 65535 (1–16)`; у CSV —
  лише число, у якому біт 0 — це комірка 1.
- Якщо протокол BMS невідомий, `info` друкує модель, версії й причину, код виходу 1; `watch`, `get`
  показника, `set` і `cmd` теж завершуються цією причиною й кодом 1. Будь ласка,
  [напишіть нам про неї](https://github.com/thebitrock/jk-pulse/issues): модель, версії й причина, без
  назви пристрою в Bluetooth і його адреси.
- Паролі приховано скрізь, крім `info --show-passcodes`. Новий пароль, набраний у самій команді,
  лишається в історії оболонки, і його видно у списку процесів. Якщо замість значення поставити
  `-`, `set` прочитає пароль зі стандартного вводу, одним рядком:
  `jkpulse set NAME bt_passcode - --confirm bt_passcode`.
- `info`, `get`, `set` і `cmd` пробують невдале з'єднання до 4 разів з інтервалом 2 с (слабкий
  сигнал часто обриває перші секунди зв'язку); `watch` пробує до Ctrl-C. `NAME`, якому не
  відповідає жоден пристрій або відповідають кілька, завершує будь-яку з них одразу, як і модуль,
  яким ця програма не може користуватися (у ньому є `FFE0`, але немає `FFE1` для запису й
  сповіщень): про це кажуть одразу, без повторних спроб, хіба що зв'язок із ним уже відкривався в
  попередній спробі. Запис не надсилається, доки зв'язок не встановлено, тож повторна спроба не
  може його повторити.
- Код виходу 0 лише в разі успіху; для `set`: BMS прийняла запис, і перечитане значення —
  записане; для `cmd`: BMS прийняла команду, і ця відповідь напевно саме її (підтвердження не
  містить коду, тож після запиту, що не дістав відповіді вчасно, наступна може бути на той запит:
  тоді `cmd` про це каже).

</details>

### 📄 Файл CSV

У вікні запис вмикається на сторінці **«Графіки»** («Запис у CSV»), у командному рядку — командою
`jkpulse watch NAME --csv FILE`. Файл має бути новим: наявний відхиляється, ніколи не
перезаписується. `watch` створює його разом із першим рядком, тож якщо батареї не знайдено, файлу
не лишається.

- **Один рядок на кожен кадр телеметрії.** Налаштування, назви, серійний номер і паролі туди не
  потрапляють.
- **Стовпці:** `time`, далі кожне значення телеметрії під своїм ключем, у порядку, в якому їх
  перелічує `jkpulse keys` (група Cells, потім Status). Вони однакові для всіх BMS.
- **`time`** — годинник комп'ютера в секундах від 1970 року (UTC), з мілісекундами.
- **Значення** — прості числа з крапкою як десятковим знаком, без одиниць. Одиниця та, яку показує
  `jkpulse keys`: V, A, W, Ah, %, °C, mΩ, mV, s. Увімкнено / вимкнено — 1 / 0; код чи набір бітів
  тривог — його число.
- **Порожня клітинка** — значення, якого ця BMS не надсилає; **`NA`** — датчик температури, який не
  під'єднано.
- **Розмір:** із прошивкою 19.30 рядок займає близько 540 байтів і з'являється приблизно кожні
  0,4 с, тож запис росте приблизно на 125 МБ за добу. Старіша BMS пише менше.
- **У таблиці:** імпортуйте з комою як роздільником і крапкою як десятковим знаком (LibreOffice:
  мова «Англійська (США)» у вікні імпорту). Дата й час (UTC) рядка:
  `=A2/86400+DATE(1970;1;1)`, з форматом дати й часу. Аркуш уміщує близько мільйона рядків, це
  приблизно чотири доби запису.

### 🔋 Значок у треї

Вмикається внизу сторінки **Пристрої**. Наведіть курсор на значок, щоб побачити, заряджається чи
розряджається кожна підключена батарея і скільки в ній відсотків; червона крапка на значку означає
несправність. Меню значка відкриває вікно і завершує програму. У Windows згорнуте вікно ховається в
трей, а JK Pulse працює далі; у Linux і macOS воно згортається як завжди. Деякі стільниці Linux
(GNOME) показують значки в треї лише з розширенням.

### 💾 Що пам'ятає вікно

Вікно відкривається тією мовою й того розміру, з якими його закрили, а на сторінці **Пристрої** вже є
батареї, які ви підключали раніше: шукати їх знову не треба. Саме собою нічого не підключається. Усе
це зберігається в одному невеликому текстовому файлі на вашому комп'ютері:

- **Linux:** `~/.config/jkpulse/remembered.txt` (або в `$XDG_CONFIG_HOME`)
- **Windows:** `%APPDATA%\jkpulse\remembered.txt`
- **macOS:** `~/Library/Application Support/jkpulse/remembered.txt`

У ньому: мова, якщо ви її вибирали; розмір вікна й (не на macOS) чи було воно розгорнуте; чи ввімкнено значок у треї; для кожної
батареї, яку ви підключали, — її назва в Bluetooth, адреса (на macOS — ідентифікатор) і тип адреси.
Жодних паролів, показників чи налаштувань батареї. Серійний номер потрапляє туди, лише якщо він є в
назві батареї в Bluetooth. На Linux і macOS прочитати файл можете лише ви. **Забути** поруч із
відключеною батареєю вилучає її з файлу; щоб почати з чистого аркуша, видаліть файл, коли JK Pulse
закрито. Командний рядок цим файлом не користується.

### 🛡️ Безпечна за задумом

- **Змінює лише JK02_32S** (прошивка 11 і новіша). Старішу BMS, активний балансир і пристрій із
  невідомим протоколом програма тільки читає: надсилає їм два запити по дані й більше нічого.
  Налаштування, якого BMS не надсилає, теж не змінює. Жодне підтвердження цього не обходить.
- **Налаштування «Обережно»** (хибне значення може зупинити заряд або розряд) потребують позначки
  «Я розумію», і так само будь-яке значення з попередженням: поза межами прошивки, що порушує
  ланцюжок напруг (UVP < … < RCV < OVP) чи порядок температурних порогів (захист і його
  відновлення, увімкнення й вимкнення підігріву), з кодом, якого немає у списку цієї BMS, або
  нульова точка струму, коли струм тече.
- **Службові дії** (команди на кшталт перезапуску чи скидання до заводських налаштувань і поля на
  кшталт тривалості аварійного пуску) потребують введеної назви пристрою в Bluetooth.
- **Нічого не округлюється й не обрізається:** значення між двома кроками поля відхиляється;
  значення поза межами йде так, як ви його ввели, і лише після позначки під попередженням.
- **Один запит за раз** для кожної батареї, і запис ніколи не надсилається двічі. Якщо зв'язок
  обривається, поки запис чекає відповіді, вікно каже, що результат невідомий, і пропонує
  «Прочитати».
- **Чотири коди не надсилаються ніколи** (0xFF, 0xA3, 0xC4, 0xFE): побудова запиту їх відхиляє, і
  обійти це не можна.
- **Відповідь BMS словами** (прийнято, поза межами, не підтримується), потім значення
  перечитується й порівнюється із записаним.
- **Паролі** приховано, доки ви не натиснете «Показати», і приховано знову, коли змінюється
  сторінка чи пристрій або обривається зв'язок. Вони ніколи не потрапляють у журнал, а CSV містить
  лише телеметрію: жодних налаштувань, назв, серійного номера чи паролів.

### 🤝 Як долучитися

- **Повідомлення про помилки:** відкрийте issue: що ви зробили, чого чекали й що сталося, модель і
  прошивка BMS (їх видно на «Огляді»), версія JK Pulse (`jkpulse --version`) та ваша система. Не
  додавайте серійний номер і паролі своєї BMS, її назву в Bluetooth і адресу.
- **Інші моделі та прошивки JK:** такі повідомлення найкорисніші. Розкажіть, як працює читання на
  вашій і що зробив запис чи команда на батареї, з якою можна експериментувати.
- **Windows і macOS:** розкажіть, як на вашому комп'ютері працюють пошук, з'єднання й читання.
- **Переклади:** кожен текст у коді — пара англійською й українською; кращі формулювання будь-якою
  з них вітаються.

### Ліцензія

MIT, див. [LICENSE](LICENSE). JK Pulse — неофіційний клієнт, не пов'язаний з JK BMS / Jikong.
Кожен архів випуску містить і `THIRD-PARTY-NOTICES.txt`: ліцензії відкритих крейтів, шрифтів і
(на Linux) libdbus, з яких зібрано програму; його пише `tools/notices.py`.
