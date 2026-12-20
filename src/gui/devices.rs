//! The Devices page: the search for the JK BMSes nearby, on a thread of its own (the window never
//! waits on Bluetooth), what it found (Connect), and the devices connected: their link in words,
//! Show (the device the pages show), Disconnect or Connect again. Several at once.

use super::i18n::Lang;
use super::settings::{boxed, small};
use super::theme::{GAP, Pal, bold, card, note, pill, primary, separator};
use super::{link_words, rssi};
use eframe::egui::{self, Align, Layout, RichText};
use jkpulse::bt::Found;
use jkpulse::hub::{Hub, LinkState};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

/// How long a search listens at most, in seconds.
const SEARCH: u64 = 12;

/// What the search's thread sends: what it has heard so far (every 500 ms), then its result.
pub enum Heard {
    So(Vec<Found>),
    Done(io::Result<Vec<Found>>),
}

/// The search for the BMSes nearby.
pub enum Search {
    Idle,
    /// On its thread since `since`; `stop` ends it at its next look (500 ms at most).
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
    /// Make it the device the pages show.
    Show(usize),
}

/// What the page says about a search's result: nothing when it found a BMS; for none found and
/// for an error, a sentence with what to check (on Linux also `bluetoothd`, the adapter and the
/// supervision timeout of spec 5).
pub fn scan_message(r: &io::Result<Vec<Found>>, l: Lang) -> Option<String> {
    message(r, l, cfg!(target_os = "linux"))
}

/// `scan_message` with the system given (tests: both).
fn message(r: &io::Result<Vec<Found>>, l: Lang, linux: bool) -> Option<String> {
    let head = match r {
        Ok(v) if !v.is_empty() => return None,
        Ok(_) => l.t("No JK BMS found nearby.", "Поруч не знайдено жодної JK BMS.").to_string(),
        Err(e) => {
            let why = match e.get_ref().is_some_and(|x| x.is::<Gone>()) {
                true => l.t("it ended without a result", "він завершився без результату").into(),
                false => e.to_string(),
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
) -> Option<Act> {
    let mut act = None;
    if !hub.devices.is_empty() {
        card(ui, p, |ui| connected(ui, p, l, hub, cur, wait, &mut act));
        ui.add_space(GAP);
    }
    card(ui, p, |ui| nearby(ui, p, l, hub, search, &mut act));
    act
}

/// A card's title, `right` at its right (added right to left).
fn title(ui: &mut egui::Ui, p: Pal, text: &str, right: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.label(RichText::new(text).size(16.0).family(bold()).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

/// A device's row: its name and RSSI at the left, `right` at the right (added right to left).
fn device_row(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    f: &Found,
    right: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        let name = if f.name.is_empty() { l.t("(no name)", "(без назви)") } else { &f.name };
        ui.label(RichText::new(name).size(14.5).family(bold()).color(p.text));
        if let Some(r) = f.rssi {
            ui.label(RichText::new(rssi(l, r)).size(13.0).color(p.muted));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

/// A link's state as a pill; a lost one with the wait before the next connect, and why on hover.
fn state(ui: &mut egui::Ui, p: Pal, l: Lang, s: &LinkState) {
    let (fg, words) = link_words(p, l, s);
    match s {
        LinkState::Ready => pill(ui, words, fg, p.green_bg),
        LinkState::Connecting | LinkState::Handshake => pill(ui, words, fg, p.warn_bg),
        LinkState::Off => pill(ui, words, fg, p.grey_bg),
        LinkState::Lost { reason, retry_at } => {
            let left = retry_at.saturating_duration_since(Instant::now()).as_secs();
            let lost = l.t("Link lost, next try in", "Зв'язок втрачено, нова спроба за");
            let t = format!("{lost} {left} {}", l.unit("s"));
            let why = match reason.as_str() {
                jkpulse::hub::LOST => l.t(
                    "the link dropped, or the BMS was silent for 20 s",
                    "зв'язок обірвався або BMS мовчала 20 с",
                ),
                os => os,
            };
            ui.scope(|ui| pill(ui, &t, p.warn, p.warn_bg)).response.on_hover_text(why);
        }
    }
}

/// The devices of the hub, each with its link, Show (or "Shown" for the current one) and
/// Disconnect (or Connect for one that is off).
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
    for (i, d) in hub.devices.iter().enumerate() {
        device_row(ui, p, l, &d.found, |ui| {
            let (t, go) = match d.state {
                LinkState::Off => (l.t("Connect", "Підключити"), Act::Reconnect(i)),
                _ => (l.t("Disconnect", "Відключити"), Act::Disconnect(i)),
            };
            if small(ui, p, t, None) {
                *act = Some(go);
            }
            if cur == Some(i) {
                pill(ui, l.t("Shown", "Показано"), p.accent, p.grey_bg);
            } else if small(ui, p, l.t("Show", "Показати"), wait) {
                *act = Some(Act::Show(i));
            }
            state(ui, p, l, &d.state);
            if d.recording().is_some() {
                pill(ui, l.t("● Recording", "● Запис"), p.danger, p.grey_bg);
            }
        });
        if i + 1 < hub.devices.len() {
            separator(ui, p);
        }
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
        boxed(ui, format!("⚠ {m}"), p.warn, p.warn_bg);
    }
    let found = search.found();
    for (n, f) in found.iter().enumerate() {
        device_row(ui, p, l, f, |ui| {
            let on = hub.devices.iter().find(|d| d.found.id == f.id);
            match on.filter(|d| d.state != LinkState::Off) {
                Some(d) => state(ui, p, l, &d.state),
                None => {
                    if small(ui, p, l.t("Connect", "Підключити"), None) {
                        *act = Some(Act::Connect(f.clone()));
                    }
                }
            }
        });
        if n + 1 < found.len() {
            separator(ui, p);
        }
    }
}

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

    /// Review Focus 4: nothing found, or Bluetooth off, is said with the hint, never an empty
    /// list.
    #[test]
    fn scan_message_explains_empty_and_errors() {
        let one = Found { name: "JK-TEST".into(), id: "t".into(), rssi: Some(-60), random: false };
        for l in [Lang::En, Lang::Uk] {
            assert_eq!(scan_message(&Ok(vec![one.clone()]), l), None, "found: nothing to say");
            for linux in [true, false] {
                let empty = message(&Ok(vec![]), l, linux).expect("none found: a sentence");
                let err = io::Error::other("no Bluetooth adapter");
                let err = message(&Err(err), l, linux).expect("an error: a sentence");
                assert!(err.contains("no Bluetooth adapter."), "the error's text: {err}");
                let dot = io::Error::other("Operation not permitted.");
                let dot = message(&Err(dot), l, linux).unwrap();
                assert!(dot.contains("not permitted. ") && !dot.contains(".."), "{dot}");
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
}
