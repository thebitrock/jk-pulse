//! Help for every field and command: what it is, what changing it does to the battery, the
//! range and the default where known, what to watch out for. The window shows it in a popup
//! by the label, the CLI with `jkpulse keys KEY`.
//!
//! The texts are drawn from the owner's article on the JK app's settings, the jkbms docs
//! (`register-map.md`, `capabilities.md`, `device-behaviour.md`, `serial-ports-and-can.md`,
//! `charging-and-soc.md`, `bluetooth-jk02.md`), the JK app inventory and the bench runs of this
//! client; nothing else. `Sure` rates what the text says the value is or does: seen on a device,
//! expected (read from the firmware or the app, not watched), or guessed (the text then says the
//! meaning is not confirmed). The article's suggested values are not repeated here.

use crate::fields::{Guard, Kind, command, field, unit_uk};

/// How sure the help's account of the value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sure {
    /// Seen on a device (docs ✔, the article's "seen", this client's bench runs).
    Verified,
    /// Read from the firmware or the app, not watched on a device (docs ○).
    Expected,
    /// Known only by a label or assumed (docs ?): the text says it is not confirmed.
    Guessed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Help {
    /// (English, Ukrainian): a few plain sentences.
    pub text: (&'static str, &'static str),
    /// Where the text comes from: a tag for review, never shown.
    pub source: &'static str,
    pub sure: Sure,
}

/// The numbered keys that share one entry, keyed by their stem: `cell_01` … `cell_32` is
/// `cell_`.
const FAMILIES: [&str; 4] = ["cell_", "lead_resistance_", "wire_resistance_", "temperature_"];

/// The entry `key` reads: its own, or its family's.
fn entry_key(key: &str) -> &str {
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let numbered = |s: &&str| key.strip_prefix(*s).is_some_and(digits);
    FAMILIES.into_iter().find(numbered).unwrap_or(key)
}

/// The help of field or command `key`; `None` for a key the tables do not have.
pub fn help(key: &str) -> Option<Help> {
    if field(key).is_none() && command(key).is_none() {
        return None;
    }
    let k = entry_key(key);
    TABLE.iter().find(|(x, _)| *x == k).map(|&(_, h)| h)
}

/// The line under the text, from the tables (never a value read from a BMS): the range and
/// unit, the write guard and "not verified" when the write was not tried on a device, the
/// register and the write code, how sure the text is. Ukrainian when `uk`.
pub fn facts(key: &str, uk: bool) -> Option<String> {
    let t = |en: &'static str, ukr: &'static str| if uk { ukr } else { en };
    let mut out = Vec::new();
    if let Some(f) = field(key) {
        let unit = if uk { unit_uk(f.unit) } else { f.unit };
        let w = f.write.as_ref();
        // A switch's or a list's range is its choices.
        match w.and_then(|w| w.range).filter(|_| f.words().is_none()) {
            Some((lo, hi)) => out.push(format!("{lo}…{hi} {unit}").trim_end().replace('-', "−")),
            None if !unit.is_empty() => out.push(format!("{} {unit}", t("unit", "одиниця"))),
            None => {}
        }
        let mut write = match w.map(|w| w.guard) {
            None => t("read only", "лише читання").to_string(),
            Some(Guard::Normal) => t("write: Normal", "запис: звичайний").into(),
            Some(Guard::Careful { .. }) => t("write: Careful", "запис: обережно").into(),
            Some(Guard::Service { .. }) => t("write: Service", "запис: службовий").into(),
        };
        if w.is_some_and(|w| !w.verified) {
            write += t(", not verified", ", не перевірено");
        }
        out.push(write);
        let mut at = format!("{} 0x{:04X}", t("register", "регістр"), f.addr);
        if let Kind::Bit { bit, .. } = f.kind {
            at += &format!(", {} {bit}", t("bit", "біт"));
        }
        if let Some(w) = w {
            at += &format!(", {} 0x{:02X}", t("code", "код"), w.code);
        }
        out.push(at);
    } else {
        let c = command(key)?;
        let mut what = t("Service command", "службова команда").to_string();
        if !c.verified {
            what += t(", not verified", ", не перевірено");
        }
        out.push(what);
        out.push(format!("{} 0x{:02X}", t("code", "код"), c.code));
    }
    if let Some(h) = help(key) {
        out.push(match h.sure {
            Sure::Verified => t("meaning: seen on a device", "зміст: перевірено на пристрої"),
            Sure::Expected => {
                t("meaning: not checked on a device", "зміст: на пристрої не перевірено")
            }
            Sure::Guessed => t("meaning: not confirmed", "зміст: не підтверджено"),
        }
        .into());
    }
    Some(out.join(" · "))
}

