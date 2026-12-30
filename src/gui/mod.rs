//! The window (egui): the top bar, the pages, the devices of the hub. The window never waits on
//! Bluetooth: the hub's threads connect and talk, the window only polls what they brought.

mod bar;
mod cells;
mod charts;
mod device;
mod devices;
mod edit;
mod frame;
mod help;
mod i18n;
mod model;
mod overview;
mod prefs;
mod service;
mod settings;
#[cfg(debug_assertions)]
mod shots;
mod status;
#[cfg(all(test, debug_assertions))]
mod testing;
mod theme;
mod tray;

use bar::{Faults, link_words, rssi, signal};
use edit::{Edit, Stage};
use eframe::egui::{
    self, Align, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, UiBuilder, pos2, vec2,
};
use i18n::Lang;
use jkpulse::bt::Found;
use jkpulse::hub::{Device, FRESH, Hub, LinkState};
use prefs::{Keeper, Prefs};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};
#[cfg(debug_assertions)]
use shots::demo_hub;
use theme::{Pal, TabSize, bold, note};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Devices,
    Overview,
    Cells,
    Status,
    Settings,
    Device,
    Service,
    Charts,
}

impl Page {
    const ALL: [Page; 8] = [
        Page::Devices,
        Page::Overview,
        Page::Cells,
        Page::Status,
        Page::Settings,
        Page::Device,
        Page::Service,
        Page::Charts,
    ];

    fn title(self, l: Lang) -> &'static str {
        match self {
            Page::Devices => l.t("Devices", "Пристрої"),
            Page::Overview => l.t("Overview", "Огляд"),
            Page::Cells => l.t("Cells", "Комірки"),
            Page::Status => l.t("Status", "Стан"),
            Page::Settings => l.t("Settings", "Налаштування"),
            Page::Device => l.t("Device", "Пристрій"),
            Page::Service => l.t("Service", "Сервіс"),
            Page::Charts => l.t("Charts", "Графіки"),
        }
    }
}

/// While a device is connected (or connecting), the window repaints at least this often.
const REPAINT: Duration = Duration::from_millis(250);
/// The longest a close waits for the answer to the window's request (`App::closing`): on Windows it
/// may take 11 s (3 held back after a late answer, 5 of sending, 3 for the answer).
const CLOSE_HOLD: Duration = Duration::from_secs(12);
/// What a screen scrolled by Page Down or Page Up keeps of the one before: about one row.
const PAGE_KEEPS: f32 = 40.0;
/// The room kept round what got the keyboard's focus when the page scrolls to it.
const FOLLOW: f32 = 20.0;
/// A save dialog answered sooner than this never appeared (rfd with no portal, no zenity).
const NO_DIALOG: Duration = Duration::from_millis(500);

struct App {
    lang: Lang,
    page: Page,
    hub: Hub,
    /// The device the pages show: an index into `hub.devices` (indices never move).
    cur: Option<usize>,
    /// The one edit of a setting; cancelled when another device becomes the current one.
    edit: Option<Edit>,
    /// The Settings page's group.
    group: &'static str,
    /// `Device::answer_no` when the edit's write was answered: frames counted past it came
    /// after the answer, the read-back.
    after: u64,
    /// The page and device last drawn: opening the Settings page is told by a change.
    viewed: Option<(Page, Option<usize>)>,
    /// The passcodes the Device page shows.
    reveal: device::Reveal,
    /// The search for BMSes nearby (the Devices page).
    search: devices::Search,
    /// The file of what is remembered for the next start; `None`: nothing is (tests, pictures).
    keeper: Option<Keeper>,
    /// The language at the start: another one was chosen by hand.
    first_lang: Lang,
    /// The window's size when it was last drawn (`prefs::Prefs::size`), and whether maximized.
    drawn: Option<([u32; 2], bool)>,
    /// The save dialog open for a CSV recording of this device, since when: the path chosen
    /// comes here.
    save: Option<(usize, Receiver<Option<PathBuf>>, Instant)>,
    /// A close held since then for the answer to a request sent (M9): the window closes once it
    /// comes, `CLOSE_HOLD` at most, or at a second close.
    closing: Option<Instant>,
    /// The faults of each device's last readings, by name (`raise`): one not among them is new.
    faults: Vec<Vec<String>>,
    /// The window's title has the "⚠".
    marked: bool,
    /// Attention was asked for, and the window had no focus since.
    asked: bool,
    /// The icon in the tray is wanted (the Devices page; remembered).
    tray_on: bool,
    /// The icon, once it was wanted; `Err`: the system refused it, asked again when switched on.
    tray: Option<Result<tray::Tray, ()>>,
    /// The window is hidden, the icon alone is there (`tray::HIDES`).
    hidden: bool,
    /// Why the last recording of this device could not start.
    record_error: Option<(usize, io::Error)>,
    /// `JKPULSE_SHOTS`' folder.
    #[cfg(debug_assertions)]
    shots: Option<std::path::PathBuf>,
    /// Scroll the page to its top (`Min`), middle or end (`Max`) once: Home, End, a shot.
    scroll: Option<Align>,
    /// What had the keyboard's focus in the last frame: the page follows it when it moves.
    followed: Option<egui::Id>,
    /// Draw the window as maximized (`JKPULSE_SHOTS`; nothing is sent to the window).
    #[cfg(debug_assertions)]
    shot_max: bool,
}

/// The battery with a pulse, for the taskbar. Wayland shows the menu entry's instead, found by
/// the app id (`assets/jkpulse.desktop`).
fn icon() -> egui::IconData {
    let png = include_bytes!("../../assets/icon.png");
    eframe::icon_data::from_png_bytes(png).expect("assets/icon.png is a PNG")
}

/// Opens the window and returns when it is closed.
pub fn run() {
    let keeper = keeper();
    let saved = keeper.as_ref().map(|k| k.saved.clone()).unwrap_or_default();
    let size = |s: [u32; 2]| s.map(|x| x as f32);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("JK Pulse")
        .with_app_id("jkpulse")
        .with_icon(icon())
        .with_inner_size(size(saved.size.unwrap_or(prefs::FIRST)))
        .with_min_inner_size(size(prefs::MIN))
        .with_maximized(saved.maximized);
    if frame::OWN {
        // The top bar is the title bar (`frame`).
        viewport = viewport.with_decorations(false);
    }
    let opts = eframe::NativeOptions { viewport, ..Default::default() };
    let r = eframe::run_native(
        "JK Pulse",
        opts,
        Box::new(move |cc| {
            theme::setup_fonts(&cc.egui_ctx);
            theme::setup_style(&cc.egui_ctx);
            Ok(Box::new(App::new(keeper)))
        }),
    );
    if let Err(e) = r {
        eprintln!("cannot open the window: {e}\nThe command line works without it: jkpulse --help");
        std::process::exit(1);
    }
}

/// The user's file of what is remembered (`prefs`); a run that takes pictures leaves it alone.
fn keeper() -> Option<Keeper> {
    #[cfg(debug_assertions)]
    if std::env::var_os("JKPULSE_SHOTS").is_some() {
        return None;
    }
    Keeper::open(prefs::path()?)
}

impl App {
    fn new(keeper: Option<Keeper>) -> App {
        #[cfg(debug_assertions)]
        if let Some(dir) = std::env::var_os("JKPULSE_SHOTS") {
            let (lang, page, hub) = (Lang::Uk, Page::Overview, demo_hub());
            let mut app = App::with(lang, page, hub, Some(0));
            app.shots = Some(dir.into());
            return app;
        }
        App::start(keeper, Hub::new(Arc::new(jkpulse::bt::open)))
    }

    /// The window as `keeper` remembers it, its batteries in `hub`, all of them off: a link is
    /// opened only when one is connected; nothing scans or connects by itself.
    fn start(keeper: Option<Keeper>, mut hub: Hub) -> App {
        let saved = keeper.as_ref().map(|k| k.saved.clone()).unwrap_or_default();
        saved.batteries.into_iter().for_each(|b| hub.remember(b));
        let lang = saved.lang.unwrap_or_else(Lang::from_env);
        App { keeper, tray_on: saved.tray, ..App::with(lang, Page::Devices, hub, None) }
    }

    fn with(lang: Lang, page: Page, hub: Hub, cur: Option<usize>) -> App {
        App {
            lang,
            page,
            hub,
            cur,
            edit: None,
            group: settings::groups().next().unwrap_or_default(),
            after: 0,
            viewed: None,
            reveal: device::Reveal::default(),
            search: devices::Search::Idle,
            keeper: None,
            first_lang: lang,
            drawn: None,
            save: None,
            closing: None,
            faults: Vec::new(),
            marked: false,
            asked: false,
            tray_on: false,
            tray: None,
            hidden: false,
            record_error: None,
            #[cfg(debug_assertions)]
            shots: None,
            scroll: None,
            followed: None,
            #[cfg(debug_assertions)]
            shot_max: false,
        }
    }

    /// `JKPULSE_SHOTS` runs: the pages' clicks start nothing (no search, no dialog), the
    /// search's state is the shot's.
    fn shooting(&self) -> bool {
        #[cfg(debug_assertions)]
        return self.shots.is_some();
        #[cfg(not(debug_assertions))]
        false
    }

    /// The window is maximized (a shot can draw it so).
    fn maximized(&self, ctx: &egui::Context) -> bool {
        #[cfg(debug_assertions)]
        if self.shot_max {
            return true;
        }
        ctx.input(|i| i.viewport().maximized.unwrap_or(false))
    }

    /// Gives the keeper what is to be remembered now; how long until it writes that, if it must.
    fn remember(&mut self) -> Option<Duration> {
        let keeper = self.keeper.as_mut()?;
        // From what is written, not from what waits: a frame on the way to maximized, its size
        // already the screen's, must not leave that as the ordinary one. The price: a size changed
        // less than a second before the window is maximized is not kept.
        let mut want: Prefs = keeper.saved.clone();
        if want.lang.is_some() || self.lang != self.first_lang {
            want.lang = Some(self.lang);
        }
        if let Some((size, maximized)) = self.drawn {
            want.maximized = maximized;
            // Maximized, it keeps the size it goes back to.
            if !maximized {
                want.size = Some(size);
            }
        }
        want.tray = self.tray_on;
        let known = self.hub.devices.iter().filter(|d| d.known);
        want.batteries = known.map(|d| Found { rssi: None, ..d.found.clone() }).collect();
        keeper.keep(want, Instant::now())
    }

    /// The edit's device's answer and the frames that came after it, into the edit. An edit of
    /// a device that is not the current one is cancelled (Review Focus 2).
    fn feed(&mut self) {
        let Some(e) = &mut self.edit else { return };
        let cur = self.cur.filter(|&c| e.on_device_switch(c));
        let Some(d) = cur.and_then(|c| self.hub.devices.get(c)) else {
            self.edit = None;
            return;
        };
        let sent = matches!(e.stage, Stage::Sent { .. });
        if let Some(w) = &d.write {
            e.on_write(w);
        }
        if sent && !matches!(e.stage, Stage::Sent { .. }) {
            self.after = d.answer_no;
        }
        for (k, f) in [(0, &d.settings), (2, &d.info)] {
            if let Some(f) = f.as_deref().filter(|_| d.frame_no[k] > self.after) {
                e.on_frame(f);
            }
        }
    }

    /// The passcodes shown are this page's, this device's, while its link is up (`Reveal`):
    /// before the page is drawn, and in `logic`, which also runs while the window is hidden.
    fn see(&mut self) {
        let link = self.cur.and_then(|i| self.hub.devices.get(i)).map(|d| &d.state);
        self.reveal.view(self.page, self.cur, link);
    }

    /// Makes device `i` the one the pages show, unless the window's write or command waits for
    /// its answer (`switch_wait`). The edit of the other device is cancelled (`feed`), shown
    /// passcodes are masked (`see`). Whether it switched.
    fn switch(&mut self, i: usize) -> bool {
        if self.cur != Some(i) && switch_wait(&self.edit, self.lang).is_some() {
            return false;
        }
        self.cur = Some(i);
        self.feed();
        self.see();
        true
    }

    /// Device `i` was connected by hand: the pages show it when the one they show is off (or there
    /// is none); one that is connected, or tries to be, stays.
    fn connected(&mut self, i: usize) {
        let shown = self.cur.and_then(|c| self.hub.devices.get(c));
        if shown.is_none_or(|d| d.state == LinkState::Off) {
            self.switch(i);
        }
    }

    /// Does what a click on the Devices page asked for.
    fn on_devices(&mut self, ctx: &egui::Context, act: Option<devices::Act>) {
        use devices::Act;
        match act {
            Some(Act::Search) => self.search.start(ctx),
            Some(Act::Stop) => self.search.stop(),
            Some(Act::Connect(f)) => {
                // A search takes radio time from the link being opened (spec 5): it ends here.
                self.search.stop();
                let i = self.hub.connect(f);
                self.connected(i);
            }
            Some(Act::Disconnect(i)) => self.hub.disconnect(i),
            Some(Act::Reconnect(i)) => {
                // As Connect: a search takes radio time from the link being opened.
                self.search.stop();
                self.hub.reconnect(i);
                self.connected(i);
            }
            Some(Act::Forget(i)) => {
                if self.cur == Some(i) {
                    if switch_wait(&self.edit, self.lang).is_some() {
                        return;
                    }
                    self.cur = None;
                    self.feed();
                    self.see();
                }
                // A recording would start for a battery nobody sees.
                if self.save.as_ref().is_some_and(|s| s.0 == i) {
                    self.save = None;
                }
                self.hub.forget(i);
            }
            Some(Act::Show(i)) => {
                if self.switch(i) {
                    self.page = Page::Overview;
                }
            }
            Some(Act::Tray(on)) => {
                self.tray_on = on;
                if matches!(self.tray, Some(Err(()))) {
                    self.tray = None;
                }
            }
            None => {}
        }
    }

