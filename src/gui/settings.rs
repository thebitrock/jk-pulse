//! The Settings page: the fields of the settings and device-info blocks by group, in the app's
//! order, those the BMS sends; each row its value and "Edit". The row being edited (the approved
//! mock-up's): the input, was → becomes, the firmware range, the warnings, the Careful
//! consequence, the tick or the name, Cancel / Write; after Write, the BMS's answer and the value
//! read back in words.
//!
//! The edit row, the window's lock and the send-time gate are shared with the Device and
//! Service pages: every write and command of the window goes through `apply` and `write`.

use super::edit::{Check, Edit, Stage, plain};
use super::help;
use super::i18n::Lang;
use super::model::{sent, value_of};
use super::waiting;
use super::theme::{self, Pal, bold, card, note, primary, tab, value};
use eframe::egui::{
    self, Align, Align2, Color32, Frame, Key, Layout, Margin, Modifiers, RichText, Stroke,
    UiBuilder, vec2,
};
use jkpulse::fields::{Block, Enc, FIELDS, Field, Guard, Kind, Place, Value, field};
use jkpulse::frame::{self, AckStatus, read_settings};
use jkpulse::guard::{Closed, Missing, speaks_ours};
use jkpulse::hub::{Came, Device, Hub, LinkState, WriteState};
use jkpulse::proto::{Protocol, Unknown};
use jkpulse::values::Words;
use std::time::Duration;

/// Settings younger than this are not read again when the page or an edit opens.
const FRESH: Duration = Duration::from_secs(10);

/// Whether opening the page or an edit reads the settings again (spec 4: once when it is opened):
/// the device Ready, no request of the window waiting for its answer, its last settings
/// frame older than 10 s (or none).
pub fn should_reread(
    state: &LinkState,
    write_pending: bool,
    settings_age: Option<Duration>,
) -> bool {
    *state == LinkState::Ready && !write_pending && settings_age.is_none_or(|a| a > FRESH)
}

/// The page was opened on device `i`: one 0x96 if its settings are old.
pub fn opened(hub: &mut Hub, i: usize) {
    if let Some(d) = hub.devices.get(i).filter(|d| !unknown(d)) {
        let age = d.settings_age();
        reread(hub, i, age);
    }
}

/// One 0x96 to device `i` if `should_reread` says so of a frame that is `age` old.
fn reread(hub: &mut Hub, i: usize, age: Option<Duration>) {
    let Some(d) = hub.devices.get(i) else { return };
    let pending = matches!(d.write, Some(WriteState::Sent { .. }));
    if should_reread(&d.state, pending, age) {
        let _ = hub.send(i, read_settings());
    }
}

/// The groups of this page in the app's order: those with fields outside the telemetry, but
/// the Device group (its own page: the passcodes).
pub fn groups() -> impl Iterator<Item = &'static str> {
    jkpulse::fields::settings_groups()
}

/// What came since for the open edit: whether its device has a link, whether the read-back is over
/// (a value it brought has ended the wait for it: `App::feed`), the field's value now, and,
/// while Write waits for nothing else, how old the settings are if they were old when it was
/// opened (`apply`) and the read asked for then brought no newer ones. Before the edit is drawn
/// and before it is sent.
pub(super) fn renew(hub: &Hub, e: &mut Edit) {
    let Some(d) = hub.devices.get(e.device) else { return };
    e.down = d.state != LinkState::Ready;
    e.unread = d.ended == Some(read_settings().code());
    let (Some(f), Some(s), Some(info)) = (e.field(), d.settings.as_ref(), d.info.as_ref()) else {
        return;
    };
    let waits = e.down || matches!(d.write, Some(WriteState::Sent { .. }));
    let since = e.since.filter(|&(no, _)| !waits && last(d, f).0 <= no);
    e.renew(f.read(frame_of(f, s, info)), since.map(|(_, came)| came.age(Came::now())));
}

/// The last frame that has `f`, the settings or the info: its count (`Device::frame_no`) and when
/// it came. A 0x96 brings both, and either may be lost.
fn last(d: &Device, f: &Field) -> (u64, Option<Came>) {
    if f.block == Block::Info { (d.frame_no[2], d.info_at) } else { (d.frame_no[0], d.settings_at) }
}

/// What a click asks for, done once the page is drawn (`apply`).
pub(super) enum Act {
    /// Open this edit (of a field or a command).
    Start(Edit),
    /// Cancel, or Close once sent.
    Close,
    Write,
    ReadBack,
}

/// The window's one edit, if it locks device `i`: sent, it stays until the user closes its
/// result, and no other row of any page starts one meanwhile.
pub(super) fn locked(edit: &Option<Edit>, i: usize) -> Option<&Edit> {
    edit.as_ref().filter(|e| e.device == i && e.stage != Stage::Editing)
}

/// What a button the lock turns off says on hover: what to close first.
pub(super) fn lock_text(l: Lang, e: &Edit) -> String {
    let write = ("First close the write of", "Спершу закрийте запис");
    of_edit(l, e, write, ("First close the command", "Спершу закрийте команду"))
}

/// What is said of a field's edit (`write`) or of a command's, and its row.
fn of_edit(l: Lang, e: &Edit, write: (&str, &str), command: (&str, &str)) -> String {
    match (e.field(), e.command()) {
        (Some(f), _) => format!("{}: {}", l.t(write.0, write.1), label(l, f)),
        (_, Some(c)) => {
            format!("{}: {}", l.t(command.0, command.1), l.t(c.label.0, c.label.1))
        }
        _ => String::new(),
    }
}

/// What device `d` speaks: as its link told it, else as its last info frame did (a new link has
/// not told it yet, and the pages still show the last frames).
fn spoken(d: &Device) -> Option<Result<Protocol, Unknown>> {
    d.protocol.or_else(|| d.info.as_ref()?.protocol())
}

/// Whether `d`'s protocol is told and is none JK Pulse knows: it has an info frame only.
pub(super) fn unknown(d: &Device) -> bool {
    matches!(spoken(d), Some(Err(_)))
}

/// Why nothing at all is written to `d` (the library's lock, `guard::speaks_ours`); `None`: it
/// speaks JK02_32S.
pub(super) fn closed(d: &Device) -> Option<Closed> {
    // Any write would do: the request is only asked about, never sent.
    let f = field("balance_trigger_delta")?;
    let probe = f.request(&Value::Num(0.01)).expect("in its range");
    speaks_ours(&probe, spoken(d)).err()
}

/// Why the edit `e`, not sent yet, cannot be sent to `d`: nothing is written to it, or it does
/// not send the field (`guard::writable`, which `Hub::send` asks; without a word there).
fn refused(d: &Device, e: &Edit) -> Option<Closed> {
    if e.stage != Stage::Editing {
        return None;
    }
    let unsent = |f: &Field| {
        let frame = if f.block == Block::Info { &d.info } else { &d.settings };
        !frame.as_ref().is_some_and(|x| x.reports(f))
    };
    closed(d).or_else(|| e.field().filter(|&f| unsent(f)).map(|_| Closed::NotReported))
}

/// Why the open edit's Write, Run or Read back cannot go now: what refuses it, else `busy`.
pub(super) fn off(l: Lang, d: &Device, e: &Option<Edit>) -> Option<String> {
    let why = e.as_ref().and_then(|e| refused(d, e)).map(|c| c.text(l == Lang::Uk));
    why.or_else(|| busy(l, d).map(Into::into))
}

/// Why no row of a page of device `i` starts a write or a command, for the hover of its
/// buttons: nothing is written to the device, else the window's sent edit is still open.
pub(super) fn lock(l: Lang, d: &Device, i: usize, edit: &Option<Edit>) -> Option<String> {
    let closed = closed(d).map(|c| c.text(l == Lang::Uk));
    closed.or_else(|| locked(edit, i).map(|e| lock_text(l, e)))
}

/// Above a page with buttons: why they are all off, once (each says it on hover).
pub(super) fn closed_note(ui: &mut egui::Ui, p: Pal, l: Lang, d: &Device) {
    if let Some(c) = closed(d) {
        boxed(ui, c.text(l == Lang::Uk), p.warn, p.warn_bg);
        ui.add_space(theme::GAP);
    }
}

/// Above the cards of a page of device `i` that does not have the sent edit's row (`here`): why
/// its buttons are off. Where the row is, `result` says it; a device that is only read has
/// `closed_note`.
pub(super) fn elsewhere_note(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    (d, i): (&Device, usize),
    edit: &Option<Edit>,
    here: impl Fn(&Edit) -> bool,
) {
    if let Some(e) = locked(edit, i).filter(|e| closed(d).is_none() && !here(e)) {
        let one = l.t("One change at a time.", "Лише одна зміна за раз.");
        boxed(ui, format!("{one} {}.", lock_text(l, e)), p.muted, p.card);
        ui.add_space(theme::GAP);
    }
}

/// Does what a page's click asked for on device `i`. An edit of a field whose frame is old reads it
/// again, as opening the page does (`opened`): Write waits for the answer (`busy`).
pub(super) fn apply(hub: &mut Hub, i: usize, edit: &mut Option<Edit>, act: Option<Act>) {
    match act {
        Some(Act::Start(mut e)) if locked(edit, i).is_none() => {
            let d = hub.devices.get(i).filter(|d| refused(d, &e).is_none());
            let Some(d) = d else { return };
            if let Some(f) = e.field() {
                let (no, came) = last(d, f);
                let age = came.map(|c| c.age(Came::now()));
                e.since = came.filter(|_| age.is_some_and(|a| a > FRESH)).map(|c| (no, c));
                reread(hub, i, age);
            }
            *edit = Some(e);
        }
        Some(Act::Close) => *edit = None,
        Some(Act::Write) => {
            if let Some(e) = edit {
                write(hub, e);
            }
        }
        Some(Act::ReadBack) => {
            // A read, not a write: the frames it brings come after the answer, so the edit
            // takes them as its read-back.
            let _ = hub.send(i, read_settings());
        }
        Some(Act::Start(_)) | None => {}
    }
}

/// Why Write and Read back cannot go now.
pub(super) fn busy(l: Lang, d: &Device) -> Option<&'static str> {
    match (&d.state, d.write) {
        (LinkState::Ready, Some(WriteState::Sent { .. })) => {
            Some(l.t("A request is still waiting for its answer", "Запит ще чекає на відповідь"))
        }
        (LinkState::Ready, _) => None,
        _ => Some(l.t("The device is not connected", "Пристрій не підключено")),
    }
}

