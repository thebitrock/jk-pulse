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
mod service;
mod settings;
#[cfg(debug_assertions)]
mod shots;
mod status;
#[cfg(all(test, debug_assertions))]
mod testing;
mod theme;

use bar::{link_words, rssi, signal};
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
            _ => waiting(ui, p, l),
        }
    }
}

/// What a page says before the first frames.
fn waiting(ui: &mut egui::Ui, p: Pal, l: Lang) {
    note(ui, p, l.t("Waiting for the first readings…", "Чекаю на перші дані…"), 14.5);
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
}
