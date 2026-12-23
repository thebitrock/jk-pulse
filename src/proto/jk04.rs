//! JK04: the active balancers (JK-B2A16S, JK-B5A24S), whose values are floats. They have no
//! current, charge level, capacity, cycles, temperatures or alarm word.
//!
//! The offsets are the raw frame's; the tables stand in `.claude/rules/protocol.md`. Read from
//! two captures (firmware 3.3 and 8.0), not run on a device.

use super::sealed;
use crate::fields::Field;
use crate::frame::Frame;
use std::cmp::Reverse;

/// Cells, and leads, a frame has room for.
const CELLS: usize = 24;

/// See `Protocol::translate`. `None` too for a number its place in the JK02_32S map cannot hold.
pub fn translate(raw: Frame) -> Option<Frame> {
    let mut f = [0u8; 300];
    f[..6].copy_from_slice(&raw[..6]);
    let mut put = |at: usize, bytes: &[u8]| f[at..at + bytes.len()].copy_from_slice(bytes);
    match raw[4] {
        1 => {
            put(114, &raw[34..35]); // cell count
            put(46, &(cell_mv(&raw, 38)? as u32).to_le_bytes()); // power-off voltage
            put(26, &(cell_mv(&raw, 106)? as u32).to_le_bytes()); // balance trigger difference
            let limit = milli(float(&raw, 110), 0.0, u32::MAX as f64)?;
            put(78, &(limit as u32).to_le_bytes()); // largest balance current
            put(126, &raw[114..115]); // balancer switch
        }
        2 => {
            let mut mv = [0u16; CELLS];
            for i in 0..CELLS {
                mv[i] = cell_mv(&raw, 6 + 4 * i)?;
                put(6 + 2 * i, &mv[i].to_le_bytes());
                let lead = milli(float(&raw, 102 + 4 * i), 0.0, u16::MAX as f64)?;
                put(80 + 2 * i, &(lead as u16).to_le_bytes());
            }
            put(74, &cell_mv(&raw, 202)?.to_le_bytes()); // average
            put(76, &cell_mv(&raw, 206)?.to_le_bytes()); // difference
            put(146, &raw[210..214]); // lead resistance alarms
            put(70, &raw[214..218]); // cell mask
            // The highest and the lowest cell, from 0. Not bytes 218 and 219: those are the cells
            // the balancer discharges and charges, and only the one of its direction is fresh.
            let mask = u32::from_le_bytes(raw[214..218].try_into().unwrap());
            let present = || (0..CELLS).filter(|i| mask >> i & 1 == 1);
            let highest = present().min_by_key(|&i| Reverse(mv[i])); // the first of equal ones
            let lowest = present().min_by_key(|&i| mv[i]);
            put(78, &[highest.unwrap_or(0) as u8, lowest.unwrap_or(0) as u8]);
            // The balancer: 1 charges a cell and 2 discharges one, in `values::BALANCE_STATES` the
            // other way round. If those words are ever turned, this swap has to go.
            put(172, &[match raw[220] {
                1 => 2,
                2 => 1,
                other => other,
            }]);
            let amps = milli(float(&raw, 222), i16::MIN as f64, i16::MAX as f64)?;
            put(170, &(amps as i16).to_le_bytes()); // balance current
            let pack = f64::from_le_bytes(raw[230..238].try_into().unwrap());
            put(150, &(milli(pack, 0.0, u32::MAX as f64)? as u32).to_le_bytes());
            put(194, &raw[286..290]); // run time
        }
        3 => put(6, &raw[6..78]), // the model to the Bluetooth passcode
        _ => return None,
    }
    Some(sealed(f))
}

/// See `Protocol::reports`. With no cell in the mask there is no highest and no lowest one.
pub fn reports(f: &Field, frame: &[u8; 300]) -> bool {
    match f.key {
        "cell_max_index" | "cell_min_index" => frame[70..70 + CELLS / 8].iter().any(|&b| b != 0),
        "cell_mask" | "cell_average" | "cell_delta" | "lead_resistance_alarms"
        | "balance_state" | "balance_current" | "pack_voltage" | "run_time" => true,
        "cell_count" | "power_off_voltage" | "balance_trigger_delta" | "max_balance_current"
        | "balancer_enable" => true,
        "model" | "hardware_version" | "firmware_version" | "total_run_time"
        | "power_on_count" | "bt_name" | "bt_passcode" => true,
        key => ["cell_", "lead_resistance_"]
            .iter()
            .filter_map(|p| key.strip_prefix(p)?.parse().ok())
            .any(|n: usize| n <= CELLS),
    }
}

