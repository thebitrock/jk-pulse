//! The Service page: the emergency start (on and off side by side, the time left from the
//! telemetry), then every other Service command of the table. Each is marked "not verified"
//! until verified on a device and "not listed by this BMS" when its command map lacks the code
//! (a warning, never a refusal); each is confirmed by typing the device's name, and its answer
//! is shown in words. A command goes through the window's one edit (`settings::apply`,
//! `write`): one write or command at a time, its result seen before the next. 0x6B may toggle
//! (a second command cancels it): On and Off go only as the fresh time left says
//! (`guard::toggle_ok`).

use super::edit::{Edit, Stage};
use super::help;
use super::i18n::Lang;
use super::model::{older, sent};
use super::settings::{
    self, Act, boxed, called, close, closed_note, confirm, elsewhere_note, lock, off, result, said,
    small,
};
use super::waiting;
use super::theme::{self, GAP, Pal, bold, card, note, pill, separator, value};
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, vec2};
use jkpulse::fields::{COMMANDS, Command, field, listed};
use jkpulse::frame::{self, AckStatus};
use jkpulse::guard::{Toggle, toggle_ok};
use jkpulse::hub::Hub;
use std::time::Duration;

/// The emergency start's two commands, side by side.
const EMERGENCY: [&str; 2] = ["emergency_on", "emergency_off"];

fn command_of(key: &str) -> &'static Command {
    jkpulse::fields::command(key).unwrap_or_else(|| panic!("no command {key}"))
}

/// Whether `e` is the emergency start's command, On or Off, or its duration, a write of which
/// starts it.
fn emergency(e: &Edit) -> bool {
    e.key == "emergency_duration" || EMERGENCY.contains(&e.key)
}

/// What a command's row offers for its value (a command with an encoding).
pub(super) enum Input {
    /// The input, and beside it the present reading it replaces (a calibration's).
    Typed(Option<String>),
    /// Nothing to type: the value is this PC's time when sent (the Device page's Sync).
    Now,
}

/// Why the emergency command `key` cannot go now, in words; `None`: it can (and for any other
/// command). The rule is the library's (`guard::toggle_ok`, the CLI's too): 0x6B may toggle,
/// so On only while the time left (`left`, from fresh telemetry) is 0, Off only while it is
/// above 0, neither while unknown.
fn toggle_why(l: Lang, key: &str, left: Option<f64>) -> Option<&'static str> {
    Some(match toggle_ok(key, left).err()? {
        Toggle::Unknown => l.t(
            "No fresh readings: the time left is unknown",
            "Немає свіжих даних: залишок невідомий",
        ),
        Toggle::Running => l.t(
            "It is running already: a second 0x6B may cancel it",
            "Аварійний пуск уже діє: друга команда 0x6B може його скасувати",
        ),
        Toggle::Stopped => l.t(
            "It is not running: 0x6B may start it",
            "Аварійний пуск не діє: команда 0x6B може його увімкнути",
        ),
    })
}

