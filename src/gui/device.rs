//! The Device page: the device-info block (model, versions, serial, run time, power-on count,
//! manufacturing date, hardware option, max cells), the names and user data, the two passcodes
//! (masked; Show / Hide each) and the BMS's clock with its drift from this PC's. Every write goes
//! through the Settings page's edit row and send gate; the clock's Sync is the Service page's
//! `clock` command, confirmed as every command is.

use super::Page;
use super::edit::Edit;
use super::help;
use super::i18n::Lang;
use super::model::value_of;
use super::service;
use super::settings::{
    self, Act, busy, change, editing, frame_of, label, lock_text, locked, show_hide, small,
};
use super::theme::{GAP, Pal, bold, card, columns, note, row, value};
use eframe::egui::{self, RichText};
use jkpulse::fields::{CLOCK_EPOCH, FIELDS, Field, Value, command, field};
use jkpulse::hub::{Hub, LinkState};
use std::time::Duration;

/// Which passcodes are shown, and where: the page and the device they were shown on. Any
/// other page or device, or a link that is not up, masks them all again; coming back does not
/// show them again.
#[derive(Debug, Default)]
pub struct Reveal {
    shown: Vec<&'static str>,
    at: Option<(Page, Option<usize>)>,
}

impl Reveal {
    pub fn shown(&self, key: &str) -> bool {
        self.shown.contains(&key)
    }

    /// Show, or Hide, the passcode of `key`.
    pub fn toggle(&mut self, key: &'static str) {
        match self.shown.iter().position(|&k| k == key) {
            Some(n) => drop(self.shown.remove(n)),
            None => self.shown.push(key),
        }
    }

    /// Masks the passcode of `key` (its edit opened or closed: `mask_on_edit`).
    pub fn hide(&mut self, key: &str) {
        self.shown.retain(|&k| k != key);
    }

    /// What the window shows now: `page` of `device`, whose link is `link`.
    pub fn view(&mut self, page: Page, device: Option<usize>, link: Option<&LinkState>) {
        if self.at != Some((page, device)) || link != Some(&LinkState::Ready) {
            self.shown.clear();
        }
        self.at = Some((page, device));
    }
}

/// Show pressed in a passcode's edit row is for what is typed: when that edit opens or closes
/// (Cancel, Close, another edit started over it), the stored passcode is masked again, never
/// left shown by it. `edit` is the window's edit before `act` is done.
fn mask_on_edit(reveal: &mut Reveal, edit: &Option<Edit>, act: &Option<Act>) {
    let secret = |e: &Edit| e.field().filter(|f| f.secret).map(|f| f.key);
    let new = match act {
        Some(Act::Start(new)) => Some(new),
        Some(Act::Close) => None,
        _ => return,
    };
    for key in edit.iter().chain(new).filter_map(secret) {
        reveal.hide(key);
    }
}

/// The BMS's clock less this PC's, in seconds: `rtc_raw` (the telemetry's `rtc`, seconds since
/// the app's epoch) against `now_unix`, the PC's time when it was read.
pub fn drift(rtc_raw: u32, now_unix: i64) -> i64 {
    rtc_raw as i64 + CLOCK_EPOCH as i64 - now_unix
}

/// Unix time `t` as "YYYY-MM-DD hh:mm:ss" in UTC (no time zone database here).
pub fn utc(t: i64) -> String {
    let (days, s) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

/// The drift in words: who is ahead, by how much.
fn drift_text(l: Lang, d: i64) -> String {
    let n = d.unsigned_abs();
    let by = match n {
        n if n < 60 => format!("{n} {}", l.unit("s")),
        n => l.dur(Duration::from_secs(n)),
    };
    match d {
        0 => l.t("none", "немає").into(),
        d if d > 0 => format!("{} {by}", l.t("the BMS is ahead by", "BMS поспішає на")),
        _ => format!("{} {by}", l.t("the BMS is behind by", "BMS відстає на")),
    }
}

/// The names and user data, edited on this page.
const NAMES: [&str; 3] = ["bt_name", "device_name", "user_data"];

/// What every row of the page needs: the frames, the device's name and state, the window's
/// edit and what the clicks asked for.
struct Cx<'a> {
    p: Pal,
    l: Lang,
    i: usize,
    s: &'a [u8; 300],
    info: &'a [u8; 300],
    name: &'a str,
    busy: Option<&'static str>,
    /// The window's sent edit, in words: no row starts another meanwhile.
    lock: Option<String>,
    ready: bool,
    edit: &'a mut Option<Edit>,
    reveal: &'a Reveal,
    act: Option<Act>,
    toggle: Option<&'static str>,
}

