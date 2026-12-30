//! The icon in the system tray, when it is switched on (the Devices page): its tooltip tells each
//! connected battery's charge and which way the current goes, its menu opens the window and quits.
//! On Windows a minimized window hides there; the hub goes on in `App::logic`.

use super::i18n::Lang;
use super::model::{self, Flow};
use super::{devices, icon};
use eframe::egui;
use jkpulse::hub::{Device, Hub, LinkState};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Whether a minimized window hides, leaving the icon alone. Not on Linux: Wayland hides no
/// window, and a desktop without a tray would leave no way back to it. Not on macOS: eframe does
/// not tell there that the window was minimized.
pub const HIDES: bool = cfg!(windows);

/// Windows cuts a tooltip at 128 UTF-16 units, its end mark among them.
const LONGEST: usize = 127;

/// What was asked for at the icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Open,
    Quit,
}

/// Whether the window is to be hidden now: `can` is `HIDES`.
pub fn hides(can: bool, icon: bool, minimized: bool, hidden: bool) -> bool {
    can && icon && minimized && !hidden
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `s` in at most `max` units, "…" at its end when something is left out.
fn cut(s: &str, max: usize) -> String {
    if units(s) <= max {
        return s.into();
    }
    let mut left = max - 1;
    let fits = |c: &char| match left.checked_sub(c.len_utf16()) {
        Some(n) => {
            left = n;
            true
        }
        None => false,
    };
    s.chars().take_while(fits).chain(['…']).collect()
}

/// `lines` in one tooltip: whole lines while they fit, "…" for the rest.
fn fit(lines: &[String]) -> String {
    let all = lines.join("\n");
    if units(&all) <= LONGEST {
        return all;
    }
    // Room for "\n…" is kept.
    let mut out = cut(&lines[0], LONGEST - 2);
    for line in &lines[1..] {
        if units(&out) + 1 + units(line) > LONGEST - 2 {
            break;
        }
        out += "\n";
        out += line;
    }
    out + "\n…"
}

/// A device in a line. A number only from fresh readings: old ones would look like live ones.
fn line(l: Lang, name: &str, d: &Device) -> String {
    let words = match d.state {
        LinkState::Ready => match d.telemetry.as_ref().filter(|_| d.fresh()) {
            Some(t) => {
                let flow = model::flow(t).map(|f| match f {
                    Flow::Charging => l.t("charging", "заряджається").to_string(),
                    Flow::Discharging => l.t("discharging", "розряджається").into(),
                    Flow::Idle => l.t("idle", "спокій").into(),
                });
                let soc = model::sent(t, "soc").map(|p| format!("{p:.0} %"));
                let told: Vec<String> = flow.into_iter().chain(soc).collect();
                match told.is_empty() {
                    true => l.t("connected", "підключено").into(),
                    false => told.join(", "),
                }
            }
            None => l.t("waiting for new data", "чекаю на нові дані").into(),
        },
        LinkState::Connecting | LinkState::Handshake => l.t("connecting…", "підключаюся…").into(),
        LinkState::Lost { .. } if d.connect_error.is_some() => {
            l.t("not connected", "не підключено").into()
        }
        LinkState::Lost { .. } => l.t("link lost", "зв'язок втрачено").into(),
        LinkState::Off => l.t("disconnected", "відключено").into(),
    };
    let mark = if model::faults(d).is_empty() { "" } else { "⚠ " };
    format!("{mark}{name}: {words}")
}

/// The tooltip: a line for each battery that is not off, those with a fault first.
pub fn hint(l: Lang, hub: &Hub) -> String {
    let names = devices::names(l, hub);
    let on = |(d, _): &(&Device, &String)| !d.forgotten && d.state != LinkState::Off;
    let mut on: Vec<_> = hub.devices.iter().zip(&names).filter(on).collect();
    on.sort_by_key(|(d, _)| model::faults(d).is_empty());
    let lines: Vec<String> = on.into_iter().map(|(d, name)| line(l, name, d)).collect();
    if lines.is_empty() {
        let none = l.t("JK Pulse: no battery connected", "JK Pulse: батарею не підключено");
        return none.into();
    }
    fit(&lines)
}

/// The picture with a red disc in its lower right quarter: a battery has a fault.
fn marked(mut rgba: Vec<u8>, w: u32, h: u32) -> Vec<u8> {
    let r = w.min(h) as f32 / 4.0;
    let (cx, cy) = (w as f32 - r, h as f32 - r);
    for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        if (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) <= r {
            px.copy_from_slice(&[0xD9, 0x2D, 0x20, 0xFF]);
        }
    }
    rgba
}

