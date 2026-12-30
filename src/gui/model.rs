//! What the Overview, Cells and Status pages show, as plain data computed from the frames. No
//! egui in here: the V19.30 vectors test it.

use super::device::local;
use super::i18n::{Lang, signed};
use jkpulse::fields::{Block, CLOCK_EPOCH, FIELDS, Field, Value, field};
use jkpulse::frame::Frame;
use jkpulse::hub::{Device, LinkState};
use jkpulse::proto::Protocol;
use jkpulse::values::{CHARGE_STAGES, extremes};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Charging,
    Discharging,
    Idle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alarm {
    /// The alarm word's address (0x12A0 or 0x12C2) and the bit of it.
    pub addr: u16,
    pub bit: u8,
    /// The library's name (`values::ALARMS`, `USER_ALARMS_2`), "bit 9" for a bit without one.
    pub en: String,
    pub uk: String,
    /// Seconds until the protection releases, when the BMS counts them down.
    pub release_s: Option<u32>,
    /// False for a state the register map says is not a fault (bit 4, fully charged).
    pub fault: bool,
}

/// `None` in a reading: this BMS does not send it (`Frame::reports`); the page has «—» there.
#[derive(Debug, Clone, PartialEq)]
pub struct Overview {
    /// `None` (a JK04 balancer): the page is about the cells instead of the charge.
    pub soc: Option<f64>,
    pub flow: Option<Flow>,
    pub volts: Option<f64>,
    pub amps: Option<f64>,
    pub watts: Option<f64>,
    /// T1 to T5, then the MOSFET; `Some(None)` for a sensor that is not connected.
    pub temps: [Option<Option<f64>>; 6],
    pub remaining_ah: Option<f64>,
    /// What counts as full: the capacity the BMS measured, else the setting.
    pub full_ah: Option<f64>,
    /// The setting.
    pub nominal_ah: Option<f64>,
    pub cycles: Option<u32>,
    pub soh: Option<f64>,
    pub charge_mos: Option<bool>,
    pub discharge_mos: Option<bool>,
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
    pub cells: Option<u32>,
    /// "NCM", "LFP" or "LTO", guessed from the cell OVP (`cell_type`).
    pub cell_type: Option<&'static str>,
    /// To full while charging, to empty while discharging.
    pub time_left: Option<Duration>,
    /// The set alarms that are faults; `alarms(t)` has every set bit.
    pub alarms: Option<Vec<Alarm>>,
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
    /// The lowest and the highest by the voltages shown (`values::extremes`).
    pub is_min: bool,
    pub is_max: bool,
}

/// Which way the BMS balances (`balance_state`), as `values::BALANCE_STATES` names it. The app
/// marks the cell being worked on: the highest one (`is_max`) for state 1, the lowest one
/// (`is_min`) for state 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Balance {
    Off,
    /// State 1: the highest cell is being discharged.
    MaxDischarging,
    /// State 2: the lowest cell is being charged.
    MinCharging,
    /// State 3: balancing, which way not said.
    On,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cells {
    pub cells: Vec<Cell>,
    pub avg: f64,
    /// As the BMS sends it (the balancer works by it): it may differ by a few mV from the highest
    /// less the lowest of `cells`.
    pub spread_mv: f64,
    /// The deviation bars' end: at least 6 mV, else the largest deviation rounded up.
    pub scale_mv: f64,
    /// `balance != Balance::Off`.
    pub balancing: bool,
    pub balance: Balance,
    /// The balancer is switched off (`balancer_enable` 0) and does not work: "off", not "idle".
    /// False while it balances all the same, and when the switch is not known.
    pub balancer_off: bool,
    /// The balancing current (`balance_current`), signed as the BMS reports it.
    pub balance_a: f64,
}

impl Cells {
    /// The balancing current in words, with its sign: one wording for every page.
    pub fn balance_amps(&self, l: Lang) -> String {
        format!("{} {}", signed(self.balance_a, 2), l.unit("A"))
    }
}

