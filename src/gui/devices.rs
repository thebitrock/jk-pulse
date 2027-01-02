//! The Devices page: the search for the JK BMSes nearby, on a thread of its own (the window never
//! waits on Bluetooth), what it found (Connect), and the devices connected: their link in words,
//! Show (the device the pages show), Disconnect or Connect again. Several at once.

use super::i18n::Lang;
use super::settings::{boxed, called, small};
use super::theme::{GAP, Pal, bold, card, note, pill, primary, separator};
use super::tray::HIDES;
use super::{Faults, link_words, rssi, signal};
use eframe::egui::{self, Align, Color32, Layout, RichText};
use jkpulse::bt::{Found, SEPARATE_FFE1};
use jkpulse::fields::{Value, field};
use jkpulse::hub::{ConnectError, Device, Hub, LinkState};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

/// How long a search listens at most, in seconds.
const SEARCH: u64 = 12;

/// What the search's thread sends: what it has heard so far (every 100 ms), then its result.
pub enum Heard {
    So(Vec<Found>),
    Done(io::Result<Vec<Found>>),
}

/// The search for the BMSes nearby.
pub enum Search {
    Idle,
    /// On its thread since `since`; `stop` ends it at its next look (100 ms), also while the
    /// system's Bluetooth does not answer.
    Running { rx: Receiver<Heard>, stop: Arc<AtomicBool>, since: Instant, heard: Vec<Found> },
    Done(io::Result<Vec<Found>>),
}

impl Search {
    /// Starts a search on a thread of its own (`bt::scan_until`), unless one runs; it asks for
    /// a repaint each time it sends.
    pub fn start(&mut self, ctx: &egui::Context) {
        if matches!(self, Search::Running { .. }) {
            return;
        }
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (flag, so, c, ctx) = (stop.clone(), tx.clone(), ctx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = jkpulse::bt::scan_until(SEARCH, move |heard| {
                let _ = so.send(Heard::So(heard.to_vec()));
                c.request_repaint();
                flag.load(Relaxed)
            });
            let _ = tx.send(Heard::Done(r));
            ctx.request_repaint();
        });
        *self = Search::Running { rx, stop, since: Instant::now(), heard: vec![] };
    }

    /// Ends the search at its next look; what it heard stays listed.
    pub fn stop(&self) {
        if let Search::Running { stop, .. } = self {
            stop.store(true, Relaxed);
        }
    }

    pub fn running(&self) -> bool {
        matches!(self, Search::Running { .. })
    }

    /// Takes in what the search's thread sent; never waits.
    pub fn poll(&mut self) {
        let Search::Running { rx, heard, .. } = self else { return };
        let end = loop {
            match rx.try_recv() {
                Ok(Heard::So(v)) => *heard = v,
                Ok(Heard::Done(r)) => break r,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    break Err(io::Error::other(Gone));
                }
            }
        };
        *self = Search::Done(end);
    }

    /// The BMSes to list: those heard so far while it runs, else what the last search found.
    fn found(&self) -> &[Found] {
        match self {
            Search::Running { heard, .. } => heard,
            Search::Done(Ok(v)) => v,
            _ => &[],
        }
    }
}

/// The search's thread ended without its result: said in the window's language.
#[derive(Debug)]
struct Gone;

impl std::fmt::Display for Gone {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the search ended without a result")
    }
}

impl std::error::Error for Gone {}

/// What a click on the page asks for (`App` does it).
pub enum Act {
    Search,
    Stop,
    Connect(Found),
    Disconnect(usize),
    /// Connect an `Off` device again.
    Reconnect(usize),
    /// Take an `Off` device off the page and out of what is remembered.
    Forget(usize),
    /// Make it the device the pages show.
    Show(usize),
    /// The icon in the tray, on or off.
    Tray(bool),
}

/// What the page says about a search's result: nothing when it found a BMS; for none found and
/// for an error, a sentence with what to check (on Linux also `bluetoothd`, the adapter and the
/// supervision timeout of spec 5). For none found first that a BMS takes one connection: while
/// the JK app holds it, it does not advertise (spec 5; seen on the bench, 2026-12-21).
pub fn scan_message(r: &io::Result<Vec<Found>>, l: Lang) -> Option<String> {
    message(r, l, cfg!(target_os = "linux"))
}

/// `scan_message` with the system given (tests: both).
fn message(r: &io::Result<Vec<Found>>, l: Lang, linux: bool) -> Option<String> {
    let head = match r {
        Ok(v) if !v.is_empty() => return None,
        Ok(_) => {
            let none = l.t("No JK BMS found nearby.", "Поруч не знайдено жодної JK BMS.");
            format!("{none} {}", one_link(l, true))
        }
        Err(e) => {
            let why = match e.get_ref().is_some_and(|x| x.is::<Gone>()) {
                true => l.t("it ended without a result", "він завершився без результату").into(),
                false => {
                    let e = e.to_string();
                    system(l, &e).map_or(e, String::from)
                }
            };
            let failed = l.t("The search failed:", "Пошук не вдався:");
            format!("{failed} {}.", why.trim_end_matches('.'))
        }
    };
    let near = l.t(
        "Check that the battery is on and bring this PC closer to it.",
        "Перевірте, що батарею ввімкнено, і розташуйте цей ПК ближче до неї.",
    );
    let system = match linux {
        true => l.t(
            "On Linux, bluetoothd must be running and the adapter on (bluetoothctl show). A link \
             that drops in its first seconds holds better with [LE] \
             ConnectionSupervisionTimeout=500 in /etc/bluetooth/main.conf (then restart \
             bluetoothd).",
            "У Linux має працювати bluetoothd, а адаптер має бути ввімкнений (bluetoothctl show). \
             Зв'язок, що обривається в перші секунди, краще тримається з [LE] \
             ConnectionSupervisionTimeout=500 у /etc/bluetooth/main.conf (після цього \
             перезапустіть bluetoothd).",
        ),
        false => l.t(
            "Check that Bluetooth is on in the system settings.",
            "Перевірте, що Bluetooth увімкнено в налаштуваннях системи.",
        ),
    };
    Some(format!("{head} {near} {system}"))
}

/// A BMS takes one Bluetooth connection (spec 5): for the `search`, why it may not be heard;
/// for the devices connected, who cannot connect meanwhile.
fn one_link(l: Lang, search: bool) -> &'static str {
    match search {
        true => l.t(
            "A BMS takes one Bluetooth connection at a time: while the JK app (or another \
             client) is connected to it, it does not show up here, so close that first.",
            "BMS приймає лише одне з'єднання Bluetooth: поки до неї підключений застосунок JK \
             (чи інший клієнт), її тут не видно, тож спершу закрийте його.",
        ),
        false => l.t(
            "A BMS takes one Bluetooth connection at a time: while JK Pulse is connected to it, \
             the JK app and other Bluetooth clients cannot connect.",
            "BMS приймає лише одне з'єднання Bluetooth: поки JK Pulse підключений до неї, \
             застосунок JK та інші клієнти Bluetooth підключитися не можуть.",
        ),
    }
}

