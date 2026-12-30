# JK Pulse: every field and command

[Українська](fields.uk.md)

> Generated from `src/help.rs` by `JKPULSE_WRITE_DOCS=1 cargo test docs_are_current`; do not edit by hand.

The readings, settings and commands of a JK-PB BMS that JK Pulse knows, each with the text the window shows behind the "i" button by its label (`jkpulse keys KEY` prints it too). The entries follow the window's pages: the Settings page by group, then Status, Cells, Device, and the commands of the Service page. A numbered family such as `cell_01` … `cell_32` has one entry; the register in its small line is its first key's.

An older device sends less: firmware 14 lacks the charge stage, firmware 11 to 13 some readings and settings, firmware 10 and older and the active balancers more still. JK Pulse shows only what the device sends: [which devices send what](devices.md).

**The small line under an entry**, taken from the field table:

- *a unit or a range*: what the firmware accepts (for a calibration, what the JK app takes), in the unit shown. A value outside it only gets a warning: the BMS is the judge.
- *read only*, or the guard of the write: *Normal*; *Careful* (the window shows the consequence and asks for the tick "I understand"); *Service* (the device's name must be typed). *Not verified*: that write was not yet tried on a device.
- *register* (the address of the value in the BMS, and the bit when the field is one bit of a word) and *code* (the JK02 write code).
- *meaning*: how sure the text is. *Seen on a device*; *not checked on a device* (read from the firmware or the app); *not confirmed* (a guess, which the text says).

"Seen on a device" and "verified" refer to a JK-PB2A16S20P with firmware V19.30; another model or firmware may differ. The protocol itself is written down at [github.com/thebitrock/jkbms](https://github.com/thebitrock/jkbms).

## Contents

- **Settings**: [Basic](#settings-basic) · [Active Balancer](#settings-active-balancer) · [Voltage](#settings-voltage) · [Current](#settings-current) · [Temperature](#settings-temperature) · [Short Circuit](#settings-short-circuit) · [Heating](#settings-heating) · [Alarm and Emergency](#settings-alarm-and-emergency) · [Smart Sleep](#settings-smart-sleep) · [Data and Communication](#settings-data-and-communication) · [Charge Control](#settings-charge-control) · [Factory](#settings-factory) · [Wire Resistance](#settings-wire-resistance)
- [Status](#status)
- [Cells](#cells)
- [Device](#device)
- [Service: Commands](#service-commands)

## <a id="settings-basic"></a>Settings: Basic

### Charge MOS enable

`charge_mos_enable`

Your own permission for the charge MOS. It works on top of the protections: the battery charges only while this is On and no protection is active. Off turns the charge MOS off at once and charging stays stopped until you switch it On again (seen on a device). The presets set On. A battery left at Off looks healthy but never charges.

**Values:** 0 — Off · 1 — On

<sub>write: Careful, not verified · register 0x1070, code 0x1D · meaning: seen on a device</sub>

### Discharge MOS enable ("Off" cuts the load)

`discharge_mos_enable`

Your own permission for the discharge MOS, on top of the protections as for charging. Off cuts the load at once: an inverter on the battery loses power. After On the output comes back within a few seconds (seen on a device). The presets set On. Switch it Off only to isolate the battery, with the load already shut down.

**Values:** 0 — Off · 1 — On

<sub>write: Careful, not verified · register 0x1074, code 0x1E · meaning: seen on a device</sub>

### Parallel current limiter disabled

`disable_current_limiter`

"Yes" switches off the board's limiter of the current that flows between packs connected in parallel, and clears the limiter's fault. The limiter holds back the current between packs whose voltages differ; on a single battery the switch changes nothing. The presets leave "No" (the limiter working). The limiter's state now is the Status page's "Current limiter".

**Values:** 0 — No · 1 — Yes

<sub>write: Normal, not verified · register 0x1114, bit 7, code 0x2E · meaning: not checked on a device</sub>

### GPS heartbeat check

`gps_heartbeat`

A switch the JK app labels "GPS Heartbeat", for JK's optional 4G-GPS module. What it does is not confirmed: by its name, a check that the module is still connected. The register map lists this bit as not writable, and V19.30 does not list its code: a write may be answered "not supported".

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1114, bit 2, code 0x29 · meaning: not confirmed</sub>

### GPS lock of charging

`gps_lock_charge`

A remote lock of charging for a battery fitted with JK's optional 4G-GPS module: "On" lets the module stop charging. The meaning comes from the app's label and is not confirmed. Without the module there is nothing to lock, and "Off" cannot stop the battery by mistake. V19.30 answered "not supported" to this code.

**Values:** 0 — Off · 1 — On

<sub>write: Careful, not verified · register 0x1114, bit 14, code 0x35 · meaning: not confirmed</sub>

### GPS lock of discharging

`gps_lock_discharge`

A remote lock of discharging for a battery fitted with JK's optional 4G-GPS module: "On" lets the module stop discharging, and the load then loses power. The meaning comes from the app's label and is not confirmed. Without the module there is nothing to lock. V19.30 answered "not supported" to this code.

**Values:** 0 — Off · 1 — On

<sub>write: Careful, not verified · register 0x1114, bit 15, code 0x36 · meaning: not confirmed</sub>

### Display always on

`display_always_on`

Keeps the BMS's own display, when one is connected, lit all the time instead of letting it go dark. The presets set On. Without a display it changes nothing, and it has no effect on charging or on the protections. Its write was tried on a device.

**Values:** 0 — Off · 1 — On

<sub>write: Normal · register 0x1114, bit 4, code 0x2B · meaning: not checked on a device</sub>

### Shared port

`port_switch`

Whether the shared (multiplexed) port works as CAN or as RS485. Switching it can cut the link of an inverter or controller on that port. The presets leave CAN. The register map lists this bit as not writable, and V19.30 does not list its code (0x2A): a write may be answered "not supported".

**Values:** 0 — CAN · 1 — RS485

<sub>write: Careful, not verified · register 0x1114, bit 3, code 0x2A · meaning: not checked on a device</sub>

### Cell count

`cell_count`

How many cells are connected in series. The BMS uses it for the charge voltage it asks the inverter for (RCV × cells) and compares it with the cells it measures: a wrong number raises the cell-count alarm. The firmware accepts 2 up to the board's maximum (16 on a 16S board), although the JK app offers up to 32. The LiFePO4 preset sets 16.

<sub>2…the board's maximum · write: Careful, not verified · register 0x106C, code 0x1C · meaning: not checked on a device</sub>

### Nominal capacity

`nominal_capacity`

The capacity set for the battery, in Ah: the one the BMS starts from. What it counts as 100 % now is the full charge capacity, which can be lower in a battery that has lost capacity; the Overview counts with that one and names this one the rated capacity. Careful: every write, even of the same number, throws the counted state of charge away and puts in its place an estimate from the average cell voltage, a straight line between UVP and OVP (seen on a device); it corrects itself at the next full charge. Range 2–2000 Ah; the LiFePO4 preset sets 200 Ah. Set your cells' rated capacity, and write it only when it changes.

<sub>2…2000 Ah · write: Careful, not verified · register 0x107C, code 0x20 · meaning: seen on a device</sub>

## <a id="settings-active-balancer"></a>Settings: Active Balancer

### Balancer enable

`balancer_enable`

Turns the active balancer on or off. It moves charge from the highest cell to the lowest, and works only while the cells are above the balance start voltage and apart by more than the balance trigger delta. Off stops all balancing: over many cycles the cells drift apart, and the first cell to fill ends the charge for all of them. The presets set On.

**Values:** 0 — Off · 1 — On

<sub>write: Careful, not verified · register 0x1078, code 0x1F · meaning: not checked on a device</sub>

### Balance trigger delta

`balance_trigger_delta`

The difference between the highest and the lowest cell above which the balancer starts, in V (0.010 V is 10 mV). Range 0.003–0.998 V; the presets set 0.010 V. A smaller value keeps the balancer chasing the noise of the board's own measuring; a larger one leaves the cells further apart. Its write was tried on a device.

<sub>0.003…0.998 V · write: Normal · register 0x1014, code 0x06 · meaning: not checked on a device</sub>

### Balance start voltage

`balance_start_voltage`

Balancing is allowed only while the cells are above this voltage (the JK app calls it "Top Bal. Volt.", older versions "Start Balance Volt."). On the flat middle of the LiFePO4 curve equal voltages do not mean equal charge, so balancing low down can leave the cells less even; near the top a voltage difference is a charge difference. Range 1.2–4.4 V; the LiFePO4 preset sets 3.000 V.

<sub>1.2…4.4 V · write: Normal, not verified · register 0x1084, code 0x22 · meaning: not checked on a device</sub>

### Max balance current

`max_balance_current`

The largest current the balancer moves between cells, in A. A JK-PB2A16S20P accepts 0.3–2.0 A: the JK app's field offers up to 15 A, but 2.001 A was refused on that device. The presets set 2.0 A, that board's maximum. Other models have limits of their own.

<sub>0.3…2 A · write: Normal · register 0x1048, code 0x13 · meaning: seen on a device</sub>

## <a id="settings-voltage"></a>Settings: Voltage

### Cell OVP (over-voltage protection)

`cell_ovp`

Cell over-voltage protection. When any cell rises above it, the BMS turns the charge MOS off and charging stops; charging comes back when every cell has fallen below Cell OVP recovery. It is the top of the voltage chain and must stay above RCV. The LiFePO4 preset sets 3.650 V. Do not set it above the highest charge voltage in your cells' datasheet.

<sub>1.2…4.4 V · write: Careful, not verified · register 0x100C, code 0x04 · meaning: seen on a device</sub>

### Cell RCV (charge voltage)

`cell_rcv`

The charge voltage per cell the BMS asks the inverter for in Bulk and Absorption: RCV × cells goes to the inverter over CAN or RS485, so it matters only when the inverter takes its charge voltage from the BMS. With float mode on, Absorption starts once the pack is above RCV × cells and lasts the RCV time. It must stay between the SOC 100 % voltage and Cell OVP. The LiFePO4 preset sets 3.450 V.

<sub>1.2…4.4 V · write: Careful, not verified · register 0x1020, code 0x09 · meaning: not checked on a device</sub>

### SOC 100 % voltage

`soc_100_voltage`

When the highest cell stays at or above this voltage for 4 seconds, the state of charge jumps to 100 % (seen on a device with address 1). With float mode on and pack address 0 the jump comes when Float begins instead (from the firmware). At the end of Absorption the pack must still be above this voltage × cells to enter Float. It must stay between Cell OVP recovery and RCV; the LiFePO4 preset sets 3.445 V.

<sub>1.2…4.4 V · write: Careful, not verified · register 0x1018, code 0x07 · meaning: seen on a device</sub>

### Cell OVP recovery

`cell_ovp_recovery`

After Cell OVP has tripped, charging is allowed again once every cell has fallen below this voltage. In a test battery's log six over-voltage trips in a row each ended when the highest cell was back at this value. It must stay between Cell UVP recovery and the SOC 100 % voltage; the LiFePO4 preset sets 3.400 V.

<sub>1.2…4.4 V · write: Careful, not verified · register 0x1010, code 0x05 · meaning: seen on a device</sub>

### Cell UVP recovery

`cell_uvp_recovery`

After Cell UVP has tripped, discharging is allowed again once every cell has risen above this voltage. A cell that was cut off recovers some voltage at rest: with this too close to UVP the load comes back, pulls the cell down and is cut again, over and over. It must stay between the SOC 0 % voltage and Cell OVP recovery; the LiFePO4 preset sets 2.900 V.

<sub>1.2…4.4 V · write: Careful, not verified · register 0x1008, code 0x03 · meaning: not checked on a device</sub>

### SOC 0 % voltage

`soc_0_voltage`

When the lowest cell stays at or below this voltage for 4 seconds, the state of charge is set to 0 % (from the firmware). Above Cell UVP, it lets an inverter that stops at 0 % do so before the BMS has to cut the load. It must stay between Cell UVP and Cell UVP recovery; the LiFePO4 preset sets 2.700 V.

<sub>1.2…4.4 V · write: Careful, not verified · register 0x101C, code 0x08 · meaning: not checked on a device</sub>

### Cell UVP (under-voltage protection)

`cell_uvp`

Cell under-voltage protection. When any cell falls below it, the BMS turns the discharge MOS off and the load loses power; discharging comes back once every cell is above Cell UVP recovery. It must stay between the power-off voltage and the SOC 0 % voltage; the LiFePO4 preset sets 2.500 V. Do not set it below the discharge cut-off in your cells' datasheet.

<sub>1.2…4.4 V · write: Careful, not verified · register 0x1004, code 0x02 · meaning: not checked on a device</sub>

### Power-off voltage

`power_off_voltage`

If any cell falls below this voltage, the board switches itself off so that it stops draining the cells; it wakes with its button or when a charger is connected. It is the bottom of the voltage chain and must stay below Cell UVP. The LiFePO4 preset sets 2.490 V.

<sub>1.2…4.4 V · write: Careful, not verified · register 0x1028, code 0x0B · meaning: not checked on a device</sub>

## <a id="settings-current"></a>Settings: Current

### Charge over-current limit

`charge_ocp`

The charge current above which the over-current protection starts counting: if the current stays above it for the charge over-current delay, the charge MOS turns off, and charging comes back by itself after the recovery time. From the firmware, it is also the charge current limit the BMS reports to the inverter. The firmware accepts 1–200 A (the app's field offers up to 600 A); the presets set 200 A. Set what your cells and cables may carry.

<sub>1…200 A · write: Normal, not verified · register 0x102C, code 0x0C · meaning: not checked on a device</sub>

### Charge over-current delay

`charge_ocp_delay`

How long the charge current may stay above the charge over-current limit before the charge MOS turns off, in seconds. Range 2–600 s; the presets set 3 s. A charger does not surge the way a motor does, so a charge current that stays over the limit for seconds points to a fault rather than a start-up.

<sub>2…600 s · write: Normal, not verified · register 0x1030, code 0x0D · meaning: not checked on a device</sub>

### Charge over-current recovery time

`charge_ocp_recovery`

How long charging stays off after a charge over-current trip before it is allowed again by itself, in seconds. Range 2–600 s; the presets set 60 s. While it counts down, the Status page shows the time left as "Charge over-current protection ends in".

<sub>2…600 s · write: Normal, not verified · register 0x1034, code 0x0E · meaning: not checked on a device</sub>

### Discharge over-current limit

`discharge_ocp`

The discharge current above which the over-current protection starts counting: if the current stays above it for the discharge over-current delay, the discharge MOS turns off and the load loses power, then discharging comes back after the recovery time. From the firmware, it is also the discharge limit the BMS reports to the inverter. The firmware accepts 1–200 A (the JK app's field offers far more); the presets set 200 A. Set it above the largest steady current of your inverter and within what the cells and cables carry.

<sub>1…200 A · write: Normal, not verified · register 0x1038, code 0x0F · meaning: not checked on a device</sub>

### Discharge over-current delay

`discharge_ocp_delay`

How long the discharge current may stay above the discharge over-current limit before the load is cut, in seconds. The firmware accepts 10–600 s (the app's field takes 2); the presets set 300 s, five minutes of overload. Check how long an overload your cells' datasheet allows.

<sub>10…600 s · write: Normal, not verified · register 0x103C, code 0x10 · meaning: not checked on a device</sub>

### Discharge over-current recovery time

`discharge_ocp_recovery`

How long discharging stays off after a discharge over-current trip before it comes back by itself, in seconds. Range 2–600 s; the presets set 60 s. Too short a pause brings the load straight back into the same overload. The Status page shows the countdown.

<sub>2…600 s · write: Normal, not verified · register 0x1040, code 0x11 · meaning: not checked on a device</sub>

### Discharge pre-charge time

`precharge_time`

The discharge pre-charge time, in seconds: before the discharge MOS turns fully on, the board charges the inverter's input capacitors gently for this long, so that their inrush is not taken for a short circuit. That is what the label describes; the details are not confirmed. Range 0–300 s; the presets set 5 s. Lengthen it only if the battery trips on short circuit the moment a large inverter is connected.

<sub>0…300 s · write: Normal, not verified · register 0x110C, code 0x25 · meaning: not confirmed</sub>

### Discharge over-current level 2

`discharge_ocp_2`

A second level of discharge over-current protection. Neither its threshold nor its delay is shown anywhere, so how it acts is not confirmed; when it trips, the alarm "Discharge over-current, level 2" is set. The presets set On. Do not count on it in place of the discharge over-current limit.

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1114, bit 12, code 0x33 · meaning: not confirmed</sub>

### Discharge over-current level 3

`discharge_ocp_3`

A third level of discharge over-current protection, by its name; what it does is not confirmed. The presets leave it Off. V19.30 answered "not supported" to its code, and the register map lists the bit as not writable.

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1114, bit 13, code 0x34 · meaning: not confirmed</sub>

## <a id="settings-temperature"></a>Settings: Temperature

### Battery temperature sensors disabled

`disable_temp_sensors`

"Yes" makes the BMS ignore its battery temperature sensors, and with them the battery temperature protections: nothing then stops a charge in frost or a discharge in heat. That is what the label says; the effect is not confirmed on a device. The presets leave "No", the only safe state on a working battery.

**Values:** 0 — No · 1 — Yes

<sub>write: Careful, not verified · register 0x1114, bit 1, code 0x28 · meaning: not confirmed</sub>

### MOS temperature disabled

`disable_mos_temp`

"Yes" presumably makes the BMS ignore the MOS temperature sensor, and with it the MOS over-temperature protection: the JK app labels this factory switch "Disable MOS Temp". Its effect is not confirmed. V19.30 does not list its code (0x3F), so a write may be answered "not supported".

**Values:** 0 — No · 1 — Yes

<sub>write: Careful, not verified · register 0x1121, bit 3, code 0x3F · meaning: not confirmed</sub>

### Charge over-temperature

`charge_otp`

Charge over-temperature: above this battery temperature the charge MOS turns off. Charging is allowed again below the charge over-temperature recovery, which must stay lower. Range 30–100 °C; the presets set 70 °C, which is above the charging limit of, for example, the EVE LF280K cell (55 °C). Keep it within the charging temperature in your cells' datasheet.

<sub>30…100 °C · write: Normal, not verified · register 0x104C, code 0x14 · meaning: not checked on a device</sub>

### Charge over-temperature recovery

`charge_otp_recovery`

Charge over-temperature recovery: after a charge over-temperature trip, charging is allowed again once the battery has cooled below this. It must stay below the charge over-temperature and above the charge under-temperature recovery. Range 30–100 °C; the presets set 60 °C.

<sub>30…100 °C · write: Normal, not verified · register 0x1050, code 0x15 · meaning: not checked on a device</sub>

### Charge under-temperature recovery

`charge_utp_recovery`

Charge under-temperature recovery: once the cold has blocked charging, it is allowed again when the battery is warmer than this. It must stay above the charge under-temperature and below the charge over-temperature recovery. Range −45…20 °C; the presets set 0 °C.

<sub>−45…20 °C · write: Normal, not verified · register 0x1060, code 0x19 · meaning: not checked on a device</sub>

### Charge under-temperature

`charge_utp`

Charge under-temperature: below this battery temperature the BMS blocks charging. LiFePO4 must not be charged below 0 °C: lithium plates onto the anode and the damage is permanent, and the BMS can only block charging, not lower its current. So keep it at 0 °C or above for LiFePO4 without a heater. Range −45…20 °C; the presets set −10 °C, below that limit.

<sub>−45…20 °C · write: Normal, not verified · register 0x105C, code 0x18 · meaning: not checked on a device</sub>

### Discharge over-temperature

`discharge_otp`

Discharge over-temperature: above this battery temperature the discharge MOS turns off and the load loses power; discharging comes back below the discharge over-temperature recovery. Range 30–100 °C; the presets set 70 °C. Keep it within the discharge temperature in your cells' datasheet (55 °C for the EVE LF280K, for example).

<sub>30…100 °C · write: Normal, not verified · register 0x1054, code 0x16 · meaning: not checked on a device</sub>

### Discharge over-temperature recovery

`discharge_otp_recovery`

Discharge over-temperature recovery: after a discharge over-temperature trip, the load comes back once the battery has cooled below this. It must stay below the discharge over-temperature. Range 30–100 °C; the presets set 60 °C.

<sub>30…100 °C · write: Normal, not verified · register 0x1058, code 0x17 · meaning: not checked on a device</sub>

### Discharge under-temperature recovery

`discharge_utp_recovery`

By its label, the discharge under-temperature recovery: once the cold has blocked discharging, it is allowed again when the battery is warmer than this. The meaning is not confirmed (the docs mark it as assumed). It must stay above the discharge under-temperature. Range −40…100 °C; the presets set −30 °C.

<sub>−40…100 °C · write: Normal, not verified · register 0x1123, code 0x3B · meaning: not confirmed</sub>

### Discharge under-temperature

`discharge_utp`

By its label, the discharge under-temperature: below this battery temperature the BMS blocks discharging. The meaning is not confirmed (the docs mark it as assumed). Discharging in the cold does not harm a cell the way charging does; the cell only gives less. Range −40…100 °C; the presets set −35 °C, colder than, for example, the −20 °C the EVE LF280K allows for discharging.

<sub>−40…100 °C · write: Normal, not verified · register 0x1122, code 0x3A · meaning: not confirmed</sub>

### MOS over-temperature

`mos_otp`

Over-temperature of the board's power MOSFETs: above it both charging and discharging stop, and they come back below the MOS over-temperature recovery. It protects the board, not the cells: if it trips, the board carries more current than its cooling allows. Range 50–110 °C; the presets set 80 °C.

<sub>50…110 °C · write: Normal, not verified · register 0x1064, code 0x1A · meaning: not checked on a device</sub>

### MOS over-temperature recovery

`mos_otp_recovery`

MOS over-temperature recovery: after a MOS over-temperature trip, charging and discharging come back once the MOSFETs have cooled below this. It must stay below the MOS over-temperature. Range 50–110 °C; the presets set 70 °C.

<sub>50…110 °C · write: Normal, not verified · register 0x1068, code 0x1B · meaning: not checked on a device</sub>

## <a id="settings-short-circuit"></a>Settings: Short Circuit

### Short-circuit detection delay

`scp_delay`

How long a short-circuit current must last before both MOS turn off, in microseconds. A short has to be cut within microseconds, before the current damages the MOSFETs. The firmware accepts only 0–50 µs, although the app's field takes up to a second; advice written for other boards (1500 µs is often quoted) cannot be entered here. The presets set 5 µs.

<sub>0…50 µs · write: Normal, not verified · register 0x1080, code 0x21 · meaning: not checked on a device</sub>

### Short-circuit recovery time

`scp_recovery`

After a short-circuit trip the board waits this long, in seconds, then tries to switch on again: a real short trips it again at once, a passing one lets the battery come back by itself. Range 2–600 s; the presets set 5 s.

<sub>2…600 s · write: Normal, not verified · register 0x1044, code 0x12 · meaning: not checked on a device</sub>

## <a id="settings-heating"></a>Settings: Heating

### Heating enabled

`heating`

Enables the heater output: with it On, the heater turns on below the heating start temperature and, from the firmware, off above the stop temperature. On a device the heating flag came on only while a charger supplied current, so heating needs charge current. The presets leave it Off. Turn it on only when a heating pad is fitted. The JK app labels it "Dsg Heat".

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1114, bit 0, code 0x27 · meaning: seen on a device</sub>

### Heating stop temperature

`heating_stop`

Above this battery temperature the heater switches off. It must stay above the heating start temperature. Range −40…100 °C; the presets set 0 °C. It matters only with heating enabled and a heater fitted.

<sub>−40…100 °C · write: Normal, not verified · register 0x1117, code 0x38 · meaning: not checked on a device</sub>

### Heating start temperature

`heating_start`

Below this battery temperature the heater switches on, if heating is enabled. It must stay below the heating stop temperature. Range −40…100 °C; the presets set −10 °C. Heating was seen to need charge current, and charging is blocked below the charge under-temperature: compare the two when you set them. Its write was tried on a device.

<sub>−40…100 °C · write: Normal · register 0x1116, code 0x37 · meaning: seen on a device</sub>

## <a id="settings-alarm-and-emergency"></a>Settings: Alarm and Emergency

### Dry-contact alarm intermittent

`intermittent_alarm`

Makes a dry contact pulse instead of staying closed while its condition holds. A relay or a generator start expects a contact that stays closed; a pulsing one suits a lamp or a siren. The presets leave it Off.

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1114, bit 11, code 0x32 · meaning: not checked on a device</sub>

### Display buzzer source

`buzzer_source`

Which condition sounds the display's buzzer, chosen from the list (0 Off, 1 Low SOC, … 14 MOSFET abnormal). It switches on when that source crosses the trigger value and off at the release value. It only decides when the display beeps: nothing is switched off by it.

<details>
<summary>Values (15)</summary>

- 0 — Off
- 1 — Low SOC
- 2 — Battery over-voltage
- 3 — Battery under-voltage
- 4 — Cell over-voltage
- 5 — Cell under-voltage
- 6 — Charge over-current
- 7 — Discharge over-current
- 8 — Battery over-temperature
- 9 — MOSFET over-temperature
- 10 — System alarm
- 11 — Battery low temperature
- 12 — Remote control
- 13 — Above SOC
- 14 — MOSFET abnormal

</details>

<sub>write: Normal, not verified · register 0x14E4, code 0xA9 · meaning: not checked on a device</sub>

### Display buzzer trigger value

`buzzer_trigger`

The level at which the display's buzzer switches on, in the unit of its source: whole °C for a temperature (seen on a device) and, not yet checked, % for SOC, mV for a voltage and mA for a current. The firmware does no range check. The release value is where it switches off again.

<sub>write: Normal, not verified · register 0x14E8, code 0xAC · meaning: not checked on a device</sub>

### Display buzzer release value

`buzzer_release`

The level at which the display's buzzer switches off again, in the same unit as the trigger value (whole °C for a temperature source). The firmware does no range check. It is the level of a signal, not of a protection.

<sub>write: Normal, not verified · register 0x14EC, code 0xAD · meaning: not checked on a device</sub>

### Dry contact 1 source

`dry1_source`

The condition that closes dry contact 1, a volt-free relay output for a signal lamp, a generator start or a contactor, chosen from the same list as the buzzer's. It closes when the source crosses the trigger value and opens at the release value. With nothing wired to the contact it does nothing.

<details>
<summary>Values (15)</summary>

- 0 — Off
- 1 — Low SOC
- 2 — Battery over-voltage
- 3 — Battery under-voltage
- 4 — Cell over-voltage
- 5 — Cell under-voltage
- 6 — Charge over-current
- 7 — Discharge over-current
- 8 — Battery over-temperature
- 9 — MOSFET over-temperature
- 10 — System alarm
- 11 — Battery low temperature
- 12 — Remote control
- 13 — Above SOC
- 14 — MOSFET abnormal

</details>

<sub>write: Normal, not verified · register 0x14E5, code 0xAA · meaning: not checked on a device</sub>

### Dry contact 1 trigger value

`dry1_trigger`

The level at which dry contact 1 closes, in the unit of its source (whole °C for a temperature; %, mV and mA not yet checked). The firmware does no range check. Choose it for the device wired to the contact.

<sub>write: Normal, not verified · register 0x14F0, code 0xAE · meaning: not checked on a device</sub>

### Dry contact 1 release value

`dry1_release`

The level at which dry contact 1 opens again, in the same unit as its trigger value. The firmware does no range check. It matters only with something wired to the contact.

<sub>write: Normal, not verified · register 0x14F4, code 0xAF · meaning: not checked on a device</sub>

### Dry contact 2 source

`dry2_source`

The condition that closes dry contact 2, chosen from the same list as the buzzer's; 0 leaves the contact unused. It closes when the source crosses the trigger value and opens at the release value. With nothing wired to the contact it does nothing.

<details>
<summary>Values (15)</summary>

- 0 — Off
- 1 — Low SOC
- 2 — Battery over-voltage
- 3 — Battery under-voltage
- 4 — Cell over-voltage
- 5 — Cell under-voltage
- 6 — Charge over-current
- 7 — Discharge over-current
- 8 — Battery over-temperature
- 9 — MOSFET over-temperature
- 10 — System alarm
- 11 — Battery low temperature
- 12 — Remote control
- 13 — Above SOC
- 14 — MOSFET abnormal

</details>

<sub>write: Normal, not verified · register 0x14E6, code 0xAB · meaning: not checked on a device</sub>

### Dry contact 2 trigger value

`dry2_trigger`

The level at which dry contact 2 closes, in the unit of its source (whole °C for a temperature; %, mV and mA not yet checked). The firmware does no range check.

<sub>write: Normal, not verified · register 0x14F8, code 0xB0 · meaning: not checked on a device</sub>

### Dry contact 2 release value

`dry2_release`

The level at which dry contact 2 opens again, in the same unit as its trigger value. The firmware does no range check. It matters only with something wired to the contact.

<sub>write: Normal, not verified · register 0x14FC, code 0xB1 · meaning: not checked on a device</sub>

### Emergency start by button

`button_emergency`

By its label, lets the BMS's button start an emergency start; what exactly it does is not confirmed. The presets leave it Off. V19.30 answered "not supported" to its code, and the register map lists the bit as not writable.

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1114, bit 10, code 0x31 · meaning: not confirmed</sub>

### Emergency start duration

`emergency_duration`

How long an emergency start lasts, 1 to 30 minutes: for that time the discharge MOS is meant to stay on even while a protection holds it off (from the firmware; not tried on a device). Writing this value starts the emergency start at once with the new duration, even when only the number changes (seen on a device). "Emergency start off" on the Service page, or "emergency_off" on the command line, stops it.

<sub>1…30 min · write: Service, not verified · register 0x1507, code 0xB5 · meaning: not checked on a device</sub>

## <a id="settings-smart-sleep"></a>Settings: Smart Sleep

### Smart sleep

`smart_sleep`

Lets the board fall into a low-power sleep after the smart sleep delay without current, depending on the cell voltage against the smart sleep voltage. The docs give the condition as the cells at or below that voltage, not checked on a device, and other sources disagree on the side. It is meant for a battery that stands unused. The presets leave it Off.

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1114, bit 6, code 0x2D · meaning: not checked on a device</sub>

### Smart sleep voltage

`smart_sleep_voltage`

The cell voltage the smart-sleep rule compares with. Range 1.2–4.4 V; the LiFePO4 preset sets 3.500 V. With smart sleep off it is not used.

<sub>1.2…4.4 V · write: Normal, not verified · register 0x1000, code 0x01 · meaning: not checked on a device</sub>

### Smart sleep delay

`smart_sleep_delay`

Hours without current before the board may sleep. Range 1–100 h; the presets set 24 h. A write, even of the same value, restarts the countdown that the Status page shows as "Time until sleep" (seen on a device). With smart sleep off it is not used.

<sub>1…100 h · write: Normal, not verified · register 0x1118, code 0x39 · meaning: seen on a device</sub>

## <a id="settings-data-and-communication"></a>Settings: Data and Communication

### Pack address

`device_address`

The pack's address, set by the four DIP switches on the board (all off = 0); the two digits at the end of the Bluetooth name are the same number. By summaries of the vendor manual and owners' reports, 0 is a single battery or the host of a parallel set and 1–15 the others, the host being the one wired to the inverter. This BMS does not take the address over Bluetooth: V19.30 answered "not supported" to the write. Change it with the DIP switches. On another installation, with two packs at the addresses 0 and 1 on one inverter, the inverter showed the mean charge level of both (51 % with packs at 55 % and 47 %).

<sub>write: Careful, not verified · register 0x1108, code 0x24 · meaning: seen on a device</sub>

### Timed data logging

`timed_logging`

With it On, the board stores a record every data logging period, on top of the events it logs anyway (every protection and every switch). The presets leave it Off.

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1114, bit 8, code 0x2F · meaning: not checked on a device</sub>

### Data logging period

`logging_period`

How often the board stores a timed record while timed data logging is On, in seconds. Range 5–864000 s (10 days). It is not used while timed logging is Off.

<sub>5…864000 s · write: Normal, not verified · register 0x1500, code 0xB2 · meaning: not checked on a device</sub>

### Device name (user data 1)

`device_name`

A free text of up to 12 printable characters; the JK app calls it "User Data 1", the docs "Device name". It reads JK-BMS from the factory and does not change how the battery works: use it for your own note, the battery's number in a set for example. It is not the Bluetooth name.

<sub>write: Normal, not verified · register 0x1460, code 0x9F · meaning: seen on a device</sub>

### User data (user data 2)

`user_data`

A second free text of up to 12 printable characters ("User Data 2" in the JK app), JK-BMS from the factory. It does not change how the battery works. Its write was tried on a device: another value and back.

<sub>write: Normal · register 0x1480, code 0xA2 · meaning: seen on a device</sub>

### CAN protocol

`can_protocol`

The protocol and bit rate the BMS speaks on CAN, chosen from the list this BMS allows (a bitmap in its device info). 0 is JK's own protocol at 250 kbit/s; the others are inverter makers' battery protocols. Pick the number your inverter's manual names for its battery protocol, then the same protocol on the inverter. A change can cut the link of whatever is on the CAN bus until both sides match; whether it applies at once or only after a restart is not confirmed.

<details>
<summary>Values (21)</summary>

- 0 — JK BMS CAN Protocol (250K) V2.0
- 1 — Deye Low-voltage hybrid inverter CAN communication protocol V1.0
- 2 — PYLON-Low-voltage-V1.2
- 3 — Growatt BMS CAN-Bus-protocol-low-voltage_Rev_05
- 4 — Victron_CANbus_BMS_protocol_20170717
- 5 — MEGAREVO_Hybird_BMSCAN_Protocol_V1.0
- 6 — JK BMS CAN Protocol (500K) V2.0
- 7 — INVT BMS CAN Bus protocol V1.02
- 8 — GoodWe LV BMS Protocol (EX/EM/S-BP/BP)
- 9 — FSS-ConnectingBat-TI-en-10 | Version 1.0
- 10 — MUST PV1800F-CAN communication Protocol1.04.04
- 11 — LuxpowerTek Battery CAN protocol V01
- 12 — CAN BUS User customization
- 13 — CAN BUS User customization 2
- 14 — empty slot (never offered)
- 15 — empty slot (never offered)
- 16 — empty slot (never offered)
- 17 — empty slot (never offered)
- 18 — empty slot (never offered)
- 19 — empty slot (never offered)
- 20 — empty slot (never offered)

</details>

<sub>write: Careful, not verified · register 0x14B3, code 0xA6 · meaning: not checked on a device</sub>

### UART1 protocol (first serial port)

`uart1_protocol`

The protocol of the first serial port, chosen from the list this BMS allows for it (a bitmap in its device info). The number sets the baud rate and the frame format: 1 is JK's own RS485 Modbus at 115200 baud, the one monitoring devices use. Which connector on the board is this port can differ between board revisions: on a test unit the RS485 connector that answered Modbus was not this port. A device on this port can stop hearing the BMS when the protocol changes, possibly only after the next restart (not confirmed); it can be switched back from the display or over Bluetooth.

<details>
<summary>Values (22)</summary>

- 0 — 4G-GPS Remote module Common protocol V4.2
- 1 — JK BMS RS485 Modbus V1.0
- 2 — NIU U SERIES
- 3 — China tower shared battery cabinet V1.1
- 4 — PACE_RS485_Modbus_V1.3
- 5 — PYLON_low_voltage_Protocol_RS485_V3.5
- 6 — Growatt_BMS_RS485_Protocol_1xSxxP_ESS_Rev2.01
- 7 — Voltronic_Inverter_and_BMS_485_communication_protocol_20200325
- 8 — China tower shared battery cabinet V2.0
- 9 — WOW_RS485_Modbus_V1.3
- 10 — JK BMS LCD Protocol V2.0
- 11 — UART1 User customization
- 12 — UART2 User customization
- 13 — (9600)JK BMS RS485 Modbus V1.0
- 14 — (9600)PYLON_low_voltage_Protocol_RS485_V3.5
- 15 — JK BMS PBxx SERIES LCD Protocol V1.0
- 16 — JK BMS LIN BUS V1.0
- 17 — empty slot (never offered)
- 18 — empty slot (never offered)
- 19 — empty slot (never offered)
- 20 — empty slot (never offered)
- 21 — Set by the BMS when the address is 0 (never offered)

</details>

<sub>write: Careful, not verified · register 0x14B2, code 0xA5 · meaning: seen on a device</sub>

### UART2 protocol (second serial port)

`uart2_protocol`

The protocol of the second serial port. On a pack with address 0 the BMS sets 21 here itself (presumably as the host of a parallel set; the number is not in the JK app's list). On one test device this port, not the first, seemed to be the RS485 connector that answered Modbus. The register map lists it as not writable over Modbus, and V19.30 does not list its Bluetooth code (0xA8): a write may be answered "not supported". Changing it can cut the link of a device on this port.

<details>
<summary>Values (22)</summary>

- 0 — 4G-GPS Remote module Common protocol V4.2
- 1 — JK BMS RS485 Modbus V1.0
- 2 — NIU U SERIES
- 3 — China tower shared battery cabinet V1.1
- 4 — PACE_RS485_Modbus_V1.3
- 5 — PYLON_low_voltage_Protocol_RS485_V3.5
- 6 — Growatt_BMS_RS485_Protocol_1xSxxP_ESS_Rev2.01
- 7 — Voltronic_Inverter_and_BMS_485_communication_protocol_20200325
- 8 — China tower shared battery cabinet V2.0
- 9 — WOW_RS485_Modbus_V1.3
- 10 — JK BMS LCD Protocol V2.0
- 11 — UART1 User customization
- 12 — UART2 User customization
- 13 — (9600)JK BMS RS485 Modbus V1.0
- 14 — (9600)PYLON_low_voltage_Protocol_RS485_V3.5
- 15 — JK BMS PBxx SERIES LCD Protocol V1.0
- 16 — JK BMS LIN BUS V1.0
- 17 — empty slot (never offered)
- 18 — empty slot (never offered)
- 19 — empty slot (never offered)
- 20 — empty slot (never offered)
- 21 — Set by the BMS when the address is 0 (never offered)

</details>

<sub>write: Careful, not verified · register 0x14D4, code 0xA8 · meaning: not checked on a device</sub>

### UART3 protocol (third serial port)

`uart3_protocol`

The protocol of the third serial port, chosen from the list this BMS allows for it. On the test battery it is 15, "JK BMS PBxx SERIES LCD Protocol", the protocol of JK's own display: changing it can silence the display. The firmware takes a number below 32 that the port's bitmap enables.

<details>
<summary>Values (22)</summary>

- 0 — 4G-GPS Remote module Common protocol V4.2
- 1 — JK BMS RS485 Modbus V1.0
- 2 — NIU U SERIES
- 3 — China tower shared battery cabinet V1.1
- 4 — PACE_RS485_Modbus_V1.3
- 5 — PYLON_low_voltage_Protocol_RS485_V3.5
- 6 — Growatt_BMS_RS485_Protocol_1xSxxP_ESS_Rev2.01
- 7 — Voltronic_Inverter_and_BMS_485_communication_protocol_20200325
- 8 — China tower shared battery cabinet V2.0
- 9 — WOW_RS485_Modbus_V1.3
- 10 — JK BMS LCD Protocol V2.0
- 11 — UART1 User customization
- 12 — UART2 User customization
- 13 — (9600)JK BMS RS485 Modbus V1.0
- 14 — (9600)PYLON_low_voltage_Protocol_RS485_V3.5
- 15 — JK BMS PBxx SERIES LCD Protocol V1.0
- 16 — JK BMS LIN BUS V1.0
- 17 — empty slot (never offered)
- 18 — empty slot (never offered)
- 19 — empty slot (never offered)
- 20 — empty slot (never offered)
- 21 — Set by the BMS when the address is 0 (never offered)

</details>

<sub>write: Careful, not verified · register 0x1508, code 0xB6 · meaning: not checked on a device</sub>

### UART4 protocol

`uart4_protocol`

The protocol of a fourth serial port, as the JK app reads and writes it (code 0xB8). The register map sees this byte as a copy of a settings byte instead: 0 after a start, it takes a value when a setting next changes (161 on the test device). So what it is on this board is not confirmed. V19.30 does not list the code: a write may be answered "not supported".

<details>
<summary>Values (22)</summary>

- 0 — 4G-GPS Remote module Common protocol V4.2
- 1 — JK BMS RS485 Modbus V1.0
- 2 — NIU U SERIES
- 3 — China tower shared battery cabinet V1.1
- 4 — PACE_RS485_Modbus_V1.3
- 5 — PYLON_low_voltage_Protocol_RS485_V3.5
- 6 — Growatt_BMS_RS485_Protocol_1xSxxP_ESS_Rev2.01
- 7 — Voltronic_Inverter_and_BMS_485_communication_protocol_20200325
- 8 — China tower shared battery cabinet V2.0
- 9 — WOW_RS485_Modbus_V1.3
- 10 — JK BMS LCD Protocol V2.0
- 11 — UART1 User customization
- 12 — UART2 User customization
- 13 — (9600)JK BMS RS485 Modbus V1.0
- 14 — (9600)PYLON_low_voltage_Protocol_RS485_V3.5
- 15 — JK BMS PBxx SERIES LCD Protocol V1.0
- 16 — JK BMS LIN BUS V1.0
- 17 — empty slot (never offered)
- 18 — empty slot (never offered)
- 19 — empty slot (never offered)
- 20 — empty slot (never offered)
- 21 — Set by the BMS when the address is 0 (never offered)

</details>

<sub>write: Careful, not verified · register 0x1511, code 0xB8 · meaning: not confirmed</sub>

### Protocols allowed on UART1

`uart1_protocols`

The protocols this BMS allows on its first serial port: bit n set means protocol n can be chosen. The JK app and JK Pulse build the list of "UART1 protocol" from it. Read only.

<sub>read only · register 0x14B4 · meaning: seen on a device</sub>

### Protocols allowed on CAN

`can_protocols`

The CAN protocols this BMS allows: bit n set means protocol n can be chosen. The JK app and JK Pulse build the list of "CAN protocol" from it. Read only.

<sub>read only · register 0x14C4 · meaning: seen on a device</sub>

### Protocols allowed on UART2

`uart2_protocols`

The protocols this BMS allows on its second serial port: bit n set means protocol n can be chosen. The JK app and JK Pulse build the list of "UART2 protocol" from it; when it allows none, only the value read is shown. Read only.

<sub>read only · register 0x14D5 · meaning: seen on a device</sub>

### Protocols allowed on UART3

`uart3_protocols`

The protocols this BMS allows on its third serial port: bit n set means protocol n can be chosen. The JK app and JK Pulse build the list of "UART3 protocol" from it. Read only.

<sub>read only · register 0x1509 · meaning: not checked on a device</sub>

## <a id="settings-charge-control"></a>Settings: Charge Control

### Special charger detection

`special_charger`

By its label, the detection of a special charger; what it does is not confirmed. The Status page's "Special charger" shows whether one is plugged in. The register map lists this bit as not writable, and V19.30 does not list its code (0x2C): a write may be answered "not supported".

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1114, bit 5, code 0x2C · meaning: not confirmed</sub>

### Charging float mode (RCV, then RFV)

`charging_float_mode`

Turns on the three charge stages. In Bulk and Absorption the BMS asks the inverter for RCV × cells, in Float for RFV × cells (from the firmware); Float ends when the state of charge has fallen by the re-bulk SOC drop (seen on a device). Off: the BMS always asks for RCV. It matters when the inverter takes its charge voltage from the BMS over CAN or RS485. The presets leave it Off.

**Values:** 0 — Off · 1 — On

<sub>write: Normal · register 0x1114, bit 9, code 0x30 · meaning: seen on a device</sub>

### RCV time

`rcv_time`

How long Absorption lasts once the pack has passed RCV × cells, in hours (stored in tenths of an hour). The BMS ends Absorption on this timer, not when the current has died away, and nothing restarts it (seen on a device). At its end the pack must still be above the SOC 100 % voltage × cells to enter Float, else the BMS goes back to Bulk. Range 0.1–25 h.

<sub>0.1…25 h · write: Normal, not verified · register 0x1504, code 0xB3 · meaning: seen on a device</sub>

### RFV time

`rfv_time`

The time at RFV after which older firmware left Float. Since V19.10 the timer is gone and Float ends by the state of charge instead (the re-bulk SOC drop). V19.30 answered "not supported" to this write, and, from the firmware, the value is not used.

<sub>0…25 h · write: Normal, not verified · register 0x1505, code 0xB4 · meaning: seen on a device</sub>

### Cell RFV (float voltage)

`cell_rfv`

The charge voltage per cell the BMS asks the inverter for in Float, with float mode on: RFV × cells. LiFePO4 needs no trickle charge, so a value near the voltage a full cell settles at keeps almost no current flowing in Float. Equal to RCV, Float changes nothing. Range 1.2–4.4 V; the LiFePO4 preset sets 3.350 V.

<sub>1.2…4.4 V · write: Careful, not verified · register 0x1024, code 0x0A · meaning: not checked on a device</sub>

### Re-bulk SOC drop

`rebulk_soc`

How many percent the state of charge may fall during Float before the BMS goes back to Bulk and asks for the full charge voltage again, counted from the state of charge when Float began. Range 1–50 %. At 1 Float ends at 99 %, after about half a percent of the capacity (seen on a device), so the battery moves between stages all day; a larger value lets Float survive small loads.

<sub>1…50 % · write: Normal, not verified · register 0x1510, code 0xB7 · meaning: seen on a device</sub>

## <a id="settings-factory"></a>Settings: Factory

### KERS

`kers`

A factory switch the JK app labels "KERS" (bit 0 of settings byte 0x1121). Its meaning is not confirmed: no source describes it. V19.30 does not list its code, so a write may be answered "not supported".

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1121, bit 0, code 0x3C · meaning: not confirmed</sub>

### Cell voltage filter

`cell_voltage_filter`

A factory switch the JK app labels "Cell Vtg Filter" (bit 1 of settings byte 0x1121). By its name it filters the cell voltage readings; what it does is not confirmed. V19.30 does not list its code, so a write may be answered "not supported".

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1121, bit 1, code 0x3D · meaning: not confirmed</sub>

### Charge and discharge exclude each other

`charge_discharge_mutex`

A factory switch the JK app labels "Chg&Dsg Mutex" (bit 2 of settings byte 0x1121). By its name charging and discharging would exclude each other; what it does is not confirmed. V19.30 does not list its code, so a write may be answered "not supported".

**Values:** 0 — Off · 1 — On

<sub>write: Normal, not verified · register 0x1121, bit 2, code 0x3E · meaning: not confirmed</sub>

### Distributor ID

`distributor_id`

An identifier of the BMS's distributor, read and written by the JK app. The app refuses to work with a BMS whose distributor ID is not 0 (it says to contact the dealer and disconnects), so leave it at 0. The firmware does not check its range.

<sub>write: Careful, not verified · register 0x14B0, code 0xA4 · meaning: not checked on a device</sub>

### Current sensor range

`current_range`

A factory setting the JK app calls "Current Range": by its name the range of the current sensor, in A. The docs call 0x1110 an undocumented factory constant, so the meaning is not confirmed. A wrong value would give a wrong current and state of charge. V19.30 answered "not supported" to this write.

<sub>100…2000 A · write: Careful, not verified · register 0x1110, code 0x26 · meaning: not confirmed</sub>

## <a id="settings-wire-resistance"></a>Settings: Wire Resistance

### Connection wire resistance

`wire_resistance_01` … `wire_resistance_32` (keys: 32; registers 0x1088 … 0x1104)

The resistance of the busbar or cable between this cell and the next, in mΩ. Under current the BMS subtracts current × this resistance from the cell's reading. 0 means no correction and is the factory value. Write only a value you measured: a guess distorts the cell voltages under load. Range 0–2000 mΩ. Write only the slots of the cells there are: a write past the cell count once coincided with both MOS switching off for a second.

<sub>0…2000 mΩ · write: Normal · register 0x1088, code 0x23 · meaning: not checked on a device</sub>

## <a id="status"></a>Status

### Pack voltage

`pack_voltage`

The battery's voltage, in V: the sum of the cell voltages (within 1 mV on a test device). The charge stages compare it with RCV × cells and with the SOC 100 % voltage × cells. A voltage calibration rescales it.

<sub>unit V · read only · register 0x1290 · meaning: seen on a device</sub>

### Pack current (+ charge, − discharge)

`pack_current`

The current into or out of the battery, in A: plus while charging, minus while discharging. The BMS counts charge with it (the state of charge between 1 and 99 % is that count), so a wrong current calibration shows here and in the state of charge.

<sub>unit A · read only · register 0x1298 · meaning: seen on a device</sub>

### Pack power

`pack_power`

The power into or out of the battery, in W, without a sign: the current's sign says which way it flows.

<sub>unit W · read only · register 0x1294 · meaning: seen on a device</sub>

### State of charge

`soc`

The state of charge, in %: the remaining capacity against the full-charge capacity, rounded to a whole percent. Between 1 and 99 % the BMS counts it from the current; 100 % and 0 % are set by the cell voltages (the SOC 100 % and SOC 0 % voltages). It can wait at 99 % until the next full charge.

<sub>unit % · read only · register 0x12A7 · meaning: seen on a device</sub>

### Remaining capacity

`remaining_capacity`

The charge the BMS counts as left in the battery, in Ah. It is counted from the current, set to full by the SOC 100 % rule, and estimated afresh from the cell voltages when the nominal capacity is written or a preset is loaded. The Overview shows it out of the full charge capacity, the one the BMS counts as full now, and counts the time to full to that; if the BMS does not give it, the nominal capacity stands there.

<sub>unit Ah · read only · register 0x12A8 · meaning: seen on a device</sub>

### Full charge capacity

`full_charge_capacity`

The capacity the BMS counts as full, in Ah: the state of charge is the remaining capacity against it. After a write of the nominal capacity it equals that value (seen on a device).

<sub>unit Ah · read only · register 0x12AC · meaning: seen on a device</sub>

### Cycle count

`cycle_count`

How many charge cycles the BMS has counted. A test battery of 100 Ah showed 2 cycles with 233 Ah charged in its life.

<sub>read only · register 0x12B0 · meaning: seen on a device</sub>

### Total charged capacity

`total_cycle_capacity`

All the charge the battery has taken in its life, in Ah, as the BMS has counted it.

<sub>unit Ah · read only · register 0x12B4 · meaning: seen on a device</sub>

### State of health

`soh`

The state of health, in %, as the BMS reports it. How the BMS works it out is not published; the test batteries read 100 %. Firmware V19.36 and later can set it with the SOH calibration command; V19.30 cannot.

<sub>unit % · read only · register 0x12B8 · meaning: seen on a device</sub>

### Pre-charge

`precharge_on`

On while the discharge pre-charge runs; by its label, that is the "Discharge pre-charge time" before the discharge MOS turns fully on.

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x12B9 · meaning: seen on a device</sub>

### Charge MOS

`charge_mos_on`

Whether the charge MOS is on now. It is on only while the charge MOS enable switch is On and no protection holds it off, so Off with the switch On means a protection or a fault is active.

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x12C0 · meaning: seen on a device</sub>

### Discharge MOS

`discharge_mos_on`

Whether the discharge MOS is on now: Off means the load gets no power from this battery. It is on only while the discharge MOS enable switch is On and no protection holds it off.

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x12C1 · meaning: seen on a device</sub>

### MOS temperature

`mos_temperature`

The temperature of the board's power MOSFETs, in °C. Above the MOS over-temperature both charging and discharging stop (from the firmware). The JK app calls it "CMOS Temp.".

<sub>unit °C · read only · register 0x128A · meaning: seen on a device</sub>

### Battery temperature

`temperature_1` … `temperature_5` (keys: 5; registers 0x129C, 0x129E, 0x12F8, 0x12FA, 0x12FC)

One of up to five battery temperature sensors (T1–T5), in °C. NA means the sensor is not fitted or not reported. The battery temperature protections (too hot or too cold to charge or discharge) and the heater use these readings; the MOS sensor is separate.

<sub>unit °C · read only · register 0x129C · meaning: seen on a device</sub>

### Temperature sensors present

`temperature_sensors`

Which temperature sensors the BMS reports as present: bit 0 the MOS sensor, bits 1–5 the battery sensors T1–T5. Bits 6 and 7 have no published meaning.

**Bits:**

- bit 0 — MOS
- bit 1 — battery 1
- bit 2 — battery 2
- bit 3 — battery 3
- bit 4 — battery 4
- bit 5 — battery 5

<sub>read only · register 0x12D0 · meaning: seen on a device</sub>

### Heating

`heating_on`

On while the heater is working. On a device it came on only while a charger supplied current, with heating enabled and the cells below the start temperature.

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x12D1 · meaning: seen on a device</sub>

### Heater current

`heater_current`

The heater's current, in A; 0 while it is off. On the test device it stayed at 0, probably because no heater is fitted there.

<sub>unit A · read only · register 0x12E6 · meaning: seen on a device</sub>

### Alarms

`alarms`

The BMS's alarm word: every set bit by name, protections and faults, and states that are not faults, such as bit 4 "Fully charged". The names are the vendor's; the bit positions have not been checked on a device with an alarm active. The Status page lists them on top, with the time left until each protection releases.

<details>
<summary>Bits (32)</summary>

- bit 0 — Balance-wire resistance abnormal
- bit 1 — MOSFET over-temperature
- bit 2 — Cell count differs from the settings
- bit 3 — Current sensor fault
- bit 4 — Fully charged
- bit 5 — Battery over-voltage
- bit 6 — Charge over-current
- bit 7 — Charge short circuit
- bit 8 — Charge over-temperature
- bit 9 — Charge under-temperature
- bit 10 — CPUAUX fault
- bit 11 — Cell under-voltage
- bit 12 — Battery under-voltage
- bit 13 — Discharge over-current
- bit 14 — Discharge short circuit
- bit 15 — Discharge over-temperature
- bit 16 — Charge MOS fault
- bit 17 — Discharge MOS fault
- bit 18 — GPS disconnected
- bit 19 — Setup passcode is still the factory one
- bit 20 — Discharge turn-on failed
- bit 21 — Battery over-temperature warning
- bit 22 — Temperature sensor fault
- bit 23 — Parallel limiter module fault
- bit 24 — Short-circuit protection failed to release
- bit 25 — Discharge over-current, level 2
- bit 26 — Discharge over-current, level 3
- bit 27 — Discharge under-temperature warning
- bit 28 — GPS remote lock
- bit 29 — Alarm bit 29 (not described)
- bit 30 — Alarm bit 30 (not described)
- bit 31 — Alarm bit 31 (not described)

</details>

<sub>read only · register 0x12A0 · meaning: not checked on a device</sub>

### User alarm word 1

`user_alarms_1`

A second alarm word, shown as a number. Its bits are not published and the vendor's own app does not decode them, so their meaning is not confirmed. 0 means no bit is set.

<sub>read only · register 0x12BA · meaning: not confirmed</sub>

### User alarm word 2

`user_alarms_2`

A third alarm word, by name: temperature too high, too low or too uneven, cell voltage too high or too low, over-current, and sensor, charger and heater failures. The names are from the vendor's app model; none has been seen set on a device.

<details>
<summary>Bits (13)</summary>

- bit 0 — Temperature too high
- bit 1 — Temperature too low
- bit 2 — Temperature difference too large
- bit 3 — Cell voltage too high
- bit 4 — Cell voltage too low
- bit 5 — Discharge over-current
- bit 6 — Charge over-current
- bit 7 — Temperature sensor failure
- bit 8 — Charger communication failure
- bit 10 — Heating relay failure
- bit 11 — Charger failure
- bit 12 — Low-temperature heating failure
- bit 13 — Heater failure

</details>

<sub>read only · register 0x12C2 · meaning: not checked on a device</sub>

### Discharge over-current protection ends in

`discharge_ocp_release`

While the discharge over-current protection holds the load off, the seconds until it releases by itself; 0 otherwise. The wait is the discharge over-current recovery time.

<sub>unit s · read only · register 0x12C4 · meaning: not checked on a device</sub>

### Discharge short-circuit protection ends in

`discharge_scp_release`

While the discharge short-circuit protection holds the MOS off, the seconds until the board tries again; 0 otherwise. The wait is the short-circuit recovery time.

<sub>unit s · read only · register 0x12C6 · meaning: not checked on a device</sub>

### Charge over-current protection ends in

`charge_ocp_release`

While the charge over-current protection holds charging off, the seconds until it releases by itself; 0 otherwise. The wait is the charge over-current recovery time.

<sub>unit s · read only · register 0x12C8 · meaning: not checked on a device</sub>

### Charge short-circuit protection ends in

`charge_scp_release`

While the charge short-circuit protection holds the MOS off, the seconds until the board tries again; 0 otherwise. The wait is the short-circuit recovery time.

<sub>unit s · read only · register 0x12CA · meaning: not checked on a device</sub>

### Under-voltage protection ends in

`uvp_release`

The vendor names it the time until the cell under-voltage protection releases, in seconds; 0 when it is not active. The protection itself ends by voltage (every cell above Cell UVP recovery), so what this countdown adds is not confirmed.

<sub>unit s · read only · register 0x12CC · meaning: not confirmed</sub>

### Over-voltage protection ends in

`ovp_release`

The vendor names it the time until the cell over-voltage protection releases, in seconds; 0 when it is not active. The protection itself ends by voltage (every cell below Cell OVP recovery), so what this countdown adds is not confirmed. The JK app also shows it beside the "Fully charged" state.

<sub>unit s · read only · register 0x12CE · meaning: not confirmed</sub>

### Emergency start time left

`emergency_time_left`

The seconds left of an emergency start; 0 when none runs. On a device it started at the emergency duration and went to 0 when a second emergency command cancelled it. The Service page's emergency buttons go by it, and so do the commands "emergency_on" and "emergency_off".

<sub>unit s · read only · register 0x12D4 · meaning: seen on a device</sub>

### Charge stage

`charge_stage`

The charge stage: 0 Bulk, 1 Absorption, 2 Float; all three were seen on a device. The stages move only with float mode on; with it off the value stays 0 (from the firmware).

**Values:** 0 — Bulk · 1 — Absorption · 2 — Float

<sub>read only · register 0x1312 · meaning: seen on a device</sub>

### Time in the charge stage

`charge_stage_time`

The seconds spent in the current charge stage: 0 in Bulk, and the count starts again at each change of stage. In Absorption it runs up to the RCV time.

<sub>unit s · read only · register 0x1310 · meaning: seen on a device</sub>

### Run time

`run_time`

The run time, as the BMS counts it, in seconds; the Status page shows it in days, hours and minutes.

<sub>unit s · read only · register 0x12BC · meaning: seen on a device</sub>

### Time until sleep

`sleep_time_left`

The smart-sleep countdown, in seconds (the Status page shows days, hours and minutes). While smart sleep is on it counts down 1 per second; while it is off it rests at the smart sleep delay × 3600 (86400 for 24 h). A write of the delay restarts it.

<sub>unit s · read only · register 0x1308 · meaning: seen on a device</sub>

### Clock (seconds since 2020-01-01 00:00 UTC+8)

`rtc`

The BMS's clock, in seconds since 2020-01-01 00:00 in the zone of whoever set it last: China time (UTC+8) as the JK phone app sets it (seen on a V19.30 unit); other software can leave another zone. The Status and Device pages show it in this PC's time zone, taking UTC+8 as the base; the Device page and the command "clock" can set it to this PC's time. It stamps the event log.

<sub>unit s · read only · register 0x1300 · meaning: seen on a device</sub>

### System tick counter

`system_ticks`

A tick counter of the BMS's controller, in seconds (it counts tenths of a second). A service value.

<sub>unit s · read only · register 0x12F0 · meaning: seen on a device</sub>

### Detailed log count

`detailed_log_count`

How many records the BMS's detailed event log holds, as the JK app reads it (the app takes it as the log's size). The register map lists it as not documented.

<sub>read only · register 0x1304 · meaning: not checked on a device</sub>

### Pack voltage (low resolution)

`pack_voltage_2`

The pack voltage again at a lower resolution, in steps of 0.01 V. It should agree with the pack voltage.

<sub>unit V · read only · register 0x12E4 · meaning: seen on a device</sub>

### Pack voltage calibration factor

`voltage_calibration_factor`

The factor the BMS scales its pack voltage reading by. The voltage calibration command computes a new one (new = old × true ÷ measured) and refuses any result outside 2.95–3.05 (seen on a device), so only a small correction is possible: about −1.5 % to +1.8 % from 2.995.

<sub>read only · register 0x12DC · meaning: seen on a device</sub>

### Discharge current correction factor

`discharge_current_correction`

A correction factor of the discharge current reading, by the vendor's name; the test device read 1. How it is applied is not published.

<sub>read only · register 0x12D6 · meaning: not checked on a device</sub>

### Charge current sensor voltage

`charge_sensor_voltage`

The zero offset of the charge current sensor, in mV (the vendor's "Volt. Charg. Curr."). A service value.

<sub>unit mV · read only · register 0x12D8 · meaning: seen on a device</sub>

### Discharge current sensor voltage

`discharge_sensor_voltage`

The zero offset of the discharge current sensor, in mV (the vendor's "Volt. Discharg. Curr."). A service value.

<sub>unit mV · read only · register 0x12DA · meaning: seen on a device</sub>

### Charge PWM

`charge_pwm`

The JK app's "Charg. PWM", given in % by the vendor's model: by its name a PWM duty of the charge path. Its meaning is not confirmed; the number is shown as read.

<sub>read only · register 0x12E0 · meaning: not confirmed</sub>

### Discharge PWM

`discharge_pwm`

The JK app's "Discharg. PWM", given in % by the vendor's model: by its name a PWM duty of the discharge path. Its meaning is not confirmed; the number is shown as read.

<sub>read only · register 0x12E2 · meaning: not confirmed</sub>

### Relay

`relay`

A relay's state as the JK app's status tab shows it ("Relay", On or Off). Which relay it is is not published, so its meaning is not confirmed.

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x12E8 · meaning: not confirmed</sub>

### ACC

`acc`

The "ACC Status" of the JK app's status tab, On or Off: by its name an ACC input. Its meaning is not confirmed.

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x12E9 · meaning: not confirmed</sub>

### Special charger

`special_charger_on`

Whether a special charger is plugged in, in the vendor's words ("Plugged", "Not plugged"). What counts as a special charger is not confirmed.

**Values:** 0 — Not plugged in · 1 — Plugged in

<sub>read only · register 0x12EA · meaning: not confirmed</sub>

### Startup flag

`startup_flag`

The JK app's "Startup Flag", a number. Its meaning is not confirmed.

<sub>read only · register 0x12EB · meaning: not confirmed</sub>

### C− voltage (raw)

`c_minus_voltage`

The JK app's "Vol C-", read as a signed byte: by its name a voltage at the C- terminal. Its unit and meaning are not confirmed, so the raw number is shown.

<sub>read only · register 0x12EC · meaning: not confirmed</sub>

### MCU ID

`mcu_id`

The JK app's "MCUID", a number: by its name an identifier of the BMS's microcontroller. Its meaning is not confirmed.

<sub>read only · register 0x12ED · meaning: not confirmed</sub>

### Charger

`charger_plugged`

Whether the BMS sees a charger plugged in ("Plugged" or "Not plugged", the vendor's words). How it detects one is not published.

**Values:** 0 — Not plugged in · 1 — Plugged in

<sub>read only · register 0x12EF · meaning: not checked on a device</sub>

### PVD trigger time

`pvd_trigger_time`

The JK app's "PVD Trig. Time", in seconds (it counts tenths): by its name the time of a PVD trigger. Its meaning is not confirmed.

<sub>unit s · read only · register 0x12F4 · meaning: not confirmed</sub>

### Charge current correction factor

`charge_current_correction`

A correction factor of the charge current reading, by the vendor's name ("Charg. Curr. Correct"). How it is applied is not confirmed.

<sub>read only · register 0x12FE · meaning: not confirmed</sub>

### Current limiter

`current_limiter`

Whether the limiter of the current between parallel packs is acting now (the vendor's "Par-Limiter"). The setting "Parallel current limiter disabled" switches it off.

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x130C · meaning: not checked on a device</sub>

### Display buzzer alarm

`lcd_alarm`

Whether the display's buzzer alarm is triggered now, by its source and trigger value (the Alarm and Emergency settings).

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x1313, bit 0 · meaning: not checked on a device</sub>

### Dry contact 1 alarm

`dry1_alarm`

Whether dry contact 1 is triggered now, by its source and trigger value (the Alarm and Emergency settings).

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x1313, bit 1 · meaning: not checked on a device</sub>

### Dry contact 2 alarm

`dry2_alarm`

Whether dry contact 2 is triggered now, by its source and trigger value (the Alarm and Emergency settings).

**Values:** 0 — Off · 1 — On

<sub>read only · register 0x1313, bit 2 · meaning: not checked on a device</sub>

### Pack balance state, bit 3

`pack_balance_bit3`

One of the two bits the JK app shows side by side as "PACK Balance" (bit 3 first): by its name the state of balancing between packs in parallel. What each value means is not confirmed, so the bit is shown as a number.

<sub>read only · register 0x1313, bit 3 · meaning: not confirmed</sub>

### Pack balance state, bit 4

`pack_balance_bit4`

The second of the two bits the JK app shows side by side as "PACK Balance" (after bit 3): by its name the state of balancing between packs in parallel. What each value means is not confirmed, so the bit is shown as a number.

<sub>read only · register 0x1313, bit 4 · meaning: not confirmed</sub>

### Pack balance current

`pack_balance_current`

By the JK app's label, the current of balancing between packs in parallel, in A (a signed byte in steps of 0.1 A). Its meaning is not confirmed on a device.

<sub>unit A · read only · register 0x1314 · meaning: not confirmed</sub>

## <a id="cells"></a>Cells

### Cell voltage

`cell_01` … `cell_32` (keys: 32; registers 0x1200 … 0x123E)

The voltage of one cell, as the BMS measures it on that cell's balance lead. Slots past the cell count read 0. The protections look at single cells (from the firmware): any cell above Cell OVP stops charging, any below Cell UVP stops discharging, so one cell that drifts away from the others decides for the whole battery.

<sub>unit V · read only · register 0x1200 · meaning: seen on a device</sub>

### Cells present

`cell_mask`

Which cell slots hold a cell, as cell numbers counted from 1: bit n set means cell n + 1 is present. The Cells page shows only the cells listed here. Read only.

<sub>read only · register 0x1240 · meaning: seen on a device</sub>

### Average cell voltage

`cell_average`

The average of the cell voltages, as the BMS computes it, in V. The Cells page draws each cell's bar as its difference from this average.

<sub>unit V · read only · register 0x1244 · meaning: seen on a device</sub>

### Cell voltage difference

`cell_delta`

The difference between the highest and the lowest cell, in V. The balancer starts when it exceeds the balance trigger delta while the cells are above the balance start voltage. The device measures it itself: it may differ by a few mV from the highest less the lowest voltage shown. A difference that grows near full charge is the first sign that the cells drift apart.

<sub>unit V · read only · register 0x1246 · meaning: seen on a device</sub>

### Highest cell (index from 0)

`cell_max_index`

Which cell is the highest now, counted from 0 as the BMS sends it (0 is cell 1); a bench run confirmed that the count starts at 0. The window marks in orange the highest of the voltages it shows, which may be another cell.

<sub>read only · register 0x1248 · meaning: seen on a device</sub>

### Lowest cell (index from 0)

`cell_min_index`

Which cell is the lowest now, counted from 0 as the BMS sends it (0 is cell 1); a bench run confirmed that the count starts at 0. The window marks in blue the lowest of the voltages it shows, which may be another cell.

<sub>read only · register 0x1249 · meaning: seen on a device</sub>

### Balance lead resistance

`lead_resistance_01` … `lead_resistance_32` (keys: 32; registers 0x124A … 0x1288)

The resistance of one cell's balance lead (the thin sense wire from the BMS to the cell), as the BMS measures it, in mΩ. A high value points to a poor crimp or a loose connector. A lead over the BMS's limit sets its bit in the lead alarms and alarm bit 0; the limit itself is not published.

<sub>unit mΩ · read only · register 0x124A · meaning: seen on a device</sub>

### Balance lead resistance alarms

`lead_resistance_alarms`

Which balance leads the BMS reports as over its resistance limit, by cell number counted from 1: bit n is the lead of cell n + 1. A set bit also sets alarm bit 0, "Balance-wire resistance abnormal". The Cells page highlights those resistances; check the crimp and the connector of a flagged lead.

<sub>read only · register 0x128C · meaning: seen on a device</sub>

### Balancing

`balance_state`

What the balancer is doing: 0 off; 1 and 2 at work, named as the JK app's own screen shows them (1: on the highest cell, discharging it; 2: on the lowest cell, charging it); 3 on. The register map words 1 and 2 the other way round, so which is which is not confirmed on a device. The current it moves is the balance current.

**Values:** 0 — Off · 1 — Discharging the highest cell · 2 — Charging the lowest cell · 3 — On

<sub>read only · register 0x12A6 · meaning: not confirmed</sub>

### Balance current

`balance_current`

The current the balancer is moving between cells now, in A; 0 while it rests. It stays within the max balance current.

<sub>unit A · read only · register 0x12A4 · meaning: seen on a device</sub>

## <a id="device"></a>Device

### Model

`model`

The BMS's model name as the BMS reports it, for example JK-PB2A16S20P (the JK app reads 15 characters of it). The Overview shows it with the hardware and firmware versions.

<sub>read only · register 0x1400 · meaning: seen on a device</sub>

### Maximum cell count

`max_cells`

The most cells this board can manage in series, as the BMS reports it. The cell count may not go above it (JK Pulse warns when a typed one does); the JK app sizes its cell grid by it.

<sub>read only · register 0x140F · meaning: not checked on a device</sub>

### Hardware version

`hardware_version`

The board's hardware version, as the BMS reports it (19A on the test board). Read only.

<sub>read only · register 0x1410 · meaning: seen on a device</sub>

### Firmware version

`firmware_version`

The firmware version (19.30 on the test board). Some facts in this help depend on it: V19.10 replaced the RFV timer with the re-bulk SOC drop, and V19.36 added SOC and SOH calibration. Read only.

<sub>read only · register 0x1418 · meaning: seen on a device</sub>

### Serial number

`serial`

The factory identifier, the JK app's serial number: the same text as the factory Bluetooth name. Read only. Keep it out of screenshots you share.

<sub>read only · register 0x1450 · meaning: seen on a device</sub>

### Manufacturing date (YYMMDD)

`manufacturing_date`

The manufacturing date, as YYMMDD; the JK app calls it "First On Date". It can be written only while it reads 000000, and the JK app then writes today's date by itself, a second after connecting. Once written it cannot be changed, so check a typed date twice.

<sub>write: Careful, not verified · register 0x1448, code 0x9E · meaning: not checked on a device</sub>

### Total run time

`total_run_time`

How long the BMS has run in all since it was made, in seconds; a restart does not reset it (seen on a device). The window shows it in days and hours.

<sub>unit s · read only · register 0x1420 · meaning: seen on a device</sub>

### Power-on count

`power_on_count`

How many times the BMS has started; a restart adds one (seen on a device).

<sub>read only · register 0x1424 · meaning: seen on a device</sub>

### CAN protocol library version

`can_library_version`

The version of the BMS's library of CAN protocols (1 on the test device). Read only.

<sub>read only · register 0x1506 · meaning: seen on a device</sub>

### Hardware option

`hardware_option`

The JK app's "Hardware option" from its About screen, a text of up to 12 characters. What it encodes is not confirmed.

<sub>read only · register 0x14B8 · meaning: not confirmed</sub>

### MPTL version

`mptl_version`

A version byte the JK app's About screen shows as an "MPTL" version. The vendor's model calls it "UART MPT L Ver", next to "CAN MPT L Ver", which is the CAN protocol library's version, so it is probably the serial protocol library's; that is not confirmed.

<sub>read only · register 0x14E7 · meaning: not confirmed</sub>

### Bluetooth name

`bt_name`

The name the Bluetooth module advertises, with the pack address added as -NN (-00, -01, …). A write renames the module at once: the link drops, and apps that knew the old name lose the BMS until they find the new one. At most 12 characters can be written, while the factory name can be longer (15 characters on a test device), so writing the same name back would cut it.

<sub>write: Careful, not verified · register 0x1428, code 0x9B · meaning: not checked on a device</sub>

### Bluetooth passcode

`bt_passcode`

The passcode the JK app asks for when it connects, if the BMS's device info requests the prompt. The BMS itself never checks it: the app compares it inside the phone, and any client that reads the device info, JK Pulse included, can see it. Treat it as a guard against a neighbour's accidental taps, not as security. The window shows it only after Show, the command line only with "info --show-passcodes"; at most 12 characters. Write the new one down.

<sub>write: Careful, not verified · register 0x1438, code 0x9C · meaning: not checked on a device</sub>

### Setup passcode

`setup_passcode`

The passcode the JK app asks for before it lets you change settings. As with the Bluetooth passcode, the BMS never checks it: the app compares it inside the phone. JK Pulse writes without it. While it is still the factory one, alarm bit 19 ("Setup passcode is still the factory one") stays on, and another value clears it (seen on another JK model). The window shows it only after Show, the command line only with "info --show-passcodes"; at most 12 characters. Write the new one down.

<sub>write: Careful, not verified · register 0x1470, code 0xA0 · meaning: not checked on a device</sub>

## <a id="service-commands"></a>Service: Commands

### Restart the BMS

`restart`

Restarts the BMS's controller. Over Modbus it was seen: the BMS answered, restarted within about a second, kept its settings and state of charge, and counted one more power-on. Over Bluetooth the code is not in V19.30's command list and has not been tried.

<sub>Service command, not verified · code 0x66 · meaning: seen on a device</sub>

### Shut down the BMS (the load loses power)

`shutdown`

Turns the BMS off about a second after the command (from the firmware): the load loses power. Over Bluetooth the code is not in V19.30's command list and has not been tried. A BMS that switched itself off at the power-off voltage wakes with its button or a charger; after this command the same is expected, not tried.

<sub>Service command, not verified · code 0x65 · meaning: not checked on a device</sub>

### Factory reset (calibration kept)

`factory_reset`

Returns every setting to the factory defaults while keeping the voltage and current calibration (from the firmware, not tried). Every value you set has to be entered again. JK Pulse never sends the full reset that also erases the calibration. Over Bluetooth the code is not in V19.30's command list.

<sub>Service command, not verified · code 0x9D · meaning: not checked on a device</sub>

### Load the Li-ion (NCM) preset: every threshold, SOC reset

`preset_ncm`

Loads the Li-ion (NCM) preset: every setting but the pack address is overwritten with the preset's values (for example Cell OVP 4.200 V, Cell UVP 2.820 V, RCV 4.190 V), and the state of charge is estimated afresh from the cell voltages. Never load it on a LiFePO4 battery. Undoing it means writing every field back by hand. From the firmware; not tried.

<sub>Service command, not verified · code 0x68 · meaning: not checked on a device</sub>

### Load the LiFePO4 preset: every threshold, SOC reset

`preset_lfp`

Loads the LiFePO4 preset: every setting but the pack address is overwritten with the preset's values (Cell OVP 3.650 V, Cell UVP 2.500 V, RCV 3.450 V, capacity 200 Ah, charging allowed down to −10 °C, float mode off), and the state of charge is estimated afresh from the cell voltages (seen on a device over Modbus). Check the capacity and the low-temperature limits afterwards. Undoing it means writing every field back by hand.

<sub>Service command, not verified · code 0x69 · meaning: seen on a device</sub>

### Load the LTO preset: every threshold, SOC reset

`preset_lto`

Loads the LTO (lithium titanate) preset: every setting but the pack address is overwritten (for example Cell OVP 2.700 V, Cell UVP 1.800 V, RCV 2.680 V), and the state of charge is estimated afresh. Only for LTO cells. Undoing it means writing every field back by hand. From the firmware; not tried.

<sub>Service command, not verified · code 0x6A · meaning: not checked on a device</sub>

### Emergency start on (bypasses protection)

`emergency_on`

Starts the emergency start: the discharge MOS turns on for the emergency duration even while a protection holds it off, so that an inverter can start from a battery that cut out on low voltage. The same code toggles, and a second one cancels it, so JK Pulse sends it only while no emergency start runs (the time left is 0). The cells are already low: start charging at once. Seen over Modbus: the countdown started and a second command stopped it; the bypass of a protection and the Bluetooth command were not tried.

<sub>Service command, not verified · code 0x6B · meaning: not checked on a device</sub>

### Emergency start off

`emergency_off`

Cancels a running emergency start: it is the same code a second time (seen over Modbus: the time left went to 0). JK Pulse sends it only while the time left is above 0, since on a stopped one it could start it. Over Bluetooth not tried.

<sub>Service command, not verified · code 0x6B · meaning: seen on a device</sub>

### Voltage calibration: the real pack voltage, mV

`voltage_calibration`

Tells the BMS the true pack voltage, in mV (53.2 V is 53200), measured with a good meter on the battery's own terminals with no current flowing; the BMS rescales its voltage readings (new factor = old × true ÷ measured). It refuses a result outside 2.95–3.05 (seen on a device), so only a small correction is possible: about −1.5 % to +1.8 % from a factor of 2.995; the Status page's "Pack voltage calibration factor" shows yours. A wrong value gives wrong voltages to every protection. Over Bluetooth not tried.

<sub>1000…200000 mV · Service command, not verified · code 0x64 · meaning: seen on a device</sub>

### Current calibration: the real current, mA (0 with no current)

`current_calibration`

Calibrates the current reading, in mA, not in amperes as in the JK app: 5 A is 5000. With no current flowing, send 0 (or anything below 51) to set the zero point; while current flows, that would make every later reading wrong. Under a known load, send the true current to set the gain, which must stay within ±20 % (from the firmware, not tried). The state of charge is counted from this reading: calibrate only with a trustworthy clamp meter or shunt.

<sub>0…2000000 mA · Service command, not verified · code 0x67 · meaning: not checked on a device</sub>

### SOC calibration, %

`soc_calibration`

Sets the state of charge, 1–99 %, on firmware V19.36 and later (the vendor's release notes). V19.30 answered "not supported" (seen on the bench), so on this firmware the state of charge cannot be set from outside: it corrects itself at the next full charge.

<sub>1…99 % · Service command, not verified · code 0x6E · meaning: not checked on a device</sub>

### SOH calibration, %

`soh_calibration`

Sets the state of health, 50–100 %, on firmware V19.36 and later (the vendor's release notes call it battery capacity calibration). V19.30 answered "not supported" (seen on the bench).

<sub>50…100 % · Service command, not verified · code 0x6F · meaning: not checked on a device</sub>

### Cycle capacity calibration, mAh

`cycle_capacity_calibration`

By the JK app's label ("CycleCapacity Cal."), it writes the total charged capacity counter, in mAh; the vendor's release notes for V19.36 mention "cycle capacity writing". Which counter it sets is not confirmed, and the jkbms docs list the code among the service functions not to use. V19.30 answered "not supported", and the counters stayed as they were (seen on the bench).

<sub>0…20000000 mAh · Service command, not verified · code 0x70 · meaning: not confirmed</sub>

### Heater test

`heater_test`

The JK app's "Heater Test" button: by its name a test run of the heater. What it does is not confirmed, and the jkbms docs list the code among the service functions not to use. V19.30 answered "not supported" and the heater stayed off (seen on the bench).

<sub>Service command, not verified · code 0x6D · meaning: not confirmed</sub>

### Set the clock: unix seconds

`clock`

Sets the BMS's clock. The value is unix time; JK Pulse sends it as seconds since 2020-01-01 00:00 China time (UTC+8), as the JK phone app does (a V19.30 unit read that base on the bench); other software may have used another zone. With no value it sends this PC's time at the moment of sending. The clock only stamps the event log, so a drift does no harm. Seen over Modbus; over Bluetooth not tried.

<sub>Service command, not verified · code 0x6C · meaning: seen on a device</sub>
