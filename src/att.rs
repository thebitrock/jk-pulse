//! The ATT PDUs the Linux link needs, as pure functions: requests are built, responses parsed,
//! and the FFE1 characteristics picked. Handles are little-endian on the wire. A parser returns
//! the entries that parsed cleanly and never panics: an error response, a short or a malformed
//! PDU gives an empty list or drops the truncated last entry.

/// A characteristic declaration (attribute type 0x2803).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharDecl {
    /// Handle of the declaration itself.
    pub decl: u16,
    pub props: u8,
    /// Handle of the characteristic's value.
    pub value: u16,
    /// `None` for a 128-bit uuid: only the 16-bit ones matter here.
    pub uuid16: Option<u16>,
}

/// Where to talk to the BMS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handles {
    pub write: u16,
    /// Write Command (0x52, no answer) instead of Write Request (0x12).
    pub write_cmd: bool,
    pub notify: u16,
    pub cccd: u16,
}

const PROP_WRITE_CMD: u8 = 0x04;
const PROP_WRITE: u8 = 0x08;
const PROP_NOTIFY: u8 = 0x10;
const UUID_FFE1: u16 = 0xFFE1;

fn le16(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}

/// Read By Group Type Request for the primary services (0x2800) from `start` to the end.
pub fn group_type_req(start: u16) -> Vec<u8> {
    let s = start.to_le_bytes();
    vec![0x10, s[0], s[1], 0xFF, 0xFF, 0x00, 0x28]
}

/// Read By Group Type Response: (first handle, last handle, uuid16) per service.
pub fn parse_group_type(rsp: &[u8]) -> Vec<(u16, u16, Option<u16>)> {
    // Entry = start, end, uuid (2 or 16 bytes): 6 or 20 bytes long.
    let [0x11, len, rest @ ..] = rsp else { return vec![] };
    let len = *len as usize;
    if len < 4 {
        return vec![];
    }
    rest.chunks_exact(len)
        .map(|e| (le16(e), le16(&e[2..]), (len == 6).then(|| le16(&e[4..]))))
        .collect()
}

/// Read By Type Request for the characteristic declarations (0x2803) in `start..=end`.
pub fn by_type_req(start: u16, end: u16) -> Vec<u8> {
    let (s, e) = (start.to_le_bytes(), end.to_le_bytes());
    vec![0x08, s[0], s[1], e[0], e[1], 0x03, 0x28]
}

/// Read By Type Response to `by_type_req`: one `CharDecl` per declaration.
pub fn parse_by_type(rsp: &[u8]) -> Vec<CharDecl> {
    // Entry = declaration handle, props, value handle, uuid (2 or 16 bytes): 7 or 21 bytes long.
    let [0x09, len, rest @ ..] = rsp else { return vec![] };
    let len = *len as usize;
    if len < 5 {
        return vec![];
    }
    rest.chunks_exact(len)
        .map(|e| CharDecl {
            decl: le16(e),
            props: e[2],
            value: le16(&e[3..]),
            uuid16: (len == 7).then(|| le16(&e[5..])),
        })
        .collect()
}

/// Find Information Request for the handles in `start..=end`.
pub fn find_info_req(start: u16, end: u16) -> Vec<u8> {
    let (s, e) = (start.to_le_bytes(), end.to_le_bytes());
    vec![0x04, s[0], s[1], e[0], e[1]]
}

/// Find Information Response, format 1 (16-bit uuids) only: (handle, uuid16) pairs.
pub fn parse_find_info(rsp: &[u8]) -> Vec<(u16, u16)> {
    let [0x05, 0x01, rest @ ..] = rsp else { return vec![] };
    rest.chunks_exact(4).map(|e| (le16(e), le16(&e[2..]))).collect()
}

