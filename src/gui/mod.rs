//! The window (egui): the top bar, the pages, the devices of the hub. The window never waits on
//! Bluetooth: the hub's threads connect and talk, the window only polls what they brought.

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
mod service;
mod settings;
mod status;
mod theme;

use edit::{Edit, Stage};
use eframe::egui::{
    self, Align, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, UiBuilder, pos2, vec2,
};
use i18n::Lang;
use jkpulse::hub::{Device, Hub, LinkState};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};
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
/// The longest a close waits for the answer to the window's request (`App::closing`).
const CLOSE_HOLD: Duration = Duration::from_secs(10);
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
    /// The save dialog open for a CSV recording of this device, since when: the path chosen
    /// comes here.
    save: Option<(usize, Receiver<Option<PathBuf>>, Instant)>,
    /// A close held since then for the answer to a request sent (M9): the window closes once it
    /// comes, 10 s at most, or at a second close.
    closing: Option<Instant>,
    /// Why the last recording of this device could not start.
    record_error: Option<(usize, io::Error)>,
    /// `JKPULSE_SHOTS`' folder.
    #[cfg(debug_assertions)]
    shots: Option<std::path::PathBuf>,
    /// Scroll the page to its top (`Min`), middle or end (`Max`) once (`JKPULSE_SHOTS`).
    #[cfg(debug_assertions)]
    scroll: Option<Align>,
    /// Draw the window as maximized (`JKPULSE_SHOTS`; nothing is sent to the window).
    #[cfg(debug_assertions)]
    shot_max: bool,
}

/// Opens the window and returns when it is closed.
pub fn run() {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("JK Pulse")
        .with_app_id("jkpulse")
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([900.0, 600.0]);
    if frame::OWN {
        // The top bar is the title bar (`frame`).
        viewport = viewport.with_decorations(false);
    }
    let opts = eframe::NativeOptions { viewport, ..Default::default() };
    let r = eframe::run_native(
        "JK Pulse",
        opts,
        Box::new(|cc| {
            theme::setup_fonts(&cc.egui_ctx);
            theme::setup_style(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    );
    if let Err(e) = r {
        eprintln!("cannot open the window: {e}\nThe command line works without it: jkpulse --help");
        std::process::exit(1);
    }
}

impl App {
    fn new() -> App {
        #[cfg(debug_assertions)]
        if let Some(dir) = std::env::var_os("JKPULSE_SHOTS") {
            let (lang, page, hub) = (Lang::Uk, Page::Overview, demo_hub());
            let mut app = App::with(lang, page, hub, Some(0));
            app.shots = Some(dir.into());
            return app;
        }
        // Opens a link only when a device is connected; nothing scans or connects by itself.
        App::with(Lang::from_env(), Page::Devices, Hub::new(Arc::new(jkpulse::bt::open)), None)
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
            save: None,
            closing: None,
            record_error: None,
            #[cfg(debug_assertions)]
            shots: None,
            #[cfg(debug_assertions)]
            scroll: None,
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

    /// The tabs, the current device and the language; on Linux also the title bar (`frame`):
    /// the bar's own sense is below its widgets, so they keep their clicks.
    fn top_bar(&mut self, ui: &mut egui::Ui, p: Pal, maximized: bool) {
        let l = self.lang;
        let margin = Margin { left: 24, right: 24, top: 12, bottom: 12 };
        let sense = if frame::OWN { Sense::click_and_drag() } else { Sense::hover() };
        let row = |ui: &mut egui::Ui| {
            // The row's height first, so the right side centres on the tabs.
            ui.set_min_height(34.0);
            // Right to left first, so a narrow window wraps the tabs instead of overlapping.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if frame::OWN {
                    frame::buttons(ui, p, l, maximized);
                    ui.add_space(14.0);
                }
                let lang = TabSize { text: 13.0, pad: theme::TAB_PAD };
                for (x, name) in [(Lang::En, "Eng"), (Lang::Uk, "Укр")] {
                    if bar_tab(ui, p, name, self.lang == x, lang, 22.0) {
                        self.lang = x;
                    }
                }
                let fit = match self.cur.and_then(|i| Some((i, self.hub.devices.get(i)?))) {
                    Some((i, d)) => {
                        ui.add_space(10.0);
                        link(ui, p, l, d, &devices::names(l, &self.hub)[i])
                    }
                    None => tab_fit(ui, l, ui.available_width() - CHIP_GAP),
                };
                ui.add_space(CHIP_GAP);
                let left = Layout::left_to_right(Align::Center).with_main_wrap(true);
                ui.with_layout(left, |ui| {
                    if let Some(pg) = tab_row(ui, p, l, self.page, fit) {
                        self.page = pg;
                    }
                });
            });
        };
        let bar = ui.scope_builder(UiBuilder::new().sense(sense), |ui| {
            Frame::new().inner_margin(margin).show(ui, |ui| ui.horizontal(row));
        });
        if frame::OWN {
            frame::title_bar(&bar.response, maximized);
        }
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
                if self.cur.is_none() {
                    self.switch(i);
                }
            }
            Some(Act::Disconnect(i)) => self.hub.disconnect(i),
            Some(Act::Reconnect(i)) => {
                // As Connect: a search takes radio time from the link being opened.
                self.search.stop();
                self.hub.reconnect(i);
            }
            Some(Act::Show(i)) => {
                if self.switch(i) {
                    self.page = Page::Overview;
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
    /// (`CancelClose`) until the answer comes (or none: a few seconds), 10 s at most, then the
    /// window closes; a second close during the hold closes at once. In `logic`: the own frame's
    /// Close and a hidden window's close come there too.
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
            let act = devices::show(ui, p, l, &self.hub, &self.search, self.cur, wait);
            return self.on_devices(ui.ctx(), act.filter(|_| !self.shooting()));
        }
        let Some((i, d)) = self.cur.and_then(|i| Some((i, self.hub.devices.get(i)?))) else {
            let none = l.t(
                "No device: connect one on the Devices page.",
                "Немає пристрою: підключіть його на сторінці «Пристрої».",
            );
            return note(ui, p, none, 14.5);
        };
        if let (Some(at), true) = (d.telemetry_at, d.state != LinkState::Ready) {
            stale(ui, p, l, &d.state, at.elapsed());
        }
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
            _ => note(ui, p, l.t("Waiting for the first readings…", "Чекаю на перші дані…"), 14.5),
        }
    }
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

/// Above the readout pages while the link is not up: how old the numbers below are, in the
/// warning colour. Repaints each second, so the age counts on.
fn stale(ui: &mut egui::Ui, p: Pal, l: Lang, state: &LinkState, age: Duration) {
    let age = match age.as_secs() {
        s if s < 60 => format!("{s} {}", l.unit("s")),
        _ => l.dur(age),
    };
    let why = match state {
        LinkState::Off => l.t("disconnected", "пристрій відключено"),
        _ => l.t("link lost", "зв'язок втрачено"),
    };
    let text = format!("⚠ {} {age} {}, {why}", l.t("Data from", "Дані"), l.t("ago", "тому"));
    let fill = Frame::new().fill(p.warn_bg).corner_radius(theme::R_BUTTON);
    let fill = fill.inner_margin(Margin::symmetric(10, 6));
    fill.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).size(13.5).color(p.warn));
    });
    ui.add_space(theme::GAP);
    ui.ctx().request_repaint_after(Duration::from_secs(1));
}

/// The top bar's tab row: the brand, then the pages. Its sizes and gaps are shared by the drawing
/// (`top_bar`) and the measure (`tabs_need`).
const BRAND_SIZE: f32 = 17.0;
/// The page tabs' sizes, the largest first (`tab_fit`): when the row is short of room (a wider
/// font, as DejaVu or Noto on Ubuntu; a narrow window) the padding steps down to 4 (at 3 the
/// selected tab's bold text all but touches its border), then the text by half a point to 12.5
/// (2 pt below 14.5) before the row wraps.
const FITS: [TabSize; 8] = [
    TabSize { text: 14.5, pad: 7.0 },
    TabSize { text: 14.5, pad: 6.0 },
    TabSize { text: 14.5, pad: 5.0 },
    TabSize { text: 14.5, pad: 4.0 },
    TabSize { text: 14.0, pad: 4.0 },
    TabSize { text: 13.5, pad: 4.0 },
    TabSize { text: 13.0, pad: 4.0 },
    TabSize { text: 12.5, pad: 4.0 },
];
/// The row's item spacing, and the gap after the brand: 4 (it was 6). Every tab is as wide as
/// its bold text now (`theme::tab_width`): the 2 pt less a gap pays for that, so the row is as
/// wide as it was and the Ukrainian one keeps its one row at 1152 pt
/// (`tabs_keep_one_row_at_1152`).
const TAB_GAP: f32 = 4.0;
const BRAND_GAP: f32 = 14.0;
/// Between the device chip and the tab row.
const CHIP_GAP: f32 = 12.0;
/// The link's dot.
const DOT: f32 = 10.0;
/// The device name's least width: below it the tabs wrap (as in a narrow window).
const NAME_MIN: f32 = 68.0;

/// A tab of the bar: the page tabs and the language switch.
fn bar_tab(ui: &mut egui::Ui, p: Pal, text: &str, selected: bool, s: TabSize, h: f32) -> bool {
    theme::tab_sensed(ui, p, text, selected, s, h, frame::tab_sense()).clicked()
}

/// The brand and the pages, left to right, wrapping when the room is short (`tabs_need` is its
/// width on one line): the page clicked. Tight spacing and a slot of the brand's own width: the
/// Ukrainian tabs (the widest) fit one row at 1152 pt, this screen's clamp of the 1280 pt window
/// (the shots' width); a fixed slot for "JK Pulse" and the old spacing did not. The tabs are
/// `fit` in size (`tab_fit`).
fn tab_row(ui: &mut egui::Ui, p: Pal, l: Lang, page: Page, fit: TabSize) -> Option<Page> {
    ui.spacing_mut().item_spacing.x = TAB_GAP;
    let name = RichText::new("JK Pulse").size(BRAND_SIZE).family(bold()).color(p.text);
    // The title is the bar's: a drag on it moves the window, not selects it.
    let title = egui::Label::new(name).selectable(!frame::OWN);
    ui.add_sized(vec2(brand_width(ui), 34.0), title);
    ui.add_space(BRAND_GAP);
    let mut clicked = None;
    for pg in Page::ALL {
        if bar_tab(ui, p, pg.title(l), page == pg, fit, 34.0) {
            clicked = Some(pg);
        }
    }
    clicked
}

/// The brand's slot: its text's width, whole points.
fn brand_width(ui: &egui::Ui) -> f32 {
    theme::text_width(ui, "JK Pulse", BRAND_SIZE, bold()).ceil()
}

/// The tab row's width on one line, as `tab_row` draws it with tabs `fit` in size, with a point
/// over for rounding. A tab is as wide whichever page is selected (`theme::tab_width`).
fn tabs_need(ui: &egui::Ui, l: Lang, fit: TabSize) -> f32 {
    let tab = |pg: Page| theme::tab_width(ui, pg.title(l), fit);
    let tabs: f32 = Page::ALL.into_iter().map(tab).sum();
    let gaps = TAB_GAP * Page::ALL.len() as f32; // after the brand and between the pages
    brand_width(ui) + BRAND_GAP + tabs + gaps + 1.0
}