use Sure::{Expected as E, Guessed as G, Verified as V};

const fn h(sure: Sure, source: &'static str, en: &'static str, uk: &'static str) -> Help {
    Help { text: (en, uk), source, sure }
}

/// Every entry: a field key, a command key or a family stem (`FAMILIES`).
#[rustfmt::skip]
static TABLE: &[(&str, Help)] = &[
    // Cells
    ("cell_", h(V, "register-map 3 (0x1200); device-behaviour 1",
        "The voltage of one cell, as the BMS measures it on that cell's balance lead. Slots past \
         the cell count read 0. The protections look at single cells: any cell above Cell OVP \
         stops charging, any below Cell UVP stops discharging, so one cell that drifts away from \
         the others decides for the whole battery.",
        "Напруга однієї комірки, як її вимірює BMS на балансувальному дроті цієї комірки. \
         Позиції за межами кількості комірок показують 0. Захисти дивляться на окремі комірки: \
         будь-яка комірка вище OVP зупиняє заряд, будь-яка нижче UVP зупиняє розряд, тож одна \
         комірка, що відбилася від решти, вирішує за всю батарею.")),
    ("lead_resistance_", h(V, "register-map 3 (0x124A); device-behaviour 6",
        "The resistance of one cell's balance lead (the thin sense wire from the BMS to the \
         cell), as the BMS measures it, in mΩ. A high value points to a poor crimp or a loose \
         connector. A lead over the BMS's limit sets its bit in the lead alarms and alarm bit 0; \
         the limit itself is not published.",
        "Опір балансувального дроту однієї комірки (тонкого вимірювального дроту від BMS до \
         комірки), як його вимірює BMS, у мОм. Високе значення вказує на поганий обтиск або \
         ослаблений роз'єм. Дріт понад межу BMS вмикає свій біт у тривогах дротів і біт \
         тривоги 0; саму межу не опубліковано.")),

    // Status
    ("pack_current", h(V, "register-map 3 (0x1298); charging-and-soc 1.4",
        "The current into or out of the battery, in A: plus while charging, minus while \
         discharging. The BMS counts charge with it (the state of charge between 1 and 99 % is \
         that count), so a wrong current calibration shows here and in the state of charge.",
        "Струм у батарею або з неї, в А: плюс під час заряду, мінус під час розряду. З нього BMS \
         рахує заряд (рівень заряду між 1 і 99 % — це саме цей підрахунок), тож хибне \
         калібрування струму видно і тут, і в рівні заряду.")),
    ("temperature_", h(V, "register-map 3 (0x129C, 0x12F8); app inventory 1.5",
        "One of up to five battery temperature sensors (T1–T5), in °C. NA means the sensor is \
         not fitted or not reported. The battery temperature protections (too hot or too cold to \
         charge or discharge) and the heater use these readings; the MOS sensor is separate.",
        "Один із п'яти датчиків температури батареї (T1–T5), у °C. NA — датчик не встановлено \
         або він не передає даних. На ці показання спираються температурні захисти батареї \
         (занадто гаряче чи холодно для заряду або розряду) і підігрів; датчик MOS окремий.")),

    // Basic
    ("cell_count", h(E, "register-map 2.4; capabilities (firmware limits); article cellCount",
        "How many cells are connected in series. The BMS uses it for the charge voltage it asks \
         the inverter for (RCV × cells) and compares it with the cells it measures: a wrong \
         number raises the cell-count alarm. The firmware accepts 2 up to the board's maximum \
         (16 on a 16S board), although the JK app offers up to 32. The LiFePO4 preset sets 16.",
        "Скільки комірок з'єднано послідовно. За цим числом BMS рахує напругу заряду, яку \
         просить в інвертора (RCV × кількість комірок), і порівнює його з комірками, які \
         вимірює: хибне число вмикає тривогу кількості комірок. Прошивка приймає від 2 до \
         максимуму плати (16 на платі 16S), хоча застосунок JK пропонує до 32. Набір LiFePO4 \
         ставить 16.")),

    // Voltage
    ("cell_ovp", h(V, "register-map 2.1; device-behaviour 1, 4; article cellOvp",
        "Cell over-voltage protection. When any cell rises above it, the BMS turns the charge MOS \
         off and charging stops; charging comes back when every cell has fallen below Cell OVP \
         recovery. It is the top of the voltage chain and must stay above RCV. The LiFePO4 \
         preset sets 3.650 V. Do not set it above the highest charge voltage in your cells' \
         datasheet.",
        "Захист комірки від перенапруги. Коли будь-яка комірка піднімається вище, BMS вимикає \
         MOS заряду і заряд зупиняється; заряд повертається, коли кожна комірка опуститься \
         нижче за відновлення після перенапруги. Це верх ланцюжка напруг: значення має \
         лишатися вище за RCV. Набір LiFePO4 ставить 3.650 В. Не ставте вище за найбільшу \
         напругу заряду з паспорта ваших комірок.")),

    // Alarm and Emergency
    ("emergency_duration", h(V, "register-map 4 (0x1506); device-behaviour 3; article emergTime",
        "How long an emergency start lasts, 1 to 30 minutes: for that time the discharge MOS \
         stays on even while a protection holds it off. Writing this value starts the emergency \
         start at once with the new duration, even when only the number changes (seen on a \
         device). Stop it on the Service page with «Emergency start off».",
        "Скільки триває аварійний пуск, від 1 до 30 хвилин: стільки часу MOS розряду лишається \
         увімкненим, навіть коли його тримає вимкненим захист. Запис цього значення одразу \
         запускає аварійний пуск з новою тривалістю, навіть якщо змінилося лише число \
         (перевірено на пристрої). Зупинити його — на сторінці «Сервіс», кнопкою «Вимкнути \
         аварійний пуск».")),

    // Data and Communication
    ("uart1_protocol", h(V, "serial-ports-and-can 1, 2; register-map 4 (0x14B2); article uart1",
        "The protocol of the first serial port, chosen from the list this BMS allows for it (a \
         bitmap in its device info). The number sets the baud rate and the frame format: 1 is \
         JK's own RS485 Modbus at 115200 baud, the one monitoring devices use. Which connector \
         on the board is this port differs between board revisions. A device on the port stops \
         hearing the BMS once the protocol changes; it can be switched back from the display or \
         over Bluetooth.",
        "Протокол першого послідовного порту, з переліку, який ця BMS для нього дозволяє \
         (бітова маска в даних про пристрій). Номер задає швидкість і формат кадрів: 1 — \
         власний RS485 Modbus від JK на 115200 бод, яким користуються пристрої моніторингу. \
         Який роз'єм на платі відповідає цьому порту, залежить від ревізії плати. Пристрій на \
         порту перестає чути BMS, щойно протокол зміниться; повернути його можна з дисплея або \
         через Bluetooth.")),
    ("wire_resistance_", h(E, "register-map 2.5; article wireRes",
        "The resistance of the busbar or cable between this cell and the next, in mΩ. Under \
         current the BMS subtracts current × this resistance from the cell's reading. 0 means \
         no correction and is the factory value; enter only a value you measured, as a guess \
         distorts the cell voltages under load. Range 0–2000 mΩ. Write only the slots of the \
         cells there are: a write past the cell count once coincided with both MOS switching \
         off for a second.",
        "Опір шини або кабелю між цією коміркою і наступною, у мОм. Під струмом BMS віднімає \
         від показу комірки струм × цей опір. 0 — без поправки, заводське значення; вписуйте \
         лише виміряне, бо вгадане спотворить напруги комірок під навантаженням. Межа \
         0–2000 мОм. Записуйте лише слоти наявних комірок: запис за межами кількості комірок \
         одного разу збігся з вимкненням обох MOS на секунду.")),

    // Factory
    ("kers", h(G, "app inventory 2.2 (0x3C); bluetooth-jk02 6.7",
        "A factory switch the JK app labels «KERS» (bit 0 of settings byte 0x1121). Its meaning \
         is not confirmed: no source describes it. V19.30 does not list its code, so a write may \
         be answered «not supported».",
        "Заводський перемикач, який застосунок JK називає «KERS» (біт 0 байта налаштувань \
         0x1121). Що він робить, не підтверджено: жодне джерело цього не описує. V19.30 не має \
         його коду в списку, тож на запис може відповісти «не підтримується».")),

    // Commands
    ("restart", h(V, "register-map 5 (0x1616); bluetooth-jk02 6.6, 6.7",
        "Restarts the BMS's controller. Over Modbus it was seen: the BMS answered, restarted \
         within about a second, kept its settings and state of charge, and counted one more \
         power-on. Over Bluetooth the code is not in V19.30's command list and has not been \
         tried.",
        "Перезапускає контролер BMS. Через Modbus це бачили: BMS відповіла, перезапустилася \
         приблизно за секунду, зберегла налаштування й рівень заряду і додала одне ввімкнення \
         до лічильника. Через Bluetooth цього коду немає в списку команд V19.30, і його не \
         випробовували.")),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::{COMMANDS, FIELDS};

    /// Every key of the two tables, fields first.
    fn keys() -> impl Iterator<Item = &'static str> {
        FIELDS.iter().map(|f| f.key).chain(COMMANDS.iter().map(|c| c.key))
    }

    /// The keys whose texts are not written yet: shrinks to nothing.
    #[rustfmt::skip]
    const MISSING: &[&str] = &[
        "acc", "alarms", "balance_current", "balance_start_voltage", "balance_state",
        "balance_trigger_delta", "balancer_enable", "bt_name", "bt_passcode", "button_emergency",
        "buzzer_release", "buzzer_source", "buzzer_trigger", "c_minus_voltage",
        "can_library_version", "can_protocol", "can_protocols", "cell_average", "cell_delta",
        "cell_mask", "cell_max_index", "cell_min_index", "cell_ovp_recovery", "cell_rcv",
        "cell_rfv", "cell_uvp", "cell_uvp_recovery", "cell_voltage_filter",
        "charge_current_correction", "charge_discharge_mutex", "charge_mos_enable",
        "charge_mos_on", "charge_ocp", "charge_ocp_delay", "charge_ocp_recovery",
        "charge_ocp_release", "charge_otp", "charge_otp_recovery", "charge_pwm",
        "charge_scp_release", "charge_sensor_voltage", "charge_stage", "charge_stage_time",
        "charge_utp", "charge_utp_recovery", "charger_plugged", "charging_float_mode", "clock",
        "current_calibration", "current_limiter", "current_range", "cycle_capacity_calibration",
        "cycle_count", "detailed_log_count", "device_address", "device_name",
        "disable_current_limiter", "disable_mos_temp", "disable_temp_sensors",
        "discharge_current_correction", "discharge_mos_enable", "discharge_mos_on",
        "discharge_ocp", "discharge_ocp_2", "discharge_ocp_3", "discharge_ocp_delay",
        "discharge_ocp_recovery", "discharge_ocp_release", "discharge_otp",
        "discharge_otp_recovery", "discharge_pwm", "discharge_scp_release",
        "discharge_sensor_voltage", "discharge_utp", "discharge_utp_recovery",
        "display_always_on", "distributor_id", "dry1_alarm", "dry1_release", "dry1_source",
        "dry1_trigger", "dry2_alarm", "dry2_release", "dry2_source", "dry2_trigger",
        "emergency_off", "emergency_on", "emergency_time_left", "factory_reset",
        "firmware_version", "full_charge_capacity", "gps_heartbeat", "gps_lock_charge",
        "gps_lock_discharge", "hardware_option", "hardware_version", "heater_current",
        "heater_test", "heating", "heating_on", "heating_start", "heating_stop",
        "intermittent_alarm", "lcd_alarm", "lead_resistance_alarms", "logging_period",
        "manufacturing_date", "max_balance_current", "max_cells", "mcu_id", "model", "mos_otp",
        "mos_otp_recovery", "mos_temperature", "mptl_version", "nominal_capacity", "ovp_release",
        "pack_balance_bit3", "pack_balance_bit4", "pack_balance_current", "pack_power",
        "pack_voltage", "pack_voltage_2", "port_switch", "power_off_voltage", "power_on_count",
        "precharge_on", "precharge_time", "preset_lfp", "preset_lto", "preset_ncm",
        "pvd_trigger_time", "rcv_time", "rebulk_soc", "relay", "remaining_capacity", "rfv_time",
        "rtc", "run_time", "scp_delay", "scp_recovery", "serial", "setup_passcode", "shutdown",
        "sleep_time_left", "smart_sleep", "smart_sleep_delay", "smart_sleep_voltage", "soc",
        "soc_0_voltage", "soc_100_voltage", "soc_calibration", "soh", "soh_calibration",
        "special_charger", "special_charger_on", "startup_flag", "system_ticks",
        "temperature_sensors", "timed_logging", "total_cycle_capacity", "total_run_time",
        "uart1_protocols", "uart2_protocol", "uart2_protocols", "uart3_protocol",
        "uart3_protocols", "uart4_protocol", "user_alarms_1", "user_alarms_2", "user_data",
        "uvp_release", "voltage_calibration", "voltage_calibration_factor",
    ];

    #[test]
    fn lookup_takes_fields_commands_and_families() {
        let ovp = help("cell_ovp").expect("cell_ovp");
        assert!(ovp.text.0.starts_with("Cell over-voltage protection"), "{}", ovp.text.0);
        assert_eq!(help("restart").map(|h| h.sure), Some(Sure::Verified));
        // A numbered key reads its family's entry; the family's stem is no key of its own.
        assert_eq!(help("cell_07"), help("cell_32"));
        assert_eq!(help("wire_resistance_01"), help("wire_resistance_17"));
        assert_ne!(help("cell_07"), help("lead_resistance_07"));
        assert_eq!(help("temperature_3"), help("temperature_1"));
        for k in ["cell_", "cell_33", "cell_7x", "nope", "", "temperature_"] {
            assert_eq!(help(k), None, "{k:?}");
        }
        // Not a family: a stem followed by words.
        assert_eq!(entry_key("cell_mask"), "cell_mask");
        assert_eq!(entry_key("temperature_sensors"), "temperature_sensors");
        assert_eq!(entry_key("lead_resistance_alarms"), "lead_resistance_alarms");
    }

    /// Every field and every command has its help in both languages, but those still listed
    /// as missing; a key is never both.
    #[test]
    fn every_key_has_help() {
        let mut missing: Vec<&str> = keys().filter(|k| help(k).is_none()).collect();
        missing.sort_unstable();
        let mut want = MISSING.to_vec();
        want.sort_unstable();
        assert_eq!(missing, want);
        for k in keys().filter(|k| !MISSING.contains(k)) {
            let h = help(k).unwrap();
            assert!(!h.text.0.trim().is_empty() && !h.text.1.trim().is_empty(), "{k}");
            assert!(!h.source.trim().is_empty(), "{k}");
        }
    }

    /// Every entry is a key of the tables or a family with members; none twice; no key is
    /// both a field and a command.
    #[test]
    fn table_keys_are_real_and_unique() {
        for (n, (k, _)) in TABLE.iter().enumerate() {
            let family = FAMILIES.contains(k) && keys().any(|x| entry_key(x) == *k);
            assert!(family || field(k).is_some() || command(k).is_some(), "{k}");
            assert!(TABLE[..n].iter().all(|x| x.0 != *k), "{k} twice");
        }
        for c in COMMANDS {
            assert!(field(c.key).is_none(), "{} is a field and a command", c.key);
        }
    }

    /// (English, Ukrainian), never swapped or copied; the help's own words: no link, no
    /// passcode, no placeholder left from a template.
    #[test]
    fn texts_are_the_windows_own() {
        let cyrillic = |s: &str| s.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c));
        for (k, h) in TABLE {
            assert!(!cyrillic(h.text.0), "{k}: Ukrainian in the English text");
            assert!(cyrillic(h.text.1), "{k}: the Ukrainian text is not Ukrainian");
            for s in [h.text.0, h.text.1, h.source] {
                let low = s.to_lowercase();
                for bad in ["http", "solar", "123456", "1111", "{", "}"] {
                    assert!(!low.contains(bad), "{k}: {bad:?} in {s:?}");
                }
            }
        }
    }

    /// A guessed meaning says so in the text, in both languages.
    #[test]
    fn guessed_says_not_confirmed() {
        for (k, h) in TABLE.iter().filter(|(_, h)| h.sure == Sure::Guessed) {
            assert!(h.text.0.contains("not confirmed"), "{k}: {}", h.text.0);
            assert!(h.text.1.contains("не підтвердж"), "{k}: {}", h.text.1);
        }
    }

    /// The line under the text: range and unit, guard, not verified, register and code, how
    /// sure; read-only fields, bits and commands their own way.
    #[test]
    fn facts_line() {
        let f = |k, uk| facts(k, uk).unwrap_or_else(|| panic!("{k}"));
        assert_eq!(
            f("cell_ovp", false),
            "1.2…4.4 V · write: Careful, not verified · register 0x100C, code 0x04 · \
             meaning: seen on a device"
        );
        assert_eq!(
            f("cell_ovp", true),
            "1.2…4.4 В · запис: обережно, не перевірено · регістр 0x100C, код 0x04 · \
             зміст: перевірено на пристрої"
        );
        assert!(f("pack_current", false).starts_with("unit A · read only · register 0x1298 ·"));
        assert!(f("pack_current", true).starts_with("одиниця А · лише читання · регістр 0x1298"));
        // A switch: no range; a bit of a word; a verified write.
        assert!(f("charging_float_mode", false)
            .starts_with("write: Normal · register 0x1114, bit 9, code 0x30"));
        assert!(f("charge_utp", true).starts_with("−45…20 °C · запис: звичайний, не перевірено"));
        assert!(f("wire_resistance_17", false).contains("register 0x10C8, code 0x23"));
        assert!(f("restart", false).starts_with("Service command, not verified · code 0x66"));
        assert!(f("emergency_duration", false).starts_with("1…30 min · write: Service, not"));
        assert_eq!(facts("nope", false), None);
    }

    /// A passcode's help never shows a value: the line is made of the tables alone.
    #[test]
    fn passcode_help_shows_no_value() {
        let info: [u8; 300] = *include_bytes!("../tests/vectors/v19.30-info.bin");
        for f in FIELDS.iter().filter(|f| f.secret) {
            let crate::fields::Value::Text(v) = f.read(&info) else { panic!("{}", f.key) };
            for uk in [false, true] {
                let line = facts(f.key, uk).unwrap();
                assert!(!line.contains(v.as_str()), "{}: {line}", f.key);
                if let Some(h) = help(f.key) {
                    assert!(!h.text.0.contains(v.as_str()) && !h.text.1.contains(v.as_str()));
                }
            }
        }
    }

    /// A few texts carry the facts that matter most.
    #[test]
    fn texts_carry_the_facts() {
        let en = |k: &str| help(k).unwrap().text.0;
        let uk = |k: &str| help(k).unwrap().text.1;
        // The cell count: its alarm and the firmware's limit, not the app's.
        assert!(en("cell_count").contains("cell-count alarm"));
        assert!(en("cell_count").contains("16 on a 16S board"));
        assert!(uk("cell_count").contains("тривогу кількості комірок"));
        // The emergency duration: a write starts the emergency start.
        assert!(en("emergency_duration").contains("starts the emergency start at once"));
        assert!(uk("emergency_duration").contains("одразу запускає аварійний пуск"));
        // A protocol: what the number sets, and the device on the port.
        assert!(en("uart1_protocol").contains("115200 baud"));
        assert!(en("uart1_protocol").contains("stops hearing the BMS"));
    }
}
