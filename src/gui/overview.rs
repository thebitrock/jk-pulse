//! The Overview page as the approved mock-up: the SOC card and the temperatures left; cells,
//! capacity, switches, charge stage, cycles and alarms right, the model line below them. A device
//! that sends no charge level (a JK04 balancer) has a page of its own: how far its cells are apart
//! and what it does about it.

use super::help;
use super::i18n::{Lang, signed};
use super::model::{self, Balance, Cell, Cells, Flow, Overview};
use super::theme::{
    self, GAP, Pal, big_value, bold, card, note, pill, separator, two_cols, value,
};
use eframe::egui::{
    self, Align, Color32, CursorIcon, FontFamily, FontId, Label, Layout, Margin, Rect, RichText,
    Sense, Stroke, StrokeKind, pos2, vec2,
};
use jkpulse::frame::Frame;

/// The page for the telemetry `t`, the settings `s` and the device info (once read); true when
/// the cells row was clicked: the window then shows the Cells page.
pub fn show(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    t: &Frame,
    s: &Frame,
    info: Option<&Frame>,
) -> bool {
    let (o, c) = (model::overview(t, s), model::cells(t, Some(s)));
    let mut to_cells = false;
    let left = |ui: &mut egui::Ui| match o.soc {
        Some(percent) => {
            card(ui, p, |ui| soc(ui, p, l, &o, percent));
            ui.add_space(GAP);
            card(ui, p, |ui| temps(ui, p, l, &o));
        }
        None => card(ui, p, |ui| spread(ui, p, l, &o, &c)),
    };
    let right = |ui: &mut egui::Ui| {
        card(ui, p, |ui| {
            to_cells = match o.soc {
                Some(_) => state(ui, p, l, &o, &c),
                None => extremes(ui, p, l, &c),
            }
        });
        ui.add_space(GAP);
        card(ui, p, |ui| about(ui, p, l, &o, info));
    };
    two_cols(ui, 0.58, left, right);
    to_cells
}

/// A reading in words, or the dash of one this BMS does not send: never a 0.
fn or_dash<T>(v: Option<T>, words: impl FnOnce(T) -> String) -> String {
    v.map_or_else(|| "—".into(), words)
}

/// The large number with its unit; right of it `word` in `color` and `under` below that.
fn head(
    ui: &mut egui::Ui,
    p: Pal,
    [number, unit]: [&str; 2],
    word: &str,
    color: Color32,
    under: Option<&str>,
) {
    ui.horizontal(|ui| {
        let number = RichText::new(number).size(86.0).family(bold());
        ui.label(number.color(p.text));
        ui.label(RichText::new(unit).size(34.0).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // The word and the line under it as one block, centred on the numeral's row.
            let rh = |size, fam| ui.ctx().fonts_mut(|f| f.row_height(&FontId::new(size, fam)));
            let mut h = rh(19.0, bold());
            if under.is_some() {
                h += ui.spacing().item_spacing.y + rh(13.5, FontFamily::Proportional);
            }
            let size = vec2(ui.available_width(), h);
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Max), |ui| {
                ui.label(RichText::new(word).size(19.0).family(bold()).color(color));
                if let Some(t) = under {
                    note(ui, p, t, 13.5);
                }
            });
        });
    });
}

