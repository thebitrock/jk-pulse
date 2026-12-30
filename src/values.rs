//! Values in words: a code's name, a switch's On / Off, a bitmask's set bits. One source for the
//! window and the CLI (`Field::word`, `Field::text`), and the values an edit may choose from
//! (`Field::choices`). Every name is (English, Ukrainian); a protocol's name is the vendor's
//! (a product name) in both. A value with no documented name is "unknown", never a blank.

use crate::fields::{Enc, Field, Kind, Value, field};

/// A value and its name: (value, English, Ukrainian).
pub type Name = (u32, &'static str, &'static str);

/// How a field's values read in words (`Field::words`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Words {
    /// 0 Off, 1 On.
    Switch,
    /// 0 No, 1 Yes: a label phrased as a negative ("… disabled") whose register meaning is not
    /// verified on a device, so it is not turned round.
    YesNo,
    /// A name per value; `hidden`: named too, but never offered (the BMS sets them itself).
    /// `enabled`: the key of the info field whose bit n allows value n on this BMS; with none,
    /// every one of `names` is offered.
    Names { names: &'static [Name], hidden: &'static [Name], enabled: Option<&'static str> },
    /// The set bits by name; a bit with none as "bit N".
    Bits(&'static [Name]),
    /// The set bits as numbers, bit 0 being `from` (cells count from 1, protocols from 0).
    Indexes { from: u32 },
}

/// The lowest and the highest cell of a telemetry frame, as indexes from 0: by the voltages the
/// frame has for the cells of its mask, the first of equal ones. Not the device's own indexes
/// (`cell_min_index`, `cell_max_index`), which may name another cell than the voltages beside
/// them. `None`: no cell in the mask.
pub fn extremes(t: &[u8; 300]) -> Option<(usize, usize)> {
    let num = |key: &str| match field(key).expect("in the table").read(t) {
        Value::Num(n) => n,
        Value::Text(_) => unreachable!("{key} is a number"),
    };
    let mask = num("cell_mask") as u32;
    let cells = (0..32usize).filter(|i| mask >> i & 1 == 1);
    let volts: Vec<_> = cells.map(|i| (i, num(&format!("cell_{:02}", i + 1)))).collect();
    let low = volts.iter().min_by(|a, b| a.1.total_cmp(&b.1))?;
    let high = volts.iter().min_by(|a, b| b.1.total_cmp(&a.1))?;
    Some((low.0, high.0))
}

const SWITCH: &[Name] = &[(0, "Off", "Вимкнено"), (1, "On", "Увімкнено")];
const YES_NO: &[Name] = &[(0, "No", "Ні"), (1, "Yes", "Так")];

/// Serial protocol 21: set by the BMS, never offered (not in the app's list either).
pub const HOST: u32 = 21;

/// An unused slot of a protocol list (`serial-ports-and-can.md` §2, §3): named, never offered
/// (the user's ruling, 2026-12-21: a list shows one only as the value read; the CLI can still
/// set one).
const EMPTY: (&str, &str) = ("empty slot", "порожня позиція");

/// The serial protocols named but never offered (`Words::Names::hidden`): the empty slots
/// 17–20, and 21 in a short name (`serial-ports-and-can.md` §2, its row 21), which `HOST_NOTE`
/// says whole, under a list that holds it and on a row's hover (`Field::note`).
pub static SERIAL_HIDDEN: &[Name] = &[
    (17, EMPTY.0, EMPTY.1),
    (18, EMPTY.0, EMPTY.1),
    (19, EMPTY.0, EMPTY.1),
    (20, EMPTY.0, EMPTY.1),
    (HOST, "Set by the BMS when the address is 0", "Ставить сама BMS, коли адреса 0"),
];
pub const HOST_NOTE: (&str, &str) = (
    "Not in the JK app's list: the BMS sets it on the second port when the pack address is 0",
    "Немає у списку застосунку JK: BMS ставить його на другому порту, коли адреса батареї 0",
);

/// The serial-port protocols the JK app offers: `serial-ports-and-can.md` §2 "Serial protocol
/// list" (the vendor client's names, English build), 0–16; 17–21 are `SERIAL_HIDDEN`.
pub static SERIAL: &[Name] = &[
    (0, "4G-GPS Remote module Common protocol V4.2", "4G-GPS Remote module Common protocol V4.2"),
    (1, "JK BMS RS485 Modbus V1.0", "JK BMS RS485 Modbus V1.0"),
    (2, "NIU U SERIES", "NIU U SERIES"),
    (3, "China tower shared battery cabinet V1.1", "China tower shared battery cabinet V1.1"),
    (4, "PACE_RS485_Modbus_V1.3", "PACE_RS485_Modbus_V1.3"),
    (5, "PYLON_low_voltage_Protocol_RS485_V3.5", "PYLON_low_voltage_Protocol_RS485_V3.5"),
    (
        6,
        "Growatt_BMS_RS485_Protocol_1xSxxP_ESS_Rev2.01",
        "Growatt_BMS_RS485_Protocol_1xSxxP_ESS_Rev2.01",
    ),
    (
        7,
        "Voltronic_Inverter_and_BMS_485_communication_protocol_20200325",
        "Voltronic_Inverter_and_BMS_485_communication_protocol_20200325",
    ),
    (8, "China tower shared battery cabinet V2.0", "China tower shared battery cabinet V2.0"),
    (9, "WOW_RS485_Modbus_V1.3", "WOW_RS485_Modbus_V1.3"),
    (10, "JK BMS LCD Protocol V2.0", "JK BMS LCD Protocol V2.0"),
    (11, "UART1 User customization", "UART1 User customization"),
    (12, "UART2 User customization", "UART2 User customization"),
    (13, "(9600)JK BMS RS485 Modbus V1.0", "(9600)JK BMS RS485 Modbus V1.0"),
    (
        14,
        "(9600)PYLON_low_voltage_Protocol_RS485_V3.5",
        "(9600)PYLON_low_voltage_Protocol_RS485_V3.5",
    ),
    (15, "JK BMS PBxx SERIES LCD Protocol V1.0", "JK BMS PBxx SERIES LCD Protocol V1.0"),
    (16, "JK BMS LIN BUS V1.0", "JK BMS LIN BUS V1.0"),
];

/// The CAN protocols: `serial-ports-and-can.md` §3 "CAN protocol numbers" (the vendor client's
/// names, English build), 0–13; the empty slots 14–20 are `CAN_HIDDEN`.
pub static CAN: &[Name] = &[
    (0, "JK BMS CAN Protocol (250K) V2.0", "JK BMS CAN Protocol (250K) V2.0"),
    (
        1,
        "Deye Low-voltage hybrid inverter CAN communication protocol V1.0",
        "Deye Low-voltage hybrid inverter CAN communication protocol V1.0",
    ),
    (2, "PYLON-Low-voltage-V1.2", "PYLON-Low-voltage-V1.2"),
    (
        3,
        "Growatt BMS CAN-Bus-protocol-low-voltage_Rev_05",
        "Growatt BMS CAN-Bus-protocol-low-voltage_Rev_05",
    ),
    (4, "Victron_CANbus_BMS_protocol_20170717", "Victron_CANbus_BMS_protocol_20170717"),
    (5, "MEGAREVO_Hybird_BMSCAN_Protocol_V1.0", "MEGAREVO_Hybird_BMSCAN_Protocol_V1.0"),
    (6, "JK BMS CAN Protocol (500K) V2.0", "JK BMS CAN Protocol (500K) V2.0"),
    (7, "INVT BMS CAN Bus protocol V1.02", "INVT BMS CAN Bus protocol V1.02"),
    (8, "GoodWe LV BMS Protocol (EX/EM/S-BP/BP)", "GoodWe LV BMS Protocol (EX/EM/S-BP/BP)"),
    (9, "FSS-ConnectingBat-TI-en-10 | Version 1.0", "FSS-ConnectingBat-TI-en-10 | Version 1.0"),
    (
        10,
        "MUST PV1800F-CAN communication Protocol1.04.04",
        "MUST PV1800F-CAN communication Protocol1.04.04",
    ),
    (11, "LuxpowerTek Battery CAN protocol V01", "LuxpowerTek Battery CAN protocol V01"),
    (12, "CAN BUS User customization", "CAN BUS User customization"),
    (13, "CAN BUS User customization 2", "CAN BUS User customization 2"),
];

/// The CAN protocols named but never offered: the empty slots 14–20 (§3).
pub static CAN_HIDDEN: &[Name] = &[
    (14, EMPTY.0, EMPTY.1),
    (15, EMPTY.0, EMPTY.1),
    (16, EMPTY.0, EMPTY.1),
    (17, EMPTY.0, EMPTY.1),
    (18, EMPTY.0, EMPTY.1),
    (19, EMPTY.0, EMPTY.1),
    (20, EMPTY.0, EMPTY.1),
];

/// What the display buzzer or a dry contact watches: `register-map.md` §4, the source table
/// after 0x1510 (the vendor app's labels); the app's list holds codes 0–14 (app inventory 1.6).
pub static SOURCES: &[Name] = &[
    (0, "Off", "Вимкнено"),
    (1, "Low SOC", "Низький SOC"),
    (2, "Battery over-voltage", "Перенапруга батареї"),
    (3, "Battery under-voltage", "Низька напруга батареї"),
    (4, "Cell over-voltage", "Перенапруга комірки"),
    (5, "Cell under-voltage", "Низька напруга комірки"),
    (6, "Charge over-current", "Перевищення струму заряду"),
    (7, "Discharge over-current", "Перевищення струму розряду"),
    (8, "Battery over-temperature", "Перегрів батареї"),
    (9, "MOSFET over-temperature", "Перегрів MOSFET"),
    (10, "System alarm", "Системна тривога"),
    (11, "Battery low temperature", "Низька температура батареї"),
    (12, "Remote control", "Дистанційне керування"),
    (13, "Above SOC", "SOC вище порогу"),
    (14, "MOSFET abnormal", "Несправність MOSFET"),
];

/// The charge stage (0x1312): `register-map.md` §3, 0x1312 (all three seen on a device).
pub static CHARGE_STAGES: &[Name] =
    &[(0, "Bulk", "Основний"), (1, "Absorption", "Насичення"), (2, "Float", "Підтримка")];

/// The balancing state (0x12A6), named by what the JK app's own UI does with it (app inventory
/// §1.5: the balancing marker goes on the highest cell at 1, on the lowest at 2); 3 from
/// `capabilities.md`, frame 02 `equStatus` (the client's "ON" for 1, 2 and 3 alike). The
/// register map (§3, 0x12A6) words 1 and 2 otherwise ("charging cells", "discharging cells").
/// Not confirmed on a device. The Cells page and the Overview read it from here
/// (`gui::model::Balance`).
pub static BALANCE_STATES: &[Name] = &[
    (0, "Off", "Вимкнено"),
    (1, "Discharging the highest cell", "Розряджає найвищу комірку"),
    (2, "Charging the lowest cell", "Заряджає найнижчу комірку"),
    (3, "On", "Увімкнено"),
];

/// The shared port (0x1114 bit 3): `register-map.md` §2.6, the 0x1114 bits ("Shared port is
/// RS485 (0 = CAN)"); `capabilities.md` frame 01 `switchStatus` bit 3 ("CAN;RS485").
pub static SHARED_PORT: &[Name] = &[(0, "CAN", "CAN"), (1, "RS485", "RS485")];

/// A charger plugged in or not: `capabilities.md` frame 02, `specialChargerSta` and
/// `chargePlugged` ("Not Plugged", "Plugged").
pub static PLUGGED: &[Name] =
    &[(0, "Not plugged in", "Не під'єднано"), (1, "Plugged in", "Під'єднано")];

/// The 0x12A0 alarm word's bits: `register-map.md` §3 "0x12A0 alarm bits"; 29 to 31 are not
/// described there, but a set one is named all the same.
pub static ALARMS: &[Name] = &[
    (0, "Balance-wire resistance abnormal", "Опір балансувального дроту поза нормою"),
    (1, "MOSFET over-temperature", "Перегрів MOSFET"),
    (2, "Cell count differs from the settings", "Кількість комірок не збігається з налаштуванням"),
    (3, "Current sensor fault", "Несправність датчика струму"),
    (4, "Fully charged", "Повністю заряджено"),
    (5, "Battery over-voltage", "Перенапруга батареї"),
    (6, "Charge over-current", "Перевищення струму заряду"),
    (7, "Charge short circuit", "Коротке замикання під час заряду"),
    (8, "Charge over-temperature", "Перегрів під час заряду"),
    (9, "Charge under-temperature", "Занадто холодно для заряду"),
    (10, "CPUAUX fault", "Збій CPUAUX"),
    (11, "Cell under-voltage", "Низька напруга комірки"),
    (12, "Battery under-voltage", "Низька напруга батареї"),
    (13, "Discharge over-current", "Перевищення струму розряду"),
    (14, "Discharge short circuit", "Коротке замикання під час розряду"),
    (15, "Discharge over-temperature", "Перегрів під час розряду"),
    (16, "Charge MOS fault", "Несправність MOS заряду"),
    (17, "Discharge MOS fault", "Несправність MOS розряду"),
    (18, "GPS disconnected", "GPS від'єднано"),
    (19, "Setup passcode is still the factory one", "Пароль налаштувань досі заводський"),
    (20, "Discharge turn-on failed", "Не вдалося увімкнути розряд"),
    (21, "Battery over-temperature warning", "Попередження: перегрів батареї"),
    (22, "Temperature sensor fault", "Несправність датчика температури"),
    (23, "Parallel limiter module fault", "Несправність модуля паралельного обмежувача"),
    (24, "Short-circuit protection failed to release", "Не вдалося зняти захист від КЗ"),
    (25, "Discharge over-current, level 2", "Перевищення струму розряду, рівень 2"),
    (26, "Discharge over-current, level 3", "Перевищення струму розряду, рівень 3"),
    (27, "Discharge under-temperature warning", "Попередження: занадто холодно для розряду"),
    (28, "GPS remote lock", "Віддалене блокування через GPS"),
    (29, "Alarm bit 29 (not described)", "Біт тривоги 29 (не описаний)"),
    (30, "Alarm bit 30 (not described)", "Біт тривоги 30 (не описаний)"),
    (31, "Alarm bit 31 (not described)", "Біт тривоги 31 (не описаний)"),
];

/// The 0x12C2 user alarm word 2: `register-map.md` §3 "0x12C2 user alarm word 2 bits" (bit 9
/// unused).
pub static USER_ALARMS_2: &[Name] = &[
    (0, "Temperature too high", "Зависока температура"),
    (1, "Temperature too low", "Занизька температура"),
    (2, "Temperature difference too large", "Завелика різниця температур"),
    (3, "Cell voltage too high", "Зависока напруга комірки"),
    (4, "Cell voltage too low", "Занизька напруга комірки"),
    (5, "Discharge over-current", "Перевищення струму розряду"),
    (6, "Charge over-current", "Перевищення струму заряду"),
    (7, "Temperature sensor failure", "Несправність датчика температури"),
    (8, "Charger communication failure", "Збій зв'язку із зарядним пристроєм"),
    (10, "Heating relay failure", "Несправність реле підігріву"),
    (11, "Charger failure", "Несправність зарядного пристрою"),
    (12, "Low-temperature heating failure", "Збій підігріву на холоді"),
    (13, "Heater failure", "Несправність нагрівача"),
];

/// The temperature sensors present (0x12D0): `capabilities.md` frame 02 `tempSensorAbsent`
/// (bit 0 the MOS sensor, bits 1–5 the battery sensors 1–5).
pub static SENSORS: &[Name] = &[
    (0, "MOS", "MOS"),
    (1, "battery 1", "батарея 1"),
    (2, "battery 2", "батарея 2"),
    (3, "battery 3", "батарея 3"),
    (4, "battery 4", "батарея 4"),
    (5, "battery 5", "батарея 5"),
];

fn name_of(names: &[Name], n: u32, uk: bool) -> Option<String> {
    let x = names.iter().find(|x| x.0 == n)?;
    Some(if uk { x.2 } else { x.1 }.into())
}

/// The set bits of `n`, bit 0 counted as `from`: runs of three or more as "a–b".
fn indexes(n: u32, from: u32) -> Vec<String> {
    let set: Vec<u32> = (0..32).filter(|b| n >> b & 1 == 1).map(|b| b + from).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < set.len() {
        let mut j = i;
        while j + 1 < set.len() && set[j + 1] == set[j] + 1 {
            j += 1;
        }
        match j - i {
            0 => out.push(set[i].to_string()),
            1 => out.extend([set[i].to_string(), set[j].to_string()]),
            _ => out.push(format!("{}–{}", set[i], set[j])),
        }
        i = j + 1;
    }
    out
}

impl Field {
    /// A longer word on value `n`, for a note under its list and a row's hover: protocol 21's
    /// (`HOST_NOTE`).
    pub fn note(&self, n: f64) -> Option<(&'static str, &'static str)> {
        match self.words()? {
            Words::Names { hidden, .. } if hidden.iter().any(|x| x.0 as f64 == n) => {
                (n == HOST as f64).then_some(HOST_NOTE)
            }
            _ => None,
        }
    }

    /// Whether `v` is a value this field's list (`choices`) does not offer on this BMS: a
    /// protocol its info frame's bitmap does not allow, one the BMS only sets itself. For
    /// `Field::warnings`; never for a typed field.
    pub fn not_offered(&self, v: f64, info: &[u8; 300]) -> bool {
        let list = matches!(self.words(), Some(Words::Names { .. }));
        list && self.choices(info, v).contains(&(v as u32, false))
    }

    /// How its values read in words: the table's (`coded`), else On / Off for a write that
    /// takes only 0 or 1 (a `Bit` field or a `Flag` write: `switch_ok`); `None`: plain numbers.
    pub fn words(&self) -> Option<Words> {
        let switch = matches!(self.kind, Kind::Bit { .. })
            || self.write.as_ref().is_some_and(|w| w.enc == Enc::Flag);
        self.coded.or((switch && self.write.is_some()).then_some(Words::Switch))
    }

    /// Value `n`'s name alone, for `key = value (name)`: "On", "Bulk", the set bits ("none" if
    /// none); "unknown" for a code without a name. `None` for a plain number.
    pub fn word(&self, n: f64, uk: bool) -> Option<String> {
        let words = self.words()?;
        let t = |en: &str, ukr: &str| if uk { ukr } else { en }.to_string();
        // Every coded field is a whole number from 0: anything else has no name.
        let code = (n >= 0.0 && n.fract() == 0.0 && n <= u32::MAX as f64).then_some(n as u32);
        let named = |names| code.and_then(|c| name_of(names, c, uk));
        let set = |v: Vec<String>| if v.is_empty() { t("none", "немає") } else { v.join(", ") };
        Some(match words {
            Words::Switch => named(SWITCH),
            Words::YesNo => named(YES_NO),
            Words::Names { names, hidden, .. } => named(names).or_else(|| named(hidden)),
            Words::Bits(names) => code.map(|c| {
                let bit = |b| name_of(names, b, uk).unwrap_or(format!("{} {b}", t("bit", "біт")));
                set((0..32).filter(|b| c >> b & 1 == 1).map(bit).collect())
            }),
            Words::Indexes { from } => code.map(|c| set(indexes(c, from))),
        }
        .unwrap_or_else(|| t("unknown", "невідомо")))
    }

    /// Value `n` as a page shows it: a switch's word ("On"), a code's "N — name" ("N — unknown"
    /// without one), a bitmask's set bits. `None` for a plain number.
    pub fn text(&self, n: f64, uk: bool) -> Option<String> {
        let w = self.word(n, uk)?;
        Some(match self.words()? {
            Words::Switch | Words::YesNo if n == 0.0 || n == 1.0 => w,
            Words::Bits(_) | Words::Indexes { .. } => w,
            _ => format!("{n} — {w}"),
        })
    }

    /// What an edit of a switch or a list chooses from: (value, offered). A list with a bitmap
    /// (`Words::Names::enabled`) offers what this BMS enables in `info`; never a hidden value
    /// (an empty slot, protocol 21). `current` is always in it, unoffered if so, so the value
    /// read never disappears. Empty: the value is typed, or the field is only read.
    pub fn choices(&self, info: &[u8; 300], current: f64) -> Vec<(u32, bool)> {
        if self.write.is_none() {
            return vec![];
        }
        let mut v: Vec<(u32, bool)> = match self.words() {
            Some(Words::Switch | Words::YesNo) => vec![(0, true), (1, true)],
            Some(Words::Names { names, enabled: None, .. }) => {
                names.iter().map(|x| (x.0, true)).collect()
            }
            Some(Words::Names { hidden, enabled: Some(key), .. }) => {
                let bits = match field(key).map(|b| b.read(info)) {
                    Some(Value::Num(b)) => b as u32,
                    _ => 0,
                };
                let shown = |n: &u32| bits >> n & 1 == 1 && hidden.iter().all(|h| h.0 != *n);
                (0..32).filter(shown).map(|n| (n, true)).collect()
            }
            _ => return vec![],
        };
        let cur = current as u32;
        if current >= 0.0 && current.fract() == 0.0 && !v.iter().any(|c| c.0 == cur) {
            v.push((cur, false));
            v.sort_unstable();
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::{Block, FIELDS, Warning, byte};

    fn info() -> [u8; 300] {
        *include_bytes!("../tests/vectors/v19.30-info.bin")
    }
    fn f(key: &str) -> &'static Field {
        field(key).unwrap_or_else(|| panic!("no field {key}"))
    }
    fn text(key: &str, n: f64, uk: bool) -> String {
        f(key).text(n, uk).unwrap_or_else(|| panic!("{key}: no words"))
    }

    #[test]
    fn serial_protocol_names() {
        for key in ["uart1_protocol", "uart2_protocol", "uart3_protocol", "uart4_protocol"] {
            assert_eq!(f(key).word(1.0, false).unwrap(), "JK BMS RS485 Modbus V1.0", "{key}");
            assert_eq!(text(key, 4.0, true), "4 — PACE_RS485_Modbus_V1.3", "{key}");
            assert_eq!(text(key, 17.0, true), "17 — порожня позиція", "{key}");
            assert_eq!(text(key, 22.0, false), "22 — unknown", "{key}");
            assert_eq!(text(key, 99.0, true), "99 — невідомо", "{key}");
        }
        // The user's "UART2 21": a short name, the whole sentence as its note; a serial port's
        // only (M2: CAN and the sources hold no 21).
        for key in ["uart1_protocol", "uart2_protocol", "uart3_protocol", "uart4_protocol"] {
            assert_eq!(text(key, 21.0, false), "21 — Set by the BMS when the address is 0");
            assert_eq!(text(key, 21.0, true), "21 — Ставить сама BMS, коли адреса 0");
            assert_eq!(f(key).note(21.0), Some(HOST_NOTE), "{key}");
            assert_eq!(f(key).note(4.0), None, "{key}");
        }
        assert!(HOST_NOTE.0.starts_with("Not in the JK app's list: the BMS sets it"));
        assert!(HOST_NOTE.1.starts_with("Немає у списку застосунку JK"));
        assert_eq!(f("can_protocol").note(21.0), None);
    }

    #[test]
    fn can_protocol_names() {
        assert_eq!(text("can_protocol", 0.0, false), "0 — JK BMS CAN Protocol (250K) V2.0");
        assert_eq!(text("can_protocol", 4.0, true), "4 — Victron_CANbus_BMS_protocol_20170717");
        assert_eq!(text("can_protocol", 20.0, false), "20 — empty slot");
        assert_eq!(text("can_protocol", 21.0, false), "21 — unknown");
    }

    #[test]
    fn alarm_source_names() {
        for key in ["buzzer_source", "dry1_source", "dry2_source"] {
            assert_eq!(text(key, 9.0, false), "9 — MOSFET over-temperature", "{key}");
            assert_eq!(text(key, 8.0, true), "8 — Перегрів батареї", "{key}");
            assert_eq!(text(key, 0.0, true), "0 — Вимкнено", "{key}");
            assert_eq!(text(key, 15.0, false), "15 — unknown", "{key}");
        }
    }

    #[test]
    fn stage_balance_port_and_plug_names() {
        assert_eq!(text("charge_stage", 2.0, false), "2 — Float");
        assert_eq!(text("charge_stage", 1.0, true), "1 — Насичення");
        assert_eq!(text("charge_stage", 3.0, false), "3 — unknown");
        assert_eq!(text("balance_state", 1.0, false), "1 — Discharging the highest cell");
        assert_eq!(text("balance_state", 2.0, true), "2 — Заряджає найнижчу комірку");
        assert_eq!(text("balance_state", 3.0, false), "3 — On");
        assert_eq!(text("balance_state", 4.0, false), "4 — unknown");
        assert_eq!(text("port_switch", 0.0, false), "0 — CAN");
        assert_eq!(text("port_switch", 1.0, true), "1 — RS485");
        for key in ["special_charger_on", "charger_plugged"] {
            assert_eq!(text(key, 1.0, false), "1 — Plugged in", "{key}");
            assert_eq!(text(key, 0.0, true), "0 — Не під'єднано", "{key}");
            assert_eq!(text(key, 2.0, false), "2 — unknown", "{key}");
        }
    }

    /// Every write that takes only 0 or 1, and the 0/1 status bytes: On / Off; a value no
    /// switch has: "N — unknown", never On.
    #[test]
    fn switch_words() {
        for key in [
            "charge_mos_enable", "discharge_mos_enable", "balancer_enable", "heating",
            "charging_float_mode", "kers", "precharge_on", "charge_mos_on", "discharge_mos_on",
            "heating_on", "relay", "acc", "current_limiter", "lcd_alarm", "dry1_alarm",
        ] {
            assert_eq!(f(key).words(), Some(Words::Switch), "{key}");
            assert_eq!(text(key, 1.0, false), "On", "{key}");
            assert_eq!(text(key, 0.0, false), "Off", "{key}");
            assert_eq!(text(key, 1.0, true), "Увімкнено", "{key}");
            assert_eq!(text(key, 0.0, true), "Вимкнено", "{key}");
            assert_eq!(text(key, 2.0, false), "2 — unknown", "{key}");
            assert_eq!(f(key).word(1.0, false).unwrap(), "On", "{key}");
        }
        // Plain numbers, and bits nobody has named.
        for key in ["cell_count", "startup_flag", "mcu_id", "pack_balance_bit3", "user_alarms_1"] {
            assert_eq!((f(key).words(), f(key).text(1.0, false)), (None, None), "{key}");
        }
    }

    /// A label phrased as a negative, its register's meaning not confirmed: kept, Yes / No.
    #[test]
    fn negative_labels_read_yes_no() {
        for key in ["disable_temp_sensors", "disable_mos_temp", "disable_current_limiter"] {
            assert_eq!(f(key).words(), Some(Words::YesNo), "{key}");
            assert_eq!(text(key, 1.0, false), "Yes", "{key}");
            assert_eq!(text(key, 0.0, true), "Ні", "{key}");
            assert_eq!(text(key, 2.0, true), "2 — невідомо", "{key}");
        }
    }

    #[test]
    fn bitmasks_by_name_or_number() {
        assert_eq!(text("alarms", 0.0, false), "none");
        assert_eq!(text("alarms", 0.0, true), "немає");
        let two = (1u32 << 4 | 1 << 5) as f64;
        assert_eq!(text("alarms", two, false), "Fully charged, Battery over-voltage");
        assert_eq!(text("alarms", (1u32 << 31) as f64, true), "Біт тривоги 31 (не описаний)");
        let two = (1 << 9 | 1 << 13) as f64;
        assert_eq!(text("user_alarms_2", two, false), "bit 9, Heater failure");
        assert_eq!(
            text("temperature_sensors", 255.0, false),
            "MOS, battery 1, battery 2, battery 3, battery 4, battery 5, bit 6, bit 7"
        );
        assert_eq!(text("temperature_sensors", 3.0, true), "MOS, батарея 1");
        assert_eq!(text("cell_mask", 0xFFFF as f64, false), "1–16");
        assert_eq!(text("cell_mask", 0b1011 as f64, false), "1, 2, 4");
        assert_eq!(text("lead_resistance_alarms", 0b100 as f64, true), "3");
        assert_eq!(text("lead_resistance_alarms", 0.0, true), "немає");
        assert_eq!(text("uart1_protocols", 0xE6FB as f64, false), "0, 1, 3–7, 9, 10, 13–15");
    }

    fn nums(c: &[(u32, bool)]) -> Vec<u32> {
        c.iter().map(|c| c.0).collect()
    }

    /// The list offered is what this BMS enables for the port (the bitmaps of the V19.30
    /// vector), the value read always in it.
    #[test]
    fn allowed_protocols_from_the_bitmaps() {
        let i = info();
        let at = |key: &str| f(key).choices(&i, match f(key).read(&i) {
            Value::Num(n) => n,
            v => panic!("{key}: {v:?}"),
        });
        // 0x14B4 = FB E6: 0, 1, 3–7, 9, 10, 13–15; protocol 1 in use.
        let uart1 = at("uart1_protocol");
        assert_eq!(nums(&uart1), [0, 1, 3, 4, 5, 6, 7, 9, 10, 13, 14, 15]);
        assert!(uart1.iter().all(|c| c.1));
        // 0x14C4 = FF 0F: 0–11.
        assert_eq!(at("can_protocol"), (0..12).map(|n| (n, true)).collect::<Vec<_>>());
        // 0x1509 = 03 A4: 0, 1, 10, 13, 15; protocol 15 in use.
        assert_eq!(nums(&at("uart3_protocol")), [0, 1, 10, 13, 15]);
        // 0x14D5 all zero, protocol 21 in use: the value read, not offered, and nothing else.
        assert_eq!(at("uart2_protocol"), [(21, false)]);
        // No known bitmap: the app's list without its empty slots (0–16), never 21; the value
        // read is in it.
        let uart4 = at("uart4_protocol");
        assert_eq!(uart4, (0..17).map(|n| (n, true)).collect::<Vec<_>>());
        // An empty slot is offered only as the value read, even where a bitmap enables it.
        assert_eq!(f("uart4_protocol").choices(&i, 18.0).last(), Some(&(18, false)));
        let mut all = i; // CAN 0–20 enabled
        all[byte(Block::Info, 0x14C4)..][..4].copy_from_slice(&0x1F_FFFFu32.to_le_bytes());
        let can = f("can_protocol").choices(&all, 0.0);
        assert_eq!(can, (0..14).map(|n| (n, true)).collect::<Vec<_>>());
        assert_eq!(f("can_protocol").choices(&all, 15.0).last(), Some(&(15, false)));
        // Another bitmap, another list; a value read outside it stays, in order.
        let mut j = i;
        j[byte(Block::Info, 0x14B4)..][..4].copy_from_slice(&0b1_0000u32.to_le_bytes());
        assert_eq!(f("uart1_protocol").choices(&j, 1.0), [(1, false), (4, true)]);
        assert_eq!(f("uart1_protocol").choices(&j, 4.0), [(4, true)]);
        assert_eq!(f("uart4_protocol").choices(&j, 21.0).last(), Some(&(21, false)));
    }

    /// A value the list does not offer warns (I1 of the Task 11 review): the tick, the send
    /// gate and the CLI's `--confirm` all see it. A typed field never gets it.
    #[test]
    fn unoffered_value_warns() {
        let (i, s) = (info(), *include_bytes!("../tests/vectors/v19.30-settings.bin"));
        let warns = |key: &str, n: f64, i: &[u8; 300]| {
            f(key).warnings(&Value::Num(n), &s.into(), &(*i).into())
        };
        let not = |n| Warning::NotOffered { value: n };
        assert!(warns("uart1_protocol", 2.0, &i).contains(&not(2)), "0x14B4 lacks 2");
        assert!(!warns("uart1_protocol", 4.0, &i).contains(&not(4)));
        // UART2 at 21: the only value, and not one this BMS offers.
        assert!(warns("uart2_protocol", 21.0, &i).contains(&not(21)));
        // No bitmap: the app's list; 21 only the BMS sets, 17–20 are empty slots.
        assert!(!warns("uart4_protocol", 16.0, &i).contains(&not(16)));
        assert!(warns("uart4_protocol", 20.0, &i).contains(&not(20)));
        assert!(warns("uart4_protocol", 21.0, &i).contains(&not(21)));
        assert!(warns("buzzer_source", 15.0, &i).contains(&not(15)));
        // Another info frame, another list: 4 is no longer offered.
        let mut j = i;
        j[byte(Block::Info, 0x14B4)..][..4].copy_from_slice(&0b11u32.to_le_bytes());
        assert!(warns("uart1_protocol", 4.0, &j).contains(&not(4)));
        // A switch, a typed number: never.
        let any = |w: Vec<Warning>| w.iter().any(|w| matches!(w, Warning::NotOffered { .. }));
        assert!(!any(warns("heating", 1.0, &i)) && !any(warns("cell_count", 16.0, &i)));
    }

    #[test]
    fn switch_and_list_choices() {
        let i = info();
        for key in ["heating", "charge_mos_enable", "disable_temp_sensors", "port_switch"] {
            assert_eq!(f(key).choices(&i, 1.0), [(0, true), (1, true)], "{key}");
        }
        assert_eq!(nums(&f("buzzer_source").choices(&i, 9.0)), (0..15).collect::<Vec<_>>());
        // Typed, not chosen: plain numbers, texts, and what is only read.
        for key in ["cell_count", "device_name", "charge_stage", "alarms"] {
            assert!(f(key).choices(&i, 1.0).is_empty(), "{key}");
        }
    }

    /// The lists: every name in both languages, no value twice; a bitmap a protocol field
    /// reads is a read-only info field.
    #[test]
    fn every_list_is_whole() {
        for x in FIELDS {
            let names = match x.words() {
                Some(Words::Names { names, hidden, enabled }) => {
                    for h in hidden {
                        assert!(names.iter().all(|n| n.0 != h.0), "{}: {} twice", x.key, h.0);
                    }
                    if let Some(k) = enabled {
                        let b = f(k);
                        assert!(b.block == Block::Info && b.write.is_none(), "{k}");
                        assert_eq!(b.kind, Kind::U32, "{k}");
                    }
                    names
                }
                Some(Words::Bits(names)) => names,
                _ => continue,
            };
            for (n, a) in names.iter().enumerate() {
                assert!(!a.1.is_empty() && !a.2.is_empty(), "{}: {}", x.key, a.0);
                assert!(names[..n].iter().all(|b| b.0 != a.0), "{}: {} twice", x.key, a.0);
            }
        }
    }
}