/// The present reading a calibration replaces, in the unit its value is typed in, one step of it
/// ("—" with no fresh telemetry, `t`); `None` for any other command.
fn reading(l: Lang, c: &Command, t: Option<&frame::Frame>) -> Option<String> {
    let f = field(c.reading?)?;
    let Some(n) = t.and_then(|t| sent(t, f.key)) else { return Some("—".into()) };
    Some(l.shown(&format!("{:.0} {}", n / f.scale, c.unit), c.unit))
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
    let (Some(s), Some(info)) = (d.settings.as_ref(), d.info.as_ref()) else {
        return waiting(ui, p, l, d);
    };
    let (t, fresh) = (d.telemetry.as_ref(), settings::fresh(d));
    // What tells whether the emergency start runs: the last telemetry that came after any request
    // which may have started or stopped it; while such a one is open, only while it is fresh.
    let told = match settings::locked(edit, i).is_some_and(emergency) {
        true => fresh,
        false => t.filter(|_| !d.before_emergency()),
    };
    let frames = (s, info, d.found.name.as_str(), fresh);
    // No row for what this BMS does not send (the time left: "—" while nothing tells it).
    let has_left = t.is_none_or(|t| sent(t, "emergency_time_left").is_some());
    let left = told.and_then(|t| sent(t, "emergency_time_left"));
    let set = sent(info, "emergency_duration");
    // Why each emergency button cannot go now (0x6B may toggle).
    let left_now = settings::time_left(d);
    let gate = |key| toggle_why(l, key, left_now);
    let (off, lock) = (off(l, d, edit), lock(l, d, i, edit));
    let mut act = None;
    closed_note(ui, p, l, d);
    elsewhere_note(ui, p, l, (d, i), edit, |e| e.command().is_some());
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
            "MOS розряду вмикається навіть під час захисту, на час, заданий на сторінці \
             «Налаштування» (Тривоги, аварійний пуск).",
        );
        // It points to the duration's setting: only where there is one.
        if set.is_some() {
            note(ui, p, why, 13.0);
        }
        ui.add_space(4.0);
        if has_left {
            let (label, key) = (l.t("Time left", "Залишилось"), "emergency_time_left");
            help::row(ui, p, l, label, key, set.is_none(), |ui| {
                value(ui, p, left.map_or_else(|| "—".into(), |s| time_left(l, s)));
            });
        }
        if let Some(m) = set {
            let (label, key) = (l.t("Duration", "Тривалість"), "emergency_duration");
            help::row(ui, p, l, label, key, true, |ui| {
                value(ui, p, format!("{m} {}", l.unit("min")));
            });
        }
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
                let off = off.as_deref().or(gate(key));
                command(ui, p, l, e, frames, off, Input::Typed(None), &mut act);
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
                    let input = Input::Typed(reading(l, c, fresh));
                    command(ui, p, l, e, frames, off.as_deref(), input, &mut act);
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