/// The page for device `i`; `edit` is the window's one edit.
pub fn show(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    hub: &mut Hub,
    i: usize,
    edit: &mut Option<Edit>,
    reveal: &mut Reveal,
) {
    let d = &hub.devices[i];
    let (Some(s), Some(info)) = (d.settings.as_deref(), d.info.as_deref()) else {
        return note(ui, p, l.t("Waiting for the first readings…", "Чекаю на перші дані…"), 14.5);
    };
    // The clock as last read, and when.
    let rtc = match (d.telemetry.as_deref(), d.telemetry_at) {
        (Some(t), Some(at)) => match field("rtc").map(|f| f.read(t)) {
            Some(Value::Num(raw)) => Some((raw as u32, at.elapsed())),
            _ => None,
        },
        _ => None,
    };
    let lock = locked(edit, i).map(|e| lock_text(l, e));
    let (busy, ready) = (busy(l, d), d.state == LinkState::Ready);
    let mut cx = Cx {
        p,
        l,
        i,
        s,
        info,
        name: d.found.name.as_str(),
        busy,
        lock,
        ready,
        edit,
        reveal,
        act: None,
        toggle: None,
    };
    let add = |ui: &mut egui::Ui, k: usize| {
        if k == 0 {
            card(ui, p, |ui| {
                title(ui, p, l.t("Names", "Назви"));
                for (n, key) in NAMES.into_iter().enumerate() {
                    editable(ui, &mut cx, field(key).expect("in the table"), n + 1 == NAMES.len());
                }
            });
            ui.add_space(GAP);
            card(ui, p, |ui| {
                title(ui, p, l.t("Passcodes", "Паролі"));
                let why = l.t(
                    "The BMS does not check them: only the JK app asks for them",
                    "BMS їх не перевіряє, бо їх питає лише застосунок JK",
                );
                note(ui, p, why, 12.5);
                ui.add_space(4.0);
                let secret: Vec<&'static Field> = FIELDS.iter().filter(|f| f.secret).collect();
                for (n, &f) in secret.iter().enumerate() {
                    editable(ui, &mut cx, f, n + 1 == secret.len());
                }
            });
            ui.add_space(GAP);
            card(ui, p, |ui| clock(ui, &mut cx, rtc));
        } else {
            card(ui, p, |ui| {
                title(ui, p, l.t("About the device", "Про пристрій"));
                let about: Vec<&'static Field> = FIELDS
                    .iter()
                    .filter(|f| f.group == "Device" && !f.secret && f.key != "bt_name")
                    .collect();
                for (n, &f) in about.iter().enumerate() {
                    editable(ui, &mut cx, f, n + 1 == about.len());
                }
            });
        }
    };
    two_or_one(ui, add);
    let (act, toggle) = (cx.act, cx.toggle);
    if let Some(k) = toggle {
        reveal.toggle(k);
    }
    mask_on_edit(reveal, edit, &act);
    settings::apply(hub, i, edit, act);
}

/// Below this page width the two columns are one: a row's label, value and buttons no longer
/// fit the right one (the window's minimum size).
const TWO_COLUMNS: f32 = 1000.0;

/// `add`'s two columns side by side (58 / 42), or one below the other on a narrow page.
fn two_or_one(ui: &mut egui::Ui, mut add: impl FnMut(&mut egui::Ui, usize)) {
    if ui.available_width() >= TWO_COLUMNS {
        return columns(ui, 0.58, add);
    }
    add(ui, 0);
    ui.add_space(GAP);
    add(ui, 1);
}

/// A card's title.
fn title(ui: &mut egui::Ui, p: Pal, text: &str) {
    ui.label(RichText::new(text).size(16.0).family(bold()).color(p.text));
    ui.add_space(6.0);
}

/// `f`'s value as the row shows it: a passcode masked unless `shown`, a time in days and
/// hours, an empty text as "—", a code in words (`value_of`).
fn shown_value(l: Lang, f: &Field, frame: &[u8; 300], shown: bool) -> String {
    match f.read(frame) {
        _ if f.secret && !shown => f.show(frame, false),
        Value::Text(t) if t.is_empty() => "—".into(),
        Value::Text(t) => t,
        Value::Num(n) if f.unit == "s" => l.dur(Duration::from_secs_f64(n.max(0.0))),
        Value::Num(_) => value_of(l, f, frame),
    }
}

