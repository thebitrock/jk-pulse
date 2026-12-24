//! What a write or a command must pass before it is sent (spec 6), and the choice of one device
//! by name: the rules the CLI and the window share.

use crate::bt::Found;
use crate::fields::{Block, Command, FIELDS, Field, Guard, Warning};
use crate::frame::Request;
use crate::proto::{Protocol, Unknown};

/// Why nothing, or not this, is ever written to a device, whatever the user confirms
/// (`writable`). A value, not a text, as `fields::Warning`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// Its protocol is not told yet.
    NotTold,
    /// It speaks an older protocol: a code of the table may be another setting there.
    Older,
    /// Its protocol is not known.
    Unknown(Unknown),
    /// It does not send the field the request writes: what its code does there is not known.
    NotReported,
}

impl Closed {
    /// The reason in words: Ukrainian when `uk`, else English.
    pub fn text(&self, uk: bool) -> String {
        match (*self, uk) {
            (Closed::NotTold, false) => {
                "The protocol of this BMS is not known yet; try again in a moment.".into()
            }
            (Closed::NotTold, true) => {
                "Протокол цієї BMS ще не визначено; спробуйте ще раз за кілька секунд.".into()
            }
            (Closed::Older, false) => {
                "This BMS speaks an older protocol; JK Pulse only reads it so far.".into()
            }
            (Closed::Older, true) => {
                "Ця BMS працює за старим протоколом; поки що JK Pulse лише читає її дані.".into()
            }
            (Closed::Unknown(why), false) => format!(
                "JK Pulse does not know the protocol of this BMS, so it writes nothing to it. {}.",
                why.text(false)
            ),
            (Closed::Unknown(why), true) => format!(
                "JK Pulse не знає протоколу цієї BMS, тому нічого в неї не записує. {}.",
                why.text(true)
            ),
            (Closed::NotReported, false) => {
                "This BMS does not send this setting, so JK Pulse does not change it.".into()
            }
            (Closed::NotReported, true) => {
                "Ця BMS не надсилає цього налаштування, тому JK Pulse його не змінює.".into()
            }
        }
    }
}

/// The lock, before every other rule and with no way round it: the two reads (0x96, 0x97) go to
/// any device, everything else only to one known to speak JK02_32S (`protocol`: what its frames
/// told, `None` before they did).
pub fn speaks_ours(
    r: &Request,
    protocol: Option<Result<Protocol, Unknown>>,
) -> Result<(), Closed> {
    match protocol {
        _ if matches!(r.code(), 0x96 | 0x97) => Ok(()),
        Some(Ok(Protocol::Jk02_32s { .. })) => Ok(()),
        Some(Ok(Protocol::Jk02_24s | Protocol::Jk04)) => Err(Closed::Older),
        Some(Err(why)) => Err(Closed::Unknown(why)),
        None => Err(Closed::NotTold),
    }
}

/// `speaks_ours`, and a field is written only if the device sends it, judged with its newest
/// `settings` and `info` frames (none: it does not).
pub fn writable(
    r: &Request,
    protocol: Option<Result<Protocol, Unknown>>,
    settings: Option<&[u8; 300]>,
    info: Option<&[u8; 300]>,
) -> Result<(), Closed> {
    speaks_ours(r, protocol)?;
    let sent = |f: &Field| {
        let frame = if f.block == Block::Info { info } else { settings };
        matches!((protocol, frame), (Some(Ok(p)), Some(x)) if p.reports(f, x))
    };
    // Every field the code writes (0x23 is all the wires); a command and a read write none.
    let mut fields = FIELDS.iter().filter(|f| f.write.as_ref().is_some_and(|w| w.code == r.code()));
    if fields.all(sent) { Ok(()) } else { Err(Closed::NotReported) }
}

/// What a write or a command still needs before it is sent; the CLI and the window each word it
/// their way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The field is read only.
    ReadOnly,
    /// A Careful field (`careful`), or a write or a command with a warning: the user confirms
    /// this key.
    Confirm { careful: bool },
    /// A Service action: the device's advertised name, typed by the user.
    Name,
    /// A Service action on a device that advertises no name: it cannot be confirmed.
    NoName,
    /// The emergency start cannot go this way now (`toggle_ok`).
    Toggle(Toggle),
}

/// Why an emergency start command cannot go now. 0x6B may toggle: a second command may cancel
/// a running start, so On goes only while the time left is 0 and Off only while it is above 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    /// No time left from fresh telemetry: which way 0x6B would go is unknown.
    Unknown,
    /// It runs: On may cancel it.
    Running,
    /// It does not run: Off may start it.
    Stopped,
}