    /// Does what a click on the Charts page of device `i` asked for; `window` is the save
    /// dialog's parent.
    fn on_charts(
        &mut self,
        ctx: &egui::Context,
        window: &eframe::Frame,
        i: usize,
        act: Option<charts::Act>,
    ) {
        match act {
            Some(charts::Act::Record) if self.save.is_none() => {
                self.record_error = None;
                let rx = charts::ask_file(ctx, window, self.lang);
                self.save = Some((i, rx, Instant::now()));
            }
            Some(charts::Act::Stop) => {
                let _ = self.hub.record(i, None);
            }
            _ => {}
        }
    }

    /// The save dialog's answer, if it came: the recording starts into the file chosen. None at
    /// once is no dialog at all (M10: rfd with no portal and no zenity): said under Start….
    fn saved(&mut self) {
        let Some((i, rx, asked)) = &self.save else { return };
        let (i, got) = (*i, rx.try_recv());
        match got {
            Ok(Some(path)) => {
                self.record_error = self.hub.record(i, Some(&path)).err().map(|e| (i, e));
                self.save = None;
            }
            Ok(None) if asked.elapsed() < NO_DIALOG => {
                let e = io::Error::new(io::ErrorKind::Unsupported, "no save dialog appeared");
                (self.record_error, self.save) = (Some((i, e)), None);
            }
            Ok(None) | Err(TryRecvError::Disconnected) => self.save = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    /// M9: a close asked for while the window's write or command waits for its answer is held
    /// (`CancelClose`) until the answer comes (or none: a few seconds), `CLOSE_HOLD` at most,
    /// then the window closes; a second close during the hold closes at once. In `logic`: the own
    /// frame's Close and a hidden window's close come there too.
    fn hold_close(&mut self, ctx: &egui::Context) {
        // A shot run closes itself, and shows the note by its own state.
        if self.shooting() {
            return;
        }
        let asked = ctx.input(|i| i.viewport().close_requested());
        let waits = switch_wait(&self.edit, self.lang).is_some();
        match self.closing {
            None if asked && waits => {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.closing = Some(Instant::now());
            }
            Some(at) if !asked && (!waits || at.elapsed() > CLOSE_HOLD) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    /// A new fault of a connected battery asks for the user's attention, once; while a battery
    /// has one, a "⚠" stands in front of the window's title. In `logic`: a hidden window's too.
    /// New is a fault the battery's readings before did not have, also across a reconnect; one in
    /// readings that are old is not told until fresh ones have it.
    fn raise(&mut self, ctx: &egui::Context) {
        use egui::{UserAttentionType, ViewportCommand};
        // The shots' devices come and go.
        if self.shooting() {
            return;
        }
        let (mut any, mut new) = (false, false);
        self.faults.resize(self.hub.devices.len(), Vec::new());
        for (d, had) in self.hub.devices.iter().zip(&mut self.faults) {
            // Off, it has no mark; what it had is kept, as its last readings are.
            if d.state == LinkState::Off {
                continue;
            }
            // By the Ukrainian name: the same for a fault both alarm words have (`model::alarms`).
            let has: Vec<String> = model::faults(d).into_iter().map(|a| a.uk).collect();
            any |= !has.is_empty();
            if d.fresh() {
                new |= has.iter().any(|f| !had.contains(f));
                *had = has;
            } else {
                had.retain(|f| has.contains(f));
            }
        }
        let ask = |a| ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(a));
        if new {
            ask(UserAttentionType::Critical);
            self.asked = true;
        } else if self.asked && ctx.input(|i| i.viewport().focused == Some(true)) {
            // X11 does not end it by itself.
            ask(UserAttentionType::Reset);
            self.asked = false;
        }
        if self.marked != any {
            self.marked = any;
            let title = if any { "⚠ JK Pulse" } else { "JK Pulse" };
            ctx.send_viewport_cmd(ViewportCommand::Title(title.into()));
        }
    }

    /// The icon in the tray: put there or taken away, told what the batteries do, and its clicks
    /// done. In `logic`: a hidden window's too.
    fn trayed(&mut self, ctx: &egui::Context) {
        use egui::ViewportCommand::{Close, Focus, Minimized, Visible};
        if self.shooting() || (!self.tray_on && self.tray.is_none()) {
            return;
        }
        let l = self.lang;
        let tray = self.tray.get_or_insert_with(|| tray::Tray::new(ctx, l).ok_or(()));
        let Ok(tray) = tray else { return };
        tray.show(self.tray_on);
        if self.tray_on {
            let fault = self.hub.devices.iter().any(|d| !model::faults(d).is_empty());
            tray.tell(l, tray::hint(l, &self.hub), fault);
        }
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        if tray::hides(tray::HIDES, self.tray_on, minimized, self.hidden) {
            self.hidden = true;
            ctx.send_viewport_cmd(Visible(false));
        }
        while let Some(ask) = tray.ask() {
            match ask {
                tray::Ask::Open => {
                    self.hidden = false;
                    for c in [Visible(true), Minimized(false), Focus] {
                        ctx.send_viewport_cmd(c);
                    }
                }
                // As the window's own Close: `hold_close` may hold it.
                tray::Ask::Quit => ctx.send_viewport_cmd(Close),
            }
        }
    }

    /// The keys that scroll the page, while no text is typed: how many screens Page Down and Page
    /// Up ask for; Home and End go to `scroll`.
    fn scroll_keys(&mut self, ctx: &egui::Context) -> f32 {
        use egui::{Key, Modifiers};
        if ctx.text_edit_focused() {
            return 0.0;
        }
        ctx.input_mut(|i| {
            let mut count = |key| i.count_and_consume_key(Modifiers::NONE, key);
            for (key, to) in [(Key::Home, Align::Min), (Key::End, Align::Max)] {
                if count(key) > 0 {
                    self.scroll = Some(to);
                }
            }
            count(Key::PageDown) as f32 - count(Key::PageUp) as f32
        })
    }

    /// Where the keyboard's focus went, when it moved to a thing of the page: those `ui`'s layer
    /// got after the first `before`. Not with the mouse: the page would move under it.
    fn follow(&mut self, ui: &egui::Ui, before: usize) -> Option<Rect> {
        let ctx = ui.ctx();
        let id = ctx.memory(|m| m.focused());
        if std::mem::replace(&mut self.followed, id) == id
            || ctx.input(|i| i.pointer.any_down() || i.pointer.any_released())
        {
            return None;
        }
        ctx.viewport(|v| {
            let all = &v.this_pass.widgets;
            let (layer, n) = all.order(id?)?;
            (layer == ui.layer_id() && n >= before).then(|| all.get(id?).map(|w| w.rect))?
        })
    }

    /// The page shown; `window` is the save dialog's parent (the Charts page).
    fn page(&mut self, ui: &mut egui::Ui, p: Pal, window: &eframe::Frame) {
        let l = self.lang;
        self.see();
        if self.closing.is_some() {
            let t = l.t(
                "Closing once the BMS answers the request sent (a few seconds). Close again to \
                 close now.",
                "Вікно закриється, щойно BMS відповість на надісланий запит (кілька секунд). \
                 Закрийте ще раз, щоб закрити одразу.",
            );
            settings::boxed(ui, t.into(), p.warn, p.warn_bg);
            ui.add_space(theme::GAP);
        }
        if self.page == Page::Devices {
            let wait = switch_wait(&self.edit, l);
            let (hub, search, tray) = (&self.hub, &self.search, self.tray_on);
            let act = devices::show(ui, p, l, hub, search, self.cur, wait, tray);
            return self.on_devices(ui.ctx(), act.filter(|_| !self.shooting()));
        }
        let Some((i, d)) = self.cur.and_then(|i| Some((i, self.hub.devices.get(i)?))) else {
            let none = l.t(
                "No device: connect one on the Devices page.",
                "Немає пристрою: підключіть його на сторінці «Пристрої».",
            );
            return note(ui, p, none, 14.5);
        };
        // The help tells nothing of the write on a BMS that is only read.
        help::writes(ui.ctx(), settings::closed(d).is_none());
        // Only the Device page has something to show; a running recording can still be stopped.
        let stop = self.page == Page::Charts && d.recording().is_some();
        if settings::unknown(d) && self.page != Page::Device && !stop {
            return unknown_protocol(ui, p, l);
        }
        if self.page == Page::Charts {
            let error = self.record_error.as_ref().filter(|(k, _)| *k == i).map(|(_, e)| e);
            let act = charts::show(ui, p, l, d, self.save.is_some(), error);
            return self.on_charts(ui.ctx(), window, i, act.filter(|_| !self.shooting()));
        }
        let (hub, edit) = (&mut self.hub, &mut self.edit);
        match self.page {
            Page::Settings => return settings::show(ui, p, l, hub, i, edit, &mut self.group),
            Page::Device => return device::show(ui, p, l, hub, i, edit, &mut self.reveal),
            Page::Service => return service::show(ui, p, l, hub, i, edit),
            _ => {}
        }
        // A page shows only frames the device sent: never a placeholder.
        let d = &self.hub.devices[i];
        let (t, s) = (d.telemetry.as_ref(), d.settings.as_ref());
        match (self.page, t, s) {
            (Page::Overview, Some(t), Some(s)) => {
                if overview::show(ui, p, l, t, s, d.info.as_ref()) {
                    self.page = Page::Cells;
                }
            }
            (Page::Cells, Some(t), _) => cells::show(ui, p, l, t, s),
            (Page::Status, Some(t), _) => status::show(ui, p, l, t),
            _ => waiting(ui, p, l, d),
        }
    }
}

/// What a page says before the first frames of `d`: that they are awaited, or, when it is off,
/// what to do. From a failed connect on, until a link opens or the user connects or disconnects,
/// that it could not connect, also while the next try goes on; that a link dropped before them.
fn waiting(ui: &mut egui::Ui, p: Pal, l: Lang, d: &Device) {
    let t = match d.state {
        _ if d.connect_error.is_some() => l.t(
            "Could not connect: the reason is on the Devices page",
            "Не вдалося підключитися: причина на сторінці «Пристрої»",
        ),
        LinkState::Off => l.t(
            "Disconnected: connect it on the Devices page",
            "Відключено: підключіть на сторінці «Пристрої»",
        ),
        LinkState::Lost { .. } => l.t(
            "Link lost: the reason is on the Devices page",
            "Зв'язок втрачено: причина на сторінці «Пристрої»",
        ),
        _ => l.t("Waiting for the first readings…", "Чекаю на перші дані…"),
    };
    note(ui, p, t, 14.5);
}

/// Where to write about a BMS whose protocol is not known.
const ISSUES: &str = "github.com/thebitrock/jk-pulse/issues";

/// `text`, and the address to write to about an unknown protocol: plain text, to select (eframe
/// is built without what opens a link).
fn tell_us(ui: &mut egui::Ui, p: Pal, text: &str) {
    note(ui, p, text, 14.5);
    ui.add_space(6.0);
    let to = RichText::new(ISSUES).size(14.5).family(bold()).color(p.text);
    ui.add(egui::Label::new(to).selectable(true));
}

/// The pages of a device whose protocol is not known: none but Device has something to show.
fn unknown_protocol(ui: &mut egui::Ui, p: Pal, l: Lang) {
    let t = l.t(
        "JK Pulse does not know the protocol of this BMS yet, so it cannot show its readings. \
         Please tell us about it, with the model and the versions from the Device page:",
        "JK Pulse ще не знає протоколу цієї BMS, тому не може показати її дані. Напишіть нам про \
         неї, вказавши модель і версії зі сторінки «Пристрій»:",
    );
    tell_us(ui, p, t);
}

/// W-6: why the device the pages show cannot change now: the window's write or command was sent
/// and waits for its answer (a few seconds: an answer, none, or the link's drop; up to about 6 s
/// behind the session's hold). In every other stage a switch cancels the edit (`App::feed`).
fn switch_wait(edit: &Option<Edit>, l: Lang) -> Option<&'static str> {
    let sent = edit.as_ref().is_some_and(|e| matches!(e.stage, Stage::Sent { .. }));
    sent.then(|| {
        l.t(
            "A request is waiting for the BMS's answer (a few seconds)",
            "Запит чекає на відповідь BMS (кілька секунд)",
        )
    })
}

/// The Settings page's group where `e`'s row is; none for a command or a Device page field.
fn group_of(e: &Edit) -> Option<&'static str> {
    let g = e.field()?.group;
    settings::groups().any(|x| x == g).then_some(g)
}

/// How old what `page` shows of `d` is, and why nothing newer comes, while it is not live; `None`:
/// it is, or there is nothing to date. Settings, Device and Service have values of all three
/// frames, and tell the age of the oldest.
fn old_data(l: Lang, page: Page, d: &Device) -> Option<(Duration, &'static str)> {
    // Of an unknown protocol there is the info alone: no reading, so no age.
    if page == Page::Devices || settings::unknown(d) {
        return None;
    }
    let telemetry = d.telemetry_age();
    let (read, info) = match page {
        // Without the settings they show nothing: the info alone dates nothing.
        Page::Settings | Page::Device | Page::Service => {
            (telemetry.max(d.settings_age()), d.settings_at.and(d.info_age()))
        }
        _ => (telemetry, None),
    };
    let age = read.max(info)?;
    let why = match d.state {
        LinkState::Ready if telemetry.is_none() || d.fresh() => return None,
        LinkState::Ready => {
            l.t("connected, waiting for new data", "підключено, чекаю на нові дані")
        }
        // The first frames of a new link: nothing was lost. It reads the info first, which may be
        // some seconds old when the settings come.
        LinkState::Handshake if read.is_some_and(|a| a < FRESH) => return None,
        LinkState::Off => l.t("disconnected", "пристрій відключено"),
        _ => l.t("link lost", "зв'язок втрачено"),
    };
    Some((age, why))
}

/// `old_data` in words: "Data from 42 s ago, link lost".
fn data_from(l: Lang, (age, why): (Duration, &str)) -> String {
    let age = match age.as_secs() {
        s if s < 60 => format!("{s} {}", l.unit("s")),
        _ => l.dur(age),
    };
    format!("{} {age} {}, {why}", l.t("Data from", "Дані"), l.t("ago", "тому"))
}

/// The notice above a page whose data is old (`old_data`), in the warning colour. Repaints each
/// second, so the age counts on. A live region for a screen reader, by a name without the age:
/// it is read out when the notice comes and when the reason changes, not every second.
fn stale(ui: &mut egui::Ui, p: Pal, l: Lang, at: Rect, (age, why): (Duration, &str)) {
    let text = format!("⚠ {}", data_from(l, (age, why)));
    let name = format!("{} {why}", l.t("Old data:", "Старі дані:"));
    let b = UiBuilder::new().max_rect(at).layout(Layout::top_down(Align::Min));
    settings::status(ui, b, name, text, (p.warn, p.warn_bg));
    ui.ctx().request_repaint_after(Duration::from_secs(1));
}

/// The sides of the page in a window that shows `all`: 48 px from its edges, 1180 at most.
fn sides(all: Rect) -> egui::Rangef {
    let left = all.left() + theme::SIDE;
    egui::Rangef::new(left, (all.right() - theme::SIDE).min(left + theme::MAX_W))
}

impl eframe::App for App {
    /// `JKPULSE_SHOTS` runs ignore the mouse: a pointer that happens to rest on the window would
    /// put a tooltip or a hovered tab into a shot.
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if self.shooting() {
            use egui::Event::{MouseMoved, MouseWheel, PointerButton, PointerMoved};
            let mouse = |e: &egui::Event| {
                let wheel = matches!(e, MouseWheel { .. });
                wheel || matches!(e, PointerMoved(_) | MouseMoved(_) | PointerButton { .. })
            };
            input.events.retain(|e| !mouse(e));
        }
    }

