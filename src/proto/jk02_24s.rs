//! JK02_24S: the BMSes with 24 cells, firmware 7 to 10.
//!
//! With 24 cells instead of 32, what follows the cell voltages sits 16 bytes earlier than in
//! JK02_32S and what follows the lead resistances 32 bytes earlier. The tables are from the two
//! captures in `tests/vectors/`; not run on a device.

use crate::fields::{Block, Field, byte};
use crate::frame::Frame;

/// Bytes that move together: (offset in the raw frame, offset in the JK02_32S frame, length).
type Run = (usize, usize, usize);

const SETTINGS: &[Run] = &[
    // Offset 6 is a cell recognition voltage here, not the smart sleep voltage; 30..45 are 0.
    (10, 10, 20),   // cell UVP to the balance trigger
    (46, 46, 96),   // power-off voltage to the balance start voltage
    (158, 142, 96), // wire resistances 1 to 24: 0, no compensation, is the default
];
const TELEMETRY: &[Run] = &[
    (6, 6, 48),     // cells 1 to 24
    (54, 70, 10),   // cell mask, average, difference, highest and lowest index
    (64, 80, 48),   // lead resistances 1 to 24
    (114, 146, 20), // lead resistance alarms, pack voltage, power, current, T1, T2
    (134, 144, 2),  // MOS temperature
    (136, 166, 2),  // alarms: the low half of the u32 there
    (138, 170, 22), // balance current to pre-charge
    (162, 194, 6),  // run time, charge and discharge MOS
    (182, 214, 1),  // temperature sensors present
];
const INFO: &[Run] = &[
    // Byte 21, `max_cells` in JK02_32S, is the last letter of the model's 16 here.
    (6, 6, 15),    // model
    (22, 22, 112), // hardware version to the setup passcode
];

fn runs(block: Block) -> &'static [Run] {
    match block {
        Block::Settings => SETTINGS,
        Block::Telemetry => TELEMETRY,
        Block::Info => INFO,
    }
}

/// See `Protocol::translate`. `None`: a frame of no known type.
pub fn translate(raw: Frame) -> Option<Frame> {
    let block = [Block::Settings, Block::Telemetry, Block::Info]
        .into_iter()
        .find(|&b| b as u8 == raw[4])?;
    let mut f = [0; 300];
    f[..6].copy_from_slice(&raw[..6]);
    for &(from, to, len) in runs(block) {
        f[to..to + len].copy_from_slice(&raw[from..from + len]);
    }
    Some(super::sealed(f))
}

/// See `Protocol::reports`: the fields that begin in a run. No value means "not sent" here, so
/// the frame is not asked.
pub fn reports(f: &Field, _frame: &[u8; 300]) -> bool {
    let at = byte(f.block, f.addr);
    runs(f.block).iter().any(|&(_, to, len)| (to..to + len).contains(&at))
}

/// Messages here name files, keys and offsets, never bytes: the CI log is public.
#[cfg(test)]
mod tests {
    use super::super::tests::vector;
    use super::*;
    use crate::fields::{FIELDS, Value, field};
    use crate::frame::sum8;

    /// A translated vector.
    fn translated(name: &str) -> Frame {
        translate(Frame::from(vector(name))).unwrap_or_else(|| panic!("{name}: not read"))
    }

    fn num(key: &str, f: &Frame) -> f64 {
        match field(key).unwrap_or_else(|| panic!("no key {key}")).read(f) {
            Value::Num(n) => n,
            Value::Text(_) => panic!("{key} is a text"),
        }
    }

    fn text(key: &str, f: &Frame) -> String {
        match field(key).unwrap_or_else(|| panic!("no key {key}")).read(f) {
            Value::Text(s) => s,
            Value::Num(_) => panic!("{key} is a number"),
        }
    }

    /// A raw frame of `block`: the header, zeros, and `bytes` from offset `at` on.
    fn raw(block: Block, at: usize, bytes: &[u8]) -> Frame {
        let mut f = [0; 300];
        f[..5].copy_from_slice(&[0x55, 0xAA, 0xEB, 0x90, block as u8]);
        f[at..at + bytes.len()].copy_from_slice(bytes);
        super::super::sealed(f)
    }

    const BLOCKS: [Block; 3] = [Block::Settings, Block::Telemetry, Block::Info];

