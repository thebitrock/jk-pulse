//! The window (egui): the top bar, the pages, the devices of the hub. The window never waits on
//! Bluetooth: the hub's threads connect and talk, the window only polls what they brought.

mod cells;
mod i18n;
mod model;
mod overview;
mod status;
mod theme;

use eframe::egui::{
    self, Align, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, UiBuilder, pos2, vec2,
};
use i18n::Lang;
use jkble::hub::{Device, Hub, LinkState};
use std::sync::Arc;
use std::time::{Duration, Instant};
use theme::{Pal, bold, note, tab};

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

struct App {
    lang: Lang,
    page: Page,
    hub: Hub,
    /// The device the pages show: an index into `hub.devices` (indices never move).
    cur: Option<usize>,
    /// `JKBLE_SHOTS`' folder.
    #[cfg(debug_assertions)]
    shots: Option<std::path::PathBuf>,
    /// Scroll the page to its top (`Min`), middle or end (`Max`) once (`JKBLE_SHOTS`).
    #[cfg(debug_assertions)]
    scroll: Option<Align>,
}

/// Opens the window and returns when it is closed.
pub fn run() {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("jkble")
            .with_app_id("jkble")
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    let r = eframe::run_native(
        "jkble",
        opts,
        Box::new(|cc| {
            theme::setup_fonts(&cc.egui_ctx);
            theme::setup_style(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    );
    if let Err(e) = r {
        eprintln!("cannot open the window: {e}\nThe command line works without it: jkble --help");
        std::process::exit(1);
    }
}

impl App {
    fn new() -> App {
        #[cfg(debug_assertions)]
        if let Some(dir) = std::env::var_os("JKBLE_SHOTS") {
            let (lang, page, hub) = (Lang::Uk, Page::Overview, demo_hub());
            let shots = Some(dir.into());
            return App { lang, page, hub, cur: Some(0), shots, scroll: None };
        }
        App {
            lang: Lang::from_env(),
            page: Page::Devices,
            // Opens a link only when a device is connected; nothing scans or connects by itself.
            hub: Hub::new(Arc::new(jkble::bt::open)),
            cur: None,
            #[cfg(debug_assertions)]
            shots: None,
            #[cfg(debug_assertions)]
            scroll: None,
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, p: Pal) {
        let l = self.lang;
        let margin = Margin { left: 24, right: 24, top: 12, bottom: 12 };
        Frame::new().inner_margin(margin).show(ui, |ui| {
            ui.horizontal(|ui| {
                // The row's height first, so the right side centres on the tabs.
                ui.set_min_height(34.0);
                // Right to left first, so a narrow window wraps the tabs instead of overlapping.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (x, name) in [(Lang::En, "Eng"), (Lang::Uk, "Укр")] {
                        if tab(ui, p, name, self.lang == x, 13.0, 22.0) {
                            self.lang = x;
                        }
                    }
                    if let Some(d) = self.cur.and_then(|i| self.hub.devices.get(i)) {
                        ui.add_space(14.0);
                        link(ui, p, l, d);
                    }
                    ui.add_space(18.0);
                    let left = Layout::left_to_right(Align::Center).with_main_wrap(true);
                    ui.with_layout(left, |ui| {
                        let name = RichText::new("jkble").size(17.0).family(bold()).color(p.text);
                        ui.add_sized(vec2(56.0, 34.0), egui::Label::new(name));
                        ui.add_space(18.0);
                        for pg in Page::ALL {
                            if tab(ui, p, pg.title(l), self.page == pg, 14.5, 34.0) {
                                self.page = pg;
                            }
                        }
                    });
                });
            });
        });
    }

    fn page(&mut self, ui: &mut egui::Ui, p: Pal) {
        let l = self.lang;
        if !matches!(self.page, Page::Overview | Page::Cells | Page::Status) {
            // Each page comes with its task; until then "…".
            return note(ui, p, "…", 14.5);
        }
        let Some(d) = self.cur.and_then(|i| self.hub.devices.get(i)) else {
            let none = l.t(
                "No device: connect one on the Devices page.",
                "Немає пристрою: підключіть його на сторінці «Пристрої».",
            );
            return note(ui, p, none, 14.5);
        };
        // A page shows only frames the device sent: never a placeholder.
        let (t, s) = (d.telemetry.as_deref(), d.settings.as_deref());
        if let (Some(at), true) = (d.telemetry_at, d.state != LinkState::Ready) {
            stale(ui, p, l, &d.state, at.elapsed());
        }
        match (self.page, t, s) {
            (Page::Overview, Some(t), Some(s)) => {
                if overview::show(ui, p, l, t, s, d.info.as_deref()) {
                    self.page = Page::Cells;
                }
            }
            (Page::Cells, Some(t), _) => cells::show(ui, p, l, t),
            (Page::Status, Some(t), _) => status::show(ui, p, l, t),
            _ => note(ui, p, l.t("Waiting for the first readings…", "Чекаю на перші дані…"), 14.5),
        }
    }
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
    let fill = Frame::new().fill(p.warn_bg).corner_radius(8).inner_margin(Margin::symmetric(10, 6));
    fill.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).size(13.5).color(p.warn));
    });
    ui.add_space(theme::GAP);
    ui.ctx().request_repaint_after(Duration::from_secs(1));
}