/// A field's row: its value, "Edit" when it is written, Show / Hide for a passcode; or, while
/// it is edited, the Settings page's edit row.
fn editable(ui: &mut egui::Ui, cx: &mut Cx, f: &'static Field, last: bool) {
    let (p, l, i) = (cx.p, cx.l, cx.i);
    let shown = cx.reveal.shown(f.key);
    // Show only while the link is up: `Reveal` masks them all again as soon as it is not.
    let off = (!cx.ready).then(|| l.t("The device is not connected", "Пристрій не підключено"));
    match cx.edit.as_mut().filter(|e| e.key == f.key && e.device == i) {
        Some(e) => {
            let mut on = shown;
            let reveal = f.secret.then_some((&mut on, off));
            editing(ui, p, l, e, (cx.s, cx.info, cx.name), cx.busy, reveal, &mut cx.act);
            if on != shown {
                cx.toggle = Some(f.key);
            }
            ui.add_space(6.0);
        }
        None => help::row(ui, p, l, &label(l, f), f.key, last, |ui| {
            let frame = frame_of(f, cx.s, cx.info);
            if f.write.is_some() && change(ui, p, l, cx.lock.as_deref()) {
                cx.act = Some(Act::Start(Edit::new(i, f, &f.read(frame))));
            }
            if f.secret && small(ui, p, show_hide(l, shown), off) {
                cx.toggle = Some(f.key);
            }
            value(ui, p, shown_value(l, f, frame, shown));
        }),
    }
}