/// The largest of `FITS` whose tab row fits in `room`; the smallest when none does (the row
/// wraps then).
fn tab_fit(ui: &egui::Ui, l: Lang, room: f32) -> TabSize {
    let fits = FITS.into_iter().find(|&f| tabs_need(ui, l, f) <= room);
    fits.unwrap_or(FITS[FITS.len() - 1])
}

/// The device name's width: all the bar has free, but `NAME_MIN` at least.
fn name_cap(free: f32) -> f32 {
    free.max(NAME_MIN)
}

/// The device's name, at most `cap` wide; a longer one ends in "…" and the hover shows it whole.
fn name_chip(ui: &mut egui::Ui, p: Pal, name: &str, cap: f32) -> egui::Response {
    let text = RichText::new(name).size(14.0).family(bold()).color(p.text);
    ui.scope(|ui| {
        ui.set_max_width(cap);
        ui.add(egui::Label::new(text).truncate())
    })
    .inner
}

/// A signal strength as the pages write it: "−85 dBm".
fn rssi(l: Lang, r: i16) -> String {
    format!("{r} {}", l.t("dBm", "дБм")).replace('-', "\u{2212}")
}

/// A link's state in words, and its colour.
fn link_words(p: Pal, l: Lang, s: &LinkState) -> (egui::Color32, &'static str) {
    match s {
        LinkState::Ready => (p.green, l.t("Connected", "Підключено")),
        LinkState::Connecting | LinkState::Handshake => (p.warn, l.t("Connecting", "Підключення")),
        LinkState::Lost { .. } => {
            (p.muted, l.t("Link lost, reconnecting", "Зв'язок втрачено, перепідключення"))
        }
        LinkState::Off => (p.muted, l.t("Disconnected", "Відключено")),
    }
}

/// A device's RSSI at the search, greyed: it is not updated while connected (M7), and the hover
/// says so.
fn signal(ui: &mut egui::Ui, p: Pal, l: Lang, r: i16) {
    let grey = p.muted.lerp_to_gamma(p.border, 0.45);
    let t = RichText::new(rssi(l, r)).size(13.0).color(grey);
    let at = l.t(
        "Signal at the search (not updated while connected)",
        "Сигнал під час пошуку (поки підключено, не оновлюється)",
    );
    ui.add(egui::Label::new(t).selectable(false)).on_hover_text(at);
}

/// The current device in the top bar, added right to left: RSSI (the search's), `name` (with a
/// tail when another device has its name: `devices::names`), the link's dot (its state in words
/// on hover); the tab row's size. The tabs are sized to fit beside the dot, the gap and the
/// name's least (`tab_fit`); the name gets what is left of the row then, so the tabs keep their
/// one row whatever the name.
fn link(ui: &mut egui::Ui, p: Pal, l: Lang, d: &Device, name: &str) -> TabSize {
    if let Some(r) = d.found.rssi {
        signal(ui, p, l, r);
    }
    let spacing = ui.spacing().item_spacing.x;
    let room = ui.available_width() - (spacing + DOT + spacing + CHIP_GAP);
    let fit = tab_fit(ui, l, room - NAME_MIN);
    name_chip(ui, p, name, name_cap(room - tabs_need(ui, l, fit)));
    let (dot, words) = link_words(p, l, &d.state);
    let (r, resp) = ui.allocate_exact_size(vec2(DOT, DOT), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, dot);
    resp.on_hover_text(words);
    fit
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
        self.hold_close(ctx);
        let waits = self.search.running() || self.save.is_some() || self.closing.is_some();
        if waits || self.hub.devices.iter().any(|d| d.state != LinkState::Off) {
            ctx.request_repaint_after(REPAINT);
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, window: &mut eframe::Frame) {
        let window = &*window;
        let ctx = root.ctx().clone();
        #[cfg(debug_assertions)]
        self.shots(&ctx);
        let p = theme::pal(&ctx);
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
                settings::opened(&mut self.hub, i, Instant::now());
            }
        }
        let maximized = self.maximized(&ctx);
        Frame::new().fill(p.bg).show(root, |ui| {
            ui.set_min_size(ui.available_size());
            self.top_bar(ui, p, maximized);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.border));
            // Clear of the right and bottom resize bands (`frame`), which would take a press
            // meant for the page: the scroll bar in from the edge, the page's view ends above
            // the bottom one. The page's own margins are unchanged.
            let inset = frame::inset(maximized);
            ui.spacing_mut().scroll.bar_outer_margin = inset;
            // Each page keeps its own scroll position.
            let area = egui::ScrollArea::vertical().id_salt(self.page);
            area.max_height(r.height() - inset).show(ui, |ui| {
                // The page's bounds from the visible area: 48 px from the sides, 1180 at most.
                let clip = ui.clip_rect();
                let left = clip.left() + theme::SIDE;
                let right = (clip.right() - theme::SIDE).min(left + theme::MAX_W);
                let top = ui.cursor().top() + 22.0;
                let rect = Rect::from_min_max(pos2(left, top), pos2(right, f32::INFINITY));
                let b = UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min));
                let r = ui.scope_builder(b, |ui| self.page(ui, p, window)).response.rect;
                let bottom = r.bottom() + 22.0;
                let used = Rect::from_min_max(pos2(clip.left(), top), pos2(clip.right(), bottom));
                ui.allocate_rect(used, Sense::hover());
                #[cfg(debug_assertions)]
                if let Some(a) = self.scroll.take() {
                    // From the top margin: `Min` is the unscrolled page.
                    let all = used.with_min_y(top - 22.0);
                    let now = egui::style::ScrollAnimation::none();
                    ui.scroll_to_rect_animation(all, Some(a), now);
                }
            });
        });
        if frame::OWN {
            // Last: the resize bands over the page and its scroll bar.
            frame::edges(root, p, maximized);
        }
    }
}

/// The V19.30 test vectors (dummy name and passcodes).
#[cfg(debug_assertions)]
const INFO: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-info.bin");
#[cfg(debug_assertions)]
const SETTINGS: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-settings.bin");
#[cfg(debug_assertions)]
const TELEMETRY: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-telemetry.bin");

/// The demo device as the scan saw it: the test vectors' dummy name.
#[cfg(debug_assertions)]
fn demo_found() -> jkpulse::bt::Found {
    use jkpulse::fields::{Value, field};
    let name = match field("bt_name").map(|f| f.read(INFO)) {
        Some(Value::Text(t)) => t,
        _ => "JK-TEST".into(),
    };
    jkpulse::bt::Found { name, id: "demo".into(), rssi: Some(-85), random: false }
}

/// One Ready device whose frames are the test vectors, no thread: what `JKPULSE_SHOTS` shows.
#[cfg(debug_assertions)]
fn demo_hub() -> Hub {
    Hub::demo(demo_found(), (*SETTINGS).into(), (*TELEMETRY).into(), (*INFO).into())
}

/// A Ready device of the raw frames `tests/vectors/<name>-….bin` (dummies for every identifier),
/// told, translated and locked as a real one: an older BMS, or an older firmware.
#[cfg(debug_assertions)]
macro_rules! vector_hub {
    ($name:literal) => {{
        macro_rules! raw {
            ($kind:literal) => {{
                const F: &[u8; 300] =
                    include_bytes!(concat!("../../tests/vectors/", $name, "-", $kind, ".bin"));
                (*F).into()
            }};
        }
        Hub::demo(demo_found(), raw!("settings"), raw!("telemetry"), raw!("info"))
    }};
}

/// A Ready device whose protocol is not known: the vectors with a protocol number (byte 298) no
/// BMS seen has.
#[cfg(debug_assertions)]
fn unknown_hub() -> Hub {
    let mut info = *INFO;
    info[298] = 3;
    info[299] = jkpulse::frame::sum8(&info[..299]);
    Hub::demo(demo_found(), (*SETTINGS).into(), (*TELEMETRY).into(), info.into())
}

/// The demo hub with its balancer switched off (`balancer_enable` 0) and at rest.
#[cfg(debug_assertions)]
fn balancer_off_hub() -> Hub {
    let mut s = *SETTINGS;
    poke(&mut s, "balancer_enable", &0u32.to_le_bytes());
    Hub::demo(demo_found(), s.into(), (*TELEMETRY).into(), (*INFO).into())
}

/// A Ready JK04 balancer at work: the 8.0 vectors, 11 mV apart, the highest cell discharged at
/// 2.6 A. That capture has no info frame: the 3.3 one with the model and firmware of the 8.0.
#[cfg(debug_assertions)]
fn balancer_hub() -> Hub {
    balancer_doing(2, true)
}

/// `balancer_hub` with the balancer's state byte `state`, as a JK04 numbers it (1 charges a
/// cell, 2 discharges one), and its switch `on` or off.
#[cfg(debug_assertions)]
fn balancer_doing(state: u8, on: bool) -> Hub {
    const S: &[u8; 300] = include_bytes!("../../tests/vectors/jk04-8.0-settings.bin");
    const T: &[u8; 300] = include_bytes!("../../tests/vectors/jk04-8.0-telemetry.bin");
    let (mut s, mut t) = (*S, *T);
    let mut info = *include_bytes!("../../tests/vectors/jk04-3.3-info.bin");
    (s[114], t[220]) = (on as u8, state);
    if state == 0 {
        t[222..226].fill(0); // at rest: no current
    }
    poke(&mut info, "model", b"JK-B5A24S");
    poke(&mut info, "firmware_version", b"8.0.3M\0\0");
    for f in [&mut s, &mut t, &mut info] {
        f[299] = jkpulse::frame::sum8(&f[..299]);
    }
    Hub::demo(demo_found(), s.into(), t.into(), info.into())
}

/// Another BMS a search finds (a dummy name and id).
#[cfg(debug_assertions)]
fn other_found() -> jkpulse::bt::Found {
    let (name, id) = ("JK-TEST-2".into(), "demo-2".into());
    jkpulse::bt::Found { name, id, rssi: Some(-72), random: false }
}

/// The demo hub with a second Ready device (`other_found`, the same frames) in slot 1.
#[cfg(debug_assertions)]
fn demo_hub2() -> Hub {
    let mut hub = demo_hub();
    let (s, t, i) = ((*SETTINGS).into(), (*TELEMETRY).into(), (*INFO).into());
    hub.devices.append(&mut Hub::demo(other_found(), s, t, i).devices);
    hub
}

/// Ten minutes of history up to `now`, a sample a second: five minutes charging at about 12 A,
/// then discharging at about 20 A, the voltage and SOC following; the link lost for 30 s.
#[cfg(debug_assertions)]
fn demo_history(now: Instant) -> std::collections::VecDeque<jkpulse::hub::Sample> {
    let sample = |k: u64| {
        let t = now.checked_sub(Duration::from_secs(600 - k))?;
        let (x, w) = (k as f32, (k as f32 / 23.0).sin());
        let (i, v) = match k < 300 {
            true => (12.5 + 1.2 * (x / 9.0).sin(), 53.20 + 0.0006 * x + 0.01 * w),
            false => (-20.0 + 1.5 * (x / 7.0).sin(), 53.38 - 0.0012 * (x - 300.0) + 0.01 * w),
        };
        let soc = match k < 300 {
            true => 96.0 + (x / 300.0).floor(),
            false => 97.0 - ((x - 300.0) / 200.0).floor(),
        };
        let spread = 0.004 + 0.002 * w + if k < 300 { 0.0 } else { 0.002 };
        let (t1, t2, mos) = (20.0 + x / 400.0, 19.6 + x / 600.0 + 0.1 * w, 21.0 + x / 200.0);
        Some(jkpulse::hub::Sample { t, v: [v, i, v * i, soc, spread, mos, t1, t2] })
    };
    (0..600).filter(|k| !(200..230).contains(k)).filter_map(sample).collect()
}