/// A command's marks, as pills (added right to left): not verified on a device; not in this
/// BMS's command map (an older BMS has no map: nothing said there).
fn marks(ui: &mut egui::Ui, p: Pal, l: Lang, c: &Command, info: &frame::Frame) {
    if older(info).is_none() && !listed(info, c.code) {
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
    info: &frame::Frame,
    lock: Option<&str>,
    last: bool,
) -> bool {
    let mut run = false;
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let name = format!("{}: {}", l.t("Run", "Виконати"), l.t(c.label.0, c.label.1));
            run = called(ui, &name, |ui| small(ui, p, l.t("Run…", "Виконати…"), lock));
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

/// What a refused value of `c` should look like: a calibration's unit and range, else the clock's.
fn hint(l: Lang, c: &Command) -> String {
    let Some((lo, hi)) = c.range else {
        return l.t(
            "unix time in seconds (2020 or later); empty for now",
            "час Unix у секундах (не раніше 2020 року); порожньо — зараз",
        ).into();
    };
    let whole = l.t("a whole number in", "ціле число у");
    let (from, to) = (l.t("from", "від"), l.t("to", "до"));
    format!("{whole} {} {from} {lo} {to} {hi}", l.unit(c.unit))
}

/// The row of a command being confirmed (here and the Device page's Sync), in the page's
/// background colour: its value (`input`), marks, the warning, the name to type, Cancel / Run;
/// after Run, the BMS's answer in words. The frames come with the device's name and its
/// telemetry while that is fresh and came after any emergency command (`settings::fresh`).
#[allow(clippy::too_many_arguments)]
pub(super) fn command(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    e: &mut Edit,
    (s, info, name, telemetry): (&frame::Frame, &frame::Frame, &str, Option<&frame::Frame>),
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
    let c = e.check(s, info, name, telemetry);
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
                let input = egui::TextEdit::singleline(&mut e.text);
                let mut input = input.align(egui::Align2::LEFT_CENTER);
                if clock {
                    input = input.hint_text(l.t("now", "зараз"));
                }
                let r = ui.add_sized(vec2(w.max(60.0), 30.0), input);
                if r.accessible_name(l.t(cmd.label.0, cmd.label.1)).changed() {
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
            return outcome(ui, p, l, e, telemetry.is_some(), act);
        }
        // What goes, in the large unit too: 5 typed for 5 A is 0.005 A.
        let value = c.value.as_ref().ok().and_then(Option::as_ref);
        if let Some(x) = value.and_then(|v| cmd.compared(v, telemetry, l == Lang::Uk)) {
            let sends = l.t("Will be sent", "Буде надіслано");
            let t = format!("{sends}: {x}").replace('-', "\u{2212}");
            ui.label(RichText::new(t).size(14.5).color(p.text));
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
                    "порожньо: час цього ПК на момент надсилання",
                ),
                None => l.t("this PC's time when sent", "час цього ПК на момент надсилання"),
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

/// After Run: the BMS's answer in words (nothing is read back), Close once there is one. `told`:
/// a reading has come since that shows what an emergency command did.
fn outcome(ui: &mut egui::Ui, p: Pal, l: Lang, e: &Edit, told: bool, act: &mut Option<Act>) {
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
        Stage::Unsure { status: AckStatus::Other(..), .. } => {
            let t = l.t(
                "The BMS gave an unknown answer: whether the command was done is unknown",
                "BMS дала невідому відповідь: чи виконано команду, невідомо",
            );
            (t.into(), p.warn, p.warn_bg)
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
    result(ui, p, l, text, (fg, bg));
    // 0x6B may toggle: what it did shows only in the time left, and only once that is a new one.
    if e.result() && emergency(e) {
        let check = match told {
            true => l.t(
                "Check «Time left» above: it shows whether the emergency start runs.",
                "Перевірте «Залишилось» вище: там видно, чи діє аварійний пуск.",
            ),
            false => l.t(
                "Wait for fresh readings: until they come, it is unknown whether the emergency \
                 start runs.",
                "Дочекайтеся свіжих даних: доки їх немає, невідомо, чи діє аварійний пуск.",
            ),
        };
        note(ui, p, check, 13.5);
    }
    // In a row: the page is unbounded below, a layout centred in it would be at NaN.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if e.result() && close(ui, p, l, e) {
                *act = Some(Act::Close);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x6B may toggle (a second command cancels): Off only while it runs, On only while it
    /// does not, neither without fresh readings; each reason in words.
    #[test]
    fn emergency_buttons_follow_the_time_left() {
        let (on, off) = ("emergency_on", "emergency_off");
        for l in [Lang::En, Lang::Uk] {
            assert_eq!(toggle_why(l, on, Some(0.0)), None);
            assert_eq!(toggle_why(l, off, Some(754.0)), None);
            for (key, left) in [(on, Some(1.0)), (off, Some(0.0)), (on, None), (off, None)] {
                let why = toggle_why(l, key, left);
                assert!(why.is_some_and(|w| !w.is_empty()), "{key} {left:?}");
            }
        }
        assert_eq!(toggle_why(Lang::En, "restart", None), None, "not 0x6B");
    }

    /// The reading a calibration replaces, in the unit its value is typed in.
    #[test]
    fn calibration_shows_the_reading_it_replaces() {
        let t: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-telemetry.bin");
        let reading = |l, key, t: Option<&[u8; 300]>| {
            reading(l, command_of(key), t.map(|&t| frame::Frame::from(t)).as_ref())
        };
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

#[cfg(all(test, debug_assertions))]
mod demo_tests {
    use super::*;
    use crate::gui::testing::*;

    fn command(key: &str) -> &'static jkpulse::fields::Command {
        jkpulse::fields::command(key).unwrap()
    }

    /// A command goes through the same send gate as a write: nothing without the tick (a code
    /// this BMS does not list) or with a wrong name, then exactly its request, once; the
    /// emergency start only the way its fresh time left says (`guard::toggle_ok`); nothing
    /// after the link dropped while it waited (Unknown, never re-armed).
    #[test]
    fn commands_go_once_through_the_guards() {
        use jkpulse::fields::command_request;
        let mut hub = demo_hub();
        let name = demo_found().name;
        let sent = |e: &mut Edit, hub: &mut Hub| {
            settings::write(hub, e);
            let d = &mut hub.devices[0];
            // The demo hub answers nothing: the slot is freed, as if a reading had come since.
            (d.write, d.emergency_no) = (None, None);
            d.last_sent.take()
        };
        let mut e = Edit::new_command(0, command("restart")); // 0x66, not listed
        e.typed_name = name.clone();
        assert_eq!(sent(&mut e, &mut hub), None, "unticked");
        let shown = e.check(&(*SETTINGS).into(), &(*INFO).into(), &name, None).warnings;
        e.understand(true, &shown);
        e.typed_name = "JK-TES".into();
        assert_eq!(sent(&mut e, &mut hub), None, "a wrong name");
        e.typed_name = name.clone();
        let restart = command_request(command("restart"), None).unwrap();
        assert_eq!(sent(&mut e, &mut hub), Some(restart));
        assert_eq!(sent(&mut e, &mut hub), None, "once");
        // On and off: one code, two requests, each its own, each only the way the time left
        // says (the vector's: 0 s, not running), and not by telemetry older than 5 s.
        let go = |key, hub: &mut Hub| sent(&mut demo_cmd(key, "", &name), hub);
        assert_eq!(go("emergency_off", &mut hub), None, "not running: Off may start it");
        let on = go("emergency_on", &mut hub).unwrap();
        let mut running = *TELEMETRY;
        poke(&mut running, "emergency_time_left", &754u16.to_le_bytes());
        hub.devices[0].telemetry = Some(running.into());
        assert_eq!(go("emergency_on", &mut hub), None, "running: On may cancel it");
        let off = go("emergency_off", &mut hub).unwrap();
        // 6 s old; or 8 hours asleep, in which only the wall clock moved.
        let slept = Came { wall: Came::ago(Duration::from_secs(8 * 3600)).wall, ..Came::now() };
        for old in [Came::ago(Duration::from_secs(6)), slept] {
            hub.devices[0].telemetry_at = Some(old);
            assert_eq!(settings::time_left(&hub.devices[0]), None, "the direction is not known");
            for key in EMERGENCY {
                assert_eq!(go(key, &mut hub), None, "{key}, stale telemetry");
            }
        }
        assert_eq!((on.code(), off.code()), (0x6B, 0x6B));
        assert_eq!(Some(on), command_request(command("emergency_on"), None).ok());
        assert_eq!(Some(off), command_request(command("emergency_off"), None).ok());
        assert_ne!(on, off);
        // Lost while waiting: Unknown, and Run does nothing more.
        let mut app = App::with(Lang::En, Page::Service, demo_hub(), Some(0));
        let mut e = demo_cmd("emergency_on", "", &name);
        settings::write(&mut app.hub, &mut e);
        app.edit = Some(e);
        let d = &mut app.hub.devices[0];
        assert!(d.last_sent.take().is_some());
        d.write = Some(jkpulse::hub::WriteState::Lost { code: 0x6B });
        app.feed();
        assert_eq!(app.edit.as_ref().unwrap().stage, Stage::Unknown);
        app.hub.devices[0].write = None;
        settings::apply(&mut app.hub, 0, &mut app.edit, Some(settings::Act::Write));
        assert_eq!(app.hub.devices[0].last_sent, None, "never re-armed");
    }

    /// The demo device sends telemetry with `left` s of the emergency start, now.
    fn sends_left(app: &mut App, left: u16) {
        let mut t = *TELEMETRY;
        poke(&mut t, "emergency_time_left", &left.to_le_bytes());
        let d = &mut app.hub.devices[0];
        d.frames_seen += 1;
        d.frame_no[1] = d.frames_seen;
        (d.telemetry, d.telemetry_at) = (Some(t.into()), Some(Came::now()));
    }

    /// `w` is what became of the emergency request the demo device was sent, as `Hub::poll` notes
    /// it.
    fn answers(app: &mut App, w: jkpulse::hub::WriteState) {
        let d = &mut app.hub.devices[0];
        d.answer_no = d.frames_seen;
        (d.write, d.emergency_no) = (Some(w), Some(d.frames_seen));
    }

    /// The emergency start went and its answer came, or the link dropped first: the reading from
    /// before it ("not running") is not told as what it did, neither by the row nor by the advice
    /// nor to the next command, until a fresh one comes, in both languages.
    #[test]
    fn an_older_reading_does_not_tell_what_the_emergency_start_did() {
        use jkpulse::frame::AckStatus::{Accepted, Other};
        use jkpulse::hub::LinkState;
        use jkpulse::hub::WriteState::{Answered, Lost, NoAnswer};
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let (name, code) = (demo_found().name, 0x6B);
        let lost = || {
            let retry_at = std::time::Instant::now() + Duration::from_secs(3);
            LinkState::Lost { reason: String::new(), retry_at }
        };
        let en = [
            "not running",
            "Check «Time left» above: it shows whether the emergency start runs.",
            "Wait for fresh readings: until they come, it is unknown whether the emergency start \
             runs.",
        ];
        let uk = [
            "не діє",
            "Перевірте «Залишилось» вище: там видно, чи діє аварійний пуск.",
            "Дочекайтеся свіжих даних: доки їх немає, невідомо, чи діє аварійний пуск.",
        ];
        for (l, [stopped, check, wait]) in [(Lang::En, en), (Lang::Uk, uk)] {
            for w in [
                Lost { code },
                NoAnswer { code },
                Answered { code, status: Accepted, certain: true },
                Answered { code, status: Accepted, certain: false },
                Answered { code, status: Other(3, 7), certain: false },
            ] {
                let mut app = App::with(l, Page::Service, demo_hub(), Some(0));
                sends_left(&mut app, 0);
                let lines = |app: &mut App| {
                    app.feed();
                    let all = drawn(&ctx, app);
                    [stopped, check, wait].map(|t| all.lines().any(|x| x == t))
                };
                assert_eq!(lines(&mut app), [true, false, false], "nothing sent");
                app.edit = Some(demo_cmd("emergency_on", "", &name));
                settings::apply(&mut app.hub, 0, &mut app.edit, Some(Act::Write));
                assert!(app.hub.devices[0].last_sent.take().is_some());
                // It waits for its answer; what comes meanwhile may be from before it too.
                sends_left(&mut app, 0);
                assert_eq!(lines(&mut app), [false, false, false], "{w:?}, waiting");
                answers(&mut app, w);
                if matches!(w, Lost { .. }) {
                    app.hub.devices[0].state = lost();
                    assert_eq!(lines(&mut app), [false, false, true], "no link");
                    app.hub.devices[0].state = LinkState::Ready;
                }
                // The link is up and the old reading a moment old.
                assert_eq!(lines(&mut app), [false, false, true], "{w:?}, answered");
                assert_eq!(settings::time_left(&app.hub.devices[0]), None);
                // Nor once another page has read the settings meanwhile.
                app.hub.devices[0].write =
                    Some(Answered { code: 0x96, status: Accepted, certain: true });
                assert_eq!(lines(&mut app), [false, false, true], "{w:?}, a read since");
                // Closed: still no answer, and no direction for the next command.
                let edit = app.edit.take();
                assert_eq!(lines(&mut app), [false, false, false], "{w:?}, closed");
                for key in EMERGENCY {
                    settings::write(&mut app.hub, &mut demo_cmd(key, "", &name));
                    assert_eq!(app.hub.devices[0].last_sent, None, "{key} by the old reading");
                }
                app.edit = edit;
                sends_left(&mut app, 754);
                assert_eq!(lines(&mut app), [false, true, false], "{w:?}, it runs");
                sends_left(&mut app, 0);
                assert_eq!(lines(&mut app), [true, true, false], "{w:?}, it does not");
                // The link drops now: no fresh one any more, while the command is open.
                app.hub.devices[0].state = lost();
                assert_eq!(lines(&mut app), [false, false, true], "{w:?}, dropped later");
            }
        }
    }

    /// A write of the emergency start's duration starts it at once: the reading from before it says
    /// no more than after the command.
    #[test]
    fn an_older_reading_does_not_tell_what_a_new_duration_started() {
        use jkpulse::hub::LinkState;
        use jkpulse::hub::WriteState::Lost;
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let name = demo_found().name;
        for (l, stopped) in [(Lang::En, "not running"), (Lang::Uk, "не діє")] {
            let mut app = App::with(l, Page::Service, demo_hub(), Some(0));
            sends_left(&mut app, 0);
            let told = |app: &mut App| {
                app.feed();
                drawn(&ctx, app).lines().any(|x| x == stopped)
            };
            let on = |app: &mut App| {
                settings::write(&mut app.hub, &mut demo_cmd("emergency_on", "", &name));
                app.hub.devices[0].last_sent.take().is_some()
            };
            assert!(told(&mut app));
            let mut e = demo_edit("emergency_duration", "10");
            e.understand(true, &[]);
            e.typed_name = name.clone();
            app.edit = Some(e);
            settings::apply(&mut app.hub, 0, &mut app.edit, Some(Act::Write));
            let sent = app.hub.devices[0].last_sent.take().map(|r| r.code());
            assert_eq!(sent, Some(0xB5));
            assert!(!told(&mut app), "it waits for its answer");
            answers(&mut app, Lost { code: 0xB5 });
            assert!(!told(&mut app), "the link dropped");
            let open = app.edit.take();
            assert!(!told(&mut app) && !on(&mut app), "closed, the old reading a moment old");
            // While it is open a new reading tells only as long as it is fresh.
            app.edit = open;
            sends_left(&mut app, 0);
            assert!(told(&mut app), "a new reading, the edit open");
            app.hub.devices[0].telemetry_at = Some(Came::ago(Duration::from_secs(6)));
            assert!(!told(&mut app), "it went old, the edit open");
            app.edit = None;
            sends_left(&mut app, 0);
            assert!(told(&mut app) && on(&mut app), "a new reading");
            assert_eq!(app.hub.devices[0].state, LinkState::Ready);
        }
    }

    /// A value a command does not take: the page names the unit and the range of its table row,
    /// as the label and the command line do, not what the bytes could hold.
    #[test]
    fn a_refused_value_names_the_unit_and_the_range() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let volts = ("in mV from 1000 to 200000", "у мВ від 1000 до 200000");
        let amps = ("in mA from 0 to 2000000", "у мА від 0 до 2000000");
        for (key, typed, (en, uk)) in [
            ("voltage_calibration", "53.2 V", volts),
            ("voltage_calibration", "53,2", volts),
            ("current_calibration", "5 A", amps),
            ("current_calibration", "-5000", amps),
            ("soc_calibration", "300", ("in % from 1 to 99", "у % від 1 до 99")),
        ] {
            for (l, says) in [
                (Lang::En, format!("Not a value this command takes: a whole number {en}")),
                (Lang::Uk, format!("Таке значення не надіслати: ціле число {uk}")),
            ] {
                let mut app = App::with(l, Page::Service, demo_hub(), Some(0));
                app.edit = Some(demo_cmd(key, typed, ""));
                let all = drawn(&ctx, &mut app);
                assert!(all.lines().any(|t| t == says), "{says}: {all}");
            }
        }
        // The clock alone takes a value and has no range.
        let valued = COMMANDS.iter().filter(|c| c.enc.is_some());
        let bare: Vec<_> = valued.filter(|c| c.range.is_none()).map(|c| c.key).collect();
        assert_eq!(bare, ["clock"]);
    }

    /// The demo device with `ma` flowing.
    fn flowing(ma: i32) -> Hub {
        let (mut hub, mut t) = (demo_hub(), *TELEMETRY);
        poke(&mut t, "pack_current", &ma.to_le_bytes());
        hub.devices[0].telemetry = Some(t.into());
        hub
    }

    /// 5 typed for the 5 A on the meter is 5 mA, which sets the zero point: with the name typed it
    /// goes only once the warning is ticked, while current flows in either direction and while no
    /// fresh reading says how much does. With no current it goes as it is.
    #[test]
    fn a_zero_point_under_load_needs_the_tick() {
        let name = demo_found().name;
        let c = command("current_calibration");
        let v = jkpulse::fields::Value::Num(5.0);
        let req = jkpulse::fields::command_request(c, Some(&v)).unwrap();
        let mut old = flowing(0);
        old.devices[0].telemetry_at = Some(Came::ago(Duration::from_secs(6)));
        let mut down = flowing(0);
        down.devices[0].state = jkpulse::hub::LinkState::Connecting;
        assert!(settings::fresh(&down.devices[0]).is_none(), "the link is not up");
        for (what, mut hub, tick) in [
            ("5 A in", flowing(5_020), true),
            ("5 A out", flowing(-5_020), true),
            ("6 s old", old, true),
            ("no current", flowing(0), false),
        ] {
            let mut e = Edit::new_command(0, c);
            (e.text, e.typed_name) = ("5".into(), name.clone());
            settings::write(&mut hub, &mut e);
            assert_eq!(hub.devices[0].last_sent, (!tick).then_some(req), "{what}, unticked");
            if !tick {
                continue;
            }
            assert_eq!(e.stage, Stage::Editing, "{what}");
            let d = &hub.devices[0];
            let shown = e.check(
                d.settings.as_ref().unwrap(),
                d.info.as_ref().unwrap(),
                &name,
                settings::fresh(d),
            );
            assert!(shown.need_understood && !shown.can_write, "{what}");
            e.understand(true, &shown.warnings);
            settings::write(&mut hub, &mut e);
            assert_eq!(hub.devices[0].last_sent, Some(req), "{what}, ticked");
        }
        // A tick given with no current is none once it flows.
        let (mut hub, mut e) = (flowing(5_020), Edit::new_command(0, c));
        (e.text, e.typed_name) = ("5".into(), name);
        e.understand(true, &[]);
        settings::write(&mut hub, &mut e);
        assert_eq!(hub.devices[0].last_sent, None);
    }

    /// Before a calibration goes, the page shows what is sent in the large unit too, beside the
    /// reading it replaces, and the warning; an old reading is no present one.
    #[test]
    fn a_calibration_is_shown_beside_the_reading_it_replaces() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (l, ma, now, line, warning, unknown) in [
            (Lang::En, 5_020, "now: 5020 mA", "Will be sent: 5 mA = 0.005 A, now 5.020 A",
                "⚠ 0 to 50 mA sets the zero point, and current is flowing now",
                "Will be sent: 5 mA = 0.005 A, now unknown: no fresh readings"),
            (Lang::Uk, -5_020, "зараз: −5020 мА",
                "Буде надіслано: 5 мА = 0.005 А, зараз −5.020 А",
                "⚠ Значення від 0 до 50 мА задає нульову точку, а струм зараз тече",
                "Буде надіслано: 5 мА = 0.005 А, зараз невідомо: немає свіжих даних"),
        ] {
            let mut app = App::with(l, Page::Service, flowing(ma), Some(0));
            app.edit = Some(Edit::new_command(0, command("current_calibration")));
            let all = drawn(&ctx, &mut app);
            assert!(all.contains(now) && !all.contains(" = 0."), "nothing typed: {all}");
            app.edit.as_mut().unwrap().text = "5".into();
            let all = drawn(&ctx, &mut app);
            for text in [now, line, warning] {
                assert!(all.contains(text), "{text}: {all}");
            }
            app.hub.devices[0].telemetry_at = Some(Came::ago(Duration::from_secs(6)));
            let all = drawn(&ctx, &mut app);
            assert!(all.contains(unknown) && !all.contains(now), "{all}");
        }
    }
}