/// The BMS's clock and this PC's (UTC), the drift between them (from the last telemetry, as it
/// came: it does not grow while the link is down) and Sync: the `clock` command, now (no value
/// to type here).
fn clock(ui: &mut egui::Ui, cx: &mut Cx, rtc: Option<(u32, Duration)>) {
    let (p, l, i) = (cx.p, cx.l, cx.i);
    ui.label(RichText::new(l.t("Clock", "Годинник")).size(16.0).family(bold()).color(p.text));
    // What the UTC rows rest on (the app's clock value: unix time − 1577808000).
    let base = l.t(
        "The BMS counts from 2020-01-01 in UTC+8",
        "BMS рахує час від 2020-01-01 за UTC+8",
    );
    note(ui, p, base, 12.5);
    ui.add_space(4.0);
    let now = crate::unix_now();
    let drift = rtc.map(|(raw, age)| drift(raw, (now - age.as_secs_f64()).round() as i64));
    let bms = drift.map_or_else(|| "—".into(), |d| utc(now as i64 + d));
    help::row(ui, p, l, l.t("BMS, UTC", "BMS, UTC"), "rtc", false, |ui| {
        value(ui, p, bms);
    });
    row(ui, p, l.t("This PC, UTC", "Цей ПК, UTC"), false, |ui| {
        value(ui, p, utc(now as i64));
    });
    row(ui, p, l.t("Drift", "Розбіжність"), true, |ui| {
        value(ui, p, drift.map_or_else(|| "—".into(), |d| drift_text(l, d)));
    });
    ui.ctx().request_repaint_after(Duration::from_secs(1));
    ui.add_space(6.0);
    let sync = command("clock").expect("in the table");
    match cx.edit.as_mut().filter(|e| e.key == sync.key && e.device == i) {
        Some(e) => {
            // The clock reads no time left.
            let frames = (cx.s, cx.info, cx.name, None);
            service::command(ui, p, l, e, frames, cx.busy, service::Input::Now, &mut cx.act)
        }
        None => {
            ui.horizontal(|ui| {
                let t = l.t("Sync to this PC…", "Синхронізувати з цим ПК…");
                if small(ui, p, t, cx.lock.as_deref()) {
                    cx.act = Some(Act::Start(Edit::new_command(i, sync)));
                }
                help::button(ui, p, l, sync.key);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkpulse::hub::LinkState;
    use std::time::Instant;

    /// Shown after Show; masked again after Hide, a page change, a device switch, a drop or a
    /// disconnect, and not shown again by coming back.
    #[test]
    fn passcode_masked_again() {
        let (bt, setup) = ("bt_passcode", "setup_passcode");
        let ready = LinkState::Ready;
        let up = Some(&ready);
        let mut r = Reveal::default();
        r.view(Page::Device, Some(0), up);
        assert!(!r.shown(bt) && !r.shown(setup), "masked until Show");
        r.toggle(bt);
        r.view(Page::Device, Some(0), up);
        assert!(r.shown(bt) && !r.shown(setup), "Show: this one only");
        r.toggle(bt);
        assert!(!r.shown(bt), "Hide");
        r.toggle(bt);
        r.toggle(setup);
        r.view(Page::Settings, Some(0), up);
        assert!(!r.shown(bt) && !r.shown(setup), "page change");
        r.view(Page::Device, Some(0), up);
        assert!(!r.shown(bt), "back on the page: still masked");
        r.toggle(setup);
        r.view(Page::Device, Some(1), up);
        assert!(!r.shown(setup), "device switch");
        let lost = LinkState::Lost { reason: String::new(), retry_at: Instant::now() };
        for state in [lost, LinkState::Off, LinkState::Connecting] {
            r.toggle(setup);
            r.view(Page::Device, Some(1), Some(&state));
            assert!(!r.shown(setup), "{state:?}");
        }
        r.toggle(setup);
        r.view(Page::Device, None, None);
        assert!(!r.shown(setup), "no device");
        r.view(Page::Device, Some(0), up);
        r.toggle(bt);
        r.hide(bt);
        assert!(!r.shown(bt), "hidden: its edit opened or closed");
        r.hide(bt);
        assert!(!r.shown(bt), "hide is not a toggle");
    }

    /// Show pressed in a passcode's edit row is for what is typed: once that edit opens or
    /// closes (Cancel, Close, another edit started over it), the stored passcode is masked.
    #[test]
    fn passcode_masked_when_its_edit_opens_or_closes() {
        let pass = |key| {
            let f = field(key).unwrap();
            Edit::new(0, f, &Value::Text(String::new()))
        };
        let other = || Edit::new(0, field("user_data").unwrap(), &Value::Text("x".into()));
        let shown = |key| {
            let mut r = Reveal::default();
            r.view(Page::Device, Some(0), Some(&LinkState::Ready));
            r.toggle(key);
            r
        };
        for act in [Act::Close, Act::Start(other())] {
            let mut r = shown("bt_passcode");
            mask_on_edit(&mut r, &Some(pass("bt_passcode")), &Some(act));
            assert!(!r.shown("bt_passcode"));
        }
        let mut r = shown("setup_passcode");
        mask_on_edit(&mut r, &None, &Some(Act::Start(pass("setup_passcode"))));
        assert!(!r.shown("setup_passcode"), "its edit opens");
        let mut r = shown("setup_passcode");
        mask_on_edit(&mut r, &Some(other()), &Some(Act::Close));
        mask_on_edit(&mut r, &Some(pass("setup_passcode")), &Some(Act::Write));
        mask_on_edit(&mut r, &Some(pass("setup_passcode")), &None);
        assert!(r.shown("setup_passcode"), "not its edit closing, or no open / close");
    }

    #[test]
    fn clock_drift() {
        let now = 1_797_760_633;
        assert_eq!(drift((now - 1_577_808_000) as u32, now), 0);
        assert_eq!(drift((now - 1_577_808_000 + 5) as u32, now), 5, "the BMS is ahead");
        assert_eq!(drift((now - 1_577_808_000 - 90) as u32, now), -90, "the BMS is behind");
    }

    /// The vector's clock (raw 219952633) is 2026-12-20 09:57:13 UTC.
    #[test]
    fn clock_in_utc() {
        assert_eq!(utc(0), "1970-01-01 00:00:00");
        assert_eq!(utc(1_577_808_000), "2019-12-31 16:00:00");
        assert_eq!(utc(219_952_633 + 1_577_808_000), "2026-12-20 09:57:13");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00:00");
    }

    #[test]
    fn drift_in_words() {
        assert_eq!(drift_text(Lang::En, 0), "none");
        assert_eq!(drift_text(Lang::En, 5), "the BMS is ahead by 5 s");
        assert_eq!(drift_text(Lang::Uk, -90), "BMS відстає на 1 хв");
        assert_eq!(drift_text(Lang::Uk, 3 * 3600 + 120), "BMS поспішає на 3 год 2 хв");
    }
}
