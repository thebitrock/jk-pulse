//! The field table: every value of frames 0x01 / 0x02 / 0x03 with its place, type, scale and
//! unit, and the reading of a frame through it.
//!
//! Sources: `register-map.md` 2–4 and `bluetooth-jk02.md` 4.2 (jkbms docs); from the JK app
//! 6.3.01, the 0x1114 switch bits the docs lack, the 0x1121 bits, and the rows marked
//! "app only" (its status tab and About screen). Groups and their order are the app's settings
//! sections.
//!
//! Writes: codes from `bluetooth-jk02.md` 6 and the app's code table (0x26, 0x29, 0x2A, 0x2C,
//! 0x3C–0x3F, 0xA4–0xA6, 0xA8, 0xB8); ranges from `register-map.md` where it gives them, else the
//! app's. A range or a rule only warns: the BMS is the judge (status 0).

use crate::frame::{Frame, Request, build};
use crate::values::{
    ALARMS, BALANCE_STATES, CAN, CAN_HIDDEN, CHARGE_STAGES, Name, PLUGGED, SENSORS, SERIAL,
    SERIAL_HIDDEN, SHARED_PORT, SOURCES, USER_ALARMS_2, Words,
};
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

/// How a write carries its value (spec 9.2). Byte 5 of the request is the value's length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enc {
    /// Length 4.
    U32,
    /// Length 4.
    I32,
    /// Length 1.
    Byte,
    /// Length 1.
    I8,
    /// Length 2.
    U16,
    /// Length 4, 0 or 1: one switch.
    Flag,
    /// Length = character count, ASCII from byte 6, at most 12 characters.
    Text,
    /// Length 6: a date as `YYMMDD` digits, ASCII from byte 6.
    Date,
    /// Code 0x23 as the app sends it: length 5, the u32 in bytes 6–9, the cell index in byte 10,
    /// then `WIRE_TAIL` (the doc's example has length 4 and zeros there).
    WireRes { cell: u8 },
}

const WIRE_TAIL: [u8; 8] = [0xED, 0x65, 0x45, 0xEF, 0xFA, 0x8A, 0x35, 0x66];

/// What the user does before a write (spec 6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guard {
    Normal,
    /// The consequence (English, Ukrainian), shown in red with an "I understand" box.
    Careful { why: (&'static str, &'static str) },
    /// The BMS's name typed to confirm; the consequence (English, Ukrainian) shown in red, as
    /// for Careful.
    Service { why: (&'static str, &'static str) },
}

/// How a field is written. Only the table holds one (its fields are read, not set):
///
/// ```compile_fail
/// use jkpulse::fields::{Enc, Guard, Write};
/// let _ = Write {
///     code: 0x01, enc: Enc::U32, guard: Guard::Normal, range: None, verified: false,
/// };
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub struct Write {
    pub code: u8,
    pub enc: Enc,
    pub guard: Guard,
    /// What the BMS accepts, in shown units: outside it the client warns.
    pub range: Option<(f64, f64)>,
    /// The encoding was exercised on a device: sent over Bluetooth and answered.
    pub verified: bool,
}

/// A place of a rule: the field's key and its short name (English, Ukrainian).
pub type Place = (&'static str, (&'static str, &'static str));

/// The orders the settings must keep, each from its lowest place to its highest: every write must
/// leave `a < b < …` true. The cell voltages' is `register-map.md` 2.1; the temperatures' are
/// each protection against its recovery (2.3, 2.6), under their rows' names. One source for the
/// warning (`Field::warnings`) and the line under a group's title (`rules`).
const RULES: [&[Place]; 6] = [
    &[
        ("power_off_voltage", ("power-off", "вимкнення")),
        ("cell_uvp", ("UVP", "UVP")),
        ("soc_0_voltage", ("SOC 0 %", "SOC 0 %")),
        ("cell_uvp_recovery", ("UVP recovery", "відновлення UVP")),
        ("cell_ovp_recovery", ("OVP recovery", "відновлення OVP")),
        ("soc_100_voltage", ("SOC 100 %", "SOC 100 %")),
        ("cell_rcv", ("RCV", "RCV")),
        ("cell_ovp", ("OVP", "OVP")),
    ],
    &[
        ("charge_utp", ("charge under-temperature", "занизька температура для заряду")),
        ("charge_utp_recovery",
            ("charge under-temperature recovery", "відновлення заряду після холоду")),
        ("charge_otp_recovery",
            ("charge over-temperature recovery", "відновлення заряду після перегріву")),
        ("charge_otp", ("charge over-temperature", "перегрів під час заряду")),
    ],
    &[
        ("discharge_otp_recovery",
            ("discharge over-temperature recovery", "відновлення розряду після перегріву")),
        ("discharge_otp", ("discharge over-temperature", "перегрів під час розряду")),
    ],
    &[
        ("discharge_utp", ("discharge under-temperature", "занизька температура для розряду")),
        ("discharge_utp_recovery",
            ("discharge under-temperature recovery", "відновлення розряду після холоду")),
    ],
    &[
        ("mos_otp_recovery",
            ("MOS over-temperature recovery", "відновлення після перегріву MOS")),
        ("mos_otp", ("MOS over-temperature", "перегрів MOS")),
    ],
    &[
        ("heating_start", ("heating start temperature", "температура увімкнення підігріву")),
        ("heating_stop", ("heating stop temperature", "температура вимкнення підігріву")),
    ],
];

/// The rules of a settings group (`RULES`) with the places this BMS sends; a rule with fewer
/// than two of them is left out.
pub fn rules(group: &str, settings: &Frame) -> Vec<Vec<Place>> {
    let here = |key| field(key).filter(|f| f.group == group && settings.reports(f)).is_some();
    let sent = RULES.iter().map(|r| r.iter().copied().filter(|x| here(x.0)).collect::<Vec<_>>());
    sent.filter(|r| r.len() > 1).collect()
}

/// Why a write or a command may be refused or do harm (`Field::warnings`,
/// `Command::warnings`). A value, not a text: the CLI
/// words it in English, the window in either language (`text`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Warning {
    /// Outside the range the BMS accepts (`lo` to `hi`, in shown units).
    OutOfRange { lo: f64, hi: f64, unit: &'static str },
    /// Breaks the rule `low < high` (names in English and Ukrainian), two places of an order
    /// (`RULES`) next to each other among the fields this BMS sends; `other` is the value on the
    /// other side.
    Chain {
        low: (&'static str, &'static str),
        high: (&'static str, &'static str),
        other: f64,
        unit: &'static str,
    },
    /// The write's code is not in this BMS's list of supported codes.
    NotListed { code: u8 },
    /// A cell count above the board's own maximum (`max_cells`).
    AboveMaxCells { max: u32 },
    /// A wire resistance slot past the cell count.
    WireSlotPastCells { cells: u32 },
    /// A value the field's list does not offer on this BMS (`Field::not_offered`): a protocol
    /// its info frame's bitmap does not allow for the port, or one only the BMS sets.
    NotOffered { value: u32 },
    /// A current calibration that sets the zero point (0 to `ZERO_MA`) while current flows
    /// (`flowing`), or while no fresh reading says that none does. No number: the tick belongs to
    /// the warning, and the reading changes all the time.
    ZeroPoint { flowing: bool },
}

/// Up to this many mA the current calibration sets the zero point (`register-map.md` 5, 0x1606:
/// "0 (or < 51) at zero current"); above it, the gain.
const ZERO_MA: f64 = 50.0;
/// More than this many A, in either direction, is a current that flows.
const FLOWS: f64 = 0.5;

/// A group name of the table (English) as the Ukrainian pages write it; the settings groups'
/// short names are the approved mock-up's. An unknown name stays as it is.
pub fn group_uk(g: &str) -> &str {
    match g {
        "Cells" => "Комірки",
        "Status" => "Стан",
        "Basic" => "Основні",
        "Active Balancer" => "Балансир",
        "Voltage" => "Напруга",
        "Current" => "Струм",
        "Temperature" => "Температура",
        "Short Circuit" => "Коротке замикання",
        "Heating" => "Нагрів",
        "Alarm and Emergency" => "Тривоги, аварійний пуск",
        "Smart Sleep" => "Сон",
        "Data and Communication" => "Зв'язок",
        "Charge Control" => "Заряд",
        "Factory" => "Заводські",
        "Wire Resistance" => "Опір дротів",
        "Device" => "Пристрій",
        _ => g,
    }
}

/// The groups of the Settings page in the app's order: those with fields outside the
/// telemetry, but the Device group (its own page: the passcodes).
pub fn settings_groups() -> impl Iterator<Item = &'static str> {
    let here = |g: &&str| FIELDS.iter().any(|f| f.group == *g && f.block != Block::Telemetry);
    GROUPS.iter().copied().filter(|&g| g != DEVICE).filter(here)
}

/// A unit as the Ukrainian page writes it.
pub fn unit_uk(unit: &str) -> &str {
    match unit {
        "V" => "В",
        "A" => "А",
        "Ah" => "А·год",
        "mV" => "мВ",
        "mA" => "мА",
        "mAh" => "мА·год",
        "mΩ" => "мОм",
        "µs" => "мкс",
        "s" => "с",
        "min" => "хв",
        "h" => "год",
        "W" => "Вт",
        u => u,
    }
}

impl Warning {
    /// The field whose numbers the warning has: the one with this range, or this place of a rule.
    /// `None`: whole numbers (a command's, the cell count's with the board's maximum). Fields with
    /// the same range and unit have the same decimals (a test holds it).
    fn field(&self) -> Option<&'static Field> {
        match *self {
            Warning::OutOfRange { lo, hi, unit } => FIELDS.iter().find(|f| {
                f.unit == unit && f.write.as_ref().is_some_and(|w| w.range == Some((lo, hi)))
            }),
            Warning::Chain { low, .. } => {
                field(RULES.iter().copied().flatten().find(|x| x.1 == low)?.0)
            }
            _ => None,
        }
    }

    /// The warning in words: Ukrainian when `uk`, else English. Its numbers have the field's
    /// decimals and the minus sign of our texts, `−`.
    pub fn text(&self, uk: bool) -> String {
        let f = self.field();
        let num = |n: f64| f.map_or(n.to_string(), |f| f.digits(n)).replace('-', "−");
        let shown = |n: f64, unit: &str| match if uk { unit_uk(unit) } else { unit } {
            "" => num(n),
            u => format!("{} {u}", num(n)),
        };
        match (*self, uk) {
            (Warning::OutOfRange { lo, hi, unit }, false) => {
                format!("Outside the range {} to {}", num(lo), shown(hi, unit))
            }
            (Warning::OutOfRange { lo, hi, unit }, true) => {
                format!("Поза межами {}…{}", num(lo), shown(hi, unit))
            }
            (Warning::Chain { low, high, other, unit }, false) => {
                let other = shown(other, unit);
                format!("Breaks the rule {} < {} (the other value is {other})", low.0, high.0)
            }
            (Warning::Chain { low, high, other, unit }, true) => {
                let other = shown(other, unit);
                format!("Порушує правило «{} < {}» (інше значення — {other})", low.1, high.1)
            }
            (Warning::NotListed { code }, false) => format!(
                "Code 0x{code:02X} is not listed by this BMS: it may answer \"not supported\""
            ),
            (Warning::NotListed { code }, true) => format!(
                "Команди з кодом 0x{code:02X} немає у списку цієї BMS: \
                 вона може відповісти «не підтримується»"
            ),
            (Warning::AboveMaxCells { max }, false) => {
                format!("More than this BMS supports: up to {max} cells")
            }
            (Warning::AboveMaxCells { max }, true) => {
                format!("Більше, ніж підтримує ця BMS: до {max} комірок")
            }
            (Warning::WireSlotPastCells { cells }, false) => format!(
                "This number is above the cell count ({cells}): such a write once coincided \
                 with both MOS switching off for a second"
            ),
            (Warning::WireSlotPastCells { cells }, true) => format!(
                "Номер більший за кількість комірок ({cells}): такий запис одного разу збігся з \
                 вимкненням обох MOS на секунду"
            ),
            (Warning::NotOffered { value }, false) => format!(
                "This BMS does not offer {value} here: it is not in the list of values its \
                 device info allows"
            ),
            (Warning::NotOffered { value }, true) => format!(
                "Ця BMS не пропонує тут {value}: цього значення немає в списку, який дозволяють \
                 її дані про пристрій"
            ),
            (Warning::ZeroPoint { flowing: true }, false) => format!(
                "0 to {ZERO_MA} mA sets the zero point, and current is flowing now: the current \
                 and the charge level would be wrong from then on"
            ),
            (Warning::ZeroPoint { flowing: true }, true) => format!(
                "Значення від 0 до {ZERO_MA} мА задає нульову точку, а струм зараз тече: відтоді \
                 струм і рівень заряду будуть хибними"
            ),
            (Warning::ZeroPoint { flowing: false }, false) => format!(
                "0 to {ZERO_MA} mA sets the zero point: right only with no current, and no fresh \
                 reading says that none flows"
            ),
            (Warning::ZeroPoint { flowing: false }, true) => format!(
                "Значення від 0 до {ZERO_MA} мА задає нульову точку: це правильно лише без струму, \
                 а свіжих даних про струм немає"
            ),
        }
    }
}

/// Text a write of `key` may carry: 1 to 12 printable ASCII characters. The error does not repeat
/// the text: it may be a new passcode.
fn text_ok(key: &str, s: &str) -> Result<(), String> {
    let printable = s.chars().all(|c| c.is_ascii_graphic() || c == ' ');
    if s.is_empty() || s.len() > 12 || !printable {
        return Err(format!("{key}: 1 to 12 printable ASCII characters are allowed"));
    }
    Ok(())
}

/// A date as the BMS takes it: exactly 6 digits, `YYMMDD`. Written once, so a typo stays.
fn date_ok(key: &str, s: &str) -> Result<(), String> {
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("{key}: the date is 6 digits, YYMMDD"));
    }
    Ok(())
}

/// A shown value in raw units, divided the way `Field::read` does it (exact for 0.1, 0.001).
fn to_raw(n: f64, scale: f64) -> f64 {
    if scale < 1.0 { n * (1.0 / scale).round() } else { n / scale }
}

/// Whether a raw value is a whole number (up to float noise): if not, sending it would round it.
fn whole(raw: f64) -> bool {
    (raw - raw.round()).abs() < 1e-6
}

fn with_unit(n: f64, unit: &str) -> String {
    match unit {
        "" => n.to_string(),
        u => format!("{n} {u}"),
    }
}