    /// Before every `ui`, and alone while the window is hidden or minimized (eframe runs no
    /// `ui` then): the hub is taken in either way, so its channels do not grow and CSV rows
    /// are written as the frames come.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.hub.poll(Instant::now());
        // The shots set the search's state themselves: no thread sends to it.
        if !self.shooting() {
            self.search.poll();
        }
        self.saved();
        self.feed();
        self.see();
        self.raise(ctx);
        self.trayed(ctx);
        self.hold_close(ctx);
        let waits = self.search.running() || self.save.is_some() || self.closing.is_some();
        if waits || self.hub.devices.iter().any(|d| d.state != LinkState::Off) {
            ctx.request_repaint_after(REPAINT);
        }
        if let Some(left) = self.remember() {
            ctx.request_repaint_after(left);
        }
    }

    /// What has not settled yet is written now.
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.remember();
        if let Some(k) = &mut self.keeper {
            k.write();
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, window: &mut eframe::Frame) {
        let window = &*window;
        let ctx = root.ctx().clone();
        #[cfg(debug_assertions)]
        self.shots(&ctx);
        let p = theme::pal(&ctx);
        // Esc closes an open help alone; the next one is the edit's (`settings::confirm`).
        let esc = (egui::Modifiers::NONE, egui::Key::Escape);
        if egui::Popup::is_any_open(&ctx) && ctx.input_mut(|i| i.consume_key(esc.0, esc.1)) {
            egui::Popup::close_all(&ctx);
        }
        let screens = self.scroll_keys(&ctx);
        // Opening the Settings page (or another device's) reads its settings once (spec 4).
        let viewed = Some((self.page, self.cur));
        if self.viewed != viewed {
            self.viewed = viewed;
            if let (Page::Settings, Some(i)) = (self.page, self.cur) {
                // A sent edit's row is where its result is seen and closed (if it is this
                // page's: a command's or a Device field's is on its own page).
                let sent = self.edit.as_ref().filter(|e| e.stage != Stage::Editing);
                if let Some(g) = sent.and_then(group_of) {
                    self.group = g;
                }
                settings::opened(&mut self.hub, i);
            }
        }
        let maximized = self.maximized(&ctx);
        if !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
            // The start's size is without the zoom (Ctrl +).
            let size = ctx.viewport_rect().size() * ctx.zoom_factor();
            // macOS tells it at the start only (egui-winit): there the size alone is kept.
            let maximized = maximized && !cfg!(target_os = "macos");
            self.drawn = Some(([size.x.round() as u32, size.y.round() as u32], maximized));
        }
        let buttons = Frame::new().fill(p.bg).show(root, |ui| {
            ui.set_min_size(ui.available_size());
            let buttons = self.top_bar(ui, p, maximized);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.border));
            // Above the page, not in it: it stays while the page is scrolled.
            let d = self.cur.and_then(|i| self.hub.devices.get(i));
            let old = d.and_then(|d| old_data(self.lang, self.page, d));
            match old {
                Some(old) => {
                    let y = egui::Rangef::new(r.top() + theme::GAP, f32::INFINITY);
                    let at = Rect::from_x_y_ranges(sides(ui.clip_rect()), y);
                    stale(ui, p, self.lang, at, old);
                }
                // The page's widgets keep their ids, so a field being typed into keeps the focus
                // when the notice comes or goes.
                None => ui.skip_ahead_auto_ids(1),
            }
            let margin = if old.is_some() { theme::GAP } else { 22.0 };
            let r = ui.available_rect_before_wrap();
            // Clear of the right and bottom resize bands (`frame`), which would take a press
            // meant for the page: the scroll bar in from the edge, the page's view ends above
            // the bottom one. The page's own margins are unchanged.
            let inset = frame::inset(maximized);
            ui.spacing_mut().scroll.bar_outer_margin = inset;
            // Each page keeps its own scroll position.
            let area = egui::ScrollArea::vertical().id_salt(self.page);
            let layer = ui.layer_id();
            let before = ctx.viewport(|v| v.this_pass.widgets.get_layer(layer).count());
            area.max_height(r.height() - inset).show(ui, |ui| {
                // The page's bounds from the visible area: 48 px from the sides, 1180 at most.
                let clip = ui.clip_rect();
                let top = ui.cursor().top() + margin;
                let y = egui::Rangef::new(top, f32::INFINITY);
                let rect = Rect::from_x_y_ranges(sides(clip), y);
                let b = UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min));
                let r = ui.scope_builder(b, |ui| self.page(ui, p, window)).response.rect;
                let bottom = r.bottom() + 22.0;
                let used = Rect::from_min_max(pos2(clip.left(), top), pos2(clip.right(), bottom));
                ui.allocate_rect(used, Sense::hover());
                let now = egui::style::ScrollAnimation::none();
                if let Some(r) = self.follow(ui, before) {
                    // With a little of what is round it.
                    ui.scroll_to_rect_animation(r.expand(FOLLOW), None, now);
                }
                if screens != 0.0 {
                    // The last lines of one screen are the first of the next.
                    let by = -screens * (clip.height() - PAGE_KEEPS);
                    ui.scroll_with_delta_animation(vec2(0.0, by), now);
                }
                if let Some(a) = self.scroll.take() {
                    // From the top margin: `Min` is the unscrolled page.
                    let all = used.with_min_y(top - margin);
                    ui.scroll_to_rect_animation(all, Some(a), now);
                }
            });
            buttons
        });
        if frame::OWN {
            frame::buttons(root, p, self.lang, maximized, buttons.inner);
            // Last: the resize bands over the page and its scroll bar.
            frame::edges(root, p, maximized);
        }
    }
}

// The demo hub is in debug builds only.
#[cfg(all(test, debug_assertions))]
mod tests {
    use crate::gui::testing::*;
    use std::sync::Mutex;

    /// The delays `logic` asks for when eframe runs it alone, as for a hidden window.
    fn repaints(app: &mut App) -> Vec<Duration> {
        let ctx = egui::Context::default();
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        ctx.set_request_repaint_callback(move |i| g.lock().unwrap().push(i.delay));
        let mut frame = eframe::Frame::_new_kittest();
        let input = egui::RawInput::default();
        // A new context asks for its first frame at once: not `logic`'s request.
        let _ = ctx.run_logic(&input, |_| {});
        got.lock().unwrap().clear();
        let _ = ctx.run_logic(&input, |ctx| app.logic(ctx, &mut frame));
        got.lock().unwrap().clone()
    }

    #[test]
    fn logic_keeps_polling_while_hidden() {
        let mut app = App::with(Lang::En, Page::Devices, demo_hub(), Some(0));
        assert_eq!(repaints(&mut app), vec![REPAINT]);
        app.hub.disconnect(0);
        assert_eq!(repaints(&mut app), vec![]);
    }

    /// The readout pages draw any frame without a panic: the vector, the busy one, no cells,
    /// all 32 cells with absent sensors and every alarm bit; and with no device or no frames.
    #[test]
    fn pages_draw_every_shape_of_frame() {
        let mut odd = busy_telemetry();
        poke(&mut odd, "cell_mask", &u32::MAX.to_le_bytes());
        poke(&mut odd, "temperature_3", &(-2000i16).to_le_bytes());
        poke(&mut odd, "mos_temperature", &(-2000i16).to_le_bytes());
        poke(&mut odd, "alarms", &u32::MAX.to_le_bytes());
        poke(&mut odd, "pack_current", &(-30_000i32).to_le_bytes());
        let mut none = busy_telemetry();
        poke(&mut none, "cell_mask", &0u32.to_le_bytes());
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut app = App::with(Lang::En, Page::Overview, demo_hub(), Some(0));
        let readouts = [Page::Overview, Page::Cells, Page::Status];
        let frames = [Some(*TELEMETRY), Some(busy_telemetry()), Some(drain_telemetry())];
        for (i, t) in frames.into_iter().chain([Some(odd), Some(none), None]).enumerate() {
            app.hub.devices[0].telemetry = t.map(Into::into);
            if i == 2 {
                app.hub.devices[0].state = LinkState::Off; // the stale notice
            }
            let all = [(Lang::Uk, Some(0)), (Lang::En, Some(0)), (Lang::En, None)];
            for (page, (lang, cur)) in readouts.iter().flat_map(|&pg| all.map(|x| (pg, x))) {
                (app.page, app.lang, app.cur) = (page, lang, cur);
                let mut out = ctx.run_ui(input.clone(), |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear(); // no painter takes them
            }
        }
    }

    /// The pages of a device: all but Devices.
    fn device_pages() -> impl Iterator<Item = Page> {
        Page::ALL.into_iter().filter(|p| *p != Page::Devices)
    }

    /// The notices about old data `app` draws on `page`, the age cut out: it counts on.
    fn notices(ctx: &egui::Context, app: &mut App, page: Page) -> Vec<String> {
        app.page = page;
        let all = drawn_at(ctx, app, 600.0, vec![]).into_iter();
        let old = all.filter(|(t, _)| t.starts_with("⚠ Data from") || t.starts_with("⚠ Дані"));
        old.map(|(t, _)| t.split_once(", ").expect("a reason").1.into()).collect()
    }

    fn lost() -> LinkState {
        LinkState::Lost { reason: "x".into(), retry_at: Instant::now() + REPAINT }
    }

    fn minutes(n: u64) -> Option<Came> {
        // And some seconds: a slow test does not reach the next one.
        Some(Came::ago(Duration::from_secs(n * 60 + 20)))
    }

    /// The link up and the telemetry older than 5 s: every page of the device says so, Devices
    /// does not; with fresh telemetry none does, however old the settings.
    #[test]
    fn old_telemetry_is_told_on_every_page_while_the_link_is_up() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let up = [
            (Lang::En, "connected, waiting for new data"),
            (Lang::Uk, "підключено, чекаю на нові дані"),
        ];
        for (lang, why) in up {
            let mut app = App::with(lang, Page::Overview, demo_hub(), Some(0));
            app.hub.devices[0].settings_at = minutes(60);
            for page in Page::ALL {
                assert_eq!(notices(&ctx, &mut app, page), [""; 0], "{page:?}, fresh");
            }
            app.hub.devices[0].telemetry_at = Some(Came::ago(FRESH));
            for page in device_pages() {
                assert_eq!(notices(&ctx, &mut app, page), [why], "{page:?}");
            }
            assert_eq!(notices(&ctx, &mut app, Page::Devices), [""; 0]);
        }
    }

    /// What `old_data` tells of the demo device in `state`, its frames come then, on `page`: the
    /// age in whole minutes and the reason.
    fn told(
        state: &LinkState,
        page: Page,
        telemetry: Option<Came>,
        settings: Option<Came>,
    ) -> Option<(u64, &'static str)> {
        let mut hub = demo_hub();
        let d = &mut hub.devices[0];
        (d.state, d.telemetry_at, d.settings_at) = (state.clone(), telemetry, settings);
        old_data(Lang::En, page, d).map(|(age, why)| (age.as_secs() / 60, why))
    }

