//! The Service page: the emergency start (on and off side by side, the time left from the
//! telemetry), then every other Service command of the table. Each is marked "not verified"
//! until tried on a device and "not listed by this BMS" when its command map lacks the code (a
//! warning, never a refusal); each is confirmed by typing the device's name, and its answer is
//! shown in words. A command goes through the window's one edit (`settings::apply`, `write`):
//! one write or command at a time, its result seen before the next. 0x6B may toggle (a second
//! command cancels it): On and Off go only as the fresh time left says.

use super::edit::{Edit, Stage};
use super::help;
use super::i18n::Lang;
use super::settings::{self, Act, boxed, busy, button, confirm, lock_text, locked, said, small};
use super::theme::{self, GAP, Pal, bold, card, note, pill, separator, value};
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, vec2};
use jkpulse::fields::{COMMANDS, Command, Enc, Value, field, listed};
use jkpulse::hub::{Hub, LinkState};
use std::time::Duration;

/// The emergency start's two commands, side by side.
const EMERGENCY: [&str; 2] = ["emergency_on", "emergency_off"];
/// Telemetry older than this is not fresh: the emergency buttons do not go by it.
const FRESH: Duration = Duration::from_secs(5);

fn command_of(key: &str) -> &'static Command {
    jkpulse::fields::command(key).unwrap_or_else(|| panic!("no command {key}"))
}

/// What a command's row offers for its value (a command with an encoding).
pub(super) enum Input {
    /// The input, and beside it the present reading it replaces (a calibration's).
    Typed(Option<String>),
    /// Nothing to type: the value is this PC's time when sent (the Device page's Sync).
    Now,
}

/// Why the emergency command `key` cannot be started now; `None`: it can (and for any other
/// command). 0x6B may toggle (a second command cancels it), so On only while the time left
/// (`left`, from fresh telemetry) is 0, Off only while it is above 0, neither while unknown.
fn emergency_off(l: Lang, key: &str, left: Option<f64>) -> Option<&'static str> {
    let running = match (EMERGENCY.contains(&key), left) {
        (false, _) => return None,
        (true, None) => {
            let en = "No fresh readings: the time left is unknown";
            return Some(l.t(en, "Немає свіжих даних: залишок невідомий"));
        }
        (true, Some(s)) => s > 0.0,
    };
    match (key == EMERGENCY[0], running) {
        (true, true) => Some(l.t(
            "It is running already: a second 0x6B may cancel it",
            "Аварійний пуск уже діє: друга команда 0x6B може його скасувати",
        )),
        (false, false) => Some(l.t(
            "It is not running: 0x6B may start it",
            "Аварійний пуск не діє: команда 0x6B може його увімкнути",
        )),
        _ => None,
    }
}

/// The present reading a calibration replaces, in the unit its value is typed in ("—" with no
/// telemetry); `None` for any other command.
fn reading(l: Lang, key: &str, t: Option<&[u8; 300]>) -> Option<String> {
    let (src, k, unit) = match key {
        "voltage_calibration" => ("pack_voltage", 1000.0, l.unit("mV")),
        "current_calibration" => ("pack_current", 1000.0, l.unit("mA")),
        "soc_calibration" => ("soc", 1.0, "%"),
        "soh_calibration" => ("soh", 1.0, "%"),
        "cycle_capacity_calibration" => ("total_cycle_capacity", 1000.0, l.t("mAh", "мА·год")),
        _ => return None,
    };
    let Some(n) = t.and_then(|t| num(src, t)) else { return Some("—".into()) };
    Some(format!("{:.0} {unit}", n * k).replace('-', "\u{2212}"))
}

