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
    /// The BMS answered the request in flight (the ack carries no code: it is taken as that
    /// request's). `certain` is false when an ack of an earlier request (one that got no answer,
    /// or one sent twice) may still have been on its way: this may be that request's ack.
    Ack { code: u8, status: AckStatus, certain: bool },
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

/// The frame type a read is answered with, before its ack (bluetooth-jk02.md 2: 0x97 → 0x03,
/// 0x96 → 0x01 then 0x03).
fn answer_of(code: u8) -> Option<u8> {
    match code {
        0x97 => Some(0x03),
        0x96 => Some(0x01),
        _ => None,
    }
}

struct Sent {
    req: Request,
    at: Instant,
    resent: bool,
    /// For a read: its answer frame has come, so the next ack is its own.
    answered: bool,
    /// For a read: this copy's own ack came without its answer frame (one lost), so its timeout
    /// owes no more ack.
    acked: bool,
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
    /// Acks that may still come for requests no longer in flight: one per request that got no
    /// answer, one per resend. While any may, an ack is not sure to be its request's.
    owed: u8,
    /// No write or command goes before this: a late ack then finds nothing in flight.
    hold: Instant,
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
            owed: 0,
            hold: now,
        }
    }

    /// Feeds what the reassembler recovered; returns what to send and what to tell the program.
    pub fn on_rx(&mut self, rx: Rx, now: Instant) -> Vec<Action> {
        let mut out = Vec::new();
        match rx {
            Rx::Frame(f) => {
                if let Some(s) = &mut self.cur {
                    s.answered |= answer_of(s.req.code()) == Some(f[4]);
                }
                // Frames during the handshake do not count: Ready is what is waited for.
                if self.ready {
                    self.last_rx = now;
                    self.silent = false;
                }
                out.push(Action::Emit(Event::Frame(f)));
            }
            // The ack carries no code: it is taken as the request in flight's. With none in
            // flight, or before a read's answer frame, it is a late one of an earlier request
            // and means nothing.
            // ponytail: a firmware that acks a read before its frame would never be Ready (a
            // reconnect, not a wrong write); a late ack between a read's frame and its own ack
            // still completes the read (the hold below then catches the read's own ack).
            Rx::Ack(status) => match self.cur.take() {
                // With nothing owed it can only be this read's own ack, its frame lost.
                Some(mut s) if answer_of(s.req.code()).is_some() && !s.answered => {
                    s.acked |= self.owed == 0;
                    self.owed = self.owed.saturating_sub(1);
                    self.cur = Some(s);
                }
                None => self.owed = self.owed.saturating_sub(1),
                Some(s) => {
                    let code = s.req.code();
                    let certain = self.owed == 0;
                    out.push(Action::Emit(Event::Ack { code, status, certain }));
                    if is_read(code) {
                        if !certain {
                            self.hold = now + ACK_TIMEOUT;
                        }
                        // The BMS answers in order: its frame came after every earlier
                        // request's answer, so only a second copy of this read is still owed.
                        // ponytail: assumed, not seen; the hold covers a BMS that does not.
                        if !s.resent {
                            self.owed = 0;
                        }
                    }
                    if code == 0x96 && !self.ready {
                        self.ready = true;
                        self.last_rx = now;
                        self.silent = false;
                        out.push(Action::Emit(Event::Ready));
                    }
                    // Read back an accepted write, and one whose answer may be another's.
                    if (status == AckStatus::Accepted || !certain) && !is_read(code) {
                        self.reread();
                    }
                }
            },
        }
        self.pump(now, &mut out);
        out
    }

    /// Call often (every few tens of ms): times out the request in flight, sends the next one.
    pub fn tick(&mut self, now: Instant) -> Vec<Action> {
        let mut out = Vec::new();
        if let Some(s) = self.cur.take_if(|s| now.saturating_duration_since(s.at) >= ACK_TIMEOUT) {
            let code = s.req.code();
            // Either way one more ack may come: the first copy's, or this one's, late; unless
            // this copy's ack came already.
            if !s.acked {
                self.owed = self.owed.saturating_add(1);
            }
            if is_read(code) && !s.resent {
                out.push(Action::Send(s.req));
                self.cur = Some(Sent { resent: true, at: now, acked: false, ..s });
            } else {
                out.push(Action::Emit(Event::NoAnswer { code }));
                if !is_read(code) {
                    // What the BMS did with it is unknown: read it back (a late ack of this
                    // request comes before the 0x96's frame).
                    self.reread();
                }
            }
        }
        if !self.silent && now.saturating_duration_since(self.last_rx) >= SILENCE {
            self.silent = true;
            // The end: nothing more is sent, so nothing unsent is reported in flight.
            out.push(Action::Emit(Event::Silent));
            return out;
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

    /// 0x96 after a write, before anything else queued (unless a 0x96 is next anyway): what the
    /// write did is read back before another write goes. Nothing queued is dropped.
    fn reread(&mut self) {
        let r = read_settings();
        if self.queue.front() != Some(&r) {
            self.queue.push_front(r);
        }
    }

    /// Sends the next request if none is in flight (and, before Ready, if it is a handshake read).
    fn pump(&mut self, now: Instant, out: &mut Vec<Action>) {
        if self.cur.is_some() || now < self.start {
            return;
        }
        let Some(&req) = self.queue.front() else { return };
        if !is_read(req.code()) && (!self.ready || now < self.hold) {
            return;
        }
        self.queue.pop_front();
        self.cur = Some(Sent { req, at: now, resent: false, answered: false, acked: false });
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
        let mut b = [0u8; FRAME_LEN];
        b[..4].copy_from_slice(&[0x55, 0xAA, 0xEB, 0x90]);
        b[4] = kind;
        Rx::Frame(Frame::from(b))
    }

    /// A toggle-like write (the emergency command's code).
    fn write_0x6b() -> Request {
        build(0x6B, 4, &[1, 0, 0, 0]).unwrap()
    }

    /// Runs the handshake: 0x97 at 300 ms, frame 0x03 and the ack at 310, 0x96 sent then, frame
    /// 0x01 and its ack at 400 (Ready). A read's frame comes before its ack (bluetooth-jk02.md 2).
    fn ready_session(t0: Instant) -> Session {
        let mut s = Session::new(t0);
        assert_eq!(s.tick(ms(t0, 300)), vec![Action::Send(read_info())]);
        s.on_rx(frame(0x03), ms(t0, 310));
        assert_eq!(
            s.on_rx(ack(AckStatus::Accepted), ms(t0, 310)).last(),
            Some(&Action::Send(read_settings()))
        );
        s.on_rx(frame(0x01), ms(t0, 400));
        s.on_rx(ack(AckStatus::Accepted), ms(t0, 400));
        assert!(s.ready());
        s
    }

    /// Whether `a` sends `r`.
    fn sends(a: &[Action], r: Request) -> bool {
        a.contains(&Action::Send(r))
    }

    /// What the session tells of an ack.
    fn acked(code: u8, status: AckStatus, certain: bool) -> Action {
        Action::Emit(Event::Ack { code, status, certain })
    }

    const OK: AckStatus = AckStatus::Accepted;

    /// Reviewer's trace 1: 0x97 is resent and both copies are answered. The second ack comes
    /// while 0x96 is in flight, before its frame 0x01: it is not the 0x96's, so no early Ready,
    /// and the user's request goes only after the 0x96's own ack.
    #[test]
    fn duplicate_handshake_ack_is_not_the_0x96s() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        s.queue(write_0x6b());
        assert_eq!(s.tick(ms(t0, 300)), vec![Action::Send(read_info())]);
        assert_eq!(s.tick(ms(t0, 3300)), vec![Action::Send(read_info())]);
        s.on_rx(frame(0x03), ms(t0, 4000));
        // Either copy's: the second one's ack may still come.
        let a = s.on_rx(ack(OK), ms(t0, 4010));
        assert_eq!(a, vec![acked(0x97, OK, false), Action::Send(read_settings())]);
        // The second copy's answer.
        s.on_rx(frame(0x03), ms(t0, 4100));
        assert_eq!(s.on_rx(ack(AckStatus::Accepted), ms(t0, 4110)), vec![]);
        assert!(!s.ready());
        assert_eq!(s.in_flight(), Some(0x96));
        // The 0x96's own answer.
        s.on_rx(frame(0x01), ms(t0, 4170));
        s.on_rx(frame(0x03), ms(t0, 4270));
        let a = s.on_rx(ack(OK), ms(t0, 4280));
        assert_eq!(a, vec![acked(0x96, OK, true), Action::Emit(Event::Ready)]);
        // The 0x6B goes once ACK_TIMEOUT has passed after the 0x97's ack, and its ack is its own.
        let mut sent_at = None;
        for n in (4300..=8000).step_by(100) {
            if sends(&s.tick(ms(t0, n)), write_0x6b()) {
                sent_at = sent_at.or(Some(n));
            }
        }
        assert_eq!(sent_at, Some(7100));
        let a = s.on_rx(ack(OK), ms(t0, 8100));
        assert_eq!(a, vec![acked(0x6B, OK, true), Action::Send(read_settings())]);
    }

    /// Reviewer's trace 2: a write gets no answer; its late ack comes while the read-back is in
    /// flight, before its frame 0x01: it is not the 0x96's.
    #[test]
    fn late_write_ack_is_not_the_read_backs() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        let write_0x6c = build(0x6C, 4, &[1, 0, 0, 0]).unwrap();
        s.queue(write_0x6b());
        assert_eq!(s.tick(ms(t0, 500)), vec![Action::Send(write_0x6b())]);
        s.queue(write_0x6c);
        let no_answer = Action::Emit(Event::NoAnswer { code: 0x6B });
        assert_eq!(s.tick(ms(t0, 3500)), vec![no_answer, Action::Send(read_settings())]);
        assert_eq!(s.on_rx(ack(AckStatus::Accepted), ms(t0, 3550)), vec![]);
        assert_eq!(s.in_flight(), Some(0x96));
        // The read-back's own answer; the late ack was seen, so the 0x6C need not wait.
        s.on_rx(frame(0x01), ms(t0, 3600));
        let a = s.on_rx(ack(OK), ms(t0, 3700));
        assert_eq!(a, vec![acked(0x96, OK, true), Action::Send(write_0x6c)]);
    }

    /// A read sent twice, answered once so far: the other copy's ack may still come. The next
    /// write waits ACK_TIMEOUT so that ack finds nothing in flight. If it came, the write's ack
    /// is its own; if not, the write's ack may be that one, and says so. An answer that may be
    /// another's decides nothing, so even a refusal is then read back.
    #[test]
    fn write_after_a_resent_read_waits() {
        let refused = AckStatus::OutOfRange;
        for (second_answered, st) in [(true, OK), (false, OK), (false, refused)] {
            let t0 = Instant::now();
            let mut s = ready_session(t0);
            s.queue(read_settings());
            assert_eq!(s.tick(ms(t0, 500)), vec![Action::Send(read_settings())]);
            assert_eq!(s.tick(ms(t0, 3500)), vec![Action::Send(read_settings())]);
            s.queue(write_0x6b());
            s.on_rx(frame(0x01), ms(t0, 3600));
            let a = s.on_rx(ack(OK), ms(t0, 3700));
            assert_eq!(a, vec![acked(0x96, OK, false)]);
            if second_answered {
                s.on_rx(frame(0x01), ms(t0, 3800));
                assert_eq!(s.on_rx(ack(OK), ms(t0, 3900)), vec![]);
            }
            assert!(!sends(&s.tick(ms(t0, 6699)), write_0x6b()));
            assert_eq!(s.tick(ms(t0, 6700)), vec![Action::Send(write_0x6b())]);
            let a = s.on_rx(ack(st), ms(t0, 6800));
            assert_eq!(a, vec![acked(0x6B, st, second_answered), Action::Send(read_settings())]);
        }
    }

    /// 0x97 gets no answer: 0x96 still goes (R14), and its completion may be a late 0x97 ack's,
    /// so the user's command waits; an ack in the hold is a stray; the command's ack is its own.
    #[test]
    fn command_after_an_unanswered_0x97() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        s.queue(write_0x6b());
        s.tick(ms(t0, 300));
        s.tick(ms(t0, 3300));
        let no_answer = Action::Emit(Event::NoAnswer { code: 0x97 });
        assert_eq!(s.tick(ms(t0, 6300)), vec![no_answer, Action::Send(read_settings())]);
        s.on_rx(frame(0x01), ms(t0, 6400));
        let a = s.on_rx(ack(OK), ms(t0, 6500));
        assert_eq!(a, vec![acked(0x96, OK, false), Action::Emit(Event::Ready)]);
        assert_eq!(s.on_rx(ack(OK), ms(t0, 7000)), vec![]);
        assert!(!sends(&s.tick(ms(t0, 9499)), write_0x6b()));
        assert_eq!(s.tick(ms(t0, 9500)), vec![Action::Send(write_0x6b())]);
        let a = s.on_rx(ack(OK), ms(t0, 9600));
        assert_eq!(a, vec![acked(0x6B, OK, true), Action::Send(read_settings())]);
    }

    /// Plan 1's final re-review, minor 2: a write's answer may be another's, so what it did is
    /// read back before the write queued behind it goes.
    #[test]
    fn read_back_goes_first_after_an_uncertain_ack() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        let write_0x6c = build(0x6C, 4, &[1, 0, 0, 0]).unwrap();
        // A read sent twice, answered once: its other copy's ack may still come.
        s.queue(read_settings());
        s.tick(ms(t0, 500));
        s.tick(ms(t0, 3500));
        s.on_rx(frame(0x01), ms(t0, 3600));
        assert_eq!(s.on_rx(ack(OK), ms(t0, 3700)), vec![acked(0x96, OK, false)]);
        s.queue(write_0x6b());
        s.queue(write_0x6c);
        assert_eq!(s.tick(ms(t0, 6700)), vec![Action::Send(write_0x6b())]);
        let a = s.on_rx(ack(OK), ms(t0, 6800));
        assert_eq!(a, vec![acked(0x6B, OK, false), Action::Send(read_settings())]);
    }

    /// Plan 1's final re-review, minor 3: a read's frame 0x01 is lost (a bad sum), so its own
    /// ack comes before any answer frame, with nothing owed: that ack is its own. The resend
    /// then owes nothing more, and its answer is certain (so is the next write's).
    #[test]
    fn lost_answer_frame_owes_no_ack() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        s.queue(read_settings());
        assert_eq!(s.tick(ms(t0, 500)), vec![Action::Send(read_settings())]);
        // Frame 0x01 lost; frame 0x03 and the ack come. Nothing is completed by them.
        s.on_rx(frame(0x03), ms(t0, 600));
        assert_eq!(s.on_rx(ack(OK), ms(t0, 610)), vec![]);
        assert_eq!(s.tick(ms(t0, 3500)), vec![Action::Send(read_settings())]);
        s.on_rx(frame(0x01), ms(t0, 3600));
        assert_eq!(s.on_rx(ack(OK), ms(t0, 3700)), vec![acked(0x96, OK, true)]);
        s.queue(write_0x6b());
        assert_eq!(s.tick(ms(t0, 3800)), vec![Action::Send(write_0x6b())]);
        let a = s.on_rx(ack(OK), ms(t0, 3900));
        assert_eq!(a, vec![acked(0x6B, OK, true), Action::Send(read_settings())]);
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
        let a = s.on_rx(ack(OK), ms(t0, 520));
        assert_eq!(a, vec![acked(0x97, OK, true), Action::Send(read_settings())]);
        assert_eq!(s.in_flight(), Some(0x96));
    }

    #[test]
    fn ready_after_0x96_ack() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        s.tick(ms(t0, 300));
        s.on_rx(frame(0x03), ms(t0, 305));
        s.on_rx(ack(OK), ms(t0, 310));
        assert!(!s.ready());
        s.on_rx(frame(0x01), ms(t0, 390));
        let a = s.on_rx(ack(OK), ms(t0, 400));
        assert_eq!(a, vec![acked(0x96, OK, true), Action::Emit(Event::Ready)]);
        assert!(s.ready());
        assert_eq!(s.in_flight(), None);
    }

    #[test]
    fn user_write_waits_for_ready() {
        let t0 = Instant::now();
        let mut s = Session::new(t0);
        s.queue(write_0x6b());
        assert_eq!(s.tick(ms(t0, 300)), vec![Action::Send(read_info())]);
        s.on_rx(frame(0x03), ms(t0, 305));
        let a = s.on_rx(ack(OK), ms(t0, 310));
        assert_eq!(a.last(), Some(&Action::Send(read_settings())), "{a:?}");
        // Only the 0x96 ack opens the gate, and the write goes right behind Ready.
        s.on_rx(frame(0x01), ms(t0, 390));
        let a = s.on_rx(ack(OK), ms(t0, 400));
        let ready = Action::Emit(Event::Ready);
        assert_eq!(a, vec![acked(0x96, OK, true), ready, Action::Send(write_0x6b())]);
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
        // Its ack queues no second read-back. The 0x6B's ack may still come (it was not seen
        // before the read-back's frame), so the 0x6C waits ACK_TIMEOUT for it.
        s.on_rx(frame(0x01), ms(t0, 3550));
        assert_eq!(s.on_rx(ack(OK), ms(t0, 3600)), vec![acked(0x96, OK, false)]);
        assert_eq!(s.tick(ms(t0, 6599)), vec![]);
        assert_eq!(s.tick(ms(t0, 6600)), vec![Action::Send(write_0x6c)]);
        // 0x6C acked, its own ack: its read-back is the last thing queued.
        let a = s.on_rx(ack(OK), ms(t0, 6700));
        assert_eq!(a, vec![acked(0x6C, OK, true), Action::Send(read_settings())]);
    }

    #[test]
    fn accepted_write_rereads_settings() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        s.queue(write_0x6b());
        s.tick(ms(t0, 500));
        let a = s.on_rx(ack(OK), ms(t0, 600));
        assert_eq!(a, vec![acked(0x6B, OK, true), Action::Send(read_settings())]);
        // The re-read's own ack queues nothing more.
        s.on_rx(frame(0x01), ms(t0, 650));
        assert_eq!(s.on_rx(ack(OK), ms(t0, 700)), vec![acked(0x96, OK, true)]);
        assert_eq!(s.tick(ms(t0, 800)), vec![]);
    }

    #[test]
    fn refused_write_does_not_reread() {
        let t0 = Instant::now();
        let mut s = ready_session(t0);
        s.queue(write_0x6b());
        s.tick(ms(t0, 500));
        let a = s.on_rx(ack(AckStatus::OutOfRange), ms(t0, 600));
        assert_eq!(a, vec![acked(0x6B, AckStatus::OutOfRange, true)]);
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

    /// Silent ends the session: nothing is sent with it, so nothing that never went out is
    /// reported in flight.
    #[test]
    fn nothing_goes_with_silent() {
        let t0 = Instant::now();
        let mut s = ready_session(t0); // Ready at 400 ms, no frame since
        s.queue(write_0x6b());
        assert_eq!(s.tick(ms(t0, 20_400)), vec![Action::Emit(Event::Silent)]);
        assert_eq!(s.in_flight(), None);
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