/// A frame's number by its table key; the keys are the table's, so a wrong one is a bug.
fn num(f: &[u8; 300], key: &str) -> f64 {
    match field(key).unwrap_or_else(|| panic!("no field {key}")).read(f) {
        Value::Num(n) => n,
        Value::Text(_) => panic!("{key} is text"),
    }
}

/// `num`, if the BMS that sent `f` sends `key` at all: what it does not send reads as 0.
pub(super) fn sent(f: &Frame, key: &str) -> Option<f64> {
    let k = field(key).unwrap_or_else(|| panic!("no field {key}"));
    f.reports(k).then(|| num(f, key))
}

/// A temperature, if sent; `Some(None)` for an absent sensor (raw -2000 or less, shown as
/// -200.0 °C).
fn temp(t: &Frame, key: &str) -> Option<Option<f64>> {
    sent(t, key).map(|c| Some(c).filter(|&c| c > -200.0))
}

/// Hours to charge or discharge the capacity left at `amps`; `None` when idle or when there is
/// nothing to wait for (at or past full, or empty).
fn time_left(flow: Flow, amps: f64, remaining: f64, full: f64) -> Option<Duration> {
    let hours = match flow {
        Flow::Charging => (full - remaining) / amps,
        Flow::Discharging => remaining / -amps,
        Flow::Idle => return None,
    };
    (hours.is_finite() && hours > 0.0).then(|| Duration::from_secs_f64(hours * 3600.0))
}

