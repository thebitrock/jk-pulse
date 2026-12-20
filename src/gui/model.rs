//! What the Overview, Cells and Status pages show, as plain data computed from the frames. No
//! egui in here: the V19.30 vectors test it.

use jkpulse::fields::{Block, FIELDS, Field, Value, field};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Charging,
    Discharging,
    Idle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alarm {
    /// The bit of the alarm word (0x12A0).
    pub bit: u8,
    pub en: &'static str,
    pub uk: &'static str,
    /// Seconds until the protection releases, when the BMS counts them down.
    pub release_s: Option<u32>,
    /// False for a state the register map says is not a fault (bit 4, fully charged).
    pub fault: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Overview {
    pub soc: f64,
    pub flow: Flow,
    pub volts: f64,
    pub amps: f64,
    pub watts: f64,
    /// T1 to T5, then the MOSFET; `None` for an absent sensor.
    pub temps: [Option<f64>; 6],
    pub remaining_ah: f64,
    pub nominal_ah: f64,
    pub cycles: u32,
    pub soh: f64,
    pub charge_mos: bool,
    pub discharge_mos: bool,
    pub balancing: bool,
    /// The pre-discharge (pre-charge of the load) is on.
    pub precharge: bool,
    /// Bulk, Absorption or Float as (English, Ukrainian), only while charging: the byte is 0
    /// (Bulk) whenever float charging is off.
    pub stage: Option<(&'static str, &'static str)>,
    /// The over-current protection the current runs against: the charge one while charging,
    /// the discharge one while discharging (A).
    pub limit_a: Option<f64>,
    /// The cell count of the settings.
    pub cells: u32,
    /// "NCM", "LFP" or "LTO", guessed from the cell OVP (`cell_type`).
    pub cell_type: &'static str,
    /// To full while charging, to empty while discharging.
    pub time_left: Option<Duration>,
    /// The set alarms that are faults; `alarms(t)` has every set bit.
    pub alarms: Vec<Alarm>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// The cell's number as the pack counts it, from 1.
    pub n: usize,
    pub volts: f64,
    /// From the average, in whole millivolts.
    pub dev_mv: f64,
    pub lead_mohm: f64,
    /// The lead's resistance alarm (its bit of 0x128C).
    pub lead_fault: bool,
    pub is_min: bool,
    pub is_max: bool,
}

/// Which way the BMS balances (`balance_state`). The app marks the cell being worked on: the
/// highest one (`is_max`) for state 1, the lowest one (`is_min`) for state 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Balance {
    Off,
    /// State 1: the highest cell is being discharged.
    MaxDischarging,
    /// State 2: the lowest cell is being charged.
    MinCharging,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cells {
    pub cells: Vec<Cell>,
    pub avg: f64,
    pub spread_mv: f64,
    /// The deviation bars' end: at least 6 mV, else the largest deviation rounded up.
    pub scale_mv: f64,
    /// `balance != Balance::Off`.
    pub balancing: bool,
    pub balance: Balance,
    /// The balancing current (`balance_current`), signed as the BMS reports it.
    pub balance_a: f64,
}

/// A frame's number by its table key; the keys are the table's, so a wrong one is a bug.
fn num(f: &[u8; 300], key: &str) -> f64 {
    match field(key).unwrap_or_else(|| panic!("no field {key}")).read(f) {
        Value::Num(n) => n,
        Value::Text(_) => panic!("{key} is text"),
    }
}

/// A temperature; `None` for an absent sensor (raw -2000 or less, shown as -200.0 °C).
fn temp(t: &[u8; 300], key: &str) -> Option<f64> {
    Some(num(t, key)).filter(|&c| c > -200.0)
}

/// Hours to charge or discharge the capacity left at `amps`; `None` when idle or when there is
/// nothing to wait for (at or past full, or empty).
fn time_left(flow: Flow, amps: f64, remaining: f64, nominal: f64) -> Option<Duration> {
    let hours = match flow {
        Flow::Charging => (nominal - remaining) / amps,
        Flow::Discharging => remaining / -amps,
        Flow::Idle => return None,
    };
    (hours.is_finite() && hours > 0.0).then(|| Duration::from_secs_f64(hours * 3600.0))
}

/// `balance_state`: 1 and 2 as the app reads them; 0 and any state the map does not describe
/// are Off. Both pages take it from here, so they agree.
fn balance(t: &[u8; 300]) -> Balance {
    match num(t, "balance_state") as u32 {
        1 => Balance::MaxDischarging,
        2 => Balance::MinCharging,
        _ => Balance::Off,
    }
}

/// The cell chemistry guessed from the cell OVP, as the app does: above 3.8 V NCM, from 3.0 V
/// LFP, below that LTO. A guess: a user may set any OVP.
fn cell_type(ovp: f64) -> &'static str {
    match ovp {
        v if v > 3.8 => "NCM",
        v if v >= 3.0 => "LFP",
        _ => "LTO",
    }
}

