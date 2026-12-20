//! The request / answer discipline of one BMS, as a state machine with no I/O and no clock of its
//! own: the driver feeds it what the reassembler recovered and the current `Instant`, and sends
//! what it returns.

use crate::frame::{AckStatus, Frame, Request, Rx, read_info, read_settings};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// What the driver should tell the rest of the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Frame(Frame),
    /// The BMS answered the request in flight (the ack carries no code: it is that request's).
    Ack { code: u8, status: AckStatus },
    /// The handshake is done: settings were read, user requests may go.
    Ready,
    /// A request got no ack in time (a toggle is never sent again).
    NoAnswer { code: u8 },
    /// No frame for 20 s after Ready, or still not Ready 20 s after the start (the handshake never
    /// completed): the driver should reconnect. Once per silence.
    Silent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Send(Request),
    Emit(Event),
}

/// First request this long after the link came up (the module needs a moment).
const FIRST_DELAY: Duration = Duration::from_millis(300);
/// How long a request waits for its ack.
const ACK_TIMEOUT: Duration = Duration::from_secs(3);
/// Not Ready this long after the start, or Ready and no frame this long: the link is silent.
const SILENCE: Duration = Duration::from_secs(20);

/// 0x97 / 0x96 only read: they are the only requests that may be sent twice.
fn is_read(code: u8) -> bool {
    code == 0x97 || code == 0x96
}

struct Sent {
    req: Request,
    at: Instant,
    resent: bool,
}

pub struct Session {
    queue: VecDeque<Request>,
    cur: Option<Sent>,
    /// Nothing goes before this.
    start: Instant,
    ready: bool,
    /// The start until Ready, then the last frame (or the moment of Ready if none came since).
    last_rx: Instant,
    silent: bool,
}

impl Session {
    pub fn new(now: Instant) -> Self {
        Session {
            queue: VecDeque::from([read_info(), read_settings()]),
            cur: None,
            start: now + FIRST_DELAY,
            ready: false,
            last_rx: now,
            silent: false,
        }
    }

    /// Feeds what the reassembler recovered; returns what to send and what to tell the program.
    pub fn on_rx(&mut self, rx: Rx, now: Instant) -> Vec<Action> {
        let mut out = Vec::new();
        match rx {
            Rx::Frame(f) => {
                // Frames during the handshake do not count: Ready is what is waited for.
                if self.ready {
                    self.last_rx = now;
                    self.silent = false;
                }
                out.push(Action::Emit(Event::Frame(f)));
            }
            // The ack carries no code: it belongs to the request in flight. With none in flight
            // it is a late one (its request already gave up) and means nothing.
            Rx::Ack(status) => {
                if let Some(s) = self.cur.take() {
                    let code = s.req.code();
                    out.push(Action::Emit(Event::Ack { code, status }));
                    if code == 0x96 && !self.ready {
                        self.ready = true;
                        self.last_rx = now;
                        self.silent = false;
                        out.push(Action::Emit(Event::Ready));
                    }
                    if status == AckStatus::Accepted && !is_read(code) {
                        self.reread();
                    }
                }
            }
        }
        self.pump(now, &mut out);
        out
    }

    /// Call often (every few tens of ms): times out the request in flight, sends the next one.
    pub fn tick(&mut self, now: Instant) -> Vec<Action> {
        let mut out = Vec::new();
        if let Some(s) = self.cur.take_if(|s| now.saturating_duration_since(s.at) >= ACK_TIMEOUT) {
            let code = s.req.code();
            if is_read(code) && !s.resent {
                out.push(Action::Send(s.req));
                self.cur = Some(Sent { req: s.req, at: now, resent: true });
            } else {
                out.push(Action::Emit(Event::NoAnswer { code }));
                if !is_read(code) {
                    // What the BMS did with it is unknown: read it back before anything else
                    // goes (a late ack of this request then completes the harmless 0x96).
                    let r = read_settings();
                    self.queue.retain(|q| *q != r);
                    self.queue.push_front(r);
                }
            }
        }
        if !self.silent && now.saturating_duration_since(self.last_rx) >= SILENCE {
            self.silent = true;
            out.push(Action::Emit(Event::Silent));
        }
        self.pump(now, &mut out);
        out
    }