/// Names that tell devices apart (M12): each `(name, id, own)` as its name, and when another
/// has the same name, " · " and a tail: its own name (`device_name`, user data) when set and
/// unlike its twins', else the last 4 letters and digits of its id (on Linux the address: on
/// screen only, never in a commit or a committed picture).
pub(super) fn apart(items: &[(&str, &str, Option<&str>)]) -> Vec<String> {
    let tail = |&(name, id, own): &(&str, &str, Option<&str>)| {
        let twins: Vec<_> = items.iter().filter(|x| x.0 == name).collect();
        if twins.len() < 2 {
            return name.to_string();
        }
        let alike = |o: &str| twins.iter().filter(|x| x.2 == Some(o)).count() > 1;
        let tail = match own.filter(|o| !o.is_empty() && !alike(o)) {
            Some(o) => o.to_string(),
            None => {
                let id: Vec<char> = id.chars().filter(char::is_ascii_alphanumeric).collect();
                id[id.len().saturating_sub(4)..].iter().collect()
            }
        };
        format!("{name} · {tail}")
    };
    items.iter().map(tail).collect()
}

/// The text of `key` in `info`, if there and not empty.
fn info_text(info: Option<&[u8; 300]>, key: &str) -> Option<String> {
    let f = field(key)?;
    match f.read(info?) {
        Value::Text(t) if !t.is_empty() => Some(t),
        _ => None,
    }
}

/// The hub's devices as the bar and this page name them (`apart`). A device whose scan heard
/// no name is shown by its model, from its Info frame, instead of `UNNAMED`: a scan carries
/// no model, so this is the first name the device itself gives. With no Info frame yet, or
/// no model in it, `UNNAMED` stands.
pub(super) fn names(l: Lang, hub: &Hub) -> Vec<String> {
    let owns: Vec<Option<String>> =
        hub.devices.iter().map(|d| info_text(d.info.as_deref(), "device_name")).collect();
    // A forgotten one is not shown: it is nobody's twin.
    let labels: Vec<String> = hub
        .devices
        .iter()
        .map(|d| if d.forgotten { String::new() } else { shown_name(l, d) })
        .collect();
    let items: Vec<_> = hub
        .devices
        .iter()
        .zip(&labels)
        .zip(&owns)
        .map(|((d, n), o)| (n.as_str(), d.found.id.as_str(), o.as_deref()))
        .collect();
    apart(&items)
}

/// What a battery is called while neither its name nor its model is known.
const UNNAMED: (&str, &str) = ("Unnamed battery", "Батарея без назви");

/// A hub device's name as shown: its advertised name, else its model from the Info frame,
/// else `UNNAMED`.
fn shown_name(l: Lang, d: &Device) -> String {
    if !d.found.name.is_empty() {
        return d.found.name.clone();
    }
    info_text(d.info.as_deref(), "model").unwrap_or_else(|| l.t(UNNAMED.0, UNNAMED.1).into())
}

/// A scan's `f` as shown in "Batteries nearby": its advertised name, else the name or the
/// model a battery of this id already has from an earlier connection, else `UNNAMED`.
fn nearby_name(l: Lang, hub: &Hub, f: &Found) -> String {
    if !f.name.is_empty() {
        return f.name.clone();
    }
    if let Some(d) = hub.devices.iter().find(|d| d.found.id == f.id) {
        if !d.found.name.is_empty() {
            return d.found.name.clone();
        }
        if let Some(model) = info_text(d.info.as_deref(), "model") {
            return model;
        }
    }
    l.t(UNNAMED.0, UNNAMED.1).into()
}

/// The page: the devices connected (if any), then the search and what it found. `wait`: why
/// Show cannot change the device now (`switch_wait`).
pub fn show(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    hub: &Hub,
    search: &Search,
    cur: Option<usize>,
    wait: Option<&str>,
    tray: bool,
) -> Option<Act> {
    let mut act = None;
    if hub.devices.iter().any(|d| !d.forgotten) {
        card(ui, p, |ui| connected(ui, p, l, hub, cur, wait, &mut act));
        ui.add_space(GAP);
    }
    card(ui, p, |ui| nearby(ui, p, l, hub, search, &mut act));
    ui.add_space(GAP);
    let (name, what) = match HIDES {
        true => (
            l.t("Minimize to the tray", "Згортати в трей"),
            l.t(
                "The window hides and JK Pulse goes on; its icon tells the charge",
                "Вікно ховається, а JK Pulse працює далі; заряд показує значок",
            ),
        ),
        false => (
            l.t("Icon in the tray", "Значок у треї"),
            l.t(
                "Point at it to see the charge. Some desktops show no tray icons",
                "Наведіть на нього курсор, щоб побачити заряд. Деякі стільниці не показують \
                 значків у треї",
            ),
        ),
    };
    let mut on = tray;
    if ui.checkbox(&mut on, name).changed() {
        act = Some(Act::Tray(on));
    }
    note(ui, p, what, 12.0);
    ui.add_space(GAP);
    about(ui, p, l);
    act
}

/// The foot of the page: what a bug report names. The address is text, to be selected and copied:
/// this build of eframe opens no links.
fn about(ui: &mut egui::Ui, p: Pal, l: Lang) {
    let unofficial = l.t(
        "unofficial, not affiliated with JK BMS / Jikong",
        "неофіційна програма, не пов'язана з JK BMS / Jikong",
    );
    note(ui, p, format!("JK Pulse {} · {unofficial}", env!("CARGO_PKG_VERSION")), 12.0);
    note(ui, p, env!("CARGO_PKG_REPOSITORY"), 12.0);
}