/// A number typed for `key`, whose value is in `unit` and goes in steps of `scale`: `,` or `.` as
/// the decimal point, `-` or the `−` our texts show, and after it, optionally, the unit as either
/// language writes it (any case, spaces allowed). Another unit is refused, never converted, and so
/// is a number between two steps (it would be rounded).
fn number(key: &str, s: &str, unit: &str, scale: f64) -> Result<f64, String> {
    // Strip on the lowercased copy: lowercasing may change a string's byte length.
    let t = s.trim().to_lowercase();
    let units = [unit, unit_uk(unit)];
    let bare = units.iter().find_map(|u| t.strip_suffix(&u.to_lowercase())).unwrap_or(&t);
    let n = match bare.trim().replace('−', "-").replace(',', ".").parse::<f64>() {
        Ok(n) if n.is_finite() => n,
        _ if unit.is_empty() => {
            return Err(format!("{key}: {s:?} is not a number (it has no unit)"));
        }
        _ => return Err(format!("{key}: {s:?} is not a number in {unit}")),
    };
    if !whole(to_raw(n, scale)) {
        let comma = if s.contains(',') { " (`,` is the decimal point)" } else { "" };
        return Err(format!(
            "{key}: {} is not a whole number of steps of {}{comma}",
            with_unit(n, unit),
            with_unit(scale, unit)
        ));
    }
    Ok(n)
}

/// The raw numbers a request of this encoding holds, and its length in bytes. Not for a text.
fn limits(enc: Enc) -> (f64, f64, usize) {
    match enc {
        Enc::U32 | Enc::Flag | Enc::WireRes { .. } => (0.0, u32::MAX as f64, 4),
        Enc::I32 => (i32::MIN as f64, i32::MAX as f64, 4),
        Enc::U16 => (0.0, u16::MAX as f64, 2),
        Enc::Byte => (0.0, u8::MAX as f64, 1),
        Enc::I8 => (i8::MIN as f64, i8::MAX as f64, 1),
        Enc::Text | Enc::Date => unreachable!("a text has no limits"),
    }
}

/// One request of `key` with `v` in raw units (`v` / `scale`). A value between two steps, or one
/// the encoding cannot hold, is an error: never rounded or cut to fit. `misfit` words the second,
/// given the number as it was typed.
fn encode(
    key: &str,
    code: u8,
    enc: Enc,
    v: &Value,
    scale: f64,
    misfit: impl FnOnce(f64) -> String,
) -> Result<Request, String> {
    let n = match (enc, v) {
        (Enc::Text | Enc::Date, Value::Text(s)) => {
            text_ok(key, s)?;
            if enc == Enc::Date {
                date_ok(key, s)?;
            }
            return build(code, s.len() as u8, s.as_bytes());
        }
        (Enc::Text | Enc::Date, Value::Num(_)) => {
            return Err(format!("{key}: a text is needed, not a number"));
        }
        (_, Value::Text(_)) => return Err(format!("{key}: a number is needed, not a text")),
        (_, &Value::Num(n)) if !whole(to_raw(n, scale)) => {
            return Err(format!("{key}: {n} is not a whole number of steps of {scale}"));
        }
        (_, &Value::Num(n)) => to_raw(n, scale).round(), // the rounding only drops float noise
    };
    let (lo, hi, len) = limits(enc);
    // `contains` is false for NaN too.
    if !(lo..=hi).contains(&n) {
        return Err(format!("{key}: {}", misfit(n * scale)));
    }
    let le = (n as i64 as u32).to_le_bytes(); // two's complement for the signed ones
    match enc {
        Enc::WireRes { cell } => {
            let mut body = [0u8; 13];
            body[..4].copy_from_slice(&le);
            body[4] = cell;
            body[5..].copy_from_slice(&WIRE_TAIL);
            build(code, 5, &body)
        }
        _ => build(code, len as u8, &le[..len]),
    }
}

/// One field of the table (`FIELDS`); its fields are read, not set: a row of one's own would
/// send a table code with its own encoding.
///
/// ```compile_fail
/// use jkpulse::fields::{Block, Field, Kind};
/// let _ = Field {
///     key: "mine", block: Block::Settings, addr: 0x1000, kind: Kind::U32, scale: 1.0, unit: "",
///     label: ("", ""), group: "", secret: false, write: None, coded: None,
/// };
/// ```
#[derive(Debug)]
#[non_exhaustive]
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
    /// How it is written; `None` = read only.
    pub write: Option<Write>,
    /// How its values read in words, when the table says (`Field::words` adds the switches).
    pub coded: Option<Words>,
}

impl Field {
    /// A typed value, for a write: text as is; a number as `number` takes it, with the field's
    /// unit. A switch value other than 0 or 1 is refused, and before anything else is a field
    /// that is read only.
    pub fn parse(&self, s: &str) -> Result<Value, String> {
        let w = self.writes()?;
        if let Text(_) = self.kind {
            text_ok(self.key, s)?;
            if w.enc == Enc::Date {
                date_ok(self.key, s)?;
            }
            return Ok(Value::Text(s.into()));
        }
        let n = number(self.key, s, self.unit, self.scale);
        // What is no number is no 0 or 1 either: a switch says what it takes, whatever is typed.
        let n = if self.switch() { n.unwrap_or(f64::NAN) } else { n? };
        self.switch_ok(n)?;
        Ok(Value::Num(n))
    }

    /// How the field is written, or that it is not.
    fn writes(&self) -> Result<&Write, String> {
        self.write.as_ref().ok_or_else(|| format!("{} is read only", self.key))
    }

    /// Whether this is a switch: a `Bit` field, or a `Flag` write such as a MOS enable.
    fn switch(&self) -> bool {
        matches!(self.kind, Bit { .. }) || self.write.as_ref().is_some_and(|w| w.enc == Enc::Flag)
    }

    /// A switch takes only 0 or 1, whatever its encoding.
    fn switch_ok(&self, n: f64) -> Result<(), String> {
        if self.switch() && n != 0.0 && n != 1.0 {
            return Err(format!("{}: a switch takes 0 or 1", self.key));
        }
        Ok(())
    }

    /// Whether `a` and `b` are one value of this field: numbers in whole steps (what a write
    /// sends, `encode`), texts exactly. The read-back's "as written".
    pub fn same(&self, a: &Value, b: &Value) -> bool {
        match (a, b) {
            (&Value::Num(x), &Value::Num(y)) => {
                to_raw(x, self.scale).round() == to_raw(y, self.scale).round()
            }
            _ => a == b,
        }
    }

    /// The write request for `v` (in shown units). Never clamps: a value outside the range is
    /// sent as typed (see `warnings`); a value no step or switch can hold is refused.
    pub fn request(&self, v: &Value) -> Result<Request, String> {
        let w = self.writes()?;
        if let &Value::Num(n) = v {
            self.switch_ok(n)?;
        }
        encode(self.key, w.code, w.enc, v, self.scale, |n| {
            let (lo, hi, _) = limits(w.enc);
            let (lo, hi) = w.range.unwrap_or((lo * self.scale, hi * self.scale));
            let whole = if self.scale < 1.0 { "" } else { "whole " };
            let [n, hi] = [n, hi].map(|n| self.shown(&Value::Num(n)));
            let lo = self.digits(lo);
            format!("{n} cannot be sent: it takes a {whole}number from {lo} to {hi}")
        })
    }

    /// Why writing `v` may be refused or do harm, judged with the frames last read and never with
    /// a field this BMS does not send (`Frame::reports`): outside the range, a broken rule
    /// (`RULES`), a wire slot past the cell count, a code this BMS does not list. Warnings only:
    /// a write is never refused for them.
    pub fn warnings(&self, v: &Value, settings: &Frame, info: &Frame) -> Vec<Warning> {
        let Some(w) = &self.write else { return vec![] };
        let mut out = Vec::new();
        // The number `frame` holds for `f`; `None` where this BMS does not send it.
        let sent = |f: &Field, frame: &Frame| match f.read(frame) {
            Value::Num(n) if frame.reports(f) => Some(n),
            _ => None,
        };
        // The cell count's top is the board's maximum (0x140F; "2–16 on 16S boards"), when known.
        let max = match (w.code, field("max_cells").and_then(|f| sent(f, info))) {
            (0x1C, Some(m)) if m > 0.0 => Some(m),
            _ => None,
        };
        let range = match (max, w.range) {
            (Some(m), Some((lo, _))) => Some((lo, m)),
            (_, r) => r,
        };
        if let (Some((lo, hi)), &Value::Num(n)) = (range, v) {
            if !(lo..=hi).contains(&n) {
                out.push(match max {
                    Some(m) if n > m => Warning::AboveMaxCells { max: m as u32 },
                    _ => Warning::OutOfRange { lo, hi, unit: self.unit },
                });
            }
        }
        let place = |r: &[Place]| r.iter().position(|x| x.0 == self.key);
        let rule = RULES.iter().find_map(|r| Some((r, place(r)?)));
        if let (Some((rule, k)), &Value::Num(n)) = (rule, v) {
            let (this, unit) = (rule[k].1, self.unit);
            // The nearest place on either side that this BMS sends. 0 V is no threshold; 0 °C is.
            let at = |x: &Place| {
                let other = sent(field(x.0)?, settings).filter(|&o| unit != "V" || o > 0.0)?;
                Some((x.1, other))
            };
            if let Some((low, other)) = rule[..k].iter().rev().find_map(at).filter(|x| x.1 >= n) {
                out.push(Warning::Chain { low, high: this, other, unit });
            }
            if let Some((high, other)) = rule[k + 1..].iter().find_map(at).filter(|x| n >= x.1) {
                out.push(Warning::Chain { low: this, high, other, unit });
            }
        }
        // register-map.md 2.5: a write of slot 16 (`wire_resistance_17`) on a 16S pack once
        // coincided with both MOS switching off for about a second.
        if let (Enc::WireRes { cell }, Some(n)) =
            (w.enc, field("cell_count").and_then(|f| sent(f, settings)))
        {
            if cell as f64 >= n {
                out.push(Warning::WireSlotPastCells { cells: n as u32 });
            }
        }
        if let &Value::Num(n) = v {
            if self.not_offered(n, info) {
                out.push(Warning::NotOffered { value: n as u32 });
            }
        }
        if !listed(info, w.code) {
            out.push(Warning::NotListed { code: w.code });
        }
        out
    }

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
        let (want, got) = (self.block as u8, f[4]);
        debug_assert!(want == got, "{} read from a frame of type {got}, not {want}", self.key);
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
        let v = self.read(f);
        if self.unit == "°C" && self.raw(f) <= -2000.0 {
            return "NA".into();
        }
        self.shown(&v)
    }

    /// The value `v` as `show` writes one read: a number with this field's decimals and its unit.
    /// Not masked: a passcode is the caller's to hide.
    pub fn shown(&self, v: &Value) -> String {
        match v {
            Value::Text(s) => s.clone(),
            &Value::Num(n) if self.unit.is_empty() => self.digits(n),
            &Value::Num(n) => format!("{} {}", self.digits(n), self.unit),
        }
    }

    /// The number `n` with this field's decimals.
    fn digits(&self, n: f64) -> String {
        let d = match self.kind {
            F32 => 5,
            _ if self.scale < 1.0 => (1.0 / self.scale).log10().round() as usize,
            _ => 0,
        };
        format!("{n:.d$}")
    }
}

pub fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

pub fn command(key: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.key == key)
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

/// A command with no field behind it. All are Service level (spec 6) and none is verified yet.
/// Only the table holds one (`COMMANDS`):
///
/// ```compile_fail
/// // A row of one's own: write 0x01 would go with length 0.
/// let c = jkpulse::fields::Command {
///     key: "mine", code: 0x01, enc: None, unit: "", range: None, reading: None,
///     label: ("", ""), verified: false,
/// };
/// let _ = jkpulse::fields::command_request(&c, None);
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub struct Command {
    pub key: &'static str,
    pub code: u8,
    /// The value's encoding; `None` = no value.
    pub enc: Option<Enc>,
    /// The unit its value is typed in, as the label names it; "" = none.
    pub unit: &'static str,
    /// What the JK app takes, in `unit`: outside it the client warns.
    pub range: Option<(f64, f64)>,
    /// The telemetry field a calibration corrects: `unit` is one step of it.
    pub reading: Option<&'static str>,
    /// (English, Ukrainian); a value's unit is named here.
    pub label: (&'static str, &'static str),
    /// The encoding was exercised on a device: sent over Bluetooth and answered.
    pub verified: bool,
}

impl Command {
    /// A typed value: a number as a field's (`number`), whole, with the command's unit. A `,` or
    /// `.` in it is refused: `53,000` meant as thousands would go as 53.
    pub fn parse(&self, s: &str) -> Result<Value, String> {
        if self.enc.is_none() {
            return Err(format!("{} takes no value", self.key));
        }
        let n = number(self.key, s, self.unit, 1.0)?;
        if s.contains([',', '.']) {
            let how = "write the whole number without `,` and `.`";
            return Err(format!("{}: {s:?} can be read two ways: {how}", self.key));
        }
        Ok(Value::Num(n))
    }

    /// Why the command with `v` may be refused or do harm: a value outside the range, the zero
    /// point of the current set under load, a code this BMS does not list. `telemetry` is its last
    /// frame while that is fresh; `None`: what flows is not known. Warnings only: a command is
    /// never refused for them (`guard::command_ok`).
    pub fn warnings(
        &self,
        v: Option<&Value>,
        info: &Frame,
        telemetry: Option<&Frame>,
    ) -> Vec<Warning> {
        let mut out = Vec::new();
        if let (Some((lo, hi)), Some(&Value::Num(n))) = (self.range, v) {
            if !(lo..=hi).contains(&n) {
                out.push(Warning::OutOfRange { lo, hi, unit: self.unit });
            }
            if self.code == 0x67 && n <= ZERO_MA {
                match self.now(telemetry) {
                    Some((_, amps)) if amps.abs() <= FLOWS => {}
                    now => out.push(Warning::ZeroPoint { flowing: now.is_some() }),
                }
            }
        }
        if !listed(info, self.code) {
            out.push(Warning::NotListed { code: self.code });
        }
        out
    }

    /// The reading a calibration corrects, as `telemetry` has it; `None` also when this BMS does
    /// not send it.
    fn now(&self, telemetry: Option<&Frame>) -> Option<(&'static Field, f64)> {
        let (f, t) = (field(self.reading?)?, telemetry?);
        match f.read(t) {
            Value::Num(n) if t.reports(f) => Some((f, n)),
            _ => None,
        }
    }