    /// A request for the BMS; it goes after the ones queued before it, once the handshake is done.
    pub fn queue(&mut self, r: Request) {
        self.queue.push_back(r);
    }

    pub fn ready(&self) -> bool {
        self.ready
    }

    /// The code of the request waiting for its ack.
    pub fn in_flight(&self) -> Option<u8> {
        self.cur.as_ref().map(|s| s.req.code())
    }

    /// 0x96 after a write, unless one is already waiting.
    fn reread(&mut self) {
        let r = read_settings();
        if !self.queue.contains(&r) {
            self.queue.push_back(r);
        }
    }

    /// Sends the next request if none is in flight (and, before Ready, if it is a handshake read).
    fn pump(&mut self, now: Instant, out: &mut Vec<Action>) {
        if self.cur.is_some() || now < self.start {
            return;
        }
        let Some(&req) = self.queue.front() else { return };
        if !self.ready && !is_read(req.code()) {
            return;
        }
        self.queue.pop_front();
        self.cur = Some(Sent { req, at: now, resent: false });
        out.push(Action::Send(req));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{FRAME_LEN, build};

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    fn ack(st: AckStatus) -> Rx {
        Rx::Ack(st)
    }

    /// A frame of the given type (byte 4); nothing else in it matters to the session.
    fn frame(kind: u8) -> Rx {
        let mut b = Box::new([0u8; FRAME_LEN]);
        b[..4].copy_from_slice(&[0x55, 0xAA, 0xEB, 0x90]);
        b[4] = kind;
        Rx::Frame(b)
    }

    /// A toggle-like write (the emergency command's code).
    fn write_0x6b() -> Request {
        build(0x6B, 4, &[1, 0, 0, 0]).unwrap()
    }

    /// Runs the handshake: 0x97 at 300 ms, its ack at 310, 0x96 sent then, its ack at 400 (Ready).
    fn ready_session(t0: Instant) -> Session {
        let mut s = Session::new(t0);
        assert_eq!(s.tick(ms(t0, 300)), vec![Action::Send(read_info())]);
        assert_eq!(
            s.on_rx(ack(AckStatus::Accepted), ms(t0, 310)).last(),
            Some(&Action::Send(read_settings()))
        );
        s.on_rx(ack(AckStatus::Accepted), ms(t0, 400));
        assert!(s.ready());
        s
    }

    #[test]
    fn waits_300ms_then_0x97() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        assert_eq!(s.tick(t0), vec![]);
        assert_eq!(s.tick(ms(t0, 299)), vec![]);
        assert_eq!(s.in_flight(), None);
        assert_eq!(s.tick(ms(t0, 300)), vec![Action::Send(read_info())]);
        assert_eq!(s.in_flight(), Some(0x97));
        // One request in flight: nothing else goes while it waits.
        assert_eq!(s.tick(ms(t0, 1000)), vec![]);
    }