/// `demo_history` as a balancer has it (`Device::keep`): the pack voltage and the difference of
/// the cells, which ends near the vector's 11 mV; NaN for what a JK04 does not send.
#[cfg(debug_assertions)]
fn balancer_history(now: Instant) -> std::collections::VecDeque<jkpulse::hub::Sample> {
    let mut h = demo_history(now);
    for s in &mut h {
        for (v, k) in s.v.iter_mut().zip(jkpulse::hub::HISTORY_KEYS) {
            match k {
                "pack_voltage" => {}
                "cell_delta" => *v += 0.0035,
                _ => *v = f32::NAN,
            }
        }
    }
    h
}

/// A search's state as a shot shows it.
#[cfg(debug_assertions)]
#[derive(Clone, Copy, PartialEq)]
enum Scan {
    Idle,
    /// 4 s in, one BMS heard so far.
    Running,
    /// Three BMSes, the demo device first.
    Found,
    /// Nothing found.
    Nothing,
    /// No adapter.
    Failed,
}

#[cfg(debug_assertions)]
impl Scan {
    fn search(self) -> devices::Search {
        use devices::Search;
        let third = jkpulse::bt::Found {
            name: "JK-TEST-3".into(),
            id: "demo-3".into(),
            rssi: Some(-91),
            random: false,
        };
        let near = vec![demo_found(), other_found(), third];
        let now = Instant::now();
        match self {
            Scan::Idle => Search::Idle,
            Scan::Running => Search::Running {
                rx: std::sync::mpsc::channel().1,
                stop: Arc::default(),
                since: now.checked_sub(Duration::from_secs(4)).unwrap_or(now),
                heard: near[..1].to_vec(),
            },
            Scan::Found => Search::Done(Ok(near)),
            Scan::Nothing => Search::Done(Ok(vec![])),
            Scan::Failed => Search::Done(Err(io::Error::other("no Bluetooth adapter"))),
        }
    }
}

/// `key`'s bytes of a frame replaced by `le`.
#[cfg(debug_assertions)]
fn poke(f: &mut [u8; 300], key: &str, le: &[u8]) {
    let k = jkpulse::fields::field(key).unwrap_or_else(|| panic!("no field {key}"));
    let b = jkpulse::fields::byte(k.block, k.addr);
    f[b..b + le.len()].copy_from_slice(le);
}

/// The telemetry vector charging, with no fault (the README's pictures, `tools/readme`): 12.5 A
/// in absorption, the highest cell (#8) balanced at 420 mA; no alarm, every sensor present.
#[cfg(debug_assertions)]
fn showcase_telemetry() -> [u8; 300] {
    let mut t = *TELEMETRY;
    poke(&mut t, "pack_current", &12_500i32.to_le_bytes());
    poke(&mut t, "pack_power", &665_363u32.to_le_bytes());
    poke(&mut t, "charge_stage", &[1]);
    poke(&mut t, "balance_state", &[1]);
    poke(&mut t, "balance_current", &420i16.to_le_bytes());
    t
}

/// The telemetry vector with the states it does not show (its type byte kept): the showcase's
/// charge and balancing, and cell 3's lead alarm at 180 mΩ, alarm bits 0 (a fault: the balance
/// wire) and 4 (a state: fully charged, its countdown at 30 s), three bits of user alarm word 2
/// (a bitmask row that wraps), the discharge MOSFET closed and sensor T3 absent.
#[cfg(debug_assertions)]
fn busy_telemetry() -> [u8; 300] {
    let mut t = showcase_telemetry();
    poke(&mut t, "user_alarms_2", &(1u16 << 3 | 1 << 8 | 1 << 12).to_le_bytes());
    poke(&mut t, "discharge_mos_on", &[0]);
    poke(&mut t, "temperature_3", &(-2000i16).to_le_bytes());
    poke(&mut t, "lead_resistance_alarms", &(1u32 << 2).to_le_bytes());
    poke(&mut t, "lead_resistance_03", &180u16.to_le_bytes());
    poke(&mut t, "alarms", &(1u32 | 1 << 4).to_le_bytes());
    poke(&mut t, "ovp_release", &30u16.to_le_bytes());
    t
}

/// The telemetry vector discharging at 20 A with the pre-discharge on (the shots show it as
/// data 42 s old, the link lost).
#[cfg(debug_assertions)]
fn drain_telemetry() -> [u8; 300] {
    let mut t = *TELEMETRY;
    poke(&mut t, "pack_current", &(-20_000i32).to_le_bytes());
    poke(&mut t, "pack_power", &1_064_580u32.to_le_bytes());
    poke(&mut t, "precharge_on", &[1]);
    t
}

/// The info vector with an empty command map (0x1490–0x14AF): no code listed.
#[cfg(debug_assertions)]
fn unlisted_info() -> [u8; 300] {
    let mut i = *INFO;
    let at = jkpulse::fields::byte(jkpulse::fields::Block::Info, 0x1490);
    i[at..at + 32].fill(0);
    i
}

/// What a shot's device sends.
#[cfg(debug_assertions)]
#[derive(Clone, Copy, PartialEq)]
enum Data {
    /// The telemetry vector.
    Vector,
    /// `busy_telemetry`.
    Busy,
    /// `showcase_telemetry`.
    Showcase,
    /// `drain_telemetry`, the link lost 42 s after it.
    Stale,
    /// The telemetry vector with the emergency start running, 754 s left.
    Emergency,
    /// An older BMS (`old24-…`): every frame of the JK02_24S 10.07 vectors.
    Older,
    /// A BMS of an unknown protocol (`unknown-…`, `unknown_hub`).
    Unknown,
    /// A JK04 balancer (`jk04-…`, `balancer_hub`).
    Balancer,
    /// A BMS with its balancer switched off (`off-…`, `balancer_off_hub`).
    Off,
    /// A JK04 balancer switched off (`jk04-off-…`).
    BalancerOff,
}

/// One screenshot of `JKPULSE_SHOTS`.
#[cfg(debug_assertions)]
struct Shot {
    name: String,
    page: Page,
    theme: egui::Theme,
    lang: Lang,
    /// False: no device chosen.
    device: bool,
    data: Data,
    /// Where the page is scrolled to: its top, middle or end (the Status page's alarms).
    at: Align,
    /// 900 × 600, the minimum size: these come last, the window stays small.
    small: bool,
    /// The Settings page's edit (its group shown).
    edit: Option<Edit>,
    /// The Settings group shown, when no edit says.
    group: Option<&'static str>,
    /// Drawn as maximized (the restore button, no border).
    max: bool,
    /// The device chip's widest case: a 16-character dummy name at -100 dBm.
    long_name: bool,
    /// 1600 × 900 (a screen may clamp it): the name has room to spare.
    wide: bool,
    /// The info frame's command map empty: every command "not listed by this BMS".
    unlisted: bool,
    /// The devices in the hub: none, the demo device, or it and `other_found` (Ready).
    devices: usize,
    /// The Devices page's search.
    scan: Scan,
    /// The demo device records a CSV (into the shots' folder).
    rec: bool,
    /// The help popup of this key open (`help-…`).
    help: Option<&'static str>,
    /// The second device has the first one's name (`twins-…`).
    twins: bool,
    /// A close held for an answer (`closing-…`).
    closing: bool,
    /// A save dialog that never appeared (`no-dialog-…`).
    no_dialog: bool,
    /// The demo device's last failed connect (`connect-…`): a lasting one leaves it off, a
    /// passing one lost, trying again in 9 s.
    connect_error: Option<jkpulse::hub::ConnectError>,
}

/// An edit of `key` on the demo device, `text` typed.
#[cfg(debug_assertions)]
fn demo_edit(key: &str, text: &str) -> Edit {
    let f = jkpulse::fields::field(key).unwrap_or_else(|| panic!("no field {key}"));
    let frame = if f.block == jkpulse::fields::Block::Info { INFO } else { SETTINGS };
    let mut e = Edit::new(0, f, &f.read(frame));
    e.text = text.into();
    e
}

/// The command `key` on the demo device, `text` as its value, `typed` as the name, its
/// warnings ticked.
#[cfg(debug_assertions)]
fn demo_cmd(key: &str, text: &str, typed: &str) -> Edit {
    let c = jkpulse::fields::command(key).unwrap_or_else(|| panic!("no command {key}"));
    let mut e = Edit::new_command(0, c);
    (e.text, e.typed_name) = (text.into(), typed.into());
    let shown = e.check(&(*SETTINGS).into(), &(*INFO).into(), typed, None).warnings;
    e.understand(true, &shown);
    e
}

/// The emergency start sent (its name typed), then answered `w`, through `Edit`'s own steps.
#[cfg(debug_assertions)]
fn cmd_written(w: Option<jkpulse::hub::WriteState>) -> Edit {
    let mut e = demo_cmd("emergency_on", "", &demo_found().name);
    e.sent(0x6B, None);
    if let Some(w) = w {
        e.on_write(&w);
    }
    e
}

/// The answers a command can get, as the shots show them.
#[cfg(debug_assertions)]
fn cmd_stages() -> Vec<(&'static str, Option<jkpulse::hub::WriteState>)> {
    use jkpulse::frame::AckStatus::{Accepted, Unsupported};
    use jkpulse::hub::WriteState::{Answered, Lost, NoAnswer};
    let code = 0x6B;
    vec![
        ("sent", None),
        ("accepted", Some(Answered { code, status: Accepted, certain: true })),
        ("refused", Some(Answered { code, status: Unsupported, certain: true })),
        ("unsure", Some(Answered { code, status: Accepted, certain: false })),
        ("noanswer", Some(NoAnswer { code })),
        ("unknown", Some(Lost { code })),
    ]
}

/// A Device page field `key` written as `text`, answered `w` (no read-back yet).
#[cfg(debug_assertions)]
fn info_written(key: &str, text: &str, w: Option<jkpulse::hub::WriteState>) -> Edit {
    let mut e = demo_edit(key, text);
    let f = e.field().expect("a field");
    e.sent(f.write.as_ref().map_or(0, |w| w.code), Some(f.read(INFO)));
    if let Some(w) = w {
        e.on_write(&w);
    }
    e
}

/// The balance delta written as 0.011 V (it was 0.010 V), answered `w` and read back as `back`
/// mV, through `Edit`'s own steps.
#[cfg(debug_assertions)]
fn written(w: Option<jkpulse::hub::WriteState>, back: Option<u32>) -> Edit {
    let key = "balance_trigger_delta";
    let mut e = demo_edit(key, "0.011");
    let code = e.field().and_then(|f| f.write.as_ref()).map_or(0, |w| w.code);
    e.sent(code, Some(jkpulse::fields::Value::Num(0.010)));
    if let Some(w) = w {
        e.on_write(&w);
    }
    if let Some(mv) = back {
        let mut s = *SETTINGS;
        poke(&mut s, key, &mv.to_le_bytes());
        e.on_frame(&s);
    }
    e
}