fn picture(fault: bool) -> Option<Icon> {
    let i = icon();
    let rgba = if fault { marked(i.rgba, i.width, i.height) } else { i.rgba };
    Icon::from_rgba(rgba, i.width, i.height).ok()
}

fn labels(l: Lang) -> [&'static str; 2] {
    [l.t("Open", "Відкрити"), l.t("Quit", "Вийти")]
}

pub struct Tray {
    icon: TrayIcon,
    items: [MenuItem; 2],
    asks: Receiver<Ask>,
    /// What the icon shows now: only a change is sent to the system.
    told: (Lang, String, bool),
    shown: bool,
}

impl Tray {
    /// Puts the icon into the tray; `None` when the system refuses. Once in a run (`show` takes it
    /// away and back): the crates keep the first event handlers they are given.
    pub fn new(ctx: &egui::Context, l: Lang) -> Option<Tray> {
        let items = labels(l).map(|t| MenuItem::new(t, true, None));
        let menu = Menu::new();
        menu.append_items(&[&items[0], &items[1]]).ok()?;
        let icon = TrayIconBuilder::new()
            .with_icon(picture(false)?)
            .with_title("JK Pulse")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .ok()?;
        let (tx, asks) = channel();
        // A hidden window sleeps: each ask wakes it.
        let send = |tx: &Sender<Ask>, ctx: &egui::Context, a: Ask| {
            let _ = tx.send(a);
            ctx.request_repaint();
        };
        let (t, c) = (tx.clone(), ctx.clone());
        TrayIconEvent::set_event_handler(Some(move |e| {
            // Not every event: the mouse's moves come in floods.
            let up = (MouseButton::Left, MouseButtonState::Up);
            let TrayIconEvent::Click { button, button_state, .. } = e else { return };
            if (button, button_state) == up {
                send(&t, &c, Ask::Open);
            }
        }));
        let (quit, c) = (items[1].id().clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            send(&tx, &c, if e.id == quit { Ask::Quit } else { Ask::Open });
        })));
        Some(Tray { icon, items, asks, told: (l, String::new(), false), shown: true })
    }

    pub fn ask(&self) -> Option<Ask> {
        self.asks.try_recv().ok()
    }

    /// Takes the icon away or puts it back.
    pub fn show(&mut self, on: bool) {
        if self.shown != on {
            self.shown = on;
            let _ = self.icon.set_visible(on);
        }
    }

    /// The tooltip, the menu's language and the mark of a fault, each when it changed.
    pub fn tell(&mut self, l: Lang, hint: String, fault: bool) {
        if self.told.0 != l {
            self.items.iter().zip(labels(l)).for_each(|(i, t)| i.set_text(t));
        }
        if self.told.1 != hint {
            let _ = self.icon.set_tooltip(Some(&hint));
        }
        if self.told.2 != fault {
            let _ = self.icon.set_icon(picture(fault));
        }
        self.told = (l, hint, fault);
    }
}