/// A balancer's first card: the difference between its cells, what it does about it; the pack
/// voltage, the average cell and the balance current.
fn spread(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview, c: &Cells) {
    let (word, color) = match c.balancing {
        true => (l.t("Balancing", "Балансує"), p.warn),
        false if c.balancer_off => (l.t("Balancer off", "Балансир вимкнено"), p.muted),
        false => (l.t("Balancer idle", "Балансир у спокої"), p.muted),
    };
    let way = match c.balance {
        Balance::MaxDischarging => {
            Some(l.t("Discharging the highest cell", "Розряджає найвищу комірку"))
        }
        Balance::MinCharging => Some(l.t("Charging the lowest cell", "Заряджає найнижчу комірку")),
        Balance::Off | Balance::On => None,
    };
    let name = l.t("Cell difference", "Різниця між комірками");
    let r = ui.label(RichText::new(name).size(13.0).color(p.muted));
    help::beside(ui, p, l, "cell_delta", &r);
    head(ui, p, [&format!("{:.0}", c.spread_mv), l.unit("mV")], word, color, way);
    ui.add_space(14.0);
    ui.columns(3, |cols| {
        let room = help::SIZE + cols[0].spacing().item_spacing.x;
        let volts = or_dash(o.volts, |v| format!("{v:.2} {}", l.unit("V")));
        let average = format!("{:.3} {}", c.avg, l.unit("V"));
        let amps = c.balance_amps(l);
        for (ui, (name, v, key)) in cols.iter_mut().zip([
            (l.t("Voltage", "Напруга"), volts, "pack_voltage"),
            (l.t("Average cell", "Середня комірка"), average, "cell_average"),
            (l.t("Balance current", "Струм балансування"), amps, "balance_current"),
        ]) {
            big_value(ui, p, name, v, room, |ui, r| help::beside(ui, p, l, key, r));
        }
    });
}

/// A balancer's second card: the cells as bars, the highest and the lowest one (no rows
/// without cells); true when the cells row was clicked.
fn extremes(ui: &mut egui::Ui, p: Pal, l: Lang, c: &Cells) -> bool {
    let of = |f: fn(&Cell) -> bool| c.cells.iter().find(|x| f(x));
    let rows = [
        (l.t("Highest cell", "Найвища комірка"), "cell_max_index", of(|x| x.is_max)),
        (l.t("Lowest cell", "Найнижча комірка"), "cell_min_index", of(|x| x.is_min)),
    ];
    let rows: Vec<_> = rows.into_iter().filter_map(|(n, key, x)| Some((n, key, x?))).collect();
    let go = cells_row(ui, p, l, c, rows.is_empty(), false);
    for (i, (name, key, x)) in rows.iter().enumerate() {
        help::row(ui, p, l, name, key, i + 1 == rows.len(), |ui| {
            let n = format!("{}{} · {:.3} {}", l.t("#", "№"), x.n, x.volts, l.unit("V"));
            value(ui, p, n);
        });
    }
    go
}

/// SOC, the flow and the time to full or empty under it, the battery, V / A / W.
fn soc(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview, percent: f64) {
    let (flow, eta) = match o.flow {
        Some(Flow::Charging) => (l.t("Charging", "Заряджається"), l.t("to full", "до повного")),
        Some(Flow::Discharging) => {
            (l.t("Discharging", "Розряджається"), l.t("to empty", "до розряду"))
        }
        Some(Flow::Idle) => (l.t("Idle", "Спокій"), ""),
        None => ("—", ""),
    };
    let eta = o.time_left.map(|d| format!("{eta} ≈ {}", l.dur(d)));
    head(ui, p, [&format!("{percent:.0}"), "%"], flow, p.muted, eta.as_deref());
    // The battery: a body with the SOC's fill, a terminal at the right.
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let body = Rect::from_min_max(r.min, pos2(r.max.x - 7.0, r.max.y));
    ui.painter().rect_stroke(body, 7, Stroke::new(2.0, p.text), StrokeKind::Inside);
    let inner = body.shrink(5.0);
    let fill = (percent.clamp(0.0, 100.0) / 100.0) as f32;
    let fill = Rect::from_min_size(inner.min, vec2(inner.width() * fill, inner.height()));
    ui.painter().rect_filled(fill, 3, p.bar);
    let terminal = Rect::from_center_size(pos2(r.max.x - 2.5, r.center().y), vec2(5.0, 12.0));
    ui.painter().rect_filled(terminal, 1, p.text);
    ui.add_space(14.0);
    ui.columns(3, |c| {
        let v = or_dash(o.volts, |v| format!("{v:.2} {}", l.unit("V")));
        let i = |key| move |ui: &mut egui::Ui, r: &egui::Response| help::beside(ui, p, l, key, r);
        // Room for the «i» right of each name; a long one ("Current, limit 100 A") gets it by
        // its value instead.
        let room = help::SIZE + c[0].spacing().item_spacing.x;
        big_value(&mut c[0], p, l.t("Voltage", "Напруга"), v, room, i("pack_voltage"));
        let a = or_dash(o.amps, |a| format!("{} {}", signed(a, 2), l.unit("A")));
        // While current flows, the protection it runs against: "Струм, межа 80 А".
        let current = match o.limit_a {
            Some(x) => format!("{}, {} {x:.0} {}", l.t("Current", "Струм"), l.t("limit", "межа"),
                l.unit("A")),
            None => l.t("Current", "Струм").into(),
        };
        big_value(&mut c[1], p, &current, a, room, i("pack_current"));
        let w = or_dash(o.watts, |w| format!("{w:.0} {}", l.unit("W")));
        big_value(&mut c[2], p, l.t("Power", "Потужність"), w, room, i("pack_power"));
    });
}