/// The page for device `i`; `edit` is the window's one edit.
pub fn show(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    hub: &mut Hub,
    i: usize,
    edit: &mut Option<Edit>,
) {
    let d = &hub.devices[i];
    let (Some(s), Some(info)) = (d.settings.as_deref(), d.info.as_deref()) else {
        return note(ui, p, l.t("Waiting for the first readings…", "Чекаю на перші дані…"), 14.5);
    };
    let frames = (s, info, d.found.name.as_str());
    let busy = busy(l, d);
    let t = d.telemetry.as_deref();
    let left = t.and_then(|t| num("emergency_time_left", t));
    let fresh = d.state == LinkState::Ready && d.telemetry_at.is_some_and(|a| a.elapsed() < FRESH);
    // Why each emergency button cannot go now (0x6B may toggle).
    let gate = |key| emergency_off(l, key, left.filter(|_| fresh));
    let lock = locked(edit, i).map(|e| lock_text(l, e));
    let mut act = None;
    card(ui, p, |ui| {
        // Both commands are code 0x6B: its marks by the title (a pill cannot wrap in a row).
        ui.horizontal(|ui| {
            let t = RichText::new(l.t("Emergency start", "Аварійний пуск")).size(16.0);
            ui.label(t.family(bold()).color(p.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                marks(ui, p, l, command_of(EMERGENCY[0]), info);
            });
        });
        ui.add_space(6.0);
        let why = l.t(
            "The discharge MOSFET turns on even while a protection is active, for the time set \
             on the Settings page (Alarm and Emergency).",
            "Розрядний ключ відкривається навіть під час захисту, на час, заданий на сторінці \
             «Налаштування» (Тривоги, аварійний пуск).",
        );
        note(ui, p, why, 13.0);
        ui.add_space(4.0);
        let left_key = "emergency_time_left";
        help::row(ui, p, l, l.t("Time left", "Залишилось"), left_key, false, |ui| {
            value(ui, p, left.map_or_else(|| "—".into(), |s| time_left(l, s)));
        });
        let set = num("emergency_duration", info);
        help::row(ui, p, l, l.t("Duration", "Тривалість"), "emergency_duration", true, |ui| {
            value(ui, p, set.map_or_else(|| "—".into(), |m| format!("{m} {}", l.unit("min"))));
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for key in EMERGENCY {
                let c = command_of(key);
                if small(ui, p, l.t(c.label.0, c.label.1), lock.as_deref().or(gate(key))) {
                    act = Some(Act::Start(Edit::new_command(i, c)));
                }
                help::button(ui, p, l, key);
                ui.add_space(6.0);
            }
        });
        for key in EMERGENCY {
            if let Some(e) = edit.as_mut().filter(|e| e.key == key && e.device == i) {
                ui.add_space(6.0);
                // Run is off as the button is, should the time left change meanwhile.
                let busy = busy.or(gate(key));
                command(ui, p, l, e, frames, busy, Input::Typed(None), &mut act);
            }
        }
    });
    ui.add_space(GAP);
    card(ui, p, |ui| {
        title(ui, p, l.t("Commands", "Команди"));
        let rows: Vec<&'static Command> =
            COMMANDS.iter().filter(|c| !EMERGENCY.contains(&c.key)).collect();
        for (n, &c) in rows.iter().enumerate() {
            match edit.as_mut().filter(|e| e.key == c.key && e.device == i) {
                Some(e) => {
                    let input = Input::Typed(reading(l, c.key, t));
                    command(ui, p, l, e, frames, busy, input, &mut act);
                    ui.add_space(6.0);
                }
                None => {
                    if command_row(ui, p, l, c, info, lock.as_deref(), n + 1 == rows.len()) {
                        act = Some(Act::Start(Edit::new_command(i, c)));
                    }
                }
            }
        }
    });
    settings::apply(hub, i, edit, act);
}

/// A card's title.
fn title(ui: &mut egui::Ui, p: Pal, text: &str) {
    ui.label(RichText::new(text).size(16.0).family(bold()).color(p.text));
    ui.add_space(6.0);
}

/// The emergency time left: "not running" at 0.
fn time_left(l: Lang, s: f64) -> String {
    match s as u64 {
        0 => l.t("not running", "не діє").into(),
        s if s < 60 => format!("{s} {}", l.unit("s")),
        s => l.dur(Duration::from_secs(s)),
    }
}

/// A command's marks, as pills (added right to left): not tried on a device; not in this BMS's
/// command map.
fn marks(ui: &mut egui::Ui, p: Pal, l: Lang, c: &Command, info: &[u8; 300]) {
    if !listed(info, c.code) {
        pill(ui, l.t("not listed by this BMS", "немає у списку цієї BMS"), p.warn, p.warn_bg);
    }
    if !c.verified {
        pill(ui, l.t("not verified", "не перевірено"), p.muted, p.grey_bg);
    }
}

/// A command's row (`theme::row`'s look): "Run…" and the marks at the right first, the label in
/// what is left, wrapped on a narrow page rather than under them; true when Run… was clicked.
fn command_row(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    c: &Command,
    info: &[u8; 300],
    lock: Option<&str>,
    last: bool,
) -> bool {
    let mut run = false;
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            run = small(ui, p, l.t("Run…", "Виконати…"), lock);
            marks(ui, p, l, c, info);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                // The «i» right after the label, its room kept: a label wrapped on a narrow
                // page never pushes it onto the marks.
                let room = ui.available_width() - help::SIZE - ui.spacing().item_spacing.x;
                let t = RichText::new(l.t(c.label.0, c.label.1)).size(14.5).color(p.muted);
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Label::new(t).wrap());
                });
                help::button(ui, p, l, c.key);
            });
        });
    });
    if !last {
        separator(ui, p);
    }
    run
}

