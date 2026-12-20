//! The window (egui): the top bar, the pages, the devices of the hub. The window never waits on
//! Bluetooth: the hub's threads connect and talk, the window only polls what they brought.

mod i18n;
#[allow(dead_code)] // until the Overview, Cells and Status pages use it
mod model;
mod theme;

use eframe::egui::{
    self, Align, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, UiBuilder, pos2, vec2,
};
use i18n::Lang;
use jkble::hub::{Device, Hub, LinkState};
use std::sync::Arc;
use std::time::{Duration, Instant};
use theme::{Pal, bold, tab};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
            return App { lang, page, hub, cur: Some(0), shots: Some(dir.into()) };
        }
        App {
            lang: Lang::from_env(),
            page: Page::Devices,
            // Opens a link only when a device is connected; nothing scans or connects by itself.
            hub: Hub::new(Arc::new(jkble::bt::open)),
            cur: None,
            #[cfg(debug_assertions)]
            shots: None,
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
        // Each page comes with its task; until then "…".
        ui.label(RichText::new("…").size(14.5).color(p.muted));
    }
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
            egui::ScrollArea::vertical().show(ui, |ui| {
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
            });
        });
    }
}

/// One Ready device whose frames are the V19.30 test vectors (dummy name and passcodes), no
/// thread: what `JKBLE_SHOTS` shows.
#[cfg(debug_assertions)]
fn demo_hub() -> Hub {
    use jkble::bt::Found;
    use jkble::fields::{Value, field};
    let info = *include_bytes!("../../tests/vectors/v19.30-info.bin");
    let settings = *include_bytes!("../../tests/vectors/v19.30-settings.bin");
    let telemetry = *include_bytes!("../../tests/vectors/v19.30-telemetry.bin");
    let name = match field("bt_name").map(|f| f.read(&info)) {
        Some(Value::Text(t)) => t,
        _ => "JK-TEST".into(),
    };
    let found = Found { name, id: "demo".into(), rssi: Some(-85), random: false };
    Hub::demo(found, settings.into(), telemetry.into(), info.into())
}

/// Debug builds only: `JKBLE_SHOTS=<dir>` walks every page in light and dark and in both
/// languages (`<page>-<theme>-<lang>.ppm`), then the bar with no device (`empty-light-uk`) and
/// the minimum size (`min-light-uk`); saves a PPM of each, then closes.
#[cfg(debug_assertions)]
impl App {
    fn shots(&mut self, ctx: &egui::Context) {
        use egui::Theme;
        let Some(dir) = self.shots.clone() else { return };
        // Frames per shot: set the state, let it settle, take it.
        const N: u64 = 20;
        let all = Page::ALL.len();
        let (empty, min) = (4 * all, 4 * all + 1);
        let f = ctx.cumulative_frame_nr();
        let (k, t) = ((f / N) as usize, f % N);
        ctx.request_repaint();
        if f == 0 {
            // What a plain start shows, before the walk sets its own.
            eprintln!("theme at start: {:?}", ctx.options(|o| o.theme_preference));
        }
        if k > min {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let (page, theme, lang) = match k {
            _ if k == empty => (Page::Devices, Theme::Light, Lang::Uk),
            _ if k == min => (Page::Overview, Theme::Light, Lang::Uk),
            _ => {
                let theme = if k < 2 * all { Theme::Light } else { Theme::Dark };
                (Page::ALL[k % all], theme, if (k / all) % 2 == 0 { Lang::Uk } else { Lang::En })
            }
        };
        if t == 0 {
            (self.page, self.lang, self.cur) = (page, lang, (k != empty).then_some(0));
            ctx.set_theme(theme);
            if k == min {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(900.0, 600.0)));
            }
        }
        if t == 15 {
            let name = match k {
                _ if k == empty => "empty".to_string(),
                _ if k == min => "min".to_string(),
                _ => page.title(Lang::En).to_lowercase(),
            };
            let theme = if theme == Theme::Light { "light" } else { "dark" };
            let lang = if lang == Lang::Uk { "uk" } else { "en" };
            let path = dir.join(format!("{name}-{theme}-{lang}.ppm"));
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
        };
        assert_eq!(repaints(&mut app), vec![REPAINT]);
        app.hub.disconnect(0);
        assert_eq!(repaints(&mut app), vec![]);
    }
}