    /// Every key this protocol reports, from the issue's tables; `*_NN` keys are in `numbered`.
    const REPORTED: &[&str] = &[
        // telemetry
        "cell_mask", "cell_average", "cell_delta", "cell_max_index", "cell_min_index",
        "lead_resistance_alarms", "pack_voltage", "pack_power", "pack_current", "temperature_1",
        "temperature_2", "mos_temperature", "alarms", "balance_current", "balance_state", "soc",
        "remaining_capacity", "full_charge_capacity", "cycle_count", "total_cycle_capacity",
        "soh", "precharge_on", "run_time", "charge_mos_on", "discharge_mos_on",
        "temperature_sensors",
        // settings
        "cell_uvp", "cell_uvp_recovery", "cell_ovp", "cell_ovp_recovery",
        "balance_trigger_delta", "power_off_voltage", "charge_ocp", "charge_ocp_delay",
        "charge_ocp_recovery", "discharge_ocp", "discharge_ocp_delay", "discharge_ocp_recovery",
        "scp_recovery", "max_balance_current", "charge_otp", "charge_otp_recovery",
        "discharge_otp", "discharge_otp_recovery", "charge_utp", "charge_utp_recovery",
        "mos_otp", "mos_otp_recovery", "cell_count", "charge_mos_enable",
        "discharge_mos_enable", "balancer_enable", "nominal_capacity", "scp_delay",
        "balance_start_voltage",
        // info
        "model", "hardware_version", "firmware_version", "total_run_time", "power_on_count",
        "bt_name", "bt_passcode", "manufacturing_date", "serial", "device_name",
        "setup_passcode",
    ];

    /// Whether the issue's tables name `key`.
    fn named(key: &str) -> bool {
        let numbered = ["cell_", "lead_resistance_", "wire_resistance_"]
            .iter()
            .find_map(|p| key.strip_prefix(p)?.parse::<u32>().ok());
        numbered.map_or(REPORTED.contains(&key), |n| n <= 24)
    }

    #[test]
    fn telemetry_of_both_captures() {
        let old = translated("jk02_24s-7.1-telemetry");
        let new = translated("jk02_24s-10.07-telemetry");
        for (key, of_new, of_old) in [
            ("cell_01", 3.284, 3.230),
            ("cell_02", 3.280, 3.231),
            ("cell_16", 3.279, 3.232),
            ("cell_24", 3.281, 0.0),
            ("cell_mask", 0xFF_FFFF as f64, 0xFFFF as f64),
            ("cell_average", 3.281, 3.232),
            ("cell_delta", 0.005, 0.014),
            ("cell_max_index", 0.0, 8.0),
            ("cell_min_index", 3.0, 6.0),
            ("lead_resistance_01", 100.0, 414.0),
            ("lead_resistance_02", 108.0, 409.0),
            ("lead_resistance_16", 96.0, 393.0),
            ("lead_resistance_24", 97.0, 0.0),
            ("lead_resistance_alarms", 0.0, 0.0),
            ("pack_voltage", 78.735, 51.715),
            ("pack_power", 0.0, 161.972),
            ("pack_current", 0.0, 3.045),
            ("temperature_1", 20.7, 26.3),
            ("temperature_2", 20.7, 26.7),
            ("mos_temperature", 23.4, 29.3),
            ("alarms", 0.0, 0.0),
            ("balance_current", 0.0, -0.609),
            ("balance_state", 0.0, 2.0),
            ("soc", 85.0, 30.0),
            ("remaining_capacity", 42.804, 24.439),
            ("full_charge_capacity", 50.0, 81.0),
            ("cycle_count", 0.0, 111.0),
            ("total_cycle_capacity", 13.561, 9059.206),
            ("soh", 100.0, 100.0),
            ("precharge_on", 0.0, 0.0),
            ("run_time", 269340.0, 15967430.0),
            ("charge_mos_on", 1.0, 1.0),
            ("discharge_mos_on", 0.0, 1.0),
            ("temperature_sensors", 7.0, 7.0),
        ] {
            assert_eq!((num(key, &new), num(key, &old)), (of_new, of_old), "{key}");
        }
    }

    #[test]
    fn the_cells_add_up_to_the_pack_voltage() {
        for name in ["jk02_24s-7.1-telemetry", "jk02_24s-10.07-telemetry"] {
            let f = translated(name);
            let sum: f64 = (1..=32).map(|n| num(&format!("cell_{n:02}"), &f)).sum();
            let off = (sum - num("pack_voltage", &f)).abs();
            assert!(off < 0.0025, "{name}: {off} V");
        }
    }

    #[test]
    fn settings_of_both_captures() {
        let old = translated("jk02_24s-7.1-settings");
        let new = translated("jk02_24s-10.07-settings");
        for (key, of_new, of_old) in [
            ("cell_uvp", 2.6, 2.65),
            ("cell_ovp", 3.55, 3.65),
            ("balance_trigger_delta", 0.005, 0.01),
            ("power_off_voltage", 2.55, 2.5),
            ("charge_ocp", 50.0, 30.0),
            ("discharge_ocp", 180.0, 60.0),
            ("max_balance_current", 0.7, 0.6),
            ("charge_utp", 0.0, 0.0),
            ("mos_otp", 90.0, 90.0),
            ("cell_count", 24.0, 16.0),
            ("charge_mos_enable", 1.0, 1.0),
            ("discharge_mos_enable", 0.0, 1.0),
            ("balancer_enable", 0.0, 1.0),
            ("nominal_capacity", 50.0, 81.0),
            ("scp_delay", 1000.0, 2000.0),
            ("balance_start_voltage", 3.0, 2.45),
            // 0.6 V on both, but it is not this key's value.
            ("smart_sleep_voltage", 0.0, 0.0),
        ] {
            assert_eq!((num(key, &new), num(key, &old)), (of_new, of_old), "{key}");
        }
    }

