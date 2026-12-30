//! The Device page: the device-info block (model, versions, serial, run time, power-on count,
//! manufacturing date, hardware option, max cells), the names and user data, the two passcodes
//! (masked; Show / Hide each) and the BMS's clock with its drift from this PC's. Every write goes
//! through the Settings page's edit row and send gate; the clock's Sync is the Service page's
//! `clock` command, confirmed as every command is.

use super::{Page, tell_us, waiting};
use super::edit::Edit;
use super::help;
use super::i18n::Lang;
use super::model::{older, value_of};
use super::service;
use super::settings::{
    self, Act, called, change, closed_note, editing, elsewhere_note, label, off, show_hide, small,
    unknown,
};
use super::theme::{GAP, Pal, bold, card, columns, note, row, value};
use eframe::egui::{self, RichText};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use jkpulse::fields::{CLOCK_EPOCH, FIELDS, Field, Value, command, field};
use jkpulse::frame::Frame;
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

/// Unix time `t` in `zone` as "YYYY-MM-DD hh:mm:ss UTC±h[:mm]": the offset in force at `t`,
/// the time shifted by it. Just "UTC" for no offset or no zone (the system did not tell).
pub fn local_in(t: i64, zone: Option<&TimeZone>) -> String {
    let at = |z: &TimeZone| Some(z.to_offset(Timestamp::from_second(t).ok()?).seconds());
    let offset = zone.and_then(at).unwrap_or(0);
    let (sign, a) = (if offset < 0 { '\u{2212}' } else { '+' }, offset.unsigned_abs());
    let name = match (a / 3600, a % 3600 / 60) {
        (0, 0) => "UTC".into(),
        (h, 0) => format!("UTC{sign}{h}"),
        (h, m) => format!("UTC{sign}{h}:{m:02}"),
    };
    format!("{} {name}", utc(t + i64::from(offset)))
}

