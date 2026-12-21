//! The Overview page as the approved mock-up: the SOC card and the temperatures left; cells,
//! capacity, switches, charge stage, cycles and alarms right, the model line below them.

use super::help;
use super::i18n::{Lang, signed};
use super::model::{self, Cells, Flow, Overview};
use super::theme::{
    self, GAP, Pal, big_value, bold, card, note, pill, separator, two_cols, value,
};
use eframe::egui::{
    self, Align, CursorIcon, FontFamily, FontId, Frame, Label, Layout, Margin, Rect, RichText,
    Sense, Stroke, StrokeKind, pos2, vec2,
};

/// The page for the telemetry `t`, the settings `s` and the device info (once read); true when
/// the cells row was clicked: the window then shows the Cells page.
pub fn show(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    t: &[u8; 300],
    s: &[u8; 300],
    info: Option<&[u8; 300]>,
) -> bool {
    let (o, c) = (model::overview(t, s), model::cells(t));
    let mut to_cells = false;
    let left = |ui: &mut egui::Ui| {
        card(ui, p, |ui| soc(ui, p, l, &o));
        ui.add_space(GAP);
        card(ui, p, |ui| temps(ui, p, l, &o));
    };
    let right = |ui: &mut egui::Ui| {
        card(ui, p, |ui| to_cells = state(ui, p, l, &o, &c));
        ui.add_space(GAP);
        card(ui, p, |ui| about(ui, p, l, &o, info));
    };
    two_cols(ui, 0.58, left, right);
    to_cells
}

/// SOC, the flow and the time to full or empty under it, the battery, V / A / W.
fn soc(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview) {
    let (flow, eta) = match o.flow {
        Flow::Charging => (l.t("Charging", "Заряджається"), l.t("to full", "до повного")),
        Flow::Discharging => {
            (l.t("Discharging", "Розряджається"), l.t("to empty", "до порожнього"))
        }
        Flow::Idle => (l.t("Idle", "Спокій"), ""),
    };
    let eta = o.time_left.map(|d| format!("{eta} ≈ {}", l.dur(d)));
    ui.horizontal(|ui| {
        let soc = RichText::new(format!("{:.0}", o.soc)).size(86.0).family(bold());
        ui.label(soc.color(p.text));
        ui.label(RichText::new("%").size(34.0).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // The flow and the time as one block, centred on the numeral's row.
            let rh = |size, fam| ui.ctx().fonts_mut(|f| f.row_height(&FontId::new(size, fam)));
            let mut h = rh(19.0, bold());
            if eta.is_some() {
                h += ui.spacing().item_spacing.y + rh(13.5, FontFamily::Proportional);
            }
            let size = vec2(ui.available_width(), h);
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Max), |ui| {
                ui.label(RichText::new(flow).size(19.0).family(bold()).color(p.muted));
                if let Some(e) = &eta {
                    note(ui, p, e, 13.5);
                }
            });
        });
    });
    // The battery: a body with the SOC's fill, a terminal at the right.
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let body = Rect::from_min_max(r.min, pos2(r.max.x - 7.0, r.max.y));
    ui.painter().rect_stroke(body, 7, Stroke::new(2.0, p.text), StrokeKind::Inside);
    let inner = body.shrink(5.0);
    let fill = (o.soc.clamp(0.0, 100.0) / 100.0) as f32;
    let fill = Rect::from_min_size(inner.min, vec2(inner.width() * fill, inner.height()));
    ui.painter().rect_filled(fill, 3, p.bar);
    let terminal = Rect::from_center_size(pos2(r.max.x - 2.5, r.center().y), vec2(5.0, 12.0));
    ui.painter().rect_filled(terminal, 1, p.text);
    ui.add_space(14.0);
    ui.columns(3, |c| {
        let v = format!("{:.2} {}", o.volts, l.unit("V"));
        let i = |key| move |ui: &mut egui::Ui, r: &egui::Response| help::beside(ui, p, l, key, r);
        // Room for the «i» right of each name; a long one ("Current, limit 100 A") gets it by
        // its value instead.
        let room = help::SIZE + c[0].spacing().item_spacing.x;
        big_value(&mut c[0], p, l.t("Voltage", "Напруга"), v, room, i("pack_voltage"));
        let a = format!("{} {}", signed(o.amps, 2), l.unit("A"));
        // While current flows, the protection it runs against: "Струм, межа 80 А".
        let current = match o.limit_a {
            Some(x) => format!("{}, {} {x:.0} {}", l.t("Current", "Струм"), l.t("limit", "межа"),
                l.unit("A")),
            None => l.t("Current", "Струм").into(),
        };
        big_value(&mut c[1], p, &current, a, room, i("pack_current"));
        let w = format!("{:.0} {}", o.watts, l.unit("W"));
        big_value(&mut c[2], p, l.t("Power", "Потужність"), w, room, i("pack_power"));
    });
}

fn temps(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview) {
    let title = RichText::new(l.t("Temperatures", "Температури")).size(16.0).family(bold());
    ui.label(title.color(p.text));
    ui.add_space(6.0);
    // `temps` is T1..T5, then the MOSFET; an absent sensor is "NA".
    let three = |i: [usize; 3]| {
        let t = i.map(|i| o.temps[i].map_or("NA".into(), |c| signed(c, 1).replace('+', "")));
        format!("{} °C", t.join(" / "))
    };
    help::row(ui, p, l, "T1 / T2 / MOSFET", "temperature_1", false, |ui| {
        value(ui, p, three([0, 1, 5]));
    });
    help::row(ui, p, l, "T3 / T4 / T5", "temperature_3", true, |ui| {
        value(ui, p, three([2, 3, 4]));
    });
}