    #[test]
    fn info_of_both_captures() {
        for (name, firmware, seconds, starts) in [
            ("jk02_24s-7.1-info", "7.1.0H", 15967800.0, 14.0),
            ("jk02_24s-10.07-info", "10.07", 269100.0, 1.0),
        ] {
            let f = translated(name);
            assert_eq!(text("firmware_version", &f), firmware, "{name}");
            assert_eq!(num("total_run_time", &f), seconds, "{name}");
            assert_eq!(num("power_on_count", &f), starts, "{name}");
            for (key, dummy) in [
                ("bt_name", "JK-TEST"),
                ("serial", "TESTSERIAL0"),
                ("manufacturing_date", "230101"),
                ("setup_passcode", "222222"),
                // It is in the raw frame, past what this protocol is known to send.
                ("user_data", ""),
            ] {
                assert!(text(key, &f) == dummy, "{name}: {key}");
            }
        }
        assert_eq!(text("model", &translated("jk02_24s-7.1-info")), "JK-BD6A17S6P");
        assert_eq!(text("model", &translated("jk02_24s-10.07-info")), "JK-B2A24S20P");
    }

    /// What is 0 on both captures, with values of its own.
    #[test]
    fn what_the_captures_leave_at_zero_goes_to_its_place() {
        let tel = |at, b: &[u8]| translate(raw(Block::Telemetry, at, b)).unwrap();
        assert_eq!(num("lead_resistance_alarms", &tel(114, &[1, 2, 3, 0])), 0x0003_0201 as f64);
        assert_eq!(num("precharge_on", &tel(159, &[1])), 1.0);
        assert_eq!(num("pack_current", &tel(126, &(-3045i32).to_le_bytes())), -3.045);
        // The alarms are 16 bits; the balance current after them is no alarm.
        let f = tel(136, &[0x01, 0x80, 0xFF, 0xFF]);
        assert_eq!((num("alarms", &f), num("balance_current", &f)), (0x8001 as f64, -0.001));

        for n in 1..=24usize {
            let mohm = 1000 + n as u32;
            let at = 158 + 4 * (n - 1);
            let f = translate(raw(Block::Settings, at, &mohm.to_le_bytes())).unwrap();
            for m in 1..=32 {
                let want = if m == n { mohm as f64 / 1000.0 } else { 0.0 };
                assert_eq!(num(&format!("wire_resistance_{m:02}"), &f), want, "{n}, {m}");
            }
        }
    }

    #[test]
    fn only_what_the_tables_name_is_reported() {
        for key in REPORTED {
            assert!(field(key).is_some(), "no key {key}");
        }
        for block in BLOCKS {
            for fill in [0x00, 0xFF] {
                // The answer hangs on no byte of the frame.
                let f = raw(block, 6, &[fill; 293]);
                for x in FIELDS.iter().filter(|x| x.block == block) {
                    assert_eq!(reports(x, &f), named(x.key), "{}, {fill:#x}", x.key);
                }
            }
        }
    }

    /// A raw frame with no zero in it: what is not reported is 0 all the same, what is reported
    /// is there.
    #[test]
    fn what_is_not_reported_is_zero_in_the_translated_frame() {
        for block in BLOCKS {
            let f = translate(raw(block, 6, &[0xFF; 293])).unwrap();
            for x in FIELDS.iter().filter(|x| x.block == block) {
                let empty = match x.read(&f) {
                    Value::Num(n) => n == 0.0,
                    Value::Text(s) => s.is_empty(),
                };
                assert_eq!(empty, !named(x.key), "{}", x.key);
            }
            // The command map and the protocol byte of an info frame too.
            assert!(block != Block::Info || f[134..299].iter().all(|&b| b == 0));
        }
        // The last letter of a long model name is no cell count.
        let f = translate(raw(Block::Info, 6, b"JK-B2A24S20P-ABC")).unwrap();
        assert_eq!((num("max_cells", &f), &*text("model", &f)), (0.0, "JK-B2A24S20P-AB"));
    }

    #[test]
    fn the_head_stays_and_the_sum_is_good() {
        for name in ["telemetry", "settings", "info"] {
            for firmware in ["7.1", "10.07"] {
                let name = format!("jk02_24s-{firmware}-{name}");
                let (from, to) = (vector(&name), translated(&name));
                assert!(from[..6] == to[..6], "{name}: head");
                assert!(sum8(&to[..299]) == to[299], "{name}: sum");
            }
        }
    }

    #[test]
    fn a_frame_of_another_type_is_not_read() {
        for kind in [0, 4, 0xFF] {
            let mut f = vector("jk02_24s-10.07-telemetry");
            f[4] = kind;
            assert!(translate(Frame::from(f)).is_none(), "type {kind}");
        }
    }
}
