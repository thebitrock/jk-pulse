# Test vectors

Real frames of JK devices, 300 bytes each, with every identifier replaced by a dummy.
`cargo test proto` reads every `*.bin` here and fails when an info frame holds anything else.

| Files | Device, firmware | Source |
|---|---|---|
| `v19.30-{info,settings,telemetry}.bin`, `notifications.raw` | JK-PB2A16S20P, 19.30 | this project's own bench |
| `jk02_24s-7.1-{info,settings,telemetry}.bin` | JK-BD6A17S6P, 7.1.0H | `docs/pdus/JK-BD6A17S6P-7.1.0H-BLE-JK02.txt` |
| `jk02_24s-10.07-{info,settings,telemetry}.bin` | JK-B2A24S20P, 10.07 | `docs/pdus/JK-B2A24S20P-10.07-BLE-JK02.txt` |
| `jk04-3.3-{info,settings,telemetry}.bin` | JK-B2A16S, 3.3.0 | `docs/pdus/JK-B2A16S-3.3.0-BLE-JK04.txt` |
| `jk04-8.0-{settings,telemetry}.bin` | JK-B5A24S, 8.0.3M | `tests/components/jk_bms_ble/frames_jk04_b5a24s.h` |
| `v11.17-{info,settings,telemetry}.bin` | JK-B2A8S20P, 11.17 | `docs/pdus/JK-B2A8S20P-11.17-BLE-JK02_32S.txt` |
| `v14.20-{info,telemetry}.bin` | JK-PB2A16S15P, 14.20 | `tests/components/jk_bms_ble/frames_jk02_32s_v14.h` |
| `v15.38-{info,telemetry}.bin` | JK-PB2A16S15P, 15.38 | `tests/components/jk_bms_ble/frames_jk02_32s_v15.h` |

All but the first row come from [syssi/esphome-jk-bms](https://github.com/syssi/esphome-jk-bms), commit
`aeb83c249c54bd10434fc01a78d9753d385c9d04`, licensed under the Apache License 2.0; its text is
`LICENSE-APACHE-2.0` in this folder and covers these files only. Where a source holds many telemetry
frames, the file is the first one, and for 11.17 the 49th (a heater current of -7.722 A in it).

## What was changed

The settings and telemetry frames are as published. In every info frame, before the file was written:

| Offset, length | What | Now |
|---|---|---|
| 46, 16 | Bluetooth name | `JK-TEST` |
| 62, 16 | passcode | `1111` |
| 78, 6 | manufacturing date | `230101`; empty where it was empty (19.30 has `260925`) |
| 86, 16 | serial number | `TESTSERIAL0` |
| 102, 16 | user data 1 | empty |
| 118, 16 | setup passcode | `222222` |
| 134, 16 | user data 2 | `JK-BMS` |

and byte 299 is the sum of bytes 0..298 again. The dummies stand there also where the device had
nothing: these fields say nothing about what a device sends.

A new frame: replace its identifiers the same way before it is written into this folder, never after.