/// The right card's rows; true when the cells row was clicked.
fn state(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview, c: &Cells) -> bool {
    let mut go = false;
    help::row(ui, p, l, l.t("Cells", "Комірки"), "cell_delta", false, |ui| {
        let more = Label::new(RichText::new("›").size(18.0).color(p.muted)).sense(Sense::click());
        go |= ui.add(more).on_hover_cursor(CursorIcon::PointingHand).clicked();
        value(ui, p, format!("{:.0} {}", c.spread_mv, l.unit("mV")));
        go |= mini_cells(ui, p, c).on_hover_cursor(CursorIcon::PointingHand).clicked();
    });
    help::row(ui, p, l, l.t("Capacity", "Ємність"), "remaining_capacity", false, |ui| {
        let (of, ah) = (l.t("of", "з"), l.unit("Ah"));
        value(ui, p, format!("{:.1} {of} {:.1} {ah}", o.remaining_ah, o.nominal_ah));
    });
    switches(ui, p, l, o, c);
    help::row(ui, p, l, l.t("Charge stage", "Стадія заряду"), "charge_stage", false, |ui| {
        match o.stage {
            Some((en, uk)) => value(ui, p, l.t(en, uk)),
            None => ui.label(RichText::new("—").size(14.5).color(p.muted)),
        };
    });
    help::row(ui, p, l, l.t("Cycles, SOH", "Цикли, SOH"), "cycle_count", false, |ui| {
        value(ui, p, format!("{}, {:.0} %", o.cycles, o.soh));
    });
    help::row(ui, p, l, l.t("Alarms", "Тривоги"), "alarms", true, |ui| {
        if o.alarms.is_empty() {
            ui.label(RichText::new(l.t("none", "немає")).size(14.5).family(bold()).color(p.green));
        } else {
            let n = RichText::new(o.alarms.len().to_string()).size(14.5).family(bold());
            ui.label(n.color(p.warn));
        }
    });
    // Each fault in words, with its release countdown.
    for a in &o.alarms {
        ui.add_space(4.0);
        let fill = Frame::new().fill(p.warn_bg).corner_radius(theme::R_BUTTON);
        fill.inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut text = format!("⚠ {}", l.t(a.en, a.uk));
            if let Some(s) = a.release_s {
                let (in_, s_) = (l.t("releases in", "знімається через"), l.unit("s"));
                text += &format!(" · {in_} {s} {s_}");
            }
            ui.label(RichText::new(text).size(13.5).color(p.warn));
        });
    }
    go
}

/// The switches row's «i»: the charge MOS, the first of its pills.
const SWITCHES: &str = "charge_mos_on";

/// The switches row: the charge and discharge MOSFETs, the pre-discharge while on and the
/// balancer as pills, beside the label when they fit, else on a line of their own under it.
fn switches(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview, c: &Cells) {
    type Pair = (&'static str, &'static str);
    // A MOSFET's pill: its name, the hover when on and when off.
    let mos = |on: bool, [name, yes, no]: [Pair; 3]| {
        let (fg, bg, hover) =
            if on { (p.green, p.green_bg, yes) } else { (p.danger, p.grey_bg, no) };
        (l.t(name.0, name.1).to_string(), fg, bg, Some(l.t(hover.0, hover.1)))
    };
    let balancer = if c.balancing {
        let ma = c.balance_a.abs() * 1000.0;
        let text = format!("{} {ma:.0} {}", l.t("Balancing", "Баланс"), l.unit("mA"));
        (text, p.warn, p.warn_bg, None)
    } else {
        (l.t("Balancer idle", "Баланс чекає").into(), p.muted, p.grey_bg, None)
    };
    let precharge = o.precharge.then(|| {
        (l.t("Pre-charge", "Передзаряд").to_string(), p.warn, p.warn_bg, None)
    });
    let pills = [
        Some(mos(o.charge_mos, [
            ("Charge", "Заряд"),
            ("Charge MOSFET on", "MOSFET заряду відкритий"),
            ("Charge MOSFET off", "MOSFET заряду закритий"),
        ])),
        Some(mos(o.discharge_mos, [
            ("Discharge", "Розряд"),
            ("Discharge MOSFET on", "MOSFET розряду відкритий"),
            ("Discharge MOSFET off", "MOSFET розряду закритий"),
        ])),
        precharge,
        Some(balancer),
    ];
    let pills: Vec<_> = pills.into_iter().flatten().collect();
    let label = l.t("Switches", "Ключі");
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
fn mini_cells(ui: &mut egui::Ui, p: Pal, c: &Cells) -> egui::Response {
    let w = c.cells.len() as f32 * 4.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, 16.0), Sense::click());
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
    resp
}

/// The model and versions (once the device info is read); the cell count, the cell type the
/// OVP suggests and the rated capacity.
fn about(ui: &mut egui::Ui, p: Pal, l: Lang, o: &Overview, info: Option<&[u8; 300]>) {
    if let Some(i) = info {
        let [m, hw, fw] = model::versions(i);
        note(ui, p, format!("{m}  ·  {hw} / {fw}"), 14.0);
    }
    let (cells, likely) = (l.t("Cells", "Комірок"), l.t("likely", "ймовірно"));
    let rated = l.t("rated capacity", "ємність за паспортом");
    let text = format!(
        "{cells} {}, {likely} {}, {rated} {:.0} {}",
        o.cells,
        o.cell_type,
        o.nominal_ah,
        l.unit("Ah")
    );
    note(ui, p, text, 13.0);
}
