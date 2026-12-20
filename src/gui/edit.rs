//! One edit of a field: the typed value, what the guards still need (the library's `guard`
//! rules), and what became of the write: the BMS's answer, then the value read back. No I/O:
//! the window feeds it the hub's write state and the frames that came after the answer.

use jkpulse::fields::{Field, Value, Warning};
use jkpulse::frame::AckStatus;
use jkpulse::guard::{Missing, guard_ok};
use jkpulse::hub::WriteState;

#[derive(Debug, Clone, PartialEq)]
pub enum Stage {
    /// Typing: Write goes once the value is one the field takes and the guards are met.
    Editing,
    /// Sent, waiting for the BMS's answer; `before` is the value read before it.
    Sent { code: u8, before: Value },
    /// The BMS accepted; waiting for the value read back.
    Accepted { code: u8 },
    /// The BMS answered `status`, but the answer may be an earlier request's (the session's
    /// `certain` false): the value read back decides.
    Unsure { code: u8, status: AckStatus },
    /// The value read back after the answer; `matches`: it is the value written. Final: a
    /// later frame (a change made elsewhere) does not change what this write read back.
    Done { read_back: Value, matches: bool },
    /// The BMS refused, and the answer is surely this write's: nothing is read back.
    Refused(AckStatus),
    /// No answer in 3 s: the session reads the value back.
    NoAnswer,
    /// The link dropped first: what the BMS did is unknown until the value is read back.
    Unknown,
}

/// The edit of one field of one device. Once sent it is never sent again: Write is for the
/// `Editing` stage only, and a new edit starts at `Editing`.
#[derive(Debug, Clone)]
pub struct Edit {
    pub device: usize,
    pub key: &'static str,
    pub text: String,
    /// "I understand" ticked; it counts only for the warnings it was given under (`understand`).
    pub understood: bool,
    pub typed_name: String,
    pub stage: Stage,
    /// The hub's answer this edit took (the `Done` row words it too).
    pub answer: Option<WriteState>,
    f: &'static Field,
    /// The warnings shown when the tick was given.
    ticked: Vec<Warning>,
}

/// What is typed, judged: the value, its warnings, what the guards need and still miss.
pub struct Check {
    pub value: Result<Value, String>,
    pub warnings: Vec<Warning>,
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
        Edit {
            device,
            key: f.key,
            text: if f.secret { String::new() } else { plain(f, current) },
            understood: false,
            typed_name: String::new(),
            stage: Stage::Editing,
            answer: None,
            f,
            ticked: Vec::new(),
        }
    }

    pub fn field(&self) -> &'static Field {
        self.f
    }

    /// The typed value judged against the frames last read and the device's advertised name.
    /// The needs are the library's guard rules (`guard_ok`), asked once with the name given
    /// (does it want the tick?) and once with the tick given (does it want the name?).
    pub fn check(&self, settings: &[u8; 300], info: &[u8; 300], device_name: &str) -> Check {
        let f = self.f;
        // A value the request cannot carry is no value: never rounded, never cut to fit.
        let value = f.parse(&self.text).and_then(|v| f.request(&v).map(|_| v));
        let warnings = value.as_ref().map_or_else(|_| vec![], |v| f.warnings(v, settings, info));
        let guard = |confirm: Option<&str>, service: Option<&str>| {
            guard_ok(f, &warnings, confirm, service, device_name).err()
        };
        let need_understood =
            matches!(guard(None, Some(device_name)), Some(Missing::Confirm { .. }));
        let need_name = matches!(guard(Some(f.key), None), Some(Missing::Name | Missing::NoName));
        // A tick given under other warnings (the frames changed since) is no tick.
        let understood = self.understood && self.ticked == warnings;
        let missing = guard(understood.then_some(f.key), Some(&self.typed_name));
        let can_write = self.stage == Stage::Editing && value.is_ok() && missing.is_none();
        Check { value, warnings, need_understood, understood, need_name, can_write, missing }
    }

    /// Ticks (or unticks) "I understand" for `warnings`, the ones shown now.
    pub fn understand(&mut self, on: bool, warnings: &[Warning]) {
        self.understood = on;
        self.ticked = warnings.to_vec();
    }

    /// `Hub::send` took the write (code `code`); `before` is the value read before it.
    pub fn sent(&mut self, code: u8, before: Value) {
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
    /// holds the value read back.
    pub fn on_frame(&mut self, f: &[u8; 300]) {
        let waits = matches!(
            self.stage,
            Stage::Accepted { .. } | Stage::Unsure { .. } | Stage::NoAnswer | Stage::Unknown
        );
        if !waits || f[4] != self.f.block as u8 {
            return;
        }
        let read_back = self.f.read(f);
        // The input is locked once sent: what it holds is what was written.
        let matches = self.f.parse(&self.text).is_ok_and(|v| v == read_back);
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
    use jkpulse::fields::{Block, byte, field};
    use AckStatus::{Accepted, OutOfRange};

    const INFO: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-info.bin");
    const SETTINGS: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-settings.bin");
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

    fn check(e: &Edit) -> Check {
        e.check(SETTINGS, INFO, NAME)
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
        e.sent(code, Value::Num(0.010));
        assert_eq!(e.stage, Stage::Sent { code, before: Value::Num(0.010) });
        assert!(!can(&e), "sent: the Write button is gone");
        (e, code)
    }

    #[test]
    fn starts_with_the_current_value() {
        assert_eq!(Edit::new(0, field(DELTA).unwrap(), &Value::Num(0.01)).text, "0.010");
        assert_eq!(check(&edit("cell_rcv", "3.450")).value, Ok(Value::Num(3.45)));
        let pass = field("bt_passcode").unwrap();
        assert_eq!(Edit::new(0, pass, &pass.read(INFO)).text, "", "a passcode is never shown");
    }

    #[test]
    fn careful_needs_understood() {
        let mut e = edit("cell_count", "17");
        let c = check(&e);
        assert_eq!(c.value, Ok(Value::Num(17.0)));
        assert_eq!((c.need_understood, c.need_name, c.can_write), (true, false, false));
        e.understand(true, &c.warnings);
        assert!(can(&e));
    }

    #[test]
    fn warning_needs_understood() {
        // 3.7 V is above OVP (3.6 V): the chain's RCV < OVP.
        let mut e = edit("cell_rcv", "3.7");
        let c = check(&e);
        let rule = Warning::Chain { rule: "RCV < OVP", other: 3.6, unit: "V" };
        assert!(c.warnings.contains(&rule), "{:?}", c.warnings);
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
        let c = e.check(SETTINGS, INFO, "");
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
        // Nothing is read back after a sure refusal.
        e.on_frame(&settings_with(DELTA, 11));
        assert_eq!(e.stage, Stage::Refused(OutOfRange));
        assert!(!can(&e));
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
        e.sent(code, Value::Num(0.010));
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
        let lower = settings_with("cell_ovp", 3400);
        let c = e.check(&lower, INFO, NAME);
        assert!(!c.warnings.is_empty() && !c.understood && !c.can_write);
        e.understand(true, &c.warnings);
        assert!(e.check(&lower, INFO, NAME).can_write);
        assert!(!can(&e), "back to the first frames: other warnings again");
        // Set straight, without its warnings, the tick counts only where there are none.
        let mut far = edit(DELTA, "1.5");
        far.understood = true;
        assert!(!can(&far));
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
