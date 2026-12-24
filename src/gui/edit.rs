//! One edit of a field, or one Service command: the typed value, what the guards still need (the
//! library's `guard` rules), and what became of the write: the BMS's answer, then (a field) the
//! value read back. No I/O: the window feeds it the hub's write state and the frames that came
//! after the answer. The window has one: a write or a command at a time.

use super::model::sent;
use jkpulse::fields::{Command, Field, Value, Warning, command_request};
use jkpulse::frame::{AckStatus, Frame, Request};
use jkpulse::guard::{Missing, command_ok, guard_ok};
use jkpulse::hub::{Came, WriteState};
use std::fmt;
use std::time::Duration;

/// Its `Debug` masks every text value: one may be a passcode (`Stage::Sent::before`,
/// `Stage::Done::read_back`).
#[derive(Clone, PartialEq)]
pub enum Stage {
    /// Typing: Write goes once the value is one the field takes and the guards are met.
    Editing,
    /// Sent, waiting for the BMS's answer; `before` is the field's value read before it (a
    /// command has none).
    Sent { code: u8, before: Option<Value> },
    /// The BMS accepted; a field waits for the value read back.
    Accepted { code: u8 },
    /// The BMS answered `status`, but the answer may be an earlier request's or is a code the
    /// program does not know (the session's `certain` false): a field's value read back decides.
    Unsure { code: u8, status: AckStatus },
    /// The value read back after the answer; `matches`: it is the value written. Final: a
    /// later frame (a change made elsewhere) does not change what this write read back.
    Done { read_back: Value, matches: bool },
    /// The BMS refused, and the answer is surely this write's; a field's value is read back all
    /// the same (an answer that came very late only looks sure).
    Refused(AckStatus),
    /// No answer in 3 s: the session reads the value back.
    NoAnswer,
    /// The link dropped first: what the BMS did is unknown until the value is read back.
    Unknown,
}

/// What an edit writes.
#[derive(Debug, Clone, Copy)]
enum Target {
    Field(&'static Field),
    /// Service level; nothing is read back.
    Command(&'static Command),
}

/// The edit of one field (or one command) of one device. Once sent it is never sent again:
/// Write is for the `Editing` stage only, and a new edit starts at `Editing`. Its `Debug` masks
/// a passcode's text, as `Stage`'s masks the values.
#[derive(Clone)]
pub struct Edit {
    pub device: usize,
    /// The field's or the command's key (no command's is a field's).
    pub key: &'static str,
    pub text: String,
    /// "I understand" ticked; it counts only for the warnings it was given under (`understand`).
    pub understood: bool,
    pub typed_name: String,
    pub stage: Stage,
    /// The hub's answer this edit took (the `Done` row words it too).
    pub answer: Option<WriteState>,
    /// The user typed or chose the value: a newer frame leaves it as it is (`renew`).
    pub touched: bool,
    /// Its device has no link now: nothing is read back.
    pub down: bool,
    /// The read-back is over and brought no value: the BMS did not answer it, or the frame was
    /// lost. (Before the write's answer it says nothing.)
    pub unread: bool,
    /// The field's frame was old when this was opened: its count then, and when it had come. A
    /// fresh one: `None`.
    pub since: Option<(u64, Came)>,
    /// How old that frame is, when the read asked for at the opening brought none (`renew`).
    old: Option<Duration>,
    /// The field's value now, the row's "Was"; none for a command.
    was: Option<Value>,
    t: Target,
    /// The warnings shown when the tick was given, and whether the settings were `old`.
    ticked: (Vec<Warning>, bool),
}

/// A value in a `Debug`: a number as it is, a text masked (it may be a passcode).
struct Masked<'a>(&'a Value);

impl fmt::Debug for Masked<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.0 {
            Value::Num(n) => write!(f, "Num({n})"),
            Value::Text(_) => f.write_str("Text(••••••)"),
        }
    }
}

impl fmt::Debug for Stage {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Stage::Editing => f.write_str("Editing"),
            Stage::Sent { code, before } => {
                let before = before.as_ref().map(Masked);
                f.debug_struct("Sent").field("code", code).field("before", &before).finish()
            }
            Stage::Accepted { code } => f.debug_struct("Accepted").field("code", code).finish(),
            Stage::Unsure { code, status } => {
                f.debug_struct("Unsure").field("code", code).field("status", status).finish()
            }
            Stage::Done { read_back, matches } => f
                .debug_struct("Done")
                .field("read_back", &Masked(read_back))
                .field("matches", matches)
                .finish(),
            Stage::Refused(s) => f.debug_tuple("Refused").field(s).finish(),
            Stage::NoAnswer => f.write_str("NoAnswer"),
            Stage::Unknown => f.write_str("Unknown"),
        }
    }
}

impl fmt::Debug for Edit {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let secret = self.field().is_some_and(|x| x.secret);
        let text: &dyn fmt::Debug = if secret { &"••••••" } else { &self.text };
        f.debug_struct("Edit")
            .field("device", &self.device)
            .field("key", &self.key)
            .field("text", text)
            .field("understood", &self.understood)
            .field("typed_name", &self.typed_name)
            .field("stage", &self.stage)
            .field("answer", &self.answer)
            .finish_non_exhaustive()
    }
}

