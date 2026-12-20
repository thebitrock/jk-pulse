//! The field table: every value of frames 0x01 / 0x02 / 0x03 with its place, type, scale and
//! unit, and the reading of a frame through it.
//!
//! Sources: `register-map.md` 2–4 and `bluetooth-jk02.md` 4.2 (jkbms docs); from the JK app
//! 6.3.01, the 0x1114 switch bits the docs lack, the 0x1121 bits, and the rows marked
//! "app only" (its status tab and About screen). Groups and their order are the app's settings
//! sections.

use Kind::*;

/// A frame type and the data block it carries; the value is the frame type (byte 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Settings = 1,
    Telemetry = 2,
    Info = 3,
}

impl Block {
    /// The Modbus address of the block's first byte.
    pub fn base(self) -> u16 {
        match self {
            Block::Settings => 0x1000,
            Block::Telemetry => 0x1200,
            Block::Info => 0x1400,
        }
    }
}

/// The frame byte of a Modbus address (`bluetooth-jk02.md` 4.2).
pub fn byte(block: Block, addr: u16) -> usize {
    6 + (addr - block.base()) as usize
}

/// How a field is stored, little-endian. A register-map U8+U8 pair is two `U8` fields: its
/// "high byte" is the lower address, the first byte in the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
    /// ASCII, this many bytes, ends at the first zero.
    Text(u8),
    /// One bit of the little-endian word of `of` bytes at the field's address.
    Bit { bit: u8, of: u8 },
}

impl Kind {
    /// Bytes the field takes in the frame.
    fn width(self) -> usize {
        match self {
            U8 | I8 => 1,
            U16 | I16 => 2,
            U32 | I32 | F32 => 4,
            Text(n) => n as usize,
            Bit { of, .. } => of as usize,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Text(String),
}

#[derive(Debug)]
pub struct Field {
    pub key: &'static str,
    pub block: Block,
    pub addr: u16,
    pub kind: Kind,
    /// Shown value = raw × scale.
    pub scale: f64,
    pub unit: &'static str,
    /// (English, Ukrainian).
    pub label: (&'static str, &'static str),
    pub group: &'static str,
    /// A passcode: masked unless the user asks to see it.
    pub secret: bool,
}

impl Field {
    fn bytes<'a>(&self, f: &'a [u8; 300]) -> &'a [u8] {
        let i = byte(self.block, self.addr);
        &f[i..i + self.kind.width()]
    }

    /// The number as stored, before the scale. Not for `Text`.
    fn raw(&self, f: &[u8; 300]) -> f64 {
        let le = self.bytes(f).iter().rev().fold(0u32, |w, &b| w << 8 | b as u32);
        match self.kind {
            U8 | U16 | U32 => le as f64,
            I8 => le as u8 as i8 as f64,
            I16 => le as u16 as i16 as f64,
            I32 => le as i32 as f64,
            F32 => f32::from_bits(le) as f64,
            Bit { bit, .. } => (le >> bit & 1) as f64,
            Text(_) => unreachable!("{} is text", self.key),
        }
    }

    /// The field's value in a frame of its block.
    pub fn read(&self, f: &[u8; 300]) -> Value {
        if let Text(_) = self.kind {
            let b = self.bytes(f);
            let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
            return Value::Text(String::from_utf8_lossy(&b[..end]).into_owned());
        }
        let raw = self.raw(f);
        // Divide by the whole divisor: 214 * 0.1 = 21.400000000000002, 214 / 10 = 21.4, the
        // same number "21.4" parses to.
        let n = if self.scale < 1.0 { raw / (1.0 / self.scale).round() } else { raw * self.scale };
        Value::Num(n)
    }

    /// The value with its unit; "NA" for an absent temperature sensor (raw ≤ −2000); a secret
    /// field masked unless `reveal`.
    pub fn show(&self, f: &[u8; 300], reveal: bool) -> String {
        if self.secret && !reveal {
            return "••••••".into();
        }
        let n = match self.read(f) {
            Value::Text(s) => return s,
            Value::Num(n) => n,
        };
        if self.unit == "°C" && self.raw(f) <= -2000.0 {
            return "NA".into();
        }
        let d = match self.kind {
            F32 => 5,
            _ if self.scale < 1.0 => (1.0 / self.scale).log10().round() as usize,
            _ => 0,
        };
        match self.unit {
            "" => format!("{n:.d$}"),
            u => format!("{n:.d$} {u}"),
        }
    }
}

pub fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

/// Whether the BMS's command map (device info 0x1490–0x14AF) lists JK02 command `code`. The map
/// is what the app shows, not what the firmware accepts.
pub fn listed(info: &[u8; 300], code: u8) -> bool {
    info[byte(Block::Info, 0x1490) + code as usize / 8] >> (code % 8) & 1 == 1
}

/// Frame 0x03 byte 298: 2 = the 32-cell layout; 0 = the model decides; others unsupported.
pub fn protocol_byte(info: &[u8; 300]) -> u8 {
    info[298]
}

const CELLS: &str = "Cells";
const STATUS: &str = "Status";
const BASIC: &str = "Basic";
const BALANCER: &str = "Active Balancer";
const VOLTAGE: &str = "Voltage";
const CURRENT: &str = "Current";
const TEMPERATURE: &str = "Temperature";
const SHORT_CIRCUIT: &str = "Short Circuit";
const HEATING: &str = "Heating";
const ALARM: &str = "Alarm and Emergency";
const SLEEP: &str = "Smart Sleep";
const DATA: &str = "Data and Communication";
const CHARGE: &str = "Charge Control";
const FACTORY: &str = "Factory";
const WIRES: &str = "Wire Resistance";
const DEVICE: &str = "Device";

/// The groups in the order `FIELDS` lists them: readouts, the app's settings sections, device.
pub static GROUPS: &[&str] = &[
    CELLS, STATUS, BASIC, BALANCER, VOLTAGE, CURRENT, TEMPERATURE, SHORT_CIRCUIT, HEATING, ALARM,
    SLEEP, DATA, CHARGE, FACTORY, WIRES, DEVICE,
];

const SET: Field = Field {
    key: "",
    block: Block::Settings,
    addr: 0x1000,
    kind: U32,
    scale: 1.0,
    unit: "",
    label: ("", ""),
    group: "",
    secret: false,
};
const TEL: Field = Field { block: Block::Telemetry, addr: 0x1200, ..SET };
const INF: Field = Field { block: Block::Info, addr: 0x1400, ..SET };

#[rustfmt::skip]
const fn cell(key: &'static str, addr: u16) -> Field {
    Field {
        key, addr, kind: U16, scale: 0.001, unit: "V",
        label: ("Cell voltage", "Напруга комірки"), group: CELLS, ..TEL
    }
}