// The demo hub is in debug builds only.
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::gui::testing::*;

    fn with(raw: [u8; 300]) -> Hub {
        let mut hub = demo_hub();
        hub.devices[0].telemetry = Some(raw.into());
        hub
    }

    #[test]
    fn a_line_tells_the_flow_and_the_charge() {
        let raw = |ma: i32| {
            let mut t = *TELEMETRY;
            poke(&mut t, "pack_current", &ma.to_le_bytes());
            poke(&mut t, "soc", &[76]);
            t
        };
        for (ma, en, uk) in [
            (5000, "charging", "заряджається"),
            (-5000, "discharging", "розряджається"),
            (0, "idle", "спокій"),
        ] {
            let hub = with(raw(ma));
            assert_eq!(hint(Lang::En, &hub), format!("JK-TEST: {en}, 76 %"));
            assert_eq!(hint(Lang::Uk, &hub), format!("JK-TEST: {uk}, 76 %"));
        }
        assert_eq!(hint(Lang::En, &demo_hub2()).lines().count(), 2);
        // A balancer sends no charge: none is made up.
        let all = hint(Lang::En, &balancer_hub());
        assert!(!all.contains('%') && !all.contains("0"), "{all}");
    }

    /// Readings that are not live give no number; a device that is off no line.
    #[test]
    fn old_readings_are_not_told() {
        let mut hub = demo_hub();
        let lost = || LinkState::Lost { reason: "x".into(), retry_at: Instant::now() };
        hub.devices[0].telemetry_at = Some(Came::ago(Duration::from_secs(60)));
        assert_eq!(hint(Lang::En, &hub), "JK-TEST: waiting for new data");
        hub.devices[0].state = lost();
        assert_eq!(hint(Lang::Uk, &hub), "JK-TEST: зв'язок втрачено");
        hub.devices[0].connect_error =
            Some(jkpulse::hub::ConnectError { reason: "x".into(), lasting: false });
        assert_eq!(hint(Lang::En, &hub), "JK-TEST: not connected");
        hub.devices[0].state = LinkState::Handshake;
        assert_eq!(hint(Lang::En, &hub), "JK-TEST: connecting…");
        hub.devices[0].state = LinkState::Off;
        assert_eq!(hint(Lang::En, &hub), "JK Pulse: no battery connected");
        assert_eq!(hint(Lang::Uk, &hub), "JK Pulse: батарею не підключено");
    }

    #[test]
    fn a_fault_goes_first() {
        let mut app = App::with(Lang::En, Page::Overview, demo_hub2(), Some(0));
        alarm(&mut app, 1, "alarms", 1);
        let all = hint(Lang::En, &app.hub);
        assert!(all.starts_with("⚠ JK-TEST-2: ") && all.contains("\nJK-TEST: "), "{all}");
    }

    #[test]
    fn a_tooltip_fits() {
        let one = |i| format!("Батарея {i}: розряджається, 76 %");
        let many: Vec<String> = (0..9).map(one).collect();
        let all = fit(&many);
        assert!(units(&all) <= LONGEST && all.ends_with("76 %\n…"), "{all}");
        for c in ["Ї", "🔋"] {
            let all = fit(&[c.repeat(200), "JK-TEST".into()]);
            assert!(units(&all) <= LONGEST && all.ends_with("…\n…"), "{all}");
        }
        let exact = vec!["a".repeat(LONGEST)];
        assert_eq!(fit(&exact), exact[0]);
        assert!(units(&fit(&["a".repeat(LONGEST + 1)])) <= LONGEST);
    }

    #[test]
    fn hides_only_a_minimized_window_with_an_icon() {
        assert!(hides(true, true, true, false));
        assert!(!hides(false, true, true, false), "a system where it cannot come back");
        assert!(!hides(true, false, true, false), "no icon");
        assert!(!hides(true, true, false, false), "not minimized");
        assert!(!hides(true, true, true, true), "hidden already");
    }

    #[test]
    fn the_mark_is_in_the_lower_right_quarter() {
        let new = marked(vec![7; 16 * 16 * 4], 16, 16);
        let red: Vec<usize> = (0..256).filter(|i| new[i * 4] != 7).collect();
        assert!(red.len() > 30 && red.iter().all(|i| i % 16 >= 8 && i / 16 >= 8), "{red:?}");
    }
}
