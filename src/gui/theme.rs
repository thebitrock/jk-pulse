//! The approved look (`docs/jkble-mockup/`, FlatJack's): the light and dark palettes, the
//! platform UI font, and the widgets the pages are built of.

use eframe::egui::{
    self, Align, Color32, FontFamily, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Theme,
    UiBuilder, Visuals, pos2, vec2,
};
use std::sync::Arc;

/// The page content's distance from the window sides, and its widest.
pub const SIDE: f32 = 48.0;
pub const MAX_W: f32 = 1180.0;
/// Between two cards, side by side or one below the other.
pub const GAP: f32 = 14.0;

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
        muted: rgb(102, 112, 122),
        green: rgb(29, 122, 85),
        green_bg: rgb(220, 239, 228),
        grey_bg: rgb(232, 235, 238),
        hi: rgb(165, 86, 15),
        lo: rgb(51, 102, 204),
        track: rgb(227, 231, 235),
        accent: rgb(47, 98, 208),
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
        accent: rgb(98, 142, 240),
        warn: rgb(235, 190, 90),
        warn_bg: rgb(60, 50, 25),
        danger: rgb(240, 100, 105),
        bar: rgb(150, 160, 170),
    }
}

/// The palette of the theme shown now: the system's (`ThemePreference::System`).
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
/// A variable font is listed twice and gets its weight here: 400 and 650.
fn system_font() -> Option<(egui::FontData, egui::FontData)> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let segoe = format!(r"{win}\Fonts\segoeui.ttf");
    let segoe_b = format!(r"{win}\Fonts\segoeuib.ttf");
    let adwaita = "/usr/share/fonts/adwaita-sans-fonts/AdwaitaSans-Regular.ttf";
    let adwaita_deb = "/usr/share/fonts/truetype/adwaita-sans/AdwaitaSans-Regular.ttf";
    let cantarell = "/usr/share/fonts/abattis-cantarell-vf-fonts/Cantarell-VF.otf";
    let cantarell_deb = "/usr/share/fonts/cantarell/Cantarell-VF.otf";
    let candidates: [(&str, &str); 9] = [
        (&segoe, &segoe_b),
        ("/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/SFNS.ttf"),
        (adwaita, adwaita),
        (adwaita_deb, adwaita_deb),
        (cantarell, cantarell),
        (cantarell_deb, cantarell_deb),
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
    candidates.iter().find_map(|(r, b)| {
        let reg = egui::FontData::from_owned(std::fs::read(r).ok()?);
        let bold = std::fs::read(b).map(egui::FontData::from_owned);
        let bold = bold.unwrap_or_else(|_| reg.clone());
        Some((with_weight(reg, 400.0), with_weight(bold, 650.0)))
    })
}

/// The platform UI font as the proportional family, and its bold as the `bold` family.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut boldf = fonts.families[&FontFamily::Proportional].clone();
    if let Some((reg, b)) = system_font() {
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
        v.selection.bg_fill = p.accent;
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
/// read once at start: winit reports no system theme on GNOME / Wayland. Gives up within
/// 500 ms in all (a missing or hung portal); `ReadOne` first, else the older `Read`, whose
/// value is wrapped in one more variant (`as_u64` unwraps both).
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
        .corner_radius(12)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
}

/// A state as a small coloured pill (radius 11).
pub fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::new().fill(bg).corner_radius(11).inner_margin(Margin::symmetric(9, 3)).show(ui, |ui| {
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
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.label(RichText::new(label).size(14.5).color(p.muted));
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

/// A reading: its name small and muted, the value below, bold.
pub fn big_value(ui: &mut egui::Ui, p: Pal, label: &str, value: impl Into<String>) {
    ui.vertical(|ui| {
        ui.label(RichText::new(label).size(13.0).color(p.muted));
        ui.label(RichText::new(value).size(19.0).family(bold()).color(p.text));
    });
}

/// The page's main button (Write, Search…): the accent fill, white bold text; off unless `on`,
/// `why` on hover then; true when clicked.
pub fn primary(ui: &mut egui::Ui, p: Pal, text: &str, on: bool, why: Option<&str>) -> bool {
    let t = RichText::new(text).size(14.5).family(bold()).color(Color32::WHITE);
    let b = egui::Button::new(t).fill(p.accent).corner_radius(8).min_size(vec2(110.0, 32.0));
    let r = ui.add_enabled(on, b);
    match why {
        Some(why) => r.on_disabled_hover_text(why).clicked(),
        None => r.clicked(),
    }
}

/// A tab as a pill `h` px high (34 in the top bar), filled, bordered and bold when selected;
/// true when clicked.
pub fn tab(ui: &mut egui::Ui, p: Pal, text: &str, selected: bool, size: f32, h: f32) -> bool {
    ui.add(tab_button(p, text, selected, size, h)).clicked()
}

/// `tab`'s button, for a tab that needs its own sense (the top bar's, `frame`).
pub fn tab_button(p: Pal, text: &str, selected: bool, size: f32, h: f32) -> egui::Button<'static> {
    let t = RichText::new(text).size(size).color(if selected { p.text } else { p.muted });
    egui::Button::new(if selected { t.family(bold()) } else { t })
        .fill(if selected { p.card } else { Color32::TRANSPARENT })
        .stroke(if selected { Stroke::new(1.0, p.border) } else { Stroke::NONE })
        .corner_radius((h / 2.0) as u8)
        .min_size(vec2(0.0, h))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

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
