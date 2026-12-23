//! JK02 requests: 20 bytes, `AA 55 90 EB`, code, length, body, zero padding, sum8 checksum;
//! and the parser that turns the BMS's notifications back into frames and acks.

use crate::fields::{COMMANDS, FIELDS, Field};
use crate::proto::{Protocol, Unknown};
use std::fmt;
use std::ops::Deref;

/// One request, 20 bytes. Only the table makes one, so a code outside it never reaches the BMS
/// (spec 4): `read_info`, `read_settings`, `Field::request` and `command_request`.
///
/// ```compile_fail
/// // Not from bytes:
/// jkpulse::session::Session::new(std::time::Instant::now()).queue([0xAA; 20]);
/// ```
///
/// ```compile_fail
/// // Nor from a code of one's choosing:
/// let _ = jkpulse::frame::build(0x13, 0, &[]);
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Request([u8; 20]);

impl Request {
    pub fn code(&self) -> u8 {
        self.0[4]
    }

    pub fn bytes(&self) -> &[u8; 20] {
        &self.0
    }
}

/// The code only: a passcode write carries the new passcode.
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Request(0x{:02X})", self.code())
    }
}

/// Codes the app never sends (spec 4): building one is a bug, so it is refused here.
pub const NEVER: [u8; 4] = [0xFF, 0xA3, 0xC4, 0xFE];

/// Low byte of the sum of `b`.
pub fn sum8(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, &x| a.wrapping_add(x))
}

/// The codes a request may carry: the two reads, and every write and command of the table.
fn in_table(code: u8) -> bool {
    let writes = |f: &Field| f.write.as_ref().is_some_and(|w| w.code == code);
    matches!(code, 0x96 | 0x97)
        || FIELDS.iter().any(writes)
        || COMMANDS.iter().any(|c| c.code == code)
}

/// One request: `body` goes from byte 6 (at most 13 bytes), the rest is zero, byte 19 is the
/// checksum. A code in `NEVER` or outside the table is refused, with no override (spec 4).
pub(crate) fn build(code: u8, len: u8, body: &[u8]) -> Result<Request, String> {
    if NEVER.contains(&code) {
        return Err(format!("code 0x{code:02X} is never sent"));
    }
    if !in_table(code) {
        return Err(format!("code 0x{code:02X} is not in the field table"));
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
    Ok(Request(f))
}

/// Device info request (0x97).
pub fn read_info() -> Request {
    build(0x97, 0, &[]).expect("0x97 is a read")
}

/// Settings request (0x96).
pub fn read_settings() -> Request {
    build(0x96, 0, &[]).expect("0x96 is a read")
}

/// A frame from the BMS is always this long (header, type, counter, body, sum8).
pub const FRAME_LEN: usize = 300;

/// One whole 300-byte frame whose sum8 was good. Read it as `[u8; 300]` (`Deref`): what
/// `link::drive` hands on has the JK02_32S map, whatever the device speaks.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    bytes: Box<[u8; FRAME_LEN]>,
    protocol: Option<Result<Protocol, Unknown>>,
}

impl Frame {
    /// The protocol of the device that sent it, or why it is not known (then only an info frame
    /// is handed on). `None`: made of bytes, not come through `link::drive`.
    pub fn protocol(&self) -> Option<Result<Protocol, Unknown>> {
        self.protocol
    }

    /// This frame, sent by a device of `protocol`.
    pub(crate) fn from_device(self, protocol: Result<Protocol, Unknown>) -> Frame {
        Frame { protocol: Some(protocol), ..self }
    }

    /// Whether the device sent `f`, a field of this frame's block, at all: what it did not send
    /// reads as 0. A frame made of bytes is taken as it stands: every field.
    pub fn reports(&self, f: &Field) -> bool {
        match self.protocol {
            None => true,
            Some(Ok(p)) => p.reports(f, self),
            Some(Err(_)) => Protocol::COMMON_INFO.reports(f, self),
        }
    }
}

impl Deref for Frame {
    type Target = [u8; FRAME_LEN];

    fn deref(&self) -> &[u8; FRAME_LEN] {
        &self.bytes
    }
}

impl From<[u8; FRAME_LEN]> for Frame {
    fn from(b: [u8; FRAME_LEN]) -> Self {
        Frame { bytes: Box::new(b), protocol: None }
    }
}

/// The type and the counter, never the bytes: frame 0x03 holds both passcodes, and whatever
/// holds a frame (`Rx`, `Event`, a window's state) may be printed with `{:?}`.
impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Frame(type 0x{:02X}, counter {})", self[4], self[5])
    }
}