    #[test]
    fn send_0x96_only_after_0x97_ack() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        s.tick(ms(t0, 300));
        // A frame 0x03 (device info) is not the ack: 0x96 stays unsent.
        let a = s.on_rx(frame(0x03), ms(t0, 418));
        assert!(a.iter().all(|x| !matches!(x, Action::Send(_))), "{a:?}");
        assert_eq!(s.in_flight(), Some(0x97));
        assert_eq!(s.tick(ms(t0, 500)), vec![]);
        // The ack is.
        let a = s.on_rx(ack(AckStatus::Accepted), ms(t0, 520));
        assert_eq!(
            a,
            vec![
                Action::Emit(Event::Ack { code: 0x97, status: AckStatus::Accepted }),
                Action::Send(read_settings()),
            ]
        );
        assert_eq!(s.in_flight(), Some(0x96));
    }

    #[test]
    fn ready_after_0x96_ack() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        s.tick(ms(t0, 300));
        s.on_rx(ack(AckStatus::Accepted), ms(t0, 310));
        assert!(!s.ready());
        let a = s.on_rx(ack(AckStatus::Accepted), ms(t0, 400));
        assert_eq!(
            a,
            vec![
                Action::Emit(Event::Ack { code: 0x96, status: AckStatus::Accepted }),
                Action::Emit(Event::Ready),
            ]
        );
        assert!(s.ready());
        assert_eq!(s.in_flight(), None);
    }

    #[test]
    fn user_write_waits_for_ready() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        s.queue(write_0x6b());
        assert_eq!(s.tick(ms(t0, 300)), vec![Action::Send(read_info())]);
        let a = s.on_rx(ack(AckStatus::Accepted), ms(t0, 310));
        assert_eq!(a.last(), Some(&Action::Send(read_settings())), "{a:?}");
        // Only the 0x96 ack opens the gate, and the write goes right behind Ready.
        let a = s.on_rx(ack(AckStatus::Accepted), ms(t0, 400));
        assert_eq!(
            a,
            vec![
                Action::Emit(Event::Ack { code: 0x96, status: AckStatus::Accepted }),
                Action::Emit(Event::Ready),
                Action::Send(write_0x6b()),
            ]
        );
        assert_eq!(s.in_flight(), Some(0x6B));
    }

    #[test]
    fn handshake_resent_once_then_no_answer() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        assert_eq!(s.tick(ms(t0, 300)), vec![Action::Send(read_info())]);
        assert_eq!(s.tick(ms(t0, 3299)), vec![]);
        assert_eq!(s.tick(ms(t0, 3300)), vec![Action::Send(read_info())]);
        assert_eq!(s.in_flight(), Some(0x97));
        assert_eq!(s.tick(ms(t0, 6299)), vec![]);
        assert_eq!(
            s.tick(ms(t0, 6300)),
            vec![Action::Emit(Event::NoAnswer { code: 0x97 }), Action::Send(read_settings())]
        );
        assert_eq!(s.in_flight(), Some(0x96));
        assert!(!s.ready());
    }

    #[test]
    fn write_without_answer_is_not_resent() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        s.queue(write_0x6b());
        assert_eq!(s.tick(ms(t0, 500)), vec![Action::Send(write_0x6b())]);
        assert_eq!(s.tick(ms(t0, 3499)), vec![]);
        // 3 s without an ack: no answer, a re-read is queued, the toggle never goes again.
        assert_eq!(
            s.tick(ms(t0, 3500)),
            vec![Action::Emit(Event::NoAnswer { code: 0x6B }), Action::Send(read_settings())]
        );
        // The re-read (a read, so it may be resent once) runs its course; the toggle never returns.
        let rest: Vec<_> = (3600..=19_000).step_by(100).flat_map(|n| s.tick(ms(t0, n))).collect();
        assert_eq!(
            rest,
            vec![
                Action::Send(read_settings()), // 6500: the one resend
                Action::Emit(Event::NoAnswer { code: 0x96 }), // 9500
            ]
        );
        assert!(!rest.contains(&Action::Send(write_0x6b())));
    }

    #[test]
    fn read_back_goes_first_after_no_answer() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        let write_0x6c = build(0x6C, 4, &[1, 0, 0, 0]).unwrap();
        s.queue(write_0x6b());
        s.queue(write_0x6c);
        assert_eq!(s.tick(ms(t0, 500)), vec![Action::Send(write_0x6b())]);
        // No ack for 0x6B: the read-back goes before the write queued behind it.
        assert_eq!(
            s.tick(ms(t0, 3500)),
            vec![Action::Emit(Event::NoAnswer { code: 0x6B }), Action::Send(read_settings())]
        );
        // Its ack (accepted) queues no second read-back; then 0x6C goes.
        let a = s.on_rx(ack(AckStatus::Accepted), ms(t0, 3600));
        assert_eq!(
            a,
            vec![
                Action::Emit(Event::Ack { code: 0x96, status: AckStatus::Accepted }),
                Action::Send(write_0x6c),
            ]
        );
        // 0x6C acked: its read-back is the last thing queued.
        let a = s.on_rx(ack(AckStatus::Accepted), ms(t0, 3700));
        assert_eq!(a.last(), Some(&Action::Send(read_settings())), "{a:?}");
    }

    #[test]
    fn accepted_write_rereads_settings() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        s.queue(write_0x6b());
        s.tick(ms(t0, 500));
        let a = s.on_rx(ack(AckStatus::Accepted), ms(t0, 600));
        assert_eq!(
            a,
            vec![
                Action::Emit(Event::Ack { code: 0x6B, status: AckStatus::Accepted }),
                Action::Send(read_settings()),
            ]
        );
        // The re-read's own ack queues nothing more.
        let a = s.on_rx(ack(AckStatus::Accepted), ms(t0, 700));
        assert_eq!(a, vec![Action::Emit(Event::Ack { code: 0x96, status: AckStatus::Accepted })]);
        assert_eq!(s.tick(ms(t0, 800)), vec![]);
    }

    #[test]
    fn refused_write_does_not_reread() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        s.queue(write_0x6b());
        s.tick(ms(t0, 500));
        let a = s.on_rx(ack(AckStatus::OutOfRange), ms(t0, 600));
        assert_eq!(a, vec![Action::Emit(Event::Ack { code: 0x6B, status: AckStatus::OutOfRange })]);
        assert_eq!(s.in_flight(), None);
        assert_eq!(s.tick(ms(t0, 700)), vec![]);
    }

    #[test]
    fn silent_after_20s_without_frames() {
        let t0 = Instant::now();
        let mut s = ready_session(t0); // Ready at 400 ms
        assert_eq!(s.tick(ms(t0, 20_399)), vec![]);
        assert_eq!(s.tick(ms(t0, 20_400)), vec![Action::Emit(Event::Silent)]);
        // Once per silence, not on every tick.
        assert_eq!(s.tick(ms(t0, 21_000)), vec![]);
        assert_eq!(s.tick(ms(t0, 40_000)), vec![]);
        // A frame ends the silence (and is passed on); the next one is told again.
        let a = s.on_rx(frame(0x01), ms(t0, 41_000));
        assert!(matches!(a.as_slice(), [Action::Emit(Event::Frame(_))]), "{a:?}");
        assert_eq!(s.tick(ms(t0, 60_999)), vec![]);
        assert_eq!(s.tick(ms(t0, 61_000)), vec![Action::Emit(Event::Silent)]);
    }

    #[test]
    fn frames_keep_the_link_from_going_silent() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        for n in (5_000..=100_000).step_by(5_000) {
            s.on_rx(frame(0x02), ms(t0, n));
            assert_eq!(s.tick(ms(t0, n)), vec![], "silent at {n} ms");
        }
    }

    #[test]
    fn silent_when_handshake_never_completes() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        let mut silent_at = Vec::new();
        for n in (0..=60_000).step_by(100) {
            let a = s.tick(ms(t0, n));
            if a.contains(&Action::Emit(Event::Silent)) {
                silent_at.push(n);
            }
            // NoAnswer of 0x97 still goes on to 0x96 (and 0x96's own NoAnswer ends the handshake).
            if n == 6300 {
                let no_answer = Action::Emit(Event::NoAnswer { code: 0x97 });
                assert_eq!(a, [no_answer, Action::Send(read_settings())]);
            }
        }
        assert_eq!(silent_at, vec![20_000]);
        assert!(!s.ready());
    }

    #[test]
    fn frames_before_ready_do_not_postpone_or_repeat_silent() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        s.tick(ms(t0, 300));
        s.on_rx(frame(0x03), ms(t0, 418));
        s.on_rx(frame(0x01), ms(t0, 19_000)); // a stream without acks: still not Ready
        assert!(!s.tick(ms(t0, 19_999)).contains(&Action::Emit(Event::Silent)));
        let a = s.tick(ms(t0, 20_000));
        assert!(a.contains(&Action::Emit(Event::Silent)), "{a:?}");
        s.on_rx(frame(0x01), ms(t0, 21_000));
        assert!(!s.tick(ms(t0, 22_000)).contains(&Action::Emit(Event::Silent)));
    }

    #[test]
    fn stray_ack_with_nothing_in_flight_is_ignored() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        assert_eq!(s.on_rx(ack(AckStatus::Accepted), ms(t0, 500)), vec![]);
        assert_eq!(s.tick(ms(t0, 600)), vec![]);
    }
}