/// `d`'s telemetry while it is fresh (the link up, `Device::fresh`) and not from before an
/// emergency command: what a command is judged by (`Edit::check`) and the present readings a
/// calibration replaces.
pub(super) fn fresh(d: &Device) -> Option<&frame::Frame> {
    let fresh = d.state == LinkState::Ready && d.fresh() && !before_emergency(d);
    d.telemetry.as_ref().filter(|_| fresh)
}

/// Whether the last request to `d` was a 0x6B and no telemetry has come since its answer (or since
/// the link dropped): the time left is from before it, and tells neither what it did nor which way
/// the next one goes.
pub(super) fn before_emergency(d: &Device) -> bool {
    use WriteState::{Answered, Lost, NoAnswer, Sent};
    match d.write {
        Some(Sent { code: 0x6B }) => true,
        Some(Answered { code: 0x6B, .. } | NoAnswer { code: 0x6B } | Lost { code: 0x6B }) => {
            d.frame_no[1] <= d.answer_no
        }
        _ => false,
    }
}

/// The emergency start's time left from `fresh` telemetry, if the BMS sends it; `None` otherwise:
/// 0x6B's direction then cannot be told (`guard::toggle_ok`).
pub(super) fn time_left(d: &Device) -> Option<f64> {
    sent(fresh(d)?, "emergency_time_left")
}

pub(super) fn frame_of<'a>(
    f: &Field,
    settings: &'a frame::Frame,
    info: &'a frame::Frame,
) -> &'a frame::Frame {
    if f.block == Block::Info { info } else { settings }
}

/// The label; a wire resistance's with its cell number.
pub(super) fn label(l: Lang, f: &Field) -> String {
    let base = l.t(f.label.0, f.label.1);
    match f.key.strip_prefix("wire_resistance_") {
        Some(n) => format!("{base} {}", n.trim_start_matches('0')),
        None => base.into(),
    }
}

/// `v` with the field's decimals and unit, in this language; a code in words (`Field::text`); a
/// passcode masked.
pub(super) fn shown(l: Lang, f: &Field, v: &Value) -> String {
    match v {
        _ if f.secret => "••••••".into(),
        Value::Text(s) if s.is_empty() => "—".into(),
        Value::Text(s) => s.clone(),
        &Value::Num(n) if f.words().is_some() => f.text(n, l == Lang::Uk).unwrap_or_default(),
        Value::Num(_) if f.unit.is_empty() => l.shown(&plain(f, v), ""),
        Value::Num(_) => l.shown(&format!("{} {}", plain(f, v), f.unit), f.unit),
    }
}

/// A bitmap of the protocols a port allows: read for its protocol's list (`Field::choices`),
/// no row of its own.
fn bitmap(f: &Field) -> bool {
    let reads = |g: &Field| match g.coded {
        Some(Words::Names { enabled: Some(k), .. }) => k == f.key,
        _ => false,
    };
    FIELDS.iter().any(reads)
}

/// Wire resistances only of the cells there are: past them a write once switched both MOS off.
/// The protocol bitmaps not at all.
fn listed(f: &Field, settings: &[u8; 300]) -> bool {
    let cells = field("cell_count").map(|c| c.read(settings));
    match (f.key.strip_prefix("wire_resistance_"), cells) {
        _ if bitmap(f) => false,
        (None, _) => true,
        (Some(n), Some(Value::Num(c))) => n.parse::<f64>().is_ok_and(|n| n <= c),
        _ => false,
    }
}

/// Sends `e`'s write or command if it may go: its check passes (the send-time gate: the
/// button's state may be a frame old) and the hub takes it. Never twice: a sent edit is past
/// `Editing`, and only a new edit writes again.
pub fn write(hub: &mut Hub, e: &mut Edit) {
    renew(hub, e);
    let Some(d) = hub.devices.get(e.device) else { return };
    let (Some(s), Some(info)) = (d.settings.as_ref(), d.info.as_ref()) else { return };
    let c = e.check(s, info, &d.found.name, fresh(d));
    let (true, Ok(v)) = (c.can_write, &c.value) else { return };
    let Ok(req) = e.request(v.as_ref()) else { return };
    let before = e.field().map(|f| f.read(frame_of(f, s, info)));
    if hub.send(e.device, req).is_ok() {
        e.sent(req.code(), before);
    }
}

/// The orders a group's settings must keep, a line each, of those this BMS sends.
fn rules(l: Lang, group: &str, settings: &frame::Frame) -> Vec<String> {
    let line = |rule: Vec<Place>| {
        let what = if rule.len() > 2 { l.t("Chain", "Ланцюжок") } else { l.t("Rule", "Правило") };
        let names: Vec<&str> = rule.iter().map(|&(_, (en, uk))| l.t(en, uk)).collect();
        format!("{what}: {}", names.join(" < "))
    };
    jkpulse::fields::rules(group, settings).into_iter().map(line).collect()
}

/// The page for device `i`; `edit` is the window's one edit, `group` the group shown (the first
/// one there is when this BMS sends nothing of it).
pub fn show(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    hub: &mut Hub,
    i: usize,
    edit: &mut Option<Edit>,
    group: &mut &'static str,
) {
    edit.iter_mut().for_each(|e| renew(hub, e));
    let d = &hub.devices[i];
    let (Some(s), Some(info)) = (d.settings.as_ref(), d.info.as_ref()) else {
        return waiting(ui, p, l, d);
    };
    let name = d.found.name.as_str();
    let (off, lock) = (off(l, d, edit), lock(l, d, i, edit));
    // The edit's own row even if no longer listed (a lower cell count): it is closed there.
    let open = |f: &Field| edit.as_ref().is_some_and(|e| e.key == f.key && e.device == i);
    let row = |f: &Field| listed(f, s) && frame_of(f, s, info).reports(f) || open(f);
    let rows_of = |g: &str| -> Vec<&'static Field> {
        FIELDS.iter().filter(|f| f.group == g && row(f)).collect()
    };
    let there: Vec<&'static str> = groups().filter(|g| !rows_of(g).is_empty()).collect();
    let mut now = *group;
    if !there.contains(&now) {
        now = there.first().copied().unwrap_or(now);
    }
    closed_note(ui, p, l, d);
    ui.horizontal_wrapped(|ui| {
        for g in there {
            if tab(ui, p, l.group(g), now == g, 14.0, 30.0) {
                (*group, now) = (g, g);
            }
        }
    });
    ui.add_space(12.0);
    let rows = rows_of(now);
    // Under the tabs: they keep their place and the focus.
    elsewhere_note(ui, p, l, (d, i), edit, |e| rows.iter().any(|f| f.key == e.key));
    let mut act = None;
    card(ui, p, |ui| {
        ui.label(RichText::new(l.group(now)).size(16.0).family(bold()).color(p.text));
        for rule in rules(l, now, s) {
            note(ui, p, rule, 12.5);
        }
        ui.add_space(6.0);
        for (n, &f) in rows.iter().enumerate() {
            match edit.as_mut().filter(|e| e.key == f.key && e.device == i) {
                Some(e) => {
                    editing(ui, p, l, e, (s, info, name), off.as_deref(), None, &mut act);
                    ui.add_space(6.0);
                }
                None => help::row(ui, p, l, &label(l, f), f.key, n + 1 == rows.len(), |ui| {
                    if f.write.is_some() && change(ui, p, l, &label(l, f), lock.as_deref()) {
                        act = Some(Act::Start(Edit::new(i, f, &f.read(frame_of(f, s, info)))));
                    }
                    let frame = frame_of(f, s, info);
                    let r = value(ui, p, value_of(l, f, frame));
                    // Protocol 21 in full on hover (its name is short).
                    if let Some((en, uk)) = match f.read(frame) {
                        Value::Num(n) => f.note(n),
                        Value::Text(_) => None,
                    } {
                        r.on_hover_text(l.t(en, uk));
                    }
                }),
            }
        }
    });
    apply(hub, i, edit, act);
}

/// A row's small bordered button (Edit, Show); off while `off` says why (on hover); true when
/// clicked.
pub(super) fn small(ui: &mut egui::Ui, p: Pal, text: &str, off: Option<&str>) -> bool {
    let t = RichText::new(text).size(13.5).color(p.accent);
    let b = egui::Button::new(t).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, p.border));
    let r = ui.add_enabled(off.is_none(), b.corner_radius(theme::R_SMALL));
    theme::outline(ui, p, &r, theme::R_SMALL);
    match off {
        Some(why) => r.on_disabled_hover_text(why).clicked(),
        None => r.clicked(),
    }
}

/// `add`, whose first widget a screen reader names `name`: a button that repeats on the page says
/// its row ("Connect: JK-TEST"), a field its label.
pub(super) fn called<R>(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let id = ui.next_auto_id();
    let r = add(ui);
    ui.ctx().accesskit_node_builder(id, |n| n.set_label(name));
    r
}

/// The "Edit" button of row `name`, off while the window's sent edit (`lock`, its words) is open;
/// true when clicked.
pub(super) fn change(ui: &mut egui::Ui, p: Pal, l: Lang, name: &str, lock: Option<&str>) -> bool {
    let t = l.t("Edit", "Змінити");
    called(ui, &format!("{t}: {name}"), |ui| small(ui, p, t, lock))
}

/// `text` in a coloured box as a live region: a screen reader reads it out when it comes and
/// when its `name` changes. `b`: where it stands.
pub(super) fn status(
    ui: &mut egui::Ui,
    b: UiBuilder,
    name: String,
    text: String,
    (fg, bg): (Color32, Color32),
) {
    use egui::accesskit::{Live, Role};
    ui.scope_builder(b.accessibility_role(Role::Status).accessibility_label(name), |ui| {
        let live = |ui: &egui::Ui, id, live| {
            ui.ctx().accesskit_node_builder(id, |n| n.set_live(live));
        };
        live(ui, ui.unique_id(), Live::Polite);
        let r = boxed(ui, text, fg, bg);
        // It would take the region's from its parent.
        live(ui, r.id, Live::Off);
    });
}

/// The stage of a sent edit in words, read out (`status`), and why the page's other buttons are
/// off until it is closed.
pub(super) fn result(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    text: String,
    colours: (Color32, Color32),
) {
    status(ui, UiBuilder::new(), text.clone(), text, colours);
    let waits = l.t(
        "Nothing else can be changed until this is closed.",
        "Поки це не закрито, нічого іншого змінити не можна.",
    );
    note(ui, p, waits, 13.0);
}

/// The Close of `e`'s result, told from the window's own by its name; true when clicked.
pub(super) fn close(ui: &mut egui::Ui, p: Pal, l: Lang, e: &Edit) -> bool {
    let write = ("Close the edit", "Закрити запис");
    let name = of_edit(l, e, write, ("Close the command", "Закрити команду"));
    called(ui, &name, |ui| button(ui, p, l.t("Close", "Закрити")))
}