/// A frame's text by its table key (as `num`).
fn text(f: &[u8; 300], key: &str) -> String {
    match field(key).unwrap_or_else(|| panic!("no field {key}")).read(f) {
        Value::Text(t) => t,
        Value::Num(_) => panic!("{key} is a number"),
    }
}

/// The model, hardware and firmware versions of a device info frame.
pub fn versions(info: &[u8; 300]) -> [String; 3] {
    ["model", "hardware_version", "firmware_version"].map(|k| text(info, k))
}

pub fn overview(t: &[u8; 300], s: &[u8; 300]) -> Overview {
    let amps = num(t, "pack_current");
    let flow = match amps {
        a if a.abs() <= 0.1 => Flow::Idle,
        a if a > 0.0 => Flow::Charging,
        _ => Flow::Discharging,
    };
    let (remaining_ah, nominal_ah) = (num(t, "remaining_capacity"), num(s, "nominal_capacity"));
    Overview {
        soc: num(t, "soc"),
        flow,
        volts: num(t, "pack_voltage"),
        amps,
        watts: num(t, "pack_power"),
        temps: [
            "temperature_1",
            "temperature_2",
            "temperature_3",
            "temperature_4",
            "temperature_5",
            "mos_temperature",
        ]
        .map(|k| temp(t, k)),
        remaining_ah,
        nominal_ah,
        cycles: num(t, "cycle_count") as u32,
        soh: num(t, "soh"),
        charge_mos: num(t, "charge_mos_on") != 0.0,
        discharge_mos: num(t, "discharge_mos_on") != 0.0,
        balancing: balance(t) != Balance::Off,
        precharge: num(t, "precharge_on") != 0.0,
        stage: match num(t, "charge_stage") as u32 {
            0 => Some(("Bulk", "Основний")),
            1 => Some(("Absorption", "Насичення")),
            2 => Some(("Float", "Підтримка")),
            _ => None,
        }
        .filter(|_| flow == Flow::Charging),
        limit_a: match flow {
            Flow::Charging => Some(num(s, "charge_ocp")),
            Flow::Discharging => Some(num(s, "discharge_ocp")),
            Flow::Idle => None,
        },
        cells: num(s, "cell_count") as u32,
        cell_type: cell_type(num(s, "cell_ovp")),
        time_left: time_left(flow, amps, remaining_ah, nominal_ah),
        alarms: alarms(t).into_iter().filter(|a| a.fault).collect(),
    }
}

pub fn cells(t: &[u8; 300]) -> Cells {
    let mask = num(t, "cell_mask") as u32;
    let (min_i, max_i) = (num(t, "cell_min_index") as usize, num(t, "cell_max_index") as usize);
    let faults = num(t, "lead_resistance_alarms") as u32;
    let mut cells: Vec<Cell> = (0..32usize)
        .filter(|i| mask >> i & 1 == 1)
        .map(|i| Cell {
            n: i + 1,
            volts: num(t, &format!("cell_{:02}", i + 1)),
            dev_mv: 0.0,
            lead_mohm: num(t, &format!("lead_resistance_{:02}", i + 1)),
            lead_fault: faults >> i & 1 == 1,
            is_min: i == min_i,
            is_max: i == max_i,
        })
        .collect();
    // The BMS's average; a frame without one (0) gets the mean of the present cells.
    let mut avg = num(t, "cell_average");
    if avg == 0.0 && !cells.is_empty() {
        avg = cells.iter().map(|c| c.volts).sum::<f64>() / cells.len() as f64;
    }
    let mv = |v: f64| (v * 1000.0).round();
    for c in &mut cells {
        c.dev_mv = mv(c.volts) - mv(avg);
    }
    let widest = cells.iter().map(|c| c.dev_mv.abs()).fold(0.0, f64::max);
    let balance = balance(t);
    Cells {
        cells,
        avg,
        spread_mv: mv(num(t, "cell_delta")),
        scale_mv: widest.ceil().max(6.0),
        balancing: balance != Balance::Off,
        balance,
        balance_a: num(t, "balance_current"),
    }
}