    /// A page with settings tells the older of the settings and the telemetry, and the settings'
    /// age when no telemetry came; the others the telemetry's, as ever.
    #[test]
    fn a_page_with_settings_tells_their_age() {
        let up = LinkState::Ready;
        for page in device_pages() {
            let settings = matches!(page, Page::Settings | Page::Device | Page::Service);
            let of = |yes, no| if settings { yes } else { no };
            for (state, why) in [(lost(), "link lost"), (LinkState::Off, "disconnected")] {
                let told = |t, s| told(&state, page, t, s);
                assert_eq!(told(minutes(2), minutes(9)), Some((of(9, 2), why)), "{page:?}");
                assert_eq!(told(minutes(9), minutes(2)), Some((9, why)), "{page:?}");
                assert_eq!(told(None, minutes(9)), settings.then_some((9, why)), "{page:?}");
                assert_eq!(told(None, None), None, "{page:?}: nothing to date");
            }
            let why = "connected, waiting for new data";
            let old = told(&up, page, minutes(2), minutes(9));
            assert_eq!(old, Some((of(9, 2), why)), "{page:?}: never younger than it is");
            // A night asleep, in which only the wall clock moved.
            let slept = minutes(8 * 60).map(|c| Came { at: Instant::now(), ..c });
            assert_eq!(told(&up, page, slept, None), Some((8 * 60, why)), "{page:?}");
        }
    }

    /// The pages with values of the info frame tell its age when it is the oldest: a read brings it
    /// after the settings, and either may be lost. Alone it dates nothing: these pages wait for
    /// the settings.
    #[test]
    fn a_page_with_the_info_tells_its_age() {
        for page in device_pages() {
            let info = matches!(page, Page::Settings | Page::Device | Page::Service);
            let mut hub = demo_hub();
            let d = &mut hub.devices[0];
            (d.state, d.telemetry_at, d.settings_at) = (lost(), minutes(2), minutes(5));
            let age = |d: &Device| old_data(Lang::En, page, d).map(|(age, _)| age.as_secs() / 60);
            d.info_at = minutes(30);
            assert_eq!(age(d), Some(if info { 30 } else { 2 }), "{page:?}");
            d.info_at = minutes(1);
            assert_eq!(age(d), Some(if info { 5 } else { 2 }), "{page:?}: the oldest");
            (d.info_at, d.telemetry_at, d.settings_at) = (minutes(30), None, None);
            assert_eq!(age(d), None, "{page:?}: the info alone");
            // A new link reads the info first, and the settings may take their time: nothing was
            // lost. Settings of the link before are old, and so is the info then.
            let now = demo_hub().devices[0].settings_at;
            (d.state, d.info_at, d.settings_at) = (LinkState::Handshake, minutes(1), now);
            assert_eq!(age(d), None, "{page:?}: the first frames of a link");
            (d.info_at, d.settings_at) = (minutes(30), minutes(5));
            assert_eq!(age(d), info.then_some(30), "{page:?}: those of the link before");
        }
    }

    /// A reconnect keeps the notice until a fresh reading is there; the first frames of a first
    /// connect are not old, though the link is not Ready yet. An unknown protocol's info has no
    /// age.
    #[test]
    fn the_notice_goes_with_a_fresh_reading_only() {
        let fresh = demo_hub().devices[0].telemetry_at;
        for page in device_pages() {
            for s in [lost(), LinkState::Connecting, LinkState::Handshake, LinkState::Ready] {
                assert!(told(&s, page, minutes(2), fresh).is_some(), "{s:?}, {page:?}");
            }
            for s in [LinkState::Handshake, LinkState::Ready] {
                for telemetry in [None, fresh] {
                    assert_eq!(told(&s, page, telemetry, fresh), None, "{s:?}, {page:?}");
                }
            }
            for s in [LinkState::Ready, lost(), LinkState::Off] {
                let mut hub = unknown_hub();
                let d = &mut hub.devices[0];
                (d.state, d.telemetry_at, d.settings_at) = (s, minutes(2), minutes(2));
                assert_eq!(old_data(Lang::En, page, d), None, "unknown, {page:?}");
            }
        }
    }