/// A line in a coloured box, radius 8 (a warning, a stage).
pub(super) fn boxed(
    ui: &mut egui::Ui,
    text: String,
    fg: Color32,
    bg: Color32,
) -> egui::Response {
    let fill = Frame::new().fill(bg).corner_radius(theme::R_BUTTON);
    let label = |ui: &mut egui::Ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).size(13.5).color(fg))
    };
    fill.inner_margin(Margin::symmetric(10, 6)).show(ui, label).inner
}

/// The row being edited, in the page's background colour. `reveal`: the Device page's Show of
/// this passcode and why it cannot be pressed now (a Show / Hide button by the input, off while
/// the link is down as the row's own; the input masked unless shown).
#[allow(clippy::too_many_arguments)]
pub(super) fn editing(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    e: &mut Edit,
    (s, info, name): (&frame::Frame, &frame::Frame, &str),
    busy: Option<&str>,
    reveal: Option<(&mut bool, Option<&str>)>,
    act: &mut Option<Act>,
) {
    let Some(f) = e.field() else { return };
    // A field's check reads no telemetry.
    let c = e.check(s, info, name, None);
    let was = f.read(frame_of(f, s, info));
    // A switch or a list is chosen, never typed. The value chosen stays in the list when a
    // newer info frame no longer offers it (its warning says so), so it is never unselected.
    let mut choices = match was {
        Value::Num(n) => f.choices(info, n),
        Value::Text(_) => vec![],
    };
    if let (false, Ok(Value::Num(n))) = (choices.is_empty(), f.parse(&e.text)) {
        if !choices.iter().any(|c| c.0 as f64 == n) {
            choices.push((n as u32, false));
            choices.sort_unstable();
        }
    }
    let switch = matches!(f.words(), Some(Words::Switch | Words::YesNo));
    let panel = Frame::new().fill(p.bg).corner_radius(theme::R_BUTTON);
    panel.inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(label(l, f)).size(14.5).family(bold()).color(p.text));
            help::button(ui, p, l, f.key);
            if e.stage != Stage::Editing {
                // What was written, in every stage after it.
                let new = f.parse(&e.text).map_or_else(|_| "?".into(), |v| shown(l, f, &v));
                ui.label(RichText::new(format!("→ {new}")).size(14.5).color(p.muted));
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !choices.is_empty() {
                    if switch {
                        // Right to left: the last first, so they read Off, On.
                        choose(ui, p, l, e, f, choices.iter().rev());
                    }
                    return;
                }
                ui.label(RichText::new(l.unit(f.unit)).size(14.5).color(p.muted));
                let mut masked = f.secret;
                if let Some((on, off)) = reveal.filter(|_| f.secret) {
                    let t = show_hide(l, *on);
                    let see = format!("{t}: {}", label(l, f));
                    if called(ui, &see, |ui| small(ui, p, t, off)) {
                        *on = !*on;
                    }
                    masked = !*on;
                }
                // Narrower in a narrow column, never over the label.
                let w = if let Kind::Text(_) = f.kind { 180.0 } else { 90.0 };
                let w = f32::min(w, ui.available_width()).max(60.0);
                let input = egui::TextEdit::singleline(&mut e.text).password(masked);
                let r = ui.add_sized(vec2(w, 30.0), input.align(Align2::LEFT_CENTER));
                if r.accessible_name(label(l, f)).changed() {
                    e.typed();
                }
            });
        });
        if e.stage == Stage::Editing {
            if !switch && !choices.is_empty() {
                choose(ui, p, l, e, f, choices.iter());
                if choices.iter().all(|c| !c.1) {
                    let none = l.t(
                        "This BMS allows no other value here",
                        "Інших значень ця BMS тут не дозволяє",
                    );
                    note(ui, p, none, 13.5);
                }
                // Protocol 21 in full (its name is short).
                for (en, uk) in choices.iter().filter_map(|c| f.note(c.0 as f64)) {
                    note(ui, p, l.t(en, uk), 13.5);
                }
                ui.add_space(4.0);
            }
            input(ui, p, l, e, &c, &was, name, busy, act);
        } else {
            outcome(ui, p, l, e, busy, act);
        }
    });
}

/// The value `n` chosen for `e` (a switch's or a list's): its text, as if typed, and the tick
/// taken back (it was given for another value). `Edit::check` and the send gate judge it then,
/// as any typed value.
pub(super) fn pick(e: &mut Edit, f: &Field, n: u32) {
    e.text = plain(f, &Value::Num(n as f64));
    e.typed();
}

/// The radio buttons of a switch or a list (`Field::choices`), in `ui`'s layout; a value read
/// that this BMS does not offer is marked so.
fn choose<'a>(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    e: &mut Edit,
    f: &Field,
    choices: impl Iterator<Item = &'a (u32, bool)>,
) {
    let now = f.parse(&e.text).ok();
    for &(n, offered) in choices {
        let mut t = f.text(n as f64, l == Lang::Uk).unwrap_or_else(|| n.to_string());
        if !offered {
            t += &format!(" ({})", l.t("not offered by this BMS", "ця BMS цього не пропонує"));
        }
        let on = now == Some(Value::Num(n as f64));
        let name = format!("{}: {t}", label(l, f));
        let t = RichText::new(t).size(14.0).color(p.text);
        let clicked = called(ui, &name, |ui| ui.radio(on, t)).clicked();
        // One that is on already is chosen too.
        e.touched |= clicked;
        if clicked && !on {
            pick(e, f, n);
        }
    }
}

/// A passcode's Show / Hide button text: Hide while `shown`.
pub(super) fn show_hide(l: Lang, shown: bool) -> &'static str {
    if shown { l.t("Hide", "Сховати") } else { l.t("Show", "Показати") }
}

/// Was → becomes, the range, the warnings, the guards, Cancel / Write.
#[allow(clippy::too_many_arguments)]
fn input(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    e: &mut Edit,
    c: &Check,
    was: &Value,
    name: &str,
    busy: Option<&str>,
    act: &mut Option<Act>,
) {
    let Some(f) = e.field() else { return };
    let w = f.write.as_ref().expect("only a written field is edited");
    let dot = "   ·   ";
    let mut line = format!("{} {}", l.t("Was", "Було"), shown(l, f, was));
    if let Ok(Some(v)) = &c.value {
        line += &format!("  →  {} {}", l.t("becomes", "стане"), shown(l, f, v));
    }
    // A switch's or a list's range is its choices.
    if let Some((lo, hi)) = w.range.filter(|_| f.words().is_none()) {
        let range = format!("{}…{}", plain(f, &Value::Num(lo)), shown(l, f, &Value::Num(hi)));
        let firmware = l.t("firmware range", "межа прошивки");
        line += &format!("{dot}{firmware} {}", l.shown(&range, ""));
    }
    if !w.verified {
        line += &format!("{dot}{}", l.t("not verified", "не перевірено"));
    }
    note(ui, p, line, 13.5);
    if c.value.is_err() {
        let what = l.t("Not a value this field takes", "Таке значення не записати");
        let t = RichText::new(format!("{what}: {}", hint(l, f)));
        ui.label(t.size(13.5).color(p.danger));
    }
    if let Some(age) = c.old {
        let age = match age.as_secs() {
            s if s < 60 => format!("{s} {}", l.unit("s")),
            _ => l.dur(age),
        };
        let t = match l {
            Lang::En => format!("These settings are from {age} ago: asked again, the BMS did not \
                send them"),
            Lang::Uk => format!("Ці налаштування отримано {age} тому: на повторний запит BMS їх \
                не надіслала"),
        };
        boxed(ui, format!("⚠ {t}"), p.warn, p.warn_bg);
    }
    for x in &c.warnings {
        boxed(ui, format!("⚠ {}", x.text(l == Lang::Uk)), p.warn, p.warn_bg);
    }
    if let Guard::Careful { why } | Guard::Service { why } = w.guard {
        let t = format!("{}: {}", l.t("Careful", "Обережно"), l.t(why.0, why.1));
        ui.label(RichText::new(t).size(13.5).color(p.danger));
    }
    confirm(ui, p, l, e, c, name, busy, l.t("Write", "Записати"), act);
}

/// The guards' inputs and the buttons: the device's name to type (Service), the tick "I
/// understand", Cancel / `go` (Write or Run).
#[allow(clippy::too_many_arguments)]
pub(super) fn confirm(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    e: &mut Edit,
    c: &Check,
    name: &str,
    busy: Option<&str>,
    go: &str,
    act: &mut Option<Act>,
) {
    if c.missing == Some(Missing::NoName) {
        let t = l.t(
            "This device advertises no name: a Service action cannot be confirmed",
            "Цей пристрій не має назви: службову дію не підтвердити",
        );
        ui.label(RichText::new(t).size(13.5).color(p.danger));
    } else if c.need_name {
        // Wrapped: in a narrow column the input goes below the request.
        ui.horizontal_wrapped(|ui| {
            let ask = l.t("To confirm, type the device's name", "Для підтвердження введіть назву");
            let ask = format!("{ask} «{name}»");
            ui.label(RichText::new(format!("{ask}:")).size(14.0).color(p.text));
            let input = egui::TextEdit::singleline(&mut e.typed_name);
            let r = ui.add_sized(vec2(180.0, 30.0), input.align(Align2::LEFT_CENTER));
            r.accessible_name(ask);
        });
    }
    ui.horizontal(|ui| {
        if c.need_understood {
            let t = RichText::new(l.t("I understand", "Я розумію")).size(14.0).color(p.text);
            // Shown unticked once the warnings differ from the ones it was given under.
            let mut on = c.understood;
            if ui.checkbox(&mut on, t).changed() {
                e.understand(on, &c.warnings);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if primary(ui, p, go, c.can_write && busy.is_none(), busy) {
                *act = Some(Act::Write);
            }
            // Esc too, unless it closed a help (`App::ui`): only an edit not sent comes here.
            let esc = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            if button(ui, p, l.t("Cancel", "Скасувати")) || esc {
                *act = Some(Act::Close);
            }
        });
    });
}

/// A bordered button with the text colour; true when clicked.
pub(super) fn button(ui: &mut egui::Ui, p: Pal, text: &str) -> bool {
    let t = RichText::new(text).size(14.5).color(p.text);
    let b = egui::Button::new(t).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, p.border));
    let r = ui.add(b.corner_radius(theme::R_BUTTON).min_size(vec2(0.0, 32.0)));
    theme::outline(ui, p, &r, theme::R_BUTTON);
    r.clicked()
}