/// What a refused value of `c` should look like.
fn hint(l: Lang, c: &Command) -> &'static str {
    match c.enc {
        _ if c.key == "clock" => l.t(
            "unix time in seconds (2020 or later); empty for now",
            "час Unix у секундах (не раніше 2020 року); порожньо — зараз",
        ),
        Some(Enc::Byte) => l.t("a whole number from 0 to 255", "ціле число від 0 до 255"),
        _ => l.t("a whole number from 0 to 4294967295", "ціле число від 0 до 4294967295"),
    }
}

/// The row of a command being confirmed (here and the Device page's Sync), in the page's
/// background colour: its value (`input`), marks, the warning, the name to type, Cancel / Run;
/// after Run, the BMS's answer in words.
#[allow(clippy::too_many_arguments)]
pub(super) fn command(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    e: &mut Edit,
    (s, info, name): (&[u8; 300], &[u8; 300], &str),
    busy: Option<&str>,
    input: Input,
    act: &mut Option<Act>,
) {
    let Some(cmd) = e.command() else { return };
    let reading = match input {
        Input::Typed(r) => Some(r),
        // Nothing typed is sent: an empty clock value is this PC's time, taken when sent.
        Input::Now if e.stage == Stage::Editing => {
            e.text.clear();
            None
        }
        Input::Now => None,
    };
    let c = e.check(s, info, name);
    let clock = cmd.key == "clock";
    let panel = Frame::new().fill(p.bg).corner_radius(theme::R_BUTTON);
    panel.inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let label = RichText::new(l.t(cmd.label.0, cmd.label.1)).size(14.5).family(bold());
            ui.label(label.color(p.text));
            // The emergency start's «i» is by its buttons, drawn above this row.
            if !EMERGENCY.contains(&cmd.key) {
                help::button(ui, p, l, cmd.key);
            }
            if cmd.enc.is_none() {
                return;
            }
            // What is sent: after Write, and with nothing to type.
            if e.stage != Stage::Editing || reading.is_none() {
                let now = l.t("this PC's time", "час цього ПК");
                let v = if clock && e.text.trim().is_empty() { now } else { e.text.trim() };
                ui.label(RichText::new(format!("→ {v}")).size(14.5).color(p.muted));
                return;
            }
            let Some(reading) = &reading else { return };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let w = f32::min(if clock { 130.0 } else { 110.0 }, ui.available_width());
                let mut input = egui::TextEdit::singleline(&mut e.text);
                if clock {
                    input = input.hint_text(l.t("now", "зараз"));
                }
                if ui.add_sized(vec2(w.max(60.0), 30.0), input).changed() {
                    e.understand(false, &[]);
                }
                // The reading the typed value replaces.
                if let Some(r) = reading {
                    let now = format!("{} {r}", l.t("now:", "зараз:"));
                    ui.label(RichText::new(now).size(14.0).color(p.muted));
                }
            });
        });
        if e.stage != Stage::Editing {
            return outcome(ui, p, l, e, act);
        }
        let dot = "   ·   ";
        let code = l.t("Service command, code", "Службова команда, код");
        let mut line = format!("{code} 0x{:02X}", cmd.code);
        if !cmd.verified {
            line += &format!("{dot}{}", l.t("not verified", "не перевірено"));
        }
        if clock {
            let when = match reading {
                Some(_) => l.t(
                    "empty: this PC's time when sent",
                    "порожньо: час цього ПК у мить надсилання",
                ),
                None => l.t("this PC's time when sent", "час цього ПК у мить надсилання"),
            };
            line += &format!("{dot}{when}");
        }
        note(ui, p, line, 13.5);
        if c.value.is_err() {
            let what = l.t("Not a value this command takes", "Таке значення не надіслати");
            let t = RichText::new(format!("{what}: {}", hint(l, cmd)));
            ui.label(t.size(13.5).color(p.danger));
        }
        for x in &c.warnings {
            boxed(ui, format!("⚠ {}", x.text(l == Lang::Uk)), p.warn, p.warn_bg);
        }
        confirm(ui, p, l, e, &c, name, busy, l.t("Run", "Виконати"), act);
    });
}

