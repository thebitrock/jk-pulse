//! One connected BMS: the `Link` a transport gives (Linux's ATT socket, Windows' WinRT GATT link,
//! btleplug on macOS) and the blocking driver that runs a `Session` over it on its own thread.

use crate::frame::{Reassembler, Request};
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
/// it stands (no service FFE0, no FFE1, none to write or none to notify with). Marked by its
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
    Session(Event),
    /// The link dropped or went silent; the driver has returned. `in_flight`: the request that got
    /// no answer, so what the BMS did with it is unknown (read it back after reconnecting).
    Lost { in_flight: Option<u8> },
}

/// Runs the session over `link` until the link is lost or goes silent (then `Lost` is the last
/// event), or until nobody listens to `events`. A closed `requests` channel only means no more
/// requests.
pub fn drive(mut link: Box<dyn Link>, requests: Receiver<Request>, events: Sender<DeviceEvent>) {
    let mut session = Session::new(Instant::now());
    let mut reasm = Reassembler::default();
    let lost = |s: &Session| {
        let _ = events.send(DeviceEvent::Lost { in_flight: s.in_flight() });
    };
    loop {
        let got = match link.recv(POLL) {
            Ok(got) => got,
            Err(_) => return lost(&session),
        };
        let mut actions = Vec::new();
        for rx in got.map(|n| reasm.push(&n)).unwrap_or_default() {
            actions.extend(session.on_rx(rx, Instant::now()));
        }
        for req in requests.try_iter() {
            session.queue(req);
        }
        actions.extend(session.tick(Instant::now()));
        for a in actions {
            match a {
                // A failed send stays in flight: whether it reached the BMS is unknown.
                Action::Send(req) => {
                    if link.send(&req).is_err() {
                        return lost(&session);
                    }
                }
                Action::Emit(Event::Silent) => return lost(&session),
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

    /// Runs `drive` over a fake with `script`; returns what was sent and the events.
    fn run(script: Vec<Vec<Vec<u8>>>, user: &[Request]) -> (Vec<Vec<u8>>, Vec<DeviceEvent>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let pending = VecDeque::new();
        let fake = Fake { script: script.into(), pending, lose: true, sent: sent.clone() };
        let (req_tx, req_rx) = channel();
        for r in user {
            req_tx.send(*r).unwrap();
        }
        drop(req_tx); // a closed request channel does not stop the driver
        let (ev_tx, ev_rx) = channel();
        drive(Box::new(fake), req_rx, ev_tx);
        let sent = sent.lock().unwrap().clone();
        (sent, ev_rx.try_iter().collect())
    }

    /// A frame of the given type with a good sum (nothing else in it matters here).
    fn frame(kind: u8) -> Vec<u8> {
        let mut f = vec![0u8; FRAME_LEN];
        f[..5].copy_from_slice(&[0x55, 0xAA, 0xEB, 0x90, kind]);
        f[FRAME_LEN - 1] = sum8(&f[..FRAME_LEN - 1]);
        f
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
}
