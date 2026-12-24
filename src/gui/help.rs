//! The «i» after a field's or a command's label: a click opens its help (`jkpulse::help`) in a
//! popup by the label, the text and under it the facts line in small type; a click outside or
//! Esc closes it. The popup is the key's own (`id`): one open at a time, closed when its «i» is
//! no longer drawn (another page).

use super::i18n::Lang;
use super::theme::{self, Pal};
use eframe::egui::{
    self, Align2, FontFamily, FontId, Frame, Margin, Popup, PopupCloseBehavior, Rect, Response,
    RichText, Sense, Stroke, pos2, vec2,
};
use super::settings::label;
use jkpulse::fields::{command, field};
use jkpulse::help::{facts_for, help, read_text};

/// The «i»'s circle: no taller than a 14.5 px label's line, so no card row grows by it.
pub(super) const SIZE: f32 = 14.0;
/// The popup's text width.
const WIDTH: f32 = 380.0;

/// The popup of `key`'s help (a shot opens it by this).
pub fn id(key: &str) -> egui::Id {
    egui::Id::unique(("jkpulse-help", key))
}

/// Whether the popups drawn from now on tell of the write, its range, code and register (they do
/// until told otherwise): not on a BMS JK Pulse only reads, where they are another protocol's.
pub fn writes(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("jkpulse-help-writes"), on));
}

/// The «i» of `key`, the next widget of `ui`'s layout; nothing for a key without help.
pub fn button(ui: &mut egui::Ui, p: Pal, l: Lang, key: &str) {
    if help(key).is_some() {
        let (rect, r) = ui.allocate_exact_size(vec2(SIZE, SIZE), Sense::click());
        draw(ui, p, l, key, rect, r);
    }
}

/// The «i» of `key` right of `label` (a small label's response, in a layout that is not
/// justified: its rect is its text's), centred on it and taking no room in the layout: the
/// label's line keeps its height (a horizontal row would raise it to egui's 18 px interact
/// height).
pub fn beside(ui: &mut egui::Ui, p: Pal, l: Lang, key: &str, label: &Response) {
    if help(key).is_some() {
        let x = label.rect.right() + ui.spacing().item_spacing.x + SIZE / 2.0;
        let rect = Rect::from_center_size(pos2(x, label.rect.center().y), vec2(SIZE, SIZE));
        let r = ui.interact(rect, id(key).with("i"), Sense::click());
        draw(ui, p, l, key, rect, r);
    }
}

/// What a screen reader says for `key`'s «i»: "More: " and the field's or command's label.
fn spoken(l: Lang, key: &str) -> String {
    let name = match (field(key), command(key)) {
        (Some(f), _) => label(l, f),
        (_, Some(c)) => l.t(c.label.0, c.label.1).into(),
        _ => String::new(),
    };
    format!("{}: {name}", l.t("More", "Докладніше"))
}

/// The «i» in `rect` with its response `r`, and its popup. Hover: «Докладніше» / "More"; its
/// accessible name says which field (`spoken`).
fn draw(ui: &mut egui::Ui, p: Pal, l: Lang, key: &str, rect: Rect, r: Response) {
    let Some(h) = help(key) else { return };
    let more = l.t("More", "Докладніше");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, spoken(l, key)));
    let open = Popup::is_id_open(ui.ctx(), id(key));
    let fg = if open || r.hovered() || r.has_focus() { p.accent } else { p.muted };
    let g = ui.painter();
    let line = theme::edge(&r, p.accent, fg, Stroke::new(1.0, fg));
    g.circle_stroke(rect.center(), (SIZE - line.width) / 2.0, line);
    let font = FontId::new(10.5, theme::bold());
    g.text(rect.center(), Align2::CENTER_CENTER, "i", font, fg);
    let r = r.on_hover_text(more);
    let frame = Frame::popup(ui.style())
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(theme::R_BUTTON)
        .inner_margin(Margin::same(12));
    Popup::from_toggle_button_response(&r)
        .id(id(key))
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .frame(frame)
        .width(WIDTH)
        .show(|ui| {
            ui.set_max_width(WIDTH);
            let writes = ui.data(|d| d.get_temp(egui::Id::unique("jkpulse-help-writes")));
            let (uk, writes) = (l == Lang::Uk, writes.unwrap_or(true));
            let whole = || l.t(h.text.0, h.text.1).to_string();
            let text = read_text(key, uk).filter(|_| !writes).unwrap_or_else(whole);
            ui.add(egui::Label::new(RichText::new(text).size(14.0).color(p.text)).wrap());
            if let Some(line) = facts_for(key, uk, writes) {
                ui.add_space(6.0);
                let small = RichText::new(line).size(12.0).family(FontFamily::Proportional);
                ui.add(egui::Label::new(small.color(p.muted)).wrap());
            }
        });
}