/// The 0x12A0 alarm word's bits (`register-map.md` 3), English and Ukrainian, by bit number;
/// 29 to 31 are not described, but a set one is shown all the same.
const ALARMS: [(&str, &str); 32] = [
    ("Balance-wire resistance abnormal", "Опір балансувального дроту поза нормою"),
    ("MOSFET over-temperature", "Перегрів MOSFET"),
    ("Cell count differs from the settings", "Кількість комірок не збігається з налаштуванням"),
    ("Current sensor fault", "Несправність датчика струму"),
    ("Fully charged", "Повністю заряджено"),
    ("Battery over-voltage", "Перенапруга батареї"),
    ("Charge over-current", "Перевищення струму заряду"),
    ("Charge short circuit", "Коротке замикання під час заряду"),
    ("Charge over-temperature", "Перегрів під час заряду"),
    ("Charge under-temperature", "Занадто холодно для заряду"),
    ("CPUAUX fault", "Збій CPUAUX"),
    ("Cell under-voltage", "Низька напруга комірки"),
    ("Battery under-voltage", "Низька напруга батареї"),
    ("Discharge over-current", "Перевищення струму розряду"),
    ("Discharge short circuit", "Коротке замикання під час розряду"),
    ("Discharge over-temperature", "Перегрів під час розряду"),
    ("Charge MOS fault", "Несправність MOS заряду"),
    ("Discharge MOS fault", "Несправність MOS розряду"),
    ("GPS disconnected", "GPS від'єднано"),
    ("Setup passcode is still the factory one", "Пароль налаштувань досі заводський"),
    ("Discharge turn-on failed", "Не вдалося увімкнути розряд"),
    ("Battery over-temperature warning", "Попередження: перегрів батареї"),
    ("Temperature sensor fault", "Несправність датчика температури"),
    ("Parallel limiter module fault", "Несправність модуля паралельного обмежувача"),
    ("Short-circuit protection failed to release", "Не вдалося зняти захист від КЗ"),
    ("Discharge over-current, level 2", "Перевищення струму розряду, рівень 2"),
    ("Discharge over-current, level 3", "Перевищення струму розряду, рівень 3"),
    ("Discharge under-temperature warning", "Попередження: занадто холодно для розряду"),
    ("GPS remote lock", "Віддалене блокування через GPS"),
    ("Alarm bit 29 (not described)", "Біт тривоги 29 (не описаний)"),
    ("Alarm bit 30 (not described)", "Біт тривоги 30 (не описаний)"),
    ("Alarm bit 31 (not described)", "Біт тривоги 31 (не описаний)"),
];

/// The telemetry field that counts down to the release of an alarm's protection
/// (the app's status tab, inventory 1.5).
fn release_key(bit: usize) -> Option<&'static str> {
    Some(match bit {
        4 => "ovp_release",
        6 => "charge_ocp_release",
        7 => "charge_scp_release",
        11 => "uvp_release",
        13 | 25 | 26 => "discharge_ocp_release",
        14 => "discharge_scp_release",
        _ => return None,
    })
}

/// Bits `register-map.md` describes as a state, not a fault: 4 "Battery fully charged".
/// (Bit 19, the factory passcode, is advice but not called a state there: it stays a fault.)
const STATES: [usize; 1] = [4];

/// The alarms that are set, by bit, states included (`Alarm::fault`); a countdown shows only
/// while it runs (not 0).
pub fn alarms(t: &[u8; 300]) -> Vec<Alarm> {
    let word = num(t, "alarms") as u32;
    ALARMS
        .iter()
        .enumerate()
        .filter(|&(bit, _)| word >> bit & 1 == 1)
        .map(|(bit, &(en, uk))| Alarm {
            bit: bit as u8,
            en,
            uk,
            release_s: release_key(bit).map(|k| num(t, k) as u32).filter(|&s| s > 0),
            fault: !STATES.contains(&bit),
        })
        .collect()
}

