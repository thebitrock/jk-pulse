//! JK02_32S: the BMSes with 32 cells, firmware 11 and newer. Its map is the program's own, so a
//! frame passes byte for byte as it is.
//!
//! What it sends grew with the firmware: where an older one has nothing the frame holds 0, or a
//! value that is something else. Told by the captures of 11.17, 11.26, 14.20, 15.38 and 19.27
//! (and 19.30); the versions between them are not known.

use crate::fields::{Field, Value};
use crate::frame::Frame;

/// See `Protocol::translate`.
pub fn translate(raw: Frame) -> Option<Frame> {
    Some(raw)
}

/// See `Protocol::reports`. `firmware` is the major number of the version: what this protocol
/// sends grew with it.
pub fn reports(f: &Field, frame: &[u8; 300], firmware: u32) -> bool {
    let since = match f.key {
        "charge_stage" | "charge_stage_time" => 15,
        // On 11.17 the heater current is a -7.722 A of no heater, and the smart sleep voltage
        // is the cell recognition voltage, 0.6 V.
        "heater_current" | "temperature_3" | "temperature_4" | "temperature_5" | "rtc"
        | "detailed_log_count" | "sleep_time_left" | "smart_sleep_voltage" | "smart_sleep_delay"
        | "discharge_utp" | "discharge_utp_recovery" | "heating_start" | "heating_stop" => 14,
        // And 0 V is no threshold, whatever the firmware.
        "soc_100_voltage" | "soc_0_voltage" | "cell_rcv" | "cell_rfv" => {
            return firmware >= 14 && f.read(frame) != Value::Num(0.0);
        }
        _ => return true,
    };
    firmware >= since
}

#[cfg(test)]
mod tests {
    use super::super::tests::vector;
    use super::*;
    use crate::fields::{Block, FIELDS, byte, field};

    /// (key, the oldest major version of the firmware that sends it): the rows of issue #6.
    const ROWS: [(&str, u32); 19] = [
        ("heater_current", 14),
        ("temperature_3", 14),
        ("temperature_4", 14),
        ("temperature_5", 14),
        ("rtc", 14),
        ("detailed_log_count", 14),
        ("sleep_time_left", 14),
        ("charge_stage", 15),
        ("charge_stage_time", 15),
        ("smart_sleep_voltage", 14),
        ("soc_100_voltage", 14),
        ("soc_0_voltage", 14),
        ("cell_rcv", 14),
        ("cell_rfv", 14),
        ("discharge_utp", 14),
        ("discharge_utp_recovery", 14),
        ("heating_start", 14),
        ("heating_stop", 14),
        ("smart_sleep_delay", 14),
    ];

    fn since(key: &str) -> u32 {
        ROWS.iter().find(|r| r.0 == key).map_or(0, |r| r.1)
    }

    /// The frame of `f`'s block from a device with this firmware; 14.20 and 15.38 have no
    /// settings frame among the vectors: 19.30's stands in.
    fn frame(name: &str, f: &Field) -> [u8; 300] {
        match f.block {
            Block::Telemetry => vector(&format!("{name}-telemetry")),
            Block::Info => vector(&format!("{name}-info")),
            Block::Settings if name == "v11.17" => vector("v11.17-settings"),
            Block::Settings => vector("v19.30-settings"),
        }
    }

    #[test]
    fn a_field_is_reported_from_the_firmware_that_sends_it() {
        for (name, firmware) in [("v11.17", 11), ("v14.20", 14), ("v15.38", 15), ("v19.30", 19)] {
            for f in FIELDS {
                let want = firmware >= since(f.key);
                assert_eq!(reports(f, &frame(name, f), firmware), want, "{}, {name}", f.key);
            }
        }
        // Between the captures, and past the newest.
        let f = field("charge_stage").unwrap();
        let t = vector("v19.30-telemetry");
        let at = |f, v| reports(f, &t, v);
        assert_eq!([12, 13, 14, 15, 20].map(|v| at(f, v)), [false, false, false, true, true]);
        let f = field("rtc").unwrap();
        assert_eq!([12, 13, 14, 20].map(|v| at(f, v)), [false, false, true, true]);
    }

    /// What 11.17 would show without `reports`: the reason for the rows.
    #[test]
    fn firmware_11_holds_no_such_values() {
        for (key, _) in &ROWS {
            let f = field(key).unwrap();
            let want = match *key {
                "heater_current" => -7.722,
                "smart_sleep_voltage" => 0.6,
                _ => 0.0,
            };
            let Value::Num(v) = f.read(&frame("v11.17", f)) else { panic!("{key}: a text") };
            assert!((v - want).abs() < 1e-9, "{key}: {v}");
        }
    }

    #[test]
    fn a_threshold_of_0_v_is_not_sent_by_any_firmware() {
        for key in ["soc_100_voltage", "soc_0_voltage", "cell_rcv", "cell_rfv"] {
            let f = field(key).unwrap();
            let mut s = vector("v19.30-settings");
            let at = byte(f.block, f.addr);
            s[at..at + 4].fill(0);
            assert_eq!([14, 15, 19].map(|v| reports(f, &s, v)), [false; 3], "{key}");
            s[at] = 1;
            assert_eq!([14, 15, 19].map(|v| reports(f, &s, v)), [true; 3], "{key}");
            // A value that is not 0 does not make up for an older firmware.
            assert!(!reports(f, &s, 11), "{key}");
        }
        // Elsewhere 0 is a value: a clock at 0, a heating limit of 0 °C.
        for key in ["rtc", "heating_stop", "smart_sleep_voltage"] {
            let f = field(key).unwrap();
            let mut z = [0; 300];
            z[4] = f.block as u8;
            assert!(reports(f, &z, 19), "{key}");
        }
    }
}
