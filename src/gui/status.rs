//! The Status page: every set bit of the alarm words in words, with the release countdowns, on
//! top; then every telemetry field the BMS sends and the Cells page does not show (the app's
//! status tab).

use super::help;
use super::i18n::Lang;
use super::model::{self, Alarm};
use super::theme::{GAP, Pal, bold, card, separator, value, value_wrap};
use eframe::egui::{self, Align, Layout, RichText};
use jkpulse::frame::Frame;
use jkpulse::values::Words;

pub fn show(ui: &mut egui::Ui, p: Pal, l: Lang, t: &Frame) {
    // With no alarm word sent nothing is said of alarms, "No alarms" least of all.
    if let Some(alarms) = model::alarms(t) {
        states(ui, p, l, &alarms);
        ui.add_space(GAP);
    }
    let rows = model::status_rows(t, l);
    card(ui, p, |ui| {
        for (i, (f, v)) in rows.iter().enumerate() {
            let last = i + 1 == rows.len();
            // The clock reads as a time here, so its label is the Device page's.
            let label = match f.key {
                "rtc" => ("BMS clock, UTC", "Годинник BMS, UTC"),
                _ => f.label,
            };
            help::row(ui, p, l, l.t(label.0, label.1), f.key, last, |ui| {
                // A bitmask's names wrap: none is cut off.
                match f.words() {
                    Some(Words::Bits(_) | Words::Indexes { .. }) => value_wrap(ui, p, v),
                    _ => value(ui, p, v),
                };
            });
        }
    });
}

/// The alarms and states in a card, or "No alarms".
fn states(ui: &mut egui::Ui, p: Pal, l: Lang, alarms: &[Alarm]) {
    if alarms.is_empty() {
        let none = RichText::new(l.t("No alarms", "Тривог немає")).size(14.5).family(bold());
        ui.label(none.color(p.green));
    } else {
        card(ui, p, |ui| {
            let title = RichText::new(l.t("Alarms and states", "Тривоги й стани")).size(16.0);
            ui.label(title.family(bold()).color(p.text));
            ui.add_space(6.0);
            for (i, a) in alarms.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.set_min_height(34.0);
                    // A fault in the warning colour; a state ("fully charged") as plain text.
                    let (fg, name) = (if a.fault { p.warn } else { p.text }, l.t(&a.en, &a.uk));
                    let fam = if a.fault { bold() } else { egui::FontFamily::Proportional };
                    let r = ui.label(RichText::new(name).size(14.5).family(fam).color(fg));
                    r.on_hover_text(format!("0x{:04X}, {} {}", a.addr, l.t("bit", "біт"), a.bit));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(s) = a.release_s {
                            let in_ = l.t("releases in", "зніметься через");
                            let text = format!("{in_} {s} {}", l.unit("s"));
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
}