/// The current device in the top bar, added right to left: RSSI, name, the link's dot (its
/// state in words on hover).
fn link(ui: &mut egui::Ui, p: Pal, l: Lang, d: &Device) {
    if let Some(r) = d.found.rssi {
        let rssi = format!("{r} {}", l.t("dBm", "дБм")).replace('-', "\u{2212}");
        ui.label(RichText::new(rssi).size(13.0).color(p.muted));
    }
    ui.label(RichText::new(&d.found.name).size(14.0).family(bold()).color(p.text));
    let (dot, words) = match d.state {
        LinkState::Ready => (p.green, l.t("Connected", "Підключено")),
        LinkState::Connecting | LinkState::Handshake => (p.warn, l.t("Connecting", "Підключення")),
        LinkState::Lost { .. } => {
            (p.muted, l.t("Link lost, reconnecting", "Зв'язок втрачено, перепідключення"))
        }
        LinkState::Off => (p.muted, l.t("Disconnected", "Відключено")),
    };
    let (r, resp) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, dot);
    resp.on_hover_text(words);
}

impl eframe::App for App {
    /// Before every `ui`, and alone while the window is hidden or minimized (eframe runs no
    /// `ui` then): the hub is taken in either way, so its channels do not grow and CSV rows
    /// are written as the frames come.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.hub.poll(Instant::now());
        if self.hub.devices.iter().any(|d| d.state != LinkState::Off) {
            ctx.request_repaint_after(REPAINT);
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        #[cfg(debug_assertions)]
        self.shots(&ctx);
        let p = theme::pal(&ctx);
        Frame::new().fill(p.bg).show(root, |ui| {
            ui.set_min_size(ui.available_size());
            self.top_bar(ui, p);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.border));
            // Each page keeps its own scroll position.
            egui::ScrollArea::vertical().id_salt(self.page).show(ui, |ui| {
                // The page's bounds from the visible area: 48 px from the sides, 1180 at most.
                let clip = ui.clip_rect();
                let left = clip.left() + theme::SIDE;
                let right = (clip.right() - theme::SIDE).min(left + theme::MAX_W);
                let top = ui.cursor().top() + 22.0;
                let rect = Rect::from_min_max(pos2(left, top), pos2(right, f32::INFINITY));
                let b = UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min));
                let r = ui.scope_builder(b, |ui| self.page(ui, p)).response.rect;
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
    }
}

/// The V19.30 test vectors (dummy name and passcodes).
#[cfg(debug_assertions)]
const INFO: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-info.bin");
#[cfg(debug_assertions)]
const SETTINGS: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-settings.bin");
#[cfg(debug_assertions)]
const TELEMETRY: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-telemetry.bin");

/// One Ready device whose frames are the test vectors, no thread: what `JKBLE_SHOTS` shows.
#[cfg(debug_assertions)]
fn demo_hub() -> Hub {
    use jkble::bt::Found;
    use jkble::fields::{Value, field};
    let name = match field("bt_name").map(|f| f.read(INFO)) {
        Some(Value::Text(t)) => t,
        _ => "JK-TEST".into(),
    };
    let found = Found { name, id: "demo".into(), rssi: Some(-85), random: false };
    Hub::demo(found, (*SETTINGS).into(), (*TELEMETRY).into(), (*INFO).into())
}

/// `key`'s bytes of a frame replaced by `le`.
#[cfg(debug_assertions)]
fn poke(f: &mut [u8; 300], key: &str, le: &[u8]) {
    let k = jkble::fields::field(key).unwrap_or_else(|| panic!("no field {key}"));
    let b = jkble::fields::byte(k.block, k.addr);
    f[b..b + le.len()].copy_from_slice(le);
}