/// What the BMS says about a write (ack, code 0xC8, bytes 5 and 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AckStatus {
    Accepted,
    OutOfRange,
    Unsupported,
    Other(u8, u8),
}

/// One thing recovered from the byte stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rx {
    Frame(Frame),
    Ack(AckStatus),
}

/// Turns notifications, however the radio cut them, back into frames and acks.
#[derive(Default)]
pub struct Reassembler {
    buf: Vec<u8>,
    /// Frames and acks dropped because their sum8 was wrong.
    pub bad_sums: u32,
}

const FRAME_HEAD: [u8; 4] = [0x55, 0xAA, 0xEB, 0x90];
const ACK_HEAD: [u8; 4] = [0xAA, 0x55, 0x90, 0xEB];
const ACK_LEN: usize = 20;
const ACK_CODE: u8 = 0xC8;
/// The module's keep-alive line, sent as its own 4-byte notification about every 135 ms.
const AT: [u8; 4] = *b"AT\r\n";
/// Bytes past a message's length that the buffer may hold while module lines inside the message are
/// still being skipped (16 lines, over two seconds of them). More than that is no message.
const SLACK: usize = 64;

/// The first `n` bytes of `b` with every `AT\r\n` left out, and how many bytes of `b` that took.
/// `None` while `b` holds fewer than `n` such bytes.
fn without_at(b: &[u8], n: usize) -> Option<(Vec<u8>, usize)> {
    let (mut out, mut i) = (Vec::with_capacity(n), 0);
    while out.len() < n {
        if b[i..].starts_with(&AT) {
            i += AT.len();
        } else {
            out.push(*b.get(i)?);
            i += 1;
        }
    }
    Some((out, i))
}

fn sum_ok(m: &[u8]) -> bool {
    sum8(&m[..m.len() - 1]) == m[m.len() - 1]
}