/// What a typed value that is refused should look like.
fn hint(l: Lang, f: &Field) -> String {
    let enc = f.write.as_ref().map(|w| w.enc);
    match f.kind {
        _ if enc == Some(Enc::Date) => l.t("6 digits, YYMMDD", "6 цифр, РРММДД").into(),
        Kind::Text(_) => {
            let uk = "від 1 до 12 друкованих символів ASCII";
            l.t("1 to 12 printable ASCII characters", uk).into()
        }
        Kind::Bit { .. } => l.t("0 or 1", "0 або 1").into(),
        _ if enc == Some(Enc::Flag) => l.t("0 or 1", "0 або 1").into(),
        _ => format!(
            "{} {}",
            l.t("a number in steps of", "число з кроком"),
            shown(l, f, &Value::Num(f.scale))
        ),
    }
}

/// The BMS's answer in words.
pub(super) fn said(l: Lang, s: AckStatus) -> String {
    match s {
        AckStatus::Accepted => l.t("accepted", "прийнято").into(),
        AckStatus::OutOfRange => l.t("out of range", "поза межами").into(),
        AckStatus::Unsupported => l.t("not supported", "не підтримується").into(),
        AckStatus::Other(a, b) => {
            format!("{} {a:02X} {b:02X}", l.t("unknown answer", "невідома відповідь"))
        }
    }
}

/// The answer `s` of a BMS that refused a write.
fn not_written(l: Lang, s: AckStatus) -> String {
    let t = l.t("Not written: the BMS answered", "Не записано: BMS відповіла");
    format!("{t} «{}»", said(l, s))
}

