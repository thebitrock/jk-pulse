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
use jkpulse::help::{facts, help};

/// The «i»'s circle: no taller than a 14.5 px label's line, so no card row grows by it.
pub(super) const SIZE: f32 = 14.0;
/// The popup's text width.
const WIDTH: f32 = 380.0;

/// The popup of `key`'s help (a shot opens it by this).
pub fn id(key: &str) -> egui::Id {
    egui::Id::unique(("jkpulse-help", key))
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

/// The «i» in `rect` with its response `r`, and its popup. Hover: «Докладніше» / "More".
fn draw(ui: &mut egui::Ui, p: Pal, l: Lang, key: &str, rect: Rect, r: Response) {
    let Some(h) = help(key) else { return };
    let more = l.t("More", "Докладніше");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, more));
    let open = Popup::is_id_open(ui.ctx(), id(key));
    let fg = if open || r.hovered() || r.has_focus() { p.accent } else { p.muted };
    let g = ui.painter();
    g.circle_stroke(rect.center(), SIZE / 2.0 - 0.5, Stroke::new(1.0, fg));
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
            let text = RichText::new(l.t(h.text.0, h.text.1)).size(14.0).color(p.text);
            ui.add(egui::Label::new(text).wrap());
            if let Some(line) = facts(key, l == Lang::Uk) {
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
