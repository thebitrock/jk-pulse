//! The Status page: every telemetry field the Cells page does not show (the app's status tab),
//! then every set bit of the alarm word in words, with the release countdowns.

use super::i18n::Lang;
use super::model;
use super::theme::{GAP, Pal, bold, card, row, separator, value};
use eframe::egui::{self, Align, Layout, RichText};

pub fn show(ui: &mut egui::Ui, p: Pal, l: Lang, t: &[u8; 300]) {
    let rows = model::status_rows(t);
    card(ui, p, |ui| {
        for (i, (f, v)) in rows.iter().enumerate() {
            row(ui, p, l.t(f.label.0, f.label.1), i + 1 == rows.len(), |ui| {
                value(ui, p, l.shown(v, f.unit));
            });
        }
    });
    ui.add_space(GAP);
    let alarms = model::alarms(t);
    card(ui, p, |ui| {
        let title = RichText::new(l.t("Alarms and states", "Тривоги й стани")).size(16.0);
        ui.label(title.family(bold()).color(p.text));
        ui.add_space(6.0);
        if alarms.is_empty() {
            ui.label(RichText::new(l.t("none", "немає")).size(14.5).family(bold()).color(p.green));
        }
        for (i, a) in alarms.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.set_min_height(34.0);
                // A fault in the warning colour; a state ("fully charged") as plain text.
                let (fg, name) = (if a.fault { p.warn } else { p.text }, l.t(a.en, a.uk));
                let fam = if a.fault { bold() } else { egui::FontFamily::Proportional };
                let r = ui.label(RichText::new(name).size(14.5).family(fam).color(fg));
                r.on_hover_text(format!("0x12A0, {} {}", l.t("bit", "біт"), a.bit));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(s) = a.release_s {
                        let (in_, s_) = (l.t("releases in", "знімається через"), l.unit("s"));
                        let text = format!("{in_} {s} {s_}");
                        ui.label(RichText::new(text).size(14.5).color(p.muted));
                    }
                });
            });
            if i + 1 < alarms.len() {
                separator(ui, p);
            }
        }
    });
}