fn float(raw: &[u8; 300], at: usize) -> f64 {
    f32::from_le_bytes(raw[at..at + 4].try_into().unwrap()) as f64
}

/// `v` in thousandths, the unit of the JK02_32S map. `None` outside `lo` to `hi`, and for what
/// is no number (`contains` is false for NaN).
fn milli(v: f64, lo: f64, hi: f64) -> Option<f64> {
    let n = (v * 1000.0).round();
    (lo..=hi).contains(&n).then_some(n)
}

/// The float at `at`, a voltage of a cell (or a difference of two), in mV: only 0 to 5 V.
fn cell_mv(raw: &[u8; 300], at: usize) -> Option<u16> {
    let v = float(raw, at);
    (0.0..=5.0).contains(&v).then(|| (v * 1000.0).round() as u16)
}

/// Messages here name fields and offsets, never bytes: the CI log is public.
#[cfg(test)]
mod tests {
    use super::super::tests::vector;
    use super::*;
    use crate::fields::{Block, FIELDS, Value, field};
    use crate::frame::sum8;

    const FRAMES: [&str; 5] = [
        "jk04-3.3-telemetry",
        "jk04-3.3-settings",
        "jk04-3.3-info",
        "jk04-8.0-telemetry",
        "jk04-8.0-settings",
    ];

    fn translated(raw: [u8; 300]) -> Frame {
        translate(Frame::from(raw)).expect("a frame that can be read")
    }

    fn read(f: &Frame, key: &str) -> Value {
        field(key).unwrap().read(f)
    }

    #[track_caller]
    fn reads(f: &Frame, want: &[(&str, f64)]) {
        for (key, n) in want {
            assert_eq!(read(f, key), Value::Num(*n), "{key}");
        }
    }

    fn with(mut raw: [u8; 300], at: usize, bytes: &[u8]) -> [u8; 300] {
        raw[at..at + bytes.len()].copy_from_slice(bytes);
        raw
    }

    fn refused(raw: [u8; 300]) -> bool {
        translate(Frame::from(raw)).is_none()
    }

    #[test]
    fn telemetry_of_3_3() {
        reads(&translated(vector("jk04-3.3-telemetry")), &[
            ("cell_01", 3.367),
            ("cell_02", 3.357),
            ("cell_04", 3.36),
            ("cell_17", 0.0),
            ("lead_resistance_01", 159.0),
            ("lead_resistance_16", 119.0),
            ("lead_resistance_17", 0.0),
            ("cell_average", 3.363),
            ("cell_delta", 0.01),
            ("lead_resistance_alarms", 0.0),
            ("cell_mask", 0xFFFF as f64),
            ("cell_max_index", 0.0),
            ("cell_min_index", 1.0),
            ("balance_state", 0.0),
            ("balance_current", 0.0),
            ("pack_voltage", 53.8),
            ("run_time", 1_934_407.0),
        ]);
    }

    #[test]
    fn telemetry_of_8_0() {
        reads(&translated(vector("jk04-8.0-telemetry")), &[
            ("cell_01", 3.317),
            ("cell_08", 3.33),
            ("lead_resistance_01", 75.0),
            ("cell_average", 3.321),
            ("cell_delta", 0.011),
            ("cell_mask", 0xFFFF as f64),
            ("cell_max_index", 7.0),
            ("cell_min_index", 0.0),
            ("balance_state", 1.0), // discharging the highest cell; 2 in the raw frame
            ("balance_current", -2.599),
            ("pack_voltage", 53.136),
            // Its tick counter (offset 242, 0.1 s) says 591338.1.
            ("run_time", 591_338.0),
        ]);
    }

    #[test]
    fn settings_of_both() {
        for (name, power_off, trigger, limit) in
            [("jk04-3.3-settings", 3.0, 0.005, 2.0), ("jk04-8.0-settings", 3.2, 0.008, 4.5)]
        {
            reads(&translated(vector(name)), &[
                ("cell_count", 16.0),
                ("power_off_voltage", power_off),
                ("balance_trigger_delta", trigger),
                ("max_balance_current", limit),
                ("balancer_enable", 1.0),
                ("balance_start_voltage", 0.0),
            ]);
        }
        let off = with(vector("jk04-3.3-settings"), 114, &[0]);
        reads(&translated(off), &[("balancer_enable", 0.0)]);
    }