#[rustfmt::skip]
const fn lead(key: &'static str, addr: u16) -> Field {
    Field {
        key, addr, kind: U16, unit: "mΩ",
        label: ("Balance lead resistance", "Опір балансувального дроту"), group: CELLS, ..TEL
    }
}

#[rustfmt::skip]
const fn wire(key: &'static str, addr: u16) -> Field {
    Field {
        key, addr, kind: U32, scale: 0.001, unit: "mΩ",
        label: ("Connection wire resistance", "Опір з'єднувального дроту"), group: WIRES, ..SET
    }
}

#[rustfmt::skip]
pub static FIELDS: &[Field] = &[
    // Telemetry (frame 0x02)
    cell("cell_01", 0x1200), cell("cell_02", 0x1202), cell("cell_03", 0x1204),
    cell("cell_04", 0x1206), cell("cell_05", 0x1208), cell("cell_06", 0x120A),
    cell("cell_07", 0x120C), cell("cell_08", 0x120E), cell("cell_09", 0x1210),
    cell("cell_10", 0x1212), cell("cell_11", 0x1214), cell("cell_12", 0x1216),
    cell("cell_13", 0x1218), cell("cell_14", 0x121A), cell("cell_15", 0x121C),
    cell("cell_16", 0x121E), cell("cell_17", 0x1220), cell("cell_18", 0x1222),
    cell("cell_19", 0x1224), cell("cell_20", 0x1226), cell("cell_21", 0x1228),
    cell("cell_22", 0x122A), cell("cell_23", 0x122C), cell("cell_24", 0x122E),
    cell("cell_25", 0x1230), cell("cell_26", 0x1232), cell("cell_27", 0x1234),
    cell("cell_28", 0x1236), cell("cell_29", 0x1238), cell("cell_30", 0x123A),
    cell("cell_31", 0x123C), cell("cell_32", 0x123E),
    Field { key: "cell_mask", addr: 0x1240, kind: U32,
        label: ("Cells present (bitmask)", "Наявні комірки (бітова маска)"), group: CELLS, ..TEL },
    Field { key: "cell_average", addr: 0x1244, kind: U16, scale: 0.001, unit: "V",
        label: ("Average cell voltage", "Середня напруга комірки"), group: CELLS, ..TEL },
    Field { key: "cell_delta", addr: 0x1246, kind: U16, scale: 0.001, unit: "V",
        label: ("Cell voltage difference", "Різниця напруг комірок"), group: CELLS, ..TEL },
    Field { key: "cell_max_index", addr: 0x1248, kind: U8,
        label: ("Highest cell (index from 0)", "Найвища комірка (індекс від 0)"),
        group: CELLS, ..TEL },
    Field { key: "cell_min_index", addr: 0x1249, kind: U8,
        label: ("Lowest cell (index from 0)", "Найнижча комірка (індекс від 0)"),
        group: CELLS, ..TEL },
    lead("lead_resistance_01", 0x124A), lead("lead_resistance_02", 0x124C),
    lead("lead_resistance_03", 0x124E), lead("lead_resistance_04", 0x1250),
    lead("lead_resistance_05", 0x1252), lead("lead_resistance_06", 0x1254),
    lead("lead_resistance_07", 0x1256), lead("lead_resistance_08", 0x1258),
    lead("lead_resistance_09", 0x125A), lead("lead_resistance_10", 0x125C),
    lead("lead_resistance_11", 0x125E), lead("lead_resistance_12", 0x1260),
    lead("lead_resistance_13", 0x1262), lead("lead_resistance_14", 0x1264),
    lead("lead_resistance_15", 0x1266), lead("lead_resistance_16", 0x1268),
    lead("lead_resistance_17", 0x126A), lead("lead_resistance_18", 0x126C),
    lead("lead_resistance_19", 0x126E), lead("lead_resistance_20", 0x1270),
    lead("lead_resistance_21", 0x1272), lead("lead_resistance_22", 0x1274),
    lead("lead_resistance_23", 0x1276), lead("lead_resistance_24", 0x1278),
    lead("lead_resistance_25", 0x127A), lead("lead_resistance_26", 0x127C),
    lead("lead_resistance_27", 0x127E), lead("lead_resistance_28", 0x1280),
    lead("lead_resistance_29", 0x1282), lead("lead_resistance_30", 0x1284),
    lead("lead_resistance_31", 0x1286), lead("lead_resistance_32", 0x1288),
    Field { key: "lead_resistance_alarms", addr: 0x128C, kind: U32,
        label: ("Balance lead resistance alarms (bitmask)",
            "Тривоги опору балансувальних дротів (бітова маска)"), group: CELLS, ..TEL },
    Field { key: "balance_state", addr: 0x12A6, kind: U8,
        label: ("Balancing (0 off, 1 charging cells, 2 discharging cells)",
            "Балансування (0 вимк., 1 заряд комірок, 2 розряд комірок)"), group: CELLS, ..TEL },
    Field { key: "balance_current", addr: 0x12A4, kind: I16, scale: 0.001, unit: "A",
        label: ("Balance current", "Струм балансування"), group: CELLS, ..TEL },

    Field { key: "pack_voltage", addr: 0x1290, kind: U32, scale: 0.001, unit: "V",
        label: ("Pack voltage", "Напруга батареї"), group: STATUS, ..TEL },
    Field { key: "pack_current", addr: 0x1298, kind: I32, scale: 0.001, unit: "A",
        label: ("Pack current (+ charge, − discharge)", "Струм батареї (+ заряд, − розряд)"),
        group: STATUS, ..TEL },
    Field { key: "pack_power", addr: 0x1294, kind: U32, scale: 0.001, unit: "W",
        label: ("Pack power", "Потужність батареї"), group: STATUS, ..TEL },
    Field { key: "soc", addr: 0x12A7, kind: U8, unit: "%",
        label: ("State of charge", "Рівень заряду"), group: STATUS, ..TEL },
    Field { key: "remaining_capacity", addr: 0x12A8, kind: I32, scale: 0.001, unit: "Ah",
        label: ("Remaining capacity", "Залишкова ємність"), group: STATUS, ..TEL },
    Field { key: "full_charge_capacity", addr: 0x12AC, kind: U32, scale: 0.001, unit: "Ah",
        label: ("Full charge capacity", "Ємність повного заряду"), group: STATUS, ..TEL },
    Field { key: "cycle_count", addr: 0x12B0, kind: U32,
        label: ("Cycle count", "Кількість циклів"), group: STATUS, ..TEL },
    Field { key: "total_cycle_capacity", addr: 0x12B4, kind: U32, scale: 0.001, unit: "Ah",
        label: ("Total charged capacity", "Загальна заряджена ємність"), group: STATUS, ..TEL },
    Field { key: "soh", addr: 0x12B8, kind: U8, unit: "%",
        label: ("State of health", "Стан батареї (SOH)"), group: STATUS, ..TEL },
    Field { key: "precharge_on", addr: 0x12B9, kind: U8,
        label: ("Pre-charge active", "Передзаряд активний"), group: STATUS, ..TEL },
    Field { key: "charge_mos_on", addr: 0x12C0, kind: U8,
        label: ("Charge MOS on", "MOS заряду увімкнено"), group: STATUS, ..TEL },
    Field { key: "discharge_mos_on", addr: 0x12C1, kind: U8,
        label: ("Discharge MOS on", "MOS розряду увімкнено"), group: STATUS, ..TEL },
    Field { key: "mos_temperature", addr: 0x128A, kind: I16, scale: 0.1, unit: "°C",
        label: ("MOS temperature", "Температура MOS"), group: STATUS, ..TEL },
    Field { key: "temperature_1", addr: 0x129C, kind: I16, scale: 0.1, unit: "°C",
        label: ("Battery temperature 1", "Температура батареї 1"), group: STATUS, ..TEL },
    Field { key: "temperature_2", addr: 0x129E, kind: I16, scale: 0.1, unit: "°C",
        label: ("Battery temperature 2", "Температура батареї 2"), group: STATUS, ..TEL },
    Field { key: "temperature_3", addr: 0x12F8, kind: I16, scale: 0.1, unit: "°C",
        label: ("Battery temperature 3", "Температура батареї 3"), group: STATUS, ..TEL },
    Field { key: "temperature_4", addr: 0x12FA, kind: I16, scale: 0.1, unit: "°C",
        label: ("Battery temperature 4", "Температура батареї 4"), group: STATUS, ..TEL },
    Field { key: "temperature_5", addr: 0x12FC, kind: I16, scale: 0.1, unit: "°C",
        label: ("Battery temperature 5", "Температура батареї 5"), group: STATUS, ..TEL },
    Field { key: "temperature_sensors", addr: 0x12D0, kind: U8,
        label: ("Temperature sensors present (bitmask)",
            "Наявні датчики температури (бітова маска)"), group: STATUS, ..TEL },
    Field { key: "heating_on", addr: 0x12D1, kind: U8,
        label: ("Heating on", "Підігрів увімкнено"), group: STATUS, ..TEL },
    Field { key: "heater_current", addr: 0x12E6, kind: I16, scale: 0.001, unit: "A",
        label: ("Heater current", "Струм підігріву"), group: STATUS, ..TEL },
    Field { key: "alarms", addr: 0x12A0, kind: U32,
        label: ("Alarms (bitmask)", "Тривоги (бітова маска)"), group: STATUS, ..TEL },
    Field { key: "user_alarms_1", addr: 0x12BA, kind: U16,
        label: ("User alarm word 1", "Слово тривог користувача 1"), group: STATUS, ..TEL },
    Field { key: "user_alarms_2", addr: 0x12C2, kind: U16,
        label: ("User alarm word 2", "Слово тривог користувача 2"), group: STATUS, ..TEL },
    Field { key: "discharge_ocp_release", addr: 0x12C4, kind: U16, unit: "s",
        label: ("Discharge over-current protection ends in",
            "Захист від струму розряду знімається через"), group: STATUS, ..TEL },
    Field { key: "discharge_scp_release", addr: 0x12C6, kind: U16, unit: "s",
        label: ("Discharge short-circuit protection ends in",
            "Захист від КЗ розряду знімається через"), group: STATUS, ..TEL },
    Field { key: "charge_ocp_release", addr: 0x12C8, kind: U16, unit: "s",
        label: ("Charge over-current protection ends in",
            "Захист від струму заряду знімається через"), group: STATUS, ..TEL },
    Field { key: "charge_scp_release", addr: 0x12CA, kind: U16, unit: "s",
        label: ("Charge short-circuit protection ends in",
            "Захист від КЗ заряду знімається через"), group: STATUS, ..TEL },
    Field { key: "uvp_release", addr: 0x12CC, kind: U16, unit: "s",
        label: ("Under-voltage protection ends in", "Захист від недонапруги знімається через"),
        group: STATUS, ..TEL },
    Field { key: "ovp_release", addr: 0x12CE, kind: U16, unit: "s",
        label: ("Over-voltage protection ends in", "Захист від перенапруги знімається через"),
        group: STATUS, ..TEL },
    Field { key: "emergency_time_left", addr: 0x12D4, kind: U16, unit: "s",
        label: ("Emergency start time left", "Залишок аварійного пуску"), group: STATUS, ..TEL },
    Field { key: "charge_stage", addr: 0x1312, kind: U8,
        label: ("Charge stage (0 bulk, 1 absorption, 2 float)",
            "Етап заряду (0 основний, 1 насичення, 2 підтримка)"), group: STATUS, ..TEL },
    Field { key: "charge_stage_time", addr: 0x1310, kind: U16, unit: "s",
        label: ("Time in the charge stage", "Час на етапі заряду"), group: STATUS, ..TEL },
    Field { key: "run_time", addr: 0x12BC, kind: U32, unit: "s",
        label: ("Run time since power-up", "Час роботи від увімкнення"), group: STATUS, ..TEL },
    Field { key: "sleep_time_left", addr: 0x1308, kind: U32, unit: "s",
        label: ("Time until sleep", "Час до сну"), group: STATUS, ..TEL },
    Field { key: "rtc", addr: 0x1300, kind: U32, unit: "s",
        label: ("Clock (seconds since 2020-01-01, local time)",
            "Годинник (секунди від 2020-01-01, місцевий час)"), group: STATUS, ..TEL },
    Field { key: "system_ticks", addr: 0x12F0, kind: U32, scale: 0.1, unit: "s",
        label: ("System tick counter", "Лічильник тактів системи"), group: STATUS, ..TEL },
    Field { key: "detailed_log_count", addr: 0x1304, kind: U32,
        label: ("Detailed log count", "Кількість записів детального журналу"),
        group: STATUS, ..TEL },
    Field { key: "pack_voltage_2", addr: 0x12E4, kind: U16, scale: 0.01, unit: "V",
        label: ("Pack voltage (low resolution)", "Напруга батареї (груба)"),
        group: STATUS, ..TEL },
    Field { key: "voltage_calibration_factor", addr: 0x12DC, kind: F32,
        label: ("Pack voltage calibration factor", "Коефіцієнт калібрування напруги"),
        group: STATUS, ..TEL },
    Field { key: "discharge_current_correction", addr: 0x12D6, kind: U16,
        label: ("Discharge current correction factor", "Коефіцієнт корекції струму розряду"),
        group: STATUS, ..TEL },
    Field { key: "charge_sensor_voltage", addr: 0x12D8, kind: U16, unit: "mV",
        label: ("Charge current sensor voltage", "Напруга датчика струму заряду"),
        group: STATUS, ..TEL },
    Field { key: "discharge_sensor_voltage", addr: 0x12DA, kind: U16, unit: "mV",
        label: ("Discharge current sensor voltage", "Напруга датчика струму розряду"),
        group: STATUS, ..TEL },
    // app only: the app's status tab; widths and scales from its reads (OneFragmentViewModel)
    Field { key: "charge_pwm", addr: 0x12E0, kind: U16,
        label: ("Charge PWM", "ШІМ заряду"), group: STATUS, ..TEL },
    Field { key: "discharge_pwm", addr: 0x12E2, kind: U16,
        label: ("Discharge PWM", "ШІМ розряду"), group: STATUS, ..TEL },
    Field { key: "relay", addr: 0x12E8, kind: U8,
        label: ("Relay", "Реле"), group: STATUS, ..TEL },
    Field { key: "acc", addr: 0x12E9, kind: U8,
        label: ("ACC", "ACC"), group: STATUS, ..TEL },
    Field { key: "special_charger_on", addr: 0x12EA, kind: U8,
        label: ("Special charger detected", "Спеціальне зарядне виявлено"),
        group: STATUS, ..TEL },
    Field { key: "startup_flag", addr: 0x12EB, kind: U8,
        label: ("Startup flag", "Ознака запуску"), group: STATUS, ..TEL },
    Field { key: "c_minus_voltage", addr: 0x12EC, kind: I8,
        label: ("C− voltage (raw)", "Напруга C− (сире значення)"), group: STATUS, ..TEL },
    Field { key: "mcu_id", addr: 0x12ED, kind: U8,
        label: ("MCU ID", "Ідентифікатор MCU"), group: STATUS, ..TEL },
    Field { key: "charger_plugged", addr: 0x12EF, kind: U8,
        label: ("Charger plugged in", "Зарядний пристрій під'єднано"), group: STATUS, ..TEL },
    Field { key: "pvd_trigger_time", addr: 0x12F4, kind: U32, scale: 0.1, unit: "s",
        label: ("PVD trigger time", "Час спрацювання PVD"), group: STATUS, ..TEL },
    Field { key: "charge_current_correction", addr: 0x12FE, kind: U16,
        label: ("Charge current correction factor", "Коефіцієнт корекції струму заряду"),
        group: STATUS, ..TEL },
    Field { key: "current_limiter", addr: 0x130C, kind: U8,
        label: ("Current limiter", "Обмежувач струму"), group: STATUS, ..TEL },
    Field { key: "lcd_alarm", addr: 0x1313, kind: Bit { bit: 0, of: 1 },
        label: ("Display buzzer alarm on", "Тривога зумера дисплея"), group: STATUS, ..TEL },
    Field { key: "dry1_alarm", addr: 0x1313, kind: Bit { bit: 1, of: 1 },
        label: ("Dry contact 1 alarm on", "Тривога сухого контакту 1"), group: STATUS, ..TEL },
    Field { key: "dry2_alarm", addr: 0x1313, kind: Bit { bit: 2, of: 1 },
        label: ("Dry contact 2 alarm on", "Тривога сухого контакту 2"), group: STATUS, ..TEL },
    // The app shows "PACK Balance" as these two bits side by side, bit 3 first.
    Field { key: "pack_balance_bit3", addr: 0x1313, kind: Bit { bit: 3, of: 1 },
        label: ("Pack balance state, bit 3", "Стан балансування батарей, біт 3"),
        group: STATUS, ..TEL },
    Field { key: "pack_balance_bit4", addr: 0x1313, kind: Bit { bit: 4, of: 1 },
        label: ("Pack balance state, bit 4", "Стан балансування батарей, біт 4"),
        group: STATUS, ..TEL },
    Field { key: "pack_balance_current", addr: 0x1314, kind: I8, scale: 0.1, unit: "A",
        label: ("Pack balance current", "Струм балансування між батареями"),
        group: STATUS, ..TEL },

    // Settings, in the app's sections (frame 0x01, and frame 0x03 from 0x1460 on)
    Field { key: "charge_mos_enable", addr: 0x1070,
        label: ("Charge MOS enable", "Дозвіл MOS заряду"), group: BASIC, ..SET },
    Field { key: "discharge_mos_enable", addr: 0x1074,
        label: ("Discharge MOS enable (0 cuts the load)",
            "Дозвіл MOS розряду (0 вимикає навантаження)"), group: BASIC, ..SET },
    Field { key: "disable_current_limiter", addr: 0x1114, kind: Bit { bit: 7, of: 2 },
        label: ("Parallel current limiter disabled", "Паралельний обмежувач струму вимкнено"),
        group: BASIC, ..SET },
    Field { key: "gps_heartbeat", addr: 0x1114, kind: Bit { bit: 2, of: 2 },
        label: ("GPS heartbeat check", "Перевірка зв'язку з GPS"), group: BASIC, ..SET },
    Field { key: "gps_lock_charge", addr: 0x1114, kind: Bit { bit: 14, of: 2 },
        label: ("GPS lock of charging", "Блокування заряду через GPS"), group: BASIC, ..SET },
    Field { key: "gps_lock_discharge", addr: 0x1114, kind: Bit { bit: 15, of: 2 },
        label: ("GPS lock of discharging", "Блокування розряду через GPS"),
        group: BASIC, ..SET },
    Field { key: "display_always_on", addr: 0x1114, kind: Bit { bit: 4, of: 2 },
        label: ("Display always on", "Дисплей завжди увімкнений"), group: BASIC, ..SET },
    Field { key: "port_switch", addr: 0x1114, kind: Bit { bit: 3, of: 2 },
        label: ("Shared port (0 CAN, 1 RS485)", "Спільний порт (0 CAN, 1 RS485)"),
        group: BASIC, ..SET },
    Field { key: "cell_count", addr: 0x106C,
        label: ("Cell count", "Кількість комірок"), group: BASIC, ..SET },
    Field { key: "nominal_capacity", addr: 0x107C, scale: 0.001, unit: "Ah",
        label: ("Nominal capacity", "Номінальна ємність"), group: BASIC, ..SET },

    Field { key: "balancer_enable", addr: 0x1078,
        label: ("Balancer enable", "Дозвіл балансира"), group: BALANCER, ..SET },
    Field { key: "balance_trigger_delta", addr: 0x1014, scale: 0.001, unit: "V",
        label: ("Balance trigger delta", "Різниця для запуску балансування"),
        group: BALANCER, ..SET },
    Field { key: "balance_start_voltage", addr: 0x1084, scale: 0.001, unit: "V",
        label: ("Balance start voltage", "Напруга початку балансування"),
        group: BALANCER, ..SET },
    Field { key: "max_balance_current", addr: 0x1048, scale: 0.001, unit: "A",
        label: ("Max balance current", "Найбільший струм балансування"),
        group: BALANCER, ..SET },

    Field { key: "cell_ovp", addr: 0x100C, scale: 0.001, unit: "V",
        label: ("Cell OVP (over-voltage protection)", "Захист комірки від перенапруги (OVP)"),
        group: VOLTAGE, ..SET },
    Field { key: "cell_rcv", addr: 0x1020, scale: 0.001, unit: "V",
        label: ("Cell RCV (charge voltage)", "Напруга заряду комірки (RCV)"),
        group: VOLTAGE, ..SET },
    Field { key: "soc_100_voltage", addr: 0x1018, scale: 0.001, unit: "V",
        label: ("SOC 100 % voltage", "Напруга SOC 100 %"), group: VOLTAGE, ..SET },
    Field { key: "cell_ovp_recovery", addr: 0x1010, scale: 0.001, unit: "V",
        label: ("Cell OVP recovery", "Відновлення після перенапруги комірки"),
        group: VOLTAGE, ..SET },
    Field { key: "cell_uvp_recovery", addr: 0x1008, scale: 0.001, unit: "V",
        label: ("Cell UVP recovery", "Відновлення після недонапруги комірки"),
        group: VOLTAGE, ..SET },
    Field { key: "soc_0_voltage", addr: 0x101C, scale: 0.001, unit: "V",
        label: ("SOC 0 % voltage", "Напруга SOC 0 %"), group: VOLTAGE, ..SET },
    Field { key: "cell_uvp", addr: 0x1004, scale: 0.001, unit: "V",
        label: ("Cell UVP (under-voltage protection)", "Захист комірки від недонапруги (UVP)"),
        group: VOLTAGE, ..SET },
    Field { key: "power_off_voltage", addr: 0x1028, scale: 0.001, unit: "V",
        label: ("Power-off voltage", "Напруга вимкнення"), group: VOLTAGE, ..SET },

    Field { key: "charge_ocp", addr: 0x102C, scale: 0.001, unit: "A",
        label: ("Charge over-current limit", "Межа струму заряду"), group: CURRENT, ..SET },
    Field { key: "charge_ocp_delay", addr: 0x1030, unit: "s",
        label: ("Charge over-current delay", "Затримка захисту від струму заряду"),
        group: CURRENT, ..SET },
    Field { key: "charge_ocp_recovery", addr: 0x1034, unit: "s",
        label: ("Charge over-current recovery time", "Час відновлення після струму заряду"),
        group: CURRENT, ..SET },
    Field { key: "discharge_ocp", addr: 0x1038, scale: 0.001, unit: "A",
        label: ("Discharge over-current limit", "Межа струму розряду"), group: CURRENT, ..SET },
    Field { key: "discharge_ocp_delay", addr: 0x103C, unit: "s",
        label: ("Discharge over-current delay", "Затримка захисту від струму розряду"),
        group: CURRENT, ..SET },
    Field { key: "discharge_ocp_recovery", addr: 0x1040, unit: "s",
        label: ("Discharge over-current recovery time", "Час відновлення після струму розряду"),
        group: CURRENT, ..SET },
    Field { key: "precharge_time", addr: 0x110C, unit: "s",
        label: ("Discharge pre-charge time", "Час передзаряду перед розрядом"),
        group: CURRENT, ..SET },
    Field { key: "discharge_ocp_2", addr: 0x1114, kind: Bit { bit: 12, of: 2 },
        label: ("Discharge over-current level 2", "Другий рівень захисту від струму розряду"),
        group: CURRENT, ..SET },
    Field { key: "discharge_ocp_3", addr: 0x1114, kind: Bit { bit: 13, of: 2 },
        label: ("Discharge over-current level 3", "Третій рівень захисту від струму розряду"),
        group: CURRENT, ..SET },

    Field { key: "disable_temp_sensors", addr: 0x1114, kind: Bit { bit: 1, of: 2 },
        label: ("Battery temperature sensors disabled", "Датчики температури батареї вимкнено"),
        group: TEMPERATURE, ..SET },
    Field { key: "disable_mos_temp", addr: 0x1121, kind: Bit { bit: 3, of: 1 },
        label: ("MOS temperature disabled", "Температуру MOS вимкнено"),
        group: TEMPERATURE, ..SET },
    Field { key: "charge_otp", addr: 0x104C, kind: I32, scale: 0.1, unit: "°C",
        label: ("Charge over-temperature", "Перегрів під час заряду"),
        group: TEMPERATURE, ..SET },
    Field { key: "charge_otp_recovery", addr: 0x1050, kind: I32, scale: 0.1, unit: "°C",
        label: ("Charge over-temperature recovery", "Відновлення після перегріву заряду"),
        group: TEMPERATURE, ..SET },
    Field { key: "charge_utp_recovery", addr: 0x1060, kind: I32, scale: 0.1, unit: "°C",
        label: ("Charge under-temperature recovery", "Відновлення після холоду заряду"),
        group: TEMPERATURE, ..SET },
    Field { key: "charge_utp", addr: 0x105C, kind: I32, scale: 0.1, unit: "°C",
        label: ("Charge under-temperature", "Занизька температура для заряду"),
        group: TEMPERATURE, ..SET },
    Field { key: "discharge_otp", addr: 0x1054, kind: I32, scale: 0.1, unit: "°C",
        label: ("Discharge over-temperature", "Перегрів під час розряду"),
        group: TEMPERATURE, ..SET },
    Field { key: "discharge_otp_recovery", addr: 0x1058, kind: I32, scale: 0.1, unit: "°C",
        label: ("Discharge over-temperature recovery", "Відновлення після перегріву розряду"),
        group: TEMPERATURE, ..SET },
    Field { key: "discharge_utp_recovery", addr: 0x1123, kind: I8, unit: "°C",
        label: ("Discharge under-temperature recovery", "Відновлення після холоду розряду"),
        group: TEMPERATURE, ..SET },
    Field { key: "discharge_utp", addr: 0x1122, kind: I8, unit: "°C",
        label: ("Discharge under-temperature", "Занизька температура для розряду"),
        group: TEMPERATURE, ..SET },
    Field { key: "mos_otp", addr: 0x1064, kind: I32, scale: 0.1, unit: "°C",
        label: ("MOS over-temperature", "Перегрів MOS"), group: TEMPERATURE, ..SET },
    Field { key: "mos_otp_recovery", addr: 0x1068, kind: I32, scale: 0.1, unit: "°C",
        label: ("MOS over-temperature recovery", "Відновлення після перегріву MOS"),
        group: TEMPERATURE, ..SET },

    Field { key: "scp_delay", addr: 0x1080, unit: "µs",
        label: ("Short-circuit detection delay", "Затримка виявлення КЗ"),
        group: SHORT_CIRCUIT, ..SET },
    Field { key: "scp_recovery", addr: 0x1044, unit: "s",
        label: ("Short-circuit recovery time", "Час відновлення після КЗ"),
        group: SHORT_CIRCUIT, ..SET },

    Field { key: "heating", addr: 0x1114, kind: Bit { bit: 0, of: 2 },
        label: ("Heating enabled", "Підігрів дозволено"), group: HEATING, ..SET },
    Field { key: "heating_stop", addr: 0x1117, kind: I8, unit: "°C",
        label: ("Heating stop temperature", "Температура вимкнення підігріву"),
        group: HEATING, ..SET },
    Field { key: "heating_start", addr: 0x1116, kind: I8, unit: "°C",
        label: ("Heating start temperature", "Температура увімкнення підігріву"),
        group: HEATING, ..SET },

    Field { key: "intermittent_alarm", addr: 0x1114, kind: Bit { bit: 11, of: 2 },
        label: ("Dry-contact alarm intermittent", "Переривчаста тривога сухого контакту"),
        group: ALARM, ..SET },
    Field { key: "buzzer_source", addr: 0x14E4, kind: U8,
        label: ("Display buzzer source", "Джерело зумера дисплея"), group: ALARM, ..INF },
    Field { key: "buzzer_trigger", addr: 0x14E8, kind: I32,
        label: ("Display buzzer trigger value", "Поріг увімкнення зумера"),
        group: ALARM, ..INF },
    Field { key: "buzzer_release", addr: 0x14EC, kind: I32,
        label: ("Display buzzer release value", "Поріг вимкнення зумера"),
        group: ALARM, ..INF },
    Field { key: "dry1_source", addr: 0x14E5, kind: U8,
        label: ("Dry contact 1 source", "Джерело сухого контакту 1"), group: ALARM, ..INF },
    Field { key: "dry1_trigger", addr: 0x14F0, kind: I32,
        label: ("Dry contact 1 trigger value", "Поріг увімкнення сухого контакту 1"),
        group: ALARM, ..INF },
    Field { key: "dry1_release", addr: 0x14F4, kind: I32,
        label: ("Dry contact 1 release value", "Поріг вимкнення сухого контакту 1"),
        group: ALARM, ..INF },
    Field { key: "dry2_source", addr: 0x14E6, kind: U8,
        label: ("Dry contact 2 source", "Джерело сухого контакту 2"), group: ALARM, ..INF },
    Field { key: "dry2_trigger", addr: 0x14F8, kind: I32,
        label: ("Dry contact 2 trigger value", "Поріг увімкнення сухого контакту 2"),
        group: ALARM, ..INF },
    Field { key: "dry2_release", addr: 0x14FC, kind: I32,
        label: ("Dry contact 2 release value", "Поріг вимкнення сухого контакту 2"),
        group: ALARM, ..INF },
    Field { key: "button_emergency", addr: 0x1114, kind: Bit { bit: 10, of: 2 },
        label: ("Emergency start by button", "Аварійний пуск кнопкою"), group: ALARM, ..SET },
    Field { key: "emergency_duration", addr: 0x1507, kind: U8, unit: "min",
        label: ("Emergency start duration", "Тривалість аварійного пуску"),
        group: ALARM, ..INF },

    Field { key: "smart_sleep", addr: 0x1114, kind: Bit { bit: 6, of: 2 },
        label: ("Smart sleep", "Розумний сон"), group: SLEEP, ..SET },
    Field { key: "smart_sleep_voltage", addr: 0x1000, scale: 0.001, unit: "V",
        label: ("Smart sleep voltage", "Напруга розумного сну"), group: SLEEP, ..SET },
    Field { key: "smart_sleep_delay", addr: 0x1118, kind: U8, unit: "h",
        label: ("Smart sleep delay", "Затримка розумного сну"), group: SLEEP, ..SET },

    Field { key: "device_address", addr: 0x1108,
        label: ("Pack address", "Адреса батареї"), group: DATA, ..SET },
    Field { key: "timed_logging", addr: 0x1114, kind: Bit { bit: 8, of: 2 },
        label: ("Timed data logging", "Запис даних за часом"), group: DATA, ..SET },
    Field { key: "logging_period", addr: 0x1500, kind: I32, unit: "s",
        label: ("Data logging period", "Період запису даних"), group: DATA, ..INF },
    Field { key: "device_name", addr: 0x1460, kind: Text(16),
        label: ("Device name (user data 1)", "Назва пристрою (дані користувача 1)"),
        group: DATA, ..INF },
    Field { key: "user_data", addr: 0x1480, kind: Text(16),
        label: ("User data (user data 2)", "Дані користувача 2"), group: DATA, ..INF },
    Field { key: "can_protocol", addr: 0x14B3, kind: U8,
        label: ("CAN protocol number", "Номер протоколу CAN"), group: DATA, ..INF },
    Field { key: "uart1_protocol", addr: 0x14B2, kind: U8,
        label: ("UART1 protocol number", "Номер протоколу UART1"), group: DATA, ..INF },
    Field { key: "uart2_protocol", addr: 0x14D4, kind: U8,
        label: ("UART2 protocol number", "Номер протоколу UART2"), group: DATA, ..INF },
    Field { key: "uart3_protocol", addr: 0x1508, kind: U8,
        label: ("UART3 protocol number", "Номер протоколу UART3"), group: DATA, ..INF },

    Field { key: "special_charger", addr: 0x1114, kind: Bit { bit: 5, of: 2 },
        label: ("Special charger detection", "Виявлення спеціального зарядного"),
        group: CHARGE, ..SET },
    Field { key: "charging_float_mode", addr: 0x1114, kind: Bit { bit: 9, of: 2 },
        label: ("Charging float mode (RCV, then RFV)", "Режим підтримки (RCV, потім RFV)"),
        group: CHARGE, ..SET },
    Field { key: "rcv_time", addr: 0x1504, kind: U8, scale: 0.1, unit: "h",
        label: ("RCV time", "Час на напрузі RCV"), group: CHARGE, ..INF },
    Field { key: "rfv_time", addr: 0x1505, kind: U8, scale: 0.1, unit: "h",
        label: ("RFV time", "Час на напрузі RFV"), group: CHARGE, ..INF },
    Field { key: "cell_rfv", addr: 0x1024, scale: 0.001, unit: "V",
        label: ("Cell RFV (float voltage)", "Напруга підтримки комірки (RFV)"),
        group: CHARGE, ..SET },
    Field { key: "rebulk_soc", addr: 0x1510, kind: U8, unit: "%",
        label: ("Re-bulk SOC drop", "Падіння SOC до нового заряду"), group: CHARGE, ..INF },

    Field { key: "kers", addr: 0x1121, kind: Bit { bit: 0, of: 1 },
        label: ("KERS", "KERS"), group: FACTORY, ..SET },
    Field { key: "cell_voltage_filter", addr: 0x1121, kind: Bit { bit: 1, of: 1 },
        label: ("Cell voltage filter", "Фільтр напруги комірок"), group: FACTORY, ..SET },
    Field { key: "charge_discharge_mutex", addr: 0x1121, kind: Bit { bit: 2, of: 1 },
        label: ("Charge and discharge exclude each other", "Заряд і розряд взаємовиключні"),
        group: FACTORY, ..SET },
    Field { key: "distributor_id", addr: 0x14B0, kind: U16,
        label: ("Distributor ID", "Ідентифікатор дистриб'ютора"), group: FACTORY, ..INF },
    Field { key: "undocumented_1110", addr: 0x1110,
        label: ("Not documented (0x1110)", "Не задокументовано (0x1110)"),
        group: FACTORY, ..SET },

    wire("wire_resistance_01", 0x1088), wire("wire_resistance_02", 0x108C),
    wire("wire_resistance_03", 0x1090), wire("wire_resistance_04", 0x1094),
    wire("wire_resistance_05", 0x1098), wire("wire_resistance_06", 0x109C),
    wire("wire_resistance_07", 0x10A0), wire("wire_resistance_08", 0x10A4),
    wire("wire_resistance_09", 0x10A8), wire("wire_resistance_10", 0x10AC),
    wire("wire_resistance_11", 0x10B0), wire("wire_resistance_12", 0x10B4),
    wire("wire_resistance_13", 0x10B8), wire("wire_resistance_14", 0x10BC),
    wire("wire_resistance_15", 0x10C0), wire("wire_resistance_16", 0x10C4),
    wire("wire_resistance_17", 0x10C8), wire("wire_resistance_18", 0x10CC),
    wire("wire_resistance_19", 0x10D0), wire("wire_resistance_20", 0x10D4),
    wire("wire_resistance_21", 0x10D8), wire("wire_resistance_22", 0x10DC),
    wire("wire_resistance_23", 0x10E0), wire("wire_resistance_24", 0x10E4),
    wire("wire_resistance_25", 0x10E8), wire("wire_resistance_26", 0x10EC),
    wire("wire_resistance_27", 0x10F0), wire("wire_resistance_28", 0x10F4),
    wire("wire_resistance_29", 0x10F8), wire("wire_resistance_30", 0x10FC),
    wire("wire_resistance_31", 0x1100), wire("wire_resistance_32", 0x1104),

    // Device info (frame 0x03)
    // The app reads 15 model characters and the maximum cell count from 0x140F.
    Field { key: "model", addr: 0x1400, kind: Text(15),
        label: ("Model", "Модель"), group: DEVICE, ..INF },
    Field { key: "max_cells", addr: 0x140F, kind: U8,
        label: ("Maximum cell count", "Найбільша кількість комірок"), group: DEVICE, ..INF },
    Field { key: "hardware_version", addr: 0x1410, kind: Text(8),
        label: ("Hardware version", "Версія апаратури"), group: DEVICE, ..INF },
    Field { key: "firmware_version", addr: 0x1418, kind: Text(8),
        label: ("Firmware version", "Версія прошивки"), group: DEVICE, ..INF },
    Field { key: "serial", addr: 0x1450, kind: Text(16),
        label: ("Serial number", "Серійний номер"), group: DEVICE, ..INF },
    Field { key: "manufacturing_date", addr: 0x1448, kind: Text(8),
        label: ("Manufacturing date (YYMMDD)", "Дата виготовлення (РРММДД)"),
        group: DEVICE, ..INF },
    Field { key: "total_run_time", addr: 0x1420, kind: U32, unit: "s",
        label: ("Total run time", "Загальний час роботи"), group: DEVICE, ..INF },
    Field { key: "power_on_count", addr: 0x1424, kind: U32,
        label: ("Power-on count", "Кількість увімкнень"), group: DEVICE, ..INF },
    Field { key: "can_library_version", addr: 0x1506, kind: U8,
        label: ("CAN protocol library version", "Версія бібліотеки протоколу CAN"),
        group: DEVICE, ..INF },
    // app only: the About screen
    Field { key: "hardware_option", addr: 0x14B8, kind: Text(12),
        label: ("Hardware option", "Апаратний варіант"), group: DEVICE, ..INF },
    Field { key: "mptl_version", addr: 0x14E7, kind: U8,
        label: ("MPTL version", "Версія MPTL"), group: DEVICE, ..INF },
    Field { key: "bt_name", addr: 0x1428, kind: Text(16),
        label: ("Bluetooth name", "Назва Bluetooth"), group: DEVICE, ..INF },
    Field { key: "bt_passcode", addr: 0x1438, kind: Text(16), secret: true,
        label: ("Bluetooth passcode", "Пароль Bluetooth"), group: DEVICE, ..INF },
    Field { key: "setup_passcode", addr: 0x1470, kind: Text(16), secret: true,
        label: ("Setup passcode", "Пароль налаштувань"), group: DEVICE, ..INF },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> [u8; 300] {
        *include_bytes!("../tests/vectors/v19.30-info.bin")
    }
    fn settings() -> [u8; 300] {
        *include_bytes!("../tests/vectors/v19.30-settings.bin")
    }
    fn telemetry() -> [u8; 300] {
        *include_bytes!("../tests/vectors/v19.30-telemetry.bin")
    }
    fn num(key: &str, f: &[u8; 300]) -> f64 {
        match field(key).unwrap_or_else(|| panic!("no field {key}")).read(f) {
            Value::Num(n) => n,
            v => panic!("{key}: {v:?}"),
        }
    }
    fn text(key: &str, f: &[u8; 300]) -> String {
        match field(key).unwrap_or_else(|| panic!("no field {key}")).read(f) {
            Value::Text(s) => s,
            v => panic!("{key}: {v:?}"),
        }
    }
    #[track_caller]
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn vectors_hold_only_dummies() {
        let i = info();
        assert_eq!(text("bt_passcode", &i), "1111");
        assert_eq!(text("serial", &i), "TESTSERIAL0");
    }

    #[test]
    fn telemetry_vector() {
        let t = telemetry();
        close(num("pack_voltage", &t), 53.229);
        close(num("pack_current", &t), 0.0);
        close(num("soc", &t), 98.0);
        let cells = [
            3326, 3326, 3326, 3326, 3326, 3326, 3326, 3328, 3328, 3326, 3326, 3328, 3326, 3328,
            3326, 3328,
        ];
        for (n, mv) in cells.iter().enumerate() {
            close(num(&format!("cell_{:02}", n + 1), &t), *mv as f64 / 1000.0);
        }
        close(num("cell_average", &t), 3.327);
        close(num("cell_delta", &t), 0.002);
        close(num("mos_temperature", &t), 21.4);
        close(num("temperature_1", &t), 20.0);
        close(num("alarms", &t), 0.0);
    }

    #[test]
    fn settings_vector() {
        let s = settings();
        close(num("balance_trigger_delta", &s), 0.010);
        close(num("cell_ovp", &s), 3.6);
        close(num("cell_rcv", &s), 3.45);
        close(num("cell_count", &s), 16.0);
        close(num("nominal_capacity", &s), 100.0);
        close(num("heating_start", &s), -10.0);
        close(num("heating_stop", &s), 0.0);
        close(num("charging_float_mode", &s), 1.0); // 0x1114 = 0x1200, bit 9
    }

    #[test]
    fn info_vector() {
        let i = info();
        assert_eq!(text("model", &i), "JK-PB2A16S20P");
        assert_eq!(text("hardware_version", &i), "19A");
        assert_eq!(text("firmware_version", &i), "19.30");
        assert_eq!(protocol_byte(&i), 2);
    }

    /// U8+U8 pairs: the register map's high byte is the lower address, the first frame byte.
    /// Bit fields: the word at `addr` read little-endian.
    #[test]
    fn byte_pairs_and_bits() {
        let t = telemetry();
        close(num("cell_max_index", &t), 7.0);
        close(num("cell_min_index", &t), 0.0);
        close(num("soh", &t), 100.0);
        close(num("precharge_on", &t), 0.0);
        close(num("temperature_sensors", &t), 255.0);
        close(num("heating_on", &t), 0.0);
        let s = settings();
        close(num("smart_sleep_delay", &s), 24.0);
        close(num("discharge_utp", &s), -20.0);
        close(num("discharge_utp_recovery", &s), -15.0);
        close(num("discharge_ocp_2", &s), 1.0); // 0x1114 bit 12
        close(num("heating", &s), 0.0); // 0x1114 bit 0
        close(num("kers", &s), 0.0); // 0x1121 bit 0
        let i = info();
        close(num("rcv_time", &i), 0.5); // 0x1504 = 0x0532
        close(num("rfv_time", &i), 5.0);
        close(num("can_library_version", &i), 1.0); // 0x1506 = 0x011E
        close(num("emergency_duration", &i), 30.0);
        close(num("uart1_protocol", &i), 1.0); // 0x14B2 = 0x0100
        close(num("can_protocol", &i), 0.0);
        close(num("buzzer_source", &i), 9.0); // 0x14E4 = 0x0908
        close(num("dry1_source", &i), 8.0);
        close(num("logging_period", &i), 3600.0);
    }

    #[test]
    fn command_map_of_v19_30() {
        let i = info();
        for c in [0x06, 0x13, 0x30, 0x37, 0x23, 0x9C, 0xA0, 0xA2, 0x6B, 0x6C] {
            assert!(listed(&i, c), "{c:#x}");
        }
        for c in [0x24, 0x26, 0x29, 0x2A, 0x6E, 0x6F, 0x65, 0x66, 0x9D, 0xB4, 0xC0] {
            assert!(!listed(&i, c), "{c:#x}");
        }
    }

    #[test]
    fn passcodes_masked_unless_revealed() {
        let (i, f) = (info(), field("bt_passcode").unwrap());
        assert_eq!(f.show(&i, false), "••••••");
        assert_eq!(f.show(&i, true), "1111");
        assert_eq!(field("setup_passcode").unwrap().show(&i, true), "222222");
    }

    #[test]
    fn show_units_decimals_and_na() {
        let mut t = telemetry();
        let s = settings();
        assert_eq!(field("cell_ovp").unwrap().show(&s, false), "3.600 V");
        assert_eq!(field("mos_temperature").unwrap().show(&t, false), "21.4 °C");
        assert_eq!(field("soc").unwrap().show(&t, false), "98 %");
        assert_eq!(field("cell_count").unwrap().show(&s, false), "16");
        let f = field("temperature_1").unwrap();
        let b = byte(f.block, f.addr);
        t[b..b + 2].copy_from_slice(&(-2000i16).to_le_bytes());
        assert_eq!(f.show(&t, false), "NA");
    }

    #[test]
    fn every_key_unique_and_in_frame() {
        let width = |k: Kind| k.width();
        assert!(!FIELDS.is_empty());
        let mut last_group = 0;
        for (n, f) in FIELDS.iter().enumerate() {
            assert!(!f.key.is_empty() && !f.label.0.is_empty() && !f.label.1.is_empty());
            assert!(FIELDS[..n].iter().all(|g| g.key != f.key), "duplicate {}", f.key);
            let g = GROUPS.iter().position(|g| *g == f.group);
            let g = g.unwrap_or_else(|| panic!("{}: unknown group {}", f.key, f.group));
            assert!(g >= last_group, "{} breaks the group order", f.key);
            last_group = g;
            let b = byte(f.block, f.addr);
            assert!(b >= 6 && b + width(f.kind) <= 298, "{} outside the body", f.key);
            if let Kind::Bit { bit, of } = f.kind {
                assert!(bit < of * 8, "{}", f.key);
                let same = |o: &Field| o.block == f.block && o.addr == f.addr && o.kind == f.kind;
                assert!(!FIELDS[..n].iter().any(same), "{} repeats a bit", f.key);
                continue;
            }
            for o in FIELDS.iter().filter(|o| o.block == f.block && o.key != f.key) {
                if matches!(o.kind, Kind::Bit { .. }) {
                    continue;
                }
                let (a, z) = (o.addr as usize, o.addr as usize + width(o.kind));
                let (fa, fz) = (f.addr as usize, f.addr as usize + width(f.kind));
                assert!(fz <= a || z <= fa, "{} overlaps {}", f.key, o.key);
            }
        }
    }

    #[test]
    fn model_and_max_cells() {
        let i = info();
        assert_eq!(text("model", &i), "JK-PB2A16S20P");
        close(num("max_cells", &i), 16.0);
    }

    /// The app's status-tab fields (widths from the app's reads), against the telemetry vector.
    #[test]
    fn app_status_fields() {
        let t = telemetry();
        for (key, v) in [
            ("charge_pwm", 0.0), ("discharge_pwm", 0.0), ("relay", 0.0), ("acc", 1.0),
            ("special_charger_on", 1.0), ("startup_flag", 1.0), ("c_minus_voltage", 0.0),
            ("mcu_id", 6.0), ("charger_plugged", 0.0), ("pvd_trigger_time", 0.0),
            ("charge_current_correction", 1.0), ("current_limiter", 0.0), ("lcd_alarm", 0.0),
            ("pack_balance_bit4", 0.0), ("pack_balance_current", 0.0),
        ] {
            assert!((num(key, &t) - v).abs() < 1e-9, "{key}");
        }
    }
}
