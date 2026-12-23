# JK Pulse: which JK devices work

[Українська](devices.uk.md) · [Troubleshooting](troubleshooting.md) · [Field reference](fields.md)

Look up your device here before you buy a cable or install the program. JK Pulse works over
Bluetooth only, not over UART or RS485.

**Tested by JK Pulse on a device: only the JK-PB2A16S20P with firmware 19.30.** For everything else,
what you read here comes from frames other people published and from their reports. A device that is
not in the list may work too.

## Find the firmware

- In JK Pulse: the line "model · hardware / firmware" on the Overview page, or
  "Firmware version" on the Device page.
- On the command line: `jkpulse info NAME` prints `protocol` and `firmware_version`.
- In the JK Android app: the About item of its menu shows the software version.

## The rule of thumb

| Your device | Protocol | JK Pulse |
|---|---|---|
| BMS, firmware 11 and newer | JK02_32S | reads and changes settings |
| BMS, firmware 10 and older | JK02_24S | only reads |
| Active balancer (no «P» in the name, such as JK-B2A16S) | JK04 | only reads |
| NEEY / Heltec smart active balancer (GW-24S4EB, EK-24S…) | its own | not supported |

This is only for guessing. The program tells the protocol from the device's own frames, and when they
do not agree it shows only the device details (model, versions and the like) and the reason: no
readings and no settings.

## What works with each protocol

"Changes" means writing a setting. Where JK Pulse cannot change anything, it sends no write and no
command, only the two requests that ask for the data.

### JK02_32S (firmware 11 and newer)

- **Read:** every reading, setting and device detail in the [field reference](fields.md), except what
  the table below says.
- **Change:** settings, and commands. Seven writes are verified, on firmware 19.30; the other writes
  are not, and no command is verified. The program allows them on other firmware too, but they have
  not been tried there.

What an older firmware does not send is not shown, and a setting that is not sent cannot be changed:

| Firmware | Not reported | Settings that cannot be changed |
|---|---|---|
| 11 to 13 | temperatures 3 to 5, heater current, the BMS clock, the detailed log count, sleep time left, charge stage, the maximum cell count, the hardware option, the CAN library and MPTL versions | thirty: SOC 100 % voltage, SOC 0 % voltage, cell RCV, cell RFV, smart sleep voltage, smart sleep delay, discharge under-temperature and its recovery, heating start and stop temperature, RCV and RFV time, re-bulk SOC drop, emergency start duration, data logging period, CAN protocol, UART1 to UART4 protocols, source, trigger and release value of the display buzzer and of dry contacts 1 and 2, distributor ID |
| 14 | charge stage | none for this reason |
| 15 and newer | nothing for this reason | none for this reason |

The SOC 100 % and 0 % voltages, cell RCV and cell RFV are also left out by any firmware that sends
them as 0 V. Firmware 12 and 13 have no published frames: they are treated as 11.

### JK02_24S (firmware 10 and older)

- **Read:** cells 1 to 24 and their balance wire resistances, pack voltage, current and power, SOC,
  capacity, cycles, SOH, balancer, charge and discharge switches, MOS and two battery temperatures,
  alarms, run time; the main settings (cell count, capacity, balancer, voltage thresholds, current
  limits and delays, temperature limits, short circuit, name, wire resistances); model, versions,
  serial number.
- **Change:** nothing.
- **Not reported:** among others, cells 25 to 32, temperatures 3 to 5, heating, the BMS clock, charge
  stage, RCV and RFV, SOC 100 % and 0 % voltages, smart sleep, ports and protocols.

### JK04 (active balancers)

- **Read:** cells 1 to 24 and their wire resistances, pack voltage, average and difference, balancer
  state and current, run time; cell count, balancer switch, balance trigger difference, largest
  balance current, power-off voltage; model, versions.
- **Change:** nothing.
- **Not reported:** current, SOC, capacity, cycles, temperatures, alarms: a balancer has none.

## Models and firmware

The models and firmware below are mostly the reports of the
[syssi/esphome-jk-bms](https://github.com/syssi/esphome-jk-bms) project (its README at commit
`aeb83c2`), sent in by users of that project's own software. They are **not** our tests. Some of
them were reported over UART only, which says nothing about Bluetooth. The two JK-PB models are not
in that list: 19.30 is JK Pulse's own test on a device, and 14.20 and 15.38 are that project's
published test frames.

Marks: **✅** tested by JK Pulse on a device; **◇** JK Pulse's tests read frames published from this
model and firmware, no device; no mark: reported by others only.

### JK02_32S

| Model | Firmware |
|---|---|
| JK-PB2A16S20P | **✅ 19.30** |
| JK-PB2A16S15P | ◇ 14.20, ◇ 15.38 |
| JK-B2A8S20P | ◇ 11.17, 11.26, 11.48 (UART) |
| JK-B1A8S10P | 11.261 |
| JK-B1A8S20P | 19.31 |
| JK-B1A16S15P | 11.261 |
| JK-B1A20S15P | 11.26 (UART), 11.52, 18.00 |
| JK-B2A20S20P | 11.21h, 11.24H, 11.25H, 11.284, 11.48, 11.54 |
| JK-BD4A8S4P | 11.24 |
| JK-BD4A17S4P | 11.01, 11.27 |
| JK-BD6A20S6P | 11.42 (UART) |
| JK-BD6A20S12P | 11.281 (UART) |
| JK-BD6A24S12P | 11.36, 11.42 |

### JK02_24S

Firmware 6 is in the reports too, but no frames of it have been read here.

| Model | Firmware |
|---|---|
| JK-BD6A17S6P | ◇ 7.1.0H |
| JK-BD6A17S8P | 9.01G |
| JK-BD6A20S10P | 10.07 |
| JK-BD6A24S6P | 6.10S |
| JK-BD6A24S10P | 8.0.6G, 10.09 |
| JK-B1A20S15P | 8.14U, 10.07, 10.10 |
| JK-B1A24S15P | 8.1.0H |
| JK-B2A8S20P | 9.01M3, 9.08W |
| JK-B2A20S20P | 10.09, 10.10 |
| JK-B2A24S15P | 6.1.3S, 8.21W, 10.07, 10.08, 10.10 (UART) |
| JK-B2A24S20P | 8.1.2H, 8.20G, 10.02, ◇ 10.07, 10.07D30, 10.09 |

### JK04

| Model | Firmware |
|---|---|
| JK-B2A16S | ◇ 3.3.0 |
| JK-B5A24S | ◇ 8.0.3M |

## Bluetooth module

- Most modules have one `FFE1` characteristic: nothing special to do.
- A module with two `FFE1` (some newer ones) should work on Linux and Windows (not seen on such a
  module), and does not work on macOS.

Your device is not here, or behaves differently? Open an issue at
<https://github.com/thebitrock/jk-pulse/issues> with the model, the firmware and what you saw. Leave
out the serial number and passcodes.