    #[test]
    fn info_up_to_the_passcode() {
        let raw = vector("jk04-3.3-info");
        let f = translated(raw);
        for (key, want) in [
            ("model", "JK-B2A16S"),
            ("hardware_version", "3.0"),
            ("firmware_version", "3.3.0"),
            ("bt_name", "JK-TEST"),
            ("bt_passcode", "1111"),
            // The vector holds dummies in these; the protocol does not name them.
            ("manufacturing_date", ""),
            ("serial", ""),
            ("setup_passcode", ""),
        ] {
            assert_eq!(read(&f, key), Value::Text(want.into()), "{key}");
        }
        reads(&f, &[("total_run_time", 36_867_600.0), ("power_on_count", 19.0)]);
    }

    /// Every slot, each with a value of its own; the captures have 16 cells.
    #[test]
    fn all_24_cells_and_leads_go_to_their_own_slot() {
        let mut raw = vector("jk04-3.3-telemetry");
        for i in 0..24usize {
            raw = with(raw, 6 + 4 * i, &(3.0 + i as f32 / 100.0).to_le_bytes());
            raw = with(raw, 102 + 4 * i, &(0.1 + i as f32 / 1000.0).to_le_bytes());
        }
        let raw = with(raw, 210, &0x0080_0001u32.to_le_bytes());
        let f = translated(with(raw, 214, &0x00FF_FFFFu32.to_le_bytes()));
        for i in 0..24usize {
            let volts = (3000 + 10 * i) as f64 / 1000.0;
            reads(&f, &[
                (&format!("cell_{:02}", i + 1), volts),
                (&format!("lead_resistance_{:02}", i + 1), (100 + i) as f64),
            ]);
        }
        reads(&f, &[
            ("cell_25", 0.0),
            ("cell_mask", 0x00FF_FFFF as f64),
            ("lead_resistance_25", 0.0),
            ("lead_resistance_alarms", 0x0080_0001 as f64),
        ]);
    }

    #[test]
    fn balancer_states_1_and_2_change_places() {
        for (raw, want) in [(0, 0.0), (1, 2.0), (2, 1.0), (3, 3.0), (255, 255.0)] {
            let f = translated(with(vector("jk04-8.0-telemetry"), 220, &[raw]));
            reads(&f, &[("balance_state", want)]);
        }
        // The words the readers have for them.
        let word = |n| crate::values::BALANCE_STATES.iter().find(|s| s.0 == n).unwrap().1;
        assert_eq!(word(1), "Discharging the highest cell");
        assert_eq!(word(2), "Charging the lowest cell");
    }

    #[test]
    fn highest_and_lowest_are_the_first_among_the_cells_of_the_mask() {
        let frame = |mask: u32, volts: &[(usize, f32)]| {
            let mut raw = with(vector("jk04-3.3-telemetry"), 214, &mask.to_le_bytes());
            for i in 0..24 {
                raw = with(raw, 6 + 4 * i, &3.3f32.to_le_bytes());
            }
            for (i, v) in volts {
                raw = with(raw, 6 + 4 * i, &v.to_le_bytes());
            }
            translated(raw)
        };
        let all = 0x00FF_FFFF;
        for (what, f, max, min) in [
            ("one of each", frame(all, &[(23, 3.4), (22, 3.2)]), 23.0, 22.0),
            ("two of each", frame(all, &[(4, 3.4), (9, 3.4), (5, 3.2), (8, 3.2)]), 4.0, 5.0),
            // Less than a mV apart: shown as the same voltage.
            ("alike in mV", frame(all, &[(4, 3.4), (9, 3.4002), (5, 3.2002), (8, 3.2)]), 4.0, 5.0),
            ("not in the mask", frame(0b0110, &[(0, 0.0), (2, 3.31), (3, 4.0)]), 2.0, 1.0),
        ] {
            assert_eq!(read(&f, "cell_max_index"), Value::Num(max), "{what}: highest");
            assert_eq!(read(&f, "cell_min_index"), Value::Num(min), "{what}: lowest");
        }
    }