    /// A device that is off and sent nothing says on every page what to do, one whose link opened
    /// and dropped before the first frame that it is lost; while a connect is tried, or the link
    /// is just up, the readings are awaited.
    #[test]
    fn a_device_that_is_off_is_not_waited_for() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let off = [
            (Lang::En, "Disconnected: connect it on the Devices page",
                "Link lost: the reason is on the Devices page", "Waiting for the first"),
            (Lang::Uk, "Відключено: підключіть на сторінці «Пристрої»",
                "Зв'язок втрачено: причина на сторінці «Пристрої»", "Чекаю на перші"),
        ];
        for (lang, want, dropped, waits) in off {
            let mut app = App::with(lang, Page::Overview, demo_hub(), Some(0));
            let d = &mut app.hub.devices[0];
            (d.settings, d.telemetry, d.info) = (None, None, None);
            (d.settings_at, d.telemetry_at) = (None, None);
            for page in device_pages() {
                app.page = page;
                app.hub.devices[0].state = LinkState::Off;
                let all = drawn(&ctx, &mut app);
                assert!(all.lines().any(|t| t == want), "{page:?}: {all}");
                assert!(!all.contains(waits), "{page:?}: {all}");
                app.hub.devices[0].state = lost();
                let all = drawn(&ctx, &mut app);
                assert!(all.lines().any(|t| t == dropped), "{page:?}: {all}");
                assert!(!all.contains(waits), "{page:?}: {all}");
                for state in [LinkState::Connecting, LinkState::Handshake] {
                    app.hub.devices[0].state = state;
                    let all = drawn(&ctx, &mut app);
                    assert!(!all.contains(want), "{page:?}: {all}");
                    assert!(page == Page::Charts || all.contains(waits), "{page:?}: {all}");
                }
            }
        }
    }

    /// A battery of an earlier run that cannot be reached: from the first failed try on, while the
    /// next one waits or goes on, every page says that it could not connect and where the reason
    /// is; nothing is awaited, and nowhere is there a lost link, for there never was one. So also
    /// once the hub gave up.
    #[test]
    fn a_battery_that_never_connected_says_so_on_every_page() {
        use jkpulse::hub::ConnectError;
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let words = [
            (Lang::En, "Could not connect: the reason is on the Devices page",
                "Not connected, next try in", ["Waiting", "No readings yet", "ink lost"]),
            (Lang::Uk, "Не вдалося підключитися: причина на сторінці «Пристрої»",
                "Не підключено, нова спроба за", ["Чекаю", "Даних ще немає", "втрачено"]),
        ];
        for (lang, want, pill, never) in words {
            let mut hub = Hub::new(Arc::new(|_| Err(io::Error::other("a test opens nothing"))));
            hub.remember(demo_found());
            hub.reconnect(0);
            let mut app = App::with(lang, Page::Overview, hub, Some(0));
            for page in device_pages().filter(|p| *p != Page::Charts) {
                app.page = page;
                let all = drawn(&ctx, &mut app);
                assert!(all.contains(never[0]), "the first try, {page:?}: {all}");
            }
            // The hub's own thread: the try fails at once, its reason is kept from then on.
            let end = Instant::now() + Duration::from_secs(20);
            while app.hub.devices[0].connect_error.is_none() {
                assert!(Instant::now() < end, "no failed connect");
                app.hub.poll(Instant::now());
                std::thread::sleep(Duration::from_millis(2));
            }
            // The thread is let go: the states are the test's from here.
            let failed = app.hub.devices[0].connect_error.clone().unwrap();
            assert!(!failed.lasting);
            app.hub.disconnect(0);
            let gave_up = ConnectError { lasting: true, ..failed.clone() };
            for (state, e) in [
                (lost(), &failed),
                (LinkState::Connecting, &failed),
                (LinkState::Off, &gave_up),
            ] {
                let d = &mut app.hub.devices[0];
                (d.state, d.connect_error) = (state.clone(), Some(e.clone()));
                for page in device_pages() {
                    app.page = page;
                    let all = drawn(&ctx, &mut app);
                    let said = all.lines().filter(|t| *t == want).count();
                    assert_eq!(said, 1, "{state:?}, {page:?}: {all}");
                    assert!(!never.iter().any(|t| all.contains(t)), "{state:?}, {page:?}: {all}");
                }
                app.page = Page::Devices;
                let all = drawn(&ctx, &mut app);
                assert!(!all.contains(never[2]), "{state:?}: {all}");
                let waits = matches!(state, LinkState::Lost { .. });
                assert_eq!(all.contains(pill), waits, "{state:?}: {all}");
                let (_, dot) = link_words(theme::pal(&ctx), lang, &app.hub.devices[0]);
                assert!(!dot.contains(never[2]), "the bar's dot: {dot}");
            }
            // A link that did open and dropped is lost.
            let d = &mut app.hub.devices[0];
            (d.state, d.connect_error) = (lost(), None);
            assert!(drawn(&ctx, &mut app).contains(never[2]));
        }
    }

    /// Connect, from the search or in the battery's own row, shows that battery when the one
    /// shown is off; not beside one that is connected or tries to be, nor while a write waits.
    #[test]
    fn connect_shows_the_battery_beside_one_that_is_off() {
        use devices::Act;
        let ctx = egui::Context::default();
        let two = |shown: LinkState| {
            let mut app = App::with(Lang::En, Page::Devices, demo_hub2(), Some(0));
            app.hub.devices[0].state = shown;
            app.hub.devices[1].state = LinkState::Off;
            app
        };
        let third = || jkpulse::bt::Found { id: "demo-3".into(), ..other_found() };
        let acts: [fn() -> Act; 2] = [|| Act::Reconnect(1), || Act::Connect(other_found())];
        for act in acts {
            let mut app = two(LinkState::Off);
            app.on_devices(&ctx, Some(act()));
            assert_eq!((app.cur, app.page), (Some(1), Page::Devices), "the one shown is off");
            for on in [LinkState::Ready, LinkState::Connecting, LinkState::Handshake, lost()] {
                let mut app = two(on.clone());
                app.on_devices(&ctx, Some(act()));
                assert_eq!(app.cur, Some(0), "{on:?}: it stays");
            }
            let mut app = two(LinkState::Off);
            let mut e = demo_edit("balance_trigger_delta", "0.011");
            e.sent(0x06, None);
            app.edit = Some(e);
            app.on_devices(&ctx, Some(act()));
            assert!(app.cur == Some(0) && app.edit.is_some(), "a write waits: the page is held");
        }
        let mut app = two(LinkState::Off);
        app.on_devices(&ctx, Some(Act::Connect(third())));
        assert_eq!(app.cur, Some(2), "one the hub did not have");
        let mut app = two(LinkState::Off);
        app.on_devices(&ctx, Some(Act::Reconnect(0)));
        assert_eq!(app.cur, Some(0), "itself");
    }

    /// The checkbox of the tray, by a click, and what is remembered of it. `logic` is not run: it
    /// would put an icon into this computer's tray.
    #[test]
    fn the_tray_is_switched_on_the_devices_page() {
        let dir = prefs::tests::Temp::new("tray");
        let open = || Some(Keeper::open(dir.file()).unwrap());
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::start(open(), demo_hub());
        assert!(!app.tray_on, "off at first");
        for on in [true, false] {
            let all = drawn_at(&ctx, &mut app, 1600.0, vec![]);
            let name = |t: &str| t.contains("tray") || t.contains("в трей") || t == "Значок у треї";
            let at = all.iter().find(|(t, _)| name(t)).expect("the checkbox").1.center();
            click_in(&ctx, &mut app, vec2(1280.0, 1600.0), at);
            assert_eq!(app.tray_on, on);
            app.on_exit(None);
            assert_eq!(App::start(open(), demo_hub()).tray_on, on, "after a restart");
        }
    }

    /// What goes into the file: the language only once it was chosen by hand, the size the window
    /// has while it is not maximized, a battery once a link to it has opened, without the search's
    /// RSSI. Written at the exit, or once settled.
    #[test]
    fn what_is_remembered() {
        let dir = prefs::tests::Temp::new("what");
        let saved = || Keeper::open(dir.file()).unwrap().saved;
        let mut app = App::start(Some(Keeper::open(dir.file()).unwrap()), demo_hub());
        let first = app.lang;
        assert_eq!(app.remember(), None, "nothing to keep yet");
        app.drawn = Some(([1100, 700], false));
        app.on_exit(None);
        let sized = Prefs { size: Some([1100, 700]), ..Prefs::default() };
        assert_eq!(saved(), sized, "the system's language and a battery with no link are not");
        app.lang = if first == Lang::En { Lang::Uk } else { Lang::En };
        app.drawn = Some(([1920, 1080], true));
        app.hub.devices[0].known = true;
        assert!(app.remember().is_some(), "not settled");
        assert_eq!(saved(), sized);
        app.on_exit(None);
        let got = saved();
        assert_eq!((got.lang, got.size, got.maximized), (Some(app.lang), sized.size, true));
        assert_eq!(got.batteries, [Found { rssi: None, ..demo_found() }]);
        // Chosen back by hand, it is a choice too.
        app.lang = first;
        app.on_exit(None);
        assert_eq!(saved().lang, Some(first));
        // Drawn, the window tells its size, without the pages' zoom.
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        drawn_at(&ctx, &mut app, 800.0, vec![]);
        assert_eq!(app.drawn, Some(([1280, 800], false)));
        ctx.set_zoom_factor(1.25);
        (0..3).for_each(|_| drop(drawn_at(&ctx, &mut app, 800.0, vec![])));
        assert_eq!(app.drawn, Some(([1600, 1000], false)), "1280 × 800 points of 1.25");
    }

    #[test]
    fn the_window_has_an_icon_of_its_own() {
        let i = icon();
        assert_eq!((i.width, i.height), (256, 256));
        assert_eq!(i.rgba[3], 0, "a transparent corner");
    }

    /// The tests' and the pictures' windows have no file.
    #[test]
    fn a_window_of_a_test_remembers_nothing() {
        let mut app = App::with(Lang::En, Page::Devices, demo_hub(), Some(0));
        app.lang = Lang::Uk;
        assert!(app.keeper.is_none() && app.remember().is_none());
    }

    /// The notice stands above the page: it does not move when the page is scrolled to its end.
    #[test]
    fn the_notice_stays_while_the_page_scrolls() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Status, demo_hub(), Some(0));
        app.hub.devices[0].state = LinkState::Off;
        let mut at = |end| {
            app.hub.devices[0].telemetry_at = minutes(2);
            app.scroll = Some(if end { Align::Max } else { Align::Min });
            // The scroll shows some frames later.
            (0..8).for_each(|_| drop(drawn_at(&ctx, &mut app, 600.0, vec![])));
            let all = drawn_at(&ctx, &mut app, 600.0, vec![]);
            let notice = all.iter().find(|(t, _)| t.starts_with("⚠ Data from"));
            let page: Vec<_> = all.iter().map(|(t, _)| t.clone()).collect();
            (notice.expect("the notice").1.top(), page)
        };
        let (top, end) = (at(false), at(true));
        assert_eq!(top.0, end.0, "the notice's place");
        assert_ne!(top.1, end.1, "the page is scrolled");
    }

    /// Tab goes over every page in the smallest window, without an open edit: each stop has a name
    /// and is seen whole, the page scrolled to it; the window buttons come last, for Tab, Tab,
    /// Enter once closed the window. Shift+Tab goes the same way back.
    #[test]
    fn tab_walks_over_every_page_in_sight() {
        // A page a thread: some have eighty stops, each a few frames.
        std::thread::scope(|s| {
            for page in Page::ALL {
                s.spawn(move || walk(page));
            }
        });
    }

    fn walk(page: Page) {
        use egui::{Key, Modifiers};
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, page, demo_hub2(), Some(0));
        alarm(&mut app, 0, "alarms", 2);
        alarm(&mut app, 1, "alarms", 2);
        let mut round = |modifiers| {
            let tab = egui::Event::Key {
                key: Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            let mut draw = |events| drop(drawn_in(&ctx, &mut app, SMALL, events));
            ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
            draw(vec![]);
            draw(vec![]);
            let mut ids = Vec::new();
            loop {
                // Back, the focus moves a frame later; the page comes to it in two more.
                draw(vec![tab.clone()]);
                (0..3).for_each(|_| draw(vec![]));
                let id = ctx.memory(|m| m.focused()).expect("a stop");
                if ids.contains(&id) {
                    assert_eq!(id, ids[0], "{page:?}: round to the first, after {}", ids.len());
                    return ids;
                }
                let w = ctx.viewport(|v| v.prev_pass.widgets.get(id).copied()).expect("drawn");
                let at = (ids.len(), w.rect, w.interact_rect);
                assert!(w.rect.is_positive(), "{page:?}: no place, {at:?}");
                let seen = w.interact_rect.expand(0.5).contains_rect(w.rect);
                assert!(seen, "{page:?}: out of sight, {at:?}");
                ids.push(id);
            }
        };
        let ids = round(Modifiers::NONE);
        let mut back = round(Modifiers::SHIFT);
        back.reverse();
        assert_eq!(back, ids, "{page:?}: the way back");
        assert_eq!(stops(&ctx).len(), ids.len(), "{page:?}: every stop is reached");
        let names = names_of(&ctx, &mut app, SMALL, &ids);
        assert!(names.iter().all(|n| !n.trim().is_empty()), "{page:?}: no name, {names:?}");
        let own = ["Close", "Maximize", "Minimize"];
        let of_window = if frame::OWN { &own[..] } else { &[] };
        let (rest, last) = names.split_at(names.len() - of_window.len());
        assert_eq!(last, of_window, "{page:?}");
        assert!(!rest.iter().any(|n| own.contains(&n.as_str())), "{page:?}: {rest:?}");
    }

    /// What can be pressed or typed into has a name of its own, on every page of every kind of
    /// device, in both languages: without an edit, and with each kind of one in every stage.
    #[test]
    fn every_control_has_a_name_of_its_own() {
        let two = || {
            let mut app = App::with(Lang::En, Page::Devices, demo_hub2(), Some(0));
            alarm(&mut app, 0, "alarms", 2);
            alarm(&mut app, 1, "alarms", 2);
            app.search = Scan::Found.search();
            app.hub
        };
        let kinds = older_hubs().into_iter().chain([
            ("two with alarms", two()),
            ("unknown", unknown_hub()),
            ("a balancer off", balancer_off_hub()),
        ]);
        std::thread::scope(|s| {
            for (what, hub) in kinds {
                s.spawn(move || pages_are_named(what, hub));
            }
            for lang in [Lang::En, Lang::Uk] {
                s.spawn(move || edits_are_named(lang));
            }
        });
    }

    fn pages_are_named(what: &str, hub: Hub) {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Devices, hub, Some(0));
        app.search = Scan::Found.search();
        app.hub.devices[0].history = demo_history(Instant::now());
        for lang in [Lang::En, Lang::Uk] {
            app.lang = lang;
            for page in Page::ALL {
                app.page = page;
                let groups: Vec<_> = match page {
                    Page::Settings => settings::groups().collect(),
                    _ => vec!["Basic"],
                };
                for g in groups {
                    app.group = g;
                    let at = format!("{what}, {page:?} {g}, {lang:?}");
                    each_control_has_its_name(&ctx, &mut app, &at);
                }
            }
        }
    }

    fn edits_are_named(lang: Lang) {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let name = demo_found().name;
        // A number, a switch, a list, a passcode, a text, a date, one confirmed by the name.
        let fields = [
            ("cell_rcv", "3.620"),
            ("charge_mos_enable", "0"),
            ("uart1_protocol", "4"),
            ("bt_passcode", "123456"),
            ("bt_name", "JK-NEW"),
            ("manufacturing_date", "261220"),
            ("emergency_duration", "10"),
        ];
        let mut edits: Vec<_> = fields.map(|(k, t)| demo_edit(k, t)).into();
        edits.extend(stages().into_iter().map(|(_, w, back)| written(w, back)));
        edits.extend(cmd_stages().into_iter().map(|(_, w)| cmd_written(w)));
        let commands = jkpulse::fields::COMMANDS.iter();
        edits.extend(commands.map(|c| demo_cmd(c.key, "1", &name)));
        for e in edits {
            let mut app = App::with(lang, Page::Settings, demo_hub(), Some(0));
            app.group = group_of(&e).unwrap_or("Basic");
            let what = format!("{}, {:?}", e.key, e.stage);
            // Where the edit has its row.
            let pages: &[Page] = match e.field() {
                Some(_) if group_of(&e).is_some() => &[Page::Settings],
                Some(_) => &[Page::Device],
                None if e.key == "clock" => &[Page::Service, Page::Device],
                None => &[Page::Service],
            };
            app.edit = Some(e);
            for &page in pages {
                app.page = page;
                each_control_has_its_name(&ctx, &mut app, &format!("{page:?}, {what}"));
            }
        }
    }

    /// The result of a write and of a command is a live region, one node from Sent to the end, so
    /// a screen reader reads out each new text of it; an edit not sent has none. While it is open
    /// the page says once why its other buttons are off: by the result, else above the page.
    #[test]
    fn a_result_is_a_live_region_and_says_what_waits() {
        use egui::accesskit::{Live, Role};
        for lang in [Lang::En, Lang::Uk] {
            let ctx = egui::Context::default();
            theme::setup_fonts(&ctx);
            let by = lang.t("Nothing else can be changed until", "Поки це не закрито,");
            let above = lang.t("One change at a time.", "Лише одна зміна за раз.");
            let fields = stages().into_iter().map(|(_, w, back)| written(w, back));
            let commands = cmd_stages().into_iter().map(|(_, w)| cmd_written(w));
            for (page, other, edits) in [
                (Page::Settings, Page::Service, fields.collect::<Vec<_>>()),
                (Page::Service, Page::Device, commands.collect()),
            ] {
                let mut app = App::with(lang, page, demo_hub(), Some(0));
                app.group = group_of(&edits[0]).unwrap_or("Basic");
                let regions = |app: &mut App| {
                    let all = tree_ids(&ctx, app).into_iter();
                    let of = |(_, n): &(_, egui::accesskit::Node)| {
                        n.live() == Some(Live::Polite) && n.role() == Role::Status
                    };
                    all.filter(of).collect::<Vec<_>>()
                };
                assert_eq!(regions(&mut app).len(), 0);
                let (mut ids, mut texts) = (Vec::new(), Vec::new());
                for e in edits {
                    let stage = format!("{:?}", e.stage);
                    (app.page, app.edit) = (page, Some(e));
                    let all = drawn(&ctx, &mut app);
                    let live = regions(&mut app);
                    assert_eq!(live.len(), 1, "{stage}");
                    let text = live[0].1.label().expect("its text").to_string();
                    assert!(all.lines().collect::<String>().contains(&text), "{text}: {all}");
                    assert_eq!((all.matches(by).count(), all.matches(above).count()), (1, 0));
                    (ids.push(live[0].0), texts.push(text));
                    app.page = other;
                    let all = drawn(&ctx, &mut app);
                    assert_eq!((all.matches(by).count(), all.matches(above).count()), (0, 1));
                }
                assert!(ids.windows(2).all(|w| w[0] == w[1]), "{page:?}: one node: {ids:?}");
                texts.dedup();
                assert_eq!(texts.len(), ids.len(), "each stage has its text");
            }
        }
    }

    /// The tabs of the groups keep their place and the focus, whether the group shown has the sent
    /// edit or says that it is elsewhere.
    #[test]
    fn the_group_tabs_stay_while_an_edit_is_sent() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
        let (_, w, back) = stages().pop().expect("a stage");
        app.edit = Some(written(w, back));
        let mut tabs = |group| {
            app.group = group;
            let all = tree_ids(&ctx, &mut app).into_iter();
            let all = all.filter(|(_, n)| n.role() == egui::accesskit::Role::Tab);
            let at = |(id, n): (_, egui::accesskit::Node)| {
                (id, n.label().unwrap_or_default().to_string(), n.bounds().map(|b| b.y0))
            };
            let mut all: Vec<_> = all.map(at).collect();
            all.sort_by(|a, b| a.1.cmp(&b.1));
            all
        };
        let own = tabs("Active Balancer");
        assert!(own.len() > Page::ALL.len() + 5, "{own:?}");
        assert_eq!(tabs("Voltage"), own);
        assert_eq!(tabs("Active Balancer"), own);
    }

    /// Page Down, Page Up, End and Home scroll the Status page in the smallest window, whatever
    /// has the focus and on a device that is only read; not while a text is typed.
    #[test]
    fn the_page_keys_scroll_the_page() {
        use egui::Key;
        let press = |ctx: &egui::Context, app: &mut App, k| {
            drawn_in(ctx, app, SMALL, vec![key(k)]);
            drawn_in(ctx, app, SMALL, vec![]);
            drawn_in(ctx, app, SMALL, vec![])
        };
        // The second one's page is shorter: it ends sooner.
        for (hub, least) in [(demo_hub(), 400.0), (vector_hub!("jk02_24s-10.07"), 200.0)] {
            let ctx = egui::Context::default();
            theme::setup_fonts(&ctx);
            let mut app = App::with(Lang::En, Page::Status, hub, Some(0));
            (0..3).for_each(|_| drop(drawn_in(&ctx, &mut app, SMALL, vec![])));
            // The page's texts, below the bar.
            let page = |all: Vec<(String, Rect)>| -> Vec<(String, Rect)> {
                all.into_iter().filter(|(_, r)| r.top() > 70.0).collect()
            };
            let top = page(drawn_in(&ctx, &mut app, SMALL, vec![]));
            let down = page(press(&ctx, &mut app, Key::PageDown));
            // The first line after it is among the last ones before it: a screen, less a little.
            let kept = down.iter().find(|x| x.0.len() > 8).expect("a label");
            let was = top.iter().find(|x| x.0 == kept.0).expect("a line kept");
            let by = was.1.top() - kept.1.top();
            assert!((least..540.0).contains(&by), "Page Down: {by}");
            assert_eq!(page(press(&ctx, &mut app, Key::PageUp)), top, "Page Up");
            let end = page(press(&ctx, &mut app, Key::End));
            assert_ne!(end, top);
            assert_eq!(page(press(&ctx, &mut app, Key::PageDown)), end, "no further than the end");
            press(&ctx, &mut app, Key::Tab);
            assert_eq!(page(press(&ctx, &mut app, Key::Home)), top, "Home, a tab focused");
        }
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Service, demo_hub(), Some(0));
        app.edit = Some(demo_cmd("current_calibration", "123", ""));
        (0..3).for_each(|_| drop(drawn_in(&ctx, &mut app, SMALL, vec![])));
        press(&ctx, &mut app, Key::End);
        let all = drawn_in(&ctx, &mut app, SMALL, vec![]);
        let at = all.iter().find(|(t, _)| t == "123").expect("the input").1.center();
        click_in(&ctx, &mut app, SMALL, at);
        let before = drawn_in(&ctx, &mut app, SMALL, vec![]);
        for k in [Key::PageUp, Key::Home] {
            assert_eq!(press(&ctx, &mut app, k), before, "{k:?} is the field's");
        }
    }

    /// The notice is a live region: one node, named by the reason alone, so that a screen reader
    /// reads it out once and not each second; the text with the age is not live.
    #[test]
    fn the_notice_is_a_live_region() {
        use egui::accesskit::{Live, Role};
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let mut app = App::with(Lang::En, Page::Overview, demo_hub(), Some(0));
        let mut live = |app: &mut App| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear(); // no painter takes them
            let tree = out.platform_output.accesskit_update.expect("a tree");
            let nodes = tree.nodes.into_iter();
            let told: Vec<_> = nodes.filter(|(_, n)| n.live().is_some()).collect();
            let old = told.iter().find(|(_, n)| n.live() == Some(Live::Polite)).cloned();
            let quiet = told.iter().filter(|(_, n)| n.live() == Some(Live::Off));
            let quiet: Vec<_> = quiet.map(|(_, n)| n.value().unwrap_or_default().into()).collect();
            (told.len(), old, quiet)
        };
        assert_eq!(live(&mut app).0, 0, "fresh: nothing is live");
        let mut ids = Vec::new();
        for age in [7, 9] {
            app.hub.devices[0].telemetry_at = minutes(age);
            let (n, old, quiet): (_, _, Vec<String>) = live(&mut app);
            let (id, node) = old.expect("a live node");
            assert_eq!((n, node.role()), (2, Role::Status));
            assert_eq!(node.label(), Some("Old data: connected, waiting for new data"));
            assert!(quiet.len() == 1 && quiet[0].contains(&format!("{age} min ago")), "{quiet:?}");
            ids.push(id);
        }
        assert_eq!(ids[0], ids[1], "the same node: nothing new to read out");
    }

    /// A field being typed into keeps the focus when the notice comes and when it goes.
    #[test]
    fn typing_goes_on_when_the_notice_comes() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
        app.edit = Some(demo_edit("balance_trigger_delta", "0.01"));
        app.group = app.edit.as_ref().and_then(group_of).expect("its group");
        drawn_at(&ctx, &mut app, WHOLE, vec![]);
        let all = drawn_at(&ctx, &mut app, WHOLE, vec![]);
        let input = all.iter().find(|(t, _)| t == "0.01").expect("the input").1.center();
        click_at(&ctx, &mut app, input);
        let fresh = app.hub.devices[0].telemetry_at;
        let old = minutes(2);
        for (came, digit) in [(fresh, "1"), (old, "2"), (old, "3"), (fresh, "4")] {
            app.hub.devices[0].telemetry_at = came;
            drawn_at(&ctx, &mut app, WHOLE, vec![]);
            drawn_at(&ctx, &mut app, WHOLE, vec![egui::Event::Text(digit.into())]);
        }
        let mut text: Vec<char> = app.edit.as_ref().unwrap().text.chars().collect();
        text.sort_unstable();
        assert_eq!(String::from_iter(text), ".0011234", "every digit typed");
    }

    /// The commands `logic` sends to the window, run alone as for a hidden one, which has the
    /// focus or not.
    fn commands(app: &mut App, focused: bool) -> Vec<egui::ViewportCommand> {
        let mut input = egui::RawInput::default();
        let info = egui::ViewportInfo { focused: Some(focused), ..Default::default() };
        input.viewports.insert(egui::ViewportId::ROOT, info);
        let mut frame = eframe::Frame::_new_kittest();
        let ctx = egui::Context::default();
        let out = ctx.run_logic(&input, |ctx| app.logic(ctx, &mut frame));
        out.viewport_commands.get(&egui::ViewportId::ROOT).cloned().unwrap_or_default()
    }

    /// A fault of a battery is marked on every page, whichever battery is shown: by the count for
    /// the one shown, by its name for another, by the count in its row. "Fully charged" is no
    /// fault; a battery that is off has no mark, nor has one that sends no alarm word.
    #[test]
    fn a_fault_is_marked_on_every_page() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let marks = |app: &mut App| {
            let all = drawn_at(&ctx, app, 860.0, vec![]).into_iter().map(|(t, _)| t);
            all.filter(|t| t.starts_with('⚠')).collect::<Vec<_>>()
        };
        for (lang, page) in [Lang::En, Lang::Uk].iter().flat_map(|l| Page::ALL.map(|p| (*l, p))) {
            // Without the Overview's own lines, a fault of the battery shown by its name each.
            let mark = |app: &mut App| {
                let all = app.cur.map(|i| model::faults(&app.hub.devices[i])).unwrap_or_default();
                let named = |t: &str| all.iter().any(|a| t == a.en || t == a.uk);
                let mut marks = marks(app);
                marks.retain(|t| !named(t.trim_start_matches("⚠ ")));
                marks
            };
            let row = |marks: &[&str], n: &str| {
                let mut all: Vec<String> = marks.iter().map(|t| t.to_string()).collect();
                all.extend((page == Page::Devices).then(|| n.to_string()));
                all
            };
            let mut app = App::with(lang, page, demo_hub2(), Some(0));
            alarm(&mut app, 0, "alarms", 1 << 4);
            assert_eq!(mark(&mut app), [""; 0], "{page:?}: fully charged");
            alarm(&mut app, 1, "alarms", 1 << 4 | 1 << 5 | 1 << 12);
            alarm(&mut app, 1, "user_alarms_2", 1 << 9);
            assert_eq!(mark(&mut app), row(&["⚠ JK-TEST-2"], "⚠ 3"), "{page:?}: another one");
            app.cur = Some(1);
            assert_eq!(mark(&mut app), row(&["⚠ 3"], "⚠ 3"), "{page:?}: the one shown");
            app.cur = None;
            let none = mark(&mut app);
            assert_eq!(none, row(&["⚠ JK-TEST-2"], "⚠ 3"), "{page:?}: none is shown");
            app.hub.devices[1].state = LinkState::Off;
            assert_eq!(mark(&mut app), [""; 0], "{page:?}: off");
        }
        let mut app = App::with(Lang::En, Page::Devices, balancer_hub(), Some(0));
        assert_eq!(marks(&mut app), [""; 0], "a JK04 sends no alarm word");
    }

    /// The marks of a battery whose readings are old say so.
    #[test]
    fn a_mark_from_old_readings_says_so() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (lang, old) in [(Lang::En, "old data"), (Lang::Uk, "старі дані")] {
            let mut app = App::with(lang, Page::Devices, demo_hub2(), Some(0));
            alarm(&mut app, 1, "alarms", 1 << 5);
            app.hub.devices[1].telemetry_at = Some(Came::ago(FRESH));
            let all = drawn(&ctx, &mut app);
            for want in [format!("⚠ JK-TEST-2 · {old}"), format!("⚠ 1 · {old}")] {
                assert!(all.lines().any(|t| t == want), "no {want:?}: {all}");
            }
            // The widest row: its lost link is told beside the mark, once, and the RSSI of the
            // search makes room.
            app.hub.devices[1].state = lost();
            let all = drawn(&ctx, &mut app);
            for want in [&format!("⚠ JK-TEST-2 · {old}"), "⚠ 1"] {
                assert!(all.lines().any(|t| t == want), "no {want:?}: {all}");
            }
            assert!(!all.contains("\u{2212}72"), "{all}");
        }
    }

    /// A new fault of any battery asks for attention once, and the window's title has the mark
    /// while a battery has a fault; also while the window is hidden (`logic` alone).
    #[test]
    fn a_new_fault_asks_for_attention_once() {
        use egui::UserAttentionType::{Critical, Reset};
        use egui::ViewportCommand::{RequestUserAttention as Ask, Title};
        let mut app = App::with(Lang::En, Page::Overview, demo_hub2(), Some(0));
        let (on, off) = (|| Title("⚠ JK Pulse".into()), || Title("JK Pulse".into()));
        assert_eq!(commands(&mut app, false), [], "no fault");
        alarm(&mut app, 1, "alarms", 1 << 4);
        assert_eq!(commands(&mut app, false), [], "fully charged");
        alarm(&mut app, 1, "alarms", 1 << 4 | 1 << 6);
        assert_eq!(commands(&mut app, false), [Ask(Critical), on()], "a fault");
        for _ in 0..3 {
            assert_eq!(commands(&mut app, false), [], "not one a frame");
        }
        alarm(&mut app, 1, "user_alarms_2", 1 << 6);
        assert_eq!(commands(&mut app, false), [], "the same fault in the other word");
        alarm(&mut app, 0, "alarms", 1 << 6);
        assert_eq!(commands(&mut app, false), [Ask(Critical)], "the first battery's too");
        alarm(&mut app, 1, "alarms", 1 << 6 | 1 << 5);
        assert_eq!(commands(&mut app, false), [Ask(Critical)], "another one of the second");
        assert_eq!(commands(&mut app, true), [Ask(Reset)], "seen: X11 keeps asking otherwise");
        assert_eq!(commands(&mut app, true), []);
        for i in 0..2 {
            alarm(&mut app, i, "alarms", 0);
            alarm(&mut app, i, "user_alarms_2", 0);
            assert_eq!(commands(&mut app, false), if i == 0 { vec![] } else { vec![off()] });
        }
        alarm(&mut app, 1, "alarms", 1 << 6);
        assert_eq!(commands(&mut app, false), [Ask(Critical), on()], "it came back: new again");
    }

    /// The same fault after a reconnect is not new; a battery that is off does not hold the title;
    /// an old reading raises nothing, and its fault is new once a fresh one has it.
    #[test]
    fn a_reconnect_and_an_old_reading_raise_nothing() {
        use egui::UserAttentionType::Critical;
        use egui::ViewportCommand::{RequestUserAttention as Ask, Title};
        let mut app = App::with(Lang::En, Page::Overview, demo_hub2(), Some(0));
        let fresh = app.hub.devices[1].telemetry_at;
        let (on, off) = (|| Title("⚠ JK Pulse".into()), || Title("JK Pulse".into()));
        alarm(&mut app, 1, "alarms", 1 << 6);
        assert_eq!(commands(&mut app, false), [Ask(Critical), on()]);
        for state in [lost(), LinkState::Connecting, LinkState::Handshake, LinkState::Ready] {
            app.hub.devices[1].state = state;
            assert_eq!(commands(&mut app, false), [], "a reconnect");
        }
        app.hub.devices[1].state = LinkState::Off;
        assert_eq!(commands(&mut app, false), [off()], "off");
        app.hub.devices[1].state = LinkState::Ready;
        assert_eq!(commands(&mut app, false), [on()], "connected again: the fault it had");
        alarm(&mut app, 1, "alarms", 1 << 6 | 1 << 5);
        app.hub.devices[1].telemetry_at = Some(Came::ago(FRESH));
        assert_eq!(commands(&mut app, false), [], "an old reading");
        app.hub.devices[1].telemetry_at = fresh;
        assert_eq!(commands(&mut app, false), [Ask(Critical)], "a fresh one");
    }

    /// Review Focus 2: another device becomes the current one, or none, while an edit is open
    /// (sent or not): the edit is cancelled, never applied to it.
    #[test]
    fn edit_of_another_device_is_cancelled() {
        let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
        for (sent, cur) in [(false, Some(1)), (true, Some(1)), (false, None)] {
            let mut e = demo_edit("balance_trigger_delta", "0.011");
            if sent {
                e.sent(0x06, Some(jkpulse::fields::Value::Num(0.010)));
            }
            (app.edit, app.cur) = (Some(e), Some(0));
            app.feed();
            assert!(app.edit.is_some(), "the same device");
            app.cur = cur;
            app.feed();
            assert!(app.edit.is_none(), "sent: {sent}, now {cur:?}");
        }
        // A command, sent: the same.
        let mut e = demo_cmd("emergency_on", "", &demo_found().name);
        e.sent(0x6B, None);
        (app.edit, app.cur) = (Some(e), Some(1));
        app.feed();
        assert!(app.edit.is_none(), "a command");
    }

    /// W-6: Show (the Devices page) changes the device the pages show, except while the
    /// window's write or command waits for its answer (Sent: a few seconds). In every other stage
    /// the switch cancels the edit, never applying it to the other device, and masks a shown
    /// passcode.
    #[test]
    fn switch_waits_only_for_a_sent_answer() {
        use jkpulse::fields::Value;
        use jkpulse::frame::AckStatus::Accepted;
        use jkpulse::hub::WriteState::{Answered, Lost, NoAnswer};
        let (ctx, name, code) = (egui::Context::default(), demo_found().name, 0x06);
        let mut write = demo_edit("balance_trigger_delta", "0.011");
        write.sent(code, Some(Value::Num(0.010)));
        let mut cmd = demo_cmd("emergency_on", "", &name);
        cmd.sent(0x6B, None);
        for sent in [write, cmd] {
            let mut app = App::with(Lang::En, Page::Devices, demo_hub2(), Some(0));
            app.edit = Some(sent);
            app.on_devices(&ctx, Some(devices::Act::Show(1)));
            assert_eq!((app.cur, app.page), (Some(0), Page::Devices), "waits for the answer");
            assert!(app.edit.is_some(), "kept: its answer is seen");
            assert!(app.switch(0), "the same device is no switch");
        }
        let answers = [
            None,
            Some(Answered { code, status: Accepted, certain: true }),
            Some(NoAnswer { code }),
            Some(Lost { code }),
        ];
        for w in answers {
            let mut app = App::with(Lang::En, Page::Device, demo_hub2(), Some(0));
            let mut e = demo_edit("balance_trigger_delta", "0.011");
            if let Some(w) = w {
                e.sent(code, Some(Value::Num(0.010)));
                e.on_write(&w);
            }
            app.edit = Some(e);
            app.see();
            app.reveal.toggle("bt_passcode");
            app.see();
            assert!(app.reveal.shown("bt_passcode"));
            assert!(app.switch(1), "{w:?}");
            assert_eq!((app.cur, app.page), (Some(1), Page::Device));
            assert!(app.edit.is_none(), "cancelled: {w:?}");
            assert!(!app.reveal.shown("bt_passcode"), "masked: {w:?}");
        }
        // Show also opens the device's Overview.
        let mut app = App::with(Lang::En, Page::Devices, demo_hub2(), Some(0));
        app.on_devices(&ctx, Some(devices::Act::Show(1)));
        assert_eq!((app.cur, app.page), (Some(1), Page::Overview));
    }

    /// The Devices and Charts pages draw every state without a panic, in both languages: each
    /// search, two devices in each link state (one recording), none; the charts with no
    /// history, one sample, a sensor absent, flat readings, two hours of frames, the device off
    /// or its link lost while recording, a recording stopped or refused, a dialog open.
    #[test]
    fn devices_and_charts_pages_draw_every_state() {
        use jkpulse::hub::Sample;
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut draw = |app: &mut App| {
            let mut out = ctx.run_ui(input.clone(), |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear(); // no painter takes them
        };
        let dir = std::env::temp_dir().join(format!("jkpulse-gui-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); // left by a failed run whose pid came back
        std::fs::create_dir_all(&dir).unwrap();
        let now = Instant::now();
        let lost = || LinkState::Lost { reason: "x".into(), retry_at: now + REPAINT };
        let states = [LinkState::Ready, LinkState::Connecting, LinkState::Handshake, lost()];
        let at = |secs: u64| now.checked_sub(Duration::from_secs(secs)).unwrap_or(now);
        let flat: std::collections::VecDeque<Sample> =
            (0..100).map(|k| Sample { t: at(100 - k), v: [0.0; 8] }).collect();
        let long = (0..7200).map(|k| Sample { t: at(7200 - k), v: [k as f32; 8] }).collect();
        let mut absent = demo_history(now);
        absent.iter_mut().for_each(|s| s.v[7] = f32::NAN);
        let mut none = demo_history(now);
        none.iter_mut().for_each(|s| s.v = [f32::NAN; 8]);
        let one = demo_history(now).into_iter().last().into_iter().collect();
        let histories = [Default::default(), one, absent, none, flat, long, demo_history(now)];
        for lang in [Lang::Uk, Lang::En] {
            let mut app = App::with(lang, Page::Devices, demo_hub2(), Some(0));
            app.hub.record(0, Some(&dir.join(format!("{lang:?}.csv")))).unwrap();
            for scan in [Scan::Idle, Scan::Running, Scan::Found, Scan::Nothing, Scan::Failed] {
                app.search = scan.search();
                for s in states.iter().chain([&LinkState::Off]) {
                    app.hub.devices[1].state = s.clone();
                    draw(&mut app);
                }
            }
            app.cur = None;
            draw(&mut app);
            app.hub.devices.clear();
            draw(&mut app);
            let mut app = App::with(lang, Page::Charts, demo_hub(), Some(0));
            for h in histories.clone() {
                app.hub.devices[0].history = h;
                draw(&mut app);
            }
            app.hub.record(0, Some(&dir.join(format!("{lang:?}-2.csv")))).unwrap();
            for s in [LinkState::Off, lost(), LinkState::Ready] {
                app.hub.devices[0].state = s;
                draw(&mut app);
            }
            app.hub.record(0, None).unwrap();
            let full = (io::ErrorKind::StorageFull, "no space left on device".into());
            app.hub.devices[0].csv_error = Some(full);
            draw(&mut app);
            for e in [io::ErrorKind::AlreadyExists, io::ErrorKind::PermissionDenied] {
                app.record_error = Some((0, e.into()));
                draw(&mut app);
            }
            app.save = Some((0, std::sync::mpsc::channel().1, now));
            draw(&mut app);
            let no_dialog = io::Error::new(io::ErrorKind::Unsupported, "no dialog");
            app.record_error = Some((0, no_dialog));
            draw(&mut app);
            app.cur = None;
            draw(&mut app);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The save dialog's answer starts the recording of the device it was opened for, not the
    /// one shown now; a file that exists is refused and said; Cancel ends it.
    #[test]
    fn saved_file_records_the_device_it_was_asked_for() {
        let dir = std::env::temp_dir().join(format!("jkpulse-save-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); // left by a failed run whose pid came back
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("capture.csv");
        let mut app = App::with(Lang::En, Page::Charts, demo_hub2(), Some(1));
        // Asked 2 s ago: a user's answer, not a dialog that never appeared.
        let asked = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
        let answer = |app: &mut App, path: Option<PathBuf>| {
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(path).unwrap();
            app.save = Some((0, rx, asked));
            app.saved();
            assert!(app.save.is_none(), "answered");
        };
        answer(&mut app, Some(path.clone()));
        assert_eq!(app.hub.devices[0].recording(), Some(path.as_path()));
        assert_eq!((app.hub.devices[1].recording(), app.record_error.is_none()), (None, true));
        app.hub.record(0, None).unwrap();
        answer(&mut app, Some(path.clone()));
        let refused = app.record_error.as_ref().map(|(i, e)| (*i, e.kind()));
        assert_eq!(refused, Some((0, io::ErrorKind::AlreadyExists)), "never overwritten");
        assert_eq!(app.hub.devices[0].recording(), None);
        app.record_error = None;
        answer(&mut app, None);
        assert_eq!(app.hub.devices[0].recording(), None, "cancelled");
        assert!(app.record_error.is_none(), "a cancel says nothing");
        // No dialog at all (M10: rfd answers None at once with no portal and no zenity): said.
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(None).unwrap();
        app.save = Some((0, rx, Instant::now()));
        app.saved();
        let kind = app.record_error.as_ref().map(|(i, e)| (*i, e.kind()));
        assert_eq!(kind, Some((0, io::ErrorKind::Unsupported)), "no dialog appeared");
        // A dialog still open: nothing yet.
        let (_tx, rx) = std::sync::mpsc::channel::<Option<PathBuf>>();
        app.save = Some((0, rx, Instant::now()));
        app.saved();
        assert!(app.save.is_some(), "still open");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The table's fields the device of `app` sends, or does not.
    fn fields(app: &App, sent: bool) -> Vec<&'static jkpulse::fields::Field> {
        use jkpulse::fields::Block;
        let d = &app.hub.devices[0];
        let frame = |b| match b {
            Block::Settings => d.settings.as_ref(),
            Block::Telemetry => d.telemetry.as_ref(),
            Block::Info => d.info.as_ref(),
        };
        let all = jkpulse::fields::FIELDS.iter();
        all.filter(|f| frame(f.block).is_some_and(|x| x.reports(f)) == sent).collect()
    }

    /// Every page of an older BMS and of an older firmware, in both languages: no row of a field
    /// it does not send, and a row of each it does.
    #[test]
    fn pages_show_only_what_the_device_sends() {
        use jkpulse::fields::Block;
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (name, hub) in older_hubs() {
            let mut app = App::with(Lang::En, Page::Overview, hub, Some(0));
            for lang in [Lang::En, Lang::Uk] {
                app.lang = lang;
                let label = |f: &&jkpulse::fields::Field| settings::label(lang, f);
                let there: Vec<_> = fields(&app, true).iter().map(label).collect();
                let absent: Vec<_> = fields(&app, false).iter().map(label).collect();
                let mut seen = Vec::new();
                // The Overview's rows are its own: `overview_has_a_dash_for_what_is_not_sent`.
                for page in [Page::Cells, Page::Status, Page::Settings, Page::Device, Page::Service]
                {
                    app.page = page;
                    let groups: Vec<_> = match page {
                        Page::Settings => settings::groups().collect(),
                        _ => vec!["Basic"],
                    };
                    for g in groups {
                        app.group = g;
                        for (t, _) in drawn_at(&ctx, &mut app, WHOLE, vec![]) {
                            let wrong = absent.contains(&t) && !there.contains(&t);
                            assert!(!wrong, "{name}, {page:?} {g}: {t:?} is not sent");
                            seen.push(t);
                        }
                    }
                }
                for f in fields(&app, true) {
                    let cells = match app.hub.devices[0].settings.as_deref() {
                        Some(s) => jkpulse::fields::field("cell_count").unwrap().read(s),
                        None => panic!("{name}: no settings"),
                    };
                    let jkpulse::fields::Value::Num(cells) = cells else { panic!() };
                    // Not rows by their label: the Cells page's own, the wires past the last
                    // cell and the lists of protocols a port allows.
                    let n = f.key.strip_prefix("wire_resistance_").and_then(|n| n.parse().ok());
                    let own = f.block == Block::Telemetry && f.group == "Cells"
                        || n.is_some_and(|n: f64| n > cells)
                        || f.key.ends_with("_protocols");
                    let row = label(&f);
                    assert!(own || seen.contains(&row), "{name}: no row {:?} ({})", row, f.key);
                }
            }
        }
    }

    /// A balancer switched off reads off, not idle, on both Overviews and on Cells; one that works
    /// all the same reads as working. Without the settings Cells cannot tell, and says idle.
    #[test]
    fn a_balancer_switched_off_is_not_idle() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let has = |app: &mut App, want: &str, not: &str| {
            let all = drawn(&ctx, app);
            assert!(all.lines().any(|t| t == want), "no {want:?}: {all}");
            assert!(!all.lines().any(|t| t == not), "{not:?}: {all}");
        };
        type Case = (fn() -> Hub, Page, [&'static str; 2], [&'static str; 2]);
        let cases: [Case; 6] = [
            (balancer_off_hub, Page::Overview, ["Balancer off", "Балансир вимкнено"],
                ["Balancer idle", "Балансир у спокої"]),
            (balancer_off_hub, Page::Cells, ["off", "вимкнено"], ["idle", "у спокої"]),
            (|| balancer_doing(0, false), Page::Overview, ["Balancer off", "Балансир вимкнено"],
                ["Balancer idle", "Балансир у спокої"]),
            (demo_hub, Page::Overview, ["Balancer idle", "Балансир у спокої"],
                ["Balancer off", "Балансир вимкнено"]),
            (demo_hub, Page::Cells, ["idle", "у спокої"], ["off", "вимкнено"]),
            (|| balancer_doing(1, false), Page::Overview, ["Balancing", "Балансує"],
                ["Balancer off", "Балансир вимкнено"]),
        ];
        for (hub, page, want, not) in cases {
            for (i, lang) in [Lang::En, Lang::Uk].into_iter().enumerate() {
                has(&mut App::with(lang, page, hub(), Some(0)), want[i], not[i]);
            }
        }
        let mut hub = balancer_off_hub();
        hub.devices[0].settings = None;
        has(&mut App::with(Lang::En, Page::Cells, hub, Some(0)), "idle", "off");
    }

    /// The balance current has one sign and unit on the balancer's Overview and on Cells; the
    /// large number of that Overview has its name.
    #[test]
    fn balance_current_reads_alike_on_every_page() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (page, name) in [(Page::Overview, "Cell difference"), (Page::Cells, "Balancer")] {
            let mut app = App::with(Lang::En, page, balancer_hub(), Some(0));
            let all = drawn(&ctx, &mut app);
            for want in ["\u{2212}2.60 A", name] {
                assert!(all.lines().any(|t| t == want), "{page:?}, no {want:?}: {all}");
            }
        }
    }

    /// Every button that opens an edit or a command.
    const OPENS: [&str; 5] =
        ["Edit", "Run…", "Sync to this PC…", "Emergency start on", "Emergency start off"];

    /// On a BMS nothing is written to, no button opens anything, the reason stands on the page
    /// once, and an edit that is open all the same (a link told anew) cannot be sent. On the
    /// usual one the same clicks open an edit: the test would see it.
    #[test]
    fn a_locked_device_has_no_button_that_works() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut hubs: Vec<_> = older_hubs().into_iter().collect();
        hubs.extend([("unknown", unknown_hub()), ("the usual", demo_hub())]);
        for (name, hub) in hubs {
            let locked = !matches!(name, "32S 11.17" | "the usual");
            let mut app = App::with(Lang::En, Page::Overview, hub, Some(0));
            let why = settings::closed(&app.hub.devices[0]).map(|c| c.text(false));
            assert_eq!(why.is_some(), locked, "{name}");
            for page in [Page::Settings, Page::Service, Page::Device] {
                app.page = page;
                if name == "unknown" && page != Page::Device {
                    continue; // `unknown_protocol_shows_the_device_page_only`
                }
                drawn_at(&ctx, &mut app, WHOLE, vec![]);
                let all = drawn_at(&ctx, &mut app, WHOLE, vec![]);
                let said = all.iter().filter(|(t, _)| Some(t) == why.as_ref()).count();
                assert_eq!(said, usize::from(locked), "{name}, {page:?}: the reason, once");
                let (mut tried, mut opened) = (0, 0);
                for (t, r) in all.iter().filter(|(t, _)| OPENS.contains(&t.as_str())) {
                    click_at(&ctx, &mut app, r.center());
                    tried += 1;
                    let open = app.edit.take().is_some();
                    assert!(!(locked && open), "{name}, {page:?}: {t} opened an edit");
                    opened += usize::from(open);
                }
                assert!(tried > 0, "{name}, {page:?}: no button");
                assert!(locked || opened > 0, "{name}, {page:?}: the clicks reach nothing");
            }
            if !locked {
                continue;
            }
            // An edit left open, everything filled in: Write and Run stay off.
            let write = demo_edit("balance_trigger_delta", "0.011");
            let name_typed = demo_found().name;
            for (page, e, go) in [
                (Page::Settings, write, "Write"),
                (Page::Service, demo_cmd("restart", "", &name_typed), "Run"),
            ] {
                if name == "unknown" {
                    continue;
                }
                (app.page, app.group, app.edit) = (page, group_of(&e).unwrap_or("Basic"), Some(e));
                drawn_at(&ctx, &mut app, WHOLE, vec![]);
                let all = drawn_at(&ctx, &mut app, WHOLE, vec![]);
                let at = all.iter().find(|(t, _)| t == go).expect("the button").1.center();
                click_at(&ctx, &mut app, at);
                let e = app.edit.take().expect("still open");
                assert_eq!(e.stage, Stage::Editing, "{name}, {page:?}");
            }
            // The clock's Sync has no card there, an edit of it no Run.
            (app.page, app.edit) = (Page::Device, Some(demo_cmd("clock", "", &name_typed)));
            drawn_at(&ctx, &mut app, WHOLE, vec![]);
            let all = drawn_at(&ctx, &mut app, WHOLE, vec![]);
            assert!(!all.iter().any(|(t, _)| t == "Run"), "{name}: {all:?}");
            assert!(app.hub.devices[0].last_sent.is_none(), "{name}: nothing sent");
        }
    }

    /// A BMS of an unknown protocol: every page says so and where to write, in both languages;
    /// Device also has the model, the versions and the reason, and no clock.
    #[test]
    fn unknown_protocol_shows_the_device_page_only() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for lang in [Lang::En, Lang::Uk] {
            let mut app = App::with(lang, Page::Overview, unknown_hub(), Some(0));
            for page in Page::ALL.into_iter().filter(|p| *p != Page::Devices) {
                app.page = page;
                let all = drawn(&ctx, &mut app);
                assert!(!all.contains("Чекаю") && !all.contains("Waiting"), "{page:?}: {all}");
                assert!(all.contains(ISSUES), "{page:?}: {all}");
            }
            app.page = Page::Device;
            let all = drawn(&ctx, &mut app);
            let [model, hw, fw] = model::versions(INFO);
            assert!([model, hw, fw].iter().all(|v| all.lines().any(|t| t == v)), "{all}");
            assert!(!all.contains("UTC"), "no clock: {all}");
        }
    }

    /// The Device page's model names an older protocol, and the Service page says nothing of a
    /// command map there; the usual BMS is the other way round.
    #[test]
    fn an_older_device_is_named_and_has_no_command_map() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut unlisted = demo_hub();
        unlisted.devices[0].info = Some(unlisted_info().into());
        let hubs = [
            (vector_hub!("jk02_24s-10.07"), Some("  ·  JK02_24S")),
            (vector_hub!("jk04-3.3"), Some("  ·  JK04")),
            (unlisted, None),
        ];
        for (hub, name) in hubs {
            let mut app = App::with(Lang::En, Page::Service, hub, Some(0));
            let all = drawn(&ctx, &mut app);
            assert_eq!(all.contains("not listed by this BMS"), name.is_none(), "{name:?}: {all}");
            app.page = Page::Device;
            let all = drawn(&ctx, &mut app);
            let named = all.lines().find(|t| t.contains("  ·  JK0"));
            assert_eq!(named.map(|t| t.ends_with(name.unwrap_or("?"))), name.map(|_| true));
        }
    }

    /// The reason is also on the hover of a button it turns off.
    #[test]
    fn a_locked_button_says_why_on_hover() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        ctx.all_styles_mut(|s| {
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
        });
        let hub = vector_hub!("jk02_24s-10.07");
        let mut app = App::with(Lang::En, Page::Settings, hub, Some(0));
        let why = settings::closed(&app.hub.devices[0]).unwrap().text(false);
        let hovers = [(Page::Settings, "Edit"), (Page::Service, "Run…")];
        for (page, button) in hovers.into_iter().chain([(Page::Device, "Edit")]) {
            app.page = page;
            drawn_at(&ctx, &mut app, WHOLE, vec![]);
            let all = drawn_at(&ctx, &mut app, WHOLE, vec![]);
            let at = all.iter().find(|(t, _)| t == button).expect("the button").1.center();
            let mut said = 0;
            for _ in 0..3 {
                let all = drawn_at(&ctx, &mut app, WHOLE, vec![egui::Event::PointerMoved(at)]);
                said = all.iter().filter(|(t, _)| *t == why).count();
            }
            assert_eq!(said, 2, "{page:?}: above the page and by the button");
        }
    }

    /// The Device and Service pages draw every edit (each Device field, each command, the
    /// clock's Sync) in each stage, passcodes shown or not, in both languages; and with the
    /// link lost, no telemetry, no frames or no device.
    #[test]
    fn device_and_service_pages_draw_every_stage() {
        use jkpulse::hub::WriteState::{Answered, Lost};
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut app = App::with(Lang::En, Page::Device, demo_hub(), Some(0));
        let name = demo_found().name;
        let (dev, svc) = (Page::Device, Page::Service);
        let mut edits: Vec<(Page, Option<Edit>)> = vec![(dev, None), (svc, None)];
        for (key, text) in [
            ("bt_name", "JK-NEW"),
            ("device_name", "pack 1"),
            ("user_data", ""),
            ("manufacturing_date", "2612"),
            ("bt_passcode", "123456"),
            ("setup_passcode", "x"),
        ] {
            edits.push((dev, Some(demo_edit(key, text))));
            let status = jkpulse::frame::AckStatus::Accepted;
            let ok = Answered { code: 0, status, certain: true };
            for w in [None, Some(ok), Some(Lost { code: 0 })] {
                let mut e = info_written(key, text, None);
                if let (Some(w), Stage::Sent { code, .. }) = (w, e.stage.clone()) {
                    e.on_write(&match w {
                        Answered { status, certain, .. } => Answered { code, status, certain },
                        _ => Lost { code },
                    });
                }
                edits.push((dev, Some(e)));
            }
        }
        for c in jkpulse::fields::COMMANDS {
            edits.push((svc, Some(demo_cmd(c.key, "", &name))));
            edits.push((svc, Some(demo_cmd(c.key, "1797760633", "JK"))));
        }
        edits.push((dev, Some(demo_cmd("clock", "", &name))));
        for (_, w) in cmd_stages() {
            edits.push((svc, Some(cmd_written(w))));
            let mut sync = demo_cmd("clock", "", &name);
            sync.sent(0x6C, None);
            if let Some(Answered { status, certain, .. }) = w {
                sync.on_write(&Answered { code: 0x6C, status, certain });
            }
            edits.push((dev, Some(sync)));
        }
        let mut draw = |app: &mut App| {
            let mut out = ctx.run_ui(input.clone(), |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear(); // no painter takes them
        };
        for lang in [Lang::Uk, Lang::En] {
            for shown in [false, true] {
                for (page, e) in &edits {
                    (app.lang, app.page, app.edit) = (lang, *page, e.clone());
                    app.see();
                    if shown {
                        app.reveal.toggle("bt_passcode");
                        app.reveal.toggle("setup_passcode");
                    }
                    draw(&mut app);
                }
            }
        }
        // Every command unlisted: two marks on every row, the tick on every command.
        app.hub.devices[0].info = Some(unlisted_info().into());
        for lang in [Lang::Uk, Lang::En] {
            for (page, e) in edits.iter().filter(|(pg, _)| *pg == svc) {
                (app.lang, app.page, app.edit) = (lang, *page, e.clone());
                draw(&mut app);
            }
        }
        app = App::with(Lang::En, dev, demo_hub(), Some(0));
        for page in [dev, svc] {
            app.page = page;
            let d = &mut app.hub.devices[0];
            d.state = LinkState::Lost { reason: String::new(), retry_at: Instant::now() };
            draw(&mut app);
            app.hub.devices[0].telemetry = None;
            draw(&mut app);
            app.hub.devices[0].info = None;
            draw(&mut app);
            app.cur = None;
            draw(&mut app);
            app = App::with(Lang::En, page, demo_hub(), Some(0));
        }
    }

    /// The read-back is a frame counted after the answer, whether one poll took in both or not;
    /// a frame from before the answer is not one.
    #[test]
    fn read_back_is_a_frame_after_the_answer() {
        use jkpulse::frame::AckStatus::Accepted;
        use jkpulse::hub::WriteState::{Answered, Lost};
        let key = "balance_trigger_delta";
        let mut back = *SETTINGS;
        poke(&mut back, key, &11u32.to_le_bytes());
        for lost in [false, true] {
            let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
            let mut e = demo_edit(key, "0.011");
            settings::write(&mut app.hub, &mut e);
            app.edit = Some(e);
            let d = &mut app.hub.devices[0];
            assert_eq!(d.write, Some(jkpulse::hub::WriteState::Sent { code: 0x06 }));
            // The answer, and a settings frame that came just before it.
            let answer = Answered { code: 0x06, status: Accepted, certain: true };
            d.write = Some(if lost { Lost { code: 0x06 } } else { answer });
            (d.settings, d.frame_no[0], d.answer_no) = (Some(back.into()), 7, 7);
            app.feed();
            let stage = &app.edit.as_ref().unwrap().stage;
            let waits = if lost { Stage::Unknown } else { Stage::Accepted { code: 0x06 } };
            assert_eq!(stage, &waits, "a frame from before the answer is no read-back");
            // The read-back; a later read of the user's own does not move the mark.
            let d = &mut app.hub.devices[0];
            (d.frame_no[0], d.write, d.answer_no) = (8, Some(answer), 9);
            app.feed();
            let done = Stage::Done { read_back: jkpulse::fields::Value::Num(0.011), matches: true };
            assert_eq!(app.edit.as_ref().unwrap().stage, done);
        }
    }

    /// The field reference names the window's pages as the window does (`help::PAGES`).
    #[test]
    fn reference_names_the_windows_pages() {
        let pages = [Page::Settings, Page::Status, Page::Cells, Page::Device, Page::Service];
        let titles = |l| pages.map(|p| p.title(l));
        assert_eq!(jkpulse::help::PAGES.map(|n| n.0), titles(Lang::En));
        assert_eq!(jkpulse::help::PAGES.map(|n| n.1), titles(Lang::Uk));
    }

    /// M9: closing the window while a write or command waits for its answer is held
    /// (`CancelClose`, a note on the page) until the answer comes, or `CLOSE_HOLD` at most; a
    /// second close closes at once; with nothing sent nothing is held.
    #[test]
    fn close_waits_for_a_sent_answer() {
        use egui::ViewportCommand as Cmd;
        use jkpulse::frame::AckStatus::Accepted;
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let mut close = egui::RawInput::default();
        let events = vec![egui::ViewportEvent::Close];
        let info = egui::ViewportInfo { events, ..Default::default() };
        close.viewports.insert(egui::ViewportId::ROOT, info);
        let none = egui::RawInput::default();
        let mut logic = |app: &mut App, input: &egui::RawInput| {
            let out = ctx.run_logic(input, |ctx| app.logic(ctx, &mut frame));
            out.viewport_commands.get(&egui::ViewportId::ROOT).cloned().unwrap_or_default()
        };
        let sent = || {
            let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
            let mut e = demo_edit("balance_trigger_delta", "0.011");
            settings::write(&mut app.hub, &mut e);
            app.edit = Some(e);
            app
        };
        let mut idle = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
        assert!(!logic(&mut idle, &close).contains(&Cmd::CancelClose), "nothing sent");
        let mut app = sent();
        assert!(logic(&mut app, &close).contains(&Cmd::CancelClose), "held");
        assert!(app.closing.is_some());
        let shown = drawn(&ctx, &mut app);
        assert!(shown.contains("Closing once the BMS answers"), "{shown}");
        // Held since a time to come: drawing may take `CLOSE_HOLD` on a loaded computer.
        app.closing = Some(Instant::now() + Duration::from_secs(3600));
        assert!(!logic(&mut app, &none).contains(&Cmd::Close), "still waiting");
        let status = Accepted;
        let answer = jkpulse::hub::WriteState::Answered { code: 0x06, status, certain: true };
        app.hub.devices[0].write = Some(answer);
        assert!(logic(&mut app, &none).contains(&Cmd::Close), "answered: closed");
        // A second close while held: at once.
        let mut app = sent();
        logic(&mut app, &close);
        assert!(!logic(&mut app, &close).contains(&Cmd::CancelClose), "closed at once");
        // No answer at all (a stuck link): closed anyway, but after the longest wait for one.
        assert!(CLOSE_HOLD > Duration::from_secs(3 + 5 + 3), "Windows: held, sent, answered");
        let mut app = sent();
        logic(&mut app, &close);
        app.closing = Instant::now().checked_sub(CLOSE_HOLD + Duration::from_secs(1));
        assert!(logic(&mut app, &none).contains(&Cmd::Close), "not for ever");
    }
}