    /// The value `v` of a calibration as it is sent and in the unit of the reading it replaces,
    /// and that reading (`telemetry` as in `warnings`): "5 mA = 0.005 A, now 5.020 A". `None` for
    /// any other command. Ukrainian when `uk`, else English.
    pub fn compared(&self, v: &Value, telemetry: Option<&Frame>, uk: bool) -> Option<String> {
        let (f, &Value::Num(n)) = (field(self.reading?)?, v) else { return None };
        let unit = |u: &'static str| if uk { unit_uk(u) } else { u };
        // The minus sign of our texts: a battery may be discharged.
        let large = |n: f64| format!("{} {}", f.digits(n), unit(f.unit)).replace('-', "−");
        let mut line = with_unit(n, unit(self.unit));
        if self.unit != f.unit {
            line += &format!(" = {}", large(n * f.scale));
        }
        let now = match (self.now(telemetry), uk) {
            (Some((_, n)), false) => format!("now {}", large(n)),
            (Some((_, n)), true) => format!("зараз {}", large(n)),
            (None, false) => "now unknown: no fresh readings".into(),
            (None, true) => "зараз невідомо: немає свіжих даних".into(),
        };
        Some(format!("{line}, {now}"))
    }
}

/// 2020-01-01 00:00 UTC+8 as unix time: the app's clock value is unix time minus this.
pub const CLOCK_EPOCH: f64 = 1_577_808_000.0;

/// The request for `c`, with `v` in its unit (unix seconds for `clock`). A
/// command without a value goes with length 0, as the app sends it.
pub fn command_request(c: &Command, v: Option<&Value>) -> Result<Request, String> {
    match (c.key, c.enc, v) {
        // The app's emergency start: on = length 1 value 1, off = length 4 value 0.
        ("emergency_on", _, None) => build(c.code, 1, &[1]),
        ("emergency_off", _, None) => build(c.code, 4, &[0; 4]),
        ("clock", Some(e), Some(&Value::Num(n))) => {
            // The 32 bits end in February 2156.
            encode(c.key, c.code, e, &Value::Num(n - CLOCK_EPOCH), 1.0, |_| {
                format!("{n} cannot be sent: it takes unix time in seconds (2020 to 2156)")
            })
        }
        (_, Some(e), Some(v)) => encode(c.key, c.code, e, v, 1.0, |n| {
            let (lo, hi, _) = limits(e);
            let (lo, hi) = c.range.unwrap_or((lo, hi));
            let [n, hi] = [n, hi].map(|n| with_unit(n, c.unit));
            format!("{n} cannot be sent: it takes a whole number from {lo} to {hi}")
        }),
        (_, None, None) => build(c.code, 0, &[]),
        (_, None, Some(_)) => Err(format!("{} takes no value", c.key)),
        (_, Some(_), None) => Err(format!("{} needs a value", c.key)),
    }
}

const CMD: Command = Command {
    key: "",
    code: 0,
    enc: None,
    unit: "",
    range: None,
    reading: None,
    label: ("", ""),
    verified: false,
};

/// The ranges of the calibrations are the JK app's (inventory 2.2: 1 to 200 V, 0 to 2000 A, 1 to
/// 99 %, 50 to 100 %, up to 20000 Ah); `register-map.md` 5 has the last three too.
#[rustfmt::skip]
pub static COMMANDS: &[Command] = &[
    Command { key: "restart", code: 0x66,
        label: ("Restart the BMS", "Перезапустити BMS"), ..CMD },
    Command { key: "shutdown", code: 0x65,
        label: ("Shut down the BMS (the load loses power)",
            "Вимкнути BMS (навантаження знеструмиться)"), ..CMD },
    Command { key: "factory_reset", code: 0x9D,
        label: ("Factory reset (calibration kept)",
            "Скинути до заводських налаштувань (калібрування лишається)"), ..CMD },
    Command { key: "preset_ncm", code: 0x68,
        label: ("Load the Li-ion (NCM) preset: every threshold, SOC reset",
            "Завантажити набір Li-ion (NCM): усі пороги, SOC скидається"), ..CMD },
    Command { key: "preset_lfp", code: 0x69,
        label: ("Load the LiFePO4 preset: every threshold, SOC reset",
            "Завантажити набір LiFePO4: усі пороги, SOC скидається"), ..CMD },
    Command { key: "preset_lto", code: 0x6A,
        label: ("Load the LTO preset: every threshold, SOC reset",
            "Завантажити набір LTO: усі пороги, SOC скидається"), ..CMD },
    Command { key: "emergency_on", code: 0x6B,
        label: ("Emergency start on (bypasses protection)",
            "Увімкнути аварійний пуск (в обхід захисту)"), ..CMD },
    Command { key: "emergency_off", code: 0x6B,
        label: ("Emergency start off", "Вимкнути аварійний пуск"), ..CMD },
    Command { key: "voltage_calibration", code: 0x64, enc: Some(Enc::U32), unit: "mV",
        range: Some((1_000.0, 200_000.0)), reading: Some("pack_voltage"),
        label: ("Voltage calibration: the real pack voltage, mV",
            "Калібрування напруги: справжня напруга батареї, мВ"), ..CMD },
    Command { key: "current_calibration", code: 0x67, enc: Some(Enc::U32), unit: "mA",
        range: Some((0.0, 2_000_000.0)), reading: Some("pack_current"),
        label: ("Current calibration: the real current, mA (0 with no current)",
            "Калібрування струму: справжній струм, мА (0 без струму)"), ..CMD },
    Command { key: "soc_calibration", code: 0x6E, enc: Some(Enc::Byte), unit: "%",
        range: Some((1.0, 99.0)), reading: Some("soc"),
        label: ("SOC calibration, %", "Калібрування SOC, %"), ..CMD },
    Command { key: "soh_calibration", code: 0x6F, enc: Some(Enc::Byte), unit: "%",
        range: Some((50.0, 100.0)), reading: Some("soh"),
        label: ("SOH calibration, %", "Калібрування SOH, %"), ..CMD },
    Command { key: "cycle_capacity_calibration", code: 0x70, enc: Some(Enc::U32), unit: "mAh",
        range: Some((0.0, 20_000_000.0)), reading: Some("total_cycle_capacity"),
        label: ("Cycle capacity calibration, mAh", "Калібрування циклової ємності, мА·год"),
        ..CMD },
    Command { key: "heater_test", code: 0x6D,
        label: ("Heater test", "Перевірка підігріву"), ..CMD },
    Command { key: "clock", code: 0x6C, enc: Some(Enc::U32),
        label: ("Set the clock: unix seconds", "Встановити годинник: секунди Unix"), ..CMD },
];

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
    write: None,
    coded: None,
};
const TEL: Field = Field { block: Block::Telemetry, addr: 0x1200, ..SET };
const INF: Field = Field { block: Block::Info, addr: 0x1400, ..SET };

const W: Write = Write {
    code: 0,
    enc: Enc::U32,
    guard: Guard::Normal,
    range: None,
    verified: false,
};

/// Values named by `names` (`values.rs`).
const fn named(names: &'static [Name]) -> Option<Words> {
    Some(Words::Names { names, hidden: &[], enabled: None })
}
/// A CAN protocol, offered as the bitmap field `enabled` allows; the empty slots are named,
/// never offered.
const fn can(enabled: &'static str) -> Option<Words> {
    Some(Words::Names { names: CAN, hidden: CAN_HIDDEN, enabled: Some(enabled) })
}
/// A serial protocol, offered as the bitmap field `enabled` allows (with none, the JK app's
/// list); the empty slots and 21 are named, never offered.
const fn serial(enabled: Option<&'static str>) -> Option<Words> {
    Some(Words::Names { names: SERIAL, hidden: SERIAL_HIDDEN, enabled })
}
const SWITCH: Option<Words> = Some(Words::Switch);
const YES_NO: Option<Words> = Some(Words::YesNo);

/// A u32 setting.
const fn w(code: u8, lo: f64, hi: f64) -> Write {
    Write { code, range: Some((lo, hi)), ..W }
}
/// A one-byte setting.
const fn w8(code: u8, lo: f64, hi: f64) -> Write {
    Write { code, enc: Enc::Byte, range: Some((lo, hi)), ..W }
}
/// A temperature of the settings block, s32 × 0.1 °C.
const fn temp(code: u8, lo: f64, hi: f64) -> Write {
    Write { code, enc: Enc::I32, range: Some((lo, hi)), ..W }
}
/// A one-byte temperature, −40…100 °C.
const fn celsius8(code: u8) -> Write {
    Write { code, enc: Enc::I8, range: Some((-40.0, 100.0)), ..W }
}
/// A switch.
const fn flag(code: u8) -> Write {
    Write { code, enc: Enc::Flag, range: Some((0.0, 1.0)), ..W }
}
/// A cell voltage of the voltage chain (`RULES`), 1.2–4.4 V.
const fn link(code: u8) -> Write {
    Write { code, guard: VOLTS, range: Some((1.2, 4.4)), ..W }
}
/// A string.
const fn string(code: u8) -> Write {
    Write { code, enc: Enc::Text, ..W }
}
/// An alarm trigger or release value: s32, no range check.
const fn alarm(code: u8) -> Write {
    Write { code, enc: Enc::I32, ..W }
}

