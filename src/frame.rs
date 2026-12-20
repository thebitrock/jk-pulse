//! JK02 requests: 20 bytes, `AA 55 90 EB`, code, length, body, zero padding, sum8 checksum.

pub type Request = [u8; 20];

/// Codes the app never sends (spec 4): building one is a bug, so it is refused here.
pub const NEVER: [u8; 4] = [0xFF, 0xA3, 0xC4, 0xFE];

/// Low byte of the sum of `b`.
pub fn sum8(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, &x| a.wrapping_add(x))
}

/// One request: `body` goes from byte 6 (at most 13 bytes), the rest is zero, byte 19 is the checksum.
pub fn build(code: u8, len: u8, body: &[u8]) -> Result<Request, String> {
    if NEVER.contains(&code) {
        return Err(format!("code 0x{code:02X} is never sent"));
    }
    if body.len() > 13 {
        return Err(format!("body is {} bytes, at most 13 fit in a request", body.len()));
    }
    let mut f = [0u8; 20];
    f[..4].copy_from_slice(&[0xAA, 0x55, 0x90, 0xEB]);
    f[4] = code;
    f[5] = len;
    f[6..6 + body.len()].copy_from_slice(body);
    f[19] = sum8(&f[..19]);
    Ok(f)
}

/// Device info request (0x97).
pub fn read_info() -> Request {
    build(0x97, 0, &[]).expect("0x97 is not in NEVER")
}

/// Settings request (0x96).
pub fn read_settings() -> Request {
    build(0x96, 0, &[]).expect("0x96 is not in NEVER")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Space-separated hex bytes into a request.
    fn hex(s: &str) -> Request {
        let v: Vec<u8> = s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        v.try_into().expect("20 bytes")
    }

    #[test]
    fn prepared_requests() {
        assert_eq!(read_info(), hex("AA 55 90 EB 97 00 00 00 00 00 00 00 00 00 00 00 00 00 00 11"));
        assert_eq!(read_settings(), hex("AA 55 90 EB 96 00 00 00 00 00 00 00 00 00 00 00 00 00 00 10"));
        assert_eq!(
            build(0x13, 4, &1000u32.to_le_bytes()).unwrap(),
            hex("AA 55 90 EB 13 04 E8 03 00 00 00 00 00 00 00 00 00 00 00 7C")
        );
        assert_eq!(
            build(0x30, 4, &1u32.to_le_bytes()).unwrap(),
            hex("AA 55 90 EB 30 04 01 00 00 00 00 00 00 00 00 00 00 00 00 AF")
        );
    }

    #[test]
    fn never_sent_codes_refused() {
        for c in NEVER {
            assert!(build(c, 0, &[]).is_err());
        }
    }

    #[test]
    fn body_over_13_bytes_refused() {
        assert!(build(0x9F, 14, &[b'a'; 14]).is_err());
    }

    #[test]
    fn body_of_13_bytes_fits() {
        let f = build(0x9F, 13, &[b'a'; 13]).unwrap();
        assert_eq!(&f[6..19], &[b'a'; 13]);
        assert_eq!(f[19], sum8(&f[..19]));
    }
}
