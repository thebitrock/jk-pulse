//! The ATT PDUs the Linux link needs, as pure functions: requests are built, responses parsed,
//! and the FFE1 characteristics picked. Handles are little-endian on the wire. A parser returns
//! the entries that parsed cleanly and never panics: an error response, a short or a malformed
//! PDU gives an empty list or drops the truncated last entry. `discover` runs the whole lookup
//! over any request / answer function; on Linux `AttLink` runs it over its own socket.

use crate::gatt::{self, PickError, WriteKind};
use crate::link::unsupported;
use std::io;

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

const UUID_FFE0: u16 = 0xFFE0;
const UUID_FFE1: u16 = 0xFFE1;
const UUID_CCCD: u16 = 0x2902;
/// The Error Response code that ends a discovery normally.
const ATTR_NOT_FOUND: u8 = 0x0A;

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

/// The FFE1 characteristics: (write handle, write-without-response, notify handle), picked by
/// `gatt::pick_ffe1` like on every transport. The module has either one FFE1 that does both
/// (props 0x14, 0x1c) or one to write and one to notify (0x0c and 0x12).
pub fn pick_ffe1(chars: &[CharDecl]) -> Result<(u16, bool, u16), PickError> {
    let ffe1: Vec<&CharDecl> = chars.iter().filter(|c| c.uuid16 == Some(UUID_FFE1)).collect();
    let props: Vec<gatt::Char> = ffe1.iter().map(|c| gatt::Char { props: c.props }).collect();
    let (write, notify, kind) = gatt::pick_ffe1(&props)?;
    Ok((ffe1[write].value, kind == WriteKind::WithoutResponse, ffe1[notify].value))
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

/// Finds FFE0, its FFE1 and the CCCD. `ask` sends one request PDU and returns its answer: the
/// response or an Error Response to it.
pub fn discover(mut ask: impl FnMut(&[u8]) -> io::Result<Vec<u8>>) -> io::Result<Handles> {
    // What an FFE0 with characteristics lacks it will always lack: a lasting failure, not worth
    // a retry. No FFE0, or an empty one, contradicts the scan (it lists only modules that
    // advertise FFE0): a GATT server not ready yet, passing as on Windows and macOS.
    let missing = |what| unsupported(format!("discovery: {what}"));
    let absent = |what| io::Error::new(io::ErrorKind::NotFound, format!("discovery: {what}"));
    let services = walk(&mut ask, "services", (1, 0xFFFF), |s, _| group_type_req(s), |r| {
        parse_group_type(r).into_iter().map(|e| (e.1, e)).collect()
    })?;
    let (first, last, _) = services
        .into_iter()
        .find(|e| e.2 == Some(UUID_FFE0))
        .ok_or_else(|| absent("no service FFE0"))?;
    let chars = walk(&mut ask, "characteristics", (first, last), by_type_req, |r| {
        parse_by_type(r).into_iter().map(|c| (c.decl, c)).collect()
    })?;
    let (write, write_cmd, notify) = pick_ffe1(&chars).map_err(|e| match e {
        PickError::NoFfe1 if chars.is_empty() => absent("service FFE0 is empty"),
        PickError::NoFfe1 => missing("service FFE0 has no characteristic FFE1"),
        PickError::NoWrite => missing("FFE1 has no write property"),
        PickError::NoNotify => missing("FFE1 has no notify property"),
    })?;
    // The CCCD sits after the notify value, before the next declaration (or the service's end).
    let end = chars.iter().map(|c| c.decl).filter(|&d| d > notify).min().map_or(last, |d| d - 1);
    let cccd = if notify < end {
        let descs = walk(&mut ask, "descriptors", (notify + 1, end), find_info_req, |r| {
            parse_find_info(r).into_iter().map(|e| (e.0, e)).collect()
        })?;
        descs.into_iter().find(|e| e.1 == UUID_CCCD).map(|e| e.0)
    } else {
        None
    };
    let cccd = cccd.ok_or_else(|| missing("FFE1 has no CCCD (0x2902)"))?;
    Ok(Handles { write, write_cmd, notify, cccd })
}

/// Asks for `start..=end` again and again from past the last handle answered, until Attribute
/// Not Found, the end of the range, or a handle that does not advance. `parse` gives each entry
/// with the handle it ends at. Another Error Response, or a response with no entry, is an error.
fn walk<T>(
    ask: &mut impl FnMut(&[u8]) -> io::Result<Vec<u8>>,
    what: &str,
    (mut start, end): (u16, u16),
    req: impl Fn(u16, u16) -> Vec<u8>,
    parse: impl Fn(&[u8]) -> Vec<(u16, T)>,
) -> io::Result<Vec<T>> {
    let mut all = Vec::new();
    while start <= end {
        let pdu = req(start, end);
        let rsp = ask(&pdu)?;
        match rsp[..] {
            [0x01, op, _, _, ATTR_NOT_FOUND] if op == pdu[0] => break,
            [0x01, op, _, _, code] if op == pdu[0] => {
                return Err(io::Error::other(format!("discovery: {what}: ATT error 0x{code:02X}")));
            }
            _ => {}
        }
        let got = parse(&rsp);
        let Some(&(last, _)) = got.last() else {
            return Err(io::Error::other(format!("discovery: {what}: malformed response")));
        };
        all.extend(got.into_iter().map(|e| e.1));
        match last.checked_add(1) {
            Some(next) if next > start => start = next,
            _ => break,
        }
    }
    Ok(all)
}

#[cfg(target_os = "linux")]
pub use socket::AttLink;

/// The Linux link: an ATT client on an L2CAP socket of its own, beside `bluetoothd` (spec 5).
#[cfg(target_os = "linux")]
mod socket {
    use super::{Handles, discover, notification, write_pdu};
    use crate::frame::Request;
    use crate::link::Link;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::time::{Duration, Instant};

    /// Not in `libc`.
    const BTPROTO_L2CAP: libc::c_int = 0;
    /// The ATT channel of an LE link.
    const ATT_CID: u16 = 4;
    const BDADDR_LE_PUBLIC: u8 = 1;
    const BDADDR_LE_RANDOM: u8 = 2;
    const MTU: u16 = 517;
    /// How long the socket's connect may take (the kernel's own limit is 40 s).
    const CONNECT: Duration = Duration::from_secs(15);
    /// How long a request of the connect sequence waits for its answer.
    const ANSWER: Duration = Duration::from_secs(5);
    /// Larger than any ATT PDU: a SEQPACKET read cuts what does not fit.
    const BUF: usize = 1024;

    /// The kernel's `struct sockaddr_l2` (not in `libc`).
    #[repr(C)]
    struct SockaddrL2 {
        family: libc::sa_family_t,
        psm: u16,
        /// The address with its bytes reversed (least significant first).
        bdaddr: [u8; 6],
        cid: u16,
        bdaddr_type: u8,
    }

    fn sockaddr(bdaddr: [u8; 6], bdaddr_type: u8) -> SockaddrL2 {
        let family = libc::AF_BLUETOOTH as libc::sa_family_t;
        SockaddrL2 { family, psm: 0, bdaddr, cid: ATT_CID.to_le(), bdaddr_type }
    }

    /// The socket address of the BMS at `addr` (see `AttLink::connect`).
    fn peer(addr: [u8; 6], random: bool) -> SockaddrL2 {
        let mut rev = addr;
        rev.reverse();
        sockaddr(rev, if random { BDADDR_LE_RANDOM } else { BDADDR_LE_PUBLIC })
    }

    fn check(r: libc::c_int) -> io::Result<()> {
        if r == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    const OUT_OF_RANGE: &str = "the BMS is out of range, or another app holds it";
    const NO_ADAPTER: &str = "the Bluetooth adapter is off or gone";
    const REFUSED: &str = "the Bluetooth adapter or the BMS refused the connection";
    const BUSY: &str = "the Bluetooth adapter or the BMS is busy with another connection";

    /// `e`, a failure to connect, with what it means put before the system's text; its kind stays
    /// (`link::lasting`). `at_limit`: the time was over. The kernel then ends the wait with
    /// EINPROGRESS, or its own timer of the same length does first, with ECONNREFUSED.
    fn in_words(e: io::Error, at_limit: bool) -> io::Error {
        let words = match e.raw_os_error() {
            _ if at_limit => OUT_OF_RANGE,
            Some(libc::EINPROGRESS | libc::ETIMEDOUT | libc::EHOSTDOWN) => OUT_OF_RANGE,
            // "No route to host" is no adapter that is up, not a BMS that is far away.
            Some(libc::EHOSTUNREACH | libc::ENODEV | libc::ENETDOWN | libc::EAFNOSUPPORT) => {
                NO_ADAPTER
            }
            Some(libc::ECONNREFUSED) => REFUSED,
            Some(libc::EBUSY | libc::EALREADY | libc::EMLINK) => BUSY,
            _ => return e,
        };
        io::Error::new(e.kind(), format!("{words}: {e}"))
    }

    /// Connects `fd` to the socket address `to`, for at most `limit`, by the socket's send
    /// timeout (a later send has the same limit). `A` is a `sockaddr_*` struct.
    fn dial<A>(fd: &OwnedFd, to: &A, limit: Duration) -> io::Result<()> {
        let tv = libc::timeval {
            tv_sec: limit.as_secs() as libc::time_t,
            tv_usec: limit.subsec_micros() as libc::suseconds_t,
        };
        let (fd, len) = (fd.as_raw_fd(), size_of_val(&tv) as libc::socklen_t);
        let (level, name) = (libc::SOL_SOCKET, libc::SO_SNDTIMEO);
        // SAFETY: `tv` is a timeval of `len` bytes that outlives the call.
        check(unsafe { libc::setsockopt(fd, level, name, (&raw const tv).cast(), len) })?;
        let t0 = Instant::now();
        // SAFETY: `to` is readable for `size_of::<A>()` bytes during the call.
        let r = unsafe { libc::connect(fd, (&raw const *to).cast(), size_of::<A>() as _) };
        // The kernel counts in ticks and may be a little early.
        check(r).map_err(|e| in_words(e, t0.elapsed() >= limit.mul_f32(0.95)))
    }

    /// A connected BMS. The socket closes when this is dropped.
    pub struct AttLink {
        fd: OwnedFd,
        h: Handles,
        /// How long a request of the connect sequence waits for its answer.
        wait: Duration,
    }

    /// The steps after the socket's connect: MTU 517, discovery, notifications on.
    fn handshake(fd: OwnedFd, wait: Duration) -> io::Result<AttLink> {
        let none = Handles { write: 0, write_cmd: true, notify: 0, cccd: 0 };
        let mut link = AttLink { fd, h: none, wait };
        // Any answer will do: an Error Response leaves the MTU at 23, where a request fits.
        let m = MTU.to_le_bytes();
        link.ask(&[0x02, m[0], m[1]])?;
        link.h = discover(|pdu| link.ask(pdu))?;
        let c = link.h.cccd.to_le_bytes();
        let rsp = link.ask(&[0x12, c[0], c[1], 0x01, 0x00])?;
        if rsp != [0x13] {
            let e = format!("enabling notifications: answer {rsp:02X?}");
            return Err(io::Error::other(e));
        }
        Ok(link)
    }

    impl AttLink {
        /// Connects to `addr`, given in the order it is written (the first byte of the text form
        /// first), a random address if `random`. Then: MTU 517, discovery, notifications on. The
        /// BMS's own requests are read and dropped, never answered. Each answer is waited for
        /// 5 s, the connect itself 15 s.
        pub fn connect(addr: [u8; 6], random: bool) -> io::Result<AttLink> {
            crate::bt::radio_allowed()?;
            let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC;
            // SAFETY: socket(2) with plain integer arguments; the result is checked below.
            let raw = unsafe { libc::socket(libc::AF_BLUETOOTH, kind, BTPROTO_L2CAP) };
            if raw < 0 {
                return Err(in_words(io::Error::last_os_error(), false));
            }
            // SAFETY: `raw` is a fresh descriptor nothing else owns; it is closed on every path.
            let fd = unsafe { OwnedFd::from_raw_fd(raw) };
            let any = sockaddr([0; 6], BDADDR_LE_PUBLIC);
            let len = size_of::<SockaddrL2>() as libc::socklen_t;
            // SAFETY: `any` is a sockaddr_l2 of `len` bytes that outlives the call.
            check(unsafe { libc::bind(fd.as_raw_fd(), (&raw const any).cast(), len) })?;
            dial(&fd, &peer(addr, random), CONNECT)?;
            handshake(fd, ANSWER)
        }

        /// Sends a request and waits for its answer: the response (opcode + 1) or an Error
        /// Response to it. Anything else that comes meanwhile is dropped.
        fn ask(&mut self, pdu: &[u8]) -> io::Result<Vec<u8>> {
            self.write(pdu)?;
            let until = Instant::now() + self.wait;
            while let Some(rsp) = self.read(until)? {
                let answer = matches!(rsp[..], [op, ..] if op == pdu[0] + 1)
                    || matches!(rsp[..], [0x01, op, ..] if op == pdu[0]);
                if answer {
                    return Ok(rsp);
                }
            }
            let e = format!("no answer to ATT request 0x{:02X} in {:?}", pdu[0], self.wait);
            Err(io::Error::new(io::ErrorKind::TimedOut, e))
        }

        fn write(&mut self, pdu: &[u8]) -> io::Result<()> {
            let (fd, flags) = (self.fd.as_raw_fd(), libc::MSG_NOSIGNAL); // dead link: no SIGPIPE
            // SAFETY: `pdu` is readable for its whole length during the call.
            let n = unsafe { libc::send(fd, pdu.as_ptr().cast(), pdu.len(), flags) };
            if n < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
        }

        /// One PDU, or `None` once `until` has passed. A closed or failed socket is an error.
        fn read(&mut self, until: Instant) -> io::Result<Option<Vec<u8>>> {
            let fd = self.fd.as_raw_fd();
            loop {
                // In ms, rounded up: a wait never ends before `until`.
                let left = until.saturating_duration_since(Instant::now()).as_micros();
                let ms = left.div_ceil(1000).min(i32::MAX as u128) as i32;
                let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                // SAFETY: one valid pollfd for the duration of the call.
                let n = unsafe { libc::poll(&mut p, 1, ms) };
                if n == 0 {
                    return Ok(None);
                }
                if n > 0 {
                    let mut buf = vec![0u8; BUF];
                    // SAFETY: `buf` is writable for its whole length during the call.
                    let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
                    if n > 0 {
                        buf.truncate(n as usize);
                        return Ok(Some(buf));
                    }
                    if n == 0 {
                        let e = io::Error::new(io::ErrorKind::ConnectionAborted, "link closed");
                        return Err(e);
                    }
                }
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(e);
                }
            }
        }
    }

    impl Link for AttLink {
        fn send(&mut self, req: &Request) -> io::Result<()> {
            self.write(&write_pdu(&self.h, req.bytes()))
        }

        fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            let until = Instant::now() + wait;
            while let Some(pdu) = self.read(until)? {
                if let Some(v) = notification(&pdu, self.h.notify) {
                    return Ok(Some(v.to_vec()));
                }
                // Anything else (the BMS's own requests among it) is dropped, never answered.
            }
            Ok(None)
        }
    }

    /// The connect sequence over a local socket pair, with a fake BMS on the other end.
    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::att::tests::{BENCH, BENCH_DISCOVERY, hex};
        use std::fs::File;
        use std::io::{Read, Write};
        use std::thread::{self, JoinHandle};

        /// A connected pair that keeps message boundaries, as the L2CAP socket does.
        fn pair() -> (OwnedFd, OwnedFd) {
            let mut fds = [0; 2];
            let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC;
            // SAFETY: `fds` has room for the two descriptors socketpair(2) writes.
            let r = unsafe { libc::socketpair(libc::AF_UNIX, kind, 0, fds.as_mut_ptr()) };
            assert_eq!(r, 0, "socketpair: {}", io::Error::last_os_error());
            // SAFETY: both are fresh descriptors that nothing else owns.
            unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
        }

        /// Our requests of the bench handshake, in order.
        fn bench_requests() -> Vec<Vec<u8>> {
            let mut q = vec![hex("02 05 02")];
            q.extend(BENCH_DISCOVERY.iter().map(|(q, _)| hex(q)));
            q.push(hex("12 0B 00 01 00"));
            q
        }

        /// Plays the bench BMS on `fd`: answers our n-th PDU with the bench's n-th answer, each
        /// time after its own MTU and Read By Group Type requests and an indication (all must
        /// stay unanswered); after the last answer, a notification on another handle, then one
        /// on ours. Returns every PDU it received, once the other end closes.
        fn bench_bms(fd: OwnedFd) -> JoinHandle<Vec<Vec<u8>>> {
            let mut answers = vec![hex("03 00 02")];
            answers.extend(BENCH_DISCOVERY.iter().map(|(_, a)| hex(a)));
            answers.push(hex("13"));
            let own = [hex("02 00 02"), hex("10 01 00 FF FF 00 28"), hex("1D 0C 00 01")];
            let after = [hex("1B 0C 00 01 02"), hex("1B 0A 00 AA 55")];
            thread::spawn(move || {
                let mut f = File::from(fd);
                let (mut got, mut buf) = (Vec::new(), [0u8; 1024]);
                while let Ok(n @ 1..) = f.read(&mut buf) {
                    got.push(buf[..n].to_vec());
                    let Some(a) = answers.get(got.len() - 1) else { continue };
                    let last = got.len() == answers.len();
                    for m in own.iter().chain([a]).chain(after.iter().filter(|_| last)) {
                        let _ = f.write_all(m);
                    }
                }
                got
            })
        }

        #[test]
        fn the_peer_is_the_address_reversed_and_its_type() {
            let addr = [0xC8, 0x01, 0x02, 0x03, 0x04, 0x05];
            for (random, kind) in [(false, 1), (true, 2)] {
                let p = peer(addr, random);
                assert_eq!(p.bdaddr, [0x05, 0x04, 0x03, 0x02, 0x01, 0xC8]);
                assert_eq!(p.bdaddr_type, kind, "random: {random}");
                assert_eq!((p.family, p.psm, p.cid), (31, 0, 4u16.to_le()));
            }
            assert_eq!(size_of::<SockaddrL2>(), 14);
        }

        /// A local socket whose queue is full never takes the connect: it ends at the limit, and
        /// is told as out of range whatever code the system gives (here EAGAIN).
        #[test]
        fn a_connect_nobody_takes_ends_at_the_limit() {
            let socket = || {
                let kind = libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC;
                // SAFETY: socket(2) with plain integer arguments; the result is checked.
                let raw = unsafe { libc::socket(libc::AF_UNIX, kind, 0) };
                assert!(raw >= 0, "socket: {}", io::Error::last_os_error());
                // SAFETY: a fresh descriptor that nothing else owns.
                unsafe { OwnedFd::from_raw_fd(raw) }
            };
            // SAFETY: all zeroes is a valid sockaddr_un.
            let mut at: libc::sockaddr_un = unsafe { std::mem::zeroed() };
            at.sun_family = libc::AF_UNIX as libc::sa_family_t;
            // An abstract name (it starts with a zero): no file to clean up.
            let name = format!("jkpulse-test-{}", std::process::id());
            for (to, from) in at.sun_path[1..].iter_mut().zip(name.bytes()) {
                *to = from as libc::c_char;
            }
            let len = size_of_val(&at) as libc::socklen_t;
            let server = socket();
            // SAFETY: `at` is a sockaddr_un of `len` bytes that outlives the call.
            check(unsafe { libc::bind(server.as_raw_fd(), (&raw const at).cast(), len) }).unwrap();
            // SAFETY: listen(2) with plain integer arguments.
            check(unsafe { libc::listen(server.as_raw_fd(), 0) }).unwrap();

            let limit = Duration::from_millis(200);
            let first = socket();
            dial(&first, &at, limit).unwrap(); // fills the queue
            let t0 = Instant::now();
            let e = dial(&socket(), &at, limit).unwrap_err();
            let took = t0.elapsed();
            assert!(took >= limit / 2 && took < Duration::from_secs(5), "{took:?}");
            assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
            assert!(e.to_string().starts_with(OUT_OF_RANGE), "{e}");
        }

        #[test]
        fn a_failed_connect_is_said_in_words() {
            let said = |code, at_limit| {
                let os = io::Error::from_raw_os_error(code);
                let e = in_words(io::Error::from_raw_os_error(code), at_limit);
                // The kind decides whether to try again; the system's text stays for a report.
                assert_eq!(e.kind(), os.kind(), "{os}");
                assert!(e.to_string().ends_with(&os.to_string()), "{e}");
                e.to_string().strip_suffix(&os.to_string()).unwrap().to_string()
            };
            for (code, words) in [
                (libc::EINPROGRESS, OUT_OF_RANGE),
                (libc::ETIMEDOUT, OUT_OF_RANGE),
                (libc::EHOSTDOWN, OUT_OF_RANGE),
                (libc::EHOSTUNREACH, NO_ADAPTER),
                (libc::ENODEV, NO_ADAPTER),
                (libc::ENETDOWN, NO_ADAPTER),
                (libc::EAFNOSUPPORT, NO_ADAPTER),
                (libc::ECONNREFUSED, REFUSED),
                (libc::EBUSY, BUSY),
                (libc::EALREADY, BUSY),
                (libc::EMLINK, BUSY),
            ] {
                assert_eq!(said(code, false), format!("{words}: "));
            }
            // The kernel's own timer may end the wait first, with "refused".
            assert_eq!(said(libc::ECONNREFUSED, true), format!("{OUT_OF_RANGE}: "));
            // Any other error stays as the system words it; a lasting one stays lasting.
            assert_eq!(said(libc::EACCES, false), "");
            assert_eq!(said(libc::EOPNOTSUPP, false), "");
            assert!(crate::link::lasting(&in_words(
                io::Error::from_raw_os_error(libc::EOPNOTSUPP),
                false
            )));
        }

        #[test]
        fn handshake_finds_bench_handles() {
            let (ours, theirs) = pair();
            let bms = bench_bms(theirs);
            let mut link = handshake(ours, ANSWER).unwrap();
            assert_eq!(link.h, BENCH);
            // The notification on 0x0C is dropped; ours comes through.
            assert_eq!(link.recv(ANSWER).unwrap(), Some(vec![0xAA, 0x55]));
            drop(link);
            bms.join().unwrap();
        }

        #[test]
        fn handshake_answers_no_bms_request() {
            let (ours, theirs) = pair();
            let bms = bench_bms(theirs);
            drop(handshake(ours, ANSWER).unwrap());
            // Exactly our requests: no MTU response (03), Error Response (01), Read By Group
            // Type response (11) or confirmation (1E) went back to the BMS.
            assert_eq!(bms.join().unwrap(), bench_requests());
        }

        #[test]
        fn handshake_times_out() {
            let (ours, theirs) = pair();
            // Never answers; sends its own MTU request every 20 ms for a second instead.
            let bms = thread::spawn(move || {
                let mut f = File::from(theirs);
                let _ = f.read(&mut [0u8; 64]);
                for _ in 0..50 {
                    if f.write_all(&[0x02, 0x00, 0x02]).is_err() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
            });
            let t0 = Instant::now();
            let Err(e) = handshake(ours, Duration::from_millis(200)) else { panic!("connected") };
            let took = t0.elapsed();
            assert_eq!(e.kind(), io::ErrorKind::TimedOut, "{e}");
            // One deadline: the PDUs dropped meanwhile do not push it back.
            let ok = took >= Duration::from_millis(200) && took < Duration::from_millis(800);
            assert!(ok, "{took:?}");
            bms.join().unwrap();
        }

        #[test]
        fn handshake_dead_peer() {
            let (ours, theirs) = pair();
            // Reads our MTU request, then hangs up without an answer.
            let bms = thread::spawn(move || {
                let _ = File::from(theirs).read(&mut [0u8; 64]);
            });
            let t0 = Instant::now();
            let Err(e) = handshake(ours, ANSWER) else { panic!("connected") };
            assert_eq!(e.kind(), io::ErrorKind::ConnectionAborted, "{e}");
            // At once, not after the 5 s timeout.
            assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
            bms.join().unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::lasting;
    use std::collections::VecDeque;

    /// Space-separated hex bytes.
    pub(super) fn hex(s: &str) -> Vec<u8> {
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
        assert_eq!(pick_ffe1(&chars), Ok((10, true, 10)));
    }

    #[test]
    fn pick_ffe1_two_characteristics() {
        let chars = [decl(9, 0x04, 10, 0xFFE1), decl(11, 0x10, 12, 0xFFE1)];
        assert_eq!(pick_ffe1(&chars), Ok((10, true, 12)));
        // The old module: FFE2 (handle 0x10, 0x04: a write command) before FFE1 (0x12, 0x1c, both):
        // FFE2 is not FFE1 and never wins.
        let chars = [decl(15, 0x04, 0x10, 0xFFE2), decl(17, 0x1C, 0x12, 0xFFE1)];
        assert_eq!(pick_ffe1(&chars), Ok((0x12, true, 0x12)));
        // The new module: FFE1 at 0x03 (0x0c) to write, FFE1 at 0x05 (0x12) to notify.
        let chars = [decl(2, 0x0C, 3, 0xFFE1), decl(4, 0x12, 5, 0xFFE1)];
        assert_eq!(pick_ffe1(&chars), Ok((3, true, 5)));
    }

    #[test]
    fn pick_ffe1_write_request_when_there_is_no_write_command() {
        assert_eq!(pick_ffe1(&[decl(9, 0x1A, 10, 0xFFE1)]), Ok((10, false, 10)));
    }

    #[test]
    fn pick_ffe1_needs_both_directions_on_ffe1() {
        assert_eq!(pick_ffe1(&[]), Err(PickError::NoFfe1));
        // No notify.
        assert_eq!(pick_ffe1(&[decl(9, 0x04, 10, 0xFFE1)]), Err(PickError::NoNotify));
        // No write.
        assert_eq!(pick_ffe1(&[decl(9, 0x10, 10, 0xFFE1)]), Err(PickError::NoWrite));
        // Properties fit, uuid does not (FFE2 / 128-bit).
        let other = CharDecl { decl: 9, props: 0x14, value: 10, uuid16: None };
        assert_eq!(pick_ffe1(&[decl(9, 0x14, 10, 0xFFE2), other]), Err(PickError::NoFfe1));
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

    /// A server that answers the expected requests in turn and fails the test on any other.
    fn server(script: &[(&str, &str)]) -> impl FnMut(&[u8]) -> io::Result<Vec<u8>> {
        let mut script: VecDeque<_> = script.iter().map(|(q, a)| (hex(q), hex(a))).collect();
        move |req| {
            let (q, a) = script.pop_front().unwrap_or_else(|| panic!("extra request {req:02X?}"));
            assert_eq!(req, q);
            Ok(a)
        }
    }

    pub(super) const BENCH: Handles = Handles { write: 10, write_cmd: true, notify: 10, cccd: 11 };

    /// The bench module's discovery, (request, answer); services and characteristics each come
    /// in two responses.
    pub(super) const BENCH_DISCOVERY: [(&str, &str); 7] = [
        ("10 01 00 FF FF 00 28", "11 06  01 00 07 00 00 18  08 00 11 00 E0 FF"),
        ("10 12 00 FF FF 00 28", "11 06  12 00 1A 00 59 FE"),
        // Attribute Not Found: the normal end of the list.
        ("10 1B 00 FF FF 00 28", "01 10 1B 00 0A"),
        ("08 08 00 11 00 03 28", "09 07  09 00 14 0A 00 E1 FF  0C 00 18 0D 00 E2 FF"),
        ("08 0D 00 11 00 03 28", "09 07  0F 00 08 10 00 E3 FF"),
        ("08 10 00 11 00 03 28", "01 08 10 00 0A"),
        // From after the notify value to before the next declaration (FFE2's, 0x0C).
        ("04 0B 00 0B 00", "05 01  0B 00 02 29"),
    ];

    #[test]
    fn discover_the_bench_module() {
        assert_eq!(discover(server(&BENCH_DISCOVERY)).unwrap(), BENCH);
    }

    #[test]
    fn discovery_fails_on_another_att_error() {
        // Insufficient authentication is no end of the list.
        let e = discover(server(&[("10 01 00 FF FF 00 28", "01 10 01 00 05")])).unwrap_err();
        assert!(e.to_string().contains("ATT error 0x05") && !lasting(&e), "{e}");
        // The right opcode with nothing in it neither.
        let e = discover(server(&[("10 01 00 FF FF 00 28", "11 06")])).unwrap_err();
        assert!(e.to_string().contains("malformed") && !lasting(&e), "{e}");
    }

    #[test]
    fn discover_the_module_with_two_ffe1() {
        // FFE0 is 0x01..=0x06: FFE1 at 0x03 (0x0C) to write, FFE1 at 0x05 (0x12) to notify, its
        // CCCD at 0x06.
        let h = discover(server(&[
            ("10 01 00 FF FF 00 28", "11 06  01 00 06 00 E0 FF"),
            ("10 07 00 FF FF 00 28", "01 10 07 00 0A"),
            ("08 01 00 06 00 03 28", "09 07  02 00 0C 03 00 E1 FF  04 00 12 05 00 E1 FF"),
            ("08 05 00 06 00 03 28", "01 08 05 00 0A"),
            ("04 06 00 06 00", "05 01  06 00 02 29"),
        ]));
        assert_eq!(h.unwrap(), Handles { write: 3, write_cmd: true, notify: 5, cccd: 6 });
    }

    #[test]
    fn discovery_loops_end_when_the_handle_does_not_advance() {
        let h = discover(server(&[
            ("10 01 00 FF FF 00 28", "11 06  08 00 11 00 E0 FF"),
            ("10 12 00 FF FF 00 28", "11 06  08 00 11 00 E0 FF"), // the same again
            ("08 08 00 11 00 03 28", "09 07  09 00 14 0A 00 E1 FF"),
            ("08 0A 00 11 00 03 28", "09 07  09 00 14 0A 00 E1 FF"), // the same again
            ("04 0B 00 11 00", "05 01  0B 00 02 29"),
            ("04 0C 00 11 00", "05 01  0B 00 02 29"), // the same again
        ]));
        assert_eq!(h.unwrap(), BENCH);
    }

    #[test]
    fn discovery_stops_at_handle_0xffff() {
        let h = discover(server(&[
            ("10 01 00 FF FF 00 28", "11 06  01 00 FF FF E0 FF"),
            ("08 01 00 FF FF 03 28", "09 07  02 00 14 03 00 E1 FF"),
            ("08 03 00 FF FF 03 28", "01 08 03 00 0A"),
            ("04 04 00 FF FF", "05 01  04 00 02 29  FF FF 00 29"),
        ]));
        assert_eq!(h.unwrap(), Handles { write: 3, write_cmd: true, notify: 3, cccd: 4 });
    }

    #[test]
    fn discovery_says_what_is_missing() {
        let with_chars = |rsp| {
            vec![
                ("10 01 00 FF FF 00 28", "11 06  08 00 11 00 E0 FF"),
                ("10 12 00 FF FF 00 28", "01 10 12 00 0A"),
                ("08 08 00 11 00 03 28", rsp),
                ("08 0A 00 11 00 03 28", "01 08 0A 00 0A"),
            ]
        };
        let mut no_cccd = with_chars("09 07  09 00 14 0A 00 E1 FF");
        // A user description (0x2901) and no 0x2902.
        no_cccd.push(("04 0B 00 11 00", "05 01  0B 00 01 29"));
        no_cccd.push(("04 0C 00 11 00", "01 04 0C 00 0A"));
        // No FFE0, or one with nothing in it, contradicts the scan (it lists only modules that
        // advertise FFE0): a GATT server not ready yet, passing as on Windows and macOS.
        let no_ffe0 = [
            ("10 01 00 FF FF 00 28", "11 06  01 00 07 00 00 18"),
            ("10 08 00 FF FF 00 28", "01 10 08 00 0A"),
        ];
        let empty_ffe0 = [
            ("10 01 00 FF FF 00 28", "11 06  08 00 11 00 E0 FF"),
            ("10 12 00 FF FF 00 28", "01 10 12 00 0A"),
            ("08 08 00 11 00 03 28", "01 08 08 00 0A"),
        ];
        for (script, what) in [(&no_ffe0[..], "no service FFE0"), (&empty_ffe0, "FFE0 is empty")] {
            let e = discover(server(script)).unwrap_err();
            assert!(e.to_string().contains(what) && !lasting(&e), "{what}: {e:?}");
            assert_eq!(e.kind(), io::ErrorKind::NotFound, "{what}");
        }
        // What an FFE0 with characteristics lacks it will always lack: lasting.
        let cases = [
            (with_chars("09 07  09 00 14 0A 00 E2 FF"), "no characteristic FFE1"),
            (with_chars("09 07  09 00 10 0A 00 E1 FF"), "FFE1 has no write property"),
            (with_chars("09 07  09 00 04 0A 00 E1 FF"), "FFE1 has no notify property"),
            (no_cccd, "FFE1 has no CCCD"),
        ];
        for (script, what) in cases {
            let e = discover(server(&script)).unwrap_err();
            assert!(e.to_string().contains(what), "{what}: {e}");
            assert!(lasting(&e), "{what}: a module that lacks it never gets it: {e:?}");
        }
    }
}