/// A card's title, `right` at its right (added right to left).
fn title(ui: &mut egui::Ui, p: Pal, text: &str, right: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.label(RichText::new(text).size(16.0).family(bold()).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

/// A device's row: its `name`, the mark of its `faults` (and its text) and RSSI at the left
/// (`frozen`: the search's, while connected), `right` at the right (added right to left).
fn device_row(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    (f, name, faults, frozen): (&Found, &str, Option<(Faults, String)>, bool),
    right: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.label(RichText::new(name).size(14.5).family(bold()).color(p.text));
        // What is left out keeps its place among the ids: the buttons' focus stays.
        match &faults {
            Some((x, text)) => {
                let (fg, bg) = x.colours(p);
                ui.scope(|ui| pill(ui, text, fg, bg)).response.on_hover_text(x.hover());
            }
            None => ui.skip_ahead_auto_ids(1),
        }
        // The widest row (a link lost, at 900 px) has no room for both.
        let room = !faults.is_some_and(|(x, _)| x.is_old());
        match f.rssi.filter(|_| room) {
            Some(r) if frozen => signal(ui, p, l, r),
            Some(r) => {
                ui.label(RichText::new(rssi(l, r)).size(13.0).color(p.muted));
            }
            None => ui.skip_ahead_auto_ids(1),
        }
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

/// The state of `d`'s link as a pill; without one, the wait before the next connect (why:
/// `failure`, `dropped`).
fn state(ui: &mut egui::Ui, p: Pal, l: Lang, d: &Device) {
    let (fg, words) = link_words(p, l, d);
    match d.state {
        LinkState::Ready => pill(ui, words, fg, p.green_bg),
        LinkState::Connecting | LinkState::Handshake => pill(ui, words, fg, p.warn_bg),
        LinkState::Off => pill(ui, words, fg, p.grey_bg),
        LinkState::Lost { retry_at, .. } => {
            let left = retry_at.saturating_duration_since(Instant::now()).as_secs();
            let none = match d.connect_error {
                Some(_) => l.t("Not connected, next try in", "Не підключено, нова спроба за"),
                None => l.t("Link lost, next try in", "Зв'язок втрачено, нова спроба за"),
            };
            let t = format!("{none} {left} {}", l.unit("s"));
            pill(ui, &t, p.warn, p.warn_bg);
        }
    }
}

/// The usual failures of Bluetooth in Ukrainian, by the transports' words and the system's own
/// (`att.rs`, `bt.rs`, `win.rs`): `None` for one not known, and in English, where they are words
/// already. The row keeps the system's on the hover.
fn system(l: Lang, e: &str) -> Option<&'static str> {
    // Our transports' words first: the system's text follows them.
    const KNOWN: [(&str, &str); 18] = [
        ("the BMS is out of range", "BMS поза зоною досяжності або її тримає інша програма"),
        // Windows (`win::status`, `win::winrt_error`).
        (": unreachable", "BMS поза зоною досяжності або її тримає інша програма"),
        ("finding the device: nothing found", "Windows не знаходить BMS: вона поза зоною?"),
        (": access denied", "Windows не дає доступу до BMS"),
        ("Windows shows no service FFE0", "Windows не бачить у пристрої сервісу FFE0"),
        ("adapter is off or gone", "Bluetooth-адаптер вимкнений або від'єднаний"),
        ("refused the connection", "Bluetooth-адаптер або BMS відхилили з'єднання"),
        ("busy with another connection", "Bluetooth-адаптер або BMS зайняті іншим з'єднанням"),
        ("no Bluetooth adapter", "Bluetooth-адаптера не знайдено"),
        ("Bluetooth is switched off", "Bluetooth вимкнено"),
        ("did not answer in time", "Bluetooth системи не відповів вчасно"),
        ("no answer to ATT request", "BMS не відповіла вчасно"),
        ("link lost", "зв'язок обірвався"),
        ("link closed", "зв'язок обірвався"),
        ("the link dropped while opening", "зв'язок обірвався під час підключення"),
        ("Connection reset by peer", "зв'язок обірвався"),
        ("Connection timed out", "час очікування з'єднання минув"),
        ("Permission denied", "немає дозволу на Bluetooth"),
    ];
    let found = KNOWN.iter().find(|k| e.contains(k.0));
    found.map(|k| k.1).filter(|_| l == Lang::Uk)
}

/// Why a link is lost, in words.
fn dropped(l: Lang, reason: &str) -> String {
    match reason {
        jkpulse::hub::LOST => l.t(
            "The link dropped, or the BMS was silent for 20 s.",
            "Зв'язок обірвався, або BMS мовчала 20 с.",
        ),
        os => system(l, os).unwrap_or(os),
    }
    .into()
}

/// What a device's row says under it about its last failed connect, its colour, and the details
/// for a line of their own. A passing failure (the hub tries again): muted, the transport's own
/// words (English, as the OS's texts are). A lasting one (the hub gave up; Connect tries once more
/// by hand): red, a sentence of ours in the window's language that says what is the matter, the
/// transport's words as the details, unless the sentence says the same.
fn failure(p: Pal, l: Lang, e: &ConnectError) -> (Color32, String, Option<String>) {
    let head = l.t("Could not connect:", "Не вдалося підключитися:");
    if !e.lasting {
        let why = system(l, &e.reason).unwrap_or(&e.reason);
        return (p.muted, format!("{head} {why}"), None);
    }
    // The one case known by heart (`bt::no_ffe1_pair`, btleplug on macOS, matched as `LOST` is);
    // any other lasting failure is the module's or the adapter's (a raw OS error of that kind
    // counts too): said without blaming either, with the system's words.
    let known = e.reason == SEPARATE_FFE1;
    let why = match known {
        true => l.t(
            "This Bluetooth module has separate write and notify characteristics, which JK Pulse \
             does not support on macOS yet. It should work on Linux and Windows.",
            "Цей Bluetooth-модуль має окремі характеристики для запису й сповіщень; на macOS їх \
             ще не підтримано. На Linux і Windows має працювати.",
        ),
        false => l.t(
            "JK Pulse cannot use this Bluetooth module or adapter as it is.",
            "JK Pulse не може працювати з цим Bluetooth-модулем чи адаптером у теперішньому \
             вигляді.",
        ),
    };
    let details = || format!("{} {}", l.t("Details:", "Подробиці:"), e.reason);
    (p.danger, format!("{head} {why}"), (!known).then(details))
}

/// The devices of the hub, those remembered from an earlier run too, each with its link, Show (or
/// "Shown" for the current one) and Disconnect (or Connect and Forget for one that is off).
fn connected(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    hub: &Hub,
    cur: Option<usize>,
    wait: Option<&str>,
    act: &mut Option<Act>,
) {
    title(ui, p, l.t("Your batteries", "Мої батареї"), |_| {});
    if hub.devices.iter().any(|d| d.state != LinkState::Off) {
        note(ui, p, one_link(l, false), 13.0);
        ui.add_space(4.0);
    }
    let names = names(l, hub);
    // A button that waits (`wait`) is on the card.
    let mut waits = false;
    let shown = hub.devices.iter().enumerate().filter(|(_, d)| !d.forgotten);
    for (n, (i, d)) in shown.enumerate() {
        if n > 0 {
            separator(ui, p);
        }
        // The pill of a battery with no link says already that the readings are old.
        let lost = matches!(d.state, LinkState::Lost { .. });
        let faults = Faults::of(l, d).map(|x| {
            let text = if lost { x.count() } else { x.or_old(l, x.count()) };
            (x, text)
        });
        // Its RSSI is the search's: never updated while connected.
        device_row(ui, p, l, (&d.found, &names[i], faults, true), |ui| {
            let mut press = |ui: &mut egui::Ui, t: &str, off: Option<&str>| {
                waits |= off.is_some();
                called(ui, &format!("{t}: {}", names[i]), |ui| small(ui, p, t, off))
            };
            let (t, go) = match d.state {
                LinkState::Off => (l.t("Connect", "Підключити"), Act::Reconnect(i)),
                _ => (l.t("Disconnect", "Відключити"), Act::Disconnect(i)),
            };
            if press(ui, t, None) {
                *act = Some(go);
            }
            // While it records, Stop comes first (the Charts page).
            if d.state == LinkState::Off
                && d.recording().is_none()
                && press(ui, l.t("Forget", "Забути"), wait.filter(|_| cur == Some(i)))
            {
                *act = Some(Act::Forget(i));
            }
            if cur == Some(i) {
                pill(ui, l.t("Shown", "Показано"), p.accent, p.grey_bg);
            } else if press(ui, l.t("Show", "Показати"), wait) {
                *act = Some(Act::Show(i));
            }
            state(ui, p, l, d);
            if d.recording().is_some() {
                pill(ui, l.t("● Recording", "● Запис"), p.danger, p.grey_bg);
            }
        });
        // A failed connect's line gives the lost link's reason too.
        let line = match (&d.connect_error, &d.state) {
            (Some(e), _) => Some(failure(p, l, e)),
            (None, LinkState::Lost { reason, .. }) => Some((p.muted, dropped(l, reason), None)),
            _ => None,
        };
        // The system's own words, where the line says them in the window's.
        let reason = match (&d.connect_error, &d.state) {
            (Some(e), _) => Some(&e.reason).filter(|_| !e.lasting),
            (None, LinkState::Lost { reason, .. }) => Some(reason),
            _ => None,
        };
        let hover = reason.filter(|r| system(l, r).is_some());
        // The rows below keep their ids, and so the focus, with two lines, one or none.
        let mut left = 2;
        if let Some((colour, text, details)) = line {
            let r = ui.label(RichText::new(text).size(13.0).color(colour));
            if let Some(h) = hover {
                r.on_hover_text(h);
            }
            left -= 1;
            if let Some(t) = details {
                note(ui, p, t, 13.0);
                left -= 1;
            }
            ui.add_space(6.0);
        }
        ui.skip_ahead_auto_ids(left);
    }
    // Below the rows: nothing moves under the pointer.
    if let Some(why) = wait.filter(|_| waits) {
        note(ui, p, format!("{why}."), 13.0);
    }
}

/// The search: Search or Stop, what it found (Connect, or the link of one connected already),
/// and what to check when it found nothing or failed.
fn nearby(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    hub: &Hub,
    search: &Search,
    act: &mut Option<Act>,
) {
    title(ui, p, l.t("Batteries nearby", "Батареї поруч"), |ui| match search {
        Search::Running { since, .. } => {
            if small(ui, p, l.t("Stop", "Зупинити"), None) {
                *act = Some(Act::Stop);
            }
            let left = SEARCH.saturating_sub(since.elapsed().as_secs());
            let t = l.t("Searching, {n} s left", "Шукаю, ще {n} с");
            let t = t.replace("{n}", &left.to_string());
            ui.label(RichText::new(t).size(14.0).color(p.muted));
            ui.add(egui::Spinner::new().size(16.0).color(p.accent));
        }
        _ => {
            if primary(ui, p, l.t("Search", "Шукати"), true, None) {
                *act = Some(Act::Search);
            }
        }
    });
    let hint = l.t(
        "JK BMSes in range (service FFE0). A search lasts up to 12 s; Connect ends it.",
        "JK BMS у зоні досяжності (сервіс FFE0). Пошук триває до 12 с; «Підключити» його зупиняє.",
    );
    note(ui, p, hint, 13.0);
    if let Search::Done(r) = search
        && let Some(m) = scan_message(r, l)
    {
        ui.add_space(6.0);
        let box_ = ui.scope(|ui| boxed(ui, format!("⚠ {m}"), p.warn, p.warn_bg)).response;
        if let Err(e) = r
            && system(l, &e.to_string()).is_some()
        {
            box_.on_hover_text(e.to_string());
        }
    }
    let found = search.found();
    let labels: Vec<String> = found.iter().map(|f| nearby_name(l, hub, f)).collect();
    let items: Vec<_> =
        found.iter().zip(&labels).map(|(f, n)| (n.as_str(), f.id.as_str(), None)).collect();
    let names = apart(&items);
    for (n, f) in found.iter().enumerate() {
        device_row(ui, p, l, (f, &names[n], None, false), |ui| {
            let on = hub.devices.iter().find(|d| d.found.id == f.id);
            match on.filter(|d| d.state != LinkState::Off) {
                Some(d) => state(ui, p, l, d),
                None => {
                    // The same battery may stand above, with a Connect of its own.
                    let from = l.t("Connect from the search", "Підключити з пошуку");
                    let name = format!("{from}: {}", names[n]);
                    let t = l.t("Connect", "Підключити");
                    if called(ui, &name, |ui| small(ui, p, t, None)) {
                        *act = Some(Act::Connect(f.clone()));
                    }
                }
            }
        });
        if n + 1 < found.len() {
            separator(ui, p);
        }
    }
    // Below the rows: nothing moves under the pointer.
    let named = |f: &Found| !f.name.is_empty();
    let known = |f: &Found| hub.devices.iter().any(|d| d.found.id == f.id && named(&d.found));
    if found.iter().any(|f| !named(f) && !known(f)) {
        ui.add_space(6.0);
        // Connected, it is shown by its model already.
        if labels.iter().any(|n| n == l.t(UNNAMED.0, UNNAMED.1)) {
            note(ui, p, l.t(CONNECT_IT.0, CONNECT_IT.1), 13.0);
        }
        note(ui, p, l.t(NAME_IT.0, NAME_IT.1), 13.0);
    }
}

/// Under the search's rows while one is of a battery without a name: how to learn which it is,
/// and where to give it a name.
const CONNECT_IT: (&str, &str) = (
    "Not sure which battery it is? Press Connect: its name or model will appear instead of \
     \"Unnamed battery\".",
    "Не впевнені, що це за батарея? Натисніть «Підключити», і замість «Батарея без назви» \
     з'явиться її назва або модель.",
);
const NAME_IT: (&str, &str) = (
    "To give it a name of your own, connect and change \"Bluetooth name\" on the Device page. The \
     JK app can do it too.",
    "Щоб дати їй власну назву, підключіться та змініть «Назва Bluetooth» на сторінці \
     «Пристрій». Це можна зробити і в застосунку JK.",
);

#[cfg(test)]
mod tests {
    use super::*;

    /// The search takes in what its thread heard, then its result; a thread that ended without
    /// one ends the search with an error, said as any other.
    #[test]
    fn search_takes_in_what_its_thread_sent() {
        let one = Found { name: "JK-TEST".into(), id: "t".into(), rssi: Some(-60), random: false };
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (since, heard) = (Instant::now(), vec![]);
        let mut s = Search::Running { rx, stop: stop.clone(), since, heard };
        s.poll();
        assert!(s.running() && s.found().is_empty());
        tx.send(Heard::So(vec![one.clone()])).unwrap();
        s.poll();
        assert!(s.running() && s.found() == [one.clone()], "heard so far");
        s.stop();
        assert!(stop.load(Relaxed), "its thread stops at its next look");
        tx.send(Heard::Done(Ok(vec![one.clone()]))).unwrap();
        s.poll();
        assert!(!s.running() && s.found() == [one], "done");
        let mut s = Search::Running {
            rx: channel().1,
            stop: Arc::default(),
            since: Instant::now(),
            heard: vec![],
        };
        s.poll();
        let Search::Done(r) = &s else { panic!("still running") };
        let said = scan_message(r, Lang::Uk).unwrap();
        assert!(said.starts_with("Пошук не вдався: він завершився без результату."), "{said}");
    }

    /// Bluetooth's usual errors read in Ukrainian; another stays in the system's words.
    #[test]
    fn usual_bluetooth_errors_in_ukrainian() {
        let att = "the BMS is out of range, or another app holds it: Host is down (os error 112)";
        assert_eq!(dropped(Lang::En, att), att);
        assert!(dropped(Lang::Uk, att).starts_with("BMS поза зоною"));
        assert_eq!(dropped(Lang::Uk, "something else"), "something else");
        // As `win.rs` words them (`winrt_error`, `status`; the module is the library's own).
        for e in [
            "finding the device: nothing found",
            "discovery: services: unreachable",
            "writing: access denied",
            "discovery: Windows shows no service FFE0",
        ] {
            assert_ne!(dropped(Lang::Uk, e), e, "not in words: {e}");
        }
        let off = Err(io::Error::other("Bluetooth is switched off"));
        let said = scan_message(&off, Lang::Uk).unwrap();
        assert!(said.starts_with("Пошук не вдався: Bluetooth вимкнено."), "{said}");
    }

    /// Review Focus 4: nothing found, or Bluetooth off, is said with the hint, never an empty
    /// list.
    #[test]
    fn scan_message_explains_empty_and_errors() {
        let one = Found { name: "JK-TEST".into(), id: "t".into(), rssi: Some(-60), random: false };
        for l in [Lang::En, Lang::Uk] {
            assert_eq!(scan_message(&Ok(vec![one.clone()]), l), None, "found: nothing to say");
            for linux in [true, false] {
                let empty = message(&Ok(vec![]), l, linux).expect("none found: a sentence");
                // One `system` does not know: the system's own words.
                let err = io::Error::other("adapter lost its way");
                let err = message(&Err(err), l, linux).expect("an error: a sentence");
                assert!(err.contains("adapter lost its way."), "the error's text: {err}");
                let dot = io::Error::other("Operation not permitted.");
                let dot = message(&Err(dot), l, linux).unwrap();
                assert!(dot.contains("not permitted. ") && !dot.contains(".."), "{dot}");
                // I1: a BMS that another client holds does not advertise: said first.
                let one = l.t("one Bluetooth connection", "одне з'єднання Bluetooth");
                let near = l.t("closer", "ближче");
                let (at, after) = (empty.find(one), empty.find(near));
                assert!(at.is_some() && at < after, "said before the distance: {empty}");
                assert!(!err.contains(one), "an error has another cause: {err}");
                for s in [&empty, &err] {
                    assert_eq!(s.contains("bluetoothd"), linux, "{s}");
                    let conf = "[LE] ConnectionSupervisionTimeout=500";
                    assert_eq!(s.contains(conf) && s.contains("/etc/bluetooth/main.conf"), linux);
                }
                assert_ne!(empty, err);
            }
        }
        let (en, uk) = (scan_message(&Ok(vec![]), Lang::En), scan_message(&Ok(vec![]), Lang::Uk));
        assert_ne!(en, uk, "both languages");
        let here = en.unwrap();
        assert_eq!(here.contains("bluetoothd"), cfg!(target_os = "linux"), "this system's hints");
    }

    /// What the page says under a row about the last failed connect: «Не вдалося підключитися»
    /// and the reason. A passing one gives the transport's own words, muted. A lasting one is
    /// said in the window's language, red, for the user to act on (never the library's name), the
    /// transport's words in a line of their own unless the sentence says the same.
    #[test]
    fn a_failed_connect_is_said_in_words_and_coloured_by_its_kind() {
        let ctx = egui::Context::default();
        let p = super::super::theme::pal(&ctx);
        let said = |l, reason: &str, lasting| {
            failure(p, l, &ConnectError { reason: reason.into(), lasting })
        };
        let os = "Operation not permitted";
        let heads = [(Lang::En, "Could not connect:"), (Lang::Uk, "Не вдалося підключитися:")];
        for (l, head) in heads {
            assert_eq!(said(l, os, false), (p.muted, format!("{head} {os}"), None));
            let lasting = [SEPARATE_FFE1, "discovery: FFE1 has no CCCD", "FFE1 has no notify"];
            for why in lasting {
                let (c, text, details) = said(l, why, true);
                assert!(c == p.danger && text.starts_with(head), "{text}");
                assert!(!text.contains("btleplug") && !text.contains(why), "{text}");
                let want = format!("{} {why}", l.t("Details:", "Подробиці:"));
                assert_eq!(details, (why != SEPARATE_FFE1).then_some(want));
            }
        }
        // The one case known by heart (btleplug, macOS only now) says what to do: another
        // system, where it should work.
        let (_, en, _) = said(Lang::En, SEPARATE_FFE1, true);
        assert!(en.contains("on macOS yet") && !en.contains("Windows and macOS"), "{en}");
        assert!(en.contains("should work on Linux and Windows."), "{en}");
        let (_, uk, _) = said(Lang::Uk, SEPARATE_FFE1, true);
        assert!(uk.contains("на macOS") && !uk.contains("Windows і macOS"), "{uk}");
        assert!(uk.contains("На Linux і Windows має працювати."), "{uk}");
        // Any other lasting one: the module or the adapter (a raw OS error can be lasting too),
        // blaming neither and naming no characteristic; the system's words are the details.
        for why in ["FFE1 has no notify property", "Operation not supported"] {
            let (_, en, _) = said(Lang::En, why, true);
            assert!(en.contains("this Bluetooth module or adapter as it is"), "{en}");
            assert!(!en.contains("FFE1") && !en.contains("Linux"), "{en}");
            let (_, uk, _) = said(Lang::Uk, why, true);
            assert!(uk.contains("модулем чи адаптером") && !uk.contains("FFE1"), "{uk}");
        }
        assert_ne!(said(Lang::En, os, true).1, said(Lang::En, SEPARATE_FFE1, true).1);
        assert_ne!(p.danger, p.muted);
    }

    /// M12: two devices of one name get a tail that tells them apart: their own names when
    /// those differ, else the end of the id (separators left out); one name alone, none.
    #[test]
    fn twins_are_told_apart() {
        let names = |items: &[(&str, &str, Option<&str>)]| apart(items);
        let two = [
            ("JK-01", "AA:BB:CC:00:00:01", Some("pack 1")),
            ("JK-01", "AA:BB:CC:00:00:02", Some("pack 2")),
            ("JK-02", "AA:BB:CC:00:00:03", Some("pack 1")),
        ];
        assert_eq!(names(&two), ["JK-01 · pack 1", "JK-01 · pack 2", "JK-02"]);
        // Their own names alike, or one unset: the id's end.
        let id = |n| format!("AA:BB:CC:00:00:0{n}");
        let (a, b) = (id(1), id(2));
        let same = [("JK-01", a.as_str(), Some("p")), ("JK-01", b.as_str(), Some("p"))];
        assert_eq!(names(&same), ["JK-01 · 0001", "JK-01 · 0002"]);
        let unset = [("JK-01", "id-1", Some("")), ("JK-01", "id-2", None)];
        assert_eq!(names(&unset), ["JK-01 · id1", "JK-01 · id2"]);
        assert_eq!(names(&[("JK-01", "x", None)]), ["JK-01"]);
    }
}

#[cfg(all(test, debug_assertions))]
mod demo_tests {
    use super::*;
    use crate::gui::prefs::tests::Temp;
    use crate::gui::testing::*;

    /// A device whose scan heard no name is shown by its model (from the Info frame) in the
    /// bar, on this page and in the tray, not by `UNNAMED`; with no Info frame yet, or no
    /// model in it, `UNNAMED` stands. A scan row of a battery known from before takes its
    /// stored name, else its model.
    #[test]
    fn an_unnamed_device_is_shown_by_its_model() {
        let mut hub = demo_hub();
        hub.devices[0].found.name = String::new();
        assert_eq!(names(Lang::En, &hub), ["JK-PB2A16S20P"]);
        assert_eq!(names(Lang::Uk, &hub), ["JK-PB2A16S20P"], "the model is the device's own");
        assert_eq!(
            crate::gui::tray::hint(Lang::Uk, &hub).split(':').next(),
            Some("JK-PB2A16S20P")
        );
        let scan = Found { name: String::new(), id: "demo".into(), rssi: Some(-83), random: false };
        assert_eq!(nearby_name(Lang::Uk, &hub, &scan), "JK-PB2A16S20P");
        hub.devices[0].found.name = "JK-STORED".into();
        assert_eq!(nearby_name(Lang::Uk, &hub, &scan), "JK-STORED");
        hub.devices[0].info = None;
        hub.devices[0].found.name = String::new();
        assert_eq!(names(Lang::En, &hub), [UNNAMED.0]);
        assert_eq!(names(Lang::Uk, &hub), [UNNAMED.1]);
        assert_eq!(nearby_name(Lang::En, &hub, &scan), UNNAMED.0);
    }

    /// Where to give a battery a name stands under what the search found while one has none: not
    /// when each has its own, nor for one whose name is known from before.
    #[test]
    fn a_found_battery_without_a_name_says_where_to_give_it_one() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let texts = [(Lang::En, NAME_IT.0, CONNECT_IT.0), (Lang::Uk, NAME_IT.1, CONNECT_IT.1)];
        for (lang, want, first) in texts {
            let mut app = App::with(lang, Page::Devices, demo_hub(), Some(0));
            let mut says = |scan: Scan| {
                app.search = scan.search();
                let all = drawn(&ctx, &mut app);
                assert_eq!(all.contains(want), all.contains(first), "both or none: {all}");
                all.contains(want)
            };
            assert!(says(Scan::Nameless), "one without a name");
            assert!(!says(Scan::Found), "each has a name");
            let mut known = demo_found();
            known.name.clear();
            app.search = Search::Done(Ok(vec![known]));
            assert!(!drawn(&ctx, &mut app).contains(want), "its name is known from before");
            app.hub.devices[0].found.name.clear();
            let all = drawn(&ctx, &mut app);
            assert!(all.contains(want) && !all.contains(first), "shown by its model: {all}");
        }
    }

    /// Connect stops a running search and makes the device current only when none is, or the one
    /// that is is off (`connect_shows_the_battery_beside_one_that_is_off`); Disconnect turns it
    /// off, Connect again starts it. (The demo hub's opener only fails: no Bluetooth.)
    #[test]
    fn devices_page_connects_and_disconnects() {
        use devices::Act;
        let ctx = egui::Context::default();
        let found = |id: &str| jkpulse::bt::Found { id: id.into(), ..other_found() };
        let mut app = App::with(Lang::En, Page::Devices, demo_hub(), Some(0));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (rx, since) = (std::sync::mpsc::channel().1, Instant::now());
        app.search = devices::Search::Running { rx, stop: stop.clone(), since, heard: vec![] };
        app.on_devices(&ctx, Some(Act::Connect(found("demo-new"))));
        let stopped = stop.load(std::sync::atomic::Ordering::Relaxed);
        assert!(stopped, "a search takes radio time from the link: it ends");
        assert_eq!((app.hub.devices.len(), app.cur), (2, Some(0)), "the current one stays");
        assert_eq!(app.hub.devices[1].state, LinkState::Connecting);
        app.on_devices(&ctx, Some(Act::Disconnect(1)));
        assert_eq!(app.hub.devices[1].state, LinkState::Off);
        // Connect again also ends a search (M8), for the same reason.
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (rx, since) = (std::sync::mpsc::channel().1, Instant::now());
        app.search = devices::Search::Running { rx, stop: stop.clone(), since, heard: vec![] };
        app.on_devices(&ctx, Some(Act::Reconnect(1)));
        assert_eq!(app.hub.devices[1].state, LinkState::Connecting);
        assert!(stop.load(std::sync::atomic::Ordering::Relaxed), "Connect again ends the search");
        let mut app = App::with(Lang::En, Page::Devices, demo_hub(), None);
        app.on_devices(&ctx, Some(Act::Connect(found("demo-new"))));
        assert_eq!((app.cur, app.page), (Some(1), Page::Devices), "none was: this one");
    }

    /// The window started with two batteries of an earlier run in its file, by a hub that counts
    /// the links it is asked for; the search's thread is never started here.
    fn remembering(dir: &Temp) -> (App, Arc<std::sync::atomic::AtomicUsize>) {
        std::fs::create_dir_all(dir.file().parent().unwrap()).unwrap();
        let text = "language uk\nbattery random id-1 JK-ONE\nbattery public id-2 JK-TWO\n";
        std::fs::write(dir.file(), text).unwrap();
        let opens = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n = opens.clone();
        let hub = Hub::new(Arc::new(move |_: &Found| {
            n.fetch_add(1, Relaxed);
            Err(io::Error::other("a test opens nothing"))
        }));
        (App::start(prefs::Keeper::open(dir.file()), hub), opens)
    }

    /// After a restart the batteries used before are there, off, with Connect and Forget; no
    /// search runs and no link is opened until Connect, which shows that battery.
    #[test]
    fn starts_with_the_batteries_used_before() {
        let dir = Temp::new("start");
        let (mut app, opens) = remembering(&dir);
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let _ = ctx.run_logic(&Default::default(), |ctx| app.logic(ctx, &mut frame));
        let all = drawn(&ctx, &mut app);
        let count = |t: &str| all.lines().filter(|x| *x == t).count();
        for t in ["JK-ONE", "JK-TWO"] {
            assert_eq!(count(t), 1, "{t}: {all}");
        }
        for t in ["Підключити", "Забути", "Відключено"] {
            assert_eq!(count(t), 2, "{t}: {all}");
        }
        assert!(matches!(app.search, Search::Idle) && app.cur.is_none());
        assert_eq!((app.lang, app.page, opens.load(Relaxed)), (Lang::Uk, Page::Devices, 0));
        let at = drawn_at(&ctx, &mut app, WHOLE, vec![]);
        let button = at.iter().filter(|(t, _)| t == "Підключити").nth(1).unwrap().1.center();
        click_at(&ctx, &mut app, button);
        let states: Vec<_> = app.hub.devices.iter().map(|d| d.state == LinkState::Off).collect();
        assert_eq!((app.cur, states), (Some(1), vec![true, false]), "that one alone");
        assert!(!app.search.running() && !app.hub.devices[0].found.name.is_empty());
        assert!(app.hub.devices[0].found.random && !app.hub.devices[1].found.random);
    }

    /// Forget takes a battery off the page and out of the file; the other keeps its number. One
    /// that is connected or records has no Forget. A Connect from a search brings it back.
    #[test]
    fn forget_takes_a_battery_away() {
        let dir = Temp::new("forget");
        let (mut app, _) = remembering(&dir);
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        app.cur = Some(0);
        let at = drawn_at(&ctx, &mut app, WHOLE, vec![]);
        let button = at.iter().find(|(t, _)| t == "Забути").unwrap().1.center();
        click_at(&ctx, &mut app, button);
        let all = drawn(&ctx, &mut app);
        assert!(!all.contains("JK-ONE") && all.contains("JK-TWO"), "{all}");
        assert_eq!((app.cur, app.hub.devices[1].found.id.as_str()), (None, "id-2"));
        app.on_exit(None);
        let left = |dir: &Temp| prefs::Keeper::open(dir.file()).unwrap().saved.batteries;
        assert_eq!(left(&dir), [prefs::tests::found("JK-TWO", "id-2", false)]);
        // Forgotten too, the page has no card of batteries.
        app.save = Some((1, channel().1, Instant::now()));
        app.on_devices(&ctx, Some(Act::Forget(1)));
        assert!(app.save.is_none(), "its save dialog's answer starts no recording");
        assert!(!drawn(&ctx, &mut app).contains("Мої батареї"));
        app.on_exit(None);
        assert_eq!(left(&dir), []);
        app.on_devices(&ctx, Some(Act::Connect(prefs::tests::found("JK-ONE", "id-1", true))));
        assert!(app.cur == Some(0) && app.hub.devices.len() == 2);
        let all = drawn(&ctx, &mut app);
        assert!(all.contains("JK-ONE") && !all.contains("Забути"), "{all}");
        // It is kept once it has a link again.
        app.on_exit(None);
        assert_eq!(left(&dir), []);
        app.hub.devices[0].known = true;
        app.on_exit(None);
        assert_eq!(left(&dir).len(), 1);
    }

    /// A forgotten battery is nobody's twin: the other of its name needs no tail.
    #[test]
    fn a_forgotten_twin_leaves_no_tail() {
        let mut hub = demo_hub2();
        hub.devices[1].found.name = hub.devices[0].found.name.clone();
        assert_ne!(names(Lang::En, &hub)[0], hub.devices[0].found.name);
        hub.forget(1);
        assert_eq!(names(Lang::En, &hub)[0], hub.devices[0].found.name);
    }

    /// The pill of a device being connected says what goes on, not that it is connected.
    #[test]
    fn a_device_being_connected_reads_so() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (lang, want) in [(Lang::En, "Connecting…"), (Lang::Uk, "Підключаюся…")] {
            let mut app = App::with(lang, Page::Devices, demo_hub(), Some(0));
            for state in [LinkState::Connecting, LinkState::Handshake] {
                app.hub.devices[0].state = state;
                let all = drawn(&ctx, &mut app);
                assert!(all.lines().any(|t| t == want), "{all}");
            }
        }
    }

    /// One word for one state: a client is «підключений» to a BMS in the notes, as the pill says it
    /// of ours.
    #[test]
    fn the_notes_say_connected_as_the_pill_does() {
        for search in [true, false] {
            let t = one_link(Lang::Uk, search);
            assert!(t.contains("підключений") && !t.contains("під'єдна"), "{t}");
        }
    }

    /// I1: while a device is connected the Devices page says a BMS takes one connection, so the
    /// JK app cannot connect meanwhile; with every device off it does not.
    #[test]
    fn devices_page_says_one_connection_while_connected() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Devices, demo_hub(), Some(0));
        let one = "the JK app and other Bluetooth clients cannot connect";
        assert!(drawn(&ctx, &mut app).contains(one));
        app.hub.disconnect(0);
        assert!(!drawn(&ctx, &mut app).contains(one));
    }

    /// Every text a frame of `app` draws with its colour (the first of its sections).
    fn drawn_colours(ctx: &egui::Context, app: &mut App) -> Vec<(String, egui::Color32)> {
        fn texts(s: &egui::Shape, out: &mut Vec<(String, egui::Color32)>) {
            match s {
                egui::Shape::Text(t) => {
                    let colour = t.galley.job.sections.first().map(|s| s.format.color);
                    out.push((t.galley.text().to_string(), colour.unwrap_or_default()));
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 1600.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
        out.textures_delta.clear(); // no painter takes them
        let mut all = Vec::new();
        out.shapes.iter().for_each(|s| texts(&s.shape, &mut all));
        all
    }

    /// The foot of the page says the version of `Cargo.toml`, that the program is unofficial and
    /// where its repository is, in both languages, with no battery and with two.
    #[test]
    fn devices_page_says_the_version_at_its_foot() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let heads = [(Lang::En, "unofficial, not"), (Lang::Uk, "неофіційна програма, не")];
        for (lang, unofficial) in heads {
            for batteries in [0, 2] {
                let mut hub = demo_hub2();
                hub.devices.truncate(batteries);
                let mut app = App::with(lang, Page::Devices, hub, None);
                let all = drawn(&ctx, &mut app);
                let head = format!("JK Pulse {} · {unofficial}", env!("CARGO_PKG_VERSION"));
                assert!(all.contains(&head), "{lang:?}: {all}");
                assert!(all.contains("https://github.com/thebitrock/jk-pulse"), "{all}");
            }
        }
    }

    /// The Devices page says why the last connect failed under the device's row, in both
    /// languages: muted and in the transport's words for a failure the hub retries, red and in
    /// ours for one it gave up on (the device off, Connect to try again; the transport's words
    /// in a line of their own when they add something); nothing for a device with no failure.
    #[test]
    fn devices_page_says_why_a_connect_failed() {
        use jkpulse::hub::ConnectError;
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let p = theme::pal(&ctx);
        let why = "not seen in 10 s";
        let separate = jkpulse::bt::SEPARATE_FFE1;
        let heads = [(Lang::En, "Could not connect:"), (Lang::Uk, "Не вдалося підключитися:")];
        for (lang, head) in heads {
            let mut app = App::with(lang, Page::Devices, demo_hub2(), Some(0));
            let said = |app: &mut App| {
                let all = drawn_colours(&ctx, app);
                all.into_iter().filter(|(t, _)| t.starts_with(head)).collect::<Vec<_>>()
            };
            assert_eq!(said(&mut app), [], "no failure, nothing said");
            // Passing: the device is trying again (its state says when), the reason muted.
            let d = &mut app.hub.devices[1];
            d.connect_error = Some(ConnectError { reason: why.into(), lasting: false });
            d.state = LinkState::Connecting;
            assert_eq!(said(&mut app), [(format!("{head} {why}"), p.muted)], "{lang:?}");
            // Lasting: the hub gave up, the device is off, a sentence of ours in red, never the
            // library's name, the transport's words not drawn (the sentence says the same).
            let d = &mut app.hub.devices[1];
            d.connect_error = Some(ConnectError { reason: separate.into(), lasting: true });
            d.state = LinkState::Off;
            let got = said(&mut app);
            assert!(got.len() == 1 && got[0].1 == p.danger, "{lang:?}: {got:?}");
            let uk = "На Linux і Windows має працювати.";
            let sentence = lang.t("It should work on Linux and Windows.", uk);
            assert!(got[0].0.ends_with(sentence), "{}", got[0].0);
            assert!(!got[0].0.contains("btleplug") && !got[0].0.contains(separate));
            let other = "discovery: FFE1 has no CCCD";
            let failed = ConnectError { reason: other.into(), lasting: true };
            app.hub.devices[1].connect_error = Some(failed);
            let details = format!("{} {other}", lang.t("Details:", "Подробиці:"));
            assert!(drawn_colours(&ctx, &mut app).contains(&(details, p.muted)), "{lang:?}");
            // Under the failed device's row only: the other device (Ready) has none.
            app.hub.devices[1].connect_error = None;
            assert_eq!(said(&mut app), []);
        }
    }

    /// A screen reader is told which battery a button is for: each has a name of its own, with a
    /// search that found the batteries above, twins, a battery that is off, a write that waits.
    #[test]
    fn a_button_says_its_battery() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for lang in [Lang::En, Lang::Uk] {
            for (twins, off, cur) in [(false, false, Some(0)), (true, true, Some(1))] {
                let mut hub = demo_hub2();
                if twins {
                    hub.devices[1].found.name = hub.devices[0].found.name.clone();
                }
                if off {
                    hub.disconnect(1);
                }
                let mut app = App::with(lang, Page::Devices, hub, cur);
                for scan in [Scan::Idle, Scan::Running, Scan::Found] {
                    app.search = scan.search();
                    each_control_has_its_name(&ctx, &mut app, "Devices");
                }
            }
        }
        let mut hub = demo_hub2();
        hub.disconnect(1);
        let (one, two) = (hub.devices[0].found.name.clone(), hub.devices[1].found.name.clone());
        let mut app = App::with(Lang::En, Page::Devices, hub, Some(0));
        app.search = Scan::Found.search();
        let all = controls(&tree(&ctx, &mut app));
        for want in [
            format!("Disconnect: {one}"),
            format!("Connect: {two}"),
            format!("Show: {two}"),
            format!("Forget: {two}"),
            format!("Connect from the search: {two}"),
        ] {
            assert!(all.contains(&want), "{want}: {all:?}");
        }
    }

    /// Why a link is lost stands in a line under the battery's row, once: after a failed connect
    /// its own line says it. So does why Show and Forget are off, while they are.
    #[test]
    fn reasons_stand_in_a_line() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let words = [
            (Lang::En, "The link dropped, or the BMS was silent for 20 s.", "is waiting for the"),
            (Lang::Uk, "Зв'язок обірвався, або BMS мовчала 20 с.", "чекає на відповідь"),
        ];
        for (lang, dropped, waits) in words {
            let mut app = App::with(lang, Page::Devices, demo_hub2(), Some(0));
            assert!(!drawn(&ctx, &mut app).contains(dropped));
            let lost = |reason: &str| LinkState::Lost {
                reason: reason.into(),
                retry_at: Instant::now() + std::time::Duration::from_secs(9),
            };
            app.hub.devices[1].state = lost(jkpulse::hub::LOST);
            let all = drawn(&ctx, &mut app);
            assert_eq!(all.matches(dropped).count(), 1, "{all}");
            let (reason, why) = ("not seen in 10 s", lost("not seen in 10 s"));
            app.hub.devices[1].state = why;
            let failed = ConnectError { reason: reason.into(), lasting: false };
            app.hub.devices[1].connect_error = Some(failed);
            let all = drawn(&ctx, &mut app);
            assert_eq!(all.matches(reason).count(), 1, "{all}");
            assert!(!all.contains(waits), "{all}");
            let mut edit = demo_edit("balance_trigger_delta", "0.011");
            edit.sent(0x06, Some(Value::Num(0.010)));
            app.edit = Some(edit);
            assert_eq!(drawn(&ctx, &mut app).matches(waits).count(), 1);
            // One battery, shown and connected: no button waits.
            app.hub.devices.truncate(1);
            assert!(!drawn(&ctx, &mut app).contains(waits));
        }
    }
}
