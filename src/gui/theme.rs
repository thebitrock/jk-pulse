//! The approved look (`docs/jkble-mockup/`, FlatJack's): the light and dark palettes, the
//! platform UI font, and the widgets the pages are built of.

use egui::{
    self, Align, Align2, Color32, FontFamily, FontId, Frame, Layout, Margin, Rect, RichText, Sense,
    Stroke, StrokeKind, Theme, UiBuilder, Visuals, pos2, vec2,
};
use std::sync::Arc;

/// The page content's distance from the window sides, and its widest.
pub const SIDE: f32 = 48.0;
pub const MAX_W: f32 = 1180.0;
/// Between two cards, side by side or one below the other.
pub const GAP: f32 = 14.0;

/// Corner radii, nested (the user's wish, 2026-12-21: smaller than the mock-up's pills): a
/// card 12; a tab, a button, a box or a panel inside a card 8; a pill, a small button or the
/// small language tab 6. The own frame's window buttons stay round (`frame`).
pub const R_CARD: u8 = 12;
pub const R_BUTTON: u8 = 8;
pub const R_SMALL: u8 = 6;

/// The colours of one theme.
#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: Color32,
    pub card: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub green: Color32,
    pub green_bg: Color32,
    pub grey_bg: Color32,
    /// Above the cells' average (the highest cell) and below it (the lowest).
    pub hi: Color32,
    pub lo: Color32,
    /// A bar's empty part.
    pub track: Color32,
    pub accent: Color32,
    /// The text on an accent fill (the page's main button).
    pub on_accent: Color32,
    pub warn: Color32,
    pub warn_bg: Color32,
    pub danger: Color32,
    /// The SOC battery's fill.
    pub bar: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn light() -> Pal {
    Pal {
        bg: rgb(236, 239, 242),
        card: Color32::WHITE,
        border: rgb(221, 226, 231),
        text: rgb(29, 35, 41),
        muted: rgb(94, 104, 114),
        green: rgb(26, 116, 80),
        green_bg: rgb(220, 239, 228),
        grey_bg: rgb(232, 235, 238),
        hi: rgb(165, 86, 15),
        lo: rgb(51, 102, 204),
        track: rgb(227, 231, 235),
        accent: rgb(47, 98, 208),
        on_accent: Color32::WHITE,
        warn: rgb(138, 90, 0),
        warn_bg: rgb(253, 243, 216),
        danger: rgb(180, 35, 45),
        bar: rgb(93, 104, 116),
    }
}

pub fn dark() -> Pal {
    Pal {
        bg: rgb(21, 24, 27),
        card: rgb(31, 35, 39),
        border: rgb(48, 54, 60),
        text: rgb(231, 234, 237),
        muted: rgb(152, 161, 169),
        green: rgb(92, 196, 145),
        green_bg: rgb(28, 60, 45),
        grey_bg: rgb(45, 50, 56),
        hi: rgb(226, 145, 70),
        lo: rgb(110, 155, 240),
        track: rgb(48, 54, 60),
        accent: rgb(108, 152, 240),
        on_accent: rgb(21, 24, 27),
        warn: rgb(235, 190, 90),
        warn_bg: rgb(60, 50, 25),
        danger: rgb(244, 116, 120),
        bar: rgb(150, 160, 170),
    }
}

