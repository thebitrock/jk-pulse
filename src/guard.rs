//! What a write must pass before it is sent (spec 6), and the choice of one device by name:
//! the rules the CLI and the window share.

use crate::bt::Found;
use crate::fields::{Field, Guard, Warning};

/// What a write still needs before it is sent; the CLI and the window each word it their way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The field is read only.
    ReadOnly,
    /// A Careful field (`careful`), or a write with a warning: the user confirms this field.
    Confirm { careful: bool },
    /// A Service action: the device's advertised name, typed by the user.
    Name,
    /// A Service action on a device that advertises no name: it cannot be confirmed.
    NoName,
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
}