/// After Write: the stage in words, Read back while the result is not known, Close.
fn outcome(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    e: &Edit,
    busy: Option<&str>,
    act: &mut Option<Act>,
) {
    let Some(f) = e.field() else { return };
    let maybe = l.t(
        "but the answer may belong to an earlier request",
        "але ця відповідь може бути на попередній запит",
    );
    // How a stage that waits for the read-back ends: without a link nothing is read, and with one
    // the read may bring nothing.
    let back = |up: (&'static str, &'static str)| match (e.down, e.unread) {
        (true, _) => l.t(
            ". No link: the value was not read back.",
            ". Зв'язку немає: значення не прочитано.",
        ),
        (_, true) => l.t(". The value was not read back.", ". Значення не прочитано."),
        _ => l.t(up.0, up.1),
    };
    let reads = (": reading the value back…", ": читаю значення…");
    let check = (": check the value read back", ": перевірте прочитане значення");
    let (text, fg, bg) = match &e.stage {
        Stage::Editing => return,
        Stage::Sent { before, .. } => {
            let sent = l.t("Sent", "Надіслано");
            let was = l.t("was", "було");
            let wait = l.t("waiting for the answer…", "чекаю на відповідь…");
            let before = before.as_ref().map_or_else(|| "?".into(), |b| shown(l, f, b));
            (format!("{sent} ({was} {before}): {wait}"), p.muted, p.card)
        }
        Stage::Accepted { .. } => {
            let t = format!("{}{}", l.t("The BMS accepted", "BMS прийняла"), back(reads));
            // Not seen in the battery: no green.
            if e.result() { (t, p.warn, p.warn_bg) } else { (t, p.green, p.green_bg) }
        }
        Stage::Unsure { status: AckStatus::Other(..), .. } => {
            let t = l.t("The BMS gave an unknown answer", "BMS дала невідому відповідь");
            (format!("{t}{}", back(check)), p.warn, p.warn_bg)
        }
        Stage::Unsure { status, .. } => {
            let t = l.t("The BMS answered", "BMS відповіла");
            let t = format!("{t} «{}», {maybe}{}", said(l, *status), back(check));
            (t, p.warn, p.warn_bg)
        }
        Stage::Refused(s) => {
            (format!("{}{}", not_written(l, *s), back(("", ""))), p.danger, p.card)
        }
        Stage::NoAnswer => {
            let t = l.t("The BMS did not answer", "BMS не відповіла");
            (format!("{t}{}", back(reads)), p.warn, p.warn_bg)
        }
        Stage::Unknown => {
            let t = l.t(
                "The link dropped before the answer: whether it was written is unknown. The value \
                 is read back once the link is up again.",
                "Зв'язок обірвався до відповіді: чи записано, невідомо. Значення прочитається, \
                 щойно зв'язок відновиться.",
            );
            (t.into(), p.warn, p.warn_bg)
        }
        Stage::Done { read_back, matches } => {
            let answer = match e.answer {
                Some(WriteState::Answered { status, certain, .. })
                    if certain || matches!(status, AckStatus::Other(..)) =>
                {
                    said(l, status)
                }
                Some(WriteState::Answered { status, .. }) => {
                    let earlier =
                        l.t("may be an earlier request's", "можливо, на попередній запит");
                    format!("«{}» ({earlier})", said(l, status))
                }
                Some(WriteState::NoAnswer { .. }) => l.t("no answer", "без відповіді").into(),
                _ => l.t("the link dropped", "зв'язок обірвався").into(),
            };
            let how = match matches {
                true => l.t("as written", "як записано"),
                false => l.t("NOT as written", "НЕ те, що записано"),
            };
            let back = format!("{} {}", l.t("read back:", "прочитано:"), shown(l, f, read_back));
            let t = match e.answer {
                // The value bears the refusal out.
                Some(WriteState::Answered { status, certain: true, .. })
                    if status != AckStatus::Accepted && !matches =>
                {
                    format!("{}; {back}", not_written(l, status))
                }
                _ => format!("BMS: {answer}; {back}, {how}"),
            };
            match matches {
                true => (t, p.green, p.green_bg),
                false => (t, p.danger, p.card),
            }
        }
    };
    result(ui, p, l, text, (fg, bg));
    // In a row: the page is unbounded below, a layout centred in it would be at NaN.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Closed by the user once there is a result to see, never while it is awaited.
            if e.result() && close(ui, p, l, e) {
                *act = Some(Act::Close);
            }
            // After any answer or none: the session's own read may go unanswered.
            if !matches!(e.stage, Stage::Sent { .. } | Stage::Done { .. }) {
                let t = RichText::new(l.t("Read back", "Прочитати")).size(14.5).color(p.text);
                let b = egui::Button::new(t).fill(Color32::TRANSPARENT);
                let b = b.stroke(Stroke::new(1.0, p.border)).corner_radius(theme::R_BUTTON);
                let r = ui.add_enabled(busy.is_none(), b.min_size(vec2(0.0, 32.0)));
                theme::outline(ui, p, &r, theme::R_BUTTON);
                if busy.map_or(r.clone(), |b| r.on_disabled_hover_text(b)).clicked() {
                    *act = Some(Act::ReadBack);
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-info.bin");
    const SETTINGS: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-settings.bin");

    /// A choice is the typed value: the same check, every guard. A Careful switch still needs
    /// the tick, and a new choice takes the tick back.
    #[test]
    fn a_choice_goes_through_the_same_check() {
        let f = field("charge_mos_enable").unwrap();
        let mut e = Edit::new(0, f, &f.read(SETTINGS));
        assert_eq!(e.text, "1");
        pick(&mut e, f, 0);
        let mut typed = Edit::new(0, f, &f.read(SETTINGS));
        typed.text = "0".into();
        let c = e.check(&(*SETTINGS).into(), &(*INFO).into(), "JK-TEST", None);
        let t = typed.check(&(*SETTINGS).into(), &(*INFO).into(), "JK-TEST", None);
        assert_eq!((&c.value, &c.warnings), (&t.value, &t.warnings));
        assert_eq!(c.value, Ok(Some(Value::Num(0.0))));
        assert!(c.need_understood && !c.can_write, "Careful: the tick first");
        e.understand(true, &c.warnings);
        assert!(e.check(&(*SETTINGS).into(), &(*INFO).into(), "JK-TEST", None).can_write);
        pick(&mut e, f, 1);
        let c = e.check(&(*SETTINGS).into(), &(*INFO).into(), "JK-TEST", None);
        assert!(!c.understood && !c.can_write, "another value: the tick again");
        // A protocol from its list: the request is the typed one's.
        let f = field("uart1_protocol").unwrap();
        let mut e = Edit::new(0, f, &f.read(INFO));
        pick(&mut e, f, 4);
        assert_eq!(e.text, "4");
        let c = e.check(&(*SETTINGS).into(), &(*INFO).into(), "JK-TEST", None);
        let v = c.value.unwrap().unwrap();
        assert_eq!(f.request(&v), f.request(&f.parse("4").unwrap()));
    }

    /// A protocol chosen and ticked; then a newer info frame no longer offers it: the edit is
    /// judged again, the tick lapses (it was for other warnings) and Write is off (I1).
    #[test]
    fn a_new_list_takes_the_tick_back() {
        let f = field("uart1_protocol").unwrap();
        let mut e = Edit::new(0, f, &f.read(INFO));
        pick(&mut e, f, 4);
        let c = e.check(&(*SETTINGS).into(), &(*INFO).into(), "JK-TEST", None);
        e.understand(true, &c.warnings);
        assert!(e.check(&(*SETTINGS).into(), &(*INFO).into(), "JK-TEST", None).can_write);
        let mut newer = *INFO;
        let b = jkpulse::fields::byte(Block::Info, 0x14B4);
        newer[b..b + 4].copy_from_slice(&0b11u32.to_le_bytes()); // 0 and 1 only
        let c = e.check(&(*SETTINGS).into(), &newer.into(), "JK-TEST", None);
        assert!(c.warnings.contains(&jkpulse::fields::Warning::NotOffered { value: 4 }));
        assert!(!c.understood && !c.can_write, "{:?}", c.warnings);
        // Ticked again for what is shown now: it may go.
        e.understand(true, &c.warnings);
        assert!(e.check(&(*SETTINGS).into(), &newer.into(), "JK-TEST", None).can_write);
    }

    /// The lines under a group's title: what must stay below what.
    #[test]
    fn a_group_says_its_rules() {
        let told = |l, group| rules(l, group, &(*SETTINGS).into());
        assert_eq!(told(Lang::En, "Voltage"), ["Chain: power-off < UVP < SOC 0 % < UVP recovery \
            < OVP recovery < SOC 100 % < RCV < OVP"]);
        assert_eq!(told(Lang::Uk, "Voltage"), ["Ланцюжок: вимкнення < UVP < SOC 0 % < \
            відновлення UVP < відновлення OVP < SOC 100 % < RCV < OVP"]);
        assert_eq!(told(Lang::En, "Temperature"), [
            "Chain: charge under-temperature < charge under-temperature recovery < charge \
             over-temperature recovery < charge over-temperature",
            "Rule: discharge over-temperature recovery < discharge over-temperature",
            "Rule: discharge under-temperature < discharge under-temperature recovery",
            "Rule: MOS over-temperature recovery < MOS over-temperature",
        ]);
        assert_eq!(told(Lang::Uk, "Heating"), ["Правило: температура увімкнення підігріву < \
            температура вимкнення підігріву"]);
        assert_eq!(told(Lang::En, "Current"), [""; 0]);
    }

    /// The bitmaps are read for the protocol lists, never rows of the Data group.
    #[test]
    fn protocol_bitmaps_are_no_rows() {
        let data: Vec<_> = FIELDS
            .iter()
            .filter(|f| f.group == "Data and Communication" && listed(f, SETTINGS))
            .map(|f| f.key)
            .collect();
        assert!(data.contains(&"uart2_protocol"));
        assert!(data.iter().all(|k| !k.ends_with("_protocols")), "{data:?}");
        assert!(field("uart2_protocols").is_some());
    }

    #[test]
    fn reread_on_open_only_when_ready_idle_and_old() {
        let (old, new) = (Some(Duration::from_secs(11)), Some(Duration::from_secs(9)));
        let ready = LinkState::Ready;
        assert!(should_reread(&ready, false, old));
        assert!(should_reread(&ready, false, None), "no settings frame yet");
        assert!(!should_reread(&ready, false, new), "fresh");
        assert!(!should_reread(&ready, true, old), "a request waits for its answer");
        let retry_at = std::time::Instant::now();
        let lost = LinkState::Lost { reason: String::new(), retry_at };
        for s in [LinkState::Connecting, LinkState::Handshake, LinkState::Off, lost] {
            assert!(!should_reread(&s, false, old), "{s:?}");
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod demo_tests {
    use super::*;
    use crate::gui::testing::*;

    /// One write or command at a time in the window, its result closed before the next: a
    /// sent command keeps every Edit from starting, a sent write every command; an unsent one
    /// is replaced.
    #[test]
    fn one_lock_for_writes_and_commands() {
        use settings::{Act, apply};
        let mut hub = demo_hub();
        let name = demo_found().name;
        let delta = || demo_edit("balance_trigger_delta", "0.011");
        let on = || demo_cmd("emergency_on", "", &name);
        let key = |e: &Option<Edit>| e.as_ref().map(|e| e.key);
        let mut edit = Some(on());
        apply(&mut hub, 0, &mut edit, Some(Act::Start(delta())));
        assert_eq!(key(&edit), Some("balance_trigger_delta"), "not sent: replaced");
        let mut edit = Some(on());
        apply(&mut hub, 0, &mut edit, Some(Act::Write));
        assert!(matches!(edit.as_ref().unwrap().stage, Stage::Sent { .. }));
        apply(&mut hub, 0, &mut edit, Some(Act::Start(delta())));
        assert_eq!(key(&edit), Some("emergency_on"), "a sent command");
        let ok = jkpulse::hub::WriteState::Answered {
            code: 0x6B,
            status: jkpulse::frame::AckStatus::Accepted,
            certain: true,
        };
        edit.as_mut().unwrap().on_write(&ok);
        hub.devices[0].write = Some(ok);
        apply(&mut hub, 0, &mut edit, Some(Act::Start(delta())));
        assert_eq!(key(&edit), Some("emergency_on"), "answered, not closed");
        apply(&mut hub, 0, &mut edit, Some(Act::Close));
        apply(&mut hub, 0, &mut edit, Some(Act::Start(delta())));
        apply(&mut hub, 0, &mut edit, Some(Act::Write));
        assert!(matches!(edit.as_ref().unwrap().stage, Stage::Sent { .. }));
        apply(&mut hub, 0, &mut edit, Some(Act::Start(on())));
        assert_eq!(key(&edit), Some("balance_trigger_delta"), "a sent write");
    }

    /// A row's Edit does what the library's lock says of its field, on every firmware: what the
    /// lock would drop without a word cannot be opened (START of issue 8: ten settings of 11.17).
    #[test]
    fn edit_opens_what_the_lock_lets_through() {
        use jkpulse::fields::{Block, FIELDS, Value};
        for (name, hub) in older_hubs().into_iter().chain([("the usual", demo_hub())]) {
            let mut hub = hub;
            for f in FIELDS.iter().filter(|f| f.write.is_some()) {
                let d = &hub.devices[0];
                let frame = if f.block == Block::Info { &d.info } else { &d.settings };
                let now = f.read(frame.as_ref().expect("sent"));
                // Any request of the field: one with a value it takes.
                let value = match (&now, f.write.as_ref().and_then(|w| w.range)) {
                    (Value::Num(_), Some((lo, _))) => Value::Num(lo),
                    (Value::Text(_), _) => Value::Text("111111".into()),
                    _ => Value::Num(1.0),
                };
                let r = f.request(&value).unwrap_or_else(|e| panic!("{}: {e:?}", f.key));
                let (s, i) = (d.settings.as_deref(), d.info.as_deref());
                let goes = jkpulse::guard::writable(&r, d.protocol, s, i).is_ok();
                let mut edit = None;
                let start = settings::Act::Start(Edit::new(0, f, &now));
                settings::apply(&mut hub, 0, &mut edit, Some(start));
                assert_eq!(edit.is_some(), goes, "{name}: {}", f.key);
            }
        }
    }

    /// A refused write takes the settings frame the session reads after the answer, with no press
    /// and no request of the window's own; should that read go unanswered, Read back sends one.
    #[test]
    fn a_refused_write_is_read_back_by_itself() {
        use jkpulse::frame::AckStatus::OutOfRange;
        use jkpulse::hub::WriteState::Answered;
        let refused = Answered { code: 0x06, status: OutOfRange, certain: true };
        let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
        app.edit = Some(written(None, None));
        let d = &mut app.hub.devices[0];
        (d.write, d.answer_no, d.frame_no[0]) = (Some(refused), 7, 7);
        app.feed();
        let stage = |app: &App| app.edit.as_ref().unwrap().stage.clone();
        assert_eq!(stage(&app), Stage::Refused(OutOfRange), "a frame from before the answer");
        let unanswered = app.edit.clone();
        app.hub.devices[0].frame_no[0] = 8;
        app.feed();
        let back = jkpulse::fields::Value::Num(0.010);
        assert_eq!(stage(&app), Stage::Done { read_back: back, matches: false });
        assert_eq!(app.hub.devices[0].last_sent.take(), None, "the session's own read");
        app.edit = unanswered;
        settings::apply(&mut app.hub, 0, &mut app.edit, Some(settings::Act::ReadBack));
        let sent = app.hub.devices[0].last_sent.take();
        assert_eq!(sent, Some(jkpulse::frame::read_settings()), "one 0x96");
    }

    /// What a write or a command became, in words: a refusal stays "Not written" beside the value
    /// read back, and an answer the program does not know is told as that, never as a refusal.
    #[test]
    fn a_refusal_and_an_unknown_answer_in_words() {
        use jkpulse::frame::AckStatus::{OutOfRange, Other};
        use jkpulse::hub::WriteState::Answered;
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
        app.group = "Balance";
        let write = |status, certain, back| {
            written(Some(Answered { code: 0x06, status, certain }), back)
        };
        let (refused, unknown) = ((OutOfRange, true), (Other(3, 7), false));
        let command = Answered { code: 0x6B, status: Other(3, 7), certain: false };
        for (page, edit, en, uk) in [
            (
                Page::Settings,
                write(refused.0, refused.1, Some(10)),
                "Not written: the BMS answered «out of range»; read back: 0.010 V",
                "Не записано: BMS відповіла «поза межами»; прочитано: 0.010 В",
            ),
            (
                Page::Settings,
                write(refused.0, refused.1, Some(11)),
                "BMS: out of range; read back: 0.011 V, as written",
                "BMS: поза межами; прочитано: 0.011 В, як записано",
            ),
            (
                Page::Settings,
                write(unknown.0, unknown.1, None),
                "The BMS gave an unknown answer: check the value read back",
                "BMS дала невідому відповідь: перевірте прочитане значення",
            ),
            (
                Page::Settings,
                write(unknown.0, unknown.1, Some(10)),
                "BMS: unknown answer 03 07; read back: 0.010 V, NOT as written",
                "BMS: невідома відповідь 03 07; прочитано: 0.010 В, НЕ те, що записано",
            ),
            (
                Page::Service,
                cmd_written(Some(command)),
                "The BMS gave an unknown answer: whether the command was done is unknown",
                "BMS дала невідому відповідь: чи виконано команду, невідомо",
            ),
        ] {
            for (lang, says) in [(Lang::En, en), (Lang::Uk, uk)] {
                (app.lang, app.page, app.edit) = (lang, page, Some(edit.clone()));
                let shown = drawn(&ctx, &mut app);
                assert!(shown.lines().any(|l| l == says), "{says}: {shown}");
            }
        }
    }

    /// Review Focus 1: an edit whose write was sent is never sent again, whatever its answer;
    /// a new edit is.
    #[test]
    fn write_goes_once_per_edit() {
        let mut hub = demo_hub();
        let mut e = demo_edit("balance_trigger_delta", "0.011");
        settings::write(&mut hub, &mut e);
        assert!(hub.devices[0].last_sent.take().is_some());
        let lost = jkpulse::hub::WriteState::Lost { code: 0x06 };
        hub.devices[0].write = Some(lost);
        e.on_write(&lost);
        settings::write(&mut hub, &mut e);
        assert_eq!((&e.stage, hub.devices[0].last_sent), (&Stage::Unknown, None));
        let mut again = demo_edit("balance_trigger_delta", "0.011");
        settings::write(&mut hub, &mut again);
        assert!(hub.devices[0].last_sent.is_some(), "a new edit");
    }

    /// The Settings page draws every group, an edit of each kind and in each stage, in both
    /// languages; and with no device or no frames.
    #[test]
    fn settings_page_draws_every_group_and_stage() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
        let mut edits: Vec<Option<Edit>> = vec![None];
        for (key, text) in [
            ("cell_rcv", "3.620"),
            ("emergency_duration", "10"),
            ("device_name", "pack 1"),
            ("heating", "2"),
            ("discharge_utp", "-41"),
            ("wire_resistance_03", "1.5"),
            ("balance_trigger_delta", "x"),
        ] {
            edits.push(Some(demo_edit(key, text)));
        }
        edits.extend(stages().into_iter().map(|(_, w, back)| Some(written(w, back))));
        let mut draw = |app: &mut App| {
            let mut out = ctx.run_ui(input.clone(), |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear(); // no painter takes them
        };
        for lang in [Lang::Uk, Lang::En] {
            app.lang = lang;
            for g in settings::groups() {
                (app.group, app.edit) = (g, None);
                draw(&mut app);
            }
            for e in &edits {
                app.group = e.as_ref().and_then(group_of).unwrap_or("Basic");
                app.edit = e.clone();
                draw(&mut app);
            }
        }
        app.cur = None;
        draw(&mut app);
        (app.cur, app.hub.devices[0].settings) = (Some(0), None);
        draw(&mut app);
    }

    /// Opening the Settings page reads the settings once (a 0x96 the demo hub records): not
    /// again while it stays open, not when they are fresh, not while a request waits.
    #[test]
    fn settings_read_once_when_opened() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut open = |app: &mut App, page| {
            app.page = page;
            let mut out = ctx.run_ui(input.clone(), |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear(); // no painter takes them
            app.hub.devices[0].last_sent.take()
        };
        let mut app = App::with(Lang::En, Page::Overview, demo_hub(), Some(0));
        let old = Some(Came::ago(Duration::from_secs(11)));
        app.hub.devices[0].settings_at = old;
        assert_eq!(open(&mut app, Page::Overview), None, "another page");
        assert_eq!(open(&mut app, Page::Settings), Some(jkpulse::frame::read_settings()));
        app.hub.devices[0].write = None; // answered (the demo hub answers nothing)
        assert_eq!(open(&mut app, Page::Settings), None, "once per opening");
        open(&mut app, Page::Overview);
        app.hub.devices[0].settings_at = Some(Came::now());
        assert_eq!(open(&mut app, Page::Settings), None, "fresh settings");
        open(&mut app, Page::Overview);
        let d = &mut app.hub.devices[0];
        (d.settings_at, d.write) = (old, Some(jkpulse::hub::WriteState::Sent { code: 0x06 }));
        assert_eq!(open(&mut app, Page::Settings), None, "a request waits");
    }

    /// The send-time gate (the Write button's state may be a frame old): `settings::write`
    /// sends nothing until the guards are met, then exactly one request.
    #[test]
    fn write_sends_nothing_until_the_guards_are_met() {
        let mut hub = demo_hub();
        // Whether `e` reached the hub; the demo hub answers nothing, so its slot is freed.
        let sent = |e: &mut Edit, hub: &mut Hub| {
            let before = e.stage.clone();
            settings::write(hub, e);
            let d = &mut hub.devices[0];
            d.write = None;
            let went = d.last_sent.take().is_some();
            // Sent exactly when the edit moved on (from Editing to Sent).
            assert_eq!(went, e.stage != before, "{}", e.key);
            went
        };
        let warnings = |e: &Edit| {
            e.check(&(*SETTINGS).into(), &(*INFO).into(), "JK-TEST", None).warnings
        };
        // Careful (cell count) and a warning (RCV above OVP; a Normal field out of range):
        // nothing without the tick, one request with it.
        let guarded = [("cell_count", "17"), ("cell_rcv", "3.7"), ("balance_trigger_delta", "1.5")];
        for (key, text) in guarded {
            let mut e = demo_edit(key, text);
            assert!(!sent(&mut e, &mut hub), "{key} unticked");
            let w = warnings(&e);
            e.understand(true, &w);
            assert!(sent(&mut e, &mut hub), "{key} ticked");
            assert!(!sent(&mut e, &mut hub), "{key} once");
        }
        // Service: a wrong name, a device that advertises none, then the name.
        let mut e = demo_edit("emergency_duration", "10");
        e.understand(true, &[]);
        e.typed_name = "JK-TES".into();
        assert!(!sent(&mut e, &mut hub), "a wrong name");
        hub.devices[0].found.name = String::new();
        e.typed_name = String::new();
        assert!(!sent(&mut e, &mut hub), "no advertised name");
        hub.devices[0].found.name = "JK-TEST".into();
        e.typed_name = "JK-TEST".into();
        assert!(sent(&mut e, &mut hub), "the name");
        // A value between two steps is never rounded to one.
        let mut e = demo_edit("balance_trigger_delta", "0.0115");
        e.understand(true, &[]);
        assert!(!sent(&mut e, &mut hub), "0.0115 V");
    }

    /// Settings frame of the vectors with `key` (a u32 field) set to `raw`.
    fn with(key: &str, raw: u32) -> jkpulse::frame::Frame {
        let mut s = *SETTINGS;
        poke(&mut s, key, &raw.to_le_bytes());
        s.into()
    }

    /// Device `i` sends settings `s` now, as an answer to the window's 0x96 (`Hub::poll`).
    fn sends(app: &mut App, i: usize, s: jkpulse::frame::Frame) {
        use jkpulse::frame::AckStatus::Accepted;
        let d = &mut app.hub.devices[i];
        d.frames_seen += 2;
        (d.frame_no[0], d.frame_no[2]) = (d.frames_seen - 1, d.frames_seen);
        (d.settings, d.settings_at, d.info_at) = (Some(s), Some(Came::now()), Some(Came::now()));
        d.write = Some(WriteState::Answered { code: 0x96, status: Accepted, certain: true });
        app.feed();
    }

    /// The Settings page of the demo device, its settings `age` s old, the balancer's group.
    fn aged(age: u64) -> App {
        let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
        app.group = "Active Balancer";
        // Opened already: it reads nothing more by itself.
        app.viewed = Some((Page::Settings, Some(0)));
        let came = Some(Came::ago(Duration::from_secs(age)));
        (app.hub.devices[0].settings_at, app.hub.devices[0].info_at) = (came, came);
        app
    }

    /// Clicks the `n`th text `want` of the page.
    fn click(ctx: &egui::Context, app: &mut App, want: &str, n: usize) {
        drawn_at(ctx, app, WHOLE, vec![]);
        let all = drawn_at(ctx, app, WHOLE, vec![]);
        let at = all.iter().filter(|(t, _)| t == want).nth(n);
        let at = at.unwrap_or_else(|| panic!("no {want:?}: {all:?}")).1.center();
        click_at(ctx, app, at);
    }

    fn fonts() -> egui::Context {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        ctx
    }

    /// Edit pressed with settings 11 s old reads them once, on the Settings page and on the Device
    /// page; with fresh ones, for a command, while a request waits, without a link and on a BMS
    /// that is only read (nothing opens there): nothing. Write goes only after the answer.
    #[test]
    fn an_edit_reads_old_settings_once() {
        let ctx = fonts();
        let read = Some(read_settings());
        for (age, page, asks) in [
            (11, Page::Settings, read),
            (9, Page::Settings, None),
            (11, Page::Device, read),
            (9, Page::Device, None),
        ] {
            let mut app = aged(age);
            (app.page, app.viewed) = (page, Some((page, Some(0))));
            click(&ctx, &mut app, "Edit", 0);
            assert!(app.edit.is_some(), "{page:?}: opened");
            let d = &mut app.hub.devices[0];
            assert_eq!(d.last_sent.take(), asks, "{page:?}, {age} s old");
            d.write = None; // answered or not: asked for once
            (0..3).for_each(|_| drop(drawn(&ctx, &mut app)));
            assert_eq!(app.hub.devices[0].last_sent, None, "{page:?}: once");
        }
        // A read that waits already (the page's own) is not sent twice, and Write waits for it.
        let mut app = aged(11);
        app.hub.devices[0].write = Some(WriteState::Sent { code: 0x96 });
        let start = |e| Some(Act::Start(e));
        apply(&mut app.hub, 0, &mut app.edit, start(demo_edit("balance_trigger_delta", "0.011")));
        apply(&mut app.hub, 0, &mut app.edit, Some(Act::Write));
        assert_eq!(app.hub.devices[0].last_sent, None);
        assert_eq!(app.edit.as_ref().unwrap().stage, Stage::Editing, "not sent yet");
        sends(&mut app, 0, (*SETTINGS).into());
        apply(&mut app.hub, 0, &mut app.edit, Some(Act::Write));
        assert_eq!(app.hub.devices[0].last_sent.map(|r| r.code()), Some(0x06), "read: it goes");
        let old = || Some(Came::ago(Duration::from_secs(3600)));
        let mut app = aged(3600);
        for e in [demo_cmd("clock", "", ""), demo_cmd("restart", "", "")] {
            apply(&mut app.hub, 0, &mut app.edit, start(e));
            assert!(app.edit.take().is_some());
            assert_eq!(app.hub.devices[0].last_sent, None, "a command");
        }
        app.hub.devices[0].state = LinkState::Off;
        let e = demo_edit("balance_trigger_delta", "0.011");
        apply(&mut app.hub, 0, &mut app.edit, start(e));
        assert_eq!((app.edit.is_some(), app.hub.devices[0].last_sent), (true, None), "no link");
        for (name, mut hub) in older_hubs().into_iter().take(4) {
            hub.devices[0].settings_at = old();
            let (mut edit, e) = (None, demo_edit("balance_trigger_delta", "0.011"));
            apply(&mut hub, 0, &mut edit, start(e));
            assert_eq!((edit.is_some(), hub.devices[0].last_sent), (false, None), "{name}");
        }
    }

    /// The frame an edit asked for has another value (set on a phone meanwhile): "Was" is the new
    /// one, a tick given before counts no more, in the page and at the send gate; an input nobody
    /// has touched takes it, a typed or chosen one stays.
    #[test]
    fn a_fresh_frame_changes_was_and_takes_the_tick_back() {
        let ctx = fonts();
        // Careful, no warning either way: the tick is all it needs.
        let mut app = aged(11);
        app.group = "Voltage";
        let open = |app: &mut App, key: &str| {
            let f = field(key).unwrap();
            let now = f.read(app.hub.devices[0].settings.as_deref().unwrap());
            let e = Edit::new(0, f, &now);
            apply(&mut app.hub, 0, &mut app.edit, Some(Act::Start(e)));
        };
        open(&mut app, "cell_rcv");
        drawn(&ctx, &mut app);
        app.edit.as_mut().unwrap().understand(true, &[]);
        let all = drawn(&ctx, &mut app);
        assert!(all.contains("Was 3.450 V  →  becomes 3.450 V"), "{all}");
        app.hub.devices[0].last_sent = None;
        sends(&mut app, 0, with("cell_rcv", 3500));
        let all = drawn(&ctx, &mut app);
        assert!(all.contains("Was 3.500 V  →  becomes 3.500 V"), "untouched: {all}");
        apply(&mut app.hub, 0, &mut app.edit, Some(Act::Write));
        assert_eq!(app.hub.devices[0].last_sent, None, "the tick was for 3.450 V");
        app.edit.as_mut().unwrap().understand(true, &[]);
        // The gate alone, nothing drawn since the frame came.
        let ticked = app.edit.clone();
        sends(&mut app, 0, with("cell_rcv", 3510));
        apply(&mut app.hub, 0, &mut app.edit, Some(Act::Write));
        assert_eq!(app.hub.devices[0].last_sent, None, "the tick was for 3.500 V");
        app.edit = ticked;
        // The same value read again: the tick holds.
        sends(&mut app, 0, with("cell_rcv", 3500));
        drawn(&ctx, &mut app);
        apply(&mut app.hub, 0, &mut app.edit, Some(Act::Write));
        assert_eq!(app.hub.devices[0].last_sent.map(|r| r.code()), Some(0x09), "ticked again");
        // Typed: it stays.
        let mut app = aged(11);
        open(&mut app, "balance_trigger_delta");
        drawn(&ctx, &mut app);
        let input = drawn_at(&ctx, &mut app, WHOLE, vec![]);
        let input = input.iter().find(|(t, _)| t == "0.010").expect("the input").1;
        click_at(&ctx, &mut app, input.right_center());
        drawn_at(&ctx, &mut app, WHOLE, vec![egui::Event::Text("0".into())]);
        let typed = app.edit.as_ref().unwrap().text.clone();
        assert!(typed != "0.010" && typed.len() == 6, "{typed}");
        sends(&mut app, 0, with("balance_trigger_delta", 12));
        let all = drawn(&ctx, &mut app);
        assert!(all.contains("Was 0.012 V") && !all.contains("becomes 0.012"), "{all}");
        assert_eq!(app.edit.as_ref().unwrap().text, typed);
        // Chosen: it stays, and one that was on already when it was clicked too.
        for (click_on, stays) in [("Off", "0"), ("On", "1")] {
            let mut app = aged(11);
            app.group = "Basic";
            open(&mut app, "charge_mos_enable");
            // In the edit's own row, right of its label.
            drawn_at(&ctx, &mut app, WHOLE, vec![]);
            let all = drawn_at(&ctx, &mut app, WHOLE, vec![]);
            let y = all.iter().find(|(t, _)| t == "Charge MOS enable").expect("the row").1;
            let at = all.iter().find(|(t, r)| t == click_on && y.y_range().contains(r.center().y));
            click_at(&ctx, &mut app, at.expect("its choice").1.center());
            assert_eq!(app.edit.as_ref().unwrap().text, stays);
            for raw in [0, 1, 0] {
                sends(&mut app, 0, with("charge_mos_enable", raw));
                drawn(&ctx, &mut app);
                assert_eq!(app.edit.as_ref().unwrap().text, stays, "{click_on}, now {raw}");
            }
        }
        // A passcode's input is empty until typed, whatever is read.
        let mut app = App::with(Lang::En, Page::Device, demo_hub(), Some(0));
        app.edit = Some(Edit::new(0, field("bt_passcode").unwrap(), &Value::Text("1".into())));
        drawn(&ctx, &mut app);
        assert_eq!(app.edit.as_ref().unwrap().text, "");
    }

    /// The read an edit asked for got no answer: the warning says how old the settings are and
    /// needs the tick, also of a Normal field; the age that grows does not take the tick back, a
    /// newer frame takes the warning away.
    #[test]
    fn settings_that_stay_old_need_the_tick() {
        let ctx = fonts();
        let says = |all: &str| all.contains("These settings are from");
        let mut app = aged(300);
        let e = demo_edit("balance_trigger_delta", "0.011");
        apply(&mut app.hub, 0, &mut app.edit, Some(Act::Start(e)));
        assert_eq!(app.hub.devices[0].last_sent.take(), Some(read_settings()));
        assert!(!says(&drawn(&ctx, &mut app)), "still waited for");
        app.hub.devices[0].write = Some(WriteState::NoAnswer { code: 0x96 });
        for (lang, says) in [
            (Lang::En, "⚠ These settings are from 5 min ago: asked again, the BMS did not send \
                them"),
            (Lang::Uk, "⚠ Ці налаштування отримано 5 хв тому: на повторний запит BMS їх не \
                надіслала"),
        ] {
            app.lang = lang;
            let all = drawn(&ctx, &mut app);
            assert!(all.lines().any(|t| t == says), "{all}");
        }
        app.lang = Lang::En;
        let write = |app: &mut App| {
            apply(&mut app.hub, 0, &mut app.edit, Some(Act::Write));
            app.hub.devices[0].last_sent.take().map(|r| r.code())
        };
        assert_eq!(write(&mut app), None, "no tick");
        let before = app.edit.clone();
        click(&ctx, &mut app, "I understand", 0);
        assert!(says(&drawn(&ctx, &mut app)));
        assert_eq!(write(&mut app), Some(0x06), "ticked");
        // The frame comes after all: no warning, no tick needed.
        app.edit = before;
        sends(&mut app, 0, (*SETTINGS).into());
        assert!(!says(&drawn(&ctx, &mut app)));
        assert_eq!(write(&mut app), Some(0x06));
        // Fresh at the start: it stays without a warning, however long it is open.
        let mut app = aged(9);
        let e = demo_edit("balance_trigger_delta", "0.011");
        apply(&mut app.hub, 0, &mut app.edit, Some(Act::Start(e)));
        app.hub.devices[0].settings_at = Some(Came::ago(Duration::from_secs(900)));
        assert!(!says(&drawn(&ctx, &mut app)));
        assert_eq!(write(&mut app), Some(0x06));
    }

    /// The Device page's fields are in the info frame, the second one a 0x96 brings: until that one
    /// is there, the edit is told as old, whatever the settings frame is; then it has its "Was".
    #[test]
    fn a_device_page_edit_waits_for_the_info_frame() {
        use jkpulse::frame::AckStatus::Accepted;
        let ctx = fonts();
        let mut app = aged(300);
        (app.page, app.viewed) = (Page::Device, Some((Page::Device, Some(0))));
        apply(&mut app.hub, 0, &mut app.edit, Some(Act::Start(demo_edit("user_data", "JK-BMS"))));
        assert_eq!(app.hub.devices[0].last_sent.take(), Some(read_settings()));
        let says = |all: &str| all.contains("These settings are from 5 min ago");
        assert!(!says(&drawn(&ctx, &mut app)), "still waited for");
        let d = &mut app.hub.devices[0];
        d.write = Some(WriteState::Answered { code: 0x96, status: Accepted, certain: true });
        (d.frames_seen, d.frame_no[0], d.settings_at) = (4, 4, Some(Came::now()));
        assert!(says(&drawn(&ctx, &mut app)), "the info frame got lost");
        // Opened anew it is as old, for the settings frame is not its own: read again.
        let user_data = || Some(Act::Start(demo_edit("user_data", "JK-BMS")));
        apply(&mut app.hub, 0, &mut app.edit, Some(Act::Close));
        apply(&mut app.hub, 0, &mut app.edit, user_data());
        assert_eq!(app.hub.devices[0].last_sent.take(), Some(read_settings()), "opened anew");
        app.hub.devices[0].write = Some(WriteState::NoAnswer { code: 0x96 });
        assert!(says(&drawn(&ctx, &mut app)), "opened anew");
        let mut info = *INFO;
        poke(&mut info, "user_data", b"PACK-7");
        let d = &mut app.hub.devices[0];
        (d.frames_seen, d.frame_no[2], d.info) = (5, 5, Some(info.into()));
        d.info_at = Some(Came::now());
        let all = drawn(&ctx, &mut app);
        assert!(!says(&all) && all.contains("Was PACK-7  →  becomes PACK-7"), "{all}");
        app.hub.devices[0].last_sent = None;
        apply(&mut app.hub, 0, &mut app.edit, user_data());
        assert_eq!(app.hub.devices[0].last_sent, None, "both frames are fresh now");
    }

    /// The link drops after an answer and before the read-back: the edit says so and can be
    /// closed, and another one starts after the reconnect. With the link up, or still waiting
    /// for the answer, there is no Close.
    #[test]
    fn an_answered_write_is_closed_without_a_link() {
        use jkpulse::frame::AckStatus::{Accepted, Other, OutOfRange};
        use jkpulse::hub::WriteState::{Answered, NoAnswer};
        let ctx = fonts();
        let retry_at = Instant::now() + Duration::from_secs(3);
        let lost = || LinkState::Lost { reason: String::new(), retry_at };
        let code = 0x06;
        let ok = |certain| Answered { code, status: Accepted, certain };
        let has = |app: &mut App, want: &str| drawn(&ctx, app).lines().any(|t| t == want);
        for (w, en, uk) in [
            (ok(true), "The BMS accepted", "BMS прийняла"),
            (
                ok(false),
                "The BMS answered «accepted», but the answer may belong to an earlier request",
                "BMS відповіла «прийнято», але ця відповідь може бути на попередній запит",
            ),
            (
                Answered { code, status: Other(3, 7), certain: false },
                "The BMS gave an unknown answer",
                "BMS дала невідому відповідь",
            ),
            (
                Answered { code, status: OutOfRange, certain: true },
                "Not written: the BMS answered «out of range»",
                "Не записано: BMS відповіла «поза межами»",
            ),
            (NoAnswer { code }, "The BMS did not answer", "BMS не відповіла"),
        ] {
            let mut app = aged(9);
            app.edit = Some(written(None, None));
            app.hub.devices[0].write = Some(WriteState::Sent { code });
            app.feed();
            assert!(!has(&mut app, "Close"), "waits for its answer");
            app.hub.devices[0].state = lost();
            assert!(!has(&mut app, "Close"), "not told lost yet");
            let d = &mut app.hub.devices[0];
            (d.state, d.write, d.answer_no) = (LinkState::Ready, Some(w), 3);
            app.feed();
            let closes = matches!(w, Answered { status: OutOfRange, .. } | NoAnswer { .. });
            assert_eq!(has(&mut app, "Close"), closes, "{w:?}, the link up");
            app.hub.devices[0].state = lost();
            app.lang = Lang::Uk;
            let says = format!("{uk}. Зв'язку немає: значення не прочитано.");
            assert!(has(&mut app, &says), "{says}: {}", drawn(&ctx, &mut app));
            app.lang = Lang::En;
            let says = format!("{en}. No link: the value was not read back.");
            assert!(has(&mut app, &says), "{says}: {}", drawn(&ctx, &mut app));
            // Every other row waits for this Close.
            let other = || Some(Act::Start(demo_edit("balance_start_voltage", "3.4")));
            apply(&mut app.hub, 0, &mut app.edit, other());
            assert_eq!(app.edit.as_ref().unwrap().key, "balance_trigger_delta");
            click(&ctx, &mut app, "Close", 0);
            assert!(app.edit.is_none(), "{w:?}: closed");
            app.hub.devices[0].state = LinkState::Ready;
            sends(&mut app, 0, (*SETTINGS).into());
            click(&ctx, &mut app, "Edit", 0);
            assert!(app.edit.is_some_and(|e| e.stage == Stage::Editing), "another one starts");
        }
    }

    /// With the link up: an answered write whose read-back ended without its value (the BMS did not
    /// answer the 0x96, or the frame was lost) can be closed, and says that nothing was read back.
    /// One that waits for its answer, or whose read-back is still to come, cannot.
    #[test]
    fn a_write_whose_read_back_was_lost_can_be_closed() {
        use jkpulse::frame::AckStatus::{Accepted, OutOfRange, Other};
        use jkpulse::hub::WriteState::{Answered, NoAnswer};
        let (ctx, code) = (fonts(), 0x06);
        let has = |app: &mut App, want: &str| drawn(&ctx, app).lines().any(|t| t == want);
        for (w, en, uk) in [
            (
                Answered { code, status: Accepted, certain: true },
                "The BMS accepted",
                "BMS прийняла",
            ),
            (
                Answered { code, status: Other(3, 7), certain: false },
                "The BMS gave an unknown answer",
                "BMS дала невідому відповідь",
            ),
            (
                Answered { code, status: OutOfRange, certain: true },
                "Not written: the BMS answered «out of range»",
                "Не записано: BMS відповіла «поза межами»",
            ),
            (NoAnswer { code }, "The BMS did not answer", "BMS не відповіла"),
        ] {
            let mut app = aged(9);
            app.edit = Some(written(None, None));
            // The page's own read ended before the write went: it is no read-back.
            let d = &mut app.hub.devices[0];
            (d.write, d.ended) = (Some(WriteState::Sent { code }), Some(0x96));
            app.feed();
            assert!(!has(&mut app, "Close"), "{w:?}: waits for its answer");
            let d = &mut app.hub.devices[0];
            (d.write, d.answer_no, d.ended) = (Some(w), d.frames_seen, Some(code));
            app.feed();
            let closes = matches!(w, Answered { status: OutOfRange, .. } | NoAnswer { .. });
            assert_eq!(has(&mut app, "Close"), closes, "{w:?}: the read-back is on its way");
            app.hub.devices[0].ended = Some(0x96);
            app.feed();
            app.lang = Lang::Uk;
            let says = format!("{uk}. Значення не прочитано.");
            assert!(has(&mut app, &says), "{says}: {}", drawn(&ctx, &mut app));
            app.lang = Lang::En;
            let says = format!("{en}. The value was not read back.");
            assert!(has(&mut app, &says), "{says}: {}", drawn(&ctx, &mut app));
            assert!(has(&mut app, "Read back"), "{w:?}: it can still be asked for");
            // A value that comes after all is the read-back.
            let open = app.edit.clone();
            sends(&mut app, 0, (*SETTINGS).into());
            assert!(matches!(app.edit.as_ref().unwrap().stage, Stage::Done { .. }), "{w:?}");
            app.edit = open;
            app.hub.devices[0].frame_no = [0; 3];
            click(&ctx, &mut app, "Close", 0);
            assert!(app.edit.is_none(), "{w:?}: closed");
            click(&ctx, &mut app, "Edit", 0);
            assert!(app.edit.is_some_and(|e| e.stage == Stage::Editing), "another one starts");
        }
    }

    /// With two batteries whose settings differ, an edit of the second is judged by its settings
    /// and limits, goes to it and reads its value back; the first gets nothing.
    #[test]
    fn the_second_battery_is_the_one_edited() {
        use jkpulse::frame::AckStatus::Accepted;
        let ctx = fonts();
        let mut app = App::with(Lang::En, Page::Settings, demo_hub2(), Some(1));
        (app.group, app.viewed) = ("Active Balancer", Some((Page::Settings, Some(1))));
        let mut second = *SETTINGS;
        poke(&mut second, "balance_trigger_delta", &20u32.to_le_bytes());
        poke(&mut second, "charge_otp", &400i32.to_le_bytes());
        poke(&mut second, "discharge_otp", &900i32.to_le_bytes());
        let d = &mut app.hub.devices[1];
        d.settings = Some(second.into());
        d.settings_at = Some(Came::ago(Duration::from_secs(11)));
        let sent = |app: &mut App| {
            let d = &mut app.hub.devices;
            [d[0].last_sent.take(), d[1].last_sent.take()].map(|r| r.map(|r| r.code()))
        };
        let on2 = |key: &str, text: &str| {
            let f = field(key).unwrap();
            let mut e = Edit::new(1, f, &f.read(frame_of(f, &second.into(), &(*INFO).into())));
            e.text = text.into();
            e
        };
        // Its own old settings are read again, its own frame is "Was".
        apply(&mut app.hub, 1, &mut app.edit, Some(Act::Start(on2("balance_trigger_delta", ""))));
        assert_eq!(sent(&mut app), [None, Some(0x96)]);
        sends(&mut app, 1, second.into());
        assert!(drawn(&ctx, &mut app).contains("Was 0.020 V"));
        // Its limits: 45 °C is above its 40 and below the first one's 50; 85 °C is below its 90
        // and above the first one's. Its name confirms a Service field.
        let named = |key: &str, name: &str| {
            let mut e = on2(key, "10");
            e.typed_name = name.into();
            e
        };
        for (mut e, goes) in [
            (on2("charge_otp_recovery", "45"), false),
            (on2("discharge_otp_recovery", "85"), true),
            (named("emergency_duration", "JK-TEST"), false),
            (named("emergency_duration", "JK-TEST-2"), true),
        ] {
            write(&mut app.hub, &mut e);
            let [first, second] = sent(&mut app);
            assert_eq!((first, second.is_some()), (None, goes), "{} {}", e.key, e.typed_name);
            app.hub.devices[1].write = None;
        }
        // The write goes to it alone, and its frame alone is the read-back.
        app.edit = Some(on2("balance_trigger_delta", "0.021"));
        apply(&mut app.hub, 1, &mut app.edit, Some(Act::Write));
        assert_eq!(sent(&mut app), [None, Some(0x06)]);
        let stage = |app: &App| app.edit.as_ref().unwrap().stage.clone();
        let before = Some(Value::Num(0.020));
        assert_eq!(stage(&app), Stage::Sent { code: 0x06, before });
        app.hub.devices[0].frame_no = [90; 3];
        let d = &mut app.hub.devices[1];
        d.write = Some(WriteState::Answered { code: 0x06, status: Accepted, certain: true });
        d.answer_no = d.frames_seen;
        app.feed();
        assert_eq!(stage(&app), Stage::Accepted { code: 0x06 }, "the first one's frame");
        poke(&mut second, "balance_trigger_delta", &21u32.to_le_bytes());
        sends(&mut app, 1, second.into());
        let read_back = Value::Num(0.021);
        assert_eq!(stage(&app), Stage::Done { read_back, matches: true });
    }

    /// Edit, Cancel, Close and Read back show the mouse and the keyboard's focus.
    #[test]
    fn the_buttons_show_mouse_and_focus() {
        use each_shows_mouse_and_focus as each;
        let n = each("Edit", |ui, p| {
            small(ui, p, "Edit", None);
        });
        assert_eq!(n, 1);
        let n = each("Cancel", |ui, p| {
            button(ui, p, "Cancel");
        });
        assert_eq!(n, 1);
        let mut e = demo_edit("balance_trigger_delta", "0.011");
        e.stage = Stage::NoAnswer;
        let n = each("Close, Read back", |ui, p| outcome(ui, p, Lang::En, &e, None, &mut None));
        assert_eq!(n, 2);
    }

    /// Esc closes an open help alone, the next one cancels the edit, a field's and a command's,
    /// also while its value is being typed. One that was sent stays.
    #[test]
    fn esc_cancels_an_edit_that_was_not_sent() {
        let ctx = fonts();
        let field = || demo_edit("balance_trigger_delta", "0.011");
        let edits = [
            (Page::Settings, field(), "0.011"),
            (Page::Service, demo_cmd("current_calibration", "123", ""), "123"),
        ];
        for (page, e, typed) in edits {
            let mut app = aged(0);
            (app.page, app.edit) = (page, Some(e));
            let esc = |app: &mut App| drop(drawn_at(&ctx, app, WHOLE, vec![key(Key::Escape)]));
            click(&ctx, &mut app, typed, 0);
            assert!(ctx.text_edit_focused(), "{page:?}: typing");
            let help_id = help::id(&app.edit.as_ref().unwrap().key);
            egui::Popup::open_id(&ctx, help_id);
            drawn(&ctx, &mut app);
            assert!(egui::Popup::is_id_open(&ctx, help_id), "{page:?}: the help is open");
            esc(&mut app);
            assert!(!egui::Popup::is_id_open(&ctx, help_id), "{page:?}: the help first");
            assert!(app.edit.is_some(), "{page:?}: the help alone");
            esc(&mut app);
            assert!(app.edit.is_none(), "{page:?}: then the edit");
        }
        for stage in [Stage::NoAnswer, Stage::Unknown] {
            let mut app = aged(0);
            let mut e = field();
            e.stage = stage;
            app.edit = Some(e);
            drawn_at(&ctx, &mut app, WHOLE, vec![key(Key::Escape)]);
            assert!(app.edit.is_some(), "it was sent");
        }
        let mut app = aged(0);
        let mut e = field();
        e.sent(0x06, None);
        app.edit = Some(e);
        app.hub.devices[0].write = Some(WriteState::Sent { code: 0x06 });
        drawn_at(&ctx, &mut app, WHOLE, vec![key(Key::Escape)]);
        assert!(app.edit.is_some(), "it waits for its answer");
    }

    /// A typed value and a typed name stand in the middle of their boxes.
    #[test]
    fn typed_text_stands_in_the_middle_of_its_box() {
        let ctx = fonts();
        let edits = [
            (Page::Settings, demo_edit("balance_trigger_delta", "0.011"), "0.011"),
            (Page::Service, demo_cmd("current_calibration", "123", ""), "123"),
            (Page::Service, demo_cmd("restart", "", "typed"), "typed"),
        ];
        for (page, e, typed) in edits {
            let mut app = aged(0);
            (app.page, app.edit) = (page, Some(e));
            drawn(&ctx, &mut app);
            let all = drawn_at(&ctx, &mut app, WHOLE, vec![]);
            let text = all.iter().find(|(t, _)| t == typed).expect("the text").1;
            let inside = |w: &egui::WidgetRect| w.rect.contains_rect(text);
            let input = stops(&ctx).into_iter().find(inside).expect("its box").rect;
            let off = text.center().y - input.center().y;
            assert!(input.height() >= 30.0 && off.abs() < 1.5, "{typed}: {off} off, {input:?}");
        }
    }
}