/// The stages a write goes through, as the shots show them: name, the answer, the read-back.
#[cfg(debug_assertions)]
fn stages() -> Vec<(&'static str, Option<jkpulse::hub::WriteState>, Option<u32>)> {
    use jkpulse::frame::AckStatus::{Accepted, OutOfRange};
    use jkpulse::hub::WriteState::{Answered, Lost, NoAnswer};
    let code = 0x06;
    let ok = Some(Answered { code, status: Accepted, certain: true });
    vec![
        ("sent", None, None),
        ("accepted", ok, None),
        ("done", ok, Some(11)),
        ("differs", ok, Some(10)),
        ("refused", Some(Answered { code, status: OutOfRange, certain: true }), None),
        ("unsure", Some(Answered { code, status: OutOfRange, certain: false }), None),
        ("unsure-done", Some(Answered { code, status: OutOfRange, certain: false }), Some(11)),
        ("noanswer", Some(NoAnswer { code }), None),
        ("unknown", Some(Lost { code }), None),
    ]
}

/// Every page in light and dark and both languages (`<page>-<theme>-<lang>`); the bar with no
/// device (`empty-…`); the busy telemetry on the three readout pages (`busy-…`); the stale
/// discharging one (`stale-…`); the Settings page with the mock-up's RCV edit (`edit-…`), a
/// Service field's (`named-…`) and each stage of a write (`stage-<stage>-…`); the Device page
/// with a passcode's edit (`pass-…`, never shown), the Bluetooth name's (`btname-…`, also its
/// link lost: `btname-unknown-…`), the date's (`made-…`) and the clock's Sync (`sync-…`); the
/// Service page with the name typed wrong or right (`svc-wrong-…`, `svc-right-…`), the tick not
/// given (`svc-unticked-…`), a value it cannot take (`svc-value-…`) and each answer of a
/// command (`svc-<stage>-…`); every Settings group (`group-…`), a switch's and lists' edits
/// (`switch-…`, `list-…`) and the Status page's middle (`words-…`), the values in words; the
/// window drawn as maximized (`max-…`); the README's pictures, with the showcase telemetry
/// (`show-…`); most pages at the minimum size (`min-…`, the Status page also at its middle and
/// end, the top bar also dark, the Device and Service pages also with an edit, the Settings
/// page's Data group and a protocol's list); a help popup open on the Settings, Status and
/// Service pages (`help-…`), a protocol's and the emergency duration's (`help-protocol-…`,
/// `help-duration-…`); an older BMS on every page that shows it (`old24-…`), one of an unknown
/// protocol (`unknown-…`), a balancer (`jk04-…`), and a balancer switched off (`off-…`,
/// `jk04-off-…`), at both sizes.
#[cfg(debug_assertions)]
fn shot_list() -> Vec<Shot> {
    use egui::Theme::{Dark, Light};
    use Data::{Busy, Stale, Vector};
    let shot = |prefix: &str, page: Page, theme, lang, data, at, small| {
        let t = if theme == Light { "light" } else { "dark" };
        let l = if lang == Lang::Uk { "uk" } else { "en" };
        let pg = page.title(Lang::En).to_lowercase();
        let name = format!("{prefix}{pg}-{t}-{l}");
        let (device, edit, max, long_name, wide) = (true, None, false, false, false);
        Shot {
            name,
            page,
            theme,
            lang,
            device,
            data,
            at,
            small,
            edit,
            group: None,
            max,
            long_name,
            wide,
            unlisted: false,
            devices: 1,
            scan: Scan::Idle,
            rec: false,
            help: None,
            twins: false,
            closing: false,
            no_dialog: false,
            connect_error: None,
        }
    };
    let mut v = Vec::new();
    for theme in [Light, Dark] {
        for lang in [Lang::Uk, Lang::En] {
            for page in Page::ALL {
                v.push(shot("", page, theme, lang, Vector, Align::Min, false));
            }
        }
    }
    let empty = shot("empty-", Page::Overview, Light, Lang::Uk, Vector, Align::Min, false);
    v.push(Shot { device: false, ..empty });
    let readouts = [Page::Overview, Page::Cells, Page::Status];
    // The widest chip, in the widest bar (Ukrainian): the tabs must stay on one row.
    let long = shot("long-name-", Page::Overview, Light, Lang::Uk, Busy, Align::Min, false);
    v.push(Shot { long_name: true, ..long });
    for theme in [Light, Dark] {
        for lang in [Lang::Uk, Lang::En] {
            for page in readouts {
                v.push(shot("busy-", page, theme, lang, Busy, Align::Min, false));
            }
        }
    }
    for (theme, lang) in [(Light, Lang::Uk), (Dark, Lang::En)] {
        for page in readouts {
            v.push(shot("stale-", page, theme, lang, Stale, Align::Min, false));
        }
    }
    let settings = |prefix: &str, theme, lang, e| {
        let s = shot(prefix, Page::Settings, theme, lang, Vector, Align::Min, false);
        Shot { edit: Some(e), ..s }
    };
    for (theme, lang) in [(Light, Lang::Uk), (Light, Lang::En), (Dark, Lang::Uk)] {
        v.push(settings("edit-", theme, lang, demo_edit("cell_rcv", "3.620")));
    }
    let mut ticked = demo_edit("cell_rcv", "3.620");
    let shown = ticked.check(&(*SETTINGS).into(), &(*INFO).into(), "", None).warnings;
    ticked.understand(true, &shown);
    v.push(settings("ticked-", Dark, Lang::En, ticked));
    for lang in [Lang::Uk, Lang::En] {
        let named = settings("named-", Light, lang, demo_edit("emergency_duration", "10"));
        v.push(Shot { at: Align::Max, ..named }); // the group's last row
        v.push(settings("bad-", Light, lang, demo_edit("balance_trigger_delta", "0.0115")));
        for (name, w, back) in stages() {
            v.push(settings(&format!("stage-{name}-"), Light, lang, written(w, back)));
        }
    }
    // Every Settings group, its values in words (`group-<group>-…`); a switch's edit (On / Off
    // to choose: `switch-…`, a Careful one ticked: `switch-ticked-…`) and lists' (`list-…`: the
    // first serial port's protocols as this BMS allows them, the second's 21 that it allows
    // alone, the buzzer's sources).
    for lang in [Lang::Uk, Lang::En] {
        for g in settings::groups() {
            let slug = format!("group-{}-", g.to_lowercase().replace(' ', "-"));
            let s = shot(&slug, Page::Settings, Light, lang, Vector, Align::Min, false);
            v.push(Shot { group: Some(g), ..s });
        }
        v.push(settings("switch-", Light, lang, demo_edit("heating", "1")));
        let mut mos = demo_edit("charge_mos_enable", "0");
        let shown = mos.check(&(*SETTINGS).into(), &(*INFO).into(), "", None).warnings;
        mos.understand(true, &shown);
        v.push(settings("switch-ticked-", Light, lang, mos));
        // The value chosen: another protocol, the one read (21), another source.
        for (key, text, at) in [
            ("uart1_protocol", "4", Align::Max),
            ("uart2_protocol", "21", Align::Max),
            ("buzzer_source", "4", Align::Min),
        ] {
            let s = settings(&format!("list-{key}-"), Light, lang, demo_edit(key, text));
            v.push(Shot { at, ..s });
        }
    }
    v.push(settings("list-uart1_protocol-", Dark, Lang::Uk, demo_edit("uart1_protocol", "4")));
    for lang in [Lang::Uk, Lang::En] {
        // The Status page's middle: the alarms, the sensors present, the 0/1 flags in words.
        v.push(shot("words-", Page::Status, Light, lang, Busy, Align::Center, false));
    }
    // The Device and Service pages: edits, the Service confirmation, the answers. Passcodes are
    // never shown (no shot presses Show): the input is a password field.
    let on = |prefix: &str, page, theme, lang, e, small| {
        let s = shot(prefix, page, theme, lang, Vector, Align::Min, small);
        Shot { edit: Some(e), ..s }
    };
    let name = demo_found().name;
    for (theme, lang) in [(Light, Lang::Uk), (Light, Lang::En), (Dark, Lang::Uk)] {
        v.push(on("pass-", Page::Device, theme, lang, demo_edit("bt_passcode", "123456"), false));
    }
    for lang in [Lang::Uk, Lang::En] {
        let (dev, svc) = (Page::Device, Page::Service);
        v.push(on("btname-", dev, Light, lang, demo_edit("bt_name", "JK-NEW"), false));
        v.push(on("made-", dev, Light, lang, demo_edit("manufacturing_date", "261220"), false));
        v.push(on("sync-", dev, Light, lang, demo_cmd("clock", "", &name), false));
        let lost = Some(jkpulse::hub::WriteState::Lost { code: 0x9B });
        let unknown = info_written("bt_name", "JK-NEW", lost);
        v.push(on("btname-unknown-", dev, Light, lang, unknown, false));
        v.push(on("svc-wrong-", svc, Light, lang, demo_cmd("restart", "", "JK-TES"), false));
        v.push(on("svc-right-", svc, Light, lang, demo_cmd("restart", "", &name), false));
        let mut unticked = demo_cmd("restart", "", &name);
        unticked.understand(false, &[]);
        v.push(on("svc-unticked-", svc, Light, lang, unticked, false));
        let bad = demo_cmd("soc_calibration", "50.5", "");
        let value = on("svc-value-", svc, Light, lang, bad, false);
        v.push(Shot { at: Align::Max, ..value });
        for (stage, w) in cmd_stages() {
            v.push(on(&format!("svc-{stage}-"), svc, Light, lang, cmd_written(w), false));
        }
    }
    v.push(on("svc-right-", Page::Service, Dark, Lang::En, demo_cmd("restart", "", &name), false));
    for lang in [Lang::Uk, Lang::En] {
        // 0x6B may toggle: Off only while it runs, On only while it does not (the shots above).
        v.push(shot("emergency-", Page::Service, Light, lang, Data::Emergency, Align::Min, false));
        let calib = demo_cmd("voltage_calibration", "53300", &name);
        let s = on("calib-", Page::Service, Light, lang, calib, false);
        v.push(Shot { at: Align::Center, ..s });
    }
    // The Devices page: nothing connected, a search running, what it found, two devices (the
    // first recording), nothing found, a failed search; the Charts page recording.
    for theme in [Light, Dark] {
        for lang in [Lang::Uk, Lang::En] {
            let dev = |prefix: &str, devices, scan| {
                let s = shot(prefix, Page::Devices, theme, lang, Vector, Align::Min, false);
                Shot { devices, scan, device: devices > 0, rec: devices == 2, ..s }
            };
            v.push(dev("empty-", 0, Scan::Idle));
            v.push(dev("searching-", 0, Scan::Running));
            v.push(dev("found-", 1, Scan::Found));
            v.push(dev("two-", 2, Scan::Found));
            v.push(dev("nothing-", 0, Scan::Nothing));
            v.push(dev("failed-", 0, Scan::Failed));
            let rec = shot("rec-", Page::Charts, theme, lang, Vector, Align::Min, false);
            v.push(Shot { rec: true, ..rec });
        }
    }
    for lang in [Lang::Uk, Lang::En] {
        // Two batteries of one name, told apart (the bar and the rows); a close held for the
        // answer to a write; a save dialog that never appeared.
        let twins = shot("twins-", Page::Devices, Light, lang, Vector, Align::Min, false);
        v.push(Shot { devices: 2, scan: Scan::Found, twins: true, ..twins });
        let mut sent = demo_edit("balance_trigger_delta", "0.011");
        sent.sent(0x06, Some(jkpulse::fields::Value::Num(0.010)));
        let closing = settings("closing-", Light, lang, sent);
        v.push(Shot { closing: true, ..closing });
        let none = shot("no-dialog-", Page::Charts, Light, lang, Vector, Align::Min, false);
        v.push(Shot { no_dialog: true, ..none });
        // The lists without their empty slots: the fourth serial port (no bitmap) and CAN.
        for key in ["uart4_protocol", "can_protocol"] {
            let s = settings(&format!("list-{key}-"), Light, lang, demo_edit(key, "1"));
            v.push(Shot { at: Align::Max, ..s });
        }
    }
    // Why a connect failed, under the device's row: a module this program cannot use (the hub
    // gave up: red, the device off), and one not heard in time (it tries again: muted).
    let lasting = jkpulse::hub::ConnectError {
        reason: jkpulse::bt::SEPARATE_FFE1.into(),
        lasting: true,
    };
    let passing = jkpulse::hub::ConnectError {
        reason: "the device was not seen in 10 s".into(),
        lasting: false,
    };
    let other = jkpulse::hub::ConnectError {
        reason: "discovery: service FFE0 has no characteristic FFE1".into(),
        lasting: true,
    };
    for (theme, lang) in [(Light, Lang::Uk), (Dark, Lang::En)] {
        let kinds = [
            ("connect-lasting-", &lasting),
            ("connect-passing-", &passing),
            ("connect-other-", &other),
        ];
        for (prefix, e) in kinds {
            let s = shot(prefix, Page::Devices, theme, lang, Vector, Align::Min, false);
            v.push(Shot { scan: Scan::Found, connect_error: Some(e.clone()), ..s });
        }
    }
    for (theme, lang) in [(Light, Lang::Uk), (Dark, Lang::En)] {
        // The temperatures and the time axis.
        v.push(shot("bottom-", Page::Charts, theme, lang, Vector, Align::Max, false));
    }
    for lang in [Lang::Uk, Lang::En] {
        // Recording while the link is lost: its state and Stop.
        let rec = shot("rec-stale-", Page::Charts, Light, lang, Data::Stale, Align::Min, false);
        v.push(Shot { rec: true, ..rec });
    }
    for (theme, lang) in [(Light, Lang::Uk), (Dark, Lang::En)] {
        let max = shot("max-", Page::Overview, theme, lang, Vector, Align::Min, false);
        v.push(Shot { max: true, ..max });
    }
    // The README's pictures (`tools/readme`), `show-…`: the showcase's charge, no fault, on the
    // pages they show.
    let show = |s: Shot| Shot { data: Data::Showcase, name: format!("show-{}", s.name), ..s };
    for lang in [Lang::Uk, Lang::En] {
        for page in readouts {
            v.push(show(shot("", page, Light, lang, Vector, Align::Min, false)));
        }
        v.push(show(shot("", Page::Cells, Dark, lang, Vector, Align::Min, false)));
        v.push(show(settings("edit-", Light, lang, demo_edit("cell_rcv", "3.620"))));
        for theme in [Light, Dark] {
            v.push(show(shot("", Page::Device, theme, lang, Vector, Align::Min, false)));
        }
        let restart = demo_cmd("restart", "", &name);
        v.push(show(on("svc-right-", Page::Service, Light, lang, restart, false)));
        v.push(show(shot("", Page::Charts, Light, lang, Vector, Align::Min, false)));
        let two = shot("two-", Page::Devices, Light, lang, Vector, Align::Min, false);
        v.push(show(Shot { devices: 2, scan: Scan::Found, rec: true, ..two }));
    }
    // A help popup open on the Settings, Status and Service pages (`help-…`).
    for theme in [Light, Dark] {
        for lang in [Lang::Uk, Lang::En] {
            let open = [(Page::Settings, "cell_ovp"), (Page::Status, "pack_current")];
            for (page, key) in open.into_iter().chain([(Page::Service, "restart")]) {
                let s = shot("help-", page, theme, lang, Vector, Align::Min, false);
                let group = (page == Page::Settings).then_some("Voltage");
                v.push(Shot { help: Some(key), group, ..s });
            }
        }
    }
    // A protocol's help and the emergency duration's (`help-protocol-…`, `help-duration-…`).
    for lang in [Lang::Uk, Lang::En] {
        let s = shot("help-protocol-", Page::Settings, Light, lang, Vector, Align::Min, false);
        let group = Some("Data and Communication");
        v.push(Shot { help: Some("uart1_protocol"), group, ..s });
        let s = shot("help-duration-", Page::Service, Light, lang, Vector, Align::Min, false);
        v.push(Shot { help: Some("emergency_duration"), ..s });
    }
    // An older BMS on the pages that show it, one of an unknown protocol, a balancer.
    let old = [
        Page::Overview,
        Page::Cells,
        Page::Status,
        Page::Settings,
        Page::Service,
        Page::Device,
    ];
    let none = [Page::Overview, Page::Device];
    let balancer = [Page::Overview, Page::Cells, Page::Charts];
    let older = |v: &mut Vec<Shot>, small| {
        for theme in [Light, Dark] {
            for lang in [Lang::Uk, Lang::En] {
                let mut add = |prefix: &str, page, data| {
                    let prefix = format!("{}{prefix}", if small { "min-" } else { "" });
                    v.push(shot(&prefix, page, theme, lang, data, Align::Min, small));
                };
                old.into_iter().for_each(|page| add("old24-", page, Data::Older));
                none.into_iter().for_each(|page| add("unknown-", page, Data::Unknown));
                balancer.into_iter().for_each(|page| add("jk04-", page, Data::Balancer));
                add("off-", Page::Overview, Data::Off);
                add("off-", Page::Cells, Data::Off);
                add("jk04-off-", Page::Overview, Data::BalancerOff);
            }
        }
        if !small {
            let (pg, data) = (Page::Settings, Data::Older);
            let s = shot("old24-help-", pg, Light, Lang::En, data, Align::Min, false);
            v.push(Shot { help: Some("cell_ovp"), group: Some("Voltage"), ..s });
        }
    };
    older(&mut v, false);
    // Before the small ones, which keep the window small.
    let wide = shot("wide-long-name-", Page::Overview, Light, Lang::Uk, Busy, Align::Min, false);
    v.push(Shot { long_name: true, wide: true, ..wide });
    for lang in [Lang::Uk, Lang::En] {
        for page in readouts {
            v.push(shot("min-", page, Light, lang, Busy, Align::Min, true));
        }
        v.push(shot("min-stale-", Page::Overview, Light, lang, Stale, Align::Min, true));
        v.push(shot("min-middle-", Page::Status, Light, lang, Busy, Align::Center, true));
        v.push(shot("min-bottom-", Page::Status, Light, lang, Busy, Align::Max, true));
        v.push(shot("min-", Page::Overview, Dark, lang, Busy, Align::Min, true));
        v.push(shot("min-", Page::Device, Light, lang, Vector, Align::Min, true));
        v.push(shot("min-", Page::Service, Light, lang, Vector, Align::Min, true));
        v.push(on("min-pass-", Page::Device, Light, lang, demo_edit("bt_passcode", "1"), true));
        let sync = on("min-sync-", Page::Device, Light, lang, demo_cmd("clock", "", &name), true);
        v.push(Shot { at: Align::Center, ..sync }); // the Clock card, mid-page in one column
        let restart = demo_cmd("restart", "", &name);
        v.push(on("min-svc-right-", Page::Service, Light, lang, restart, true));
        let none = shot("min-unlisted-", Page::Service, Light, lang, Vector, Align::Min, true);
        v.push(Shot { unlisted: true, ..none });
        let two = shot("min-two-", Page::Devices, Light, lang, Vector, Align::Min, true);
        v.push(Shot { devices: 2, scan: Scan::Found, rec: true, ..two });
        // The widest row: a long name, its link lost, recording; the other device off.
        let lost = shot("min-lost-", Page::Devices, Light, lang, Data::Stale, Align::Min, true);
        v.push(Shot { devices: 2, scan: Scan::Found, rec: true, long_name: true, ..lost });
        let name = "min-connect-lasting-";
        let gave_up = shot(name, Page::Devices, Light, lang, Vector, Align::Min, true);
        v.push(Shot { scan: Scan::Found, connect_error: Some(lasting.clone()), ..gave_up });
        v.push(shot("min-", Page::Charts, Light, lang, Vector, Align::Min, true));
        let data = shot("min-group-data-", Page::Settings, Light, lang, Vector, Align::Max, true);
        v.push(Shot { group: Some("Data and Communication"), ..data });
        let e = demo_edit("uart1_protocol", "4");
        let list = on("min-list-uart1_protocol-", Page::Settings, Light, lang, e, true);
        v.push(Shot { at: Align::Max, ..list });
    }
    older(&mut v, true);
    v
}