/// `local_in` in this PC's time zone.
pub fn local(t: i64) -> String {
    local_in(t, TimeZone::try_system().ok().as_ref())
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

/// What every row of the page needs: the frames (the fields are all in the info one; there is no
/// settings one for an unknown protocol, and then nothing is edited), the device's name and
/// state, the window's edit and what the clicks asked for.
struct Cx<'a> {
    p: Pal,
    l: Lang,
    i: usize,
    s: Option<&'a Frame>,
    info: &'a Frame,
    /// The telemetry while it is fresh (`settings::fresh`).
    fresh: Option<&'a Frame>,
    name: &'a str,
    /// Why the open edit cannot go now (`settings::off`).
    off: Option<String>,
    /// Why no row starts an edit (`settings::lock`).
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
    edit.iter_mut().for_each(|e| settings::renew(hub, e));
    let d = &hub.devices[i];
    // Of an unknown protocol the info frame is all there is (a settings frame is an older link's).
    let unknown = unknown(d);
    let s = d.settings.as_ref().filter(|_| !unknown);
    let Some(info) = d.info.as_ref().filter(|_| unknown || s.is_some()) else {
        return waiting(ui, p, l, d);
    };
    // The clock as last read, and when; `None`: this BMS does not send it.
    let f = field("rtc").expect("in the table");
    let rtc = match (d.telemetry.as_ref(), d.telemetry_age()) {
        (Some(t), _) if !t.reports(f) => None,
        (Some(t), Some(age)) => match f.read(t) {
            Value::Num(raw) => Some(Some((raw as u32, age))),
            Value::Text(_) => Some(None),
        },
        _ => Some(None),
    };
    // No card for a clock that is neither sent nor can be set.
    let sent = d.telemetry.as_ref().is_some_and(|t| t.reports(f));
    let has_clock = sent || settings::closed(d).is_none();
    let ready = d.state == LinkState::Ready;
    let (off, lock) = (off(l, d, edit), settings::lock(l, d, i, edit));
    // The Clock card's Sync and the fields of the info frame that have a row.
    let here = |e: &Edit| {
        let mine = |f: &Field| NAMES.contains(&f.key) || f.secret || f.group == "Device";
        e.key == "clock" || e.field().is_some_and(mine)
    };
    closed_note(ui, p, l, d);
    elsewhere_note(ui, p, l, (d, i), edit, here);
    if unknown {
        tell_us(ui, p, l.t(
            "Please tell us about this BMS, with the model and the versions below:",
            "Напишіть нам про цю BMS, вказавши модель і версії, що нижче:",
        ));
        ui.add_space(GAP);
    }
    let mut cx = Cx {
        p,
        l,
        i,
        s,
        info,
        fresh: settings::fresh(d),
        name: d.found.name.as_str(),
        off,
        lock,
        ready,
        edit,
        reveal,
        act: None,
        toggle: None,
    };
    // The fields the BMS sends; a card with none is left out.
    let sent = |f: &&Field| info.reports(f);
    let names: Vec<&'static Field> =
        NAMES.into_iter().map(|k| field(k).expect("in the table")).filter(sent).collect();
    let secret: Vec<&'static Field> = FIELDS.iter().filter(|f| f.secret).filter(sent).collect();
    let about: Vec<&'static Field> = FIELDS
        .iter()
        .filter(|f| f.group == "Device" && !f.secret && f.key != "bt_name")
        .filter(sent)
        .collect();
    let add = |ui: &mut egui::Ui, k: usize| {
        if k == 0 {
            if !names.is_empty() {
                card(ui, p, |ui| {
                    title(ui, p, l.t("Names", "Назви"));
                    for (n, &f) in names.iter().enumerate() {
                        editable(ui, &mut cx, f, n + 1 == names.len());
                    }
                });
                ui.add_space(GAP);
            }
            if !secret.is_empty() {
                card(ui, p, |ui| {
                    title(ui, p, l.t("Passcodes", "Паролі"));
                    let why = l.t(
                        "The BMS does not check them: only the JK app asks for them",
                        "BMS їх не перевіряє: їх питає лише застосунок JK",
                    );
                    note(ui, p, why, 12.5);
                    ui.add_space(4.0);
                    for (n, &f) in secret.iter().enumerate() {
                        editable(ui, &mut cx, f, n + 1 == secret.len());
                    }
                });
            }
            if let Some(s) = s.filter(|_| has_clock) {
                ui.add_space(GAP);
                card(ui, p, |ui| clock(ui, &mut cx, s, rtc));
            }
        } else {
            card(ui, p, |ui| {
                title(ui, p, l.t("About the device", "Про пристрій"));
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
    let down = (!cx.ready).then(|| l.t("The device is not connected", "Пристрій не підключено"));
    match cx.edit.as_mut().filter(|e| e.key == f.key && e.device == i).zip(cx.s) {
        Some((e, s)) => {
            let mut on = shown;
            let reveal = f.secret.then_some((&mut on, down));
            editing(ui, p, l, e, (s, cx.info, cx.name), cx.off.as_deref(), reveal, &mut cx.act);
            if on != shown {
                cx.toggle = Some(f.key);
            }
            ui.add_space(6.0);
        }
        None => help::row(ui, p, l, &label(l, f), f.key, last, |ui| {
            let (name, lock) = (label(l, f), cx.lock.as_deref());
            if f.write.is_some() && change(ui, p, l, &name, lock) {
                cx.act = Some(Act::Start(Edit::new(i, f, &f.read(cx.info))));
            }
            let t = show_hide(l, shown);
            let see = format!("{t}: {name}");
            if f.secret && called(ui, &see, |ui| small(ui, p, t, down)) {
                cx.toggle = Some(f.key);
            }
            let mut v = shown_value(l, f, cx.info, shown);
            // The model names an older protocol, as the Overview's line does.
            if let Some(old) = older(cx.info).filter(|_| f.key == "model") {
                v += &format!("  ·  {old}");
            }
            value(ui, p, v);
        }),
    }
}

/// The BMS's clock and this PC's, both in this PC's time zone, the drift between them (from
/// the last telemetry, as it came: it does not grow while the link is down; `rtc` `None`: the BMS
/// does not send its clock, so this PC's alone) and Sync: the `clock` command, now (no value to
/// type here).
fn clock(ui: &mut egui::Ui, cx: &mut Cx, s: &Frame, rtc: Option<Option<(u32, Duration)>>) {
    let (p, l, i) = (cx.p, cx.l, cx.i);
    ui.label(RichText::new(l.t("Clock", "Годинник")).size(16.0).family(bold()).color(p.text));
    let now = crate::unix_now();
    let pc = |ui: &mut egui::Ui, last| {
        row(ui, p, l.t("This PC", "Цей ПК"), last, |ui| {
            value(ui, p, local(now as i64));
        });
    };
    if let Some(rtc) = rtc {
        let base = l.t(
            "The BMS keeps its time in UTC+8; here it is shown in this PC's time zone",
            "BMS зберігає час за UTC+8; тут його показано в часовому поясі цього ПК",
        );
        note(ui, p, base, 12.5);
        ui.add_space(4.0);
        let drift = rtc.map(|(raw, age)| drift(raw, (now - age.as_secs_f64()).round() as i64));
        let bms = drift.map_or_else(|| "—".into(), |d| local(now as i64 + d));
        help::row(ui, p, l, l.t("BMS", "BMS"), "rtc", false, |ui| {
            value(ui, p, bms);
        });
        pc(ui, false);
        row(ui, p, l.t("Drift", "Розбіжність"), true, |ui| {
            value(ui, p, drift.map_or_else(|| "—".into(), |d| drift_text(l, d)));
        });
    } else {
        ui.add_space(4.0);
        pc(ui, true);
    }
    ui.ctx().request_repaint_after(Duration::from_secs(1));
    ui.add_space(6.0);
    let sync = command("clock").expect("in the table");
    match cx.edit.as_mut().filter(|e| e.key == sync.key && e.device == i) {
        Some(e) => {
            let (frames, off) = ((s, cx.info, cx.name, cx.fresh), cx.off.as_deref());
            service::command(ui, p, l, e, frames, off, service::Input::Now, &mut cx.act)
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

    /// Kyiv's zone by its POSIX rule, so the test does not depend on this machine's zone.
    const KYIV: &str = "EET-2EEST,M3.5.0/3,M10.5.0/4";

    #[test]
    fn local_in_a_fixed_zone() {
        let kyiv = TimeZone::posix(KYIV).expect("a POSIX zone");
        // 2026-12-30 15:14:19 UTC, standard time.
        assert_eq!(local_in(1_798_643_659, Some(&kyiv)), "2026-12-30 17:14:19 UTC+2");
        // 2026-07-15 12:00:00 UTC, daylight time.
        assert_eq!(local_in(1_784_116_800, Some(&kyiv)), "2026-07-15 15:00:00 UTC+3");
        let ist = TimeZone::posix("IST-5:30").expect("a POSIX zone");
        assert_eq!(local_in(1_798_643_659, Some(&ist)), "2026-12-30 20:44:19 UTC+5:30");
        let west = TimeZone::posix("NMT3:30").expect("a POSIX zone");
        assert_eq!(local_in(1_798_643_659, Some(&west)), "2026-12-30 11:44:19 UTC\u{2212}3:30");
        let zero = TimeZone::posix("UTC0").expect("a POSIX zone");
        assert_eq!(local_in(1_798_643_659, Some(&zero)), "2026-12-30 15:14:19 UTC");
        assert_eq!(local_in(1_798_643_659, None), "2026-12-30 15:14:19 UTC");
    }

    /// A clock of u32::MAX seconds: no panic, in a fixed zone and in this PC's.
    #[test]
    fn local_of_the_largest_clock() {
        let kyiv = TimeZone::posix(KYIV).expect("a POSIX zone");
        let t = u32::MAX as i64 + CLOCK_EPOCH as i64;
        assert!(!local_in(t, Some(&kyiv)).is_empty());
        assert!(!local(t).is_empty());
    }

    #[test]
    fn drift_in_words() {
        assert_eq!(drift_text(Lang::En, 0), "none");
        assert_eq!(drift_text(Lang::En, 5), "the BMS is ahead by 5 s");
        assert_eq!(drift_text(Lang::Uk, -90), "BMS відстає на 1 хв");
        assert_eq!(drift_text(Lang::Uk, 3 * 3600 + 120), "BMS поспішає на 3 год 2 хв");
    }
}

#[cfg(all(test, debug_assertions))]
mod demo_tests {
    use super::*;
    use crate::gui::testing::*;

    /// The Device page: a Clock card where the clock is sent or can be set (11.17 only sets it),
    /// none on a BMS that does neither; the address to write to for an unknown protocol only.
    #[test]
    fn the_device_page_has_no_dead_clock() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (name, hub, clock, address) in [
            ("19.30", demo_hub(), true, false),
            ("32S 11.17", vector_hub!("v11.17"), true, false),
            ("24S 10.07", vector_hub!("jk02_24s-10.07"), false, false),
            ("JK04 8.0", balancer_hub(), false, false),
            ("unknown", unknown_hub(), false, true),
        ] {
            let mut app = App::with(Lang::En, Page::Device, hub, Some(0));
            let all = drawn(&ctx, &mut app);
            assert_eq!(all.lines().any(|t| t == "Clock"), clock, "{name}: {all}");
            assert_eq!(all.lines().any(|t| t == "This PC"), clock, "{name}: {all}");
            assert_eq!(all.contains(ISSUES), address, "{name}: {all}");
        }
    }

    /// The Device page never draws a passcode unless its Show is on: not the stored ones (the
    /// vector's dummies "1111" and "222222" in the Info frame), not one being typed.
    #[test]
    fn device_page_draws_no_passcode_unless_shown() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (key, lang) in [("bt_passcode", Lang::En), ("setup_passcode", Lang::Uk)] {
            let mut app = App::with(lang, Page::Device, demo_hub(), Some(0));
            for _ in 0..2 {
                let all = drawn(&ctx, &mut app);
                assert!(!all.contains("1111") && !all.contains("222222"), "{all}");
            }
            app.edit = Some(demo_edit(key, "4321"));
            for _ in 0..2 {
                let all = drawn(&ctx, &mut app);
                assert!(!all.contains("1111") && !all.contains("222222"), "{all}");
                assert!(!all.contains("4321"), "typed, masked: {all}");
            }
            app.edit = None;
            app.reveal.toggle("bt_passcode");
            let all = drawn(&ctx, &mut app);
            assert!(all.lines().any(|t| t == "1111"), "Show: the row's value: {all}");
            assert!(!all.contains("222222"), "the other stays masked");
        }
    }

    /// The Device page's Sync sends this PC's time: it has no value to type, and a value typed
    /// for the clock elsewhere (the Service page) is not what it sends.
    #[test]
    fn sync_sends_now() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Device, demo_hub(), Some(0));
        app.edit = Some(demo_cmd("clock", "1797760633", &demo_found().name));
        let all = drawn(&ctx, &mut app);
        assert!(all.contains("Set the clock") && !all.contains("1797760633"), "{all}");
        let e = app.edit.as_mut().unwrap();
        assert_eq!(e.text, "", "Sync's value is now");
        settings::write(&mut app.hub, e);
        let sent = app.hub.devices[0].last_sent.take().expect("sent");
        let raw = u32::from_le_bytes(sent.bytes()[6..10].try_into().unwrap()) as f64;
        let now = crate::unix_now() - jkpulse::fields::CLOCK_EPOCH;
        assert!((raw - now).abs() < 2.0, "{raw} for {now}");
    }

    /// The drift is counted from when the telemetry came, a night asleep included, in which only
    /// the wall clock moved.
    #[test]
    fn the_drift_counts_a_night_asleep() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Device, demo_hub(), Some(0));
        let night = Duration::from_secs(8 * 3600);
        let came = crate::unix_now() - night.as_secs_f64();
        let mut t = *TELEMETRY;
        let rtc = (came - CLOCK_EPOCH + 42.5) as u32;
        poke(&mut t, "rtc", &rtc.to_le_bytes());
        let d = &mut app.hub.devices[0];
        d.telemetry = Some(t.into());
        d.telemetry_at = Some(Came { wall: Came::ago(night).wall, ..Came::now() });
        let all = drawn(&ctx, &mut app);
        let ahead = |s: u32| all.contains(&format!("the BMS is ahead by {s} s"));
        assert!((41..=43).any(ahead), "{all}");
    }

    /// `logic` (it also runs while the window is hidden) masks a shown passcode when the link
    /// drops or the device is disconnected.
    #[test]
    fn passcodes_masked_on_a_drop_while_hidden() {
        let ctx = egui::Context::default();
        let mut frame = eframe::Frame::_new_kittest();
        let input = egui::RawInput::default();
        let mut app = App::with(Lang::En, Page::Device, demo_hub(), Some(0));
        let mut logic = |app: &mut App| {
            let _ = ctx.run_logic(&input, |ctx| app.logic(ctx, &mut frame));
        };
        let (reason, retry_at) = (String::new(), Instant::now());
        for down in [LinkState::Lost { reason, retry_at }, LinkState::Off] {
            app.hub.devices[0].state = LinkState::Ready;
            logic(&mut app);
            app.reveal.toggle("bt_passcode");
            logic(&mut app);
            assert!(app.reveal.shown("bt_passcode"), "shown while up");
            app.hub.devices[0].state = down.clone();
            logic(&mut app);
            assert!(!app.reveal.shown("bt_passcode"), "{down:?}");
        }
    }

    /// Each button of the page says its row to a screen reader, on every kind of BMS.
    #[test]
    fn a_button_says_its_row() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for lang in [Lang::En, Lang::Uk] {
            let others = older_hubs().into_iter().chain([("unknown", unknown_hub())]);
            for (what, hub) in others.chain([("the usual", demo_hub())]) {
                let mut app = App::with(lang, Page::Device, hub, Some(0));
                each_control_has_its_name(&ctx, &mut app, what);
            }
        }
        let mut app = App::with(Lang::En, Page::Device, demo_hub(), Some(0));
        let key = |k| label(Lang::En, field(k).expect("in the table"));
        let (name, pass) = (key("bt_name"), key("bt_passcode"));
        let all = controls(&tree(&ctx, &mut app));
        for want in [format!("Edit: {name}"), format!("Edit: {pass}"), format!("Show: {pass}")] {
            assert!(all.contains(&want), "{want}: {all:?}");
        }
    }
}