/// What is typed, judged: the value, its warnings, what the guards need and still miss.
pub struct Check {
    /// A field's always; a command's when it takes one (the clock's empty value: now).
    pub value: Result<Option<Value>, String>,
    pub warnings: Vec<Warning>,
    /// The settings are this old, and the BMS did not send them again: a warning too.
    pub old: Option<Duration>,
    /// The tick "I understand": a Careful field, or any warning.
    pub need_understood: bool,
    /// The tick is given, and for these warnings (`Edit::understand`).
    pub understood: bool,
    /// The device's name typed: a Service field.
    pub need_name: bool,
    pub can_write: bool,
    /// What the guards miss with what is ticked and typed now.
    pub missing: Option<Missing>,
}

/// What the input of `f` starts with: its value now (a passcode: empty).
fn start(f: &Field, now: &Value) -> String {
    if f.secret { String::new() } else { plain(f, now) }
}

/// `v` as the input holds it: a number with the field's decimals and no unit, or the text.
pub fn plain(f: &Field, v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        Value::Num(n) => {
            let d = if f.scale < 1.0 { (1.0 / f.scale).log10().round() as usize } else { 0 };
            format!("{n:.d$}")
        }
    }
}

impl Edit {
    /// An edit of `f` on device `device`, the input holding `current` (a passcode: empty).
    pub fn new(device: usize, f: &'static Field, current: &Value) -> Edit {
        let e = Edit::of(device, f.key, start(f, current), Target::Field(f));
        Edit { was: Some(current.clone()), ..e }
    }

    /// A command of device `device`, its value (if it takes one) empty.
    pub fn new_command(device: usize, c: &'static Command) -> Edit {
        Edit::of(device, c.key, String::new(), Target::Command(c))
    }

    fn of(device: usize, key: &'static str, text: String, t: Target) -> Edit {
        Edit {
            device,
            key,
            text,
            understood: false,
            typed_name: String::new(),
            stage: Stage::Editing,
            answer: None,
            touched: false,
            down: false,
            unread: false,
            since: None,
            old: None,
            was: None,
            t,
            ticked: (vec![], false),
        }
    }