// The Careful guards' consequences (spec 6).
const VOLTS: Guard = Guard::Careful { why: (
    "A cell voltage threshold: a wrong value can stop charging or discharging",
    "Поріг напруги комірки: хибне значення може зупинити заряд або розряд",
) };
const CHARGE_MOS: Guard = Guard::Careful { why: (
    "\"Off\" turns the charge MOS off at once: charging stops",
    "«Вимкнено» одразу вимикає MOS заряду: заряд зупиняється",
) };
const DISCHARGE_MOS: Guard = Guard::Careful { why: (
    "\"Off\" turns the discharge MOS off at once: the load loses power",
    "«Вимкнено» одразу вимикає MOS розряду: навантаження знеструмлюється",
) };
const BALANCER_OFF: Guard = Guard::Careful { why: (
    "\"Off\" stops cell balancing",
    "«Вимкнено» зупиняє балансування комірок",
) };
const CAPACITY: Guard = Guard::Careful { why: (
    "A write resets SOC, even with the same value",
    "Запис скидає SOC, навіть з тим самим значенням",
) };
const CELL_COUNT: Guard = Guard::Careful { why: (
    "A wrong cell count raises the cell-count alarm",
    "Хибна кількість комірок вмикає тривогу кількості комірок",
) };
const PORT: Guard = Guard::Careful { why: (
    "Switches the shared port between CAN and RS485: an inverter or controller on it can lose \
     its link",
    "Перемикає спільний порт між CAN і RS485: інвертор чи контролер на ньому може втратити \
     зв'язок",
) };
const PROTOCOL: Guard = Guard::Careful { why: (
    "Changes a port's protocol: an inverter or controller on it can lose its link",
    "Змінює протокол порту: інвертор чи контролер на ньому може втратити зв'язок",
) };
const CURRENT_RANGE: Guard = Guard::Careful { why: (
    "A factory setting, the current sensor's range: a wrong value gives a wrong current and SOC",
    "Заводське налаштування, діапазон датчика струму: хибне значення дає хибні струм і SOC",
) };
const ADDRESS: Guard = Guard::Careful { why: (
    "The pack's address in a parallel set, normally set by the DIP switches",
    "Адреса батареї в паралельному з'єднанні, зазвичай її задають DIP-перемикачі",
) };
const DISTRIBUTOR: Guard = Guard::Careful { why: (
    "The JK app refuses a BMS whose distributor ID is not 0",
    "Застосунок JK відмовляється працювати з BMS, чий ідентифікатор дистриб'ютора не 0",
) };
const BT_NAME: Guard = Guard::Careful { why: (
    "The module renames itself at once: the link drops, and apps that know the old name lose the \
     BMS",
    "Модуль одразу перейменовується: зв'язок рветься, а застосунки, що знають стару назву, \
     втрачають BMS",
) };
const MADE_ON: Guard = Guard::Careful { why: (
    "Written once: the BMS takes a date only while it reads 000000, so it cannot be changed later",
    "Записується один раз: BMS приймає дату, лише поки там 000000, тож змінити її потім не можна",
) };
const TEMP_SENSORS: Guard = Guard::Careful { why: (
    "\"Yes\" turns the battery temperature protection off",
    "«Так» вимикає захист за температурою батареї",
) };
const MOS_TEMP: Guard = Guard::Careful { why: (
    "\"Yes\" turns the MOS over-temperature protection off",
    "«Так» вимикає захист MOS від перегріву",
) };
const GPS_CHARGE: Guard = Guard::Careful { why: (
    "\"On\" lets the GPS remote lock stop charging",
    "«Увімкнено» дозволяє віддаленому блокуванню через GPS зупиняти заряд",
) };
const GPS_DISCHARGE: Guard = Guard::Careful { why: (
    "\"On\" lets the GPS remote lock stop discharging: the load can lose power",
    "«Увімкнено» дозволяє віддаленому блокуванню через GPS зупиняти розряд: навантаження може \
     знеструмитися",
) };
// The Service guards' consequences.
const EMERGENCY: Guard = Guard::Service { why: (
    "Writing this value arms the emergency start for that time at once (the discharge MOSFET \
     turns on even while a protection is active). To cancel it: \"Emergency start off\" on the \
     Service page, \"emergency_off\" on the command line.",
    "Запис цього значення одразу вмикає аварійний пуск на цей час (MOS розряду вмикається \
     навіть під час захисту). Скасувати його: «Вимкнути аварійний пуск» на сторінці «Сервіс» або \
     «emergency_off» у командному рядку.",
) };
const PASSCODE: Guard = Guard::Careful { why: (
    "The JK app asks for this passcode: note the new one down",
    "Застосунок JK питає цей пароль: запишіть новий",
) };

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
        label: ("Connection wire resistance", "Опір з'єднувального дроту"), group: WIRES,
        write: Some(Write {
            code: 0x23, enc: Enc::WireRes { cell: ((addr - 0x1088) / 4) as u8 },
            range: Some((0.0, 2000.0)), verified: true, ..W
        }),
        ..SET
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
        label: ("Cells present", "Наявні комірки"), group: CELLS,
        coded: Some(Words::Indexes { from: 1 }), ..TEL },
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
        label: ("Balance lead resistance alarms", "Тривоги опору балансувальних дротів"),
        group: CELLS, coded: Some(Words::Indexes { from: 1 }), ..TEL },
    Field { key: "balance_state", addr: 0x12A6, kind: U8,
        label: ("Balancing", "Балансування"), group: CELLS, coded: named(BALANCE_STATES),
        ..TEL },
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
        label: ("Pre-charge", "Передзаряд"), group: STATUS, coded: SWITCH, ..TEL },
    Field { key: "charge_mos_on", addr: 0x12C0, kind: U8,
        label: ("Charge MOS", "MOS заряду"), group: STATUS, coded: SWITCH, ..TEL },
    Field { key: "discharge_mos_on", addr: 0x12C1, kind: U8,
        label: ("Discharge MOS", "MOS розряду"), group: STATUS, coded: SWITCH, ..TEL },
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
        label: ("Temperature sensors present", "Наявні датчики температури"), group: STATUS,
        coded: Some(Words::Bits(SENSORS)), ..TEL },
    Field { key: "heating_on", addr: 0x12D1, kind: U8,
        label: ("Heating", "Підігрів"), group: STATUS, coded: SWITCH, ..TEL },
    Field { key: "heater_current", addr: 0x12E6, kind: I16, scale: 0.001, unit: "A",
        label: ("Heater current", "Струм підігріву"), group: STATUS, ..TEL },
    Field { key: "alarms", addr: 0x12A0, kind: U32,
        label: ("Alarms", "Тривоги"), group: STATUS, coded: Some(Words::Bits(ALARMS)), ..TEL },
    Field { key: "user_alarms_1", addr: 0x12BA, kind: U16,
        label: ("User alarm word 1", "Слово тривог користувача 1"), group: STATUS, ..TEL },
    Field { key: "user_alarms_2", addr: 0x12C2, kind: U16,
        label: ("User alarm word 2", "Слово тривог користувача 2"), group: STATUS,
        coded: Some(Words::Bits(USER_ALARMS_2)), ..TEL },
    Field { key: "discharge_ocp_release", addr: 0x12C4, kind: U16, unit: "s",
        label: ("Discharge over-current protection ends in",
            "Захист від перевищення струму розряду зніметься через"), group: STATUS, ..TEL },
    Field { key: "discharge_scp_release", addr: 0x12C6, kind: U16, unit: "s",
        label: ("Discharge short-circuit protection ends in",
            "Захист від КЗ розряду зніметься через"), group: STATUS, ..TEL },
    Field { key: "charge_ocp_release", addr: 0x12C8, kind: U16, unit: "s",
        label: ("Charge over-current protection ends in",
            "Захист від перевищення струму заряду зніметься через"), group: STATUS, ..TEL },
    Field { key: "charge_scp_release", addr: 0x12CA, kind: U16, unit: "s",
        label: ("Charge short-circuit protection ends in",
            "Захист від КЗ заряду зніметься через"), group: STATUS, ..TEL },
    Field { key: "uvp_release", addr: 0x12CC, kind: U16, unit: "s",
        label: ("Under-voltage protection ends in", "Захист від недонапруги зніметься через"),
        group: STATUS, ..TEL },
    Field { key: "ovp_release", addr: 0x12CE, kind: U16, unit: "s",
        label: ("Over-voltage protection ends in", "Захист від перенапруги зніметься через"),
        group: STATUS, ..TEL },
    Field { key: "emergency_time_left", addr: 0x12D4, kind: U16, unit: "s",
        label: ("Emergency start time left", "Залишок аварійного пуску"), group: STATUS, ..TEL },
    Field { key: "charge_stage", addr: 0x1312, kind: U8,
        label: ("Charge stage", "Етап заряду"), group: STATUS, coded: named(CHARGE_STAGES),
        ..TEL },
    Field { key: "charge_stage_time", addr: 0x1310, kind: U16, unit: "s",
        label: ("Time in the charge stage", "Час на етапі заряду"), group: STATUS, ..TEL },
    Field { key: "run_time", addr: 0x12BC, kind: U32, unit: "s",
        label: ("Run time", "Час роботи"), group: STATUS, ..TEL },
    Field { key: "sleep_time_left", addr: 0x1308, kind: U32, unit: "s",
        label: ("Time until sleep", "Час до сну"), group: STATUS, ..TEL },
    Field { key: "rtc", addr: 0x1300, kind: U32, unit: "s",
        label: ("Clock (seconds since 2020-01-01 00:00 UTC+8)",
            "Годинник (секунди від 2020-01-01 00:00 за UTC+8)"), group: STATUS, ..TEL },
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
        label: ("Relay", "Реле"), group: STATUS, coded: SWITCH, ..TEL },
    Field { key: "acc", addr: 0x12E9, kind: U8,
        label: ("ACC", "ACC"), group: STATUS, coded: SWITCH, ..TEL },
    Field { key: "special_charger_on", addr: 0x12EA, kind: U8,
        label: ("Special charger", "Спеціальне зарядне"), group: STATUS, coded: named(PLUGGED),
        ..TEL },
    Field { key: "startup_flag", addr: 0x12EB, kind: U8,
        label: ("Startup flag", "Ознака запуску"), group: STATUS, ..TEL },
    Field { key: "c_minus_voltage", addr: 0x12EC, kind: I8,
        label: ("C− voltage (raw)", "Напруга C− (сире значення)"), group: STATUS, ..TEL },
    Field { key: "mcu_id", addr: 0x12ED, kind: U8,
        label: ("MCU ID", "Ідентифікатор MCU"), group: STATUS, ..TEL },
    Field { key: "charger_plugged", addr: 0x12EF, kind: U8,
        label: ("Charger", "Зарядний пристрій"), group: STATUS, coded: named(PLUGGED), ..TEL },
    Field { key: "pvd_trigger_time", addr: 0x12F4, kind: U32, scale: 0.1, unit: "s",
        label: ("PVD trigger time", "Час спрацювання PVD"), group: STATUS, ..TEL },
    Field { key: "charge_current_correction", addr: 0x12FE, kind: U16,
        label: ("Charge current correction factor", "Коефіцієнт корекції струму заряду"),
        group: STATUS, ..TEL },
    Field { key: "current_limiter", addr: 0x130C, kind: U8,
        label: ("Current limiter", "Обмежувач струму"), group: STATUS, coded: SWITCH, ..TEL },
    Field { key: "lcd_alarm", addr: 0x1313, kind: Bit { bit: 0, of: 1 },
        label: ("Display buzzer alarm", "Тривога зумера дисплея"), group: STATUS, coded: SWITCH,
        ..TEL },
    Field { key: "dry1_alarm", addr: 0x1313, kind: Bit { bit: 1, of: 1 },
        label: ("Dry contact 1 alarm", "Тривога сухого контакту 1"), group: STATUS,
        coded: SWITCH, ..TEL },
    Field { key: "dry2_alarm", addr: 0x1313, kind: Bit { bit: 2, of: 1 },
        label: ("Dry contact 2 alarm", "Тривога сухого контакту 2"), group: STATUS,
        coded: SWITCH, ..TEL },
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
        label: ("Charge MOS enable", "Дозвіл MOS заряду"), group: BASIC,
        write: Some(Write { guard: CHARGE_MOS, ..flag(0x1D) }), ..SET },
    Field { key: "discharge_mos_enable", addr: 0x1074,
        label: ("Discharge MOS enable (\"Off\" cuts the load)",
            "Дозвіл MOS розряду («Вимкнено» знеструмлює навантаження)"), group: BASIC,
        write: Some(Write { guard: DISCHARGE_MOS, ..flag(0x1E) }), ..SET },
    Field { key: "disable_current_limiter", addr: 0x1114, kind: Bit { bit: 7, of: 2 },
        label: ("Parallel current limiter disabled", "Паралельний обмежувач струму вимкнено"),
        group: BASIC, coded: YES_NO,
        write: Some(flag(0x2E)), ..SET },
    Field { key: "gps_heartbeat", addr: 0x1114, kind: Bit { bit: 2, of: 2 },
        label: ("GPS heartbeat check", "Перевірка зв'язку з GPS"), group: BASIC,
        write: Some(flag(0x29)), ..SET },
    Field { key: "gps_lock_charge", addr: 0x1114, kind: Bit { bit: 14, of: 2 },
        label: ("GPS lock of charging", "Блокування заряду через GPS"), group: BASIC,
        write: Some(Write { guard: GPS_CHARGE, ..flag(0x35) }), ..SET },
    Field { key: "gps_lock_discharge", addr: 0x1114, kind: Bit { bit: 15, of: 2 },
        label: ("GPS lock of discharging", "Блокування розряду через GPS"),
        group: BASIC,
        write: Some(Write { guard: GPS_DISCHARGE, ..flag(0x36) }), ..SET },
    Field { key: "display_always_on", addr: 0x1114, kind: Bit { bit: 4, of: 2 },
        label: ("Display always on", "Дисплей завжди увімкнений"), group: BASIC,
        write: Some(Write { verified: true, ..flag(0x2B) }), ..SET },
    Field { key: "port_switch", addr: 0x1114, kind: Bit { bit: 3, of: 2 },
        label: ("Shared port", "Спільний порт"), group: BASIC, coded: named(SHARED_PORT),
        write: Some(Write { guard: PORT, ..w8(0x2A, 0.0, 1.0) }), ..SET },
    Field { key: "cell_count", addr: 0x106C,
        label: ("Cell count", "Кількість комірок"), group: BASIC,
        write: Some(Write { guard: CELL_COUNT, ..w(0x1C, 2.0, 32.0) }), ..SET },
    Field { key: "nominal_capacity", addr: 0x107C, scale: 0.001, unit: "Ah",
        label: ("Nominal capacity", "Номінальна ємність"), group: BASIC,
        write: Some(Write { guard: CAPACITY, ..w(0x20, 2.0, 2000.0) }), ..SET },

    Field { key: "balancer_enable", addr: 0x1078,
        label: ("Balancer enable", "Дозвіл балансира"), group: BALANCER,
        write: Some(Write { guard: BALANCER_OFF, ..flag(0x1F) }), ..SET },
    Field { key: "balance_trigger_delta", addr: 0x1014, scale: 0.001, unit: "V",
        label: ("Balance trigger delta", "Різниця для запуску балансування"),
        group: BALANCER,
        write: Some(Write { verified: true, ..w(0x06, 0.003, 0.998) }), ..SET },
    Field { key: "balance_start_voltage", addr: 0x1084, scale: 0.001, unit: "V",
        label: ("Balance start voltage", "Напруга початку балансування"),
        group: BALANCER,
        write: Some(w(0x22, 1.2, 4.4)), ..SET },
    Field { key: "max_balance_current", addr: 0x1048, scale: 0.001, unit: "A",
        label: ("Max balance current", "Найбільший струм балансування"),
        group: BALANCER,
        write: Some(Write { verified: true, ..w(0x13, 0.3, 2.0) }), ..SET },

    Field { key: "cell_ovp", addr: 0x100C, scale: 0.001, unit: "V",
        label: ("Cell OVP (over-voltage protection)", "Захист комірки від перенапруги (OVP)"),
        group: VOLTAGE,
        write: Some(link(0x04)), ..SET },
    Field { key: "cell_rcv", addr: 0x1020, scale: 0.001, unit: "V",
        label: ("Cell RCV (charge voltage)", "Напруга заряду комірки (RCV)"),
        group: VOLTAGE,
        write: Some(link(0x09)), ..SET },
    Field { key: "soc_100_voltage", addr: 0x1018, scale: 0.001, unit: "V",
        label: ("SOC 100 % voltage", "Напруга SOC 100 %"), group: VOLTAGE,
        write: Some(link(0x07)), ..SET },
    Field { key: "cell_ovp_recovery", addr: 0x1010, scale: 0.001, unit: "V",
        label: ("Cell OVP recovery", "Відновлення після перенапруги комірки"),
        group: VOLTAGE,
        write: Some(link(0x05)), ..SET },
    Field { key: "cell_uvp_recovery", addr: 0x1008, scale: 0.001, unit: "V",
        label: ("Cell UVP recovery", "Відновлення після недонапруги комірки"),
        group: VOLTAGE,
        write: Some(link(0x03)), ..SET },
    Field { key: "soc_0_voltage", addr: 0x101C, scale: 0.001, unit: "V",
        label: ("SOC 0 % voltage", "Напруга SOC 0 %"), group: VOLTAGE,
        write: Some(link(0x08)), ..SET },
    Field { key: "cell_uvp", addr: 0x1004, scale: 0.001, unit: "V",
        label: ("Cell UVP (under-voltage protection)", "Захист комірки від недонапруги (UVP)"),
        group: VOLTAGE,
        write: Some(link(0x02)), ..SET },
    Field { key: "power_off_voltage", addr: 0x1028, scale: 0.001, unit: "V",
        label: ("Power-off voltage", "Напруга вимкнення"), group: VOLTAGE,
        write: Some(link(0x0B)), ..SET },

    Field { key: "charge_ocp", addr: 0x102C, scale: 0.001, unit: "A",
        label: ("Charge over-current limit", "Межа струму заряду"), group: CURRENT,
        write: Some(w(0x0C, 1.0, 200.0)), ..SET },
    Field { key: "charge_ocp_delay", addr: 0x1030, unit: "s",
        label: ("Charge over-current delay", "Затримка захисту від струму заряду"),
        group: CURRENT,
        write: Some(w(0x0D, 2.0, 600.0)), ..SET },
    Field { key: "charge_ocp_recovery", addr: 0x1034, unit: "s",
        label: ("Charge over-current recovery time", "Час відновлення після перевищення струму \
        заряду"),
        group: CURRENT,
        write: Some(w(0x0E, 2.0, 600.0)), ..SET },
    Field { key: "discharge_ocp", addr: 0x1038, scale: 0.001, unit: "A",
        label: ("Discharge over-current limit", "Межа струму розряду"), group: CURRENT,
        write: Some(w(0x0F, 1.0, 200.0)), ..SET },
    Field { key: "discharge_ocp_delay", addr: 0x103C, unit: "s",
        label: ("Discharge over-current delay", "Затримка захисту від струму розряду"),
        group: CURRENT,
        write: Some(w(0x10, 10.0, 600.0)), ..SET },
    Field { key: "discharge_ocp_recovery", addr: 0x1040, unit: "s",
        label: ("Discharge over-current recovery time", "Час відновлення після перевищення \
        струму розряду"),
        group: CURRENT,
        write: Some(w(0x11, 2.0, 600.0)), ..SET },
    Field { key: "precharge_time", addr: 0x110C, unit: "s",
        label: ("Discharge pre-charge time", "Час передзаряду перед розрядом"),
        group: CURRENT,
        write: Some(w(0x25, 0.0, 300.0)), ..SET },
    Field { key: "discharge_ocp_2", addr: 0x1114, kind: Bit { bit: 12, of: 2 },
        label: ("Discharge over-current level 2", "Другий рівень захисту від струму розряду"),
        group: CURRENT,
        write: Some(flag(0x33)), ..SET },
    Field { key: "discharge_ocp_3", addr: 0x1114, kind: Bit { bit: 13, of: 2 },
        label: ("Discharge over-current level 3", "Третій рівень захисту від струму розряду"),
        group: CURRENT,
        write: Some(flag(0x34)), ..SET },

    Field { key: "disable_temp_sensors", addr: 0x1114, kind: Bit { bit: 1, of: 2 },
        label: ("Battery temperature sensors disabled", "Датчики температури батареї вимкнено"),
        group: TEMPERATURE, coded: YES_NO,
        write: Some(Write { guard: TEMP_SENSORS, ..flag(0x28) }), ..SET },
    Field { key: "disable_mos_temp", addr: 0x1121, kind: Bit { bit: 3, of: 1 },
        label: ("MOS temperature disabled", "Температуру MOS вимкнено"),
        group: TEMPERATURE, coded: YES_NO,
        write: Some(Write { guard: MOS_TEMP, ..flag(0x3F) }), ..SET },
    Field { key: "charge_otp", addr: 0x104C, kind: I32, scale: 0.1, unit: "°C",
        label: ("Charge over-temperature", "Перегрів під час заряду"),
        group: TEMPERATURE,
        write: Some(temp(0x14, 30.0, 100.0)), ..SET },
    Field { key: "charge_otp_recovery", addr: 0x1050, kind: I32, scale: 0.1, unit: "°C",
        label: ("Charge over-temperature recovery", "Відновлення заряду після перегріву"),
        group: TEMPERATURE,
        write: Some(temp(0x15, 30.0, 100.0)), ..SET },
    Field { key: "charge_utp_recovery", addr: 0x1060, kind: I32, scale: 0.1, unit: "°C",
        label: ("Charge under-temperature recovery", "Відновлення заряду після холоду"),
        group: TEMPERATURE,
        write: Some(temp(0x19, -45.0, 20.0)), ..SET },
    Field { key: "charge_utp", addr: 0x105C, kind: I32, scale: 0.1, unit: "°C",
        label: ("Charge under-temperature", "Занизька температура для заряду"),
        group: TEMPERATURE,
        write: Some(temp(0x18, -45.0, 20.0)), ..SET },
    Field { key: "discharge_otp", addr: 0x1054, kind: I32, scale: 0.1, unit: "°C",
        label: ("Discharge over-temperature", "Перегрів під час розряду"),
        group: TEMPERATURE,
        write: Some(temp(0x16, 30.0, 100.0)), ..SET },
    Field { key: "discharge_otp_recovery", addr: 0x1058, kind: I32, scale: 0.1, unit: "°C",
        label: ("Discharge over-temperature recovery", "Відновлення розряду після перегріву"),
        group: TEMPERATURE,
        write: Some(temp(0x17, 30.0, 100.0)), ..SET },
    Field { key: "discharge_utp_recovery", addr: 0x1123, kind: I8, unit: "°C",
        label: ("Discharge under-temperature recovery", "Відновлення розряду після холоду"),
        group: TEMPERATURE,
        write: Some(celsius8(0x3B)), ..SET },
    Field { key: "discharge_utp", addr: 0x1122, kind: I8, unit: "°C",
        label: ("Discharge under-temperature", "Занизька температура для розряду"),
        group: TEMPERATURE,
        write: Some(celsius8(0x3A)), ..SET },
    Field { key: "mos_otp", addr: 0x1064, kind: I32, scale: 0.1, unit: "°C",
        label: ("MOS over-temperature", "Перегрів MOS"), group: TEMPERATURE,
        write: Some(temp(0x1A, 50.0, 110.0)), ..SET },
    Field { key: "mos_otp_recovery", addr: 0x1068, kind: I32, scale: 0.1, unit: "°C",
        label: ("MOS over-temperature recovery", "Відновлення після перегріву MOS"),
        group: TEMPERATURE,
        write: Some(temp(0x1B, 50.0, 110.0)), ..SET },

    Field { key: "scp_delay", addr: 0x1080, unit: "µs",
        label: ("Short-circuit detection delay", "Затримка виявлення КЗ"),
        group: SHORT_CIRCUIT,
        write: Some(w(0x21, 0.0, 50.0)), ..SET },
    Field { key: "scp_recovery", addr: 0x1044, unit: "s",
        label: ("Short-circuit recovery time", "Час відновлення після КЗ"),
        group: SHORT_CIRCUIT,
        write: Some(w(0x12, 2.0, 600.0)), ..SET },

    Field { key: "heating", addr: 0x1114, kind: Bit { bit: 0, of: 2 },
        label: ("Heating enabled", "Підігрів дозволено"), group: HEATING,
        write: Some(flag(0x27)), ..SET },
    Field { key: "heating_stop", addr: 0x1117, kind: I8, unit: "°C",
        label: ("Heating stop temperature", "Температура вимкнення підігріву"),
        group: HEATING,
        write: Some(celsius8(0x38)), ..SET },
    Field { key: "heating_start", addr: 0x1116, kind: I8, unit: "°C",
        label: ("Heating start temperature", "Температура увімкнення підігріву"),
        group: HEATING,
        write: Some(Write { verified: true, ..celsius8(0x37) }), ..SET },

    Field { key: "intermittent_alarm", addr: 0x1114, kind: Bit { bit: 11, of: 2 },
        label: ("Dry-contact alarm intermittent", "Переривчаста тривога сухого контакту"),
        group: ALARM,
        write: Some(flag(0x32)), ..SET },
    Field { key: "buzzer_source", addr: 0x14E4, kind: U8,
        label: ("Display buzzer source", "Джерело зумера дисплея"), group: ALARM,
        coded: named(SOURCES),
        write: Some(w8(0xA9, 0.0, 14.0)), ..INF },
    Field { key: "buzzer_trigger", addr: 0x14E8, kind: I32,
        label: ("Display buzzer trigger value", "Поріг увімкнення зумера"),
        group: ALARM,
        write: Some(alarm(0xAC)), ..INF },
    Field { key: "buzzer_release", addr: 0x14EC, kind: I32,
        label: ("Display buzzer release value", "Поріг вимкнення зумера"),
        group: ALARM,
        write: Some(alarm(0xAD)), ..INF },
    Field { key: "dry1_source", addr: 0x14E5, kind: U8,
        label: ("Dry contact 1 source", "Джерело сухого контакту 1"), group: ALARM,
        coded: named(SOURCES),
        write: Some(w8(0xAA, 0.0, 14.0)), ..INF },
    Field { key: "dry1_trigger", addr: 0x14F0, kind: I32,
        label: ("Dry contact 1 trigger value", "Поріг увімкнення сухого контакту 1"),
        group: ALARM,
        write: Some(alarm(0xAE)), ..INF },
    Field { key: "dry1_release", addr: 0x14F4, kind: I32,
        label: ("Dry contact 1 release value", "Поріг вимкнення сухого контакту 1"),
        group: ALARM,
        write: Some(alarm(0xAF)), ..INF },
    Field { key: "dry2_source", addr: 0x14E6, kind: U8,
        label: ("Dry contact 2 source", "Джерело сухого контакту 2"), group: ALARM,
        coded: named(SOURCES),
        write: Some(w8(0xAB, 0.0, 14.0)), ..INF },
    Field { key: "dry2_trigger", addr: 0x14F8, kind: I32,
        label: ("Dry contact 2 trigger value", "Поріг увімкнення сухого контакту 2"),
        group: ALARM,
        write: Some(alarm(0xB0)), ..INF },
    Field { key: "dry2_release", addr: 0x14FC, kind: I32,
        label: ("Dry contact 2 release value", "Поріг вимкнення сухого контакту 2"),
        group: ALARM,
        write: Some(alarm(0xB1)), ..INF },
    Field { key: "button_emergency", addr: 0x1114, kind: Bit { bit: 10, of: 2 },
        label: ("Emergency start by button", "Аварійний пуск кнопкою"), group: ALARM,
        write: Some(flag(0x31)), ..SET },
    Field { key: "emergency_duration", addr: 0x1507, kind: U8, unit: "min",
        label: ("Emergency start duration", "Тривалість аварійного пуску"),
        group: ALARM,
        write: Some(Write { guard: EMERGENCY, ..w8(0xB5, 1.0, 30.0) }), ..INF },

    Field { key: "smart_sleep", addr: 0x1114, kind: Bit { bit: 6, of: 2 },
        label: ("Smart sleep", "Розумний сон"), group: SLEEP,
        write: Some(flag(0x2D)), ..SET },
    Field { key: "smart_sleep_voltage", addr: 0x1000, scale: 0.001, unit: "V",
        label: ("Smart sleep voltage", "Напруга розумного сну"), group: SLEEP,
        write: Some(w(0x01, 1.2, 4.4)), ..SET },
    Field { key: "smart_sleep_delay", addr: 0x1118, kind: U8, unit: "h",
        label: ("Smart sleep delay", "Затримка розумного сну"), group: SLEEP,
        write: Some(w8(0x39, 1.0, 100.0)), ..SET },

    Field { key: "device_address", addr: 0x1108,
        label: ("Pack address", "Адреса батареї"), group: DATA,
        write: Some(Write { guard: ADDRESS, ..w(0x24, 0.0, 999_999_999.0) }), ..SET },
    Field { key: "timed_logging", addr: 0x1114, kind: Bit { bit: 8, of: 2 },
        label: ("Timed data logging", "Запис даних за часом"), group: DATA,
        write: Some(flag(0x2F)), ..SET },
    Field { key: "logging_period", addr: 0x1500, kind: I32, unit: "s",
        label: ("Data logging period", "Період запису даних"), group: DATA,
        write: Some(Write { code: 0xB2, enc: Enc::I32, range: Some((5.0, 864_000.0)), ..W }),
        ..INF },
    Field { key: "device_name", addr: 0x1460, kind: Text(16),
        label: ("Device name (user data 1)", "Назва пристрою (дані користувача 1)"),
        group: DATA,
        write: Some(string(0x9F)), ..INF },
    Field { key: "user_data", addr: 0x1480, kind: Text(16),
        label: ("User data (user data 2)", "Дані користувача 2"), group: DATA,
        write: Some(Write { verified: true, ..string(0xA2) }), ..INF },
    Field { key: "can_protocol", addr: 0x14B3, kind: U8,
        label: ("CAN protocol", "Протокол CAN"), group: DATA,
        coded: can("can_protocols"),
        write: Some(Write { guard: PROTOCOL, ..w8(0xA6, 0.0, 127.0) }), ..INF },
    Field { key: "uart1_protocol", addr: 0x14B2, kind: U8,
        label: ("UART1 protocol (first serial port)",
            "Протокол UART1 (перший послідовний порт)"), group: DATA,
        coded: serial(Some("uart1_protocols")),
        write: Some(Write { guard: PROTOCOL, ..w8(0xA5, 0.0, 127.0) }), ..INF },
    Field { key: "uart2_protocol", addr: 0x14D4, kind: U8,
        label: ("UART2 protocol (second serial port)",
            "Протокол UART2 (другий послідовний порт)"), group: DATA,
        coded: serial(Some("uart2_protocols")),
        write: Some(Write { code: 0xA8, enc: Enc::Byte, guard: PROTOCOL, ..W }), ..INF },
    Field { key: "uart3_protocol", addr: 0x1508, kind: U8,
        label: ("UART3 protocol (third serial port)",
            "Протокол UART3 (третій послідовний порт)"), group: DATA,
        coded: serial(Some("uart3_protocols")),
        write: Some(Write { guard: PROTOCOL, ..w8(0xB6, 0.0, 31.0) }), ..INF },
    // app only: the register map calls 0x1511 part of a RAM copy of the settings.
    Field { key: "uart4_protocol", addr: 0x1511, kind: U8,
        label: ("UART4 protocol", "Протокол UART4"), group: DATA, coded: serial(None),
        write: Some(Write { code: 0xB8, enc: Enc::Byte, guard: PROTOCOL, ..W }), ..INF },
    // The protocols each port allows, bit n = protocol n (`serial-ports-and-can.md` §1): the
    // first 4 bytes of each bitmap, protocols 0–31 (the lists end at 21). Read for the lists
    // of the protocol fields above, not shown as rows of their own.
    Field { key: "uart1_protocols", addr: 0x14B4, kind: U32,
        label: ("Protocols allowed on UART1", "Протоколи, дозволені на UART1"), group: DATA,
        coded: Some(Words::Indexes { from: 0 }), ..INF },
    Field { key: "can_protocols", addr: 0x14C4, kind: U32,
        label: ("Protocols allowed on CAN", "Протоколи, дозволені на CAN"), group: DATA,
        coded: Some(Words::Indexes { from: 0 }), ..INF },
    Field { key: "uart2_protocols", addr: 0x14D5, kind: U32,
        label: ("Protocols allowed on UART2", "Протоколи, дозволені на UART2"), group: DATA,
        coded: Some(Words::Indexes { from: 0 }), ..INF },
    Field { key: "uart3_protocols", addr: 0x1509, kind: U32,
        label: ("Protocols allowed on UART3", "Протоколи, дозволені на UART3"), group: DATA,
        coded: Some(Words::Indexes { from: 0 }), ..INF },

    Field { key: "special_charger", addr: 0x1114, kind: Bit { bit: 5, of: 2 },
        label: ("Special charger detection", "Виявлення спеціального зарядного"),
        group: CHARGE,
        write: Some(flag(0x2C)), ..SET },
    Field { key: "charging_float_mode", addr: 0x1114, kind: Bit { bit: 9, of: 2 },
        label: ("Charging float mode (RCV, then RFV)", "Режим підтримки (RCV, потім RFV)"),
        group: CHARGE,
        write: Some(Write { verified: true, ..flag(0x30) }), ..SET },
    Field { key: "rcv_time", addr: 0x1504, kind: U8, scale: 0.1, unit: "h",
        label: ("RCV time", "Час на напрузі RCV"), group: CHARGE,
        write: Some(w8(0xB3, 0.1, 25.0)), ..INF },
    Field { key: "rfv_time", addr: 0x1505, kind: U8, scale: 0.1, unit: "h",
        label: ("RFV time", "Час на напрузі RFV"), group: CHARGE,
        write: Some(w8(0xB4, 0.0, 25.0)), ..INF },
    Field { key: "cell_rfv", addr: 0x1024, scale: 0.001, unit: "V",
        label: ("Cell RFV (float voltage)", "Напруга підтримки комірки (RFV)"),
        group: CHARGE,
        write: Some(Write { guard: VOLTS, ..w(0x0A, 1.2, 4.4) }), ..SET },
    Field { key: "rebulk_soc", addr: 0x1510, kind: U8, unit: "%",
        label: ("Re-bulk SOC drop", "Падіння SOC до нового заряду"), group: CHARGE,
        write: Some(w8(0xB7, 1.0, 50.0)), ..INF },

    Field { key: "kers", addr: 0x1121, kind: Bit { bit: 0, of: 1 },
        label: ("KERS", "KERS"), group: FACTORY,
        write: Some(flag(0x3C)), ..SET },
    Field { key: "cell_voltage_filter", addr: 0x1121, kind: Bit { bit: 1, of: 1 },
        label: ("Cell voltage filter", "Фільтр напруги комірок"), group: FACTORY,
        write: Some(flag(0x3D)), ..SET },
    Field { key: "charge_discharge_mutex", addr: 0x1121, kind: Bit { bit: 2, of: 1 },
        label: ("Charge and discharge exclude each other", "Заряд і розряд взаємовиключні"),
        group: FACTORY,
        write: Some(flag(0x3E)), ..SET },
    Field { key: "distributor_id", addr: 0x14B0, kind: U16,
        label: ("Distributor ID", "Ідентифікатор дистриб'ютора"), group: FACTORY,
        write: Some(Write { code: 0xA4, enc: Enc::U16, guard: DISTRIBUTOR, ..W }), ..INF },
    // The app's "Current Range" (factory only): the current sensor's range, u32 mA.
    Field { key: "current_range", addr: 0x1110, scale: 0.001, unit: "A",
        label: ("Current sensor range", "Діапазон датчика струму"), group: FACTORY,
        write: Some(Write { guard: CURRENT_RANGE, ..w(0x26, 100.0, 2000.0) }), ..SET },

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
        group: DEVICE,
        write: Some(Write { guard: MADE_ON, enc: Enc::Date, ..string(0x9E) }), ..INF },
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
        label: ("Bluetooth name", "Назва Bluetooth"), group: DEVICE,
        write: Some(Write { guard: BT_NAME, ..string(0x9B) }), ..INF },
    Field { key: "bt_passcode", addr: 0x1438, kind: Text(16), secret: true,
        label: ("Bluetooth passcode", "Пароль Bluetooth"), group: DEVICE,
        write: Some(Write { guard: PASSCODE, ..string(0x9C) }), ..INF },
    Field { key: "setup_passcode", addr: 0x1470, kind: Text(16), secret: true,
        label: ("Setup passcode", "Пароль налаштувань"), group: DEVICE,
        write: Some(Write { guard: PASSCODE, ..string(0xA0) }), ..INF },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::NEVER;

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

    /// Space-separated hex bytes, 20 of them.
    fn hex(s: &str) -> [u8; 20] {
        let v: Vec<u8> =
            s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        v.try_into().expect("20 bytes")
    }
    fn req(key: &str, s: &str) -> [u8; 20] {
        let f = field(key).unwrap();
        *f.request(&f.parse(s).unwrap()).unwrap().bytes()
    }
    fn cmd(key: &str, v: Option<Value>) -> [u8; 20] {
        let c = COMMANDS.iter().find(|c| c.key == key).unwrap();
        *command_request(c, v.as_ref()).unwrap().bytes()
    }
    fn warns(key: &str, s: &str) -> Vec<Warning> {
        let f = field(key).unwrap();
        f.warnings(&f.parse(s).unwrap(), &settings().into(), &info().into())
    }

    #[test]
    fn encodings_byte_for_byte() {
        assert_eq!(
            req("max_balance_current", "1"),
            hex("AA 55 90 EB 13 04 E8 03 00 00 00 00 00 00 00 00 00 00 00 7C")
        );
        assert_eq!(
            req("charging_float_mode", "1"),
            hex("AA 55 90 EB 30 04 01 00 00 00 00 00 00 00 00 00 00 00 00 AF")
        );
        assert_eq!(
            req("heating_start", "-10"),
            hex("AA 55 90 EB 37 01 F6 00 00 00 00 00 00 00 00 00 00 00 00 A8")
        );
        assert_eq!(
            req("wire_resistance_06", "0.2"),
            hex("AA 55 90 EB 23 05 C8 00 00 00 05 ED 65 45 EF FA 8A 35 66 14")
        );
        assert_eq!(
            req("user_data", "abc"),
            hex("AA 55 90 EB A2 03 61 62 63 00 00 00 00 00 00 00 00 00 00 45")
        );
    }

    #[test]
    fn commands_byte_for_byte() {
        assert_eq!(
            cmd("emergency_on", None),
            hex("AA 55 90 EB 6B 01 01 00 00 00 00 00 00 00 00 00 00 00 00 E7")
        );
        assert_eq!(
            cmd("emergency_off", None),
            hex("AA 55 90 EB 6B 04 00 00 00 00 00 00 00 00 00 00 00 00 00 E9")
        );
        assert_eq!(
            cmd("clock", Some(Value::Num(1766217600.0))),
            hex("AA 55 90 EB 6C 04 00 E7 3A 0B 00 00 00 00 00 00 00 00 00 16")
        );
    }

    /// A command's unit is the one its label names, in both languages; only the clock's number,
    /// unix seconds, has none.
    #[test]
    fn a_commands_unit_stands_in_its_label() {
        for c in COMMANDS.iter().filter(|c| c.enc.is_some()) {
            assert_eq!(c.unit.is_empty(), c.key == "clock", "{}", c.key);
            if !c.unit.is_empty() {
                assert!(c.label.0.contains(&format!(", {}", c.unit)), "{}", c.key);
                assert!(c.label.1.contains(&format!(", {}", unit_uk(c.unit))), "{}", c.key);
            }
        }
    }

    #[test]
    fn parse_accepts_comma_and_unit() {
        let f = field("cell_ovp").unwrap();
        for s in ["3.6", "3,6", "3.6V", "3,6 v"] {
            assert_eq!(f.parse(s).unwrap(), Value::Num(3.6), "{s}");
        }
        for s in ["", "3.6 A", "nan", "inf", "3.6.1"] {
            assert!(f.parse(s).is_err(), "{s}");
        }
    }

    /// The fields a number is typed for, those with a unit.
    fn measured() -> impl Iterator<Item = &'static Field> {
        FIELDS.iter().filter(|f| f.write.is_some() && !f.unit.is_empty())
    }

    /// What our own texts show can be typed: the minus sign `−` and the unit as either language
    /// writes it.
    #[test]
    fn parse_takes_what_our_texts_show() {
        for f in measured() {
            for unit in [f.unit, unit_uk(f.unit)] {
                for s in [format!("−1 {unit}"), format!("-1{}", unit.to_lowercase())] {
                    assert_eq!(f.parse(&s), Ok(Value::Num(-1.0)), "{}: {s}", f.key);
                }
            }
        }
        assert_eq!(field("cell_ovp").unwrap().parse("3,6 В"), Ok(Value::Num(3.6)));
        assert_eq!(req("charge_utp", "−10,5 °C"), req("charge_utp", "-10.5"));
    }

    /// Another unit is refused, never converted by guess, and the message names the one expected:
    /// `5 V` for a current, `3600 mV` for volts, each unit there is for each field.
    #[test]
    fn another_unit_is_refused() {
        let known = FIELDS.iter().map(|f| f.unit).chain(["mA", "mAh", "kW", "Ω"]);
        let known: Vec<&str> = known.filter(|u| !u.is_empty()).collect();
        for f in measured() {
            for unit in known.iter().filter(|u| **u != f.unit) {
                for s in [format!("5 {unit}"), format!("5{}", unit_uk(unit))] {
                    let e = Err(format!("{}: {s:?} is not a number in {}", f.key, f.unit));
                    assert_eq!(f.parse(&s), e);
                }
            }
        }
        let e = field("cell_count").unwrap().parse("16 V").unwrap_err();
        assert_eq!(e, "cell_count: \"16 V\" is not a number (it has no unit)");
    }

    /// A field that cannot be written says so whatever is typed for it.
    #[test]
    fn read_only_is_said_before_the_value() {
        for s in ["abc", "50", ""] {
            assert_eq!(field("soc").unwrap().parse(s), Err("soc is read only".into()), "{s:?}");
        }
    }

    /// A value read back is compared with the one typed in whole steps: "3.4500000001" is sent
    /// as 3450 mV (`parse` takes it, within float noise of a step), so 3.450 V read back is it.
    #[test]
    fn same_is_in_whole_steps() {
        let f = field("cell_rcv").unwrap();
        let typed = f.parse("3.4500000001").unwrap();
        assert!(f.same(&typed, &Value::Num(3.45)), "{typed:?}");
        assert!(!f.same(&typed, &Value::Num(3.451)));
        let t = |s: &str| Value::Text(s.into());
        let name = field("device_name").unwrap();
        assert!(name.same(&t("pack 1"), &t("pack 1")) && !name.same(&t("pack 1"), &t("pack 2")));
        assert!(!name.same(&t("1"), &Value::Num(1.0)));
    }

    #[test]
    fn text_over_12_refused() {
        let f = field("user_data").unwrap();
        assert!(f.parse("abcdefghijklm").is_err());
        assert!(f.parse("abcdefghijkl").is_ok());
        assert!(f.parse("").is_err() && f.parse("é").is_err());
    }

    /// A value no request can carry: the message names the key, the value and what is taken, in
    /// the unit it is typed in, and never the raw number.
    #[test]
    fn a_value_that_cannot_be_sent_says_what_is_taken() {
        for (key, n, says) in [
            ("uart1_protocol", 999.0, "999 cannot be sent: it takes a whole number from 0 to 127"),
            ("cell_ovp", -3.0, "-3.000 V cannot be sent: it takes a number from 1.200 to 4.400 V"),
            ("heating_start", -200.0,
                "-200 °C cannot be sent: it takes a whole number from -40 to 100 °C"),
            // No range is known: what the request holds.
            ("distributor_id", 70_000.0,
                "70000 cannot be sent: it takes a whole number from 0 to 65535"),
            ("buzzer_trigger", 3e9,
                "3000000000 cannot be sent: it takes a whole number from -2147483648 to \
                 2147483647"),
        ] {
            let e = field(key).unwrap().request(&Value::Num(n));
            assert_eq!(e, Err(format!("{key}: {says}")));
        }
        for (key, n, says) in [
            ("current_calibration", -5000.0,
                "-5000 mA cannot be sent: it takes a whole number from 0 to 2000000 mA"),
            ("soc_calibration", 256.0,
                "256 % cannot be sent: it takes a whole number from 1 to 99 %"),
            ("clock", 123.0, "123 cannot be sent: it takes unix time in seconds (2020 to 2156)"),
        ] {
            let e = command_request(command(key).unwrap(), Some(&Value::Num(n)));
            assert_eq!(e, Err(format!("{key}: {says}")));
        }
        // Whatever is refused, the key stands in front.
        for f in FIELDS.iter().filter(|f| f.write.is_some()) {
            for v in [Value::Num(1e12), Value::Num(0.00001), Value::Text(String::new())] {
                let e = f.request(&v).unwrap_err();
                assert!(e.starts_with(&format!("{}: ", f.key)) && !e.contains("raw"), "{e}");
            }
            for s in ["", "é", "1e12"] {
                let e = f.parse(s).and_then(|v| f.request(&v)).err();
                let named = |e: String| e.starts_with(&format!("{}: ", f.key));
                assert!(e.is_none_or(named), "{}: {s:?}", f.key);
            }
        }
    }

    /// Whatever is typed for a switch that is not 0 or 1, it is told what a switch takes: `on`, as
    /// `info` prints it, too.
    #[test]
    fn a_switch_says_what_it_takes() {
        let switches = FIELDS.iter().filter(|f| f.write.is_some() && f.switch());
        for f in switches {
            for s in ["on", "On", "1 (On)", "1 V", "2", "0.5", ""] {
                let e = Err(format!("{}: a switch takes 0 or 1", f.key));
                assert_eq!(f.parse(s), e, "{s:?}");
            }
        }
        assert!(field("heating").unwrap().switch() && !field("cell_count").unwrap().switch());
    }

    #[test]
    fn out_of_range_warns_not_clamps() {
        let out = Warning::OutOfRange { lo: 0.3, hi: 2.0, unit: "A" };
        assert_eq!(warns("max_balance_current", "2.001"), [out]);
        assert_eq!(&req("max_balance_current", "2.001")[6..10], &[0xD1, 0x07, 0x00, 0x00]);
        assert!(warns("max_balance_current", "2").is_empty());
        // A value the encoding cannot hold is refused, not cut to fit.
        let f = field("heating_start").unwrap();
        assert!(f.request(&Value::Num(-200.0)).is_err());
        assert!(field("nominal_capacity").unwrap().request(&Value::Num(-1.0)).is_err());
        let c = COMMANDS.iter().find(|c| c.key == "clock").unwrap();
        assert!(command_request(c, Some(&Value::Num(0.0))).is_err()); // before 2020
    }

    /// The V19.30 telemetry with `ma` flowing.
    fn flowing(ma: i32) -> Frame {
        let (mut t, f) = (telemetry(), field("pack_current").unwrap());
        let at = byte(f.block, f.addr);
        t[at..at + 4].copy_from_slice(&ma.to_le_bytes());
        t.into()
    }

    /// The warnings of the command `key` with `n` on V19.30, but the one of its command map.
    fn calibration_warns(key: &str, n: f64, t: Option<&Frame>) -> Vec<Warning> {
        let all = command(key).unwrap().warnings(Some(&Value::Num(n)), &info().into(), t);
        all.into_iter().filter(|w| !matches!(w, Warning::NotListed { .. })).collect()
    }

    /// Every command that takes a value, but the clock, has a range: no warning at either end, one
    /// a step past it, and the value goes as typed all the same.
    #[test]
    fn a_calibration_out_of_range_warns_not_clamps() {
        let ranges = [
            ("voltage_calibration", 1_000.0, 200_000.0, "mV"),
            ("current_calibration", 0.0, 2_000_000.0, "mA"),
            ("soc_calibration", 1.0, 99.0, "%"),
            ("soh_calibration", 50.0, 100.0, "%"),
            ("cycle_capacity_calibration", 0.0, 20_000_000.0, "mAh"),
        ];
        let valued = COMMANDS.iter().filter(|c| c.enc.is_some() && c.key != "clock");
        assert!(valued.map(|c| c.key).eq(ranges.map(|r| r.0)));
        let still = flowing(0);
        for (key, lo, hi, unit) in ranges {
            let c = command(key).unwrap();
            let out = [Warning::OutOfRange { lo, hi, unit }];
            for n in [lo, hi] {
                assert_eq!(calibration_warns(key, n, Some(&still)), [], "{key} {n}");
            }
            // Below 0 is no value these can carry.
            for n in [lo - 1.0, hi + 1.0].into_iter().filter(|n| *n >= 0.0) {
                assert_eq!(calibration_warns(key, n, Some(&still)), out, "{key} {n}");
                let sent = *command_request(c, Some(&Value::Num(n))).unwrap().bytes();
                assert_eq!(u32::from_le_bytes(sent[6..10].try_into().unwrap()), n as u32, "{key}");
            }
            assert!(command_request(c, Some(&Value::Num(-1.0))).is_err(), "{key}");
        }
        // Volts typed for millivolts.
        assert_eq!(calibration_warns("voltage_calibration", 53.0, Some(&still)).len(), 1);
    }

    /// 0x67 below 51 mA sets the zero point: a warning while more than 0.5 A flows, in either
    /// direction, or while no fresh reading says how much does.
    #[test]
    fn a_zero_point_under_load_warns() {
        fn warned(n: f64, t: Option<&Frame>) -> Option<bool> {
            match calibration_warns("current_calibration", n, t)[..] {
                [] => None,
                [Warning::ZeroPoint { flowing }] => Some(flowing),
                ref w => panic!("{w:?}"),
            }
        }
        for n in [0.0, 5.0, 50.0] {
            for (ma, warns) in [
                (0, None),
                (500, None),
                (-500, None),
                (501, Some(true)),
                (-501, Some(true)),
                (5_020, Some(true)),
                (-150_000, Some(true)),
            ] {
                assert_eq!(warned(n, Some(&flowing(ma))), warns, "{n} mA with {ma} mA flowing");
            }
            assert_eq!(warned(n, None), Some(false), "{n} mA, the current not known");
        }
        for t in [Some(&flowing(5_020)), None] {
            assert_eq!(warned(51.0, t), None, "a gain, not the zero point");
            assert_eq!(calibration_warns("soc_calibration", 5.0, t), []);
        }
    }

    /// What a command without a value warns of: its code alone.
    #[test]
    fn a_command_warns_of_a_code_not_listed() {
        let warns = |key| command(key).unwrap().warnings(None, &info().into(), None);
        assert_eq!(warns("restart"), [Warning::NotListed { code: 0x66 }]);
        assert_eq!(warns("emergency_on"), []);
    }

    /// The value a calibration sends stands in the unit of the reading it replaces too: a value
    /// 1000 times off shows. The command's unit is one step of that reading.
    #[test]
    fn a_calibration_is_shown_beside_what_it_replaces() {
        let t = flowing(-5_020);
        let of = |key, n, t: Option<&Frame>, uk| {
            command(key).unwrap().compared(&Value::Num(n), t, uk).unwrap()
        };
        for (key, n, en, uk) in [
            ("voltage_calibration", 53.0, "53 mV = 0.053 V, now 53.229 V",
                "53 мВ = 0.053 В, зараз 53.229 В"),
            ("current_calibration", 5.0, "5 mA = 0.005 A, now −5.020 A",
                "5 мА = 0.005 А, зараз −5.020 А"),
            ("current_calibration", 4e9, "4000000000 mA = 4000000.000 A, now −5.020 A",
                "4000000000 мА = 4000000.000 А, зараз −5.020 А"),
            ("soc_calibration", 50.0, "50 %, now 98 %", "50 %, зараз 98 %"),
            ("soh_calibration", 90.0, "90 %, now 100 %", "90 %, зараз 100 %"),
        ] {
            assert_eq!(of(key, n, Some(&t), false), en);
            assert_eq!(of(key, n, Some(&t), true), uk);
        }
        let unknown = of("current_calibration", 5.0, None, false);
        assert_eq!(unknown, "5 mA = 0.005 A, now unknown: no fresh readings");
        let unknown = of("current_calibration", 5.0, None, true);
        assert_eq!(unknown, "5 мА = 0.005 А, зараз невідомо: немає свіжих даних");
        for c in COMMANDS {
            let shown = c.compared(&Value::Num(1.0), None, false);
            assert_eq!(shown.is_some(), c.range.is_some(), "{}", c.key);
            let Some(f) = c.reading.and_then(field) else { continue };
            assert_eq!(f.block, Block::Telemetry, "{}", c.key);
            let step = if f.scale == 0.001 { format!("m{}", f.unit) } else { f.unit.into() };
            assert_eq!(c.unit, step, "{}", c.key);
        }
    }

    #[test]
    fn chain_warning_names_the_rule() {
        let s = settings();
        close(num("cell_rcv", &s), 3.45);
        close(num("cell_ovp", &s), 3.6);
        let w = warns("cell_rcv", "3.7");
        assert!(matches!(w[..],
            [Warning::Chain { low: ("RCV", _), high: ("OVP", _), other, unit: "V" }]
            if (other - 3.6).abs() < 1e-9), "{w:?}");
        assert!(warns("cell_rcv", "3.5").is_empty());
        // The edited value is the upper side of its first link and the lower of the second.
        let w = warns("cell_ovp", "3.4");
        assert!(matches!(w[..], [Warning::Chain { low: ("RCV", _), high: ("OVP", _), other, .. }]
            if (other - 3.45).abs() < 1e-9), "{w:?}");
        let w = warns("power_off_voltage", "3");
        let off = |w: &Warning| w.text(false).starts_with("Breaks the rule power-off < UVP (");
        assert!(w.iter().any(off));
    }

    #[test]
    fn unlisted_code_warns() {
        let w = warns("device_address", "1");
        assert!(w.contains(&Warning::NotListed { code: 0x24 }), "{w:?}");
        assert!(field("device_address").unwrap().request(&Value::Num(1.0)).is_ok());
    }

    /// The warnings of a device that speaks JK02_32S with this firmware, on its own frames.
    fn warns_on(name: &str, firmware: u32, key: &str, n: f64) -> Vec<Warning> {
        let frame = |block| {
            Frame::from(crate::proto::tests::vector(&format!("{name}-{block}")))
                .from_device(Ok(crate::proto::Protocol::Jk02_32s { firmware }))
        };
        field(key).unwrap().warnings(&Value::Num(n), &frame("settings"), &frame("info"))
    }

    /// 11.17 sends no SOC 0 %, SOC 100 % and RCV thresholds: 0 V there is no neighbour. The
    /// links close over them, so an order that is wrong between those it sends still warns.
    #[test]
    fn a_warning_never_compares_with_a_field_that_is_not_sent() {
        let texts = |key, n| -> Vec<String> {
            let w = warns_on("v11.17", 11, key, n);
            w.iter().filter(|w| matches!(w, Warning::Chain { .. })).map(|w| w.text(false)).collect()
        };
        let broken = |rule: &str, key: &str| {
            let Value::Num(n) = field(key).unwrap().read(&crate::proto::tests::vector(
                "v11.17-settings",
            )) else { panic!("{key}") };
            format!("Breaks the rule {rule} (the other value is {n:.3} V)")
        };
        assert_eq!(texts("cell_uvp", 2.6), [""; 0]);
        // 2.7 V is above its own UVP recovery, 2.65 V: that is the rule it breaks.
        assert_eq!(texts("cell_uvp", 2.7), [broken("UVP < UVP recovery", "cell_uvp_recovery")]);
        assert_eq!(texts("cell_uvp_recovery", 2.0), [broken("UVP < UVP recovery", "cell_uvp")]);
        assert_eq!(texts("cell_ovp", 3.4), [broken("OVP recovery < OVP", "cell_ovp_recovery")]);
        assert_eq!(texts("cell_ovp_recovery", 4.3), [broken("OVP recovery < OVP", "cell_ovp")]);
        // Its own values break nothing, whichever is written again.
        let s = crate::proto::tests::vector("v11.17-settings");
        for key in ["power_off_voltage", "cell_uvp", "cell_uvp_recovery", "cell_ovp_recovery",
            "cell_ovp"] {
            assert_eq!(texts(key, num(key, &s)), [""; 0], "{key}");
        }
        // Sent at 0 V, a neighbour is no threshold either (issue #63).
        let mut z = settings();
        for key in ["soc_100_voltage", "soc_0_voltage", "cell_rcv", "cell_rfv"] {
            z[byte(Block::Settings, field(key).unwrap().addr)..][..4].fill(0);
        }
        let on_zeros = |key, n| {
            let f = field(key).unwrap();
            let rule = |w: &Warning| w.text(false).split(" (").next().unwrap().to_owned();
            let w = f.warnings(&Value::Num(n), &z.into(), &info().into());
            w.iter().map(rule).collect::<Vec<_>>()
        };
        for key in ["power_off_voltage", "cell_uvp", "cell_uvp_recovery", "cell_ovp_recovery",
            "cell_ovp"] {
            assert_eq!(on_zeros(key, num(key, &z)), [""; 0], "{key}");
        }
        assert_eq!(on_zeros("cell_rcv", 3.5), [""; 0]);
        assert_eq!(on_zeros("cell_rcv", 3.7), ["Breaks the rule RCV < OVP"]);
        assert_eq!(on_zeros("cell_uvp", 3.3), ["Breaks the rule UVP < UVP recovery"]);
        // 19.30 sends them all: the same as frames taken as they stand.
        for (key, v) in [("cell_uvp", "3.3"), ("cell_rcv", "3.7"), ("cell_ovp", "3.4")] {
            let n = v.parse().unwrap();
            assert_eq!(warns_on("v19.30", 19, key, n), warns(key, v), "{key}");
        }
    }

    /// The broken rules as the CLI prints them, without the other value: "UVP < UVP recovery".
    fn broken(name: &str, firmware: u32, key: &str, n: f64) -> Vec<String> {
        let texts = warns_on(name, firmware, key, n).into_iter().map(|w| w.text(false));
        let rule = |t: String| Some(t.strip_prefix("Breaks the rule ")?.split(" (").next()?.into());
        texts.filter_map(rule).collect()
    }

    /// Each rule of the temperatures in both directions, on 19.30: a value that reaches its
    /// partner's warns with the rule, the step beside it does not.
    #[test]
    fn a_temperature_that_contradicts_its_partner_warns() {
        let s = settings();
        for (low, high, step, rule) in [
            ("charge_utp", "charge_utp_recovery", 0.1,
                "charge under-temperature < charge under-temperature recovery"),
            ("charge_utp_recovery", "charge_otp_recovery", 0.1,
                "charge under-temperature recovery < charge over-temperature recovery"),
            ("charge_otp_recovery", "charge_otp", 0.1,
                "charge over-temperature recovery < charge over-temperature"),
            ("discharge_otp_recovery", "discharge_otp", 0.1,
                "discharge over-temperature recovery < discharge over-temperature"),
            ("mos_otp_recovery", "mos_otp", 0.1,
                "MOS over-temperature recovery < MOS over-temperature"),
            ("discharge_utp", "discharge_utp_recovery", 1.0,
                "discharge under-temperature < discharge under-temperature recovery"),
            ("heating_start", "heating_stop", 1.0,
                "heating start temperature < heating stop temperature"),
        ] {
            let (lo, hi) = (num(low, &s), num(high, &s));
            let on = |key, n| broken("v19.30", 19, key, n);
            assert_eq!(on(low, hi), [rule], "{low} = {hi}");
            assert_eq!(on(low, hi + 20.0), [rule], "{low} above {hi}");
            assert_eq!(on(low, hi - step), [""; 0], "{low} just below {hi}");
            assert_eq!(on(high, lo), [rule], "{high} = {lo}");
            assert_eq!(on(high, lo - 20.0), [rule], "{high} below {lo}");
            assert_eq!(on(high, lo + step), [""; 0], "{high} just above {lo}");
        }
    }

    /// The settings' own temperatures break nothing, whichever is written again; what 11.17
    /// does not send (the heater, the cold limits of discharging) is compared with nothing.
    #[test]
    fn own_temperatures_break_no_rule() {
        for (name, firmware) in [("v19.30", 19), ("v11.17", 11)] {
            let s = crate::proto::tests::vector(&format!("{name}-settings"));
            let groups = [TEMPERATURE, HEATING];
            for f in FIELDS.iter().filter(|f| groups.contains(&f.group) && f.write.is_some()) {
                let n = num(f.key, &s);
                assert_eq!(broken(name, firmware, f.key, n), [""; 0], "{name} {}", f.key);
            }
        }
        for key in ["heating_start", "heating_stop", "discharge_utp", "discharge_utp_recovery"] {
            for n in [-40.0, 0.0, 60.0] {
                assert_eq!(broken("v11.17", 11, key, n), [""; 0], "{key} = {n}");
            }
        }
        // Those it sends are compared.
        let rule = "charge over-temperature recovery < charge over-temperature";
        assert_eq!(broken("v11.17", 11, "charge_otp_recovery", 95.0), [rule]);
    }

    /// Every place is a setting that can be written, in one rule only and of one group; the
    /// temperatures go by their rows' names, so that the other row is found by the warning.
    #[test]
    fn a_rule_names_settings_of_one_group() {
        let mut seen = std::collections::HashSet::new();
        for rule in RULES {
            let first = field(rule[0].0).unwrap();
            for &(key, name) in rule {
                let f = field(key).unwrap();
                assert!(f.write.is_some() && f.block == Block::Settings && seen.insert(key));
                assert_eq!((f.group, f.unit), (first.group, first.unit), "{key}");
                if f.group != VOLTAGE {
                    assert_eq!(name.0.to_lowercase(), f.label.0.to_lowercase());
                    assert_eq!(name.1.to_lowercase(), f.label.1.to_lowercase());
                }
            }
        }
    }

    /// The rules under a group's title name only what this BMS sends: 11.17 has five of the
    /// voltages, no cold limits of discharging and no heater's.
    #[test]
    fn a_group_has_the_rules_of_what_is_sent() {
        let keys = |name: &str, firmware, group| -> Vec<Vec<&str>> {
            let s = Frame::from(crate::proto::tests::vector(&format!("{name}-settings")))
                .from_device(Ok(crate::proto::Protocol::Jk02_32s { firmware }));
            rules(group, &s).iter().map(|r| r.iter().map(|x| x.0).collect()).collect()
        };
        let volts = ["power_off_voltage", "cell_uvp", "cell_uvp_recovery", "cell_ovp_recovery",
            "cell_ovp"];
        assert_eq!(keys("v11.17", 11, VOLTAGE), [volts]);
        let of = |name, firmware, group| keys(name, firmware, group).concat();
        let charge = ["charge_utp", "charge_utp_recovery", "charge_otp_recovery", "charge_otp"];
        let hot = ["discharge_otp_recovery", "discharge_otp"];
        let mos = ["mos_otp_recovery", "mos_otp"];
        let cold = ["discharge_utp", "discharge_utp_recovery"];
        assert_eq!(of("v11.17", 11, TEMPERATURE), [&charge[..], &hot, &mos].concat());
        assert_eq!(of("v19.30", 19, TEMPERATURE), [&charge[..], &hot, &cold, &mos].concat());
        assert!(keys("v11.17", 11, HEATING).is_empty());
        assert_eq!(of("v19.30", 19, HEATING), ["heating_start", "heating_stop"]);
    }

    /// The warning in Ukrainian names the places in Ukrainian, the voltages' too.
    #[test]
    fn a_broken_rule_is_named_in_either_language() {
        let uk = |key, v| warns(key, v).iter().map(|w| w.text(true)).collect::<Vec<_>>();
        assert_eq!(uk("heating_start", "60"), ["Порушує правило «температура увімкнення підігріву \
            < температура вимкнення підігріву» (інше значення — 0 °C)"]);
        assert_eq!(uk("cell_uvp_recovery", "3.5"), ["Порушує правило «відновлення UVP < \
            відновлення OVP» (інше значення — 3.400 В)"]);
    }

    #[test]
    fn rounding_value_refused() {
        let e = field("logging_period").unwrap().parse("86,400").unwrap_err();
        assert!(e.contains("step"), "{e}");
        assert!(field("heating_start").unwrap().parse("-10.5").is_err());
        assert!(field("cell_ovp").unwrap().parse("3.6005").is_err());
        assert!(field("cell_ovp").unwrap().parse("3.601").is_ok());
        assert!(field("rcv_time").unwrap().parse("0,5").is_ok());
        // Not through parse either.
        assert!(field("logging_period").unwrap().request(&Value::Num(86.4)).is_err());
    }

    #[test]
    fn flag_accepts_only_0_and_1() {
        let f = field("heating").unwrap();
        assert!(f.parse("0.5").is_err() && f.parse("2").is_err());
        assert_eq!(f.parse("1").unwrap(), Value::Num(1.0));
        assert_eq!(f.parse("0").unwrap(), Value::Num(0.0));
        // Every switch, whatever its encoding: the port switch (one byte) and a MOS enable (u32).
        for k in ["heating", "port_switch", "charge_mos_enable"] {
            let f = field(k).unwrap();
            assert!(f.parse("2").is_err(), "{k}");
            assert!(f.request(&Value::Num(2.0)).is_err(), "{k}");
            assert!(f.request(&Value::Num(1.0)).is_ok(), "{k}");
        }
    }

    #[test]
    fn cell_count_warns_above_max_cells() {
        close(num("max_cells", &info()), 16.0);
        assert_eq!(warns("cell_count", "17"), [Warning::AboveMaxCells { max: 16 }]);
        assert_eq!(warns("cell_count", "33"), [Warning::AboveMaxCells { max: 16 }]);
        // Below the least count the board's maximum is no help: the plain range.
        let low = Warning::OutOfRange { lo: 2.0, hi: 16.0, unit: "" };
        assert_eq!(warns("cell_count", "1"), [low]);
        assert!(warns("cell_count", "16").is_empty());
        let mut i = info();
        i[byte(Block::Info, 0x140F)] = 0; // unknown: back to 2–32
        let f = field("cell_count").unwrap();
        assert!(f.warnings(&Value::Num(17.0), &settings().into(), &i.into()).is_empty());
        let w = f.warnings(&Value::Num(33.0), &settings().into(), &i.into());
        assert_eq!(w, [Warning::OutOfRange { lo: 2.0, hi: 32.0, unit: "" }]);
    }

    #[test]
    fn wire_past_cell_count_warns() {
        assert!(warns("wire_resistance_16", "0").is_empty());
        let past = Warning::WireSlotPastCells { cells: 16 };
        assert!(warns("wire_resistance_17", "0").contains(&past));
    }

    /// A warning writes its numbers as the field shows them, with the minus sign of our texts: the
    /// range of every field that has one, and the other value of every rule.
    #[test]
    fn a_warning_has_the_fields_digits_and_minus() {
        let written = |f: &Field, n: f64| {
            let d = if f.scale == 0.001 { 3 } else if f.scale == 0.1 { 1 } else { 0 };
            format!("{n:.d$}").replace('-', "−")
        };
        let mut seen = 0;
        for f in FIELDS {
            let Some((lo, hi)) = f.write.as_ref().and_then(|w| w.range) else { continue };
            let w = Warning::OutOfRange { lo, hi, unit: f.unit };
            let (lo, hi) = (written(f, lo), written(f, hi));
            let en = format!("Outside the range {lo} to {hi} {}", f.unit);
            let uk = format!("Поза межами {lo}…{hi} {}", unit_uk(f.unit));
            assert_eq!([w.text(false), w.text(true)], [en.trim_end(), uk.trim_end()], "{}", f.key);
            seen += 1;
        }
        assert!(seen > 60, "{seen}");
        for rule in RULES {
            for two in rule.windows(2) {
                let f = field(two[0].0).unwrap();
                let (low, high, unit) = (two[0].1, two[1].1, f.unit);
                let w = Warning::Chain { low, high, other: -3.0, unit };
                let other = format!("{} {unit}", written(f, -3.0));
                let rule = format!("{} < {}", low.0, high.0);
                let en = format!("Breaks the rule {rule} (the other value is {other})");
                assert_eq!(w.text(false), en);
                assert!(w.text(true).contains(&format!(" — {} ", written(f, -3.0))), "{en}");
            }
        }
        let w = warns("charge_utp", "-50").iter().map(|w| w.text(false)).collect::<Vec<_>>();
        assert_eq!(w, ["Outside the range −45.0 to 20.0 °C"]);
        // The line of a calibration, beside a battery that is discharged.
        let c = command("current_calibration").unwrap();
        let line = c.compared(&Value::Num(5000.0), Some(&flowing(-5020)), true).unwrap();
        assert_eq!(line, "5000 мА = 5.000 А, зараз −5.020 А");
    }

    #[test]
    fn warning_texts_both_languages() {
        let all = [
            Warning::OutOfRange { lo: 1.2, hi: 4.4, unit: "V" },
            Warning::OutOfRange { lo: 2.0, hi: 32.0, unit: "" },
            Warning::Chain { low: ("RCV", "RCV"), high: ("OVP", "OVP"), other: 3.6, unit: "V" },
            Warning::NotListed { code: 0x1C },
            Warning::AboveMaxCells { max: 16 },
            Warning::WireSlotPastCells { cells: 16 },
            Warning::NotOffered { value: 2 },
            Warning::ZeroPoint { flowing: true },
            Warning::ZeroPoint { flowing: false },
        ];
        for w in all {
            let (en, uk) = (w.text(false), w.text(true));
            assert!(!en.is_empty() && !uk.is_empty(), "{w:?}");
            assert_ne!(en, uk, "{w:?}");
            // Ukrainian is Cyrillic, English has none.
            assert!(uk.chars().any(|c| ('а'..='я').contains(&c)), "{uk}");
            assert!(!en.chars().any(|c| ('а'..='я').contains(&c)), "{en}");
        }
        // The user's wording, units translated.
        let w = Warning::OutOfRange { lo: 1.2, hi: 4.4, unit: "V" };
        assert!(w.text(true).starts_with("Поза межами 1.200…4.400 В"), "{}", w.text(true));
        assert!(w.text(false).contains("1.200 to 4.400 V"), "{}", w.text(false));
        // The settings vector, cell_rcv = 3.7: both languages name the rule and the other side.
        let w = warns("cell_rcv", "3.7");
        let (en, uk) = (w[0].text(false), w[0].text(true));
        assert!(en.contains("RCV < OVP") && uk.contains("RCV < OVP"), "{en} / {uk}");
        assert!(en.contains("3.600 V") && uk.contains("3.600 В"), "{en} / {uk}");
        // The edited value is the upper side (OVP): the other side shown is RCV, the first term
        // of the rule, so the Ukrainian must not call it "the second".
        let w = warns("cell_ovp", "3.4");
        let (en, uk) = (w[0].text(false), w[0].text(true));
        assert!(en.contains("RCV < OVP") && en.contains("3.450 V"), "{en}");
        assert!(uk.contains("RCV < OVP") && uk.contains("3.450 В"), "{uk}");
        assert!(uk.contains("інше значення") && !uk.contains("друге"), "{uk}");
        // The code is named, in the same capitals the CLI used.
        let w = Warning::NotListed { code: 0x1C };
        assert!(w.text(false).contains("0x1C") && w.text(true).contains("0x1C"));
    }

    #[test]
    fn table_never_holds_forbidden_codes() {
        let codes = FIELDS.iter().filter_map(|f| f.write.as_ref().map(|w| w.code));
        for c in codes.chain(COMMANDS.iter().map(|c| c.code)) {
            assert!(!NEVER.contains(&c), "{c:#x}");
        }
        assert!(field("serial").unwrap().request(&Value::Text("x".into())).is_err());
    }

    /// Every Careful and every Service key, both ways: a guard added, dropped or changed in
    /// the table fails here (spec 6, rulings R12 and the Task 4 guard list).
    #[test]
    fn guards_per_spec() {
        let keys = |want: fn(&Guard) -> bool| {
            let has = |f: &&Field| f.write.as_ref().is_some_and(|w| want(&w.guard));
            let mut k: Vec<&str> = FIELDS.iter().filter(has).map(|f| f.key).collect();
            k.sort_unstable();
            k
        };
        let mut careful = [
            // the rule chain and RFV
            "power_off_voltage", "cell_uvp", "soc_0_voltage", "cell_uvp_recovery",
            "cell_ovp_recovery", "soc_100_voltage", "cell_rcv", "cell_ovp", "cell_rfv",
            // MOS and balancer switches, capacity, cell count, the shared port
            "charge_mos_enable", "discharge_mos_enable", "balancer_enable", "nominal_capacity",
            "cell_count", "port_switch",
            // protocol selectors, factory settings
            "can_protocol", "uart1_protocol", "uart2_protocol", "uart3_protocol", "uart4_protocol",
            "current_range", "device_address", "distributor_id",
            // R12, the passcodes
            "bt_name", "manufacturing_date", "disable_temp_sensors", "disable_mos_temp",
            "gps_lock_charge", "gps_lock_discharge", "bt_passcode", "setup_passcode",
        ];
        careful.sort_unstable();
        assert_eq!(keys(|g| matches!(g, Guard::Careful { .. })), careful);
        assert_eq!(keys(|g| matches!(g, Guard::Service { .. })), ["emergency_duration"]);
        let guard = |k: &str| field(k).unwrap().write.as_ref().unwrap().guard;
        assert_eq!(guard("balance_trigger_delta"), Guard::Normal);
        // A Service field says what it does, as a Careful one (ruling P12).
        let Guard::Service { why } = guard("emergency_duration") else { unreachable!() };
        assert!(why.0.starts_with("Writing this value arms the emergency start"), "{}", why.0);
        assert!(why.1.starts_with("Запис цього значення одразу вмикає аварійний пуск"));
    }

    #[test]
    fn manufacturing_date_is_six_digits() {
        let f = field("manufacturing_date").unwrap();
        assert_eq!(&req("manufacturing_date", "251220")[4..12], b"\x9E\x06251220");
        for s in ["2512", "2512201", "20251220", "25-12-20", "25122O", " 51220"] {
            assert!(f.parse(s).is_err(), "{s}");
            assert!(f.request(&Value::Text(s.into())).is_err(), "{s}");
        }
    }

    /// A field read from a frame of another block is a bug: caught in debug builds.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "read from a frame of type 2")]
    fn read_checks_the_block() {
        field("cell_ovp").unwrap().read(&telemetry());
    }

    /// A write is `verified` once its encoding was exercised on a device (bench, V19.30,
    /// 2026-12-20): 0x06, 0x23, 0x2B, 0x37 and 0xA2 accepted and read back; 0x30 accepted with
    /// the value it already had; 0x13 refused as out of range. Flip a flag only with such a run,
    /// and list its code here.
    #[test]
    fn verified_writes_are_the_benched_ones() {
        let mut codes: Vec<u8> = FIELDS
            .iter()
            .filter_map(|f| f.write.as_ref())
            .filter(|w| w.verified)
            .map(|w| w.code)
            .collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes, [0x06, 0x13, 0x23, 0x2B, 0x30, 0x37, 0xA2]);
        // 0x23 is one code for every wire: all 32 count, not the one that was tried.
        for f in FIELDS.iter().filter(|f| f.key.starts_with("wire_resistance_")) {
            assert!(f.write.as_ref().is_some_and(|w| w.verified), "{}", f.key);
        }
        // 0x6D, 0x6E, 0x6F and 0x70 were sent (2026-12-20, -21): V19.30 answered "not
        // supported", which exercises no encoding.
        let none = "no command is verified yet: 0x6D, 0x6E, 0x6F and 0x70 answered not supported";
        assert!(COMMANDS.iter().all(|c| !c.verified), "{none}");
    }

    /// Typos in the hand-typed table: the codes follow the docs' numbering, the encoding fits
    /// the field's kind, and no code is used twice.
    #[test]
    fn write_table_is_consistent() {
        let mut seen = Vec::new();
        for f in FIELDS {
            let Some(w) = &f.write else { continue };
            // 0x23 is one code per cell.
            let id = match w.enc {
                Enc::WireRes { cell } => (w.code, cell),
                _ => (w.code, u8::MAX),
            };
            assert!(!seen.contains(&id), "{}: code {:#x} used twice", f.key, w.code);
            seen.push(id);
            let ok = match (f.kind, w.enc) {
                (U32, Enc::WireRes { cell }) => f.addr == 0x1088 + 4 * cell as u16,
                (U32, Enc::U32 | Enc::Flag) | (I32, Enc::I32) | (U8, Enc::Byte) => true,
                (I8, Enc::I8) | (U16, Enc::U16) | (Text(_), Enc::Text | Enc::Date) => true,
                (Bit { .. }, Enc::Flag | Enc::Byte) => true,
                _ => false,
            };
            assert!(ok, "{}: {:?} for {:?}", f.key, w.enc, f.kind);
            let set = f.block == Block::Settings;
            let want = match (f.addr, f.kind) {
                (a @ 0x1000..=0x1084, U32 | I32) if set => Some(((a - 0x1000) / 4 + 1) as u8),
                (0x1114, Bit { bit, .. }) if set => Some(0x27 + bit),
                (0x1121, Bit { bit, .. }) if set => Some(0x3C + bit),
                _ => None,
            };
            if let Some(c) = want {
                assert_eq!(w.code, c, "{}", f.key);
            }
        }
    }
}