fn temps(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview) {
    let title = RichText::new(l.t("Temperatures", "Температури")).size(16.0).family(bold());
    ui.label(title.color(p.text));
    ui.add_space(6.0);
    // `temps` is T1..T5, then the MOSFET; an absent sensor is "NA" («немає»).
    let one = |t: Option<f64>| {
        t.map_or_else(|| l.t("NA", "немає").into(), |c| signed(c, 1).replace('+', ""))
    };
    let three = |i: [usize; 3]| match i.map(|i| o.temps[i]) {
        [None, None, None] => "—".into(),
        t => format!("{} °C", t.map(|t| or_dash(t, one)).join(" / ")),
    };
    help::row(ui, p, l, "T1 / T2 / MOSFET", "temperature_1", false, |ui| {
        value(ui, p, three([0, 1, 5]));
    });
    help::row(ui, p, l, "T3 / T4 / T5", "temperature_3", true, |ui| {
        value(ui, p, three([2, 3, 4]));
    });
}

/// The cells row: the bars, the difference, «›», one button to the Cells page; true when clicked.
/// `more`: its «i», which a balancer's page has above, by the difference itself.
fn cells_row(ui: &mut egui::Ui, p: Pal, l: Lang, c: &Cells, last: bool, more: bool) -> bool {
    let mut go = false;
    let help = |ui: &mut egui::Ui| match more {
        true => help::button(ui, p, l, "cell_delta"),
        false => {}
    };
    theme::row_after(ui, p, l.t("Cells", "Комірки"), last, help, |ui| {
        let parts = ui.scope(|ui| {
            ui.add(Label::new(RichText::new("›").size(18.0).color(p.muted)).selectable(false));
            value(ui, p, format!("{:.0} {}", c.spread_mv, l.unit("mV")));
            mini_cells(ui, p, c);
        });
        // Over its parts, a little wider than they are: the line round it touches none.
        let rect = parts.response.rect.expand2(vec2(6.0, 1.0));
        let r = ui.interact(rect, ui.unique_id().with("to cells"), Sense::click());
        let name = l.t("Open the Cells page", "Відкрити сторінку «Комірки»");
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        theme::outline(ui, p, &r, theme::R_SMALL);
        go = r.on_hover_cursor(CursorIcon::PointingHand).clicked();
    });
    go
}

