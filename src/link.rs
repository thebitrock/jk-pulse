//! One connected BMS: the `Link` a transport gives (Linux's ATT socket, Windows' WinRT GATT link,
//! btleplug on macOS) and the blocking driver that runs a `Session` over it on its own thread.

use crate::fields::Block;
use crate::frame::{Frame, Reassembler, Request};
use crate::guard::{Closed, speaks_ours, writable};
use crate::proto::{Protocol, Told, Unknown, tell};
use crate::session::{Action, Event, Session};
use std::io;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

/// The longest wait for a notification: the session's clock ticks at least this often.
const POLL: Duration = Duration::from_millis(100);

/// A connected BMS with notifications on. It is written only a `Request`, so only the table's
/// codes reach the BMS:
///
/// ```compile_fail
/// // Not raw bytes:
/// fn raw(l: &mut dyn jkpulse::link::Link) {
///     let _ = l.send(&[0xAA; 20]);
/// }
/// ```
pub trait Link: Send {
    /// Writes one request to the BMS.
    fn send(&mut self, req: &Request) -> io::Result<()>;
    /// One notification value; `None` when `wait` passed without one. `Err`: the link is lost.
    fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>>;
}

/// A connect error that trying again will not change: this transport can never use the module as
/// it stands (an FFE0 with no FFE1, none to write or none to notify with). Marked by its
/// kind, never by its text; every other error (a timeout, a device not heard, a link lost) is
/// passing.
pub fn unsupported(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, why.into())
}

/// Whether `e` is a lasting failure (see `unsupported`): the hub stops reconnecting on it and the
/// CLI stops trying.
pub fn lasting(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::Unsupported
}

/// What the driver tells the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceEvent {
    /// A frame in it has the JK02_32S map and knows its protocol (`Frame::protocol`).
    Session(Event),
    /// A frame came that is not handed on: the protocol is not told yet or not known, or the
    /// frame cannot be read.
    Withheld,
    /// A request that was not sent, and never will be: the lock (`guard::writable`).
    Refused { code: u8, why: Closed },
    /// The link dropped or went silent; the driver has returned. `in_flight`: the request that got
    /// no answer, so what the BMS did with it is unknown (read it back after reconnecting).
    Lost { in_flight: Option<u8> },
}

/// Tells the protocol from the raw frames of one link, and turns them into what is handed on.
#[derive(Default)]
pub(crate) struct Reader {
    /// The protocol, or why it is not known; `None` until the frames that came tell it.
    pub(crate) protocol: Option<Result<Protocol, Unknown>>,
    /// The newest raw frame of each type (0x01, 0x02, 0x03).
    raw: [Option<Frame>; 3],
}

impl Reader {
    /// Takes in raw frame `f` and returns what to hand on now: nothing until the protocol is
    /// told, then the newest of each type that waited, then each frame as it comes. Of a device
    /// whose protocol is not known only the info frame, and of that only what every protocol
    /// has in the same place. `None`: the signs changed within the link, which no device does;
    /// one of the two is wrong, and nothing more may be read or written by either.
    pub(crate) fn take(&mut self, f: Frame) -> Option<Vec<Frame>> {
        let Some(slot) = self.raw.get_mut((f[4] as usize).wrapping_sub(1)) else {
            // A type the map has not: as it is, or refused by the translator.
            return Some(self.read(f).into_iter().collect());
        };
        *slot = Some(f.clone());
        let [settings, telemetry, info] = &self.raw;
        let told = match info.as_ref().map(|i| tell(i, settings.as_deref())) {
            None | Some(Told::Older) => None,
            Some(Told::Known(p)) => Some(Ok(p)),
            Some(Told::Unknown(why)) => Some(Err(why)),
        };
        let now = match self.protocol {
            Some(_) if told != self.protocol => return None,
            Some(_) => vec![f],
            None => [info, settings, telemetry].into_iter().flatten().cloned().collect(),
        };
        self.protocol = told;
        Some(now.into_iter().filter_map(|f| self.read(f)).collect())
    }

    /// `f` as it is handed on; `None`: it is not.
    fn read(&self, f: Frame) -> Option<Frame> {
        let protocol = self.protocol?;
        let read = match protocol {
            Ok(p) => p.translate(f),
            Err(_) if f[4] == Block::Info as u8 => Protocol::COMMON_INFO.translate(f),
            Err(_) => None,
        };
        read.map(|f| f.from_device(protocol))
    }