/// The emergency start's direction: `emergency_on` only while `left` (its time left in seconds,
/// from fresh telemetry; `None`: none) is 0, `emergency_off` only while it is above 0. Any other
/// command goes.
pub fn toggle_ok(key: &str, left: Option<f64>) -> Result<(), Toggle> {
    let on = match key {
        "emergency_on" => true,
        "emergency_off" => false,
        _ => return Ok(()),
    };
    match left {
        None => Err(Toggle::Unknown),
        Some(s) if on && s > 0.0 => Err(Toggle::Running),
        Some(s) if !on && s <= 0.0 => Err(Toggle::Stopped),
        Some(_) => Ok(()),
    }
}

/// Whether command `c` may go: the emergency start's direction (`toggle_ok` with `left`) first;
/// then any of its `warnings` (`Command::warnings`: a code this BMS does not list, a value that
/// cannot be right) needs `confirm` to be the command's key; then, a Service action as every
/// command is, `service` must be `name`, the device's advertised name.
pub fn command_ok(
    c: &Command,
    warnings: &[Warning],
    left: Option<f64>,
    confirm: Option<&str>,
    service: Option<&str>,
    name: &str,
) -> Result<(), Missing> {
    toggle_ok(c.key, left).map_err(Missing::Toggle)?;
    if !warnings.is_empty() && confirm != Some(c.key) {
        return Err(Missing::Confirm { careful: false });
    }
    service_ok(service, name)
}

/// Whether writing `f` may go: a Careful field, or any write with a warning, needs `confirm`
/// to be its key; a Service field needs `service` to be `name`, the device's advertised name.
pub fn guard_ok(
    f: &Field,
    warnings: &[Warning],
    confirm: Option<&str>,
    service: Option<&str>,
    name: &str,
) -> Result<(), Missing> {
    let w = f.write.as_ref().ok_or(Missing::ReadOnly)?;
    let careful = matches!(w.guard, Guard::Careful { .. });
    if (careful || !warnings.is_empty()) && confirm != Some(f.key) {
        return Err(Missing::Confirm { careful });
    }
    if let Guard::Service { .. } = w.guard {
        service_ok(service, name)?;
    }
    Ok(())
}

/// A Service action needs `service` to be `name`, the device's advertised name.
pub fn service_ok(service: Option<&str>, name: &str) -> Result<(), Missing> {
    if name.is_empty() {
        return Err(Missing::NoName);
    }
    if service != Some(name) {
        return Err(Missing::Name);
    }
    Ok(())
}

/// Whether `f` is the device `name` names: its advertised name, or its id in any case.
pub fn named(f: &Found, name: &str) -> bool {
    f.name == name || f.id.eq_ignore_ascii_case(name)
}

/// The device whose advertised name or id is exactly `name`. None or several: refused, with
/// every device seen listed (never a guess between two batteries).
pub fn pick<'a>(found: &'a [Found], name: &str) -> Result<&'a Found, String> {
    // An unset shell variable must not pick a device whose name the scan missed.
    if name.is_empty() {
        return Err("NAME is empty".into());
    }
    let hits: Vec<&Found> = found.iter().filter(|f| named(f, name)).collect();
    match hits.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!("no device named {name:?}; seen:\n{}", list(found))),
        _ => Err(format!(
            "{} devices match {name:?}: give the id instead; seen:\n{}",
            hits.len(),
            list(found)
        )),
    }
}