/// The palette of the theme shown now: the desktop's as `setup_style` set it (on Linux the
/// portal's answer, else eframe's detection of the system's).
pub fn pal(ctx: &egui::Context) -> Pal {
    match ctx.theme() {
        Theme::Dark => dark(),
        Theme::Light => light(),
    }
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// The platform UI font (regular, bold) from well-known paths; None keeps egui's built-in one.
/// A variable font is listed twice and gets its weight in `load_font`. Ubuntu's (Ubuntu Sans
/// since 24.04, Ubuntu before) comes before Noto and DejaVu, which Ubuntu also has.
fn system_font() -> Option<(egui::FontData, egui::FontData)> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let segoe = format!(r"{win}\Fonts\segoeui.ttf");
    let segoe_b = format!(r"{win}\Fonts\segoeuib.ttf");
    let adwaita = "/usr/share/fonts/adwaita-sans-fonts/AdwaitaSans-Regular.ttf";
    let adwaita_deb = "/usr/share/fonts/truetype/adwaita-sans/AdwaitaSans-Regular.ttf";
    let cantarell = "/usr/share/fonts/abattis-cantarell-vf-fonts/Cantarell-VF.otf";
    let cantarell_deb = "/usr/share/fonts/cantarell/Cantarell-VF.otf";
    let ubuntu_sans = "/usr/share/fonts/truetype/ubuntu/UbuntuSans[wdth,wght].ttf";
    let ubuntu = "/usr/share/fonts/truetype/ubuntu/Ubuntu[wdth,wght].ttf";
    let ubuntu_r = "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf";
    let ubuntu_b = "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf";
    let candidates: [(&str, &str); 12] = [
        (&segoe, &segoe_b),
        ("/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/SFNS.ttf"),
        (adwaita, adwaita),
        (adwaita_deb, adwaita_deb),
        (cantarell, cantarell),
        (cantarell_deb, cantarell_deb),
        (ubuntu_sans, ubuntu_sans),
        (ubuntu, ubuntu),
        (ubuntu_r, ubuntu_b),
        (
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        ),
        ("/usr/share/fonts/noto/NotoSans-Regular.ttf", "/usr/share/fonts/noto/NotoSans-Bold.ttf"),
        (
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ),
    ];
    candidates.iter().find_map(|(r, b)| load_font(r, b))
}

/// A font's regular and bold from their files (the regular's file again when the bold's is
/// missing); None without the regular's. A variable font gets its weight: 400 and 650.
pub fn load_font(regular: &str, bold: &str) -> Option<(egui::FontData, egui::FontData)> {
    let with_weight = |d: egui::FontData, w: f32| {
        let Some(axis) = d.variation_axes().into_iter().find(|a| a.tag == *b"wght") else {
            return d;
        };
        let mut t = d.tweak.clone();
        t.coords = egui::epaint::text::VariationCoords::new([(
            "wght",
            w.clamp(axis.range.min, axis.range.max),
        )]);
        d.tweak(t)
    };
    let reg = egui::FontData::from_owned(std::fs::read(regular).ok()?);
    let b = std::fs::read(bold).map(egui::FontData::from_owned);
    let b = b.unwrap_or_else(|_| reg.clone());
    Some((with_weight(reg, 400.0), with_weight(b, 650.0)))
}

/// The platform UI font as the proportional family, and its bold as the `bold` family.
pub fn setup_fonts(ctx: &egui::Context) {
    setup_fonts_with(ctx, system_font());
}

/// `font` (regular, bold) as the proportional and `bold` families; None keeps egui's built-in
/// font for both.
pub fn setup_fonts_with(ctx: &egui::Context, font: Option<(egui::FontData, egui::FontData)>) {
    let mut fonts = egui::FontDefinitions::default();
    // Last, for the signs the others lack ("→"): egui has it for the monospace family alone.
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().push("Hack".into());
    let mut boldf = fonts.families[&FontFamily::Proportional].clone();
    if let Some((reg, b)) = font {
        fonts.font_data.insert("ui".into(), Arc::new(reg));
        fonts.font_data.insert("ui-bold".into(), Arc::new(b));
        fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "ui".into());
        boldf.insert(0, "ui-bold".into());
    }
    fonts.families.insert(bold(), boldf);
    ctx.set_fonts(fonts);
}

/// The light and dark visuals of the palettes, the mock-up's spacing; light or dark follows
/// the system (on Linux the desktop portal's answer, else eframe's detection).
pub fn setup_style(ctx: &egui::Context) {
    for (theme, p) in [(Theme::Light, light()), (Theme::Dark, dark())] {
        let mut v = match theme {
            Theme::Light => Visuals::light(),
            Theme::Dark => Visuals::dark(),
        };
        v.extreme_bg_color = p.card;
        v.widgets.inactive.bg_fill = p.card;
        v.widgets.inactive.weak_bg_fill = p.card;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
        // A field's hint: egui's own is half transparent and too pale.
        v.weak_text_color = Some(p.muted);
        ctx.set_visuals_of(theme, v);
    }
    // egui 0.38's default is 4: the mock-up was made with 0.37's 3.
    ctx.all_styles_mut(|s| s.spacing.item_spacing = vec2(8.0, 3.0));
    let pref = egui::ThemePreference::System;
    #[cfg(target_os = "linux")]
    let pref = theme_from_portal(portal_color_scheme()).map_or(pref, Into::into);
    ctx.set_theme(pref);
}