impl Reassembler {
    /// Feeds one notification; returns everything that became complete, in stream order.
    ///
    /// Notification boundaries mean nothing: the bytes are appended to one buffer and a frame or an
    /// ack is cut out at its header. Bytes before a header are dropped.
    ///
    /// The one exception is the module's `AT\r\n` as a notification of its own: it never reaches the
    /// buffer, for the one-byte sum of a frame with it inside is good one time in 256. A line glued
    /// to a piece of a message is taken out when the sum is wrong as received (a frame that holds
    /// those bytes itself keeps them if its sum is good).
    pub fn push(&mut self, notification: &[u8]) -> Vec<Rx> {
        if notification == AT {
            return Vec::new();
        }
        self.buf.extend_from_slice(notification);
        let mut out = Vec::new();
        loop {
            let Some(at) = self.buf.windows(4).position(|w| w == FRAME_HEAD || w == ACK_HEAD) else {
                // No header yet: keep the last 3 bytes, which may be the start of one.
                let keep = self.buf.len().saturating_sub(3);
                self.buf.drain(..keep);
                return out;
            };
            self.buf.drain(..at);
            let is_frame = self.buf[0] == FRAME_HEAD[0];
            if !is_frame && self.buf.get(4).is_some_and(|&c| c != ACK_CODE) {
                self.buf.drain(..4); // `AA 55 90 EB` with another code is no ack of ours
                continue;
            }
            let want = if is_frame { FRAME_LEN } else { ACK_LEN };
            let raw = self.buf.get(..want).filter(|m| sum_ok(m)).map(|m| (m.to_vec(), want));
            let found = match raw {
                Some(m) => Some(m),
                None => match without_at(&self.buf, want) {
                    Some((m, used)) => sum_ok(&m).then_some((m, used)),
                    None if self.buf.len() < want + SLACK => return out, // not all there yet
                    // A flood of module lines and still no whole message: give up on this header.
                    None => None,
                },
            };
            let Some((m, used)) = found else {
                self.bad_sums += 1;
                self.buf.drain(..4);
                continue;
            };
            self.buf.drain(..used);
            out.push(if is_frame {
                // Not `expect`: it would print the bytes, and frame 0x03 holds both passcodes.
                let Ok(bytes) = <[u8; FRAME_LEN]>::try_from(m) else {
                    unreachable!("a frame is cut to FRAME_LEN");
                };
                Rx::Frame(Frame::from(bytes))
            } else {
                Rx::Ack(match (m[5], m[6]) {
                    (1, 1) => AckStatus::Accepted,
                    (1, 0) => AckStatus::OutOfRange,
                    (1, 2) | (2, 0) => AckStatus::Unsupported,
                    (a, b) => AckStatus::Other(a, b),
                })
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::tests::vector;

    /// Space-separated hex bytes, 20 of them.
    fn hex(s: &str) -> [u8; 20] {
        let v: Vec<u8> = s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect();
        v.try_into().expect("20 bytes")
    }

    #[test]
    fn prepared_requests() {
        let info = hex("AA 55 90 EB 97 00 00 00 00 00 00 00 00 00 00 00 00 00 00 11");
        assert_eq!(read_info().bytes(), &info);
        let settings = hex("AA 55 90 EB 96 00 00 00 00 00 00 00 00 00 00 00 00 00 00 10");
        assert_eq!(read_settings().bytes(), &settings);
        assert_eq!(
            build(0x13, 4, &1000u32.to_le_bytes()).unwrap().bytes(),
            &hex("AA 55 90 EB 13 04 E8 03 00 00 00 00 00 00 00 00 00 00 00 7C")
        );
        assert_eq!(
            build(0x30, 4, &1u32.to_le_bytes()).unwrap().bytes(),
            &hex("AA 55 90 EB 30 04 01 00 00 00 00 00 00 00 00 00 00 00 00 AF")
        );
        assert_eq!(read_info().code(), 0x97);
    }

    #[test]
    fn never_sent_codes_refused() {
        // Pinned: a code taken out of NEVER by mistake fails here, not on a battery.
        assert_eq!(NEVER, [0xFF, 0xA3, 0xC4, 0xFE]);
        for c in NEVER {
            assert!(build(c, 0, &[]).is_err());
        }
    }

    #[test]
    fn codes_outside_the_table_refused() {
        // 0xC0: a UART1 write the table does not use (R9); 0xA1 / 0xA7: reads plan 3 adds.
        for c in [0x00, 0xA1, 0xA7, 0xC0] {
            assert!(build(c, 0, &[]).is_err(), "{c:#x}");
        }
    }

    #[test]
    fn body_over_13_bytes_refused() {
        assert!(build(0x9F, 14, &[b'a'; 14]).is_err());
    }

    #[test]
    fn body_of_13_bytes_fits() {
        let f = *build(0x9F, 13, &[b'a'; 13]).unwrap().bytes();
        assert_eq!(&f[6..19], &[b'a'; 13]);
        assert_eq!(f[19], sum8(&f[..19]));
    }

    /// A 300-byte frame (type 2, counter `c`) with a good sum. The body counts up in steps of one
    /// below 98, so it never holds a header by accident.
    fn fr(c: u8) -> Frame {
        let mut f = [0u8; FRAME_LEN];
        f[..4].copy_from_slice(&[0x55, 0xAA, 0xEB, 0x90]);
        f[4] = 2;
        f[5] = c;
        for (i, b) in f[6..299].iter_mut().enumerate() {
            *b = (i % 97) as u8 + 1;
        }
        f[299] = sum8(&f[..299]);
        Frame::from(f)
    }

    /// An ack with bytes 5 and 6 as given and a good sum.
    fn ack(b5: u8, b6: u8) -> Vec<u8> {
        let mut a = vec![0xAA, 0x55, 0x90, 0xEB, 0xC8, b5, b6];
        a.resize(19, 0);
        a.push(sum8(&a));
        a
    }

    const ATS: &[u8] = &AT;

    /// Pushes every piece into a fresh reassembler; everything it returned, in order.
    fn run(pieces: &[&[u8]]) -> (Vec<Rx>, u32) {
        let mut r = Reassembler::default();
        let out = pieces.iter().flat_map(|p| r.push(p)).collect();
        (out, r.bad_sums)
    }

    #[test]
    fn whole_frame_in_two_150_byte_halves() {
        let f = fr(1);
        let mut r = Reassembler::default();
        assert!(r.push(&f[..150]).is_empty());
        assert_eq!(r.push(&f[150..]), vec![Rx::Frame(f)]);
        assert_eq!(r.bad_sums, 0);
    }

    #[test]
    fn frame_in_odd_pieces() {
        let f = fr(1);
        let (a, b, c) = (4, 4 + 104, 4 + 104 + 154);
        let (out, bad) = run(&[&f[..a], &f[a..b], &f[b..c], &f[c..]]);
        assert_eq!(out, vec![Rx::Frame(f)]);
        assert_eq!(bad, 0);
    }

    #[test]
    fn at_lines_anywhere_dropped() {
        let f = fr(1);
        let want = vec![Rx::Frame(fr(1))];
        let (h1, h2) = (&f[..150], &f[150..]);
        let glue = |a: &[u8], b: &[u8]| [a, b].concat();
        // AT alone: nothing comes out, and it does not hurt the frame that follows.
        assert_eq!(run(&[ATS]), (vec![], 0));
        assert_eq!(run(&[ATS, h1, h2]), (want.clone(), 0)); // before
        assert_eq!(run(&[h1, ATS, h2]), (want.clone(), 0)); // between, a notification of its own
        assert_eq!(run(&[h1, h2, ATS]), (want.clone(), 0)); // after
        assert_eq!(run(&[ATS, h1, ATS, h2, ATS]), (want.clone(), 0)); // all of them
        // glued to the front, then the end, of the first half
        assert_eq!(run(&[&glue(ATS, h1), h2]), (want.clone(), 0));
        assert_eq!(run(&[&glue(h1, ATS), h2]), (want.clone(), 0));
        // glued to the front, then the end, of the second half
        assert_eq!(run(&[h1, &glue(ATS, h2)]), (want.clone(), 0));
        assert_eq!(run(&[h1, &glue(h2, ATS)]), (want, 0));
    }

    /// The check is one byte, so a line left between the halves would pass it in 256 of these
    /// 65536 frames, with every value after the line shifted by four bytes.
    #[test]
    fn at_line_between_the_halves_never_shifts_a_frame() {
        let mut f = vector("v19.30-telemetry");
        let mut r = Reassembler::default();
        let mut wrong = 0;
        for cell_1 in 0..=u16::MAX {
            f[6..8].copy_from_slice(&cell_1.to_le_bytes());
            f[299] = sum8(&f[..299]);
            let out = [&f[..150], ATS, &f[150..]].map(|n| r.push(n)).concat();
            wrong += u32::from(out != [Rx::Frame(Frame::from(f))]);
        }
        assert_eq!((wrong, r.bad_sums), (0, 0), "wrong frames, bad sums");
    }

    #[test]
    fn at_bytes_inside_a_good_frame_are_kept() {
        let mut f = *fr(1);
        f[100..104].copy_from_slice(ATS);
        f[299] = sum8(&f[..299]);
        let (out, bad) = run(&[&f[..150], &f[150..]]);
        assert_eq!(out, vec![Rx::Frame(Frame::from(f))]);
        assert_eq!(bad, 0);
    }

    #[test]
    fn ack_statuses() {
        for (b5, b6, st) in [
            (1, 1, AckStatus::Accepted),
            (1, 0, AckStatus::OutOfRange),
            (1, 2, AckStatus::Unsupported),
            (2, 0, AckStatus::Unsupported),
            (3, 7, AckStatus::Other(3, 7)),
        ] {
            assert_eq!(run(&[&ack(b5, b6)]), (vec![Rx::Ack(st)], 0));
        }
        // The accepted ack as the doc prints it.
        let doc = hex("AA 55 90 EB C8 01 01 00 00 00 00 00 00 00 00 00 00 00 00 44");
        assert_eq!(ack(1, 1), doc);
        assert_eq!(run(&[&doc]), (vec![Rx::Ack(AckStatus::Accepted)], 0));
    }

    #[test]
    fn ack_split_16_plus_4() {
        let a = ack(1, 1);
        let mut r = Reassembler::default();
        assert!(r.push(&a[..16]).is_empty());
        assert_eq!(r.push(&a[16..]), vec![Rx::Ack(AckStatus::Accepted)]);
        assert_eq!(r.bad_sums, 0);
    }

    #[test]
    fn ack_between_frames_in_one_notification() {
        let (a, b) = (fr(1), fr(2));
        let mut r = Reassembler::default();
        assert!(r.push(&a[..250]).is_empty());
        let mid = [&a[250..], &ack(1, 1)[..], &b[..50]].concat();
        assert_eq!(r.push(&mid), vec![Rx::Frame(a), Rx::Ack(AckStatus::Accepted)]);
        assert_eq!(r.push(&b[50..]), vec![Rx::Frame(b)]);
        assert_eq!(r.bad_sums, 0);
    }

    #[test]
    fn bad_sum_resyncs() {
        let mut bad = *fr(1);
        bad[299] ^= 0xFF;
        let good = fr(2);
        let (out, n) = run(&[&bad[..], &good[..]]);
        assert_eq!(out, vec![Rx::Frame(good)]);
        assert_eq!(n, 1);
    }

    #[test]
    fn bad_ack_sum_resyncs() {
        let mut a = ack(1, 1);
        a[19] ^= 0xFF;
        let (out, n) = run(&[&a, &ack(1, 0)]);
        assert_eq!(out, vec![Rx::Ack(AckStatus::OutOfRange)]);
        assert_eq!(n, 1);
    }

    #[test]
    fn header_then_endless_at_stays_bounded() {
        let mut r = Reassembler::default();
        assert!(r.push(&fr(1)[..100]).is_empty());
        for _ in 0..10_000 {
            assert!(r.push(ATS).is_empty());
            assert!(r.buf.len() < FRAME_LEN + SLACK + ATS.len());
        }
        assert_eq!(r.bad_sums, 0);
        // The stream is not stuck: the next good frame still comes out.
        assert_eq!(r.push(&fr(2)[..]), vec![Rx::Frame(fr(2))]);
    }

    /// Lines that do reach the buffer, two to a notification: the header is given up.
    #[test]
    fn header_then_endless_glued_at_stays_bounded() {
        let mut r = Reassembler::default();
        assert!(r.push(&fr(1)[..100]).is_empty());
        let two = [ATS, ATS].concat();
        for _ in 0..10_000 {
            assert!(r.push(&two).is_empty());
            assert!(r.buf.len() < FRAME_LEN + SLACK + two.len());
        }
        assert_eq!(r.bad_sums, 1);
        assert_eq!(r.push(&fr(2)[..]), vec![Rx::Frame(fr(2))]);
    }

    #[test]
    fn one_byte_per_push() {
        let stream = [&fr(1)[..], &ack(1, 1), &fr(2)[..]].concat();
        let mut r = Reassembler::default();
        let out: Vec<Rx> = stream.iter().flat_map(|&b| r.push(&[b])).collect();
        assert_eq!(out, vec![Rx::Frame(fr(1)), Rx::Ack(AckStatus::Accepted), Rx::Frame(fr(2))]);
        assert_eq!(r.bad_sums, 0);
    }

    /// The Task 0 bench run from its first frame 0x02 on (so no frame 0x03 is in it): 583
    /// notifications as the radio cut them (16 to 509 bytes, `AT` lines among them), each a
    /// record of u32 LE milliseconds, u16 LE length and the bytes. Every frame comes out whole
    /// and in order. Messages hold indices and counts only: the CI log is public.
    #[test]
    fn replay_of_bench_notifications() {
        let raw: &[u8] = include_bytes!("../tests/vectors/notifications.raw");
        let (mut r, mut out, mut at, mut records) = (Reassembler::default(), vec![], 0, 0);
        while at < raw.len() {
            let len = u16::from_le_bytes([raw[at + 4], raw[at + 5]]) as usize;
            out.extend(r.push(&raw[at + 6..at + 6 + len]));
            at += 6 + len;
            records += 1;
        }
        assert_eq!((records, at), (583, raw.len()), "whole records");
        assert_eq!(r.bad_sums, 0);
        let frames: Vec<&Frame> = out
            .iter()
            .filter_map(|x| match x {
                Rx::Frame(f) => Some(f),
                Rx::Ack(_) => None,
            })
            .collect();
        for (i, f) in frames.iter().enumerate() {
            assert!(sum8(&f[..299]) == f[299], "frame {i}: bad sum");
            assert!(f[4] == 2, "frame {i}: type {}", f[4]);
            let prev = frames[i.saturating_sub(1)][5];
            assert!(i == 0 || f[5] == prev.wrapping_add(1), "frame {i}: counter not consecutive");
        }
        assert_eq!((frames.len(), out.len() - frames.len()), (148, 0), "frames, acks");
    }

    #[test]
    fn header_split_across_notifications() {
        let (f, a) = (fr(1), ack(1, 1));
        for cut in 1..4 {
            let (out, bad) = run(&[&f[..cut], &f[cut..]]);
            assert_eq!((out, bad), (vec![Rx::Frame(fr(1))], 0), "frame, cut {cut}");
            let (out, bad) = run(&[&a[..cut], &a[cut..]]);
            assert_eq!((out, bad), (vec![Rx::Ack(AckStatus::Accepted)], 0), "ack, cut {cut}");
            // With stray bytes ahead of it, so the header's start is the tail of a longer buffer.
            let (out, bad) = run(&[&[ATS, &f[..cut]].concat(), &f[cut..]]);
            assert_eq!((out, bad), (vec![Rx::Frame(fr(1))], 0), "frame after AT, cut {cut}");
        }
    }
}