    /// The field edited; `None` for a command.
    pub fn field(&self) -> Option<&'static Field> {
        match self.t {
            Target::Field(f) => Some(f),
            Target::Command(_) => None,
        }
    }

    /// The command; `None` for a field.
    pub fn command(&self) -> Option<&'static Command> {
        match self.t {
            Target::Command(c) => Some(c),
            Target::Field(_) => None,
        }
    }

    /// The request for `v`, the value `check` gave. The clock with no value: the PC's time now
    /// (taken when it is sent, as the CLI does).
    pub fn request(&self, v: Option<&Value>) -> Result<Request, String> {
        match (self.t, v) {
            (Target::Field(f), Some(v)) => f.request(v),
            (Target::Field(f), None) => Err(format!("{} needs a value", f.key)),
            (Target::Command(c), None) if c.key == "clock" => {
                command_request(c, Some(&Value::Num(crate::unix_now().floor())))
            }
            (Target::Command(c), v) => command_request(c, v),
        }
    }

    /// The typed value judged against the frames last read, the device's advertised name and the
    /// `telemetry` while it is fresh (`None`: it is not; only a command reads it: the emergency
    /// start's time left, the current under a calibration). The needs are the library's guard
    /// rules (`guard_ok`), asked once with the name given (does it want the tick?) and once with
    /// the tick given (does it want the name?); a command's are `command_ok`.
    pub fn check(
        &self,
        settings: &Frame,
        info: &Frame,
        device_name: &str,
        telemetry: Option<&Frame>,
    ) -> Check {
        let f = match self.t {
            Target::Field(f) => f,
            Target::Command(c) => return self.check_command(c, info, device_name, telemetry),
        };
        // A value the request cannot carry is no value: never rounded, never cut to fit.
        let value = f.parse(&self.text).and_then(|v| f.request(&v).map(|_| v));
        let warnings = value.as_ref().map_or_else(|_| vec![], |v| f.warnings(v, settings, info));
        // Old settings are a warning of the window's own: the tick, as for the library's.
        let old = self.old;
        let guard = |confirm: Option<&str>, service: Option<&str>| match old {
            Some(_) if confirm.is_none() => Some(Missing::Confirm { careful: false }),
            _ => guard_ok(f, &warnings, confirm, service, device_name).err(),
        };
        let need_understood =
            matches!(guard(None, Some(device_name)), Some(Missing::Confirm { .. }));
        let need_name = matches!(guard(Some(f.key), None), Some(Missing::Name | Missing::NoName));
        // A tick given under other warnings (the frames changed since) is no tick.
        let understood = self.understood && self.ticked.0 == warnings
            && self.ticked.1 == old.is_some();
        let missing = guard(understood.then_some(f.key), Some(&self.typed_name));
        let can_write = self.stage == Stage::Editing && value.is_ok() && missing.is_none();
        let value = value.map(Some);
        Check { value, warnings, old, need_understood, understood, need_name, can_write, missing }
    }

    /// A command (`command_ok`, the CLI's rule): the emergency start's direction by its time left,
    /// the tick for any warning (`Command::warnings`: a code this BMS does not list, a calibration
    /// that cannot be right), Service level (the name typed).
    fn check_command(
        &self,
        c: &'static Command,
        info: &Frame,
        device_name: &str,
        telemetry: Option<&Frame>,
    ) -> Check {
        let typed = self.text.trim();
        let value = match c.enc {
            None => Ok(None),
            Some(_) if c.key == "clock" && typed.is_empty() => Ok(None),
            Some(_) => c.parse(typed).map(Some),
        };
        // Never rounded, never cut to fit: the request must carry it as typed.
        let value = value.and_then(|v| self.request(v.as_ref()).map(|_| v));
        let typed = value.as_ref().ok().and_then(Option::as_ref);
        let warnings = c.warnings(typed, info, telemetry);
        let left = telemetry.and_then(|t| sent(t, "emergency_time_left"));
        let need_understood = !warnings.is_empty();
        let understood = self.understood && self.ticked.0 == warnings;
        let confirm = understood.then_some(c.key);
        let missing = command_ok(c, &warnings, left, confirm, Some(&self.typed_name), device_name);
        let missing = missing.err();
        let can_write = self.stage == Stage::Editing && value.is_ok() && missing.is_none();
        let (need_name, old) = (true, None);
        Check { value, warnings, old, need_understood, understood, need_name, can_write, missing }
    }

    /// Whether what became of the write is known, or will not be learnt here (an answered one
    /// without a link, or whose read-back was lost): the user closes it then, never while it is
    /// awaited.
    /// A command reads nothing back: its answer is its result.
    pub fn result(&self) -> bool {
        match (&self.stage, self.t) {
            (Stage::Editing | Stage::Sent { .. }, _) => false,
            (_, Target::Command(_)) => true,
            (Stage::Accepted { .. } | Stage::Unsure { .. }, _) => self.down || self.unread,
            (s, Target::Field(_)) => matches!(
                s,
                Stage::Done { .. } | Stage::Refused(_) | Stage::NoAnswer | Stage::Unknown
            ),
        }
    }

    /// Ticks (or unticks) "I understand" for `warnings`, the ones shown now.
    pub fn understand(&mut self, on: bool, warnings: &[Warning]) {
        self.understood = on;
        self.ticked = (warnings.to_vec(), self.old.is_some());
    }

    /// The user typed or chose `text`: a tick is for what it was given to, the new value is judged
    /// again.
    pub fn typed(&mut self) {
        self.touched = true;
        self.understand(false, &[]);
    }

    /// Before Write: the field's value is `now`, the settings `old` (see there). Another value than
    /// the one shown so far takes the tick back, and an input nobody has touched follows it.
    pub fn renew(&mut self, now: Value, old: Option<Duration>) {
        let (Stage::Editing, Target::Field(f)) = (&self.stage, self.t) else { return };
        self.old = old;
        if self.was.as_ref() != Some(&now) {
            if !self.touched {
                self.text = start(f, &now);
            }
            self.understand(false, &[]);
            self.was = Some(now);
        }
    }

    /// `Hub::send` took the write (code `code`); `before` is the field's value read before it.
    pub fn sent(&mut self, code: u8, before: Option<Value>) {
        if self.stage == Stage::Editing {
            self.stage = Stage::Sent { code, before };
        }
    }

    /// The device's write state: the answer to this edit's write, if it is that one's.
    pub fn on_write(&mut self, w: &WriteState) {
        let Stage::Sent { code, .. } = self.stage else { return };
        self.stage = match *w {
            WriteState::Answered { code: c, status, certain } if c == code => match status {
                _ if !certain => Stage::Unsure { code, status },
                AckStatus::Accepted => Stage::Accepted { code },
                _ => Stage::Refused(status),
            },
            WriteState::NoAnswer { code: c } if c == code => Stage::NoAnswer,
            WriteState::Lost { code: c } if c == code => Stage::Unknown,
            _ => return,
        };
        self.answer = Some(*w);
    }

    /// A frame that came after the answer (the window's to tell): of this field's block, it
    /// holds the value read back, whatever the answer was.
    pub fn on_frame(&mut self, frame: &[u8; 300]) {
        let Target::Field(f) = self.t else { return };
        let waits = match self.stage {
            Stage::Accepted { .. } | Stage::Unsure { .. } | Stage::Refused(_) => true,
            Stage::NoAnswer | Stage::Unknown => true,
            Stage::Editing | Stage::Sent { .. } | Stage::Done { .. } => false,
        };
        if !waits || frame[4] != f.block as u8 {
            return;
        }
        let read_back = f.read(frame);
        // The input is locked once sent: what it holds is what was written; compared in whole
        // steps, as it was sent.
        let matches = f.parse(&self.text).is_ok_and(|v| f.same(&v, &read_back));
        self.stage = Stage::Done { read_back, matches };
    }

    /// The window's device is now `current`: false for another device (the edit is cancelled,
    /// never applied to it).
    pub fn on_device_switch(&mut self, current: usize) -> bool {
        current == self.device
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkpulse::fields::{Block, CLOCK_EPOCH, COMMANDS, byte, command_request, field};
    use AckStatus::{Accepted, OutOfRange};

    const INFO: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-info.bin");
    const SETTINGS: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-settings.bin");
    /// No current flows, the emergency start does not run (0 s left).
    const TELEMETRY: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-telemetry.bin");
    /// The vectors' Bluetooth name (a dummy).
    const NAME: &str = "JK-TEST";
    const DELTA: &str = "balance_trigger_delta";

    /// An edit of `key` on device 0, `text` typed.
    fn edit(key: &str, text: &str) -> Edit {
        let f = field(key).unwrap();
        let frame = if f.block == Block::Info { INFO } else { SETTINGS };
        let mut e = Edit::new(0, f, &f.read(frame));
        e.text = text.into();
        e
    }

    /// Judged with the vectors, the telemetry fresh.
    fn check(e: &Edit) -> Check {
        named(e, NAME)
    }

    /// `check` on a device that advertises `name`.
    fn named(e: &Edit, name: &str) -> Check {
        let t = (*TELEMETRY).into();
        e.check(&(*SETTINGS).into(), &(*INFO).into(), name, Some(&t))
    }

    fn can(e: &Edit) -> bool {
        check(e).can_write
    }

    /// The settings vector with `key` (a u32 field) set to `raw`.
    fn settings_with(key: &str, raw: u32) -> [u8; 300] {
        let f = field(key).unwrap();
        let (mut s, b) = (*SETTINGS, byte(f.block, f.addr));
        s[b..b + 4].copy_from_slice(&raw.to_le_bytes());
        s
    }

    /// An edit of the balance delta to `text` V, written: Sent, its code.
    fn written(text: &str) -> (Edit, u8) {
        let mut e = edit(DELTA, text);
        assert!(can(&e), "{text}: Normal, no warning");
        let code = field(DELTA).unwrap().write.as_ref().unwrap().code;
        e.sent(code, Some(Value::Num(0.010)));
        assert_eq!(e.stage, Stage::Sent { code, before: Some(Value::Num(0.010)) });
        assert!(!can(&e), "sent: the Write button is gone");
        (e, code)
    }

    #[test]
    fn starts_with_the_current_value() {
        assert_eq!(Edit::new(0, field(DELTA).unwrap(), &Value::Num(0.01)).text, "0.010");
        assert_eq!(check(&edit("cell_rcv", "3.450")).value, Ok(Some(Value::Num(3.45))));
        let pass = field("bt_passcode").unwrap();
        assert_eq!(Edit::new(0, pass, &pass.read(INFO)).text, "", "a passcode is never shown");
    }

    /// Another value read before Write takes the tick back; the same one does not. An input nobody
    /// has touched follows it, a typed one stays; a passcode's stays empty; a sent one is locked.
    #[test]
    fn a_newer_value_takes_the_tick_back() {
        let (rcv, v) = (field("cell_rcv").unwrap(), Value::Num);
        let mut e = Edit::new(0, rcv, &v(3.45));
        e.understand(true, &[]);
        e.renew(v(3.45), None);
        assert!(can(&e), "the same value");
        e.renew(v(3.44), None);
        assert_eq!((e.text.as_str(), check(&e).understood, can(&e)), ("3.440", false, false));
        e.text = "3.5".into();
        e.typed();
        e.understand(true, &[]);
        e.renew(v(3.45), None);
        assert_eq!((e.text.as_str(), can(&e)), ("3.5", false));
        e.understand(true, &[]);
        e.sent(0x09, None);
        e.renew(v(3.4), None);
        assert_eq!((e.text.as_str(), e.understood), ("3.5", true), "what was sent");
        let mut e = Edit::new(0, field("bt_passcode").unwrap(), &Value::Text("1111".into()));
        e.renew(Value::Text("2222".into()), None);
        assert_eq!(e.text, "");
    }

    /// Old settings need the tick of any field, given while they are told as old; it holds while
    /// they only get older.
    #[test]
    fn old_settings_need_the_tick() {
        let old = |s| Some(Duration::from_secs(s));
        let mut e = edit(DELTA, "0.011");
        assert!(can(&e));
        e.renew(Value::Num(0.010), old(300));
        let c = check(&e);
        assert_eq!((c.old, c.need_understood, c.need_name), (old(300), true, false));
        assert_eq!((c.can_write, c.missing), (false, Some(Missing::Confirm { careful: false })));
        e.understand(true, &c.warnings);
        assert!(can(&e));
        e.renew(Value::Num(0.010), old(301));
        assert!(can(&e), "only older");
        e.renew(Value::Num(0.010), None);
        assert!(can(&e) && !check(&e).need_understood, "read after all: nothing to tick");
        // A tick given before they were told as old is not for that.
        let mut e = edit("cell_count", "17");
        e.understand(true, &check(&e).warnings);
        assert!(can(&e));
        e.renew(Value::Num(16.0), old(300));
        assert!(!can(&e) && !check(&e).understood);
        // A Service field needs both.
        let mut e = edit("emergency_duration", "10");
        e.renew(field(e.key).unwrap().read(INFO), old(300));
        e.typed_name = NAME.into();
        let c = check(&e);
        assert_eq!((c.need_understood, c.need_name, c.can_write), (true, true, false));
        e.understand(true, &c.warnings);
        assert!(can(&e));
    }

    /// An answered write is closed while there is no link to read it back over; one that waits for
    /// its answer never is.
    #[test]
    fn closed_without_a_link_once_answered() {
        for certain in [true, false] {
            let (mut e, code) = written("0.011");
            e.down = true;
            assert!(!e.result(), "awaited");
            e.on_write(&WriteState::Answered { code, status: Accepted, certain });
            assert!(e.result(), "certain: {certain}");
            e.down = false;
            assert!(!e.result(), "read back soon");
        }
    }

    #[test]
    fn careful_needs_understood() {
        let mut e = edit("cell_count", "17");
        let c = check(&e);
        assert_eq!(c.value, Ok(Some(Value::Num(17.0))));
        assert_eq!((c.need_understood, c.need_name, c.can_write), (true, false, false));
        e.understand(true, &c.warnings);
        assert!(can(&e));
    }

    #[test]
    fn warning_needs_understood() {
        // 3.7 V is above OVP (3.6 V): the chain's RCV < OVP.
        let mut e = edit("cell_rcv", "3.7");
        let c = check(&e);
        let rule = Warning::Chain {
            low: ("RCV", "RCV"),
            high: ("OVP", "OVP"),
            other: 3.6,
            unit: "V",
        };
        assert!(c.warnings.contains(&rule), "{:?}", c.warnings);
        assert!(c.need_understood && !c.can_write);
        e.understand(true, &c.warnings);
        assert!(can(&e));
        // Charging again below 95 °C with the protection below that: a Normal field, in its range.
        let mut e = edit("charge_otp_recovery", "95");
        let c = check(&e);
        assert!(matches!(c.warnings[..], [Warning::Chain { .. }]), "{:?}", c.warnings);
        assert!(c.need_understood && !c.can_write);
        e.understand(true, &c.warnings);
        assert!(can(&e));
        // A Normal field: free without a warning, ticked with one.
        let c = check(&edit(DELTA, "0.011"));
        assert!(c.warnings.is_empty() && !c.need_understood && c.can_write);
        let mut far = edit(DELTA, "1.5");
        let c = check(&far);
        assert_eq!(c.warnings, vec![Warning::OutOfRange { lo: 0.003, hi: 0.998, unit: "V" }]);
        assert!(c.need_understood && !c.can_write);
        far.understand(true, &c.warnings);
        assert!(can(&far));
        // Never rounded: a value between two steps cannot be written.
        let c = check(&edit(DELTA, "0.0115"));
        assert!(c.value.is_err() && !c.can_write);
    }

    #[test]
    fn service_needs_typed_name() {
        let mut e = edit("emergency_duration", "10");
        let c = check(&e);
        assert_eq!((c.need_understood, c.need_name, c.can_write), (false, true, false));
        for typed in ["", "jk-test", "JK-TES", "JK-TEST "] {
            e.typed_name = typed.into();
            assert!(!can(&e), "{typed:?}");
        }
        e.understand(true, &[]);
        assert!(!can(&e), "a tick is no name");
        e.typed_name = NAME.into();
        assert!(can(&e));
        // A device that advertises no name cannot confirm a Service write.
        let c = named(&e, "");
        assert_eq!((c.can_write, c.missing), (false, Some(Missing::NoName)));
    }

    #[test]
    fn accepted_then_read_back_matches() {
        let (mut e, code) = written("0.011");
        let back = settings_with(DELTA, 11);
        // A frame before the answer is no read-back; nor is another request's answer.
        e.on_frame(&back);
        e.on_write(&WriteState::Sent { code });
        e.on_write(&WriteState::Answered { code: 0x96, status: Accepted, certain: true });
        assert!(matches!(e.stage, Stage::Sent { .. }), "{:?}", e.stage);
        e.on_write(&WriteState::Answered { code, status: Accepted, certain: true });
        assert_eq!(e.stage, Stage::Accepted { code });
        // Another block's frame is not this field's.
        e.on_frame(INFO);
        assert_eq!(e.stage, Stage::Accepted { code });
        e.on_frame(&back);
        assert_eq!(e.stage, Stage::Done { read_back: Value::Num(0.011), matches: true });
        assert!(!can(&e));
        // Final: a later change made elsewhere is not this write's read-back.
        e.on_frame(SETTINGS);
        assert_eq!(e.stage, Stage::Done { read_back: Value::Num(0.011), matches: true });
        // Accepted, but the value read back is not the one written.
        let (mut e, code) = written("0.011");
        e.on_write(&WriteState::Answered { code, status: Accepted, certain: true });
        e.on_frame(SETTINGS);
        assert_eq!(e.stage, Stage::Done { read_back: Value::Num(0.010), matches: false });
    }

    #[test]
    fn refused_out_of_range() {
        let (mut e, code) = written("0.011");
        let refused = WriteState::Answered { code, status: OutOfRange, certain: true };
        e.on_write(&refused);
        assert_eq!((&e.stage, e.answer), (&Stage::Refused(OutOfRange), Some(refused)));
        assert!(!can(&e) && e.result());
        // The value is read back all the same: the refusal may be an earlier request's that came
        // late, and the write was done.
        e.on_frame(INFO);
        assert_eq!(e.stage, Stage::Refused(OutOfRange), "another block's frame");
        for (mv, read_back, matches) in [(10, 0.010, false), (11, 0.011, true)] {
            let mut e = e.clone();
            e.on_frame(&settings_with(DELTA, mv));
            assert_eq!(e.stage, Stage::Done { read_back: Value::Num(read_back), matches });
            assert!(!can(&e) && e.result());
        }
    }

    /// The value read back is compared in whole steps (M3): "0.0110000001" is sent as 11 mV, so
    /// 0.011 V read back is as written.
    #[test]
    fn read_back_is_compared_in_whole_steps() {
        let (mut e, code) = written("0.0110000001");
        e.on_write(&WriteState::Answered { code, status: Accepted, certain: true });
        e.on_frame(&settings_with(DELTA, 11));
        assert_eq!(e.stage, Stage::Done { read_back: Value::Num(0.011), matches: true });
    }

    /// The emergency start goes only the way its fresh time left says (`guard::toggle_ok`, the
    /// CLI's rule too): On while it does not run, Off while it does, neither without one.
    #[test]
    fn emergency_goes_only_the_way_the_time_left_says() {
        use jkpulse::guard::Toggle;
        let named = |key| {
            let mut e = cmd(key);
            e.typed_name = NAME.into();
            e
        };
        let (on, off) = (named("emergency_on"), named("emergency_off"));
        let go = |e: &Edit, left: Option<u16>| {
            let (f, mut t) = (field("emergency_time_left").unwrap(), *TELEMETRY);
            let at = byte(f.block, f.addr);
            t[at..at + 2].copy_from_slice(&left.unwrap_or(0).to_le_bytes());
            let t = left.map(|_| Frame::from(t));
            e.check(&(*SETTINGS).into(), &(*INFO).into(), NAME, t.as_ref())
        };
        assert!(go(&on, Some(0)).can_write && go(&off, Some(754)).can_write);
        for (e, left, why) in [
            (&on, Some(754), Toggle::Running),
            (&off, Some(0), Toggle::Stopped),
            (&on, None, Toggle::Unknown),
            (&off, None, Toggle::Unknown),
        ] {
            let c = go(e, left);
            assert_eq!((c.can_write, c.missing), (false, Some(Missing::Toggle(why))), "{left:?}");
        }
        // Any other command: the time left plays no part.
        let mut restart = named("restart");
        let w = go(&restart, None).warnings;
        restart.understand(true, &w);
        assert!(go(&restart, None).can_write);
    }

    /// An answer that may be an earlier request's decides nothing: the read-back does. No answer
    /// at all: the same.
    #[test]
    fn unsure_or_no_answer_waits_for_read_back() {
        let (mut e, code) = written("0.011");
        e.on_write(&WriteState::Answered { code, status: OutOfRange, certain: false });
        assert_eq!(e.stage, Stage::Unsure { code, status: OutOfRange });
        e.on_frame(&settings_with(DELTA, 11));
        assert_eq!(e.stage, Stage::Done { read_back: Value::Num(0.011), matches: true });
        let (mut e, code) = written("0.011");
        e.on_write(&WriteState::NoAnswer { code });
        assert_eq!(e.stage, Stage::NoAnswer);
        e.on_frame(SETTINGS);
        assert_eq!(e.stage, Stage::Done { read_back: Value::Num(0.010), matches: false });
    }

    /// Review Focus 1: the link drops while the write waits for its answer.
    #[test]
    fn lost_while_sent_is_unknown() {
        let (mut e, code) = written("0.011");
        e.on_write(&WriteState::Lost { code });
        assert_eq!(e.stage, Stage::Unknown);
        assert!(!can(&e), "never re-armed: the user starts a new edit");
        // Nothing turns it back into a write; a later answer is not its own.
        e.on_write(&WriteState::Answered { code, status: Accepted, certain: true });
        e.sent(code, Some(Value::Num(0.010)));
        assert_eq!(e.stage, Stage::Unknown);
        assert!(!can(&e));
        // The value read back once the link is up again.
        e.on_frame(&settings_with(DELTA, 11));
        assert_eq!(e.stage, Stage::Done { read_back: Value::Num(0.011), matches: true });
        assert!(!can(&e));
        assert!(can(&edit(DELTA, "0.011")), "a new edit may go");
    }

    /// A tick holds only for the warnings it was given under: frames that change them (a
    /// re-read, a read-back, a reconnect) take it back, at the send-time check too.
    #[test]
    fn tick_is_for_the_warnings_it_was_given_under() {
        // RCV 3.5 V: Careful, no warning with OVP at 3.6 V.
        let mut e = edit("cell_rcv", "3.5");
        let c = check(&e);
        assert!(c.warnings.is_empty() && c.need_understood);
        e.understand(true, &c.warnings);
        assert!(can(&e) && check(&e).understood);
        // OVP now 3.4 V: RCV < OVP is broken; the tick was not given for that.
        let lower = settings_with("cell_ovp", 3400).into();
        let c = e.check(&lower, &(*INFO).into(), NAME, None);
        assert!(!c.warnings.is_empty() && !c.understood && !c.can_write);
        e.understand(true, &c.warnings);
        assert!(e.check(&lower, &(*INFO).into(), NAME, None).can_write);
        assert!(!can(&e), "back to the first frames: other warnings again");
        // Set straight, without its warnings, the tick counts only where there are none.
        let mut far = edit(DELTA, "1.5");
        far.understood = true;
        assert!(!can(&far));
    }

    fn cmd(key: &str) -> Edit {
        Edit::new_command(0, jkpulse::fields::command(key).unwrap())
    }

    /// The rows of both pages are found by key: a command's is never a field's.
    #[test]
    fn command_keys_are_no_field_keys() {
        for c in COMMANDS {
            assert!(field(c.key).is_none(), "{}", c.key);
        }
    }

    /// Service: the name typed, exactly. A command this BMS does not list is a warning, never a
    /// refusal: the tick, then the name.
    #[test]
    fn command_needs_the_name_and_a_tick_when_not_listed() {
        let mut e = cmd("emergency_on"); // 0x6B: listed on V19.30
        let c = check(&e);
        assert_eq!(c.value, Ok(None));
        assert_eq!((c.need_understood, c.need_name, c.can_write), (false, true, false));
        for typed in ["", "jk-test", "JK-TES", "JK-TEST "] {
            e.typed_name = typed.into();
            assert!(!can(&e), "{typed:?}");
        }
        e.typed_name = NAME.into();
        assert!(can(&e));
        let c = named(&e, "");
        assert_eq!(c.missing, Some(Missing::NoName));
        let mut e = cmd("restart"); // 0x66: not listed
        e.typed_name = NAME.into();
        let c = check(&e);
        assert_eq!(c.warnings, vec![Warning::NotListed { code: 0x66 }]);
        assert!(c.need_understood && c.need_name && !c.can_write);
        e.understand(true, &c.warnings);
        assert!(can(&e));
    }

    /// A value the request cannot carry is no value; the clock's empty one is the PC's time,
    /// taken when it is sent.
    #[test]
    fn command_value_is_never_clamped() {
        let mut e = cmd("soc_calibration"); // one byte
        for (text, ok) in [
            ("50", true),
            ("0", true),
            ("255", true),
            ("256", false),
            ("50.5", false),
            ("-1", false),
            ("", false),
            ("x", false),
        ] {
            e.text = text.into();
            assert_eq!(check(&e).value.is_ok(), ok, "{text:?}");
        }
        e.text = "50".into();
        let soc = e.command().unwrap();
        let v = check(&e).value.unwrap();
        assert_eq!(e.request(v.as_ref()), command_request(soc, Some(&Value::Num(50.0))));
        let mut e = cmd("clock");
        assert_eq!(check(&e).value, Ok(None), "empty: now");
        let req = e.request(None).unwrap();
        let raw = u32::from_le_bytes(req.bytes()[6..10].try_into().unwrap()) as f64;
        assert!((raw + CLOCK_EPOCH - crate::unix_now()).abs() < 2.0, "{raw}");
        e.text = "1797760633".into();
        let v = check(&e).value.unwrap();
        assert_eq!(v, Some(Value::Num(1_797_760_633.0)));
        assert_eq!(&e.request(v.as_ref()).unwrap().bytes()[6..10], &219_952_633u32.to_le_bytes());
    }

    /// What is typed with `−` or a unit gives the value the line "becomes" shows, in either
    /// language, and it is the one sent and looked for in the read-back.
    #[test]
    fn a_unit_or_a_minus_sign_gives_the_value_shown() {
        use crate::gui::{i18n::Lang, settings::shown};
        for (key, text, as_plain, becomes) in [
            ("charge_utp", "−10", "-10", "−10.0 °C"),
            ("cell_ovp", "3,65 В", "3.65", "3.650 В"),
            ("cell_ovp", "3.65V", "3.65", "3.650 В"),
        ] {
            let (e, plain) = (edit(key, text), edit(key, as_plain));
            let (v, want) = (check(&e).value.unwrap(), check(&plain).value.unwrap());
            assert_eq!(e.request(v.as_ref()), plain.request(want.as_ref()), "{text}");
            assert_eq!(shown(Lang::Uk, e.field().unwrap(), &v.unwrap()), becomes, "{text}");
        }
        let (mut e, code) = written("0,011 В");
        e.on_write(&WriteState::Answered { code, status: Accepted, certain: true });
        e.on_frame(&settings_with(DELTA, 11));
        assert_eq!(e.stage, Stage::Done { read_back: Value::Num(0.011), matches: true });
        assert!(check(&edit("cell_ovp", "3650 мВ")).value.is_err(), "never converted");
    }

    /// A command's value may carry the unit its label names, as either language writes it, and
    /// goes as the bare number would; another unit is refused.
    #[test]
    fn a_command_takes_the_unit_of_its_label() {
        for (key, text, number) in [
            ("voltage_calibration", "53200 мВ", Some("53200")),
            ("voltage_calibration", "53200mV", Some("53200")),
            ("voltage_calibration", "53.2 V", None),
            ("voltage_calibration", "53 V", None),
            // Meant as thousands, and it would go as 53 with nothing to show it.
            ("voltage_calibration", "53,000 mV", None),
            ("voltage_calibration", "53.000 мВ", None),
            ("voltage_calibration", "53,000", None),
            ("voltage_calibration", "53 000 мВ", None),
            ("current_calibration", "5000 мА", Some("5000")),
            ("current_calibration", "5 A", None),
            ("current_calibration", "5 А", None),
            ("soc_calibration", "80 %", Some("80")),
            ("cycle_capacity_calibration", "280000 мА·год", Some("280000")),
            ("cycle_capacity_calibration", "280 Ah", None),
            ("clock", "1797760633 V", None),
        ] {
            let value = |text: &str| {
                let mut e = cmd(key);
                e.text = text.into();
                check(&e).value.map(|v| e.request(v.as_ref()).unwrap())
            };
            assert_eq!(value(text).ok(), number.map(|n| value(n).unwrap()), "{key} {text}");
        }
    }

    /// A command reads nothing back: its answer is its result, and the link dropping before
    /// it leaves the result unknown, never re-armed.
    #[test]
    fn command_answer_is_its_result() {
        let sent = |key| {
            let mut e = cmd(key);
            e.typed_name = NAME.into();
            assert!(can(&e));
            e.sent(0x6B, None);
            assert_eq!(e.stage, Stage::Sent { code: 0x6B, before: None });
            assert!(!can(&e) && !e.result(), "awaited: no Close");
            e
        };
        let answers = [
            (WriteState::Answered { code: 0x6B, status: Accepted, certain: true }, Accepted),
            (WriteState::Answered { code: 0x6B, status: OutOfRange, certain: false }, OutOfRange),
        ];
        for (w, status) in answers {
            let mut e = sent("emergency_on");
            e.on_write(&w);
            assert!(e.result(), "{w:?}");
            let stage = e.stage.clone();
            assert!(matches!(stage, Stage::Accepted { .. } | Stage::Unsure { .. }), "{status:?}");
            e.on_frame(INFO);
            e.on_frame(SETTINGS);
            assert_eq!(e.stage, stage, "no read-back");
        }
        let mut e = sent("emergency_on");
        e.on_write(&WriteState::Lost { code: 0x6B });
        assert_eq!(e.stage, Stage::Unknown);
        e.sent(0x6B, None);
        assert!(e.result() && !can(&e) && e.stage == Stage::Unknown, "never re-armed");
        // A field waits for its read-back: no Close before it.
        let (mut e, code) = written("0.011");
        e.on_write(&WriteState::Answered { code, status: Accepted, certain: true });
        assert!(!e.result());
        e.on_frame(SETTINGS);
        assert!(e.result());
    }

    /// A `{:?}` of an edit (a log line, an assert message) never prints a passcode: neither the
    /// new one typed nor the stored one sent or read back.
    #[test]
    fn debug_never_shows_a_passcode() {
        let mut e = edit("bt_passcode", "123456");
        e.sent(0x9C, Some(Value::Text("1111".into())));
        let sent = format!("{e:?}");
        e.on_write(&WriteState::Answered { code: 0x9C, status: Accepted, certain: true });
        e.on_frame(INFO);
        let done = format!("{e:?} {:?}", e.stage);
        assert!(matches!(e.stage, Stage::Done { .. }), "{done}");
        for s in [&sent, &done] {
            assert!(!s.contains("123456") && !s.contains("1111"), "{s}");
        }
        // Not a passcode: the text and the number as they are.
        assert!(format!("{:?}", edit("device_name", "pack 1")).contains("pack 1"));
        let (mut e, code) = written("0.011");
        e.on_write(&WriteState::Answered { code, status: Accepted, certain: true });
        e.on_frame(&settings_with(DELTA, 11));
        assert!(format!("{:?}", e.stage).contains("0.011"), "{:?}", e.stage);
    }

    /// Review Focus 2: another device becomes the current one while editing.
    #[test]
    fn device_switch_cancels_edit() {
        let mut e = edit(DELTA, "0.011");
        assert!(e.on_device_switch(0), "the same device");
        assert!(!e.on_device_switch(1), "another device: cancelled");
        let (mut e, _) = written("0.011");
        assert!(!e.on_device_switch(1), "sent or not");
    }
}