/// The right card's rows; true when the cells row was clicked.
fn state(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview, c: &Cells) -> bool {
    let go = cells_row(ui, p, l, c, false, true);
    help::row(ui, p, l, l.t("Capacity", "Ємність"), "remaining_capacity", false, |ui| {
        let (of, ah) = (l.t("of", "з"), l.unit("Ah"));
        let n = |v| or_dash(v, |n: f64| format!("{n:.1}"));
        value(ui, p, match (o.remaining_ah, o.full_ah) {
            (None, None) => "—".into(),
            (left, all) => format!("{} {of} {} {ah}", n(left), n(all)),
        });
    });
    switches(ui, p, l, o, c);
    help::row(ui, p, l, l.t("Charge stage", "Етап заряду"), "charge_stage", false, |ui| {
        match o.stage {
            Some((en, uk)) => value(ui, p, l.t(en, uk)),
            None => ui.label(RichText::new("—").size(14.5).color(p.muted)),
        };
    });
    help::row(ui, p, l, l.t("Cycles, SOH", "Цикли, SOH"), "cycle_count", false, |ui| {
        value(ui, p, match (o.cycles, o.soh) {
            (None, None) => "—".into(),
            (n, soh) => {
                let soh = or_dash(soh, |x| format!("{x:.0} %"));
                format!("{}, {soh}", or_dash(n, |n| n.to_string()))
            }
        });
    });
    help::row(ui, p, l, l.t("Alarms", "Тривоги"), "alarms", true, |ui| {
        let (text, fg) = match &o.alarms {
            None => ("—".into(), p.muted),
            Some(a) if a.is_empty() => (l.t("none", "немає").to_string(), p.green),
            Some(a) => (a.len().to_string(), p.warn),
        };
        ui.label(RichText::new(text).size(14.5).family(bold()).color(fg));
    });
    // Each fault in words, with its release countdown.
    for a in o.alarms.iter().flatten() {
        ui.add_space(4.0);
        let fill = egui::Frame::new().fill(p.warn_bg).corner_radius(theme::R_BUTTON);
        fill.inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut text = format!("⚠ {}", l.t(&a.en, &a.uk));
            if let Some(s) = a.release_s {
                let (in_, s_) = (l.t("releases in", "зніметься через"), l.unit("s"));
                text += &format!(" · {in_} {s} {s_}");
            }
            ui.label(RichText::new(text).size(13.5).color(p.warn));
        });
    }
    go
}

/// The switches row's «i»: the charge MOS, the first of its pills.
const SWITCHES: &str = "charge_mos_on";