/// A row of a card (`theme::row`) whose label is field or command `key`'s: the «i» after it.
pub fn row(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    label: &str,
    key: &str,
    last: bool,
    right: impl FnOnce(&mut egui::Ui),
) {
    theme::row_after(ui, p, label, last, |ui| button(ui, p, l, key), right);
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkpulse::help::facts;
    use egui::{Event, Key, PointerButton, Pos2, Rect, pos2};

    const LABEL: &str = "Cell OVP (over-voltage protection)";

    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        theme::setup_style(&ctx);
        ctx.set_theme(egui::Theme::Light);
        ctx
    }

    /// One frame of a card row with `key`'s «i` (or none), `events` given: the row's height,
    /// the «i»'s rect and the texts drawn (the popup's among them).
    fn frame(
        ctx: &egui::Context,
        key: Option<&str>,
        events: Vec<Event>,
    ) -> (f32, Option<Rect>, Vec<String>) {
        let screen = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0)));
        let input = egui::RawInput { screen_rect: screen, events, ..Default::default() };
        let mut height = 0.0;
        let mut out = ctx.run_ui(input, |ui| {
            let p = theme::light();
            let top = ui.cursor().top();
            let right = |ui: &mut egui::Ui| {
                theme::value(ui, p, "3.600 V");
            };
            match key {
                Some(k) => row(ui, p, Lang::En, LABEL, k, true, right),
                None => theme::row(ui, p, LABEL, true, right),
            }
            height = ui.cursor().top() - top;
        });
        out.textures_delta.clear(); // no painter takes them
        let mut texts = Vec::new();
        let mut circle = None;
        for s in &out.shapes {
            match &s.shape {
                egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
                egui::Shape::Circle(c) if c.radius < SIZE => {
                    circle = Some(Rect::from_center_size(c.center, vec2(SIZE, SIZE)));
                }
                _ => {}
            }
        }
        (height, circle, texts)
    }

    /// One frame of a card row per key of `keys` (none: an empty frame), `events` given: the
    /// «i»s' centres, top to bottom. The first row's label is long, the others' short (the key):
    /// their «i»s are left of a popup that opens under the first one.
    fn rows(ctx: &egui::Context, keys: &[&str], events: Vec<Event>) -> Vec<Pos2> {
        let screen = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0)));
        let input = egui::RawInput { screen_rect: screen, events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let p = theme::light();
            for (n, k) in keys.iter().enumerate() {
                let label = if n == 0 { LABEL } else { k };
                row(ui, p, Lang::En, label, k, n + 1 == keys.len(), |ui| {
                    theme::value(ui, p, "3.600 V");
                });
            }
        });
        out.textures_delta.clear();
        let circle = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Circle(c) if c.radius < SIZE => Some(c.center),
            _ => None,
        };
        out.shapes.iter().filter_map(circle).collect()
    }

    fn key(key: Key) -> Event {
        let modifiers = Default::default();
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    fn click(at: Pos2) -> Vec<Vec<Event>> {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        vec![vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)]]
    }

    /// The «i» changes no row's height: a card row's (`button` after the label), nor the
    /// small labels of the Overview's readings and the Cells tiles (`beside`, no room taken).
    #[test]
    fn the_i_keeps_the_row_height() {
        let ctx = ctx();
        let (plain, ..) = frame(&ctx, None, vec![]);
        let (with, circle, _) = frame(&ctx, Some("cell_ovp"), vec![]);
        assert!(circle.is_some(), "the «i» is drawn");
        assert_eq!(with, plain);
        // A reading: its 13 px name and the value below, as two plain labels, against
        // `big_value` with the «i» beside the name.
        let p = theme::light();
        let reading = |i: bool| {
            let (mut h, mut name, mut circle) = (0.0, Rect::NOTHING, None);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let top = ui.cursor().top();
                if i {
                    theme::big_value(ui, p, "Spread", "2 mV", SIZE + 8.0, |ui, r| {
                        name = r.rect;
                        beside(ui, p, Lang::En, "cell_delta", r);
                    });
                } else {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Spread").size(13.0));
                        ui.label(RichText::new("2 mV").size(19.0).family(theme::bold()));
                    });
                }
                h = ui.cursor().top() - top;
            });
            out.textures_delta.clear();
            for s in &out.shapes {
                if let egui::Shape::Circle(c) = &s.shape {
                    circle = Some(c.center);
                }
            }
            (h, name, circle)
        };
        let ((h0, ..), (h1, name, circle)) = (reading(false), reading(true));
        assert_eq!(h1, h0, "the reading's height");
        let c = circle.expect("the «i» beside the name");
        assert!(c.x > name.right() && (c.y - name.center().y).abs() < 0.5, "{c:?} by {name:?}");
    }

    /// A click opens the popup with the text and the facts line; Esc closes it; a click
    /// outside closes it; a click on the «i» again closes it.
    #[test]
    fn the_popup_opens_and_closes() {
        let ctx = ctx();
        let key = "cell_ovp";
        let text = help(key).unwrap().text.0;
        let line = facts(key, false).unwrap();
        let (_, circle, texts) = frame(&ctx, Some(key), vec![]);
        assert!(!texts.iter().any(|t| t == text), "closed at first");
        let at = circle.expect("the «i»").center();
        let open = |ctx: &egui::Context| {
            let mut texts = vec![];
            for e in click(at) {
                texts = frame(ctx, Some(key), e).2;
            }
            // The popup's first frame is a sizing pass: the next one shows it.
            texts = frame(ctx, Some(key), vec![]).2.into_iter().chain(texts).collect();
            texts
        };
        let texts = open(&ctx);
        assert!(Popup::is_id_open(&ctx, id(key)));
        assert!(texts.iter().any(|t| t == text), "{texts:?}");
        assert!(texts.iter().any(|t| *t == line), "{texts:?}");
        // Esc.
        let esc = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        frame(&ctx, Some(key), vec![esc]);
        frame(&ctx, Some(key), vec![]);
        assert!(!Popup::is_id_open(&ctx, id(key)), "Esc closes it");
        // A click outside.
        open(&ctx);
        assert!(Popup::is_id_open(&ctx, id(key)));
        for e in click(pos2(850.0, 550.0)) {
            frame(&ctx, Some(key), e);
        }
        frame(&ctx, Some(key), vec![]);
        assert!(!Popup::is_id_open(&ctx, id(key)), "a click outside closes it");
        // The «i» again.
        open(&ctx);
        assert!(Popup::is_id_open(&ctx, id(key)));
        for e in click(at) {
            frame(&ctx, Some(key), e);
        }
        frame(&ctx, Some(key), vec![]);
        assert!(!Popup::is_id_open(&ctx, id(key)), "the «i» toggles it");
    }

    /// One popup at a time: a click on another «i» closes the first and opens its own.
    #[test]
    fn another_i_takes_over() {
        let ctx = ctx();
        let keys = ["cell_ovp", "cell_rcv"];
        let at = rows(&ctx, &keys, vec![]);
        for e in click(at[0]) {
            rows(&ctx, &keys, e);
        }
        rows(&ctx, &keys, vec![]);
        assert!(Popup::is_id_open(&ctx, id(keys[0])));
        for e in click(at[1]) {
            rows(&ctx, &keys, e);
        }
        rows(&ctx, &keys, vec![]);
        assert!(!Popup::is_id_open(&ctx, id(keys[0])), "the first closed");
        assert!(Popup::is_id_open(&ctx, id(keys[1])), "the second open");
    }

    /// A page drawn without the «i» (another page shown) closes its popup, no click needed.
    #[test]
    fn the_popup_closes_with_its_page() {
        let ctx = ctx();
        let at = rows(&ctx, &["cell_ovp"], vec![]);
        for e in click(at[0]) {
            rows(&ctx, &["cell_ovp"], e);
        }
        rows(&ctx, &["cell_ovp"], vec![]);
        assert!(Popup::is_id_open(&ctx, id("cell_ovp")));
        rows(&ctx, &[], vec![]);
        rows(&ctx, &[], vec![]);
        assert!(!Popup::is_id_open(&ctx, id("cell_ovp")));
    }

    /// From the keyboard: Tab to the «i», then Enter opens it (Space too).
    #[test]
    fn the_keyboard_opens_it() {
        for go in [Key::Enter, Key::Space] {
            let ctx = ctx();
            rows(&ctx, &["cell_ovp"], vec![]);
            rows(&ctx, &["cell_ovp"], vec![key(Key::Tab)]);
            rows(&ctx, &["cell_ovp"], vec![]);
            rows(&ctx, &["cell_ovp"], vec![key(go)]);
            rows(&ctx, &["cell_ovp"], vec![]);
            assert!(Popup::is_id_open(&ctx, id("cell_ovp")), "{go:?}");
        }
    }

    /// A screen reader hears which field an «i» is for.
    #[test]
    fn spoken_names_the_field() {
        assert_eq!(spoken(Lang::En, "cell_ovp"), "More: Cell OVP (over-voltage protection)");
        let wire = "Докладніше: Опір з'єднувального дроту 7";
        assert_eq!(spoken(Lang::Uk, "wire_resistance_07"), wire);
        assert_eq!(spoken(Lang::En, "restart"), "More: Restart the BMS");
    }

    /// A reading's long name stays whole; its «i» then goes by the value. A short name keeps it.
    #[test]
    fn a_long_reading_name_stays_whole() {
        let ctx = ctx();
        let p = theme::light();
        let long = "Current, limit 100 A";
        let whole = ctx.fonts_mut(|f| {
            let font = FontId::new(13.0, FontFamily::Proportional);
            f.layout_no_wrap(long.into(), font, egui::Color32::BLACK).size().x
        });
        // The name fits the column whole, the «i» and its gap do not.
        let column = whole + SIZE;
        let draw = |name: &str| {
            let (mut by, mut circle) = (Rect::NOTHING, None);
            let mut texts = vec![];
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.scope(|ui| {
                    ui.set_max_width(column);
                    theme::big_value(ui, p, name, "\u{2212}20.00 A", SIZE + 8.0, |ui, r| {
                        beside(ui, p, Lang::En, "pack_current", r);
                        by = r.rect;
                    });
                });
            });
            out.textures_delta.clear();
            for s in &out.shapes {
                match &s.shape {
                    egui::Shape::Circle(c) => circle = Some(c.center),
                    egui::Shape::Text(t) => texts.push(t.galley.text().to_string()),
                    _ => {}
                }
            }
            assert!(texts.iter().any(|t| t == name), "{name} drawn whole: {texts:?}");
            (by, circle.expect("the «i»"))
        };
        let (by, c) = draw(long);
        assert!(by.height() > 20.0, "by the value (19 px), not the name: {by:?}");
        assert!(c.x > by.right() && (c.y - by.center().y).abs() < 0.5);
        let (by, _) = draw("Power");
        assert!(by.height() < 20.0, "a short name keeps its «i»: {by:?}");
    }

    /// The hover says what the «i» is for.
    #[test]
    fn the_i_says_more_on_hover() {
        let ctx = ctx();
        ctx.all_styles_mut(|s| {
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
        });
        let (_, circle, _) = frame(&ctx, Some("cell_ovp"), vec![]);
        let at = circle.unwrap().center();
        let mut texts = vec![];
        for _ in 0..3 {
            texts = frame(&ctx, Some("cell_ovp"), vec![Event::PointerMoved(at)]).2;
        }
        assert!(texts.iter().any(|t| t == "More"), "{texts:?}");
    }
}

#[cfg(all(test, debug_assertions))]
mod demo_tests {
    use super::*;
    use crate::gui::testing::*;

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
}