/// The desktop's light or dark from the XDG portal's `color-scheme`: 1 prefers dark, 2 light,
/// 0 (no preference: GNOME's default style, which is light) light; no answer (or an unknown
/// value) leaves it to eframe.
#[cfg(target_os = "linux")]
fn theme_from_portal(v: Option<u32>) -> Option<Theme> {
    match v? {
        1 => Some(Theme::Dark),
        0 | 2 => Some(Theme::Light),
        _ => None,
    }
}

/// The XDG desktop portal's `org.freedesktop.appearance` `color-scheme` over the session bus,
/// read once at start: winit reports no system theme on GNOME / Wayland. Its calls give up
/// within 500 ms in all (a missing or hung portal); opening the session bus is not bounded.
/// `ReadOne` first, else the older `Read`, whose value is wrapped in one more variant
/// (`as_u64` unwraps both).
#[cfg(target_os = "linux")]
fn portal_color_scheme() -> Option<u32> {
    use dbus::arg::{RefArg, Variant};
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_millis(500);
    let conn = dbus::blocking::Connection::new_session().ok()?;
    let read = |method: &str| {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(None);
        }
        let desktop = "org.freedesktop.portal.Desktop";
        let proxy = conn.with_proxy(desktop, "/org/freedesktop/portal/desktop", left);
        let args = ("org.freedesktop.appearance", "color-scheme");
        let r: Result<(Variant<Box<dyn RefArg>>,), _> =
            proxy.method_call("org.freedesktop.portal.Settings", method, args);
        match r {
            Ok((v,)) => Ok(v.as_u64().and_then(|n| u32::try_from(n).ok())),
            Err(e) => Err(e.name().map(str::to_string)),
        }
    };
    match read("ReadOne") {
        Ok(v) => v,
        Err(Some(e)) if e == "org.freedesktop.DBus.Error.UnknownMethod" => {
            read("Read").ok().flatten()
        }
        Err(_) => None,
    }
}

/// A card: radius 12, a 1 px border, 16 px inside, the full width.
pub fn card(ui: &mut egui::Ui, p: Pal, add: impl FnOnce(&mut egui::Ui)) {
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(R_CARD)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

/// A state as a small coloured pill (radius 6).
pub fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    let chip = Frame::new().fill(bg).corner_radius(R_SMALL).inner_margin(Margin::symmetric(9, 3));
    chip.show(ui, |ui| {
        ui.label(RichText::new(text).size(13.0).color(fg).family(bold()));
    });
}

/// A row of a card: 34 px high, the label left, `right` right-aligned (added right to left),
/// a 1 px separator below unless `last`.
pub fn row(
    ui: &mut egui::Ui,
    p: Pal,
    label: &str,
    last: bool,
    right: impl FnOnce(&mut egui::Ui),
) {
    row_after(ui, p, label, last, |_| {}, right);
}

/// `row` with `after` added right after the label (a field's «i», `help::row`).
pub fn row_after(
    ui: &mut egui::Ui,
    p: Pal,
    label: &str,
    last: bool,
    after: impl FnOnce(&mut egui::Ui),
    right: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.label(RichText::new(label).size(14.5).color(p.muted));
        after(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    if !last {
        separator(ui, p);
    }
}

/// The 1 px line between two rows.
pub fn separator(ui: &mut egui::Ui, p: Pal) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top() + 2.0, Stroke::new(1.0, p.border));
    ui.add_space(5.0);
}

/// A row's value: bold, the text colour; cut to the room beside the label ("…"), the whole of
/// it on hover (a protocol's name can be longer than the row).
pub fn value(ui: &mut egui::Ui, p: Pal, text: impl Into<String>) -> egui::Response {
    let t = RichText::new(text).size(14.5).family(bold()).color(p.text);
    ui.add(egui::Label::new(t).truncate())
}

/// A row's value that wraps instead (a bitmask's names: none of them may be cut off).
pub fn value_wrap(ui: &mut egui::Ui, p: Pal, text: impl Into<String>) -> egui::Response {
    let t = RichText::new(text).size(14.5).family(bold()).color(p.text);
    ui.add(egui::Label::new(t).wrap())
}