/// The devices seen, one per line: name, RSSI, id.
pub fn list(found: &[Found]) -> String {
    if found.is_empty() {
        return "  (none)".into();
    }
    let line = |f: &Found| {
        let name = if f.name.is_empty() { "(no name)" } else { &f.name };
        let rssi = f.rssi.map_or("?".into(), |r| r.to_string());
        format!("  {name:<20} {rssi:>4} dBm  {}", f.id)
    };
    found.iter().map(line).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::field;

    fn dev(name: &str, id: &str) -> Found {
        Found { name: name.into(), id: id.into(), rssi: Some(-70), random: false }
    }

    #[test]
    fn pick_refuses_ambiguous_name() {
        let seen = [dev("JK-01", "id-1"), dev("JK-01", "id-2"), dev("JK-02", "id-3")];
        // Two devices with that name: refused, and every device seen is listed.
        let e = pick(&seen, "JK-01").unwrap_err();
        assert!(["id-1", "id-2", "id-3"].iter().all(|id| e.contains(id)), "{e}");
        // A prefix is no name.
        let e = pick(&seen, "JK").unwrap_err();
        assert!(["id-1", "id-2", "id-3"].iter().all(|id| e.contains(id)), "{e}");
        // An exact name, or an id.
        assert_eq!(pick(&seen, "JK-02"), Ok(&seen[2]));
        assert_eq!(pick(&seen, "id-2"), Ok(&seen[1]));
        assert!(pick(&[], "JK-01").is_err());
        // An empty NAME (an unset shell variable) never picks a device that has no name.
        assert!(pick(&[dev("", "id-4")], "").is_err());
    }

    #[test]
    fn confirm_rules() {
        let f = |k| field(k).unwrap();
        let none: &[Warning] = &[];
        let confirm = |careful| Err(Missing::Confirm { careful });
        // Careful: only a confirmation of that key will do.
        assert_eq!(guard_ok(f("cell_count"), none, None, None, "JK-01"), confirm(true));
        let other = Some("cell_ovp");
        assert_eq!(guard_ok(f("cell_count"), none, other, None, "JK-01"), confirm(true));
        assert_eq!(guard_ok(f("cell_count"), none, Some("cell_count"), None, "JK-01"), Ok(()));
        // Normal: free without a warning, confirmed with one.
        let k = "balance_trigger_delta";
        assert_eq!(guard_ok(f(k), none, None, None, "JK-01"), Ok(()));
        let warn = [Warning::OutOfRange { lo: 0.003, hi: 0.998, unit: "V" }];
        assert_eq!(guard_ok(f(k), &warn, None, None, "JK-01"), confirm(false));
        assert_eq!(guard_ok(f(k), &warn, Some(k), None, "JK-01"), Ok(()));
        // Service: the advertised name typed; a confirmation is no substitute.
        let k = "emergency_duration";
        assert_eq!(guard_ok(f(k), none, None, None, "JK-01"), Err(Missing::Name));
        assert_eq!(guard_ok(f(k), none, Some(k), None, "JK-01"), Err(Missing::Name));
        assert_eq!(guard_ok(f(k), none, None, Some("JK-02"), "JK-01"), Err(Missing::Name));
        assert_eq!(guard_ok(f(k), none, None, Some("JK-01"), "JK-01"), Ok(()));
        // A Service field with a warning needs both; a device with no name cannot be confirmed.
        assert_eq!(guard_ok(f(k), &warn, None, Some("JK-01"), "JK-01"), confirm(false));
        assert_eq!(guard_ok(f(k), &warn, Some(k), Some("JK-01"), "JK-01"), Ok(()));
        assert_eq!(guard_ok(f(k), none, None, Some(""), ""), Err(Missing::NoName));
        // A command: the same name rule.
        assert_eq!(service_ok(Some("JK-01"), "JK-01"), Ok(()));
        assert_eq!(service_ok(None, "JK-01"), Err(Missing::Name));
        // Read only.
        assert_eq!(guard_ok(f("serial"), none, None, None, "JK-01"), Err(Missing::ReadOnly));
    }

    /// The window's and the CLI's one rule for a command: 0x6B's direction by the time left,
    /// the confirmation of any warning, a code this BMS does not list included, the name.
    #[test]
    fn command_rules() {
        let info = crate::frame::Frame::from(frame("v19.30-info"));
        let ok = |k, left, confirm, service| {
            let c = crate::fields::command(k).unwrap();
            command_ok(c, &c.warnings(None, &info, None), left, confirm, service, "JK-01")
        };
        let name = Some("JK-01");
        // 0x6B (listed on V19.30) may toggle: On only while it does not run, Off only while it
        // does, neither without a time left.
        assert_eq!(ok("emergency_on", Some(0.0), None, name), Ok(()));
        assert_eq!(ok("emergency_off", Some(754.0), None, name), Ok(()));
        let toggle = |t| Err(Missing::Toggle(t));
        assert_eq!(ok("emergency_on", Some(754.0), None, name), toggle(Toggle::Running));
        assert_eq!(ok("emergency_off", Some(0.0), None, name), toggle(Toggle::Stopped));
        for k in ["emergency_on", "emergency_off"] {
            assert_eq!(ok(k, None, None, name), toggle(Toggle::Unknown), "{k}");
            // The direction first: no flag makes a wrong one go.
            assert_eq!(ok(k, None, Some(k), name), toggle(Toggle::Unknown), "{k}");
        }
        // 0x66 is not listed: its key confirmed, then the name; the time left plays no part.
        let unlisted = Err(Missing::Confirm { careful: false });
        assert_eq!(ok("restart", None, None, name), unlisted);
        assert_eq!(ok("restart", Some(5.0), Some("cell_ovp"), name), unlisted);
        assert_eq!(ok("restart", None, Some("restart"), name), Ok(()));
        assert_eq!(ok("restart", None, Some("restart"), None), Err(Missing::Name));
        assert_eq!(ok("restart", None, Some("restart"), Some("JK-02")), Err(Missing::Name));
        let c = crate::fields::command("restart").unwrap();
        let nameless = command_ok(c, &[], None, Some("restart"), Some(""), "");
        assert_eq!(nameless, Err(Missing::NoName));
        // A value with a warning, of a command this BMS lists: the same.
        let calibrate = |ma: f64, confirm, service| {
            let c = crate::fields::command("current_calibration").unwrap();
            let warnings = c.warnings(Some(&crate::fields::Value::Num(ma)), &info, None);
            command_ok(c, &warnings, None, confirm, service, "JK-01")
        };
        let key = Some("current_calibration");
        for ma in [5.0, 4e9] {
            assert_eq!(calibrate(ma, None, name), unlisted, "{ma}");
            assert_eq!(calibrate(ma, Some("restart"), name), unlisted, "{ma}");
            assert_eq!(calibrate(ma, key, None), Err(Missing::Name), "{ma}");
            assert_eq!(calibrate(ma, key, name), Ok(()), "{ma}");
        }
        assert_eq!(calibrate(5000.0, None, name), Ok(()));
        // The direction rule alone: any other command goes.
        assert_eq!(toggle_ok("restart", None), Ok(()));
        assert_eq!(toggle_ok("emergency_on", Some(0.4)), Err(Toggle::Running));
    }

    fn frame(name: &str) -> [u8; 300] {
        crate::proto::tests::vector(name)
    }

    /// A request for each write of the table (its value is not looked at) and each command.
    fn requests() -> Vec<(&'static str, Request)> {
        let writes = FIELDS.iter().filter_map(|f| f.write.as_ref().map(|w| (f.key, w.code)));
        let commands = crate::fields::COMMANDS.iter().map(|c| (c.key, c.code));
        let build = |code| crate::frame::build(code, 4, &[0; 4]).unwrap();
        writes.chain(commands).map(|(key, code)| (key, build(code))).collect()
    }

    /// No write of the table and no command goes to a device not known to speak JK02_32S, with
    /// its frames at hand or without; the two reads always do.
    #[test]
    fn nothing_is_writable_but_on_jk02_32s() {
        let (settings, info) = (frame("v19.30-settings"), frame("v19.30-info"));
        let why = Unknown::Firmware;
        for (protocol, closed) in [
            (None, Closed::NotTold),
            (Some(Ok(Protocol::Jk02_24s)), Closed::Older),
            (Some(Ok(Protocol::Jk04)), Closed::Older),
            (Some(Err(why)), Closed::Unknown(why)),
        ] {
            for (key, r) in requests() {
                let got = writable(&r, protocol, Some(&settings), Some(&info));
                assert_eq!(got, Err(closed), "{key}");
                assert_eq!(writable(&r, protocol, None, None), Err(closed), "{key}");
            }
            for r in [crate::frame::read_info(), crate::frame::read_settings()] {
                assert_eq!(writable(&r, protocol, None, None), Ok(()));
            }
        }
    }

    /// On JK02_32S what is written must be sent: all of it on V19.30, less on 11.17. Without the
    /// frame of its block a field is not known to be sent.
    #[test]
    fn only_a_reported_field_is_writable() {
        let refused = |firmware, settings: Option<&[u8; 300]>, info: Option<&[u8; 300]>| {
            let p = Some(Ok(Protocol::Jk02_32s { firmware }));
            let closed = |r: &Request| writable(r, p, settings, info) == Err(Closed::NotReported);
            let keys = requests().into_iter().filter(|(_, r)| closed(r)).map(|(k, _)| k);
            keys.collect::<std::collections::BTreeSet<_>>()
        };
        let (settings, info) = (frame("v19.30-settings"), frame("v19.30-info"));
        assert!(refused(19, Some(&settings), Some(&info)).is_empty());
        let old = refused(11, Some(&frame("v11.17-settings")), Some(&frame("v11.17-info")));
        assert!(old.contains("smart_sleep_voltage") && old.contains("cell_rcv"), "{old:?}");
        assert!(!old.contains("balance_trigger_delta") && !old.contains("restart"), "{old:?}");
        // No frames: every field, no command.
        let none = refused(19, None, None);
        assert!(FIELDS.iter().filter(|f| f.write.is_some()).all(|f| none.contains(f.key)));
        assert!(crate::fields::COMMANDS.iter().all(|c| !none.contains(c.key)), "{none:?}");
    }
}