/// `balance_state` as the library's list names it (`values::BALANCE_STATES`, the test
/// `balance_follows_the_library`); 0 and any state it does not name are Off. Both pages take it
/// from here, so they agree.
fn balance(t: &[u8; 300]) -> Balance {
    match num(t, "balance_state") as u32 {
        1 => Balance::MaxDischarging,
        2 => Balance::MinCharging,
        3 => Balance::On,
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

/// The protocol's name for a BMS that speaks an older one, said by its model; `None` for the
/// usual one, and for an unknown one (it has no name).
pub fn older(info: &Frame) -> Option<String> {
    match info.protocol()?.ok()? {
        Protocol::Jk02_32s { .. } => None,
        p => Some(p.to_string()),
    }
}

/// Which way the pack runs, by its current: `None` when the BMS sends none.
pub fn flow(t: &Frame) -> Option<Flow> {
    sent(t, "pack_current").map(|a| match a {
        a if a.abs() <= 0.1 => Flow::Idle,
        a if a > 0.0 => Flow::Charging,
        _ => Flow::Discharging,
    })
}

pub fn overview(t: &Frame, s: &Frame) -> Overview {
    let flow = flow(t);
    let amps = sent(t, "pack_current");
    let remaining_ah = sent(t, "remaining_capacity");
    let nominal_ah = sent(s, "nominal_capacity");
    // A worn battery is full below its setting. The JK app counts with the setting.
    let full_ah = sent(t, "full_charge_capacity").filter(|&ah| ah > 0.0).or(nominal_ah);
    let stage = sent(t, "charge_stage");
    let left = || time_left(flow?, amps?, remaining_ah?, full_ah?);
    Overview {
        soc: sent(t, "soc"),
        flow,
        volts: sent(t, "pack_voltage"),
        amps,
        watts: sent(t, "pack_power"),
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
        full_ah,
        nominal_ah,
        cycles: sent(t, "cycle_count").map(|n| n as u32),
        soh: sent(t, "soh"),
        charge_mos: sent(t, "charge_mos_on").map(|n| n != 0.0),
        discharge_mos: sent(t, "discharge_mos_on").map(|n| n != 0.0),
        balancing: balance(t) != Balance::Off,
        precharge: sent(t, "precharge_on").is_some_and(|n| n != 0.0),
        stage: CHARGE_STAGES
            .iter()
            .find(|s| Some(s.0 as f64) == stage)
            .map(|s| (s.1, s.2))
            .filter(|_| flow == Some(Flow::Charging)),
        limit_a: match flow {
            Some(Flow::Charging) => sent(s, "charge_ocp"),
            Some(Flow::Discharging) => sent(s, "discharge_ocp"),
            Some(Flow::Idle) | None => None,
        },
        cells: sent(s, "cell_count").map(|n| n as u32),
        cell_type: sent(s, "cell_ovp").map(cell_type),
        time_left: left(),
        alarms: alarms(t).map(|a| a.into_iter().filter(|a| a.fault).collect()),
    }
}

/// The cells the mask names. Every protocol sends what is read of the telemetry here (the test
/// `every_protocol_sends_what_the_cells_page_reads`). The settings, once read, say whether the
/// balancer is switched on.
pub fn cells(t: &Frame, s: Option<&Frame>) -> Cells {
    let mask = num(t, "cell_mask") as u32;
    let ends = extremes(t);
    let faults = num(t, "lead_resistance_alarms") as u32;
    let mut cells: Vec<Cell> = (0..32usize)
        .filter(|i| mask >> i & 1 == 1)
        .map(|i| Cell {
            n: i + 1,
            volts: num(t, &format!("cell_{:02}", i + 1)),
            dev_mv: 0.0,
            lead_mohm: num(t, &format!("lead_resistance_{:02}", i + 1)),
            lead_fault: faults >> i & 1 == 1,
            is_min: ends.is_some_and(|e| e.0 == i),
            is_max: ends.is_some_and(|e| e.1 == i),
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
        balancer_off: balance == Balance::Off
            && s.and_then(|s| sent(s, "balancer_enable")) == Some(0.0),
        balance_a: num(t, "balance_current"),
    }
}

/// The telemetry field that counts down to the release of the protection of a bit of 0x12A0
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

/// Bits of 0x12A0 `register-map.md` describes as a state, not a fault: 4 "Battery fully charged".
/// (Bit 19, the factory passcode, is advice but not called a state there: it stays a fault.)
const STATES: [usize; 1] = [4];

/// The alarms that are set in both alarm words, by bit, states included (`Alarm::fault`); a
/// countdown shows only while it runs (not 0). A fault that both words name alike counts once.
/// `None`: this BMS sends no alarm word, which is not "no alarms".
pub fn alarms(t: &Frame) -> Option<Vec<Alarm>> {
    let words = ["alarms", "user_alarms_2"].map(|key| (key, sent(t, key)));
    if words.iter().all(|w| w.1.is_none()) {
        return None;
    }
    let countdown = |bit| sent(t, release_key(bit)?).map(|s| s as u32).filter(|&s| s > 0);
    let mut all: Vec<Alarm> = Vec::new();
    for (key, word) in words {
        let (f, first) = (field(key)?, key == "alarms");
        let word = word.unwrap_or_default() as u32;
        for bit in (0..32).filter(|b| word >> b & 1 == 1) {
            let name = |uk| f.word(f64::from(1u32 << bit), uk).unwrap_or_default();
            let (en, uk) = (name(false), name(true));
            // In either language, so that the count is the same in both: the sensor's fault of
            // 0x12A0 and its failure of 0x12C2 have one Ukrainian name.
            if all.iter().any(|a| a.en == en || a.uk == uk) {
                continue;
            }
            all.push(Alarm {
                addr: f.addr,
                bit: bit as u8,
                en,
                uk,
                release_s: countdown(bit).filter(|_| first),
                fault: !(first && STATES.contains(&bit)),
            });
        }
    }
    Some(all)
}

/// The faults of battery `d` in its last readings, for its marks: none of one that is off, nor of
/// one whose protocol is not known (no page shows its readings).
pub fn faults(d: &Device) -> Vec<Alarm> {
    let shown = d.state != LinkState::Off && !matches!(d.protocol, Some(Err(_)));
    let all = d.telemetry.as_ref().filter(|_| shown).and_then(alarms);
    all.into_iter().flatten().filter(|a| a.fault).collect()
}

/// The telemetry fields this BMS sends, in table order with their values as the Status page shows
/// them (`value_of`, the uptime and the time to sleep in days, hours and minutes, the BMS's clock
/// as the Device page writes it), without the `Cells` group: the Cells page shows those.
pub fn status_rows(t: &Frame, l: Lang) -> Vec<(&'static Field, String)> {
    let rows = FIELDS.iter().filter(|f| f.block == Block::Telemetry && f.group != "Cells");
    let shown = |f: &Field| match (f.key, f.read(t)) {
        ("run_time" | "sleep_time_left", Value::Num(n)) => {
            l.dur(Duration::from_secs_f64(n.max(0.0)))
        }
        ("rtc", Value::Num(n)) => local(n as i64 + CLOCK_EPOCH as i64),
        _ => value_of(l, f, t),
    };
    rows.filter(|f| t.reports(f)).map(|f| (f, shown(f))).collect()
}

/// A field's value in `frame` as a page's row shows it: a code in words (`Field::text`: "On",
/// "4 — PACE_RS485_Modbus_V1.3", the set bits), else `Field::show` with this language's unit
/// ("NA" for an absent sensor, «немає» in Ukrainian); a text as it is, "—" for an empty one, a
/// passcode masked.
pub fn value_of(l: Lang, f: &Field, frame: &[u8; 300]) -> String {
    match f.read(frame) {
        Value::Num(n) => f
            .text(n, l == Lang::Uk)
            .unwrap_or_else(|| l.shown(&f.show(frame, false), f.unit)),
        Value::Text(t) if t.is_empty() => "—".into(),
        Value::Text(_) => f.show(frame, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkpulse::fields::byte;

    const T: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-telemetry.bin");
    const S: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-settings.bin");

    // The page's functions on plain bytes: a frame of no device, every field sent.
    fn overview(t: &[u8; 300], s: &[u8; 300]) -> Overview {
        super::overview(&Frame::from(*t), &Frame::from(*s))
    }

    fn cells(t: &[u8; 300]) -> Cells {
        super::cells(&Frame::from(*t), None)
    }

    fn alarms(t: &[u8; 300]) -> Vec<Alarm> {
        super::alarms(&Frame::from(*t)).expect("sent")
    }

    fn status_rows(t: &[u8; 300], l: Lang) -> Vec<(&'static Field, String)> {
        super::status_rows(&Frame::from(*t), l)
    }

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
        assert_eq!((o.soc, o.flow), (Some(98.0), Some(Flow::Idle)));
        assert_eq!((o.volts, o.amps), (Some(53.229), Some(0.0)));
        assert_eq!((o.temps[0], o.temps[5]), (Some(Some(20.0)), Some(Some(21.4))));
        assert!(o.temps.iter().all(|t| t.is_some_and(|t| t.is_some())));
        assert_eq!((o.nominal_ah, o.remaining_ah), (Some(100.0), Some(98.251)));
        assert_eq!((o.cycles, o.soh), (Some(2), Some(100.0)));
        assert_eq!((o.charge_mos, o.discharge_mos), (Some(true), Some(true)));
        assert!(!o.balancing && !o.precharge);
        // Idle: no stage (the byte says Bulk) and no limit to run against.
        assert_eq!((o.stage, o.limit_a), (None, None));
        assert_eq!((o.cells, o.cell_type), (Some(16), Some("LFP")));
        assert_eq!(o.time_left, None);
        assert_eq!(o.alarms, Some(vec![]));
    }

    #[test]
    fn flow_and_time_left() {
        let secs = |t: &[u8; 300]| overview(t, S).time_left.map(|d| d.as_secs_f64());
        // 0.1 A is still idle; a hair more is not.
        assert_eq!(overview(&amps(100), S).flow, Some(Flow::Idle));
        assert_eq!(overview(&amps(-100), S).flow, Some(Flow::Idle));
        assert_eq!(overview(&amps(101), S).flow, Some(Flow::Charging));
        assert_eq!(overview(&amps(-101), S).flow, Some(Flow::Discharging));
        assert_eq!(secs(&amps(100)), None);
        // Charging: (100 - 98.251) Ah at 10 A; discharging: 98.251 Ah at 20 A.
        close(secs(&amps(10_000)).unwrap(), 1.749 / 10.0 * 3600.0);
        close(secs(&amps(-20_000)).unwrap(), 98.251 / 20.0 * 3600.0);
        // Already at or above the full capacity: nothing left to fill.
        let full = with(&amps(10_000), "remaining_capacity", &100_000i32.to_le_bytes());
        assert_eq!(secs(&full), None);
        let empty = with(&amps(-10_000), "remaining_capacity", &0i32.to_le_bytes());
        assert_eq!(secs(&empty), None);
    }

    #[test]
    fn a_worn_battery_is_full_at_the_capacity_it_has() {
        // 100 Ah set, 80 Ah measured, 20 A of charge.
        let at = |full: u32, left: i32| {
            let t = with(&amps(20_000), "full_charge_capacity", &full.to_le_bytes());
            overview(&with(&t, "remaining_capacity", &left.to_le_bytes()), S)
        };
        let hours = |o: &Overview| o.time_left.map(|d| d.as_secs_f64() / 3600.0);
        let half = at(80_000, 40_000);
        assert_eq!((half.full_ah, half.nominal_ah), (Some(80.0), Some(100.0)));
        close(hours(&half).unwrap(), 2.0);
        assert_eq!(hours(&at(80_000, 80_000)), None);
        // Nothing measured: the setting, as the JK app counts.
        let unknown = at(0, 40_000);
        assert_eq!(unknown.full_ah, Some(100.0));
        close(hours(&unknown).unwrap(), 3.0);
    }

    #[test]
    fn full_of_the_vectors() {
        use Protocol::{Jk02_24s, Jk02_32s};
        macro_rules! ah {
            ($p:expr, $name:literal) => {{
                let t = *include_bytes!(concat!("../../tests/vectors/", $name, "-telemetry.bin"));
                let s = *include_bytes!(concat!("../../tests/vectors/", $name, "-settings.bin"));
                let [t, s] = [t, s].map(|b| $p.translate(Frame::from(b)).unwrap());
                let o = super::overview(&t, &s);
                (o.remaining_ah, o.full_ah, o.nominal_ah)
            }};
        }
        let same = |left, full| (Some(left), Some(full), Some(full));
        assert_eq!(ah!(Jk02_32s { firmware: 19 }, "v19.30"), same(98.251, 100.0));
        assert_eq!(ah!(Jk02_24s, "jk02_24s-10.07"), same(42.804, 50.0));
        assert_eq!(ah!(Jk02_24s, "jk02_24s-7.1"), same(24.439, 81.0));
        let (left, full, set) = ah!(Jk02_32s { firmware: 11 }, "v11.17");
        assert_eq!((left.map(|n| format!("{n:.1}")), full, set),
            (Some("36.4".into()), Some(60.0), Some(100.0)));
    }

    #[test]
    fn overview_reads_balancing_and_stage() {
        let t = with(T, "balance_state", &[2]);
        assert!(overview(&t, S).balancing);
        assert!(cells(&t).balancing);
        // State 3 balances, which way not said; a state the list does not name: neither page
        // says balancing.
        let t = with(T, "balance_state", &[3]);
        assert!(overview(&t, S).balancing && cells(&t).balancing);
        assert_eq!(cells(&t).balance, Balance::On);
        let t = with(T, "balance_state", &[4]);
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
        let ovp = |mv: u32| overview(T, &with(S, "cell_ovp", &mv.to_le_bytes())).cell_type.unwrap();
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
        // The first of the equal ones.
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

    /// The Cells page and the Overview read 0x12A6 as the library names it, for every named
    /// state (I2 of the Task 11 review).
    #[test]
    fn balance_follows_the_library() {
        let f = field("balance_state").unwrap();
        let means = |b: Balance| match b {
            Balance::Off => "Off",
            Balance::MaxDischarging => "Discharging the highest cell",
            Balance::MinCharging => "Charging the lowest cell",
            Balance::On => "On",
        };
        for (code, en, _) in jkpulse::values::BALANCE_STATES {
            let t = with(T, "balance_state", &[*code as u8]);
            let c = cells(&t);
            assert_eq!(means(c.balance), *en, "state {code}");
            assert_eq!(f.word(*code as f64, false).as_deref(), Some(*en), "state {code}");
            assert_eq!(c.balancing, *code != 0, "state {code}");
            assert_eq!(overview(&t, S).balancing, *code != 0, "state {code}");
        }
    }

    /// Off only when the settings say so and nothing is balanced: what the BMS does wins.
    #[test]
    fn balancer_off_is_its_switch_at_rest() {
        let off = |state: u8, s: Option<[u8; 300]>| {
            let t = Frame::from(with(T, "balance_state", &[state]));
            super::cells(&t, s.map(Frame::from).as_ref()).balancer_off
        };
        let switched = |on: u32| Some(with(S, "balancer_enable", &on.to_le_bytes()));
        assert!(off(0, switched(0)));
        assert!(!off(0, switched(1)) && !off(0, None));
        assert!((1..=3).all(|state| !off(state, switched(0))));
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
        assert_eq!(o.temps[2], Some(None));
        assert_eq!(o.temps[3], Some(Some(-199.9))); // one step above the absent mark is a reading
        let row = |key: &str| {
            status_rows(&t, Lang::En).into_iter().find(|(f, _)| f.key == key).unwrap().1
        };
        assert_eq!(row("temperature_3"), "NA");
        assert_eq!(row("temperature_4"), "\u{2212}199.9 °C");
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
        assert_eq!(overview(&t, S).alarms, Some(vec![]));
        // With a real fault beside it: both in `alarms`, only the fault in the overview.
        let t = with(T, "alarms", &(1u32 << 4 | 1 << 5).to_le_bytes());
        let both: Vec<_> = alarms(&t).iter().map(|a| (a.bit, a.fault)).collect();
        assert_eq!(both, [(4, false), (5, true)]);
        let o: Vec<_> = overview(&t, S).alarms.unwrap().iter().map(|a| a.bit).collect();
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

    /// The second alarm word (0x12C2) counts too: by its own names, "bit 9" for a bit without
    /// one, no countdown (those are of 0x12A0's protections), every bit a fault (its bit 4 is a
    /// low cell, not "Fully charged").
    #[test]
    fn the_second_alarm_word_counts() {
        let t = with(T, "user_alarms_2", &(1u16 << 3 | 1 << 4 | 1 << 9).to_le_bytes());
        let t = with(&t, "ovp_release", &30u16.to_le_bytes());
        let a = alarms(&t);
        let names: Vec<_> = a.iter().map(|a| (a.en.to_string(), a.uk.to_string())).collect();
        let want = [
            ("Cell voltage too high", "Зависока напруга комірки"),
            ("Cell voltage too low", "Занизька напруга комірки"),
            ("bit 9", "біт 9"),
        ];
        assert_eq!(names, want.map(|(en, uk)| (en.to_string(), uk.to_string())));
        assert!(a.iter().all(|a| a.fault && a.release_s.is_none() && a.addr == 0x12C2));
        assert_eq!(overview(&t, S).alarms, Some(a), "the Overview has what Status has");
    }

    /// A fault both words name alike counts once, as 0x12A0 has it (its countdown); the names of
    /// one language are enough, so that the count is the same in both.
    #[test]
    fn a_fault_in_both_words_counts_once() {
        let t = with(T, "alarms", &(1u32 << 6 | 1 << 13 | 1 << 22).to_le_bytes());
        let t = with(&t, "user_alarms_2", &(1u16 << 5 | 1 << 6 | 1 << 7).to_le_bytes());
        let t = with(&t, "charge_ocp_release", &20u16.to_le_bytes());
        let got: Vec<_> = alarms(&t).iter().map(|a| (a.bit, a.release_s)).collect();
        assert_eq!(got, [(6, Some(20)), (13, None), (22, None)]);
        let t = with(&t, "alarms", &0u32.to_le_bytes());
        assert_eq!(alarms(&t).iter().map(|a| a.bit).collect::<Vec<_>>(), [5, 6, 7]);
    }

    #[test]
    fn status_rows_are_the_telemetry_fields_in_order() {
        let rows = status_rows(T, Lang::En);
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

    /// The 0/1 flags read On / Off, the codes and bitmasks in words (M6 of the final review);
    /// plain numbers keep their units.
    #[test]
    fn status_rows_in_words() {
        let row = |t: &[u8; 300], l: Lang, key: &str| {
            status_rows(t, l).into_iter().find(|(f, _)| f.key == key).unwrap().1
        };
        for (key, en, uk) in [
            ("charge_mos_on", "On", "Увімкнено"),
            ("discharge_mos_on", "On", "Увімкнено"),
            ("precharge_on", "Off", "Вимкнено"),
            ("heating_on", "Off", "Вимкнено"),
            ("acc", "On", "Увімкнено"),
            ("special_charger_on", "1 — Plugged in", "1 — Під'єднано"),
            ("alarms", "none", "немає"),
            ("charge_stage", "0 — Bulk", "0 — Основний"),
        ] {
            assert_eq!((row(T, Lang::En, key), row(T, Lang::Uk, key)), (en.into(), uk.into()));
        }
        assert_eq!(row(T, Lang::Uk, "pack_voltage"), "53.229 В");
        let t = with(T, "run_time", &1_133_293u32.to_le_bytes());
        assert_eq!(row(&t, Lang::Uk, "run_time"), "13 д 2 год");
        // In this PC's time zone (the vector's clock: raw 219952633).
        assert_eq!(row(T, Lang::En, "rtc"), local(219_952_633 + CLOCK_EPOCH as i64));
        assert_eq!(row(T, Lang::En, "startup_flag"), "1");
        let t = with(T, "alarms", &(1u32 << 4 | 1 << 13).to_le_bytes());
        assert_eq!(row(&t, Lang::En, "alarms"), "Fully charged, Discharge over-current");
        let t = with(T, "charge_mos_on", &[2]);
        assert_eq!(row(&t, Lang::Uk, "charge_mos_on"), "2 — невідомо");
    }

    #[test]
    fn status_rows_skip_cells() {
        let keys: Vec<_> = status_rows(T, Lang::En).iter().map(|(f, _)| f.key).collect();
        assert!(keys.iter().all(|k| !k.starts_with("cell_") && !k.starts_with("lead_resistance_")));
        assert!(status_rows(T, Lang::En).iter().all(|(f, _)| f.group != "Cells"));
        // The sensors stay: the NA test reads its row here.
        assert!(keys.contains(&"temperature_3"));
    }
}

#[cfg(all(test, debug_assertions))]
mod demo_tests {
    use crate::gui::testing::*;

    /// The highest and the lowest cell are those of the voltages shown, the first of equal ones,
    /// not the device's own indexes (10.07 names #1 and #4).
    #[test]
    fn extremes_are_of_the_voltages_shown() {
        let hub = vector_hub!("jk02_24s-10.07");
        let c = model::cells(hub.devices[0].telemetry.as_ref().unwrap(), None);
        let first = |v: f64| c.cells.iter().find(|x| x.volts == v).map(|x| x.n);
        let of = |f: fn(&model::Cell) -> bool| {
            c.cells.iter().filter(|x| f(x)).map(|x| (x.n, x.volts)).collect::<Vec<_>>()
        };
        assert_eq!(of(|x| x.is_max), [(23, 3.285)]);
        assert_eq!(of(|x| x.is_min), [(first(3.279).unwrap(), 3.279)]);
    }

    /// What the Cells page reads (`model::cells`) is sent by every protocol, for the cells there
    /// are: no 0 there that is not a reading. 24 cells are drawn of a device that has 24.
    #[test]
    fn every_protocol_sends_what_the_cells_page_reads() {
        for (name, hub) in older_hubs() {
            let t = hub.devices[0].telemetry.as_ref().unwrap();
            let all = model::cells(t, None);
            let mut keys: Vec<String> = [
                "cell_mask",
                "lead_resistance_alarms",
                "cell_average",
                "cell_delta",
                "balance_state",
                "balance_current",
            ]
            .map(Into::into)
            .into();
            for c in &all.cells {
                keys.push(format!("cell_{:02}", c.n));
                keys.push(format!("lead_resistance_{:02}", c.n));
                assert!(c.volts > 0.0, "{name}: cell {}", c.n);
            }
            for k in keys {
                assert!(t.reports(jkpulse::fields::field(&k).unwrap()), "{name}: {k}");
            }
            let n = all.cells.len();
            let want = if name == "24S 10.07" { 24 } else { n.max(1) };
            assert_eq!(n, want, "{name}");
        }
    }
}