    /// `guard::writable` with the newest frames. A JK02_32S frame is the same raw and read.
    fn writable(&self, r: &Request) -> Result<(), Closed> {
        let [settings, _, info] = &self.raw;
        writable(r, self.protocol, settings.as_deref(), info.as_deref())
    }
}

/// The one place where a request leaves the program. The lock stands here too, whatever let
/// the request come so far: to a device not known to speak JK02_32S nothing goes but 0x96 and
/// 0x97.
fn put(
    link: &mut dyn Link,
    r: &Request,
    protocol: Option<Result<Protocol, Unknown>>,
) -> io::Result<()> {
    speaks_ours(r, protocol).map_err(|why| io::Error::other(why.text(false)))?;
    link.send(r)
}

/// Runs the session over `link` until the link is lost or goes silent (then `Lost` is the last
/// event), or until nobody listens to `events`. A closed `requests` channel only means no more
/// requests. Requests wait there until Ready: the protocol is told by then, and the lock
/// (`guard::writable`) refuses with an event what may not go to this device.
pub fn drive(link: Box<dyn Link>, requests: Receiver<Request>, events: Sender<DeviceEvent>) {
    drive_from(Session::new(Instant::now()), link, requests, events)
}

/// `drive` of a session that may have begun earlier (a test's: it need not sit out the silence).
fn drive_from(
    mut session: Session,
    mut link: Box<dyn Link>,
    requests: Receiver<Request>,
    events: Sender<DeviceEvent>,
) {
    let mut reasm = Reassembler::default();
    let mut reader = Reader::default();
    let lost = |s: &Session| {
        let _ = events.send(DeviceEvent::Lost { in_flight: s.in_flight() });
    };
    loop {
        if session.ready() {
            for req in requests.try_iter() {
                match reader.writable(&req) {
                    Ok(()) => session.queue(req),
                    Err(why) => {
                        let _ = events.send(DeviceEvent::Refused { code: req.code(), why });
                    }
                }
            }
        }
        let got = match link.recv(POLL) {
            Ok(got) => got,
            Err(_) => return lost(&session),
        };
        let mut actions = Vec::new();
        for rx in got.map(|n| reasm.push(&n)).unwrap_or_default() {
            actions.extend(session.on_rx(rx, Instant::now()));
        }
        actions.extend(session.tick(Instant::now()));
        for a in actions {
            match a {
                // A failed send stays in flight: whether it reached the BMS is unknown.
                Action::Send(req) => {
                    if put(&mut *link, &req, reader.protocol).is_err() {
                        return lost(&session);
                    }
                    session.sent(Instant::now());
                }
                Action::Emit(Event::Silent) => return lost(&session),
                // No info frame came, so the protocol is not told: the handshake has to be done
                // again, on a new link.
                Action::Emit(Event::Ready) if reader.protocol.is_none() => return lost(&session),
                Action::Emit(Event::Frame(f)) => {
                    let Some(frames) = reader.take(f) else { return lost(&session) };
                    let mut now: Vec<DeviceEvent> =
                        frames.into_iter().map(|f| DeviceEvent::Session(Event::Frame(f))).collect();
                    if now.is_empty() {
                        // Said, not kept quiet: it also finds out that nobody listens any more.
                        now.push(DeviceEvent::Withheld);
                    }
                    if now.into_iter().any(|e| events.send(e).is_err()) {
                        return;
                    }
                }
                Action::Emit(e) => {
                    if events.send(DeviceEvent::Session(e)).is_err() {
                        return;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{FRAME_LEN, Frame, Rx, build, read_info, read_settings, sum8};
    use crate::proto::tests::vector;
    use std::collections::VecDeque;
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Mutex};

    /// A BMS that answers the n-th request with the n-th list of notifications. When the script is
    /// over and nothing is pending, `recv` fails (the link is lost) if `lose`, else stays quiet.
    struct Fake {
        script: VecDeque<Vec<Vec<u8>>>,
        pending: VecDeque<Vec<u8>>,
        lose: bool,
        sent: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    impl Link for Fake {
        fn send(&mut self, req: &Request) -> io::Result<()> {
            self.sent.lock().unwrap().push(req.bytes().to_vec());
            self.pending.extend(self.script.pop_front().unwrap_or_default());
            Ok(())
        }

        fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            if let Some(n) = self.pending.pop_front() {
                return Ok(Some(n));
            }
            if self.script.is_empty() && self.lose {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "link lost"));
            }
            std::thread::sleep(wait.min(Duration::from_millis(5)));
            Ok(None)
        }
    }

    /// A `Fake` whose send of a write ends with `then`: it takes its time, or fails.
    struct Slow {
        fake: Fake,
        then: fn() -> io::Result<()>,
    }

    impl Link for Slow {
        fn send(&mut self, req: &Request) -> io::Result<()> {
            self.fake.send(req)?;
            if matches!(req.code(), 0x96 | 0x97) { Ok(()) } else { (self.then)() }
        }

        fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            self.fake.recv(wait)
        }
    }

    /// Runs `drive` over a fake with `script`; returns what was sent and the events.
    fn run(script: Vec<Vec<Vec<u8>>>, user: &[Request]) -> (Vec<Vec<u8>>, Vec<DeviceEvent>) {
        run_slow(Session::new(Instant::now()), script, user, || Ok(()))
    }

    /// `run` of `session`, a write's send ending with `then`.
    fn run_slow(
        session: Session,
        script: Vec<Vec<Vec<u8>>>,
        user: &[Request],
        then: fn() -> io::Result<()>,
    ) -> (Vec<Vec<u8>>, Vec<DeviceEvent>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let pending = VecDeque::new();
        let fake = Fake { script: script.into(), pending, lose: true, sent: sent.clone() };
        let fake = Slow { fake, then };
        let (req_tx, req_rx) = channel();
        for r in user {
            req_tx.send(*r).unwrap();
        }
        drop(req_tx); // a closed request channel does not stop the driver
        let (ev_tx, ev_rx) = channel();
        drive_from(session, Box::new(fake), req_rx, ev_tx);
        let sent = sent.lock().unwrap().clone();
        (sent, ev_rx.try_iter().collect())
    }

    /// The V19.30 frame of the given type.
    fn frame(kind: u8) -> Vec<u8> {
        let name = ["settings", "telemetry", "info"][kind as usize - 1];
        vector(&format!("v19.30-{name}")).to_vec()
    }

    /// An ack: accepted.
    fn ack() -> Vec<u8> {
        let mut a = vec![0u8; 20];
        a[..7].copy_from_slice(&[0xAA, 0x55, 0x90, 0xEB, 0xC8, 0x01, 0x01]);
        a[19] = sum8(&a[..19]);
        a
    }

    /// The events in short: `F02` a frame 0x02, `A97` an ack of 0x97, `R` Ready, `L-` / `L06` Lost.
    fn short(events: &[DeviceEvent]) -> Vec<String> {
        events
            .iter()
            .map(|e| match e {
                DeviceEvent::Session(Event::Frame(f)) => format!("F{:02X}", f[4]),
                DeviceEvent::Session(Event::Ack { code, .. }) => format!("A{code:02X}"),
                DeviceEvent::Session(Event::Ready) => "R".into(),
                DeviceEvent::Session(e) => format!("{e:?}"),
                DeviceEvent::Withheld => "-".into(),
                DeviceEvent::Refused { code, .. } => format!("X{code:02X}"),
                DeviceEvent::Lost { in_flight: None } => "L-".into(),
                DeviceEvent::Lost { in_flight: Some(c) } => format!("L{c:02X}"),
            })
            .collect()
    }

    /// A lasting failure is told by its kind, whatever its text says; the passing kinds the
    /// transports give are not.
    #[test]
    fn lasting_is_told_by_the_kind() {
        let why = "no characteristic FFE1";
        let e = unsupported(why);
        assert!(lasting(&e) && e.to_string() == why, "{e}");
        assert!(lasting(&io::Error::new(io::ErrorKind::Unsupported, "any text")));
        use io::ErrorKind::{ConnectionAborted, NotFound, Other, TimedOut};
        for kind in [TimedOut, NotFound, ConnectionAborted, Other] {
            let e = io::Error::new(kind, "no characteristic FFE1 in service FFE0");
            assert!(!lasting(&e), "{kind:?}");
        }
    }

    #[test]
    fn driver_runs_handshake() {
        let f01 = frame(0x01);
        let script = vec![
            // 0x97 →
            vec![frame(0x03), ack()],
            // 0x96 → (frame 0x01 cut in two notifications, as the radio does)
            vec![f01[..150].to_vec(), f01[150..].to_vec(), frame(0x03), ack()]
                .into_iter()
                .chain([frame(0x02), frame(0x02)])
                .collect(),
        ];
        let (sent, events) = run(script, &[]);
        assert_eq!(sent, [read_info(), read_settings()].map(|r| r.bytes().to_vec()));
        assert_eq!(short(&events), ["F03", "A97", "F01", "F03", "A96", "R", "F02", "F02", "L-"]);
    }

    #[test]
    fn lost_link_reports_in_flight_write() {
        // Balance trigger delta 10 mV: a user write, queued before the link is up.
        let write = build(0x06, 4, &10u32.to_le_bytes()).unwrap();
        let script = vec![vec![frame(0x03), ack()], vec![frame(0x01), frame(0x03), ack()], vec![]];
        let (sent, events) = run(script, &[write]);
        let want = [read_info(), read_settings(), write].map(|r| r.bytes().to_vec());
        assert_eq!(sent, want);
        // The write got no ack before the link died: its result is unknown, never "accepted".
        assert_eq!(short(&events), ["F03", "A97", "F01", "F03", "A96", "R", "L06"]);
    }

    /// The codes of the requests `sent`.
    fn codes(sent: &[Vec<u8>]) -> Vec<u8> {
        sent.iter().map(|r| r[4]).collect()
    }

    /// A send may take seconds (Windows, a weak link): the time for the answer starts when it has
    /// returned, so the answer behind what streamed meanwhile is still the write's.
    #[test]
    fn a_slow_send_takes_nothing_from_the_answers_time() {
        let write = build(0x06, 4, &10u32.to_le_bytes()).unwrap();
        let read = || vec![frame(0x01), frame(0x03), ack()];
        let script = vec![vec![frame(0x03), ack()], read(), vec![frame(0x02), ack()], read()];
        let (sent, events) = run_slow(Session::new(Instant::now()), script, &[write], || {
            std::thread::sleep(Duration::from_millis(3100));
            Ok(())
        });
        assert_eq!(codes(&sent), [0x97, 0x96, 0x06, 0x96]);
        let events = short(&events);
        assert_eq!(events[6..], ["F02", "A06", "F01", "F03", "A96", "L-"], "{events:?}");
    }

    /// A send that failed ends the link at once, and the write is told as in flight: whether it
    /// reached the BMS is unknown. (If the link went on, the script would answer the read-back.)
    #[test]
    fn a_failed_send_gives_the_link_up() {
        let write = build(0x06, 4, &10u32.to_le_bytes()).unwrap();
        let read = || vec![frame(0x01), frame(0x03), ack()];
        let script = vec![vec![frame(0x03), ack()], read(), vec![], read()];
        let failed = || Err(io::Error::new(io::ErrorKind::TimedOut, "no"));
        let (sent, events) = run_slow(Session::new(Instant::now()), script, &[write], failed);
        assert_eq!(codes(&sent), [0x97, 0x96, 0x06]);
        assert_eq!(short(&events), ["F03", "A97", "F01", "F03", "A96", "R", "L06"]);
    }

    /// A link that says nothing for 20 s is given up. (The session began 19 s ago; if the link
    /// went on, it would be asked again and lost only after the third request.)
    #[test]
    fn a_silent_link_is_given_up() {
        let began = Instant::now() - Duration::from_secs(19);
        let (sent, events) = run_slow(Session::new(began), vec![vec![]; 3], &[], || Ok(()));
        assert_eq!(codes(&sent), [0x97]);
        assert_eq!(short(&events), ["L97"]);
    }

    #[test]
    fn stops_when_nobody_listens() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let script = vec![vec![frame(0x03), ack()]];
        let fake = Fake { script: script.into(), pending: VecDeque::new(), lose: false, sent };
        let (_req_tx, req_rx) = channel();
        let (ev_tx, ev_rx) = channel();
        drop(ev_rx);
        let t0 = Instant::now();
        drive(Box::new(fake), req_rx, ev_tx);
        // Returned at the first event, not at the silence 20 s on.
        assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
    }

    /// A frame's Debug is its type and counter, never its bytes: frame 0x03 holds both
    /// passcodes, and a `{:?}` or a failing `assert_eq!` anywhere must not print them.
    #[test]
    fn debug_never_shows_frame_bytes() {
        let mut info = *include_bytes!("../tests/vectors/v19.30-info.bin");
        info[5] = 7;
        let f = Frame::from(info);
        let shown = [
            format!("{f:?}"),
            format!("{:?}", Rx::Frame(f.clone())),
            format!("{:?}", Event::Frame(f.clone())),
            format!("{:?}", Action::Emit(Event::Frame(f.clone()))),
            format!("{:?}", DeviceEvent::Session(Event::Frame(f))),
        ];
        for s in shown {
            // Not the bytes (only the length is printed if it fails)...
            assert!(s.len() < 80, "{} characters", s.len());
            // ...but the type and the counter.
            assert!(s.contains("type 0x03") && s.contains("counter 7"), "{s}");
        }
    }

    /// The raw info, settings and telemetry frames of a device.
    type Raw = [[u8; FRAME_LEN]; 3];

    fn raw(info: &str, settings: &str, telemetry: &str) -> Raw {
        [info, settings, telemetry].map(|n| vector(n))
    }

    fn device(name: &str) -> Raw {
        ["info", "settings", "telemetry"].map(|k| vector(&format!("{name}-{k}")))
    }

    /// A BMS that sends its telemetry as soon as it is read, answers both reads as the vectors
    /// show it and would accept any write. Its link is lost once it has sent nothing for 100 ms
    /// after the 0x96, long enough for a write to go.
    struct Bms {
        raw: Raw,
        pending: VecDeque<Vec<u8>>,
        quiet: u32,
        sent: Arc<Mutex<Vec<u8>>>,
    }

    impl Link for Bms {
        fn send(&mut self, req: &Request) -> io::Result<()> {
            self.sent.lock().unwrap().push(req.code());
            let [info, settings, telemetry] = self.raw.map(|f| f.to_vec());
            self.quiet = 0;
            self.pending.extend(match req.code() {
                0x97 => vec![telemetry, info, ack()],
                0x96 => vec![settings, info, ack(), telemetry],
                _ => vec![ack()],
            });
            Ok(())
        }

        fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            if let Some(n) = self.pending.pop_front() {
                return Ok(Some(n));
            }
            self.quiet += 1;
            if self.quiet > 20 && self.sent.lock().unwrap().contains(&0x96) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "link lost"));
            }
            std::thread::sleep(wait.min(Duration::from_millis(5)));
            Ok(None)
        }
    }

    /// Runs `drive` on a `Bms` with `write` queued before the link is up and once more after
    /// Ready; the codes it was sent, and the events.
    fn session(raw: Raw, write: Request) -> (Vec<u8>, Vec<DeviceEvent>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let bms = Bms { raw, pending: VecDeque::new(), quiet: 0, sent: sent.clone() };
        let (req_tx, req_rx) = channel();
        let (ev_tx, ev_rx) = channel();
        req_tx.send(write).unwrap();
        let driver = std::thread::spawn(move || drive(Box::new(bms), req_rx, ev_tx));
        let mut events = Vec::new();
        for e in ev_rx {
            if e == DeviceEvent::Session(Event::Ready) {
                req_tx.send(write).unwrap();
            }
            events.push(e);
        }
        driver.join().unwrap();
        let sent = sent.lock().unwrap().clone();
        (sent, events)
    }

    /// Info frames of no known protocol: a number of its own at byte 298, no command map on a new
    /// firmware, a map on an old one, no version.
    fn unknown_infos() -> Vec<[u8; FRAME_LEN]> {
        let changed = |name: &str, change: fn(&mut [u8; FRAME_LEN])| {
            let mut f = vector(name);
            change(&mut f);
            f[299] = sum8(&f[..299]);
            f
        };
        vec![
            changed("v19.30-info", |f| f[298] = 3),
            changed("v19.30-info", |f| f[150..182].fill(0)),
            changed("jk02_24s-10.07-info", |f| f[160] = 1),
            changed("v19.30-info", |f| f[30..38].fill(0)),
        ]
    }

    /// The devices nothing may be written to, by name.
    fn closed_devices() -> Vec<(String, Raw)> {
        let older = ["jk02_24s-10.07", "jk02_24s-7.1", "jk04-3.3"];
        let mut all: Vec<_> = older.map(|n| (n.to_string(), device(n))).into();
        let [_, settings, telemetry] = device("v19.30");
        for (i, info) in unknown_infos().into_iter().enumerate() {
            all.push((format!("unknown {i}"), [info, settings, telemetry]));
        }
        // An older device whose settings frame is of neither older protocol.
        let odd = raw("jk02_24s-10.07-info", "v19.30-settings", "jk02_24s-10.07-telemetry");
        let mut settings = odd[1];
        settings[6..10].fill(0);
        settings[299] = sum8(&settings[..299]);
        all.push(("unknown settings".into(), [odd[0], settings, odd[2]]));
        all
    }

    /// The lock: a write reaches only a device known to speak JK02_32S, whenever it is queued.
    /// The same write to a JK02_32S device does go, so the others' silence is the lock's.
    #[test]
    fn a_write_reaches_only_a_jk02_32s_device() {
        let write = build(0x06, 4, &10u32.to_le_bytes()).unwrap();
        for name in ["v19.30", "v11.17"] {
            let (sent, events) = session(device(name), write);
            assert_eq!(sent.iter().filter(|&&c| c == 0x06).count(), 2, "{name}: {sent:02X?}");
            assert!(short(&events).contains(&"A06".into()), "{name}: {:?}", short(&events));
        }
        for (name, raw) in closed_devices() {
            let (sent, events) = session(raw, write);
            let events = short(&events);
            assert!(events.contains(&"R".into()), "{name}: not Ready: {events:?}");
            assert_eq!(sent, [0x97, 0x96], "{name}: {events:?}");
            // Said both times, not swallowed.
            assert_eq!(events.iter().filter(|e| *e == "X06").count(), 2, "{name}: {events:?}");
        }
    }

    /// The gate at the wire holds by itself, whatever let the request through before it.
    #[test]
    fn the_wire_takes_only_reads_unless_jk02_32s() {
        let write = build(0x06, 4, &10u32.to_le_bytes()).unwrap();
        let put_all = |protocol| {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let (script, pending) = (VecDeque::new(), VecDeque::new());
            let mut link = Fake { script, pending, lose: false, sent: sent.clone() };
            let ok = [read_info(), read_settings(), write]
                .map(|r| put(&mut link, &r, protocol).is_ok());
            let codes: Vec<u8> = sent.lock().unwrap().iter().map(|r| r[4]).collect();
            (ok, codes)
        };
        let ours = Some(Ok(Protocol::Jk02_32s { firmware: 19 }));
        assert_eq!(put_all(ours), ([true; 3], vec![0x97, 0x96, 0x06]));
        let older = [Protocol::Jk02_24s, Protocol::Jk04].map(|p| Some(Ok(p)));
        for protocol in older.into_iter().chain([None, Some(Err(Unknown::Firmware))]) {
            assert_eq!(put_all(protocol), ([true, true, false], vec![0x97, 0x96]));
        }
    }

    /// A read is never locked: a queued 0x96 goes to an older device too.
    #[test]
    fn a_read_reaches_every_device() {
        for (name, raw) in closed_devices() {
            let (sent, _) = session(raw, read_settings());
            assert_eq!(sent, [0x97, 0x96, 0x96, 0x96], "{name}");
        }
    }

    /// The frames `drive` handed on.
    fn frames(events: Vec<DeviceEvent>) -> Vec<Frame> {
        let frame = |e| match e {
            DeviceEvent::Session(Event::Frame(f)) => Some(f),
            _ => None,
        };
        events.into_iter().filter_map(frame).collect()
    }

    /// What an older device sends reaches the listener with the JK02_32S map and its protocol;
    /// what a JK02_32S sends, byte for byte. The telemetry that came before the protocol was
    /// told waited for it, and came after the settings. (Failures name the frame, not its bytes.)
    #[test]
    fn frames_reach_the_listener_translated() {
        let known = |firmware| Protocol::Jk02_32s { firmware };
        for (name, protocol, first) in [
            ("jk02_24s-10.07", Protocol::Jk02_24s, [3, 1, 2]),
            ("jk02_24s-7.1", Protocol::Jk02_24s, [3, 1, 2]),
            ("jk04-3.3", Protocol::Jk04, [3, 1, 2]),
            // Told by the info frame alone.
            ("v19.30", known(19), [3, 2, 1]),
            ("v11.17", known(11), [3, 2, 1]),
        ] {
            let raw = device(name);
            let got = frames(session(raw, read_settings()).1);
            assert_eq!([0, 1, 2].map(|i| got[i][4]), first, "{name}");
            for f in &got {
                let kind = f[4] as usize;
                let sent = raw[[1, 2, 0][kind - 1]];
                let want = protocol.translate(Frame::from(sent)).unwrap();
                assert!(f[..] == want[..], "{name}: frame {kind}");
                assert_eq!(f.protocol(), Some(Ok(protocol)), "{name}: frame {kind}");
                let as_it_is = matches!(protocol, Protocol::Jk02_32s { .. });
                assert_eq!(f[..] == sent[..], as_it_is, "{name}: frame {kind}");
            }
        }
    }

    /// Of a device whose protocol is not known only the info frame is handed on, with the reason
    /// and with nothing in it past the part all protocols share (no passcode of an unknown map).
    #[test]
    fn an_unknown_device_gives_its_info_alone() {
        for (i, info) in unknown_infos().into_iter().enumerate() {
            let [_, settings, telemetry] = device("v19.30");
            let got = frames(session([info, settings, telemetry], read_settings()).1);
            assert!(!got.is_empty(), "{i}");
            for f in got {
                assert_eq!(f[4], 3, "{i}");
                assert!(matches!(f.protocol(), Some(Err(_))), "{i}");
                assert!(f[6..46] == info[6..46], "{i}: the model and the versions");
                assert!(f[78..299].iter().all(|&b| b == 0), "{i}: past the common part");
            }
        }
    }

    /// The reader over `raw` frames: what each hands on, as types; `None` once the link is given
    /// up.
    fn read(raw: &[[u8; FRAME_LEN]]) -> Vec<Option<Vec<u8>>> {
        let mut r = Reader::default();
        let types = |fs: Vec<Frame>| fs.iter().map(|f| f[4]).collect();
        raw.iter().map(|f| r.take(Frame::from(*f)).map(types)).collect()
    }

    /// The protocol is not guessed: the frames wait for the one that tells it. A frame the
    /// translator refuses is dropped alone. Signs that change within a link give the link up,
    /// whichever way they change.
    #[test]
    fn the_reader_waits_drops_and_never_changes_its_mind() {
        let [info, settings, telemetry] = device("jk04-3.3");
        let mut odd = telemetry;
        odd[6..10].copy_from_slice(&9.0f32.to_le_bytes()); // a cell of 9 V
        let some = |t: &[u8]| Some(t.to_vec());
        assert_eq!(
            read(&[telemetry, info, telemetry, settings, telemetry, odd, telemetry]),
            [some(&[]), some(&[]), some(&[]), some(&[3, 1, 2]), some(&[2]), some(&[]), some(&[2])]
        );
        let new = device("v19.30");
        assert_eq!(read(&[info, settings, new[0]]), [some(&[]), some(&[3, 1]), None]);
        assert_eq!(read(&[new[0], new[1], info]), [some(&[3]), some(&[1]), None]);
        let unknown = unknown_infos()[0];
        assert_eq!(read(&[unknown, new[1], new[0]]), [some(&[3]), some(&[]), None]);
        assert_eq!(read(&[new[0], unknown]), [some(&[3]), None]);
    }

    /// A session whose reads were never answered ends without a Ready: nothing told the
    /// protocol, so the link has to be opened again. Nothing but the reads went. (It takes the
    /// session's own timeouts, seconds.)
    #[test]
    fn no_info_frame_no_ready() {
        let write = build(0x06, 4, &10u32.to_le_bytes()).unwrap();
        // The ack alone, however often it is asked.
        let (sent, events) = run(vec![vec![ack()], vec![ack()], vec![frame(1), ack()]], &[write]);
        assert!(sent.iter().all(|r| matches!(r[4], 0x96 | 0x97)), "{:?}", short(&events));
        assert!(!short(&events).contains(&"R".into()), "{:?}", short(&events));
        assert!(matches!(events.last(), Some(DeviceEvent::Lost { .. })));
    }
}