/// Debug builds only: `JKPULSE_SHOTS=<dir>` takes the shots of `shot_list` (a PPM each), then
/// closes. `JKPULSE_SHOTS_ONLY=<a>,<b>` takes only those whose names contain `a` or `b` (all of
/// them take half an hour in a window on the desktop: `tools/shots.sh` runs them off it).
#[cfg(debug_assertions)]
impl App {
    fn shots(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.shots.clone() else { return };
        // Frames per shot: set the state, let it settle, take it.
        const N: u64 = 20;
        let f = ctx.cumulative_frame_nr();
        let (k, t) = ((f / N) as usize, f % N);
        ctx.request_repaint();
        if f == 0 {
            // What a plain start shows, before the walk sets its own.
            eprintln!("theme at start: {:?}", ctx.options(|o| o.theme_preference));
        }
        let csv = dir.join("jkpulse-demo.csv");
        let only = std::env::var("JKPULSE_SHOTS_ONLY").unwrap_or_default();
        let wanted = |s: &Shot| only.is_empty() || only.split(',').any(|o| s.name.contains(o));
        let Some(s) = shot_list().into_iter().filter(wanted).nth(k) else {
            let _ = self.hub.record(0, None);
            let _ = std::fs::remove_file(&csv);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        if t == 0 {
            (self.page, self.lang, self.cur) = (s.page, s.lang, s.device.then_some(0));
            let first = settings::groups().next().unwrap_or_default();
            self.group = s.group.or(s.edit.as_ref().and_then(group_of)).unwrap_or(first);
            self.edit = s.edit;
            self.scroll = Some(s.at);
            self.shot_max = s.max;
            // The demo device alone (a shot before may have left none, two or an older one).
            self.hub.devices = demo_hub().devices;
            let mut tel = match s.data {
                Data::Vector | Data::Older | Data::Unknown => *TELEMETRY,
                Data::Balancer | Data::Off | Data::BalancerOff => *TELEMETRY,
                Data::Busy => busy_telemetry(),
                Data::Showcase => showcase_telemetry(),
                Data::Stale => drain_telemetry(),
                Data::Emergency => {
                    let mut t = *TELEMETRY;
                    poke(&mut t, "emergency_time_left", &754u16.to_le_bytes());
                    t
                }
            };
            if s.page == Page::Device {
                // The vector's clock is hours old: the BMS 42 s ahead of this PC instead.
                let epoch = jkpulse::fields::CLOCK_EPOCH as i64;
                let rtc = (crate::unix_now() as i64 - epoch + 42) as u32;
                poke(&mut tel, "rtc", &rtc.to_le_bytes());
            }
            let d = &mut self.hub.devices[0];
            (d.telemetry, d.telemetry_at) = (Some(tel.into()), Some(Instant::now()));
            // Settings just read and nothing waiting, as on a device that has just connected:
            // opening the page reads nothing (the demo hub would only record it).
            (d.settings_at, d.write) = (Some(Instant::now()), None);
            d.state = LinkState::Ready;
            d.found = demo_found();
            d.info = Some(if s.unlisted { unlisted_info() } else { *INFO }.into());
            if s.long_name {
                (d.found.name, d.found.rssi) = ("JK-TEST-LONGNAME".into(), Some(-100));
            }
            if s.data == Data::Stale {
                d.telemetry_at = Instant::now().checked_sub(Duration::from_secs(42));
                let (reason, retry_at) = ("demo".into(), Instant::now() + Duration::from_secs(9));
                d.state = LinkState::Lost { reason, retry_at };
            }
            d.connect_error = s.connect_error.clone();
            if let Some(e) = &s.connect_error {
                d.state = match e.lasting {
                    true => LinkState::Off,
                    false => {
                        let retry_at = Instant::now() + Duration::from_secs(9);
                        LinkState::Lost { reason: "demo".into(), retry_at }
                    }
                };
            }
            d.history = demo_history(Instant::now());
            match s.data {
                Data::Older => self.hub.devices = vector_hub!("jk02_24s-10.07").devices,
                Data::Unknown => self.hub.devices = unknown_hub().devices,
                Data::Balancer => {
                    self.hub.devices = balancer_hub().devices;
                    self.hub.devices[0].history = balancer_history(Instant::now());
                }
                Data::Off => self.hub.devices = balancer_off_hub().devices,
                Data::BalancerOff => self.hub.devices = balancer_doing(0, false).devices,
                _ => {}
            }
            let _ = self.hub.record(0, None);
            let _ = std::fs::remove_file(&csv);
            if s.rec {
                // A new file of the header only: the demo device sends no frames.
                let _ = self.hub.record(0, Some(&csv));
            }
            match s.devices {
                0 => self.hub.devices.clear(),
                2 => self.hub.devices.append(&mut demo_hub2().devices.split_off(1)),
                _ => {}
            }
            if let (2, Data::Stale) = (s.devices, s.data) {
                // The Devices page's other link states: the first lost, the second off.
                self.hub.devices[1].state = LinkState::Off;
            }
            if s.twins {
                self.hub.devices[1].found.name = demo_found().name;
            }
            self.closing = s.closing.then(Instant::now);
            self.record_error = s.no_dialog.then(|| {
                (0, io::Error::new(io::ErrorKind::Unsupported, "no save dialog appeared"))
            });
            self.search = s.scan.search();
            ctx.set_theme(s.theme);
            if s.small {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(900.0, 600.0)));
            } else if s.wide {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(1600.0, 900.0)));
            }
        }
        match s.help {
            // Opened before the page is drawn, each frame: the «i» keeps it open.
            Some(key) if t > 0 => egui::Popup::open_id(ctx, help::id(key)),
            _ if t == 0 => egui::Popup::close_all(ctx),
            _ => {}
        }
        if t == 15 {
            let path = dir.join(format!("{}.ppm", s.name));
            ctx.request_screenshot(move |im| {
                let mut b = format!("P6 {} {} 255\n", im.width(), im.height()).into_bytes();
                for c in im.pixels() {
                    b.extend_from_slice(&[c.r(), c.g(), c.b()]);
                }
                if let Err(e) = std::fs::write(&path, b) {
                    eprintln!("{}: {e}", path.display());
                }
            });
        }
    }
}