    /// Index 0 would name cell 1.
    #[test]
    fn with_no_cell_in_the_mask_none_is_the_highest() {
        for (mask, want) in [(0u32, false), (0xFF00_0000, false), (1, true), (1 << 23, true)] {
            let raw = with(vector("jk04-3.3-telemetry"), 214, &mask.to_le_bytes());
            let f = translated(raw);
            for key in ["cell_max_index", "cell_min_index"] {
                assert_eq!(reports(field(key).unwrap(), &f), want, "{key}, mask {mask:#x}");
            }
            assert!(reports(field("cell_mask").unwrap(), &f), "mask {mask:#x}");
        }
    }

    #[test]
    fn the_head_stays_and_the_sum_is_good() {
        for name in FRAMES {
            let raw = with(vector(name), 5, &[0x5A]);
            let f = translated(raw);
            assert!(f[..6] == raw[..6], "{name}: head");
            assert!(sum8(&f[..299]) == f[299], "{name}: sum");
        }
    }

    #[test]
    fn a_cell_outside_0_to_5_volts_makes_the_frame_unreadable() {
        let raw = vector("jk04-3.3-telemetry");
        for i in 0..24 {
            let cell = |v: f32| with(raw, 6 + 4 * i, &v.to_le_bytes());
            for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.001, 5.001, 3367.0] {
                assert!(refused(cell(v)), "cell {}: {v}", i + 1);
            }
            for v in [0.0, -0.0, 5.0] {
                assert!(!refused(cell(v)), "cell {}: {v}", i + 1);
            }
        }
    }

    #[test]
    fn any_float_that_is_no_number_makes_the_frame_unreadable() {
        let telemetry = vector("jk04-8.0-telemetry");
        for at in (102..198).step_by(4).chain([202, 206, 222]) {
            for v in [f32::NAN, f32::INFINITY, 1e9] {
                assert!(refused(with(telemetry, at, &v.to_le_bytes())), "offset {at}: {v}");
            }
        }
        for v in [f64::NAN, f64::INFINITY, -1.0, 1e9] {
            assert!(refused(with(telemetry, 230, &v.to_le_bytes())), "offset 230: {v}");
        }
        for at in [38, 106, 110] {
            for v in [f32::NAN, f32::INFINITY, -1.0, 1e9] {
                let raw = with(vector("jk04-3.3-settings"), at, &v.to_le_bytes());
                assert!(refused(raw), "offset {at}: {v}");
            }
        }
    }

    #[test]
    fn a_frame_of_another_type_is_refused() {
        for kind in [0, 4, 5, 0xFF] {
            assert!(refused(with(vector("jk04-3.3-telemetry"), 4, &[kind])), "type {kind}");
        }
    }

    /// So that nothing of the raw frame shows up under a key it does not belong to.
    #[test]
    fn a_byte_no_table_names_changes_nothing() {
        for name in FRAMES {
            let raw = vector(name);
            let named = |i: usize| match raw[4] {
                1 => matches!(i, 34 | 38..=41 | 106..=114),
                2 => matches!(i, 6..=197 | 202..=217 | 220 | 222..=225 | 230..=237 | 286..=289),
                _ => matches!(i, 6..=77),
            };
            let f = translated(raw);
            for i in (6..299).filter(|&i| !named(i)) {
                let changed = translate(Frame::from(with(raw, i, &[!raw[i]])));
                assert!(changed.as_ref() == Some(&f), "{name}: offset {i}");
            }
        }
    }

    #[test]
    fn only_what_the_tables_name_is_reported() {
        let slots = |what: &str| (1..=24).map(|i| format!("{what}_{i:02}")).collect::<Vec<_>>();
        let mut want = [slots("cell"), slots("lead_resistance")].concat();
        want.extend(
            [
                "cell_mask",
                "cell_average",
                "cell_delta",
                "cell_max_index",
                "cell_min_index",
                "lead_resistance_alarms",
                "balance_state",
                "balance_current",
                "pack_voltage",
                "run_time",
                "cell_count",
                "power_off_voltage",
                "balance_trigger_delta",
                "max_balance_current",
                "balancer_enable",
                "model",
                "hardware_version",
                "firmware_version",
                "total_run_time",
                "power_on_count",
                "bt_name",
                "bt_passcode",
            ]
            .map(String::from),
        );
        want.sort();
        // Whatever the bytes are, as long as there is a cell.
        for body in [0x01, 0xFF] {
            let said = |b: Block| with([body; 300], 4, &[b as u8]);
            let mut got: Vec<_> = FIELDS
                .iter()
                .filter(|f| reports(f, &said(f.block)))
                .map(|f| f.key.to_string())
                .collect();
            got.sort();
            assert_eq!(got, want);
        }
    }
}