/// A muted line of text `size` px high (a note, an explanation).
pub fn note(ui: &mut egui::Ui, p: Pal, text: impl Into<String>, size: f32) {
    ui.label(RichText::new(text).size(size).color(p.muted));
}

/// Two columns, `ratio` of the width left (0.58 on the pages), a 14 px gap.
pub fn two_cols(
    ui: &mut egui::Ui,
    ratio: f32,
    left: impl FnOnce(&mut egui::Ui),
    right: impl FnOnce(&mut egui::Ui),
) {
    let (mut left, mut right) = (Some(left), Some(right));
    columns(ui, ratio, |ui, k| match k {
        0 => left.take().into_iter().for_each(|f| f(ui)),
        _ => right.take().into_iter().for_each(|f| f(ui)),
    });
}

/// `two_cols` for columns that share mutable state: `add(ui, 0)` fills the left one, then
/// `add(ui, 1)` the right one.
pub fn columns(ui: &mut egui::Ui, ratio: f32, mut add: impl FnMut(&mut egui::Ui, usize)) {
    let mut r = ui.available_rect_before_wrap();
    // The scroll area's content rect can be wider than the window: clamp to what is visible.
    r.max.x = r.max.x.min(ui.clip_rect().right() - SIDE).min(r.min.x + MAX_W);
    let lw = (r.width() - GAP) * ratio;
    let lr = Rect::from_min_size(r.min, vec2(lw, r.height()));
    let rr = Rect::from_min_max(pos2(r.min.x + lw + GAP, r.min.y), r.max);
    let column = |rect| UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min));
    let a = ui.scope_builder(column(lr), |ui| add(ui, 0)).response.rect;
    let b = ui.scope_builder(column(rr), |ui| add(ui, 1)).response.rect;
    let bottom = a.max.y.max(b.max.y);
    ui.allocate_rect(Rect::from_min_max(r.min, pos2(r.max.x, bottom)), Sense::hover());
}

/// A reading: its name small and muted, the value below, bold, both whole. `after` gets the
/// response a field's «i» goes beside (`help::beside`): the name's, or the value's when the name
/// leaves less than `reserve` px of the column ("Current, limit 100 A" at 900 px).
pub fn big_value(
    ui: &mut egui::Ui,
    p: Pal,
    label: &str,
    value: impl Into<String>,
    reserve: f32,
    after: impl FnOnce(&mut egui::Ui, &egui::Response),
) {
    ui.vertical(|ui| {
        let room = ui.available_width();
        let name = ui.label(RichText::new(label).size(13.0).color(p.muted));
        let v = ui.label(RichText::new(value).size(19.0).family(bold()).color(p.text));
        after(ui, if name.rect.width() + reserve <= room { &name } else { &v });
    });
}

/// The line round something to press whose colours are its own (egui draws no focus and no hover
/// on such a button): 2 px of `ring` with the keyboard's focus, 1 px of `mouse` under the mouse,
/// `rest` otherwise. A click's focus has no ring.
pub fn edge(r: &egui::Response, ring: Color32, mouse: Color32, rest: Stroke) -> Stroke {
    let keyboard = r.focused_via().is_some_and(|d| d != egui::FocusDirection::None);
    match r.hovered() || r.is_pointer_button_down_on() {
        _ if keyboard => Stroke::new(2.0, ring),
        true if r.sense.interactive() && r.enabled() => Stroke::new(1.0, mouse),
        _ => rest,
    }
}

/// `edge` round the button `r` on the page or a card, drawn over its border.
pub fn outline(ui: &egui::Ui, p: Pal, r: &egui::Response, radius: u8) {
    let s = edge(r, p.accent, p.muted, Stroke::NONE);
    ui.painter().rect_stroke(r.rect, radius, s, StrokeKind::Inside);
}