// The demo hub is in debug builds only.
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use eframe::App as _;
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
            app.hub.devices[0].csv_error = Some("no space left on device".into());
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

    /// Connect stops a running search and makes the device current only when none is;
    /// Disconnect turns it off, Connect again starts it. (The demo hub's opener only fails: no
    /// Bluetooth.)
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
            d.write = None; // the demo hub answers nothing: the slot is freed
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
        hub.devices[0].telemetry_at = Instant::now().checked_sub(Duration::from_secs(6));
        assert_eq!(go("emergency_off", &mut hub), None, "stale telemetry");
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

    /// Every text a frame of `app` draws, one line each (the shapes' galleys).
    fn drawn(ctx: &egui::Context, app: &mut App) -> String {
        drawn_at(ctx, app, 1600.0, vec![]).into_iter().map(|(t, _)| t + "\n").collect()
    }

    /// One frame of `app` in a window 1280 wide and `h` high, `events` given: every text drawn
    /// and where. What is below the window is not drawn: a whole page needs a high one.
    fn drawn_at(
        ctx: &egui::Context,
        app: &mut App,
        h: f32,
        events: Vec<egui::Event>,
    ) -> Vec<(String, Rect)> {
        fn texts(s: &egui::Shape, out: &mut Vec<(String, Rect)>) {
            match s {
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().into(), t.galley.rect.translate(t.pos.to_vec2())));
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, h));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
        out.textures_delta.clear(); // no painter takes them
        let mut all = Vec::new();
        out.shapes.iter().for_each(|s| texts(&s.shape, &mut all));
        all
    }

    /// A page as high as the longest one.
    const WHOLE: f32 = 6000.0;

    /// The devices whose frames lack fields of the table, by name.
    fn older_hubs() -> [(&'static str, Hub); 5] {
        [
            ("24S 10.07", vector_hub!("jk02_24s-10.07")),
            ("24S 7.1", vector_hub!("jk02_24s-7.1")),
            ("JK04 3.3", vector_hub!("jk04-3.3")),
            ("JK04 8.0", balancer_hub()),
            ("32S 11.17", vector_hub!("v11.17")),
        ]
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

    /// The Overview has «—» for a reading that is not sent, and says nothing of it elsewhere:
    /// no "none" for alarms, no "likely" LFP, no 0 of a capacity.
    #[test]
    fn overview_has_a_dash_for_what_is_not_sent() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (name, hub) in older_hubs() {
            let mut app = App::with(Lang::En, Page::Overview, hub, Some(0));
            let all = drawn(&ctx, &mut app);
            let dashes = all.lines().filter(|x| *x == "—").count();
            let head = all.lines().find(|x| x.contains("  ·  ")).expect("the model line");
            match name {
                // The balancer's own page: `overview_of_a_balancer`.
                "JK04 3.3" | "JK04 8.0" => {
                    assert!(!all.contains('—'), "{name}: {all}");
                    assert!(head.ends_with("  ·  JK04"), "{head}");
                }
                "32S 11.17" => {
                    assert_eq!(dashes, 2, "{name}: T3 to T5, the charge stage: {all}");
                    assert!(!head.contains("JK0"), "the usual protocol is not named: {head}");
                }
                _ => {
                    assert_eq!(dashes, 2, "{name}: T3 to T5, the charge stage: {all}");
                    assert!(all.contains("likely") && all.contains("rated"), "{all}");
                    assert!(head.ends_with("  ·  JK02_24S"), "{head}");
                }
            }
        }
    }

    /// The Overview of a device without a charge level: how far the cells are apart, what the
    /// balancer does, and nothing of a battery's (no charge, temperatures, switches, alarms).
    #[test]
    fn overview_of_a_balancer() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Overview, balancer_hub(), Some(0));
        let all = drawn(&ctx, &mut app);
        for want in [
            "11",
            "mV",
            "Balancing",
            "Discharging the highest cell",
            "53.14 V",
            "3.321 V",
            "\u{2212}2.60 A",
            "#8 · 3.330 V",
            "#1 · 3.317 V",
        ] {
            assert!(all.lines().any(|t| t == want), "no {want:?}: {all}");
        }
        let battery = ["%", "Current", "Power", "Temperatures", "Switches", "Capacity", "Alarms"];
        assert!(!all.lines().any(|t| battery.contains(&t)), "{all}");
        app.lang = Lang::Uk;
        let all = drawn(&ctx, &mut app);
        for want in ["Балансує", "Розряджає найвищу комірку", "\u{2212}2.60 А"] {
            assert!(all.lines().any(|t| t == want), "no {want:?}: {all}");
        }
        // Each state of the balancer in its words; at rest no direction.
        let states = [
            (0, "Balancer idle", None),
            (1, "Balancing", Some("Charging the lowest cell")),
            (3, "Balancing", None),
        ];
        for (code, word, way) in states {
            let mut app = App::with(Lang::En, Page::Overview, balancer_doing(code, true), Some(0));
            let all = drawn(&ctx, &mut app);
            assert!(all.lines().any(|t| t == word), "{code}: {all}");
            let ways = ["Discharging the highest cell", "Charging the lowest cell"];
            assert_eq!(all.lines().find(|t| ways.contains(t)), way, "{code}: {all}");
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
                ["Balancer idle", "Баланс чекає"]),
            (balancer_off_hub, Page::Cells, ["off", "вимкнено"], ["idle", "чекає"]),
            (|| balancer_doing(0, false), Page::Overview, ["Balancer off", "Балансир вимкнено"],
                ["Balancer idle", "Балансир чекає"]),
            (demo_hub, Page::Overview, ["Balancer idle", "Баланс чекає"],
                ["Balancer off", "Балансир вимкнено"]),
            (demo_hub, Page::Cells, ["idle", "чекає"], ["off", "вимкнено"]),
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

    /// The highest and the lowest cell are those of the voltages shown, the first of equal ones,
    /// not the device's own indexes (10.07 names #1 and #4).
    #[test]
    fn extremes_are_of_the_voltages_shown() {
        let hub = vector_hub!("jk02_24s-10.07");
        let c = model::cells(hub.devices[0].telemetry.as_ref().unwrap(), None);
        let first = |v: f64| c.cells.iter().find(|x| x.volts == v).map(|x| x.n);
        let of = |f: fn(&model::Cell) -> bool| {
            c.cells.iter().filter(|x| f(x)).map(|x| (x.n, x.volts)).collect::<Vec<_>>()
        };
        assert_eq!(of(|x| x.is_max), [(23, 3.285)]);
        assert_eq!(of(|x| x.is_min), [(first(3.279).unwrap(), 3.279)]);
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

    /// The Charts page has a plot only of what the device sends: the rest is NaN in the history
    /// (the hub's test `history_has_no_zero_for_what_is_not_sent`).
    #[test]
    fn charts_show_only_what_the_device_sends() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let titles = ["Pack voltage, V", "Current, A (+ charge, − discharge)", "SOC, %",
            "Cell spread, mV", "Temperature, °C"];
        let now = Instant::now();
        for (name, mut hub, h, n) in [
            ("a balancer", balancer_hub(), balancer_history(now), 2),
            ("the usual", demo_hub(), demo_history(now), 5),
        ] {
            hub.devices[0].history = h;
            let mut app = App::with(Lang::En, Page::Charts, hub, Some(0));
            let all = drawn(&ctx, &mut app);
            let got: Vec<_> = titles.iter().filter(|t| all.lines().any(|x| x == **t)).collect();
            assert_eq!(got.len(), n, "{name}: {got:?}");
            assert!(got.contains(&&titles[0]) && got.contains(&&titles[3]), "{name}: {got:?}");
        }
    }

    /// What the Cells page reads (`model::cells`) is sent by every protocol, for the cells there
    /// are: no 0 there that is not a reading. 24 cells are drawn of a device that has 24.
    #[test]
    fn every_protocol_sends_what_the_cells_page_reads() {
        for (name, hub) in older_hubs() {
            let t = hub.devices[0].telemetry.as_ref().unwrap();
            let all = model::cells(t, None);
            let mut keys: Vec<String> = [
                "cell_mask",
                "lead_resistance_alarms",
                "cell_average",
                "cell_delta",
                "balance_state",
                "balance_current",
            ]
            .map(Into::into)
            .into();
            for c in &all.cells {
                keys.push(format!("cell_{:02}", c.n));
                keys.push(format!("lead_resistance_{:02}", c.n));
                assert!(c.volts > 0.0, "{name}: cell {}", c.n);
            }
            for k in keys {
                assert!(t.reports(jkpulse::fields::field(&k).unwrap()), "{name}: {k}");
            }
            let n = all.cells.len();
            let want = if name == "24S 10.07" { 24 } else { n.max(1) };
            assert_eq!(n, want, "{name}");
        }
    }

    /// Clicks at `at`: the frames of a press and a release there.
    fn click_at(ctx: &egui::Context, app: &mut App, at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for e in [egui::Event::PointerMoved(at), button(true), button(false)] {
            drawn_at(ctx, app, WHOLE, vec![e]);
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
            assert_eq!(all.contains("This PC, UTC"), clock, "{name}: {all}");
            assert_eq!(all.contains(ISSUES), address, "{name}: {all}");
        }
    }

    /// The help of a BMS that is only read has no write code, register or range.
    #[test]
    fn help_tells_no_write_of_a_locked_device() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (hub, writes) in [(vector_hub!("jk02_24s-10.07"), false), (demo_hub(), true)] {
            let mut app = App::with(Lang::En, Page::Settings, hub, Some(0));
            app.group = "Voltage";
            egui::Popup::open_id(&ctx, help::id("cell_ovp"));
            let mut all = String::new();
            for _ in 0..3 {
                egui::Popup::open_id(&ctx, help::id("cell_ovp"));
                all = drawn(&ctx, &mut app);
            }
            assert!(all.contains("meaning: seen on a device"), "the popup is open: {all}");
            for word in ["code 0x04", "register 0x100C", "1.2…4.4 V", "not verified"] {
                assert_eq!(all.contains(word), writes, "{word}: {all}");
            }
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

    /// M4: after a sure refusal nothing is read back by itself, not even a frame that comes
    /// anyway (the page's own re-read); the user's Read back sends one 0x96 and the frame after
    /// it is the read-back.
    #[test]
    fn read_back_after_a_sure_refusal_only_when_pressed() {
        use jkpulse::frame::AckStatus::OutOfRange;
        use jkpulse::hub::WriteState::Answered;
        let refused = Answered { code: 0x06, status: OutOfRange, certain: true };
        let mut app = App::with(Lang::En, Page::Settings, demo_hub(), Some(0));
        app.edit = Some(written(Some(refused), None));
        let d = &mut app.hub.devices[0];
        (d.write, d.answer_no, d.frame_no[0]) = (Some(refused), 7, 7);
        app.feed();
        app.hub.devices[0].frame_no[0] = 8; // a settings frame after the answer
        app.feed();
        assert_eq!(app.edit.as_ref().unwrap().stage, Stage::Refused(OutOfRange));
        settings::apply(&mut app.hub, 0, &mut app.edit, Some(settings::Act::ReadBack));
        let sent = app.hub.devices[0].last_sent.take();
        assert_eq!(sent, Some(jkpulse::frame::read_settings()), "one 0x96");
        app.hub.devices[0].frame_no[0] = 9;
        app.feed();
        let back = jkpulse::fields::Value::Num(0.010);
        let done = Stage::Done { read_back: back, matches: false };
        assert_eq!(app.edit.as_ref().unwrap().stage, done);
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

    /// The field reference names the window's pages as the window does (`help::PAGES`).
    #[test]
    fn reference_names_the_windows_pages() {
        let pages = [Page::Settings, Page::Status, Page::Cells, Page::Device, Page::Service];
        let titles = |l| pages.map(|p| p.title(l));
        assert_eq!(jkpulse::help::PAGES.map(|n| n.0), titles(Lang::En));
        assert_eq!(jkpulse::help::PAGES.map(|n| n.1), titles(Lang::Uk));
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
        let old = Instant::now().checked_sub(Duration::from_secs(11));
        app.hub.devices[0].settings_at = old;
        assert_eq!(open(&mut app, Page::Overview), None, "another page");
        assert_eq!(open(&mut app, Page::Settings), Some(jkpulse::frame::read_settings()));
        app.hub.devices[0].write = None; // answered (the demo hub answers nothing)
        assert_eq!(open(&mut app, Page::Settings), None, "once per opening");
        open(&mut app, Page::Overview);
        app.hub.devices[0].settings_at = Some(Instant::now());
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

    /// The top bar is the title bar on Linux (`frame::OWN`), nowhere else: a drag on its empty
    /// area or its title moves the window, a double-click there maximizes it, a press in an
    /// edge band resizes it (its cursor shown); a drag from a tab or the device chip does not
    /// move it, and a click along the bar still reaches every tab, both languages and the
    /// window buttons. Nothing of the page is under a band: a drag on the scroll bar's outer
    /// edge scrolls; a drag from a Settings group tab moves nothing.
    #[test]
    fn top_bar_is_the_title_bar() {
        use egui::{CursorIcon, Event, PointerButton, ResizeDirection, ViewportCommand as Cmd};
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 860.0));
        let mut app = App::with(Lang::En, Page::Overview, demo_hub(), Some(0));
        let mut time = 0.0;
        // Frames of events, the first a second after the last gesture (no double-click across
        // gestures), the rest 50 ms apart: the window's commands, the last cursor and the
        // page's first text drawn (below the bar).
        let mut play = |app: &mut App, frames: Vec<Vec<Event>>| {
            let (mut cmds, mut cursor, mut first) = (Vec::new(), CursorIcon::Default, None);
            for (k, events) in frames.into_iter().enumerate() {
                time += if k == 0 { 1.0 } else { 0.05 };
                let (screen_rect, time) = (Some(screen), Some(time));
                let input = egui::RawInput { screen_rect, time, events, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear(); // no painter takes them
                if let Some(v) = out.viewport_output.remove(&egui::ViewportId::ROOT) {
                    cmds.extend(v.commands);
                }
                cursor = out.platform_output.cursor_icon;
                let page = out.shapes.iter().filter(|s| s.clip_rect.min.y > 40.0);
                first = page.into_iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                });
            }
            (cmds, cursor, first)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let at = |pos| vec![Event::PointerMoved(pos)];
        let click = |pos| vec![at(pos), vec![button(pos, true)], vec![button(pos, false)]];
        let drag = |from: egui::Pos2, to| {
            let mid = from + (to - from) / 2.0;
            vec![at(from), vec![button(from, true)], at(mid), at(to), vec![button(to, false)]]
        };
        let own = frame::OWN;
        play(&mut app, vec![vec![]]); // the bar's rect, from the frame before
        // The bar's left margin: empty, clear of the band. Its row's middle is 12 + 34 / 2.
        let empty = pos2(12.0, 29.0);
        let (cmds, ..) = play(&mut app, drag(empty, pos2(80.0, 60.0)));
        assert_eq!(cmds.contains(&Cmd::StartDrag), own, "a drag on the empty area");
        let title = pos2(50.0, 29.0);
        let (cmds, ..) = play(&mut app, drag(title, pos2(80.0, 60.0)));
        assert_eq!(cmds.contains(&Cmd::StartDrag), own, "a drag on the title");
        // The device chip's labels keep their text selection (the text cursor shows on them).
        let mut text = |pos| play(&mut app, vec![at(pos)]).1 == CursorIcon::Text;
        let chip = (700..1100).step_by(4).map(|x| pos2(x as f32, 29.0)).find(|&p| text(p));
        let chip = chip.expect("the device chip");
        let (cmds, ..) = play(&mut app, drag(chip, pos2(chip.x, 80.0)));
        assert!(!cmds.contains(&Cmd::StartDrag), "a drag from the device chip");
        let mut twice = click(empty);
        twice.extend(click(empty).into_iter().skip(1));
        let (cmds, ..) = play(&mut app, twice);
        assert_eq!(cmds.contains(&Cmd::Maximized(true)), own, "a double-click");
        for (pos, d, icon) in [
            (pos2(2.0, 400.0), ResizeDirection::West, CursorIcon::ResizeWest),
            (pos2(1279.0, 859.0), ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
            (pos2(640.0, 1.0), ResizeDirection::North, CursorIcon::ResizeNorth),
        ] {
            let (_, cursor, _) = play(&mut app, vec![at(pos)]);
            assert_eq!(cursor == icon, own, "{d:?}'s cursor");
            let (cmds, ..) = play(&mut app, click(pos));
            assert_eq!(cmds.contains(&Cmd::BeginResize(d)), own, "{d:?}");
            assert!(!cmds.contains(&Cmd::StartDrag), "{d:?}: no move");
        }
        // The first tab, Devices: a click selects it, a drag from it moves nothing.
        let devices = pos2(130.0, 29.0);
        play(&mut app, click(devices));
        assert_eq!(app.page, Page::Devices);
        let (cmds, ..) = play(&mut app, drag(devices, pos2(200.0, 80.0)));
        assert!(!cmds.contains(&Cmd::StartDrag), "a drag from a tab");
        // The Status page is longer than the window: a drag down its scroll bar's outer edge,
        // next to the right band, scrolls it and resizes nothing.
        app.page = Page::Status;
        let (.., top) = play(&mut app, vec![vec![], vec![]]);
        let edge = 1280.0 - frame::inset(false) - 1.0;
        let (cmds, _, now) = play(&mut app, drag(pos2(edge, 200.0), pos2(edge, 700.0)));
        assert!(cmds.is_empty(), "the scroll bar: {cmds:?}");
        assert!(top.is_some() && now != top, "scrolled: {top:?}, now {now:?}");
        // A Settings group tab (the page's first row, 80 + 30 / 2 down): a click selects its
        // group, a drag from it moves nothing.
        app.page = Page::Settings;
        play(&mut app, vec![vec![], vec![]]);
        let first = app.group;
        let row = (60..700).step_by(8).map(|x| pos2(x as f32, 95.0));
        let mut picks = |pos| {
            play(&mut app, click(pos));
            app.group != first
        };
        let other = row.into_iter().find(|&pos| picks(pos)).expect("a group tab at y = 95");
        let (cmds, ..) = play(&mut app, drag(other, pos2(other.x + 60.0, 300.0)));
        assert!(!cmds.contains(&Cmd::StartDrag), "a drag from a Settings group tab");
        // A click every 6 px along the row reaches every tab, both languages and the window
        // buttons.
        let (mut pages, mut langs, mut cmds) = (Vec::new(), Vec::new(), Vec::new());
        for x in (0..1280).step_by(6) {
            cmds.extend(play(&mut app, click(pos2(x as f32, 29.0))).0);
            pages.push(app.page);
            langs.push(app.lang);
        }
        for pg in Page::ALL {
            assert!(pages.contains(&pg), "{pg:?} not reached");
        }
        assert!(langs.contains(&Lang::Uk) && langs.contains(&Lang::En), "{langs:?}");
        for c in [Cmd::Minimized(true), Cmd::Maximized(true), Cmd::Close] {
            assert_eq!(cmds.contains(&c), own, "{c:?}");
        }
    }

    /// One frame of `app` in a window `w` wide: the texts drawn in the top bar, with their
    /// positions.
    fn bar_texts(ctx: &egui::Context, app: &mut App, w: f32) -> Vec<(String, egui::Pos2)> {
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 860.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
        out.textures_delta.clear(); // no painter takes them
        let bar = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.pos.y < 58.0 => Some((t.galley.text().to_string(), t.pos)),
            _ => None,
        });
        bar.collect()
    }

    /// M9: closing the window while a write or command waits for its answer is held
    /// (`CancelClose`, a note on the page) until the answer comes, or 10 s at most; a second
    /// close closes at once; with nothing sent nothing is held.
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
        assert!(!logic(&mut app, &none).contains(&Cmd::Close), "still waiting");
        let status = Accepted;
        let answer = jkpulse::hub::WriteState::Answered { code: 0x06, status, certain: true };
        app.hub.devices[0].write = Some(answer);
        assert!(logic(&mut app, &none).contains(&Cmd::Close), "answered: closed");
        // A second close while held: at once.
        let mut app = sent();
        logic(&mut app, &close);
        assert!(!logic(&mut app, &close).contains(&Cmd::CancelClose), "closed at once");
        // No answer in 10 s (a stuck link): closed anyway.
        let mut app = sent();
        logic(&mut app, &close);
        app.closing = Instant::now().checked_sub(Duration::from_secs(11));
        assert!(logic(&mut app, &none).contains(&Cmd::Close), "10 s at most");
    }

    /// M12: two devices of one advertised name get a tail in the bar (their own names are alike
    /// in the vectors: the id's end); M7: the bar's RSSI is the search's, said on hover.
    #[test]
    fn bar_tells_twins_apart_and_says_the_rssi_is_the_searchs() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut hub = demo_hub2();
        hub.devices[1].found.name = demo_found().name;
        let mut app = App::with(Lang::En, Page::Overview, hub, Some(1));
        let texts = bar_texts(&ctx, &mut app, 1280.0);
        let chip = format!("{} · emo2", demo_found().name);
        assert!(texts.iter().any(|t| t.0 == chip), "{texts:?}");
        // Hovered a while, the RSSI says it is the search's.
        let at = texts.iter().find(|t| t.0 == "\u{2212}72 dBm").expect("the RSSI").1;
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 860.0)));
        let mut all = String::new();
        for k in 0..4 {
            // Moved there once, then still: a tooltip waits for a still pointer.
            // The bar is laid out right to left: a text's position is its right end.
            let moved = egui::Event::PointerMoved(at + vec2(-20.0, 6.0));
            let events = if k == 0 { vec![moved] } else { vec![] };
            let time = Some(100.0 + k as f64);
            let input = egui::RawInput { screen_rect: screen, events, time, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear(); // no painter takes them
            for s in &out.shapes {
                if let egui::Shape::Text(t) = &s.shape {
                    all += &format!("{}\n", t.galley.text());
                }
            }
        }
        assert!(all.contains("at the search"), "{all}");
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

    /// The Devices page says why the last connect failed under the device's row, in both
    /// languages: muted and in the transport's words for a failure the hub retries, red and in
    /// ours for one it gave up on (the device off, Connect to try again; the transport's words
    /// on hover only); nothing for a device with no failure.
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
            // library's name, the transport's words not drawn (they are on hover).
            let d = &mut app.hub.devices[1];
            d.connect_error = Some(ConnectError { reason: separate.into(), lasting: true });
            d.state = LinkState::Off;
            let got = said(&mut app);
            assert!(got.len() == 1 && got[0].1 == p.danger, "{lang:?}: {got:?}");
            let uk = "(на такому модулі ще не бачили).";
            let sentence = lang.t("(not yet seen on such a module).", uk);
            assert!(got[0].0.ends_with(sentence), "{}", got[0].0);
            assert!(!got[0].0.contains("btleplug") && !got[0].0.contains(separate));
            // Under the failed device's row only: the other device (Ready) has none.
            app.hub.devices[1].connect_error = None;
            assert_eq!(said(&mut app), []);
        }
    }

    /// The name's cap is the free room, never below its floor.
    #[test]
    fn name_cap_is_the_free_space_above_a_floor() {
        assert_eq!(name_cap(300.0), 300.0);
        assert_eq!(name_cap(NAME_MIN + 0.5), NAME_MIN + 0.5);
        assert_eq!(name_cap(NAME_MIN), NAME_MIN);
        assert_eq!(name_cap(NAME_MIN - 1.0), NAME_MIN);
        assert_eq!(name_cap(-40.0), NAME_MIN);
    }

    /// The device chip's name is at most its cap wide however long it is, and a short one is
    /// drawn whole.
    #[test]
    fn device_name_is_capped_in_the_bar() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let p = theme::pal(&ctx);
        let width = |name: &str, cap: f32| {
            let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 100.0));
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut w = 0.0;
            let right = Layout::right_to_left(Align::Center);
            let mut out = ctx.run_ui(input, |ui| {
                ui.with_layout(right, |ui| w = name_chip(ui, p, name, cap).rect.width());
            });
            out.textures_delta.clear(); // no painter takes them
            w
        };
        let long = "JK-TEST-LONGNAME-AND-MORE";
        for cap in [NAME_MIN, 150.0] {
            let (short, cut) = (width("JK", cap), width(long, cap));
            assert!(short < NAME_MIN - 20.0, "{short}");
            assert!(cut <= cap && cut > cap - 20.0, "{cut} of {cap}");
        }
    }

    /// `tabs_need` is the row `tab_row` draws, to the point kept for rounding, whichever page is
    /// selected and at every size of `FITS`: the tabs' size and the name's room are computed from
    /// it. Both languages, a page of each width.
    #[test]
    fn tabs_need_is_the_row_drawn() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let p = theme::pal(&ctx);
        for (l, fit) in [Lang::Uk, Lang::En].into_iter().flat_map(|l| FITS.map(|f| (l, f))) {
            for page in [Page::Devices, Page::Settings, Page::Charts] {
                let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(2000.0, 100.0));
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                let (mut need, mut drawn) = (0.0, 0.0);
                let left = Layout::left_to_right(Align::Center);
                let mut out = ctx.run_ui(input, |ui| {
                    need = tabs_need(ui, l, fit);
                    ui.with_layout(left, |ui| {
                        tab_row(ui, p, l, page, fit);
                        drawn = ui.min_rect().width();
                    });
                });
                out.textures_delta.clear(); // no painter takes them
                let at = format!("{l:?} {page:?} {fit:?}");
                assert!((need - 1.0 - drawn).abs() < 0.01, "{at}: {need} for {drawn}");
            }
        }
    }

    /// The tabs step down only when the room is short: the largest size of `FITS` that fits,
    /// the padding first, then the text; the smallest when none does.
    #[test]
    fn tab_fit_steps_down_only_when_short() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let need = |f| tabs_need(ui, Lang::Uk, f);
            for w in FITS.windows(2) {
                assert!(need(w[1]) < need(w[0]), "{w:?}: a step narrower");
                assert!(w[1].pad < w[0].pad || w[1].text < w[0].text, "{w:?}: a step down");
            }
            assert_eq!(tab_fit(ui, Lang::Uk, need(FITS[0])), FITS[0]);
            assert_eq!(tab_fit(ui, Lang::Uk, need(FITS[0]) - 0.5), FITS[1]);
            assert_eq!(tab_fit(ui, Lang::Uk, need(FITS[5])), FITS[5]);
            assert_eq!(tab_fit(ui, Lang::Uk, 0.0), FITS[FITS.len() - 1]);
        });
        out.textures_delta.clear(); // no painter takes them
    }

    /// A device name too long for the bar leaves the tabs their one row: the name takes what
    /// is free, not more (Ukrainian, the widest row).
    #[test]
    fn long_name_leaves_the_tabs_one_row() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut hub = demo_hub();
        hub.devices[0].found.name = "JK-TEST-LONGNAME".repeat(12);
        hub.devices[0].found.rssi = Some(-100);
        let mut app = App::with(Lang::Uk, Page::Overview, hub, Some(0));
        one_row(&bar_texts(&ctx, &mut app, 1500.0), Lang::Uk, "this PC's");
    }

    /// The fonts the top bar must fit with, each picked by its files, not by `system_font` (one
    /// not installed is left out): this PC's Adwaita Sans; the wider DejaVu Sans and Noto Sans
    /// (Ubuntu 22.04's runners had one of them, CI on 2026-12-21); Ubuntu's own; egui's built-in
    /// one, always there.
    fn bar_fonts() -> Vec<(&'static str, Option<(egui::FontData, egui::FontData)>)> {
        // Under /usr/share/fonts (Debian's and Fedora's places); no bold file: a variable font.
        let files = [
            ("Adwaita Sans", "adwaita-sans-fonts/AdwaitaSans-Regular.ttf", ""),
            (
                "DejaVu Sans",
                "truetype/dejavu/DejaVuSans.ttf",
                "truetype/dejavu/DejaVuSans-Bold.ttf",
            ),
            (
                "DejaVu Sans",
                "dejavu-sans-fonts/DejaVuSans.ttf",
                "dejavu-sans-fonts/DejaVuSans-Bold.ttf",
            ),
            ("Noto Sans", "truetype/noto/NotoSans-Regular.ttf", "truetype/noto/NotoSans-Bold.ttf"),
            ("Noto Sans", "google-noto-vf/NotoSans[wght].ttf", ""),
            ("Ubuntu Sans", "truetype/ubuntu/UbuntuSans[wdth,wght].ttf", ""),
            ("Ubuntu", "truetype/ubuntu/Ubuntu-R.ttf", "truetype/ubuntu/Ubuntu-B.ttf"),
        ];
        let found = files.into_iter().filter_map(|(name, r, b)| {
            let at = |f: &str| format!("/usr/share/fonts/{f}");
            let font = theme::load_font(&at(r), &at(if b.is_empty() { r } else { b }))?;
            Some((name, Some(font)))
        });
        std::iter::once(("egui's built-in", None)).chain(found).collect()
    }

    /// The tabs keep their one row in a 1152 pt window, this screen's clamp of the 1280 pt one,
    /// beside the demo device's chip, in the window's own style, with each font of `bar_fonts`:
    /// a wider font makes them smaller (`tab_fit`), never two rows. Both languages, every page
    /// selected.
    #[test]
    fn tabs_keep_one_row_at_1152() {
        for (font, data) in bar_fonts() {
            let ctx = egui::Context::default();
            theme::setup_fonts_with(&ctx, data);
            theme::setup_style(&ctx);
            let all = [Lang::Uk, Lang::En].into_iter().flat_map(|l| Page::ALL.map(|p| (l, p)));
            for (l, page) in all {
                let mut app = App::with(l, page, demo_hub(), Some(0));
                app.hub.devices[0].found = demo_found();
                one_row(&bar_texts(&ctx, &mut app, 1152.0), l, font);
            }
        }
    }

    /// The bar's tabs in `l` are on one row (`bar_texts`), with `font`.
    fn one_row(texts: &[(String, egui::Pos2)], l: Lang, font: &str) {
        let tab = |pg: &Page| {
            // A tab on a second row is lower than the bar's texts taken.
            texts.iter().find(|t| t.0 == pg.title(l)).expect("a tab in the bar").1.y
        };
        let ys: Vec<f32> = Page::ALL.iter().map(tab).collect();
        let (lo, hi) = ys.iter().fold((f32::MAX, f32::MIN), |(a, b), &y| (a.min(y), b.max(y)));
        assert!(hi - lo < 4.0, "{font}, {l:?}: the tabs are on more than one row: {ys:?}");
    }
}