/// The telemetry vector with the states it does not show (its type byte kept): 12.5 A of
/// charging in absorption, the highest cell (#8) balanced at 420 mA, cell 3's lead alarm at
/// 180 mΩ, alarm bits 0 (a fault: the balance wire) and 4 (a state: fully charged, its
/// countdown at 30 s), the discharge MOSFET closed and sensor T3 absent.
#[cfg(debug_assertions)]
fn busy_telemetry() -> [u8; 300] {
    let mut t = *TELEMETRY;
    poke(&mut t, "discharge_mos_on", &[0]);
    poke(&mut t, "temperature_3", &(-2000i16).to_le_bytes());
    poke(&mut t, "pack_current", &12_500i32.to_le_bytes());
    poke(&mut t, "pack_power", &665_363u32.to_le_bytes());
    poke(&mut t, "charge_stage", &[1]);
    poke(&mut t, "balance_state", &[1]);
    poke(&mut t, "balance_current", &420i16.to_le_bytes());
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

/// What a shot's device sends.
#[cfg(debug_assertions)]
#[derive(Clone, Copy, PartialEq)]
enum Data {
    /// The telemetry vector.
    Vector,
    /// `busy_telemetry`.
    Busy,
    /// `drain_telemetry`, the link lost 42 s after it.
    Stale,
}

/// One screenshot of `JKBLE_SHOTS`.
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
}

/// Every page in light and dark and both languages (`<page>-<theme>-<lang>`); the bar with no
/// device (`empty-…`); the busy telemetry on the three readout pages (`busy-…`); the stale
/// discharging one (`stale-…`); the same at the minimum size (`min-…`, the Status page also at
/// its middle and end).
#[cfg(debug_assertions)]
fn shot_list() -> Vec<Shot> {
    use egui::Theme::{Dark, Light};
    use Data::{Busy, Stale, Vector};
    let shot = |prefix: &str, page: Page, theme, lang, data, at, small| {
        let t = if theme == Light { "light" } else { "dark" };
        let l = if lang == Lang::Uk { "uk" } else { "en" };
        let pg = page.title(Lang::En).to_lowercase();
        let name = format!("{prefix}{pg}-{t}-{l}");
        Shot { name, page, theme, lang, device: true, data, at, small }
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
    for lang in [Lang::Uk, Lang::En] {
        for page in readouts {
            v.push(shot("min-", page, Light, lang, Busy, Align::Min, true));
        }
        v.push(shot("min-stale-", Page::Overview, Light, lang, Stale, Align::Min, true));
        v.push(shot("min-middle-", Page::Status, Light, lang, Busy, Align::Center, true));
        v.push(shot("min-bottom-", Page::Status, Light, lang, Busy, Align::Max, true));
    }
    v
}

/// Debug builds only: `JKBLE_SHOTS=<dir>` takes the shots of `shot_list` (a PPM each), then
/// closes.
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
        let Some(s) = shot_list().into_iter().nth(k) else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        if t == 0 {
            (self.page, self.lang, self.cur) = (s.page, s.lang, s.device.then_some(0));
            self.scroll = Some(s.at);
            let tel = match s.data {
                Data::Vector => *TELEMETRY,
                Data::Busy => busy_telemetry(),
                Data::Stale => drain_telemetry(),
            };
            let d = &mut self.hub.devices[0];
            (d.telemetry, d.telemetry_at) = (Some(tel.into()), Some(Instant::now()));
            d.state = LinkState::Ready;
            if s.data == Data::Stale {
                d.telemetry_at = Instant::now().checked_sub(Duration::from_secs(42));
                let (reason, retry_at) = ("demo".into(), Instant::now() + Duration::from_secs(9));
                d.state = LinkState::Lost { reason, retry_at };
            }
            ctx.set_theme(s.theme);
            if s.small {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(900.0, 600.0)));
            }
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
        let mut app = App {
            lang: Lang::En,
            page: Page::Devices,
            hub: demo_hub(),
            cur: Some(0),
            shots: None,
            scroll: None,
        };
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
        let mut app = App {
            lang: Lang::En,
            page: Page::Overview,
            hub: demo_hub(),
            cur: Some(0),
            shots: None,
            scroll: None,
        };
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
}