/// The switches row: the charge and discharge MOSFETs («—» for one whose state is not sent), the
/// pre-discharge while on and the balancer as pills, beside the label when they fit, else on a
/// line of their own under it.
fn switches(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview, c: &Cells) {
    type Pair = (&'static str, &'static str);
    // A MOSFET's pill: its name, the same when off (in words, not by the colour alone), the hover
    // when on and when off.
    let mos = |on: Option<bool>, [name, off, yes, no]: [Pair; 4]| {
        let t = |x: Pair| l.t(x.0, x.1);
        match on {
            Some(true) => (t(name).into(), p.green, p.green_bg, Some(t(yes))),
            Some(false) => (t(off).into(), p.danger, p.grey_bg, Some(t(no))),
            None => (format!("{} —", t(name)), p.muted, p.grey_bg, None),
        }
    };
    let balancer = if c.balancing {
        let text = format!("{} {}", l.t("Balancing", "Балансування"), c.balance_amps(l));
        (text, p.warn, p.warn_bg, None)
    } else if c.balancer_off {
        (l.t("Balancer off", "Балансир вимкнено").into(), p.muted, p.grey_bg, None)
    } else {
        (l.t("Balancer idle", "Балансир у спокої").into(), p.muted, p.grey_bg, None)
    };
    let precharge = o.precharge.then(|| {
        (l.t("Pre-charge", "Передзаряд").to_string(), p.warn, p.warn_bg, None)
    });
    let pills = [
        Some(mos(o.charge_mos, [
            ("Charge", "Заряд"),
            ("Charge off", "Заряд вимкн."),
            ("Charge MOSFET on", "MOSFET заряду увімкнений"),
            ("Charge MOSFET off", "MOSFET заряду вимкнений"),
        ])),
        Some(mos(o.discharge_mos, [
            ("Discharge", "Розряд"),
            ("Discharge off", "Розряд вимкн."),
            ("Discharge MOSFET on", "MOSFET розряду увімкнений"),
            ("Discharge MOSFET off", "MOSFET розряду вимкнений"),
        ])),
        precharge,
        Some(balancer),
    ];
    let pills: Vec<_> = pills.into_iter().flatten().collect();
    let label = l.t("Switches", "MOSFET і балансир");
    // The «i» and its gap.
    let i = help::SIZE + ui.spacing().item_spacing.x;
    // A pill is its text and 9 px on each side; 16 px at least between the label and them.
    let width = |t: &str, size, fam| {
        let font = FontId::new(size, fam);
        ui.ctx().fonts_mut(|f| f.layout_no_wrap(t.into(), font, p.text).size().x)
    };
    let gap = ui.spacing().item_spacing.x;
    let widths: Vec<f32> = pills.iter().map(|x| width(&x.0, 13.0, bold()) + 18.0 + gap).collect();
    let need: f32 = widths.iter().sum();
    let label_w = width(label, 14.5, FontFamily::Proportional) + i;
    let fits = label_w + 16.0 + need < ui.available_width();
    let add = |ui: &mut egui::Ui, (text, fg, bg, hover): &(String, _, _, Option<&str>)| {
        let r = ui.scope(|ui| pill(ui, text, *fg, *bg)).response;
        if let Some(h) = hover {
            r.on_hover_text(*h);
        }
    };
    if fits {
        // Right to left: the balancer first.
        let pills_rtl = |ui: &mut egui::Ui| pills.iter().rev().for_each(|x| add(ui, x));
        return help::row(ui, p, l, label, SWITCHES, false, pills_rtl);
    }
    // On lines of their own, left to right, as many on a line as fit (a pill is a frame: egui's
    // wrapping layout cannot move it whole to the next line).
    help::row(ui, p, l, label, SWITCHES, true, |_| {});
    let (max, mut from, mut used) = (ui.available_width(), 0, 0.0);
    for i in 0..=pills.len() {
        if i == pills.len() || (used + widths[i] > max && i > from) {
            ui.horizontal(|ui| pills[from..i].iter().for_each(|x| add(ui, x)));
            ui.add_space(3.0);
            (from, used) = (i, 0.0);
        }
        used += widths.get(i).copied().unwrap_or(0.0);
    }
    ui.add_space(1.0);
    separator(ui, p);
}

/// The cells as small bars: up for above the average (orange), down for below (blue).
fn mini_cells(ui: &mut egui::Ui, p: Pal, c: &Cells) {
    let w = c.cells.len() as f32 * 4.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
    for (i, x) in c.cells.iter().enumerate() {
        let h = 6.0 + (x.dev_mv as f32 * 4.0).clamp(-5.0, 9.0);
        let col = match x.dev_mv {
            d if d > 0.0 => p.hi,
            d if d < 0.0 => p.lo,
            _ => p.border,
        };
        let left = r.left() + i as f32 * 4.0;
        let bar = Rect::from_min_max(pos2(left, r.bottom() - h), pos2(left + 2.5, r.bottom()));
        ui.painter().rect_filled(bar, 0, col);
    }
}

/// "Cells 16", «16 комірок»: the word follows the number in Ukrainian.
fn cell_count(l: Lang, n: u32) -> String {
    let word = match (n % 10, n % 100) {
        (_, 11..=14) => "комірок",
        (1, _) => "комірка",
        (2..=4, _) => "комірки",
        _ => "комірок",
    };
    match l {
        Lang::En => format!("Cells {n}"),
        Lang::Uk => format!("{n} {word}"),
    }
}