/// The page's main button (Write, Search…): the accent fill, bold `on_accent` text; off unless
/// `on`, `why` on hover then; true when clicked.
pub fn primary(ui: &mut egui::Ui, p: Pal, text: &str, on: bool, why: Option<&str>) -> bool {
    // Off, egui fades the button: a dark theme's dark text would all but vanish, white stays.
    let fg = if on { p.on_accent } else { Color32::WHITE };
    let t = RichText::new(text).size(14.5).family(bold()).color(fg);
    let b = egui::Button::new(t).fill(p.accent).stroke(Stroke::NONE).corner_radius(R_BUTTON);
    let b = b.min_size(vec2(110.0, 32.0));
    let r = ui.add_enabled(on, b);
    // Inside the fill: a ring of the accent would not show on it.
    let line = edge(&r, p.on_accent, p.on_accent, Stroke::NONE);
    ui.painter().rect_stroke(r.rect.shrink(2.0), R_SMALL, line, StrokeKind::Inside);
    match why {
        Some(why) => r.on_disabled_hover_text(why).clicked(),
        None => r.clicked(),
    }
}

/// `text`'s width unwrapped.
pub fn text_width(ui: &egui::Ui, text: &str, size: f32, family: FontFamily) -> f32 {
    let font = FontId::new(size, family);
    ui.ctx().fonts_mut(|f| f.layout_no_wrap(text.into(), font, Color32::PLACEHOLDER).size().x)
}

/// A tab's text size and its padding each side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabSize {
    pub text: f32,
    pub pad: f32,
}

/// A tab's padding, each side: 7, as the unselected tabs had (the selected one had 8); the top
/// bar's steps down when its row is short of room (`FITS` in `gui`).
pub const TAB_PAD: f32 = 7.0;

/// A tab's width, selected or not: its bold text and the padding, whole points.
pub fn tab_width(ui: &egui::Ui, text: &str, s: TabSize) -> f32 {
    (text_width(ui, text, s.text, bold()) + 2.0 * s.pad).ceil()
}

/// A tab `h` px high (30 for the Settings groups); true when clicked.
pub fn tab(ui: &mut egui::Ui, p: Pal, text: &str, selected: bool, size: f32, h: f32) -> bool {
    let s = TabSize { text: size, pad: TAB_PAD };
    tab_sensed(ui, p, text, selected, s, h, Sense::click()).clicked()
}

