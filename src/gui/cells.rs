//! The Cells page as the approved mock-up: four tiles, then each cell's deviation from the
//! average as a bar about a centre line, its lead's resistance, and the explanation below.

use super::help;
use super::i18n::{Lang, signed};
use super::model::{self, Balance, Cell, Cells};
use super::theme::{self, Pal, bold, card, note};
use eframe::egui::{
    self, FontFamily, Label, Margin, Rect, RichText, Sense, Shape, Stroke, pos2, vec2,
};
use jkpulse::frame::Frame;

/// The page for the telemetry `t` and the settings `s` (once read).
pub fn show(ui: &mut egui::Ui, p: Pal, l: Lang, t: &Frame, s: Option<&Frame>) {
    let c = model::cells(t, s);
    if c.cells.is_empty() {
        note(ui, p, l.t("The BMS reports no cells.", "BMS не повідомляє про жодну комірку."), 14.5);
        return;
    }
    tiles(ui, p, l, &c);
    ui.add_space(12.0);
    card(ui, p, |ui| {
        // Two columns, the first half of the cells left (8 and 8 for 16).
        let rows = c.cells.len().div_ceil(2);
        ui.columns(2, |cols| {
            for (col, half) in cols.iter_mut().zip(c.cells.chunks(rows)) {
                for x in half {
                    cell(col, p, l, &c, x);
                }
            }
        });
    });
    ui.add_space(6.0);
    let mut text = format!(
        "{} ±{:.0} {}. {}",
        l.t(
            "The bar: deviation from the average, the scale's edge is",
            "Смужка: відхилення від середнього, край шкали"
        ),
        c.scale_mv,
        l.unit("mV"),
        l.t(
            "The blue cell is the lowest, the orange one the highest. On the right: the \
             deviation in mV and the balance wire's resistance.",
            "Синя комірка найнижча, помаранчева найвища. Праворуч відхилення в мВ і опір \
             балансувального дроту."
        ),
    );
    if c.cells.iter().any(|x| marked(c.balance, x).is_some()) {
        text += l.t(
            " The triangle by a number: the cell the balancer works on now.",
            " Трикутник біля номера: комірка, яку зараз балансують.",
        );
    }
    if c.cells.iter().any(|x| x.lead_fault) {
        text += l.t(
            " A highlighted resistance: the BMS reports an alarm on that wire.",
            " Виділений опір: BMS повідомляє про тривогу цього дроту.",
        );
    }
    note(ui, p, text, 12.5);
    // The help of what the rows show: they have no labels of their own.
    ui.horizontal_wrapped(|ui| {
        for key in ["cell_01", "lead_resistance_01", "lead_resistance_alarms"] {
            let f = jkpulse::fields::field(key).expect("in the table");
            note(ui, p, l.t(f.label.0, f.label.1), 12.5);
            help::button(ui, p, l, key);
            ui.add_space(10.0);
        }
    });
}

/// Spread, average, the lowest and highest cells, the balancer.
fn tiles(ui: &mut egui::Ui, p: Pal, l: Lang, c: &Cells) {
    // "№n" ("#n" in English) of the cell `f` picks.
    let no = |f: fn(&Cell) -> bool| match c.cells.iter().find(|x| f(x)) {
        Some(x) => format!("{}{}", l.t("#", "№"), x.n),
        None => "—".into(),
    };
    let balancer = if c.balancing {
        c.balance_amps(l)
    } else if c.balancer_off {
        l.t("off", "вимкнено").into()
    } else {
        l.t("idle", "у спокої").into()
    };
    let min_max = format!("{} / {}", no(|x| x.is_min), no(|x| x.is_max));
    // Each with the «i» of the field it shows.
    let tiles = [
        (l.t("Spread", "Розкид"), "cell_delta", format!("{:.0} {}", c.spread_mv, l.unit("mV"))),
        (l.t("Average", "Середнє"), "cell_average", format!("{:.3} {}", c.avg, l.unit("V"))),
        (l.t("Min / max", "Мін / макс"), "cell_min_index", min_max),
        (l.t("Balancer", "Балансир"), "balance_state", balancer),
    ];
    ui.columns(4, |cols| {
        for (col, (label, key, v)) in cols.iter_mut().zip(tiles) {
            let tile = egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border));
            let tile = tile.corner_radius(theme::R_CARD);
            tile.inner_margin(Margin::symmetric(12, 10)).show(col, |ui| {
                ui.set_width(ui.available_width());
                // Not justified as the columns are: the name's rect is its text's, the «i» by it.
                ui.vertical(|ui| {
                    let r = ui.label(RichText::new(label).size(13.0).color(p.muted));
                    help::beside(ui, p, l, key, &r);
                    ui.label(RichText::new(v).size(18.0).family(bold()).color(p.text));
                });
            });
        }
    });
}

