//! JK02_32S: the BMSes with 32 cells, firmware 11 and newer. Its map is the program's own, so a
//! frame passes byte for byte as it is.
//!
//! What it sends grew with the firmware: where an older one has nothing the frame holds 0, or a
//! value that is something else. Told by the captures of 11.17, 11.26, 14.20, 15.38 and 19.27
//! (and 19.30); the versions between them are not known.

use crate::fields::{Block, Field, byte};
use crate::frame::Frame;

/// See `Protocol::translate`.
pub fn translate(raw: Frame) -> Option<Frame> {
    Some(raw)
}

/// The first byte of the info frame after the command map (150..181).
const INFO_TAIL: usize = 182;

/// See `Protocol::reports`. `firmware` is the major number of the version: what this protocol
/// sends grew with it. A 0 is shown as sent, so the frame is not asked.
pub fn reports(f: &Field, _frame: &[u8; 300], firmware: u32) -> bool {
    let since = match f.key {
        "charge_stage" | "charge_stage_time" => 15,
        // On 11.17 the heater current is a -7.722 A of no heater, and the smart sleep voltage
        // is the cell recognition voltage, 0.6 V.
        "heater_current" | "temperature_3" | "temperature_4" | "temperature_5" | "rtc"
        | "detailed_log_count" | "sleep_time_left" | "smart_sleep_voltage" | "smart_sleep_delay"
        | "discharge_utp" | "discharge_utp_recovery" | "heating_start" | "heating_stop"
        | "soc_100_voltage" | "soc_0_voltage" | "cell_rcv" | "cell_rfv" => 14,
        // Byte 21 of the info frame; 0 up to 15.38, the board's 16 on 19.27.
        "max_cells" => 14,
        // The ports, contacts, times and library versions: all 0 on 11.17, which lists none of
        // the codes that write them (0xA4 to 0xB8).
        _ if f.block == Block::Info && byte(f.block, f.addr) >= INFO_TAIL => 14,
        _ => return true,
    };
    firmware >= since
}

#[cfg(test)]
mod tests {
    use super::super::tests::vector;
    use super::*;
    use crate::fields::{FIELDS, Value, field, listed};
    use crate::guard::{Closed, writable};
    use crate::proto::Protocol;

    /// (key, the oldest major version of the firmware that sends it): the rows of the issues #6
    /// and, from `max_cells` on, #62.
    const ROWS: [(&str, u32); 47] = [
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
        ("max_cells", 14),
        ("distributor_id", 14),
        ("uart1_protocol", 14),
        ("can_protocol", 14),
        ("uart1_protocols", 14),
        ("hardware_option", 14),
        ("can_protocols", 14),
        ("uart2_protocol", 14),
        ("uart2_protocols", 14),
        ("buzzer_source", 14),
        ("dry1_source", 14),
        ("dry2_source", 14),
        ("mptl_version", 14),
        ("buzzer_trigger", 14),
        ("buzzer_release", 14),
        ("dry1_trigger", 14),
        ("dry1_release", 14),
        ("dry2_trigger", 14),
        ("dry2_release", 14),
        ("logging_period", 14),
        ("rcv_time", 14),
        ("rfv_time", 14),
        ("can_library_version", 14),
        ("emergency_duration", 14),
        ("uart3_protocol", 14),
        ("uart3_protocols", 14),
        ("rebulk_soc", 14),
        ("uart4_protocol", 14),
    ];

    const THRESHOLDS: [&str; 4] = ["soc_100_voltage", "soc_0_voltage", "cell_rcv", "cell_rfv"];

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
            match f.read(&frame("v11.17", f)) {
                Value::Num(v) => assert!((v - want).abs() < 1e-9, "{key}: {v}"),
                Value::Text(t) => assert!(t.is_empty(), "{key}"),
            }
        }
        // It says so itself: its command map has none of the codes that write the info frame's
        // tail, 14.20's most of them.
        let codes = |name: &str| {
            let info = vector(&format!("{name}-info"));
            let tail = FIELDS.iter().filter(|f| f.block == Block::Info);
            let tail = tail.filter(|f| byte(f.block, f.addr) >= INFO_TAIL);
            let writes = tail.filter_map(|f| f.write.as_ref());
            writes.filter(|w| listed(&info, w.code)).count()
        };
        assert_eq!((codes("v11.17"), codes("v14.20")), (0, 14));
    }

    /// The four thresholds go by the firmware alone (issue #63): at 0 V a BMS of 14 or newer
    /// still reports them, and they can be written; one of 11 to 13 has neither, whatever is there.
    #[test]
    fn a_threshold_of_0_v_can_be_set_from_firmware_14_on() {
        let info = vector("v19.30-info");
        for zero in [true, false] {
            let mut s = vector("v19.30-settings");
            for key in THRESHOLDS {
                let f = field(key).unwrap();
                let at = byte(f.block, f.addr);
                if zero {
                    s[at..at + 4].fill(0);
                    assert_eq!(f.show(&s, false), "0.000 V", "{key}");
                }
            }
            for key in THRESHOLDS {
                let f = field(key).unwrap();
                let r = f.request(&Value::Num(3.4)).unwrap();
                for (firmware, sent) in [(11, false), (13, false), (14, true), (19, true)] {
                    let p = Some(Ok(Protocol::Jk02_32s { firmware }));
                    assert_eq!(reports(f, &s, firmware), sent, "{key}, {firmware}");
                    let goes = writable(&r, p, Some(&s), Some(&info));
                    let want = if sent { Ok(()) } else { Err(Closed::NotReported) };
                    assert_eq!(goes, want, "{key}, {firmware}");
                }
            }
        }
    }

    /// What `docs/devices.md` counts: the settings an 11.17 does not send, so locks.
    #[test]
    fn firmware_11_locks_thirty_settings() {
        let locked = |f: &&Field| f.write.is_some() && !reports(f, &frame("v11.17", f), 11);
        assert_eq!(FIELDS.iter().filter(locked).count(), 30);
    }
}