/// The telemetry fields in table order with their shown values ("NA" for an absent sensor),
/// without the `Cells` group: the Cells page shows those.
pub fn status_rows(t: &[u8; 300]) -> Vec<(&'static Field, String)> {
    let rows = FIELDS.iter().filter(|f| f.block == Block::Telemetry && f.group != "Cells");
    rows.map(|f| (f, f.show(t, false))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkpulse::fields::byte;

    const T: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-telemetry.bin");
    const S: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-settings.bin");

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} is not {b}");
    }

    /// A copy of the telemetry vector with `key`'s bytes replaced.
    fn with(t: &[u8; 300], key: &str, le: &[u8]) -> [u8; 300] {
        let f = field(key).unwrap();
        let b = byte(f.block, f.addr);
        let mut c = *t;
        c[b..b + le.len()].copy_from_slice(le);
        c
    }

    fn amps(ma: i32) -> [u8; 300] {
        with(T, "pack_current", &ma.to_le_bytes())
    }

    #[test]
    fn overview_of_vector() {
        let o = overview(T, S);
        close(o.soc, 98.0);
        assert_eq!(o.flow, Flow::Idle);
        close(o.volts, 53.229);
        close(o.amps, 0.0);
        assert_eq!(o.temps[0], Some(20.0));
        assert_eq!(o.temps[5], Some(21.4));
        assert!(o.temps.iter().all(Option::is_some));
        close(o.nominal_ah, 100.0);
        close(o.remaining_ah, 98.251);
        assert_eq!((o.cycles, o.soh), (2, 100.0));
        assert!(o.charge_mos && o.discharge_mos && !o.balancing && !o.precharge);
        // Idle: no stage (the byte says Bulk) and no limit to run against.
        assert_eq!((o.stage, o.limit_a), (None, None));
        assert_eq!((o.cells, o.cell_type), (16, "LFP"));
        assert_eq!(o.time_left, None);
        assert!(o.alarms.is_empty());
    }

    #[test]
    fn flow_and_time_left() {
        let secs = |t: &[u8; 300]| overview(t, S).time_left.map(|d| d.as_secs_f64());
        // 0.1 A is still idle; a hair more is not.
        assert_eq!(overview(&amps(100), S).flow, Flow::Idle);
        assert_eq!(overview(&amps(-100), S).flow, Flow::Idle);
        assert_eq!(overview(&amps(101), S).flow, Flow::Charging);
        assert_eq!(overview(&amps(-101), S).flow, Flow::Discharging);
        assert_eq!(secs(&amps(100)), None);
        // Charging: (100 - 98.251) Ah at 10 A; discharging: 98.251 Ah at 20 A.
        close(secs(&amps(10_000)).unwrap(), 1.749 / 10.0 * 3600.0);
        close(secs(&amps(-20_000)).unwrap(), 98.251 / 20.0 * 3600.0);
        // Already at or above the nominal capacity: nothing left to fill.
        let full = with(&amps(10_000), "remaining_capacity", &100_000i32.to_le_bytes());
        assert_eq!(secs(&full), None);
        let empty = with(&amps(-10_000), "remaining_capacity", &0i32.to_le_bytes());
        assert_eq!(secs(&empty), None);
    }

    #[test]
    fn overview_reads_balancing_and_stage() {
        let t = with(T, "balance_state", &[2]);
        assert!(overview(&t, S).balancing);
        assert!(cells(&t).balancing);
        // A state the map does not describe: neither page says balancing.
        let t = with(T, "balance_state", &[3]);
        assert!(!overview(&t, S).balancing && !cells(&t).balancing);
        // The stage only while charging.
        let t = with(&amps(10_000), "charge_stage", &[0]);
        assert_eq!(overview(&t, S).stage, Some(("Bulk", "Основний")));
        let t = with(&amps(10_000), "charge_stage", &[1]);
        assert_eq!(overview(&t, S).stage, Some(("Absorption", "Насичення")));
        let t = with(&amps(10_000), "charge_stage", &[2]);
        assert_eq!(overview(&t, S).stage, Some(("Float", "Підтримка")));
        let t = with(&amps(10_000), "charge_stage", &[9]);
        assert_eq!(overview(&t, S).stage, None);
        let t = with(&amps(-10_000), "charge_stage", &[1]);
        assert_eq!(overview(&t, S).stage, None);
        let t = with(T, "precharge_on", &[1]);
        assert!(overview(&t, S).precharge);
    }

    #[test]
    fn current_limits_cell_type_and_versions() {
        // The settings vector: charge OCP 80 A, discharge OCP 100 A, cell OVP 3.6 V.
        assert_eq!(overview(&amps(10_000), S).limit_a, Some(80.0));
        assert_eq!(overview(&amps(-10_000), S).limit_a, Some(100.0));
        let ovp = |mv: u32| overview(T, &with(S, "cell_ovp", &mv.to_le_bytes())).cell_type;
        assert_eq!([ovp(4200), ovp(3801), ovp(3800), ovp(3000), ovp(2999)],
            ["NCM", "NCM", "LFP", "LFP", "LTO"]);
        const I: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-info.bin");
        assert_eq!(versions(I), ["JK-PB2A16S20P", "19A", "19.30"]);
    }

    #[test]
    fn cells_of_vector() {
        let c = cells(T);
        assert_eq!(c.cells.len(), 16);
        close(c.avg, 3.327);
        close(c.spread_mv, 2.0);
        close(c.scale_mv, 6.0);
        assert!(!c.balancing);
        assert_eq!(c.balance, Balance::Off);
        close(c.balance_a, 0.0);
        assert!(c.cells.iter().all(|c| !c.lead_fault));
        let one = &c.cells[0];
        assert_eq!(one.n, 1);
        close(one.volts, 3.326);
        close(one.dev_mv, -1.0);
        close(one.lead_mohm, 65.0);
        // The vector's indexes: lowest 0, highest 7 (numbers #1 and #8).
        let min: Vec<_> = c.cells.iter().filter(|c| c.is_min).map(|c| c.n).collect();
        let max: Vec<_> = c.cells.iter().filter(|c| c.is_max).map(|c| c.n).collect();
        assert_eq!((min, max), (vec![1], vec![8]));
        close(c.cells[7].dev_mv, 1.0);
    }

    #[test]
    fn cells_lead_fault_and_balance() {
        // Bit 2 of 0x128C: cell 3's lead. 1.5 A of balancing, direction by the state.
        let t = with(T, "lead_resistance_alarms", &0b100u32.to_le_bytes());
        let t = with(&t, "balance_current", &1500i16.to_le_bytes());
        let t = with(&t, "balance_state", &[1]);
        let c = cells(&t);
        let flagged: Vec<_> = c.cells.iter().filter(|c| c.lead_fault).map(|c| c.n).collect();
        assert_eq!(flagged, [3]);
        close(c.balance_a, 1.5);
        assert_eq!((c.balance, c.balancing), (Balance::MaxDischarging, true));
        let t = with(&t, "balance_state", &[2]);
        assert_eq!(cells(&t).balance, Balance::MinCharging);
        // A fault bit of a cell that is not in the mask shows nowhere.
        let t = with(&t, "cell_mask", &0b011u32.to_le_bytes());
        assert!(cells(&t).cells.iter().all(|c| !c.lead_fault));
    }

    #[test]
    fn cells_only_in_mask_and_scale_follows_deviation() {
        // Cells 1 and 3 only; cell 3 is 13 mV above the average.
        let t = with(T, "cell_mask", &0b101u32.to_le_bytes());
        let t = with(&t, "cell_03", &3340u16.to_le_bytes());
        let c = cells(&t);
        assert_eq!(c.cells.iter().map(|c| c.n).collect::<Vec<_>>(), [1, 3]);
        close(c.cells[1].dev_mv, 13.0);
        close(c.scale_mv, 13.0);
        // A BMS that sends no average: the mean of the present cells stands in for it.
        let t = with(&t, "cell_average", &0u16.to_le_bytes());
        close(cells(&t).avg, (3.326 + 3.340) / 2.0);
    }

    #[test]
    fn absent_sensor_is_none() {
        let t = with(T, "temperature_3", &(-2000i16).to_le_bytes());
        let t = with(&t, "temperature_4", &(-1999i16).to_le_bytes());
        let o = overview(&t, S);
        assert_eq!(o.temps[2], None);
        assert_eq!(o.temps[3], Some(-199.9)); // one step above the absent mark is a reading
        let row = |key: &str| {
            status_rows(&t).into_iter().find(|(f, _)| f.key == key).unwrap().1
        };
        assert_eq!(row("temperature_3"), "NA");
        assert_eq!(row("temperature_4"), "-199.9 °C");
    }

    #[test]
    fn alarm_bits_named_with_countdown() {
        let t = with(T, "alarms", &(1u32 << 4).to_le_bytes());
        let t = with(&t, "ovp_release", &30u16.to_le_bytes());
        let a = alarms(&t);
        assert_eq!(a.len(), 1);
        assert_eq!((a[0].bit, a[0].release_s), (4, Some(30)));
        assert!(!a[0].en.is_empty() && !a[0].uk.is_empty());
    }

    #[test]
    fn fully_charged_is_not_a_fault() {
        let t = with(T, "alarms", &(1u32 << 4).to_le_bytes());
        let a = alarms(&t);
        assert_eq!((a.len(), a[0].bit, a[0].fault), (1, 4, false));
        assert!(overview(&t, S).alarms.is_empty());
        // With a real fault beside it: both in `alarms`, only the fault in the overview.
        let t = with(T, "alarms", &(1u32 << 4 | 1 << 5).to_le_bytes());
        let both: Vec<_> = alarms(&t).iter().map(|a| (a.bit, a.fault)).collect();
        assert_eq!(both, [(4, false), (5, true)]);
        let o: Vec<_> = overview(&t, S).alarms.iter().map(|a| a.bit).collect();
        assert_eq!(o, [5]);
    }

    #[test]
    fn alarm_countdown_registers() {
        // Each protection bit reads its own register; bits with none, or an idle one, give None.
        let word = |bits: &[u32]| bits.iter().fold(0u32, |w, b| w | 1 << b).to_le_bytes();
        let mut t = with(T, "alarms", &word(&[0, 4, 6, 7, 11, 13, 14, 25, 26]));
        for (key, s) in [
            ("ovp_release", 1u16),
            ("charge_ocp_release", 2),
            ("charge_scp_release", 3),
            ("uvp_release", 4),
            ("discharge_ocp_release", 5),
            ("discharge_scp_release", 6),
        ] {
            t = with(&t, key, &s.to_le_bytes());
        }
        let got: Vec<_> = alarms(&t).iter().map(|a| (a.bit, a.release_s)).collect();
        let want = [
            (0, None),
            (4, Some(1)),
            (6, Some(2)),
            (7, Some(3)),
            (11, Some(4)),
            (13, Some(5)),
            (14, Some(6)),
            (25, Some(5)),
            (26, Some(5)),
        ];
        assert_eq!(got, want);
        // A countdown at 0 is no countdown.
        let t = with(&t, "ovp_release", &0u16.to_le_bytes());
        assert_eq!(alarms(&t)[1].release_s, None);
    }

    #[test]
    fn every_alarm_bit_has_both_names() {
        let t = with(T, "alarms", &u32::MAX.to_le_bytes());
        let a = alarms(&t);
        assert_eq!(a.iter().map(|a| a.bit).collect::<Vec<_>>(), (0..32).collect::<Vec<_>>());
        for x in &a {
            assert!(!x.en.is_empty() && !x.uk.is_empty() && x.en != x.uk, "bit {}", x.bit);
            assert_eq!(x.fault, x.bit != 4, "bit {}", x.bit);
        }
    }

    #[test]
    fn status_rows_are_the_telemetry_fields_in_order() {
        let rows = status_rows(T);
        let keys: Vec<_> = rows.iter().map(|(f, _)| f.key).collect();
        let want: Vec<_> = FIELDS
            .iter()
            .filter(|f| f.block == Block::Telemetry && f.group != "Cells")
            .map(|f| f.key)
            .collect();
        assert_eq!(keys, want);
        assert_eq!(keys[0], "pack_voltage");
        let soc = rows.iter().find(|(f, _)| f.key == "soc").unwrap();
        assert_eq!(soc.1, "98 %");
    }

    #[test]
    fn status_rows_skip_cells() {
        let keys: Vec<_> = status_rows(T).iter().map(|(f, _)| f.key).collect();
        assert!(keys.iter().all(|k| !k.starts_with("cell_") && !k.starts_with("lead_resistance_")));
        assert!(status_rows(T).iter().all(|(f, _)| f.group != "Cells"));
        // The sensors stay: the NA test reads its row here.
        assert!(keys.contains(&"temperature_3"));
    }
}