/// After Run: the BMS's answer in words (nothing is read back), Close once there is one.
fn outcome(ui: &mut egui::Ui, p: Pal, l: Lang, e: &Edit, act: &mut Option<Act>) {
    let (text, fg, bg) = match &e.stage {
        Stage::Editing | Stage::Done { .. } => return,
        Stage::Sent { .. } => {
            let t = l.t("Sent: waiting for the answer…", "Надіслано: чекаю на відповідь…");
            (t.into(), p.muted, p.card)
        }
        Stage::Accepted { .. } => {
            let t = l.t("The BMS accepted the command", "BMS прийняла команду");
            (t.into(), p.green, p.green_bg)
        }
        Stage::Unsure { status, .. } => {
            let t = l.t("The BMS answered", "BMS відповіла");
            let maybe = l.t(
                "but the answer may belong to an earlier request: whether this command was done \
                 is unknown",
                "але ця відповідь може бути на попередній запит: чи виконано цю команду, невідомо",
            );
            (format!("{t} «{}», {maybe}", said(l, *status)), p.warn, p.warn_bg)
        }
        Stage::Refused(s) => {
            let t = l.t("Not done: the BMS answered", "Не виконано: BMS відповіла");
            (format!("{t} «{}»", said(l, *s)), p.danger, p.card)
        }
        Stage::NoAnswer => {
            let t = l.t(
                "The BMS did not answer: whether the command was done is unknown",
                "BMS не відповіла: чи виконано команду, невідомо",
            );
            (t.into(), p.warn, p.warn_bg)
        }
        Stage::Unknown => {
            let t = l.t(
                "The link dropped before the answer: whether the command was done is unknown",
                "Зв'язок обірвався до відповіді: чи виконано команду, невідомо",
            );
            (t.into(), p.warn, p.warn_bg)
        }
    };
    boxed(ui, text, fg, bg);
    // 0x6B may toggle: what it did shows only in the time left.
    if e.result() && e.command().is_some_and(|c| c.code == 0x6B) {
        let check = l.t(
            "Check «Time left» above: it shows whether the emergency start runs.",
            "Перевірте «Залишилось» вище: там видно, чи діє аварійний пуск.",
        );
        note(ui, p, check, 13.5);
    }
    // In a row: the page is unbounded below, a layout centred in it would be at NaN.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if e.result() && button(ui, p, l.t("Close", "Закрити")) {
                *act = Some(Act::Close);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x6B may toggle (a second command cancels): Off only while it runs, On only while it
    /// does not, neither without fresh readings.
    #[test]
    fn emergency_buttons_follow_the_time_left() {
        let (on, off) = ("emergency_on", "emergency_off");
        for l in [Lang::En, Lang::Uk] {
            assert_eq!(emergency_off(l, on, Some(0.0)), None);
            assert_eq!(emergency_off(l, off, Some(754.0)), None);
            for (key, left) in [(on, Some(1.0)), (off, Some(0.0)), (on, None), (off, None)] {
                let why = emergency_off(l, key, left);
                assert!(why.is_some_and(|w| !w.is_empty()), "{key} {left:?}");
            }
        }
        assert_eq!(emergency_off(Lang::En, "restart", Some(0.0)), None, "not 0x6B");
    }

    /// The reading a calibration replaces, in the unit its value is typed in.
    #[test]
    fn calibration_shows_the_reading_it_replaces() {
        let t: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-telemetry.bin");
        let r = |key| reading(Lang::En, key, Some(t));
        assert_eq!(r("voltage_calibration").as_deref(), Some("53229 mV"));
        assert_eq!(r("current_calibration").as_deref(), Some("0 mA"));
        assert_eq!(r("soc_calibration").as_deref(), Some("98 %"));
        assert_eq!(r("soh_calibration").as_deref(), Some("100 %"));
        let cap = reading(Lang::Uk, "cycle_capacity_calibration", Some(t)).unwrap();
        assert!(cap.ends_with(" мА·год"), "{cap}");
        assert_eq!(reading(Lang::En, "soc_calibration", None).as_deref(), Some("—"));
        assert_eq!(r("restart"), None);
        assert_eq!(r("clock"), None);
        let mut minus = *t;
        let f = field("pack_current").unwrap();
        let b = jkpulse::fields::byte(f.block, f.addr);
        minus[b..b + 4].copy_from_slice(&(-20_000i32).to_le_bytes());
        let ma = reading(Lang::Uk, "current_calibration", Some(&minus));
        assert_eq!(ma.as_deref(), Some("\u{2212}20000 мА"));
    }
}

/// The number of `key` in frame `f` (of its block), if the table has it.
fn num(key: &str, f: &[u8; 300]) -> Option<f64> {
    match field(key)?.read(f) {
        Value::Num(n) => Some(n),
        Value::Text(_) => None,
    }
}