/// The FFE1 characteristics: (write handle, write-without-response, notify handle). The module
/// has either one FFE1 that does both (props 0x14) or one to write and one to notify. A write
/// command is preferred when the write handle allows it: it needs no answer.
pub fn pick_ffe1(chars: &[CharDecl]) -> Option<(u16, bool, u16)> {
    let mut ffe1 = chars.iter().filter(|c| c.uuid16 == Some(UUID_FFE1));
    let write = ffe1.clone().find(|c| c.props & (PROP_WRITE_CMD | PROP_WRITE) != 0)?;
    let notify = ffe1.find(|c| c.props & PROP_NOTIFY != 0)?;
    Some((write.value, write.props & PROP_WRITE_CMD != 0, notify.value))
}

/// Write Command (0x52) or Write Request (0x12) to the write handle.
pub fn write_pdu(h: &Handles, data: &[u8]) -> Vec<u8> {
    let w = h.write.to_le_bytes();
    let mut pdu = vec![if h.write_cmd { 0x52 } else { 0x12 }, w[0], w[1]];
    pdu.extend_from_slice(data);
    pdu
}

/// The value of a Handle Value Notification (0x1B) of `notify`; `None` for any other PDU.
pub fn notification(pdu: &[u8], notify: u16) -> Option<&[u8]> {
    match pdu {
        [0x1B, lo, hi, value @ ..] if u16::from_le_bytes([*lo, *hi]) == notify => Some(value),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Space-separated hex bytes.
    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    fn decl(decl: u16, props: u8, value: u16, uuid16: u16) -> CharDecl {
        CharDecl { decl, props, value, uuid16: Some(uuid16) }
    }

    #[test]
    fn requests() {
        assert_eq!(group_type_req(1), hex("10 01 00 FF FF 00 28"));
        assert_eq!(group_type_req(0x1234), hex("10 34 12 FF FF 00 28"));
        assert_eq!(by_type_req(8, 17), hex("08 08 00 11 00 03 28"));
        assert_eq!(find_info_req(10, 17), hex("04 0A 00 11 00"));
    }

    #[test]
    fn group_type_of_the_bench_module() {
        // Bench answer of 2026-12-20: GAP, FFE0, FE59 (three of the five services).
        let rsp = hex("11 06  01 00 07 00 00 18  08 00 11 00 E0 FF  12 00 1A 00 59 FE");
        assert_eq!(
            parse_group_type(&rsp),
            vec![(1, 7, Some(0x1800)), (8, 17, Some(0xFFE0)), (18, 26, Some(0xFE59))]
        );
    }

    #[test]
    fn group_type_128_bit_service_has_no_uuid16() {
        let mut rsp = hex("11 14  1B 00 1D 00");
        rsp.extend(0..16u8);
        assert_eq!(parse_group_type(&rsp), vec![(27, 29, None)]);
    }

    #[test]
    fn by_type_of_the_bench_module() {
        let rsp = hex(
            "09 07  09 00 14 0A 00 E1 FF  0C 00 18 0D 00 E2 FF  0F 00 08 10 00 E3 FF",
        );
        assert_eq!(
            parse_by_type(&rsp),
            vec![
                decl(9, 0x14, 10, 0xFFE1),
                decl(12, 0x18, 13, 0xFFE2),
                decl(15, 0x08, 16, 0xFFE3)
            ]
        );
    }

    #[test]
    fn by_type_128_bit_characteristic_has_no_uuid16() {
        let mut rsp = hex("09 15  20 00 12 21 00");
        rsp.extend(0..16u8);
        assert_eq!(
            parse_by_type(&rsp),
            vec![CharDecl { decl: 32, props: 0x12, value: 33, uuid16: None }]
        );
    }

    #[test]
    fn find_info_gives_the_cccd() {
        let rsp = hex("05 01  0A 00 E1 FF  0B 00 02 29");
        let info = parse_find_info(&rsp);
        assert_eq!(info, vec![(10, 0xFFE1), (11, 0x2902)]);
        assert_eq!(info.iter().find(|e| e.1 == 0x2902).map(|e| e.0), Some(11));
        // Format 2 (128-bit uuids) is not read.
        let mut wide = hex("05 02  0A 00");
        wide.extend(0..16u8);
        assert_eq!(parse_find_info(&wide), vec![]);
    }

    #[test]
    fn parsers_survive_garbage() {
        for rsp in [
            &[][..],
            &[0x11],
            &[0x11, 0x00],
            &[0x11, 0x03, 1, 2, 3],
            &[0x09, 0x04, 1, 2, 3, 4],
            &[0x05],
            &[0x05, 0x01, 1, 2, 3],
            &[0x01, 0x10, 0x01, 0x00, 0x0A],
            &[0x1B, 0x0A, 0x00, 0x01],
        ] {
            assert!(parse_group_type(rsp).is_empty(), "{rsp:02X?}");
            assert!(parse_by_type(rsp).is_empty(), "{rsp:02X?}");
            assert!(parse_find_info(rsp).is_empty(), "{rsp:02X?}");
        }
    }

    #[test]
    fn a_truncated_last_entry_is_dropped() {
        let rsp = hex("11 06  01 00 07 00 00 18  08 00 11 00 E0");
        assert_eq!(parse_group_type(&rsp), vec![(1, 7, Some(0x1800))]);
        let rsp = hex("09 07  09 00 14 0A 00 E1 FF  0C 00 18 0D");
        assert_eq!(parse_by_type(&rsp), vec![decl(9, 0x14, 10, 0xFFE1)]);
        let rsp = hex("05 01  0A 00 E1 FF  0B 00 02");
        assert_eq!(parse_find_info(&rsp), vec![(10, 0xFFE1)]);
    }

    #[test]
    fn pick_ffe1_one_characteristic_does_both() {
        let chars =
            [decl(9, 0x14, 10, 0xFFE1), decl(12, 0x18, 13, 0xFFE2), decl(15, 0x08, 16, 0xFFE3)];
        assert_eq!(pick_ffe1(&chars), Some((10, true, 10)));
    }

    #[test]
    fn pick_ffe1_two_characteristics() {
        let chars = [decl(9, 0x04, 10, 0xFFE1), decl(11, 0x10, 12, 0xFFE1)];
        assert_eq!(pick_ffe1(&chars), Some((10, true, 12)));
    }

    #[test]
    fn pick_ffe1_write_request_when_there_is_no_write_command() {
        assert_eq!(pick_ffe1(&[decl(9, 0x1A, 10, 0xFFE1)]), Some((10, false, 10)));
    }

    #[test]
    fn pick_ffe1_needs_both_directions_on_ffe1() {
        assert_eq!(pick_ffe1(&[]), None);
        // No notify.
        assert_eq!(pick_ffe1(&[decl(9, 0x04, 10, 0xFFE1)]), None);
        // No write.
        assert_eq!(pick_ffe1(&[decl(9, 0x10, 10, 0xFFE1)]), None);
        // Properties fit, uuid does not (FFE2 / 128-bit).
        let other = CharDecl { decl: 9, props: 0x14, value: 10, uuid16: None };
        assert_eq!(pick_ffe1(&[decl(9, 0x14, 10, 0xFFE2), other]), None);
    }

    #[test]
    fn write_pdu_command_or_request() {
        let mut h = Handles { write: 10, write_cmd: true, notify: 10, cccd: 11 };
        assert_eq!(write_pdu(&h, &[0xAA, 0x55, 0x90]), hex("52 0A 00 AA 55 90"));
        h.write_cmd = false;
        assert_eq!(write_pdu(&h, &[0xAA, 0x55, 0x90]), hex("12 0A 00 AA 55 90"));
    }

    #[test]
    fn notification_only_for_our_handle() {
        let pdu = hex("1B 0A 00 AA 55 90 EB");
        assert_eq!(notification(&pdu, 10), Some(&[0xAA, 0x55, 0x90, 0xEB][..]));
        assert_eq!(notification(&pdu, 12), None);
        // Another opcode (Write Response, Handle Value Indication) on the same handle.
        assert_eq!(notification(&hex("13 0A 00 AA"), 10), None);
        assert_eq!(notification(&hex("1D 0A 00 AA"), 10), None);
        // Too short.
        assert_eq!(notification(&hex("1B 0A"), 10), None);
        // Empty value is still a notification.
        assert_eq!(notification(&hex("1B 0A 00"), 10), Some(&[][..]));
    }
}