/// The model and versions (once the device info is read), an older protocol by its name; the
/// cell count, the cell type the OVP suggests and the rated capacity, each if it is sent.
fn about(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview, info: Option<&Frame>) {
    if let Some(i) = info {
        let [m, hw, fw] = model::versions(i);
        let older = model::older(i).map_or_else(String::new, |n| format!("  ·  {n}"));
        note(ui, p, format!("{m}  ·  {hw} / {fw}{older}"), 14.0);
    }
    let parts = [
        o.cells.map(|n| cell_count(l, n)),
        o.cell_type.map(|t| format!("{} {t}", l.t("likely", "ймовірно"))),
        o.nominal_ah.map(|n| {
            let rated = l.t("rated capacity", "номінальна ємність");
            format!("{rated} {n:.0} {}", l.unit("Ah"))
        }),
    ];
    note(ui, p, parts.into_iter().flatten().collect::<Vec<_>>().join(", "), 13.0);
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::gui::testing::*;

    #[test]
    fn the_cell_count_in_ukrainian_plurals() {
        let uk = |n| cell_count(Lang::Uk, n);
        for (n, want) in [
            (1, "1 комірка"),
            (4, "4 комірки"),
            (11, "11 комірок"),
            (16, "16 комірок"),
            (21, "21 комірка"),
            (24, "24 комірки"),
        ] {
            assert_eq!(uk(n), want);
        }
        assert_eq!(cell_count(Lang::En, 1), "Cells 1");
    }

    /// The cells row's chart, difference and «›» are one button, which shows the mouse and the
    /// keyboard's focus; the row's other stop is its «i».
    #[test]
    fn the_small_cell_chart_is_one_button() {
        let c = model::cells(&(*TELEMETRY).into(), None);
        let n = each_shows_mouse_and_focus("the cells row", |ui, p| {
            cells_row(ui, p, Lang::En, &c, true, true);
        });
        assert_eq!(n, 2);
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

    /// An alarm of the second word alone is on the Overview as on the Status page.
    #[test]
    fn overview_and_status_agree_on_the_second_alarm_word() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (lang, want, none) in [
            (Lang::En, "Cell voltage too high", ["none", "No alarms"]),
            (Lang::Uk, "Зависока напруга комірки", ["немає", "Тривог немає"]),
        ] {
            let mut app = App::with(lang, Page::Overview, demo_hub(), Some(0));
            alarm(&mut app, 0, "user_alarms_2", 1 << 3);
            for page in [Page::Overview, Page::Status] {
                app.page = page;
                let all = drawn(&ctx, &mut app);
                // Status has a row a word too: its "none" of 0x12A0 is right there.
                let none = none[usize::from(page == Page::Status)];
                assert!(!all.lines().any(|t| t == none), "{page:?}: {all}");
                let named = all.lines().filter(|t| t.trim_start_matches("⚠ ") == want).count();
                assert_eq!(named, if page == Page::Status { 2 } else { 1 }, "{page:?}: {all}");
            }
        }
    }

    /// A MOSFET that is off says so in words, not by the colour alone.
    #[test]
    fn a_mosfet_that_is_off_says_so() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        for (lang, on, off) in [
            (Lang::En, ["Charge", "Discharge"], ["Charge off", "Discharge off"]),
            (Lang::Uk, ["Заряд", "Розряд"], ["Заряд вимкн.", "Розряд вимкн."]),
        ] {
            for bits in 0..4u8 {
                let mut app = App::with(lang, Page::Overview, demo_hub(), Some(0));
                let mut t = *TELEMETRY;
                poke(&mut t, "charge_mos_on", &[bits & 1]);
                poke(&mut t, "discharge_mos_on", &[bits >> 1]);
                app.hub.devices[0].telemetry = Some(t.into());
                let all = drawn(&ctx, &mut app);
                for k in 0..2 {
                    let is_on = bits >> k & 1 == 1;
                    let (want, not) = if is_on { (on[k], off[k]) } else { (off[k], on[k]) };
                    assert!(all.lines().any(|t| t == want), "{bits:02b}, no {want:?}: {all}");
                    assert!(!all.lines().any(|t| t == not), "{bits:02b}, {not:?}: {all}");
                }
            }
        }
    }
}