/// One cell's row: number, balancing mark, voltage, deviation bar, deviation, lead resistance.
fn cell(ui: &mut egui::Ui, p: Pal, l: Lang, c: &Cells, x: &Cell) {
    let color = match () {
        _ if x.is_max => p.hi,
        _ if x.is_min => p.lo,
        _ => p.text,
    };
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        let n = RichText::new(x.n.to_string()).size(13.0);
        let n = n.color(if color == p.text { p.muted } else { color });
        // The mark takes the mock-up's 8 px gap between the number and the voltage (the gap
        // after a widget is the spacing in force when it is added): 22 + 0 + 7 + 1 = 30, the
        // voltage where the mock-up has it.
        let gap = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_sized(vec2(22.0, 20.0), Label::new(n));
        ui.spacing_mut().item_spacing.x = 1.0;
        mark(ui, l, c, x, color);
        ui.spacing_mut().item_spacing.x = gap;
        let v = RichText::new(format!("{:.3}", x.volts)).size(15.0).family(bold()).color(color);
        ui.add_sized(vec2(52.0, 20.0), Label::new(v));
        // The bar: the deviation from the centre line, to ± the scale at the ends.
        let bw = ui.available_width() - 120.0;
        let (r, _) = ui.allocate_exact_size(vec2(bw, 10.0), Sense::hover());
        ui.painter().rect_filled(r, 5, p.track);
        let mid = r.center().x;
        let len = (x.dev_mv / c.scale_mv).clamp(-1.0, 1.0) as f32 * r.width() / 2.0;
        if len.abs() > 0.5 {
            let (a, b) = if len > 0.0 { (mid, mid + len) } else { (mid + len, mid) };
            let bar = Rect::from_min_max(pos2(a, r.top()), pos2(b, r.bottom()));
            ui.painter().rect_filled(bar, 5, if len > 0.0 { p.hi } else { p.lo });
        }
        ui.painter().vline(mid, r.y_range().expand(3.0), Stroke::new(1.0, p.muted));
        let d = RichText::new(signed(x.dev_mv, 0)).size(13.0).color(p.muted);
        ui.add_sized(vec2(34.0, 20.0), Label::new(d));
        let mohm = format!("{:.0} {}", x.lead_mohm, l.unit("mΩ"));
        let (fg, family) =
            if x.lead_fault { (p.warn, bold()) } else { (p.muted, FontFamily::Proportional) };
        let lead = RichText::new(mohm).size(13.0).family(family).color(fg);
        let r = ui.add_sized(vec2(64.0, 20.0), Label::new(lead));
        if x.lead_fault {
            r.on_hover_text(l.t(
                "The BMS reports an alarm on this balance wire (0x128C)",
                "BMS повідомляє про тривогу цього балансувального дроту (0x128C)",
            ));
        }
    });
}

/// Whether `x` has the balancing triangle, and whether it points down (being discharged).
fn marked(balance: Balance, x: &Cell) -> Option<bool> {
    match balance {
        Balance::MaxDischarging if x.is_max => Some(true),
        Balance::MinCharging if x.is_min => Some(false),
        _ => None,
    }
}

/// A small triangle by the number of the cell the balancer works on: pointing down for the
/// highest cell being discharged, up for the lowest being charged. Its slot is in every row,
/// so the columns stay aligned.
fn mark(ui: &mut egui::Ui, l: Lang, c: &Cells, x: &Cell, color: egui::Color32) {
    let (r, resp) = ui.allocate_exact_size(vec2(7.0, 20.0), Sense::hover());
    let Some(down) = marked(c.balance, x) else { return };
    let hover = if down {
        l.t("The balancer is discharging this cell", "Балансир розряджає цю комірку")
    } else {
        l.t("The balancer is charging this cell", "Балансир заряджає цю комірку")
    };
    let (cx, cy, w) = (r.center().x, r.center().y, 3.5);
    let pts = if down {
        vec![pos2(cx - w, cy - 3.0), pos2(cx + w, cy - 3.0), pos2(cx, cy + 3.0)]
    } else {
        vec![pos2(cx - w, cy + 3.0), pos2(cx + w, cy + 3.0), pos2(cx, cy - 3.0)]
    };
    ui.painter().add(Shape::convex_polygon(pts, color, Stroke::NONE));
    resp.on_hover_text(hover);
}