/// `tab` with its own sense (the top bar's, `frame::tab_sense`). Nothing of it moves when it
/// is selected, hovered, pressed or focused: it is `tab_width` wide either way, its text
/// centred, its border drawn inside. Selected: bold, the text colour on the card fill with the
/// card border (the cards' own look); else muted, the text colour and a faint card fill on
/// hover or press, the text colour on focus. The keyboard focus (Tab) is a 2 px accent ring, a
/// click's focus none. Radius 8, 6 when small (the 22 px language tabs).
pub fn tab_sensed(
    ui: &mut egui::Ui,
    p: Pal,
    text: &str,
    selected: bool,
    s: TabSize,
    h: f32,
    sense: Sense,
) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(tab_width(ui, text, s), h), sense);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, text));
    let radius = if h < 30.0 { R_SMALL } else { R_BUTTON };
    let pointer = r.hovered() || r.is_pointer_button_down_on();
    let fill = match (selected, pointer) {
        (true, _) => p.card,
        // The text colour faintly, as the own frame's buttons (10 % there).
        (false, true) => p.text.gamma_multiply(0.06),
        (false, false) => Color32::TRANSPARENT,
    };
    // Under the mouse the fill tells it.
    let line = if selected { p.border } else { Color32::TRANSPARENT };
    let stroke = edge(&r, p.accent, line, Stroke::new(1.0, line));
    let g = ui.painter();
    g.rect(rect, radius, fill, stroke, StrokeKind::Inside);
    let family = if selected { bold() } else { FontFamily::Proportional };
    let fg = if selected || r.hovered() || r.has_focus() { p.text } else { p.muted };
    g.text(rect.center(), Align2::CENTER_CENTER, text, FontId::new(s.text, family), fg);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every sign the window draws is in the fonts it brings along: Segoe UI has no "⚠", and in
    /// 0.3.0 Windows showed an empty box for it.
    #[test]
    fn no_sign_depends_on_the_systems_font() {
        let ctx = egui::Context::default();
        setup_fonts_with(&ctx, None);
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear(); // no painter takes them
        for family in [FontFamily::Proportional, bold()] {
            let font = egui::FontId::new(14.0, family);
            for c in "⚠«»—…°–·−×•§Ω→µ±●÷№›≤≈ії".chars() {
                assert!(ctx.fonts_mut(|f| f.has_glyph(&font, c)), "{c} in {font:?}");
            }
        }
    }

    /// A tab is as wide selected as not, hovered and pressed or not, and its text keeps its
    /// centre: the row never moves (the user saw it jump, 2026-12-21).
    #[test]
    fn tab_width_is_the_same_selected_or_not() {
        use egui::{Event, PointerButton};
        let ctx = egui::Context::default();
        setup_fonts(&ctx);
        let p = light();
        let at = pos2(20.0, 15.0);
        let press = Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        };
        // A few frames of `events` (egui hovers by the frame before): the tab's width and its
        // text's centre.
        let screen = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 100.0)));
        let draw = |selected: bool, events: Vec<Event>| {
            let mut got = (0.0, 0.0);
            for _ in 0..3 {
                let events = events.clone();
                let input = egui::RawInput { screen_rect: screen, events, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    ui.horizontal(|ui| {
                        tab(ui, p, "Налаштування", selected, 14.0, 30.0);
                        got.0 = ui.min_rect().width();
                    });
                });
                out.textures_delta.clear(); // no painter takes them
                for s in &out.shapes {
                    if let egui::Shape::Text(t) = &s.shape {
                        got.1 = t.pos.x + t.galley.size().x / 2.0;
                    }
                }
            }
            got
        };
        let (w, x) = draw(false, vec![]);
        let states = [
            ("selected", true, vec![]),
            ("hovered", false, vec![Event::PointerMoved(at)]),
            ("hovered, selected", true, vec![Event::PointerMoved(at)]),
            ("pressed", false, vec![press.clone()]),
            ("pressed, selected", true, vec![press]),
        ];
        for (name, selected, events) in states {
            let (w2, x2) = draw(selected, events);
            assert_eq!(w2, w, "{name}: the width");
            assert!((x2 - x).abs() < 1.0, "{name}: the text's centre {x2} for {x}");
        }
    }

    /// A tab not selected shows a subtle fill while hovered, none otherwise; the keyboard focus
    /// (Tab) shows an accent ring, a click's focus none. Both are painted inside the tab's rect,
    /// so its size never changes.
    #[test]
    fn tab_shows_hover_and_keyboard_focus_inside() {
        use egui::{Event, Key};
        let p = light();
        let screen = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 100.0)));
        // A few frames of `events`, the first only: the tab's painted rect and its size.
        let draw = |ctx: &egui::Context, events: Vec<Event>| {
            let mut got = (None, 0.0);
            for k in 0..3 {
                let events = if k == 0 { events.clone() } else { vec![] };
                let input = egui::RawInput { screen_rect: screen, events, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    ui.horizontal(|ui| {
                        tab(ui, p, "Огляд", false, 14.0, 30.0);
                        got.1 = ui.min_rect().width();
                    });
                });
                out.textures_delta.clear(); // no painter takes them
                got.0 = out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) => Some((r.rect, r.fill, r.stroke)),
                    _ => None,
                });
            }
            got
        };
        let ctx = egui::Context::default();
        setup_fonts(&ctx);
        let away = Event::PointerMoved(pos2(300.0, 80.0));
        let (Some((rect, fill, stroke)), w) = draw(&ctx, vec![away.clone()]) else { panic!() };
        assert_eq!((fill, stroke.color), (Color32::TRANSPARENT, Color32::TRANSPARENT));
        let over = Event::PointerMoved(pos2(20.0, 15.0));
        let (Some((r, fill, _)), w2) = draw(&ctx, vec![over]) else { panic!() };
        assert!(fill != Color32::TRANSPARENT && (r, w2) == (rect, w), "hovered: {fill:?}");
        let tab_key = Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let (Some((r, _, stroke)), w2) = draw(&ctx, vec![away.clone(), tab_key]) else { panic!() };
        assert_eq!(stroke.color, p.accent, "the keyboard focus ring");
        assert_eq!((r, w2), (rect, w), "inside: the same rect");
        // Focused by a click (a fresh window): no ring.
        let ctx = egui::Context::default();
        setup_fonts(&ctx);
        let press = |pressed| Event::PointerButton {
            pos: pos2(20.0, 15.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(&ctx, vec![Event::PointerMoved(pos2(20.0, 15.0)), press(true)]);
        let (Some((_, _, stroke)), _) = draw(&ctx, vec![press(false), away]) else { panic!() };
        assert_ne!(stroke.color, p.accent, "a click's focus shows no ring");
    }

    /// Every pair of text and background the window draws, in both themes, has the contrast
    /// small text needs (WCAG: 4.5). A new pair goes into this list. Buttons that are off are
    /// not counted.
    #[test]
    fn every_text_has_enough_contrast() {
        let luminance = |c: Color32| {
            assert_eq!(c.a(), 255, "an opaque colour: {c:?}");
            let lin = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
        };
        let ctx = egui::Context::default();
        setup_style(&ctx);
        let mut bad = Vec::new();
        for (theme, p) in [(Theme::Light, light()), (Theme::Dark, dark())] {
            // What egui colours by itself: text in a field, its hint, selected text, a hover's
            // text.
            let v = ctx.style_of(theme).visuals.clone();
            let pairs = [
                ("text on the page", p.text, p.bg),
                ("text on a card", p.text, p.card),
                ("muted on the page", p.muted, p.bg),
                ("muted on a card", p.muted, p.card),
                ("muted on a grey pill", p.muted, p.grey_bg),
                ("green on the page", p.green, p.bg),
                ("green on a card", p.green, p.card),
                ("green on its pill", p.green, p.green_bg),
                ("orange on the page", p.hi, p.bg),
                ("orange on a card", p.hi, p.card),
                ("blue value on the page", p.lo, p.bg),
                ("blue value on a card", p.lo, p.card),
                ("blue on the page", p.accent, p.bg),
                ("blue on a card", p.accent, p.card),
                ("blue on a grey pill", p.accent, p.grey_bg),
                ("on the blue button", p.on_accent, p.accent),
                ("warning on the page", p.warn, p.bg),
                ("warning on a card", p.warn, p.card),
                ("warning on its pill", p.warn, p.warn_bg),
                ("red on the page", p.danger, p.bg),
                ("red on a card", p.danger, p.card),
                ("red on a grey pill", p.danger, p.grey_bg),
                ("in a field", v.widgets.inactive.text_color(), v.text_edit_bg_color()),
                ("a chart's axis", v.text_color(), p.card),
                ("a field's hint", v.weak_text_color(), v.text_edit_bg_color()),
                ("selected text", v.selection.stroke.color, v.selection.bg_fill),
                ("a hover's text", v.text_color(), v.window_fill),
            ];
            // The lines of the focus and the mouse (`edge`), where no text has their pair: 3 is
            // enough for them. A window button's shade is the text colour over the page.
            let shade = |k| p.bg.blend(p.text.gamma_multiply(k));
            let lines = [
                ("the focus on a window button", p.accent, shade(0.10)),
                ("the focus on a window button, hovered", p.accent, shade(0.15)),
                ("the mouse on a window button", p.muted, shade(0.15)),
                ("the focus on an alarm's mark", p.accent, p.warn_bg),
            ];
            let all = pairs.map(|x| (x, 4.5)).into_iter().chain(lines.map(|x| (x, 3.0)));
            for ((name, fg, bg), least) in all {
                let (a, b) = (luminance(fg), luminance(bg));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                if ratio < least {
                    bad.push(format!("{theme:?}, {name}: {ratio:.2}"));
                }
            }
        }
        assert!(bad.is_empty(), "too pale:\n{}", bad.join("\n"));
    }

    /// A tab and the main button show the mouse and the keyboard's focus.
    #[cfg(debug_assertions)]
    #[test]
    fn a_tab_and_the_main_button_show_mouse_and_focus() {
        use crate::gui::testing::each_shows_mouse_and_focus as each;
        let n = each("a tab", |ui, p| {
            tab(ui, p, "Огляд", false, 14.0, 30.0);
        });
        assert_eq!(n, 1);
        let n = each("the main button", |ui, p| {
            primary(ui, p, "Write", true, None);
        });
        assert_eq!(n, 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn theme_from_portal_values() {
        assert_eq!(theme_from_portal(Some(1)), Some(Theme::Dark));
        assert_eq!(theme_from_portal(Some(2)), Some(Theme::Light));
        // GNOME's "Default" (light) style answers 0, no preference.
        assert_eq!(theme_from_portal(Some(0)), Some(Theme::Light));
        assert_eq!(theme_from_portal(Some(7)), None);
        assert_eq!(theme_from_portal(None), None);
    }
}
