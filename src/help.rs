//! Help for every field and command: what it is, what changing it does to the battery, the
//! range and the default where known, what to watch out for. The window shows it in a popup
//! by the label, the CLI with `jkpulse keys KEY`.
//!
//! The texts are drawn from the owner's article on the JK app's settings, the jkbms docs
//! (`register-map.md`, `capabilities.md`, `device-behaviour.md`, `serial-ports-and-can.md`,
//! `charging-and-soc.md`, `bluetooth-jk02.md`), the JK app inventory and the bench runs of this
//! client; nothing else. `Sure` rates what the text says the value is or does: seen on a device,
//! expected (read from the firmware or the app, not watched), or guessed (the text then says the
//! meaning is not confirmed). The article's suggested values are not repeated here.

use crate::fields::{
    COMMANDS, FIELDS, Field, Guard, Kind, command, field, group_uk, settings_groups, unit_uk,
};
use crate::values::{Name, Words};

/// How sure the help's account of the value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sure {
    /// Seen on a device (docs ✔, the article's "seen", this client's bench runs).
    Verified,
    /// Read from the firmware or the app, not watched on a device (docs ○).
    Expected,
    /// Known only by a label or assumed (docs ?): the text says it is not confirmed.
    Guessed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Help {
    /// (English, Ukrainian): a few plain sentences.
    pub text: (&'static str, &'static str),
    /// Where the text comes from: a tag for review, never shown.
    pub source: &'static str,
    pub sure: Sure,
}

/// The numbered keys that share one entry, keyed by their stem: `cell_01` … `cell_32` is
/// `cell_`.
const FAMILIES: [&str; 4] = ["cell_", "lead_resistance_", "wire_resistance_", "temperature_"];

/// The entry `key` reads: its own, or its family's.
fn entry_key(key: &str) -> &str {
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    let numbered = |s: &&str| key.strip_prefix(*s).is_some_and(digits);
    FAMILIES.into_iter().find(numbered).unwrap_or(key)
}

/// The help of field or command `key`; `None` for a key the tables do not have.
pub fn help(key: &str) -> Option<Help> {
    if field(key).is_none() && command(key).is_none() {
        return None;
    }
    let k = entry_key(key);
    TABLE.iter().find(|(x, _)| *x == k).map(|&(_, h)| h)
}

/// The line under the text, from the tables (never a value read from a BMS): the range and
/// unit, the write guard and "not verified" when the write was not tried on a device, the
/// register and the write code, how sure the text is. Ukrainian when `uk`.
pub fn facts(key: &str, uk: bool) -> Option<String> {
    facts_for(key, uk, true)
}

/// The text of `key`'s help for a device that is only read: a field's without the sentences on
/// what the firmware accepts ("Range 2–600 s; the presets set 60 s.") and on writing, which are
/// JK02_32S's; a command's whole.
pub fn read_text(key: &str, uk: bool) -> Option<String> {
    let h = help(key)?;
    if field(key).is_none() {
        return Some(if uk { h.text.1 } else { h.text.0 }.into());
    }
    let (text, range, words) = match uk {
        true => (h.text.1, "Діапазон ", ["прошивка приймає", "запис", "запиш"]),
        false => (h.text.0, "Range ", ["the firmware accepts", "write", "written"]),
    };
    let own = |s: &&str| {
        let low = s.to_lowercase();
        !s.starts_with(range) && !words.iter().any(|w| low.contains(w))
    };
    Some(text.split_inclusive(". ").filter(own).collect::<String>().trim_end().into())
}

/// `facts`; for a device that is only read (not `writes`) the unit and how sure the meaning is,
/// no more: the range, the write, its code and the register are JK02_32S's, and on a BMS that
/// speaks another protocol the same code may do something else.
pub fn facts_for(key: &str, uk: bool, writes: bool) -> Option<String> {
    let t = |en: &'static str, ukr: &'static str| if uk { ukr } else { en };
    let mut out = Vec::new();
    if let Some(f) = field(key) {
        let unit = if uk { unit_uk(f.unit) } else { f.unit };
        let w = f.write.as_ref();
        // A switch's or a list's range is its choices. The cell count's top is the board's own
        // (as `Field::warnings` has it); the pack address is the DIP switches' (0x24 refused).
        let code = w.map(|w| w.code);
        match w.and_then(|w| w.range).filter(|_| writes && f.words().is_none()) {
            Some(_) if code == Some(0x24) => {}
            Some((lo, _)) if code == Some(0x1C) => {
                out.push(format!("{lo}…{}", t("the board's maximum", "максимум плати")))
            }
            Some((lo, hi)) => out.push(format!("{lo}…{hi} {unit}").trim_end().replace('-', "−")),
            None if !unit.is_empty() => out.push(format!("{} {unit}", t("unit", "одиниця"))),
            None => {}
        }
        let mut write = match w.map(|w| w.guard) {
            None => t("read only", "лише читання").to_string(),
            Some(Guard::Normal) => t("write: Normal", "запис: звичайний").into(),
            Some(Guard::Careful { .. }) => t("write: Careful", "запис: обережний").into(),
            Some(Guard::Service { .. }) => t("write: Service", "запис: службовий").into(),
        };
        if w.is_some_and(|w| !w.verified) {
            write += t(", not verified", ", не перевірено");
        }
        if writes {
            out.push(write);
        }
        let mut at = format!("{} 0x{:04X}", t("register", "регістр"), f.addr);
        if let Kind::Bit { bit, .. } = f.kind {
            at += &format!(", {} {bit}", t("bit", "біт"));
        }
        if let Some(w) = w {
            at += &format!(", {} 0x{:02X}", t("code", "код"), w.code);
        }
        if writes {
            out.push(at);
        }
    } else {
        let c = command(key)?;
        if let Some((lo, hi)) = c.range.filter(|_| writes) {
            out.push(format!("{lo}…{hi} {}", if uk { unit_uk(c.unit) } else { c.unit }));
        }
        let mut what = t("Service command", "службова команда").to_string();
        if writes && !c.verified {
            what += t(", not verified", ", не перевірено");
        }
        out.push(what);
        if writes {
            out.push(format!("{} 0x{:02X}", t("code", "код"), c.code));
        }
    }
    if let Some(h) = help(key) {
        out.push(match h.sure {
            Sure::Verified => t("meaning: seen on a device", "зміст: перевірено на пристрої"),
            Sure::Expected => {
                t("meaning: not checked on a device", "зміст: на пристрої не перевірено")
            }
            Sure::Guessed => t("meaning: not confirmed", "зміст: не підтверджено"),
        }
        .into());
    }
    Some(out.join(" · "))
}

/// The window's pages that show fields or commands, as its tabs name them (English,
/// Ukrainian), in the order of the reference (`reference_markdown`).
pub const PAGES: [(&str, &str); 5] = [
    ("Settings", "Налаштування"),
    ("Status", "Стан"),
    ("Cells", "Комірки"),
    ("Device", "Пристрій"),
    ("Service", "Сервіс"),
];

/// The numbered fields that share `f`'s entry (`f` alone when it has no family), in table order.
fn family(f: &Field) -> Vec<&'static Field> {
    let stem = entry_key(f.key);
    FIELDS.iter().filter(|g| entry_key(g.key) == stem).collect()
}

/// The values of a coded field in words: a switch's, a list's (the names the BMS sends but the
/// window never offers marked) or a bitmask's bits; a long list folded. Empty for a plain
/// number, and for a bitmask of numbers (its text says how it reads).
fn values(f: &Field, uk: bool) -> String {
    let t = |en: &'static str, ukr: &'static str| if uk { ukr } else { en };
    let name = |n: &Name| if uk { n.2 } else { n.1 };
    let (lead, rows): (&str, Vec<(String, String)>) = match f.words() {
        Some(Words::Switch | Words::YesNo) => {
            let word = |n: u8| f.word(n.into(), uk).unwrap_or_default();
            (t("Values", "Значення"), (0..2).map(|n| (n.to_string(), word(n))).collect())
        }
        Some(Words::Names { names, hidden, .. }) => {
            let never = t(" (never offered)", " (не пропонується)");
            let shown = names.iter().map(|n| (n, ""));
            let mut all: Vec<_> = shown.chain(hidden.iter().map(|n| (n, never))).collect();
            all.sort_by_key(|(n, _)| n.0);
            let row = |(n, mark): (&Name, &str)| {
                (n.0.to_string(), format!("{}{mark}", name(n)))
            };
            (t("Values", "Значення"), all.into_iter().map(row).collect())
        }
        Some(Words::Bits(names)) => {
            let row = |n: &Name| (format!("{} {}", t("bit", "біт"), n.0), name(n).to_string());
            (t("Bits", "Біти"), names.iter().map(row).collect())
        }
        _ => return String::new(),
    };
    let line = |(n, w): &(String, String)| format!("{n} — {w}");
    match rows.len() {
        0..=4 => {
            let all: Vec<_> = rows.iter().map(line).collect();
            format!("**{lead}:** {}", all.join(" · "))
        }
        n => {
            let all: Vec<_> = rows.iter().map(|r| format!("- {}", line(r))).collect();
            match n {
                0..=8 => format!("**{lead}:**\n\n{}", all.join("\n")),
                _ => format!(
                    "<details>\n<summary>{lead} ({n})</summary>\n\n{}\n\n</details>",
                    all.join("\n")
                ),
            }
        }
    }
}

/// The key line of an entry: the key in code; a family's first and last key, how many there
/// are and their registers (all of them when five or fewer, else the first and the last).
fn keys_line(members: &[&Field], uk: bool) -> String {
    let (first, last) = (members[0], members[members.len() - 1]);
    if members.len() == 1 {
        return format!("`{}`", first.key);
    }
    let reg = |f: &Field| format!("0x{:04X}", f.addr);
    let at = match members.len() {
        0..=5 => members.iter().map(|f| reg(f)).collect::<Vec<_>>().join(", "),
        _ => format!("{} … {}", reg(first), reg(last)),
    };
    let (keys, registers) = if uk { ("ключів", "регістри") } else { ("keys", "registers") };
    format!("`{}` … `{}` ({keys}: {}; {registers} {at})", first.key, last.key, members.len())
}

/// One entry: the label, the key line, the help text, the values, the facts line in small type.
fn entry(out: &mut String, uk: bool, label: &str, keys: &str, key: &str, values: &str) {
    *out += &format!("### {label}\n\n{keys}\n\n");
    if let Some(h) = help(key) {
        *out += &format!("{}\n\n", if uk { h.text.1 } else { h.text.0 });
    }
    if !values.is_empty() {
        *out += &format!("{values}\n\n");
    }
    if let Some(line) = facts(key, uk) {
        *out += &format!("<sub>{line}</sub>\n\n");
    }
}

/// The field reference as a Markdown page (`docs/fields.md`, Ukrainian `docs/fields.uk.md`):
/// every field by the window's page and group, then every command, each with its help text, its
/// values in words and its facts line. Generated: the test `docs_are_current` keeps the files
/// equal to this.
pub fn reference_markdown(uk: bool) -> String {
    let t = |en: &'static str, ukr: &'static str| if uk { ukr } else { en };
    // The sections: (page, group); the Service page has no group, its commands are the section.
    let mut sections: Vec<(usize, Option<&'static str>)> =
        settings_groups().map(|g| (0, Some(g))).collect();
    sections.extend([(1, Some("Status")), (2, Some("Cells")), (3, Some("Device")), (4, None)]);
    // The section's name, and its anchor (ASCII, one for both languages).
    let named = |&(page, group): &(usize, Option<&'static str>)| {
        let (en, ukr) = PAGES[page];
        let sub = match (page, group) {
            (0, Some(g)) => Some((g, group_uk(g))),
            (4, _) => Some(("Commands", "Команди")),
            _ => None,
        };
        let title = match sub {
            Some((e, u)) => format!("{}: {}", t(en, ukr), t(e, u)),
            None => t(en, ukr).to_string(),
        };
        let id = [Some(en), sub.map(|s| s.0)].into_iter().flatten().collect::<Vec<_>>();
        (title, id.join("-").to_lowercase().replace(' ', "-"), sub.map(|s| t(s.0, s.1)))
    };

    let mut toc = String::new();
    for (page, group) in [0, 1, 2, 3, 4].map(|p| (p, sections.iter().filter(move |s| s.0 == p))) {
        let links: Vec<_> = group
            .map(|s| {
                let (title, id, sub) = named(s);
                format!("[{}](#{id})", sub.filter(|_| s.0 == 0).unwrap_or(&title))
            })
            .collect();
        toc += &match page {
            0 => format!("- **{}**: {}\n", t(PAGES[0].0, PAGES[0].1), links.join(" · ")),
            _ => format!("- {}\n", links.join(" · ")),
        };
    }

    let mut body = String::new();
    for s in &sections {
        let (title, id, _) = named(s);
        body += &format!("## <a id=\"{id}\"></a>{title}\n\n");
        match s.1 {
            Some(g) => {
                for f in FIELDS.iter().filter(|f| f.group == g) {
                    let members = family(f);
                    if members[0].key != f.key {
                        continue; // a numbered family has one entry, at its first key
                    }
                    let label = match members.len() {
                        1 => t(f.label.0, f.label.1).to_string(),
                        _ => {
                            let l = t(f.label.0, f.label.1);
                            l.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ').into()
                        }
                    };
                    entry(&mut body, uk, &label, &keys_line(&members, uk), f.key, &values(f, uk));
                }
            }
            None => {
                for c in COMMANDS {
                    let label = t(c.label.0, c.label.1);
                    entry(&mut body, uk, label, &format!("`{}`", c.key), c.key, "");
                }
            }
        }
    }

    let head = t(
        "# JK Pulse: every field and command\n\n\
         [Українська](fields.uk.md)\n\n\
         > Generated from `src/help.rs` by `JKPULSE_WRITE_DOCS=1 cargo test docs_are_current`; \
         do not edit by hand.\n\n\
         The readings, settings and commands of a JK-PB BMS that JK Pulse knows, each with the \
         text the window shows behind the \"i\" button by its label (`jkpulse keys KEY` prints it \
         too). The entries follow the window's pages: the Settings page by group, then Status, \
         Cells, Device, and the commands of the Service page. A numbered family such as \
         `cell_01` … `cell_32` has one entry; the register in its small line is its first \
         key's.\n\n\
         An older device sends less: firmware 14 lacks the charge stage, firmware 11 to 13 \
         some readings and settings, firmware 10 and older and the active balancers more still. \
         JK Pulse shows only what the device sends: [which devices send what](devices.md).\n\n\
         **The small line under an entry**, taken from the field table:\n\n\
         - *a unit or a range*: what the firmware accepts (for a calibration, what the JK app \
         takes), in the unit shown. A value outside it only gets a warning: the BMS is the \
         judge.\n\
         - *read only*, or the guard of the write: *Normal*; *Careful* (the window shows the \
         consequence and asks for the tick \"I understand\"); *Service* (the device's name must \
         be typed). *Not verified*: that write was not yet tried on a device.\n\
         - *register* (the address of the value in the BMS, and the bit when the field is one \
         bit of a word) and *code* (the JK02 write code).\n\
         - *meaning*: how sure the text is. *Seen on a device*; *not checked on a device* (read \
         from the firmware or the app); *not confirmed* (a guess, which the text says).\n\n\
         \"Seen on a device\" and \"verified\" refer to a JK-PB2A16S20P with firmware V19.30; \
         another model or firmware may differ. The protocol itself is written down at \
         [github.com/thebitrock/jkbms](https://github.com/thebitrock/jkbms).\n\n\
         ## Contents\n\n",
        "# JK Pulse: усі поля й команди\n\n\
         [English](fields.md)\n\n\
         > Створено з `src/help.rs` командою `JKPULSE_WRITE_DOCS=1 cargo test docs_are_current`; \
         вручну не редагувати.\n\n\
         Показники, налаштування й команди BMS JK-PB, які знає JK Pulse, кожне з текстом, що \
         вікно показує за значком «i» біля назви (`jkpulse keys KEY` друкує його англійською). \
         Записи \
         йдуть за сторінками вікна: сторінка «Налаштування» за групами, потім «Стан», \
         «Комірки», «Пристрій» і команди сторінки «Сервіс». Нумерована родина на зразок \
         `cell_01` … `cell_32` має один запис; регістр у його малому рядку — першого ключа.\n\n\
         Старіші пристрої надсилають менше: прошивка 14 — без етапу заряду, прошивки 11–13 — \
         без частини показників і налаштувань, а прошивка 10 і старіші та активні балансири — ще \
         менше. JK Pulse показує лише те, що надсилає пристрій: [що надсилає який пристрій](devices.uk.md).\n\n\
         **Малий рядок під записом** береться з таблиці полів:\n\n\
         - *одиниця або межі*: що приймає прошивка (для калібрування — що приймає застосунок \
         JK), в одиниці, яку показано. Значення поза межами лише викликає попередження: суддя — \
         BMS.\n\
         - *лише читання* або рівень захисту запису: *звичайний*; *обережний* (вікно показує \
         наслідок і просить позначку «Я розумію»); *службовий* (потрібно ввести назву \
         пристрою). *Не перевірено*: цей запис ще не пробували на пристрої.\n\
         - *регістр* (адреса значення в BMS, і біт, коли поле — один біт слова) та *код* (код \
         запису JK02).\n\
         - *зміст*: наскільки певний текст. *Перевірено на пристрої*; *на пристрої не \
         перевірено* (з прошивки чи застосунку); *не підтверджено* (здогад, про що каже \
         текст).\n\n\
         «Перевірено на пристрої» і «перевірено» стосуються JK-PB2A16S20P з прошивкою V19.30; \
         інша модель чи прошивка можуть відрізнятися. Сам протокол описано на \
         [github.com/thebitrock/jkbms](https://github.com/thebitrock/jkbms).\n\n\
         ## Зміст\n\n",
    );
    format!("{head}{toc}\n{body}").trim_end().to_string() + "\n"
}

use Sure::{Expected as E, Guessed as G, Verified as V};

const fn h(sure: Sure, source: &'static str, en: &'static str, uk: &'static str) -> Help {
    Help { text: (en, uk), source, sure }
}

/// Every entry: a field key, a command key or a family stem (`FAMILIES`).
#[rustfmt::skip]
static TABLE: &[(&str, Help)] = &[
    // Cells
    ("cell_", h(V, "register-map 3 (0x1200); device-behaviour 1",
        "The voltage of one cell, as the BMS measures it on that cell's balance lead. Slots past \
         the cell count read 0. The protections look at single cells (from the firmware): any \
         cell above Cell OVP stops charging, any below Cell UVP stops discharging, so one cell \
         that drifts away from the others decides for the whole battery.",
        "Напруга однієї комірки, як її вимірює BMS на балансувальному дроті цієї комірки. Позиції \
         за межами кількості комірок показують 0. Захисти дивляться на окремі комірки (з \
         прошивки): будь-яка комірка вище OVP зупиняє заряд, будь-яка нижче UVP зупиняє розряд, \
         тож одна комірка, що відбилася від решти, вирішує за всю батарею.")),
    ("cell_mask", h(V, "register-map 3 (0x1240)",
        "Which cell slots hold a cell, as cell numbers counted from 1: bit n set means cell n + 1 \
         is present. The Cells page shows only the cells listed here. Read only.",
        "Які позиції комірок зайняті, номерами комірок від 1: встановлений біт n означає, що \
         комірка n + 1 є. Сторінка «Комірки» показує лише перелічені тут комірки. Лише для \
         читання.")),
    ("cell_average", h(V, "register-map 3 (0x1244)",
        "The average of the cell voltages, as the BMS computes it, in V. The Cells page draws \
         each cell's bar as its difference from this average.",
        "Середня напруга комірок, як її рахує BMS, у В. Сторінка «Комірки» малює смужку кожної \
         комірки як її відхилення від цього середнього.")),
    ("cell_delta", h(V, "register-map 2.1, 3 (0x1246); device-behaviour 6; article homeCells",
        "The difference between the highest and the lowest cell, in V. The balancer starts when \
         it exceeds the balance trigger delta while the cells are above the balance start \
         voltage. The device measures it itself: it may differ by a few mV from the highest less \
         the lowest voltage shown. A difference that grows near full charge is the first sign \
         that the cells drift apart.",
        "Різниця між найвищою і найнижчою коміркою, у В. Балансир вмикається, коли вона перевищує \
         різницю для запуску, поки комірки вище за напругу початку балансування. Пристрій \
         вимірює її сам, тож вона може на кілька мВ відрізнятися від різниці показаних напруг. \
         Різниця, що росте біля повного заряду, — перша ознака, що комірки розходяться.")),
    ("cell_max_index", h(V, "register-map 3 (0x1248); bench 2026-12-21 (index from 0)",
        "Which cell is the highest now, counted from 0 as the BMS sends it (0 is cell 1); a bench \
         run confirmed that the count starts at 0. The window marks in orange the highest of the \
         voltages it shows, which may be another cell.",
        "Яка комірка зараз найвища, з відліком від 0, як її передає BMS (0 — це комірка 1); \
         перевірка на стенді підтвердила відлік від 0. Вікно позначає помаранчевим найвищу з \
         показаних напруг, і це може бути інша комірка.")),
    ("cell_min_index", h(V, "register-map 3 (0x1248); bench 2026-12-21 (index from 0)",
        "Which cell is the lowest now, counted from 0 as the BMS sends it (0 is cell 1); a bench \
         run confirmed that the count starts at 0. The window marks in blue the lowest of the \
         voltages it shows, which may be another cell.",
        "Яка комірка зараз найнижча, з відліком від 0, як її передає BMS (0 — це комірка 1); \
         перевірка на стенді підтвердила відлік від 0. Вікно позначає синім найнижчу з \
         показаних напруг, і це може бути інша комірка.")),
    ("lead_resistance_", h(V, "register-map 3 (0x124A); device-behaviour 6",
        "The resistance of one cell's balance lead (the thin sense wire from the BMS to the \
         cell), as the BMS measures it, in mΩ. A high value points to a poor crimp or a loose \
         connector. A lead over the BMS's limit sets its bit in the lead alarms and alarm bit 0; \
         the limit itself is not published.",
        "Опір балансувального дроту однієї комірки (тонкого вимірювального дроту від BMS до \
         комірки), як його вимірює BMS, у мОм. Високе значення вказує на поганий обтиск або \
         ослаблений роз'єм. Дріт понад межу BMS вмикає свій біт у тривогах дротів і біт тривоги \
         0; саму межу не опубліковано.")),
    ("lead_resistance_alarms", h(V, "register-map 3 (0x128C); device-behaviour 6",
        "Which balance leads the BMS reports as over its resistance limit, by cell number counted \
         from 1: bit n is the lead of cell n + 1. A set bit also sets alarm bit 0, \"Balance-wire \
         resistance abnormal\". The Cells page highlights those resistances; check the crimp and \
         the connector of a flagged lead.",
        "Які балансувальні дроти, за словами BMS, мають завеликий опір, за номером комірки від 1: \
         біт n — дріт комірки n + 1. Встановлений біт вмикає й біт тривоги 0, «Опір \
         балансувального дроту поза нормою». Сторінка «Комірки» виділяє такі опори; перевірте \
         обтиск і роз'єм позначеного дроту.")),
    ("balance_state", h(G,
        "app inventory 1.5; register-map 3 (0x12A6); capabilities equStatus; Task 11 ruling",
        "What the balancer is doing: 0 off; 1 and 2 at work, named as the JK app's own screen \
         shows them (1: on the highest cell, discharging it; 2: on the lowest cell, charging it); \
         3 on. The register map words 1 and 2 the other way round, so which is which is not \
         confirmed on a device. The current it moves is the balance current.",
        "Що робить балансир: 0 — вимкнено; 1 і 2 — працює, назви як на власному екрані застосунку \
         JK (1 — на найвищій комірці, розряджає її; 2 — на найнижчій, заряджає її); 3 — \
         увімкнено. Карта регістрів описує 1 і 2 навпаки, тож що є що, на пристрої не \
         підтверджено. Струм, який він переносить, — «Струм балансування».")),
    ("balance_current", h(V, "register-map 3 (0x12A4); device-behaviour 6",
        "The current the balancer is moving between cells now, in A; 0 while it rests. It stays \
         within the max balance current.",
        "Струм, який балансир зараз переносить між комірками, в А; 0, поки він не працює. Він не \
         виходить за «Найбільший струм балансування».")),

    // Status
    ("pack_voltage", h(V, "register-map 3 (0x1290); charging-and-soc 2.1",
        "The battery's voltage, in V: the sum of the cell voltages (within 1 mV on a test \
         device). The charge stages compare it with RCV × cells and with the SOC 100 % voltage × \
         cells. A voltage calibration rescales it.",
        "Напруга батареї, у В: сума напруг комірок (на тестовому пристрої — з точністю до 1 мВ). \
         Етапи заряду порівнюють її з RCV × кількість комірок і з напругою SOC 100 % × кількість \
         комірок. Калібрування напруги змінює її масштаб.")),
    ("pack_current", h(V, "register-map 3 (0x1298); charging-and-soc 1.4",
        "The current into or out of the battery, in A: plus while charging, minus while \
         discharging. The BMS counts charge with it (the state of charge between 1 and 99 % is \
         that count), so a wrong current calibration shows here and in the state of charge.",
        "Струм у батарею або з неї, в А: плюс під час заряду, мінус під час розряду. З нього BMS \
         рахує заряд (рівень заряду між 1 і 99 % — це саме цей підрахунок), тож хибне \
         калібрування струму видно і тут, і в рівні заряду.")),
    ("pack_power", h(V, "register-map 3 (0x1294)",
        "The power into or out of the battery, in W, without a sign: the current's sign says \
         which way it flows.",
        "Потужність у батарею або з неї, у Вт, без знака: напрям показує знак струму.")),
    ("soc", h(V, "register-map 3 (0x12A6); charging-and-soc 1.4, 2.1; device-behaviour 2.1",
        "The state of charge, in %: the remaining capacity against the full-charge capacity, \
         rounded to a whole percent. Between 1 and 99 % the BMS counts it from the current; 100 % \
         and 0 % are set by the cell voltages (the SOC 100 % and SOC 0 % voltages). It can wait \
         at 99 % until the next full charge.",
        "Рівень заряду, у %: залишок ємності відносно ємності повного заряду, округлений до \
         цілого відсотка. Між 1 і 99 % BMS рахує його зі струму; 100 % і 0 % ставлять напруги \
         комірок (напруги SOC 100 % і SOC 0 %). Він може чекати на 99 % до наступного повного \
         заряду.")),
    ("remaining_capacity", h(V, "register-map 3 (0x12A8); device-behaviour 2",
        "The charge the BMS counts as left in the battery, in Ah. It is counted from the current, \
         set to full by the SOC 100 % rule, and estimated afresh from the cell voltages when the \
         nominal capacity is written or a preset is loaded. The Overview shows it out of the full \
         charge capacity, the one the BMS counts as full now, and counts the time to full to \
         that; if the BMS does not give it, the nominal capacity stands there.",
        "Заряд, який BMS вважає залишком у батареї, в А·год. Він рахується зі струму, стає повним \
         за правилом SOC 100 % і оцінюється заново з напруги комірок, коли записують номінальну \
         ємність або завантажують набір. На «Огляді» він стоїть поруч з ємністю повного заряду, \
         тобто тією, яку BMS вважає повною зараз, і час до повного заряду рахується до неї; якщо \
         BMS її не повідомляє, там стоїть номінальна ємність.")),
    ("full_charge_capacity", h(V, "register-map 3 (0x12AC); device-behaviour 2.2",
        "The capacity the BMS counts as full, in Ah: the state of charge is the remaining \
         capacity against it. After a write of the nominal capacity it equals that value (seen on \
         a device).",
        "Ємність, яку BMS вважає повною, в А·год: рівень заряду — це залишок відносно неї. Після \
         запису номінальної ємності вона дорівнює їй (перевірено на пристрої).")),
    ("cycle_count", h(V, "register-map 3 (0x12B0); device-behaviour 2.1; article stCycles",
        "How many charge cycles the BMS has counted. A test battery of 100 Ah showed 2 cycles \
         with 233 Ah charged in its life.",
        "Скільки циклів заряду нарахувала BMS. Тестова батарея на 100 А·год показувала 2 цикли \
         при 233 А·год, заряджених за все життя.")),
    ("total_cycle_capacity", h(V, "register-map 3 (0x12B4); device-behaviour 2.1",
        "All the charge the battery has taken in its life, in Ah, as the BMS has counted it.",
        "Увесь заряд, який батарея прийняла за своє життя, в А·год, як його нарахувала BMS.")),
    ("soh", h(V, "register-map 3 (0x12B8), 5 (0x1632)",
        "The state of health, in %, as the BMS reports it. How the BMS works it out is not \
         published; the test batteries read 100 %. Firmware V19.36 and later can set it with the \
         SOH calibration command; V19.30 cannot.",
        "Стан батареї (SOH), у %, як його повідомляє BMS. Як BMS його рахує, не опубліковано; \
         тестові батареї показували 100 %. Прошивки з V19.36 можуть задавати його командою \
         калібрування SOH; V19.30 — ні.")),
    ("precharge_on", h(V, "register-map 3 (0x12B8)",
        "On while the discharge pre-charge runs; by its label, that is the \"Discharge pre-charge \
         time\" before the discharge MOS turns fully on.",
        "«Увімкнено», поки триває передзаряд перед розрядом; за підписом, це «Час передзаряду \
         перед розрядом», перш ніж MOS розряду ввімкнеться повністю.")),
    ("charge_mos_on", h(V, "register-map 3 (0x12C0); device-behaviour 1",
        "Whether the charge MOS is on now. It is on only while the charge MOS enable switch is On \
         and no protection holds it off, so Off with the switch On means a protection or a fault \
         is active.",
        "Чи ввімкнено зараз MOS заряду. Він увімкнений, лише поки «Дозвіл MOS заряду» увімкнено і \
         жоден захист його не тримає, тож «Вимкнено» при ввімкненому дозволі означає, що діє \
         захист або несправність.")),
    ("discharge_mos_on", h(V, "register-map 3 (0x12C0); device-behaviour 1",
        "Whether the discharge MOS is on now: Off means the load gets no power from this battery. \
         It is on only while the discharge MOS enable switch is On and no protection holds it \
         off.",
        "Чи ввімкнено зараз MOS розряду: «Вимкнено» означає, що навантаження не отримує живлення \
         від цієї батареї. Він увімкнений, лише поки «Дозвіл MOS розряду» увімкнено і жоден \
         захист його не тримає.")),
    ("mos_temperature", h(V, "register-map 3 (0x128A); article stMos",
        "The temperature of the board's power MOSFETs, in °C. Above the MOS over-temperature both \
         charging and discharging stop (from the firmware). The JK app calls it \"CMOS Temp.\".",
        "Температура силових MOSFET плати, у °C. Вище за «Перегрів MOS» зупиняються і заряд, і \
         розряд (з прошивки). Застосунок JK називає її «CMOS Temp.».")),
    ("temperature_", h(V, "register-map 3 (0x129C, 0x12F8); app inventory 1.5",
        "One of up to five battery temperature sensors (T1–T5), in °C. NA means the sensor is not \
         fitted or not reported. The battery temperature protections (too hot or too cold to \
         charge or discharge) and the heater use these readings; the MOS sensor is separate.",
        "Один із щонайбільше п'яти датчиків температури батареї (T1–T5), у °C. «немає» (у CSV і \
         командному рядку — NA) — датчик не встановлено або він не передає даних. На ці \
         показання спираються температурні захисти батареї (занадто гаряче чи холодно для \
         заряду або розряду) і підігрів; датчик MOS окремий.")),
    ("temperature_sensors", h(V, "register-map 3 (0x12D0); capabilities tempSensorAbsent",
        "Which temperature sensors the BMS reports as present: bit 0 the MOS sensor, bits 1–5 the \
         battery sensors T1–T5. Bits 6 and 7 have no published meaning.",
        "Які датчики температури BMS вважає наявними: біт 0 — датчик MOS, біти 1–5 — датчики \
         батареї T1–T5. Біти 6 і 7 не мають опублікованого значення.")),
    ("heating_on", h(V, "register-map 2.6 (the heating test), 3 (0x12D0)",
        "On while the heater is working. On a device it came on only while a charger supplied \
         current, with heating enabled and the cells below the start temperature.",
        "«Увімкнено», поки працює підігрів. На пристрої він вмикався лише тоді, коли зарядний \
         пристрій давав струм, підігрів був дозволений, а комірки були холодніші за температуру \
         ввімкнення.")),
    ("heater_current", h(V, "register-map 2.6, 3 (0x12E6); device-behaviour 7",
        "The heater's current, in A; 0 while it is off. On the test device it stayed at 0, \
         probably because no heater is fitted there.",
        "Струм нагрівача, в А; 0, поки він вимкнений. На тестовому пристрої він лишався 0, \
         імовірно, бо нагрівача там немає.")),
    ("alarms", h(E, "register-map 3 (0x12A0 bits); capabilities sysAlarm; app inventory 1.5",
        "The BMS's alarm word: every set bit by name, protections and faults, and states that are \
         not faults, such as bit 4 \"Fully charged\". The names are the vendor's; the bit \
         positions have not been checked on a device with an alarm active. The Status page lists \
         them on top, with the time left until each protection releases.",
        "Слово тривог BMS: кожен встановлений біт за назвою — захисти, несправності і стани, що \
         не є несправністю, як-от біт 4 «Повністю заряджено». Назви — виробника; положення бітів \
         на пристрої з активною тривогою не перевіряли. Сторінка «Стан» показує їх угорі разом із \
         часом до зняття кожного захисту.")),
    ("user_alarms_1", h(G, "register-map 3 (0x12BA)",
        "A second alarm word, shown as a number. Its bits are not published and the vendor's own \
         app does not decode them, so their meaning is not confirmed. 0 means no bit is set.",
        "Друге слово тривог, показане числом. Його біти не опубліковано, і власний застосунок \
         виробника їх не розбирає, тож їхній зміст не підтверджено. 0 — жоден біт не \
         встановлено.")),
    ("user_alarms_2", h(E, "register-map 3 (0x12C2 bits); capabilities userAlarm2",
        "A third alarm word, by name: temperature too high, too low or too uneven, cell voltage \
         too high or too low, over-current, and sensor, charger and heater failures. The names \
         are from the vendor's app model; none has been seen set on a device.",
        "Третє слово тривог, за назвами: зависока, занизька чи надто нерівна температура, \
         зависока чи занизька напруга комірки, перевищення струму, несправності датчика, \
         зарядного пристрою і нагрівача. Назви взято з моделі даних застосунку виробника; \
         встановленими на пристрої їх не бачили.")),
    ("discharge_ocp_release", h(E,
        "register-map 3 (0x12C4); device-behaviour 1; app inventory 1.5",
        "While the discharge over-current protection holds the load off, the seconds until it \
         releases by itself; 0 otherwise. The wait is the discharge over-current recovery time.",
        "Поки захист від струму розряду тримає навантаження вимкненим — секунди до того, як він \
         зніметься сам; інакше 0. Очікування задає «Час відновлення після перевищення струму \
         розряду».")),
    ("discharge_scp_release", h(E,
        "register-map 3 (0x12C6); device-behaviour 1; app inventory 1.5",
        "While the discharge short-circuit protection holds the MOS off, the seconds until the \
         board tries again; 0 otherwise. The wait is the short-circuit recovery time.",
        "Поки захист від короткого замикання розряду тримає MOS вимкненими — секунди до нової \
         спроби плати; інакше 0. Очікування задає «Час відновлення після КЗ».")),
    ("charge_ocp_release", h(E, "register-map 3 (0x12C8); device-behaviour 1; app inventory 1.5",
        "While the charge over-current protection holds charging off, the seconds until it \
         releases by itself; 0 otherwise. The wait is the charge over-current recovery time.",
        "Поки захист від струму заряду тримає заряд вимкненим — секунди до того, як він \
         зніметься сам; інакше 0. Очікування задає «Час відновлення після перевищення струму \
         заряду».")),
    ("charge_scp_release", h(E, "register-map 3 (0x12CA); device-behaviour 1; app inventory 1.5",
        "While the charge short-circuit protection holds the MOS off, the seconds until the board \
         tries again; 0 otherwise. The wait is the short-circuit recovery time.",
        "Поки захист від короткого замикання заряду тримає MOS вимкненими — секунди до нової \
         спроби плати; інакше 0. Очікування задає «Час відновлення після КЗ».")),
    ("uvp_release", h(G, "register-map 3 (0x12CC); capabilities timeUVPR; device-behaviour 1",
        "The vendor names it the time until the cell under-voltage protection releases, in \
         seconds; 0 when it is not active. The protection itself ends by voltage (every cell \
         above Cell UVP recovery), so what this countdown adds is not confirmed.",
        "Виробник називає це часом до зняття захисту від недонапруги комірки, у секундах; 0, коли \
         захист не діє. Сам захист знімається за напругою (кожна комірка вище за відновлення \
         після недонапруги), тож що додає цей відлік, не підтверджено.")),
    ("ovp_release", h(G, "register-map 3 (0x12CE); capabilities timeOVPR; device-behaviour 1",
        "The vendor names it the time until the cell over-voltage protection releases, in \
         seconds; 0 when it is not active. The protection itself ends by voltage (every cell \
         below Cell OVP recovery), so what this countdown adds is not confirmed. The JK app also \
         shows it beside the \"Fully charged\" state.",
        "Виробник називає це часом до зняття захисту від перенапруги комірки, у секундах; 0, коли \
         захист не діє. Сам захист знімається за напругою (кожна комірка нижче за відновлення \
         після перенапруги), тож що додає цей відлік, не підтверджено. Застосунок JK показує його \
         також біля стану «Повністю заряджено».")),
    ("emergency_time_left", h(V, "register-map 3 (0x12D4), 5 (0x1610); device-behaviour 8",
        "The seconds left of an emergency start; 0 when none runs. On a device it started at the \
         emergency duration and went to 0 when a second emergency command cancelled it. The \
         Service page's emergency buttons go by it, and so do the commands \"emergency_on\" and \
         \"emergency_off\".",
        "Скільки секунд лишилося аварійному пуску; 0, коли він не діє. На пристрої відлік \
         починався з тривалості аварійного пуску і падав до 0, коли друга команда його \
         скасовувала. На це значення зважають кнопки аварійного пуску на сторінці «Сервіс» і \
         команди «emergency_on» та «emergency_off».")),
    ("charge_stage", h(V, "register-map 3 (0x1312); charging-and-soc 2.1, 2.3",
        "The charge stage: 0 Bulk, 1 Absorption, 2 Float; all three were seen on a device. The \
         stages move only with float mode on; with it off the value stays 0 (from the firmware).",
        "Етап заряду: 0 — Bulk (основний заряд), 1 — Absorption (насичення), 2 — Float \
         (підтримка); усі три бачили на пристрої. Етапи змінюються лише з увімкненим режимом \
         підтримки; коли він вимкнений, значення лишається 0 (з прошивки).")),
    ("charge_stage_time", h(V, "register-map 3 (0x1310); charging-and-soc 2.1",
        "The seconds spent in the current charge stage: 0 in Bulk, and the count starts again at \
         each change of stage. In Absorption it runs up to the RCV time.",
        "Скільки секунд триває поточний етап заряду: у Bulk — 0, і відлік починається заново з \
         кожною зміною етапу. В Absorption він доходить до значення «Час на напрузі RCV».")),
    ("run_time", h(V, "register-map 3 (0x12BC)",
        "The run time, as the BMS counts it, in seconds; the Status page shows it in days, \
         hours and minutes.",
        "Час роботи, як його рахує BMS, у секундах; сторінка «Стан» показує його в днях, \
         годинах і хвилинах.")),
    ("sleep_time_left", h(V, "register-map 2.6, 3 (0x1308); device-behaviour 9",
        "The smart-sleep countdown, in seconds (the Status page shows days, hours and minutes). \
         While smart sleep is on it counts down 1 per second; while it is off it rests at the \
         smart sleep delay × 3600 (86400 for 24 h). A write of the delay restarts it.",
        "Відлік розумного сну, у секундах (сторінка «Стан» показує дні, години й хвилини). Коли \
         розумний сон увімкнено, він зменшується на 1 щосекунди; коли вимкнено — стоїть на \
         значенні «Затримка розумного сну» × 3600 (86400 для 24 год). Запис затримки \
         перезапускає його.")),
    ("rtc", h(V,
        "register-map 3 (0x1300); app inventory 2.2 (0x6C); bench 2026-12-21 (UTC+8 base)",
        "The BMS's clock, in seconds since 2020-01-01 00:00 in the zone of whoever set it last: \
         China time (UTC+8) as the JK phone app sets it (seen on a V19.30 unit); other software \
         can leave another zone. The Status and Device pages show it in this PC's time zone, \
         taking UTC+8 as the base; the Device page and the command \"clock\" can set it to this \
         PC's time. It stamps the event log.",
        "Годинник BMS, у секундах від 2020-01-01 00:00 за часом того, хто виставляв його \
         останнім: за часом Китаю (UTC+8), як його ставить застосунок JK на телефоні (так \
         показав пристрій V19.30); інші програми можуть лишити інший пояс. Сторінки «Стан» і \
         «Пристрій» показують його в часовому поясі цього ПК, беручи за основу UTC+8; \
         виставити його за часом цього ПК можна на сторінці «Пристрій» або командою \
         «clock». Він позначає часом записи журналу подій.")),
    ("system_ticks", h(V, "register-map 3 (0x12F0)",
        "A tick counter of the BMS's controller, in seconds (it counts tenths of a second). A \
         service value.",
        "Лічильник тактів контролера BMS, у секундах (рахує десяті частки секунди). Службове \
         значення.")),
    ("detailed_log_count", h(E, "app inventory 1.5; register-map 3 (0x1304)",
        "How many records the BMS's detailed event log holds, as the JK app reads it (the app \
         takes it as the log's size). The register map lists it as not documented.",
        "Скільки записів у детальному журналі подій BMS, як його читає застосунок JK (застосунок \
         бере це число за розмір журналу). Карта регістрів вважає його неописаним.")),
    ("pack_voltage_2", h(V, "register-map 3 (0x12E4)",
        "The pack voltage again at a lower resolution, in steps of 0.01 V. It should agree with \
         the pack voltage.",
        "Та сама напруга батареї з меншою роздільністю, кроком 0.01 В. Вона має збігатися з \
         напругою батареї.")),
    ("voltage_calibration_factor", h(V, "register-map 3 (0x12DC), 5 (0x1600); device-behaviour 11",
        "The factor the BMS scales its pack voltage reading by. The voltage calibration command \
         computes a new one (new = old × true ÷ measured) and refuses any result outside \
         2.95–3.05 (seen on a device), so only a small correction is possible: about −1.5 % to \
         +1.8 % from 2.995.",
        "Коефіцієнт, на який BMS масштабує вимірювану напругу батареї. Команда калібрування \
         напруги рахує новий (новий = старий × справжня ÷ виміряна) і відхиляє будь-який \
         результат поза 2.95–3.05 (перевірено на пристрої), тож можлива лише мала поправка: \
         приблизно від −1.5 % до +1.8 % від 2.995.")),
    ("discharge_current_correction", h(E,
        "register-map 3 (0x12D6); capabilities dischrgCurCorrect",
        "A correction factor of the discharge current reading, by the vendor's name; the test \
         device read 1. How it is applied is not published.",
        "Коефіцієнт поправки показу струму розряду, за назвою виробника; тестовий пристрій \
         показував 1. Як він застосовується, не опубліковано.")),
    ("charge_sensor_voltage", h(V, "register-map 3 (0x12D8); capabilities volChargCur",
        "The zero offset of the charge current sensor, in mV (the vendor's \"Volt. Charg. \
         Curr.\"). A service value.",
        "Зміщення нуля датчика струму заряду, у мВ («Volt. Charg. Curr.» у виробника). Службове \
         значення.")),
    ("discharge_sensor_voltage", h(V, "register-map 3 (0x12DA); capabilities volDischargCur",
        "The zero offset of the discharge current sensor, in mV (the vendor's \"Volt. Discharg. \
         Curr.\"). A service value.",
        "Зміщення нуля датчика струму розряду, у мВ («Volt. Discharg. Curr.» у виробника). \
         Службове значення.")),
    ("charge_pwm", h(G, "app inventory 1.5 (0x12E0); capabilities chargPWMDutyCyle",
        "The JK app's \"Charg. PWM\", given in % by the vendor's model: by its name a PWM duty of \
         the charge path. Its meaning is not confirmed; the number is shown as read.",
        "«Charg. PWM» застосунку JK, у моделі виробника — у %: за назвою коефіцієнт заповнення \
         ШІМ кола заряду. Зміст не підтверджено; число показано як прочитано.")),
    ("discharge_pwm", h(G, "app inventory 1.5 (0x12E2); capabilities dischargPWMDutyCyle",
        "The JK app's \"Discharg. PWM\", given in % by the vendor's model: by its name a PWM duty \
         of the discharge path. Its meaning is not confirmed; the number is shown as read.",
        "«Discharg. PWM» застосунку JK, у моделі виробника — у %: за назвою коефіцієнт заповнення \
         ШІМ кола розряду. Зміст не підтверджено; число показано як прочитано.")),
    ("relay", h(G, "app inventory 1.5 (0x12E8); capabilities relay",
        "A relay's state as the JK app's status tab shows it (\"Relay\", On or Off). Which relay \
         it is is not published, so its meaning is not confirmed.",
        "Стан реле, як його показує вкладка стану застосунку JK («Relay», увімкнено чи ні). Яке \
         саме це реле, не опубліковано, тож зміст не підтверджено.")),
    ("acc", h(G, "app inventory 1.5 (0x12E9); capabilities aCCStatus",
        "The \"ACC Status\" of the JK app's status tab, On or Off: by its name an ACC input. Its \
         meaning is not confirmed.",
        "«ACC Status» із вкладки стану застосунку JK, увімкнено чи ні: за назвою — вхід ACC. \
         Зміст не підтверджено.")),
    ("special_charger_on", h(G, "app inventory 1.5 (0x12EA); capabilities specialChargerSta",
        "Whether a special charger is plugged in, in the vendor's words (\"Plugged\", \"Not \
         plugged\"). What counts as a special charger is not confirmed.",
        "Чи під'єднано спеціальний зарядний пристрій, словами виробника («Plugged», «Not \
         plugged»). Що вважається спеціальним зарядним, не підтверджено.")),
    ("startup_flag", h(G, "app inventory 1.5 (0x12EB); capabilities startupFlag",
        "The JK app's \"Startup Flag\", a number. Its meaning is not confirmed.",
        "«Startup Flag» застосунку JK, число. Зміст не підтверджено.")),
    ("c_minus_voltage", h(G, "app inventory 1.5 (0x12EC); capabilities volC",
        "The JK app's \"Vol C-\", read as a signed byte: by its name a voltage at the C- \
         terminal. Its unit and meaning are not confirmed, so the raw number is shown.",
        "«Vol C-» застосунку JK, прочитане як байт зі знаком: за назвою — напруга на виводі C-. \
         Його одиниця і зміст не підтверджені, тож показано сире число.")),
    ("mcu_id", h(G, "app inventory 1.5 (0x12ED); capabilities mCUID",
        "The JK app's \"MCUID\", a number: by its name an identifier of the BMS's \
         microcontroller. Its meaning is not confirmed.",
        "«MCUID» застосунку JK, число: за назвою — ідентифікатор мікроконтролера BMS. Зміст не \
         підтверджено.")),
    ("charger_plugged", h(E, "app inventory 1.5 (0x12EF); capabilities chargePlugged",
        "Whether the BMS sees a charger plugged in (\"Plugged\" or \"Not plugged\", the vendor's \
         words). How it detects one is not published.",
        "Чи бачить BMS під'єднаний зарядний пристрій («Plugged» чи «Not plugged», словами \
         виробника). Як вона його виявляє, не опубліковано.")),
    ("pvd_trigger_time", h(G, "app inventory 1.5 (0x12F4); capabilities pVDTrigTimestamps",
        "The JK app's \"PVD Trig. Time\", in seconds (it counts tenths): by its name the time of \
         a PVD trigger. Its meaning is not confirmed.",
        "«PVD Trig. Time» застосунку JK, у секундах (рахує десяті частки): за назвою — час \
         спрацювання PVD. Зміст не підтверджено.")),
    ("charge_current_correction", h(G, "app inventory 1.5 (0x12FE); capabilities chrgCurCorrect",
        "A correction factor of the charge current reading, by the vendor's name (\"Charg. Curr. \
         Correct\"). How it is applied is not confirmed.",
        "Коефіцієнт поправки показу струму заряду, за назвою виробника («Charg. Curr. Correct»). \
         Як він застосовується, не підтверджено.")),
    ("current_limiter", h(E,
        "app inventory 1.5 (0x130C); capabilities parLimiter; article stLimiter",
        "Whether the limiter of the current between parallel packs is acting now (the vendor's \
         \"Par-Limiter\"). The setting \"Parallel current limiter disabled\" switches it off.",
        "Чи діє зараз обмежувач струму між паралельними батареями («Par-Limiter» у виробника). \
         Налаштування «Паралельний обмежувач струму вимкнено» вимикає його.")),
    ("lcd_alarm", h(E, "app inventory 1.5 (0x1313); capabilities switchStatus; article stAlarms",
        "Whether the display's buzzer alarm is triggered now, by its source and trigger value \
         (the Alarm and Emergency settings).",
        "Чи спрацювала зараз тривога зумера дисплея — за її джерелом і порогом увімкнення \
         (налаштування «Тривоги, аварійний пуск»).")),
    ("dry1_alarm", h(E, "app inventory 1.5 (0x1313); capabilities switchStatus; article stAlarms",
        "Whether dry contact 1 is triggered now, by its source and trigger value (the Alarm and \
         Emergency settings).",
        "Чи спрацював зараз сухий контакт 1 — за його джерелом і порогом увімкнення (налаштування \
         «Тривоги, аварійний пуск»).")),
    ("dry2_alarm", h(E, "app inventory 1.5 (0x1313); capabilities switchStatus; article stAlarms",
        "Whether dry contact 2 is triggered now, by its source and trigger value (the Alarm and \
         Emergency settings).",
        "Чи спрацював зараз сухий контакт 2 — за його джерелом і порогом увімкнення (налаштування \
         «Тривоги, аварійний пуск»).")),
    ("pack_balance_bit3", h(G, "app inventory 1.5 (0x1313 bits 3-4)",
        "One of the two bits the JK app shows side by side as \"PACK Balance\" (bit 3 first): by \
         its name the state of balancing between packs in parallel. What each value means is not \
         confirmed, so the bit is shown as a number.",
        "Один із двох бітів, які застосунок JK показує поруч як «PACK Balance» (біт 3 першим): за \
         назвою — стан балансування між паралельними батареями. Що означає кожне значення, не \
         підтверджено, тож біт показано числом.")),
    ("pack_balance_bit4", h(G, "app inventory 1.5 (0x1313 bits 3-4)",
        "The second of the two bits the JK app shows side by side as \"PACK Balance\" (after bit \
         3): by its name the state of balancing between packs in parallel. What each value means \
         is not confirmed, so the bit is shown as a number.",
        "Другий із двох бітів, які застосунок JK показує поруч як «PACK Balance» (після біта 3): \
         за назвою — стан балансування між паралельними батареями. Що означає кожне значення, не \
         підтверджено, тож біт показано числом.")),
    ("pack_balance_current", h(G, "app inventory 1.5 (0x1314)",
        "By the JK app's label, the current of balancing between packs in parallel, in A (a \
         signed byte in steps of 0.1 A). Its meaning is not confirmed on a device.",
        "За підписом застосунку JK — струм балансування між паралельними батареями, в А (байт зі \
         знаком, крок 0.1 А). На пристрої зміст не підтверджено.")),

    // Basic
    ("charge_mos_enable", h(V, "register-map 2.4; device-behaviour 1, 3; article chargeSwitch",
        "Your own permission for the charge MOS. It works on top of the protections: the battery \
         charges only while this is On and no protection is active. Off turns the charge MOS off \
         at once and charging stays stopped until you switch it On again (seen on a device). The \
         presets set On. A battery left at Off looks healthy but never charges.",
        "Ваш власний дозвіл для MOS заряду. Він діє на додачу до захистів: батарея заряджається, \
         лише поки тут «Увімкнено» і жоден захист не спрацював. «Вимкнено» одразу вимикає MOS \
         заряду, і заряд стоїть, доки ви не ввімкнете його знову (перевірено на пристрої). Набори \
         ставлять «Увімкнено». Батарея, де лишили «Вимкнено», виглядає справною, але ніколи не \
         заряджається.")),
    ("discharge_mos_enable", h(V,
        "register-map 2.4; device-behaviour 1, 3; article dischargeSwitch",
        "Your own permission for the discharge MOS, on top of the protections as for charging. \
         Off cuts the load at once: an inverter on the battery loses power. After On the output \
         comes back within a few seconds (seen on a device). The presets set On. Switch it Off \
         only to isolate the battery, with the load already shut down.",
        "Ваш власний дозвіл для MOS розряду, на додачу до захистів, як і для заряду. «Вимкнено» \
         одразу відключає навантаження: інвертор на батареї лишається без живлення. Після \
         «Увімкнено» вихід повертається за кілька секунд (перевірено на пристрої). Набори \
         ставлять «Увімкнено». Вимикайте лише для того, щоб відокремити батарею, коли \
         навантаження вже вимкнене.")),
    ("disable_current_limiter", h(E,
        "register-map 2.6 (0x1114 bit 7); device-behaviour 3; article disLimiter",
        "\"Yes\" switches off the board's limiter of the current that flows between packs \
         connected in parallel, and clears the limiter's fault. The limiter holds back the \
         current between packs whose voltages differ; on a single battery the switch changes \
         nothing. The presets leave \"No\" (the limiter working). The limiter's state now is the \
         Status page's \"Current limiter\".",
        "«Так» вимикає обмежувач струму, що тече між батареями, з'єднаними паралельно, і скидає \
         його помилку. Обмежувач стримує струм між батареями з різною напругою; на одній батареї \
         перемикач нічого не змінює. Набори лишають «Ні» (обмежувач працює). Стан самого \
         обмежувача зараз — рядок «Обмежувач струму» на сторінці «Стан».")),
    ("gps_heartbeat", h(G,
        "register-map 2.6 (0x1114 bit 2); app inventory 2.2 (0x29); bluetooth-jk02 6.7",
        "A switch the JK app labels \"GPS Heartbeat\", for JK's optional 4G-GPS module. What it \
         does is not confirmed: by its name, a check that the module is still connected. The \
         register map lists this bit as not writable, and V19.30 does not list its code: a write \
         may be answered \"not supported\".",
        "Перемикач, який застосунок JK називає «GPS Heartbeat», для додаткового модуля 4G-GPS від \
         JK. Що він робить, не підтверджено: за назвою це перевірка, що модуль на зв'язку. Карта \
         регістрів вважає цей біт незаписуваним, а V19.30 не має його коду в списку: на запис \
         може відповісти «не підтримується».")),
    ("gps_lock_charge", h(G, "register-map 2.6; bluetooth-jk02 6.3, 6.7; article gpsLock",
        "A remote lock of charging for a battery fitted with JK's optional 4G-GPS module: \"On\" \
         lets the module stop charging. The meaning comes from the app's label and is not \
         confirmed. Without the module there is nothing to lock, and \"Off\" cannot stop the \
         battery by mistake. V19.30 answered \"not supported\" to this code.",
        "Віддалене блокування заряду для батареї з додатковим модулем 4G-GPS від JK: «Увімкнено» \
         дозволяє модулю зупиняти заряд. Зміст відомий лише з підпису застосунку й не \
         підтверджений. Без модуля блокувати нічого, а «Вимкнено» не зупинить батарею помилково. \
         V19.30 на цей код відповіла «не підтримується».")),
    ("gps_lock_discharge", h(G, "register-map 2.6; bluetooth-jk02 6.3, 6.7; article gpsLock",
        "A remote lock of discharging for a battery fitted with JK's optional 4G-GPS module: \
         \"On\" lets the module stop discharging, and the load then loses power. The meaning \
         comes from the app's label and is not confirmed. Without the module there is nothing to \
         lock. V19.30 answered \"not supported\" to this code.",
        "Віддалене блокування розряду для батареї з додатковим модулем 4G-GPS від JK: «Увімкнено» \
         дозволяє модулю зупиняти розряд, і тоді навантаження лишається без живлення. Зміст \
         відомий лише з підпису застосунку й не підтверджений. Без модуля блокувати нічого. \
         V19.30 на цей код відповіла «не підтримується».")),
    ("display_always_on", h(E, "register-map 2.6 (0x1114 bit 4); article lcdAlwaysOn",
        "Keeps the BMS's own display, when one is connected, lit all the time instead of letting \
         it go dark. The presets set On. Without a display it changes nothing, and it has no \
         effect on charging or on the protections. Its write was tried on a device.",
        "Тримає власний дисплей BMS, якщо його під'єднано, постійно ввімкненим, а не дає йому \
         згаснути. Набори ставлять «Увімкнено». Без дисплея нічого не змінює і на заряд та \
         захисти не впливає. Його запис випробувано на пристрої.")),
    ("port_switch", h(E,
        "register-map 2.6 (0x1114 bit 3); capabilities switchStatus; app inventory 2.2 (0x2A)",
        "Whether the shared (multiplexed) port works as CAN or as RS485. Switching it can cut the \
         link of an inverter or controller on that port. The presets leave CAN. The register map \
         lists this bit as not writable, and V19.30 does not list its code (0x2A): a write may be \
         answered \"not supported\".",
        "Чим працює спільний порт: CAN чи RS485. Перемикання може обірвати зв'язок інвертора чи \
         контролера на цьому порту. Набори лишають CAN. Карта регістрів вважає цей біт \
         незаписуваним, а V19.30 не має коду 0x2A у списку: на запис може відповісти «не \
         підтримується».")),
    ("cell_count", h(E, "register-map 2.4; capabilities (firmware limits); article cellCount",
        "How many cells are connected in series. The BMS uses it for the charge voltage it asks \
         the inverter for (RCV × cells) and compares it with the cells it measures: a wrong \
         number raises the cell-count alarm. The firmware accepts 2 up to the board's maximum (16 \
         on a 16S board), although the JK app offers up to 32. The LiFePO4 preset sets 16.",
        "Скільки комірок з'єднано послідовно. За цим числом BMS рахує напругу заряду, яку просить \
         в інвертора (RCV × кількість комірок), і порівнює його з комірками, які вимірює: хибне \
         число вмикає тривогу кількості комірок. Прошивка приймає від 2 до максимуму плати (16 на \
         платі 16S), хоча застосунок JK пропонує до 32. Набір LiFePO4 ставить 16.")),
    ("nominal_capacity", h(V, "register-map 2.4; device-behaviour 2.2, 4; article capacity",
        "The capacity set for the battery, in Ah: the one the BMS starts from. What it counts as \
         100 % now is the full charge capacity, which can be lower in a battery that has lost \
         capacity; the Overview counts with that one and names this one the rated capacity. \
         Careful: every write, even of the same number, throws the counted state of charge away \
         and puts in its place an estimate from the average cell voltage, a straight line between \
         UVP and OVP (seen on a device); it corrects itself at the next full charge. Range \
         2–2000 Ah; the LiFePO4 preset sets 200 Ah. Set your cells' rated capacity, and write it \
         only when it changes.",
        "Задана ємність батареї, в А·год: та, з якої BMS починає. За 100 % вона зараз вважає \
         ємність повного заряду, а та може бути меншою, якщо батарея втратила ємність; «Огляд» \
         рахує з нею, а цю показує як номінальну ємність. Обережно: кожен запис, навіть того \
         самого числа, відкидає порахований рівень заряду і ставить на його місце оцінку з \
         середньої напруги комірок, пряму між UVP і OVP (перевірено на пристрої); вона \
         виправляється на наступному повному заряді. Діапазон 2–2000 А·год; набір LiFePO4 \
         ставить 200 А·год. Ставте паспортну ємність комірок і записуйте лише тоді, коли вона \
         змінилася.")),

    // Active Balancer
    ("balancer_enable", h(E, "register-map 2.4; device-behaviour 6; article balancer",
        "Turns the active balancer on or off. It moves charge from the highest cell to the \
         lowest, and works only while the cells are above the balance start voltage and apart by \
         more than the balance trigger delta. Off stops all balancing: over many cycles the cells \
         drift apart, and the first cell to fill ends the charge for all of them. The presets set \
         On.",
        "Вмикає або вимикає активний балансир. Він переносить заряд із найвищої комірки в \
         найнижчу і працює, лише поки комірки вище за напругу початку балансування і розходяться \
         більше, ніж на різницю для запуску. «Вимкнено» зупиняє будь-яке балансування: за багато \
         циклів комірки розходяться, і перша наповнена комірка закінчує заряд для всіх. Набори \
         ставлять «Увімкнено».")),
    ("balance_trigger_delta", h(E, "register-map 2.1; device-behaviour 4, 6; article balDelta",
        "The difference between the highest and the lowest cell above which the balancer starts, \
         in V (0.010 V is 10 mV). Range 0.003–0.998 V; the presets set 0.010 V. A smaller value \
         keeps the balancer chasing the noise of the board's own measuring; a larger one leaves \
         the cells further apart. Its write was tried on a device.",
        "Різниця між найвищою і найнижчою коміркою, понад яку вмикається балансир, у В (0.010 В — \
         це 10 мВ). Діапазон 0.003–0.998 В; набори ставлять 0.010 В. З меншим значенням балансир \
         ганяється за шумом власного вимірювання плати, з більшим комірки лишаються далі одна від \
         одної. Його запис випробувано на пристрої.")),
    ("balance_start_voltage", h(E, "register-map 2.1; capabilities volStartBalan; article topBal",
        "Balancing is allowed only while the cells are above this voltage (the JK app calls it \
         \"Top Bal. Volt.\", older versions \"Start Balance Volt.\"). On the flat middle of the \
         LiFePO4 curve equal voltages do not mean equal charge, so balancing low down can leave \
         the cells less even; near the top a voltage difference is a charge difference. Range \
         1.2–4.4 V; the LiFePO4 preset sets 3.000 V.",
        "Балансування дозволене, лише поки комірки вище за цю напругу (застосунок JK називає її \
         «Top Bal. Volt.», старіші версії — «Start Balance Volt.»). На пологій середині кривої \
         LiFePO4 однакова напруга ще не означає однакового заряду, тож балансування внизу може \
         навіть розвести комірки; біля верху різниця напруг — це різниця заряду. Діапазон 1.2–4.4 \
         В; набір LiFePO4 ставить 3.000 В.")),
    ("max_balance_current", h(V, "register-map 2.2; capabilities limits; article maxBal",
        "The largest current the balancer moves between cells, in A. A JK-PB2A16S20P accepts \
         0.3–2.0 A: the JK app's field offers up to 15 A, but 2.001 A was refused on that device. \
         The presets set 2.0 A, that board's maximum. Other models have limits of their own.",
        "Найбільший струм, який балансир переносить між комірками, в А. JK-PB2A16S20P приймає \
         0.3–2.0 А: поле застосунку JK пропонує до 15 А, але 2.001 А цей пристрій відхилив. \
         Набори ставлять 2.0 А, максимум його плати. В інших моделей межі свої.")),

    // Voltage
    ("cell_ovp", h(V, "register-map 2.1; device-behaviour 1, 4; article cellOvp",
        "Cell over-voltage protection. When any cell rises above it, the BMS turns the charge MOS \
         off and charging stops; charging comes back when every cell has fallen below Cell OVP \
         recovery. It is the top of the voltage chain and must stay above RCV. The LiFePO4 preset \
         sets 3.650 V. Do not set it above the highest charge voltage in your cells' datasheet.",
        "Захист комірки від перенапруги. Коли будь-яка комірка піднімається вище за цей поріг, \
         BMS вимикає MOS заряду і заряд зупиняється; заряд повертається, коли кожна комірка \
         опуститься нижче за відновлення після перенапруги. Це верх ланцюжка напруг: значення має \
         лишатися вище за RCV. Набір LiFePO4 ставить 3.650 В. Не ставте вище за найбільшу напругу \
         заряду з паспорта ваших комірок.")),
    ("cell_rcv", h(E,
        "register-map 2.1; charging-and-soc 1.1, 1.3; device-behaviour 5; article cellRcv",
        "The charge voltage per cell the BMS asks the inverter for in Bulk and Absorption: RCV × \
         cells goes to the inverter over CAN or RS485, so it matters only when the inverter takes \
         its charge voltage from the BMS. With float mode on, Absorption starts once the pack is \
         above RCV × cells and lasts the RCV time. It must stay between the SOC 100 % voltage and \
         Cell OVP. The LiFePO4 preset sets 3.450 V.",
        "Напруга заряду на комірку, яку BMS просить в інвертора на етапах Bulk і Absorption: \
         RCV × кількість комірок іде до інвертора через CAN або RS485, тож це має значення лише \
         тоді, коли інвертор бере напругу заряду від BMS. З увімкненим режимом підтримки \
         Absorption починається, щойно батарея перевищить RCV × кількість комірок, і триває \
         «Час на напрузі RCV». Значення має лишатися між напругою SOC 100 % і OVP. Набір \
         LiFePO4 ставить 3.450 В.")),
    ("soc_100_voltage", h(V,
        "register-map 2.1; charging-and-soc 1.4, 2.1; device-behaviour 2.1; article soc100",
        "When the highest cell stays at or above this voltage for 4 seconds, the state of charge \
         jumps to 100 % (seen on a device with address 1). With float mode on and pack address 0 \
         the jump comes when Float begins instead (from the firmware). At the end of Absorption \
         the pack must still be above this voltage × cells to enter Float. It must stay between \
         Cell OVP recovery and RCV; the LiFePO4 preset sets 3.445 V.",
        "Коли найвища комірка тримається на цій напрузі або вище 4 секунди, рівень заряду стрибає \
         на 100 % (перевірено на пристрої з адресою 1). З режимом підтримки й адресою батареї 0 \
         стрибок натомість стається на початку Float (з прошивки). Наприкінці Absorption батарея \
         має бути ще вище за цю напругу × кількість комірок, щоб перейти у Float. Значення має \
         лишатися між відновленням після перенапруги і RCV; набір LiFePO4 ставить 3.445 В.")),
    ("cell_ovp_recovery", h(V,
        "register-map 2.1; device-behaviour 1; article cellOvpr (the battery's log)",
        "After Cell OVP has tripped, charging is allowed again once every cell has fallen below \
         this voltage. In a test battery's log six over-voltage trips in a row each ended when \
         the highest cell was back at this value. It must stay between Cell UVP recovery and the \
         SOC 100 % voltage; the LiFePO4 preset sets 3.400 V.",
        "Після спрацювання OVP заряд знову дозволено, коли кожна комірка опуститься нижче за цю \
         напругу. У журналі тестової батареї шість спрацювань поспіль закінчувалися саме тоді, \
         коли найвища комірка поверталася до цього значення. Воно має лишатися між відновленням \
         після недонапруги і напругою SOC 100 %; набір LiFePO4 ставить 3.400 В.")),
    ("cell_uvp_recovery", h(E, "register-map 2.1; device-behaviour 1, 4; article cellUvpr",
        "After Cell UVP has tripped, discharging is allowed again once every cell has risen above \
         this voltage. A cell that was cut off recovers some voltage at rest: with this too close \
         to UVP the load comes back, pulls the cell down and is cut again, over and over. It must \
         stay between the SOC 0 % voltage and Cell OVP recovery; the LiFePO4 preset sets 2.900 V.",
        "Після спрацювання UVP розряд знову дозволено, коли кожна комірка підніметься вище за цю \
         напругу. Відключена комірка, відпочиваючи, трохи піднімає напругу: якщо поріг занадто \
         близько до UVP, навантаження повертається, просаджує комірку і знову відключається, по \
         колу. Значення має лишатися між напругою SOC 0 % і відновленням після перенапруги; набір \
         LiFePO4 ставить 2.900 В.")),
    ("soc_0_voltage", h(E, "register-map 2.1; charging-and-soc 1.4, 2.1; article soc0",
        "When the lowest cell stays at or below this voltage for 4 seconds, the state of charge \
         is set to 0 % (from the firmware). Above Cell UVP, it lets an inverter that stops at 0 % \
         do so before the BMS has to cut the load. It must stay between Cell UVP and Cell UVP \
         recovery; the LiFePO4 preset sets 2.700 V.",
        "Коли найнижча комірка тримається на цій напрузі або нижче 4 секунди, рівень заряду стає \
         0 % (з прошивки). Поріг вище за UVP дає інвертору, що зупиняється на 0 %, зробити це \
         раніше, ніж BMS доведеться відключити навантаження. Значення має лишатися між UVP і \
         відновленням після недонапруги; набір LiFePO4 ставить 2.700 В.")),
    ("cell_uvp", h(E, "register-map 2.1; device-behaviour 1, 4; article cellUvp",
        "Cell under-voltage protection. When any cell falls below it, the BMS turns the discharge \
         MOS off and the load loses power; discharging comes back once every cell is above Cell \
         UVP recovery. It must stay between the power-off voltage and the SOC 0 % voltage; the \
         LiFePO4 preset sets 2.500 V. Do not set it below the discharge cut-off in your cells' \
         datasheet.",
        "Захист комірки від недонапруги. Коли будь-яка комірка падає нижче за цей поріг, BMS \
         вимикає MOS розряду і навантаження лишається без живлення; розряд повертається, коли \
         кожна комірка вище за відновлення після недонапруги. Значення має лишатися між напругою \
         вимкнення і напругою SOC 0 %; набір LiFePO4 ставить 2.500 В. Не ставте нижче за напругу \
         відсічки розряду з паспорта ваших комірок.")),
    ("power_off_voltage", h(E, "register-map 2.1; device-behaviour 1, 4; article pwrOff",
        "If any cell falls below this voltage, the board switches itself off so that it stops \
         draining the cells; it wakes with its button or when a charger is connected. It is the \
         bottom of the voltage chain and must stay below Cell UVP. The LiFePO4 preset sets 2.490 \
         V.",
        "Якщо будь-яка комірка падає нижче за цю напругу, плата вимикає сама себе, щоб більше не \
         розряджати комірки; прокидається від кнопки або коли під'єднують зарядний пристрій. Це \
         низ ланцюжка напруг: значення має лишатися нижче за UVP. Набір LiFePO4 ставить 2.490 \
         В.")),

    // Current
    ("charge_ocp", h(E,
        "register-map 2.2; device-behaviour 1, 4, 5; capabilities limits; article chgCurr",
        "The charge current above which the over-current protection starts counting: if the \
         current stays above it for the charge over-current delay, the charge MOS turns off, and \
         charging comes back by itself after the recovery time. From the firmware, it is also the \
         charge current limit the BMS reports to the inverter. The firmware accepts 1–200 A (the \
         app's field offers up to 600 A); the presets set 200 A. Set what your cells and cables \
         may carry.",
        "Струм заряду, понад який починає відлік захист від перевищення струму: якщо струм \
         тримається вище протягом затримки, MOS заряду вимикається, а після часу відновлення \
         заряд повертається сам. За прошивкою це також межа струму заряду, яку BMS повідомляє \
         інвертору. Прошивка приймає 1–200 А (поле застосунку пропонує до 600 А); набори ставлять \
         200 А. Ставте те, що витримують ваші комірки й кабелі.")),
    ("charge_ocp_delay", h(E, "register-map 2.2; device-behaviour 1, 4; article chgOcpDelay",
        "How long the charge current may stay above the charge over-current limit before the \
         charge MOS turns off, in seconds. Range 2–600 s; the presets set 3 s. A charger does not \
         surge the way a motor does, so a charge current that stays over the limit for seconds \
         points to a fault rather than a start-up.",
        "Скільки струм заряду може триматися вище межі, перш ніж MOS заряду вимкнеться, у \
         секундах. Діапазон 2–600 с; набори ставлять 3 с. Зарядний пристрій не дає пускових \
         кидків, як двигун, тож струм заряду, що секунди тримається вище межі, свідчить радше про \
         несправність, ніж про пуск.")),
    ("charge_ocp_recovery", h(E, "register-map 2.2; device-behaviour 1, 4; article chgOcprTime",
        "How long charging stays off after a charge over-current trip before it is allowed again \
         by itself, in seconds. Range 2–600 s; the presets set 60 s. While it counts down, the \
         Status page shows the time left as \"Charge over-current protection ends in\".",
        "Скільки заряд лишається вимкненим після спрацювання за струмом заряду, перш ніж знову \
         дозволиться сам, у секундах. Діапазон 2–600 с; набори ставлять 60 с. Поки триває \
         відлік, сторінка «Стан» показує залишок як «Захист від перевищення струму заряду \
         зніметься через».")),
    ("discharge_ocp", h(E,
        "register-map 2.2; device-behaviour 1, 4, 5; capabilities limits; article dsgCurr",
        "The discharge current above which the over-current protection starts counting: if the \
         current stays above it for the discharge over-current delay, the discharge MOS turns off \
         and the load loses power, then discharging comes back after the recovery time. From the \
         firmware, it is also the discharge limit the BMS reports to the inverter. The firmware \
         accepts 1–200 A (the JK app's field offers far more); the presets set 200 A. Set it \
         above the largest steady current of your inverter and within what the cells and cables \
         carry.",
        "Струм розряду, понад який починає відлік захист від перевищення струму: якщо струм \
         тримається вище протягом затримки, MOS розряду вимикається і навантаження лишається без \
         живлення, а після часу відновлення розряд повертається. За прошивкою це також межа \
         розряду, яку BMS повідомляє інвертору. Прошивка приймає 1–200 А (поле застосунку JK \
         пропонує значно більше); набори ставлять 200 А. Ставте вище за найбільший тривалий струм \
         вашого інвертора і в межах того, що витримують комірки й кабелі.")),
    ("discharge_ocp_delay", h(E,
        "register-map 2.2; device-behaviour 1, 4; capabilities limits; article dsgOcpDelay",
        "How long the discharge current may stay above the discharge over-current limit before \
         the load is cut, in seconds. The firmware accepts 10–600 s (the app's field takes 2); \
         the presets set 300 s, five minutes of overload. Check how long an overload your cells' \
         datasheet allows.",
        "Скільки струм розряду може триматися вище межі, перш ніж навантаження відключиться, у \
         секундах. Прошивка приймає 10–600 с (поле застосунку бере й 2); набори ставлять 300 с, \
         тобто п'ять хвилин перевантаження. Перевірте, яке довге перевантаження дозволяє паспорт \
         ваших комірок.")),
    ("discharge_ocp_recovery", h(E, "register-map 2.2; device-behaviour 1, 4; article dsgOcprTime",
        "How long discharging stays off after a discharge over-current trip before it comes back \
         by itself, in seconds. Range 2–600 s; the presets set 60 s. Too short a pause brings the \
         load straight back into the same overload. The Status page shows the countdown.",
        "Скільки розряд лишається вимкненим після спрацювання за струмом розряду, перш ніж \
         повернеться сам, у секундах. Діапазон 2–600 с; набори ставлять 60 с. Надто коротка \
         пауза повертає навантаження просто в те саме перевантаження. Відлік видно на сторінці \
         «Стан».")),
    ("precharge_time", h(G,
        "register-map 2.6 (0x110C); capabilities dischrgPreChrgT; article preDsgTime",
        "The discharge pre-charge time, in seconds: before the discharge MOS turns fully on, the \
         board charges the inverter's input capacitors gently for this long, so that their inrush \
         is not taken for a short circuit. That is what the label describes; the details are not \
         confirmed. Range 0–300 s; the presets set 5 s. Lengthen it only if the battery trips on \
         short circuit the moment a large inverter is connected.",
        "Час передзаряду перед розрядом, у секундах: перш ніж повністю ввімкнути MOS розряду, \
         плата стільки часу плавно заряджає вхідні конденсатори інвертора, щоб їхній кидок струму \
         не сприйняли за коротке замикання. Так це описує підпис; подробиці не підтверджені. \
         Діапазон 0–300 с; набори ставлять 5 с. Збільшуйте, лише якщо батарея вимикається за \
         коротким замиканням у мить підключення великого інвертора.")),
    ("discharge_ocp_2", h(G, "register-map 2.6 (0x1114 bit 12); article dsgOcp2",
        "A second level of discharge over-current protection. Neither its threshold nor its delay \
         is shown anywhere, so how it acts is not confirmed; when it trips, the alarm \"Discharge \
         over-current, level 2\" is set. The presets set On. Do not count on it in place of the \
         discharge over-current limit.",
        "Другий рівень захисту від перевищення струму розряду. Його поріг і затримку ніде не \
         показано, тож як саме він діє, не підтверджено; коли він спрацьовує, вмикається тривога \
         «Перевищення струму розряду, рівень 2». Набори ставлять «Увімкнено». Не покладайтеся на \
         нього замість межі струму розряду.")),
    ("discharge_ocp_3", h(G, "register-map 2.6 (0x1114 bit 13); bluetooth-jk02 6.3",
        "A third level of discharge over-current protection, by its name; what it does is not \
         confirmed. The presets leave it Off. V19.30 answered \"not supported\" to its code, and \
         the register map lists the bit as not writable.",
        "Третій рівень захисту від перевищення струму розряду, судячи з назви; що він робить, не \
         підтверджено. Набори лишають «Вимкнено». V19.30 на його код відповіла «не \
         підтримується», а карта регістрів вважає цей біт незаписуваним.")),

    // Temperature
    ("disable_temp_sensors", h(G, "register-map 2.6 (0x1114 bit 1); article disableTemp",
        "\"Yes\" makes the BMS ignore its battery temperature sensors, and with them the battery \
         temperature protections: nothing then stops a charge in frost or a discharge in heat. \
         That is what the label says; the effect is not confirmed on a device. The presets leave \
         \"No\", the only safe state on a working battery.",
        "«Так» змушує BMS ігнорувати датчики температури батареї, а з ними й температурні захисти \
         батареї: тоді ніщо не зупинить ні заряд на морозі, ні розряд у спеку. Так каже підпис; \
         на пристрої це не підтверджено. Набори лишають «Ні» — єдиний безпечний стан для батареї, \
         що працює.")),
    ("disable_mos_temp", h(G, "app inventory 2.2 (0x3F, 0x1121 bit 3); bluetooth-jk02 6.7",
        "\"Yes\" presumably makes the BMS ignore the MOS temperature sensor, and with it the MOS \
         over-temperature protection: the JK app labels this factory switch \"Disable MOS Temp\". \
         Its effect is not confirmed. V19.30 does not list its code (0x3F), so a write may be \
         answered \"not supported\".",
        "«Так», імовірно, змушує BMS ігнорувати датчик температури MOS, а з ним і захист MOS від \
         перегріву: застосунок JK називає цей заводський перемикач «Disable MOS Temp». Як він \
         діє, не підтверджено. V19.30 не має його коду (0x3F) у списку, тож на запис може \
         відповісти «не підтримується».")),
    ("charge_otp", h(E, "register-map 2.3; device-behaviour 1, 4; article chargeOtp",
        "Charge over-temperature: above this battery temperature the charge MOS turns off. \
         Charging is allowed again below the charge over-temperature recovery, which must stay \
         lower. Range 30–100 °C; the presets set 70 °C, which is above the charging limit of, for \
         example, the EVE LF280K cell (55 °C). Keep it within the charging temperature in your \
         cells' datasheet.",
        "Перегрів під час заряду: вище цієї температури батареї MOS заряду вимикається. Заряд \
         знову дозволено нижче за «Відновлення заряду після перегріву», яке має бути нижчим. \
         Діапазон 30–100 °C; набори ставлять 70 °C — це вище за межу заряду, наприклад, комірки \
         EVE LF280K (55 °C). Тримайте значення в межах температури заряду з паспорта ваших \
         комірок.")),
    ("charge_otp_recovery", h(E, "register-map 2.3; device-behaviour 1, 4; article chargeOtpr",
        "Charge over-temperature recovery: after a charge over-temperature trip, charging is \
         allowed again once the battery has cooled below this. It must stay below the charge \
         over-temperature and above the charge under-temperature recovery. Range 30–100 °C; the \
         presets set 60 °C.",
        "Відновлення заряду після перегріву: після спрацювання захисту заряд знову дозволено, \
         коли батарея охолоне нижче за цю температуру. Значення має лишатися нижче за «Перегрів \
         під час заряду» і вище за «Відновлення заряду після холоду». Діапазон 30–100 °C; \
         набори ставлять 60 °C.")),
    ("charge_utp_recovery", h(E, "register-map 2.3; device-behaviour 1, 4; article chargeUtpr",
        "Charge under-temperature recovery: once the cold has blocked charging, it is allowed \
         again when the battery is warmer than this. It must stay above the charge \
         under-temperature and below the charge over-temperature recovery. Range −45…20 °C; the \
         presets set 0 °C.",
        "Відновлення заряду після холоду: коли холод заблокував заряд, він знову дозволений, \
         щойно батарея стане теплішою за цю температуру. Значення має лишатися вище за поріг \
         «Занизька температура для заряду» і нижче за «Відновлення заряду після перегріву». \
         Діапазон −45…20 °C; набори ставлять 0 °C.")),
    ("charge_utp", h(E, "register-map 2.3; device-behaviour 1, 4; article chargeUtp",
        "Charge under-temperature: below this battery temperature the BMS blocks charging. \
         LiFePO4 must not be charged below 0 °C: lithium plates onto the anode and the damage is \
         permanent, and the BMS can only block charging, not lower its current. So keep it at 0 \
         °C or above for LiFePO4 without a heater. Range −45…20 °C; the presets set −10 °C, below \
         that limit.",
        "Занизька температура для заряду: нижче цієї температури батареї BMS блокує заряд. \
         LiFePO4 не можна заряджати нижче 0 °C: літій осідає на аноді, і це пошкодження \
         незворотне, а BMS уміє лише заблокувати заряд, не зменшити його струм. Тож для LiFePO4 \
         без підігріву тримайте 0 °C або вище. Діапазон −45…20 °C; набори ставлять −10 °C, нижче \
         за цю межу.")),
    ("discharge_otp", h(E, "register-map 2.3; device-behaviour 1, 4; article dischargeOtp",
        "Discharge over-temperature: above this battery temperature the discharge MOS turns off \
         and the load loses power; discharging comes back below the discharge over-temperature \
         recovery. Range 30–100 °C; the presets set 70 °C. Keep it within the discharge \
         temperature in your cells' datasheet (55 °C for the EVE LF280K, for example).",
        "Перегрів під час розряду: вище цієї температури батареї MOS розряду вимикається і \
         навантаження лишається без живлення; розряд повертається нижче за «Відновлення розряду \
         після перегріву». Діапазон 30–100 °C; набори ставлять 70 °C. Тримайте в межах \
         температури розряду з паспорта ваших комірок (для EVE LF280K, наприклад, 55 °C).")),
    ("discharge_otp_recovery", h(E,
        "register-map 2.3; device-behaviour 1, 4; article dischargeOtpr",
        "Discharge over-temperature recovery: after a discharge over-temperature trip, the load \
         comes back once the battery has cooled below this. It must stay below the discharge \
         over-temperature. Range 30–100 °C; the presets set 60 °C.",
        "Відновлення розряду після перегріву: після спрацювання захисту навантаження \
         повертається, коли батарея охолоне нижче за цю температуру. Значення має лишатися \
         нижче за «Перегрів під час розряду». Діапазон 30–100 °C; набори ставлять 60 °C.")),
    ("discharge_utp_recovery", h(G,
        "register-map 2.6 (0x1122, marked ?); device-behaviour 1, 4; article dischargeUtpr",
        "By its label, the discharge under-temperature recovery: once the cold has blocked \
         discharging, it is allowed again when the battery is warmer than this. The meaning is \
         not confirmed (the docs mark it as assumed). It must stay above the discharge \
         under-temperature. Range −40…100 °C; the presets set −30 °C.",
        "За підписом — відновлення розряду після холоду: коли холод заблокував розряд, він \
         знову дозволений, щойно батарея стане теплішою за цю температуру. Зміст не \
         підтверджено (документація позначає його як припущення). Значення має лишатися вище за \
         поріг «Занизька температура для розряду». Діапазон −40…100 °C; набори ставлять −30 °C.")),
    ("discharge_utp", h(G,
        "register-map 2.6 (0x1122, marked ?); device-behaviour 1, 4; article dischargeUtp",
        "By its label, the discharge under-temperature: below this battery temperature the BMS \
         blocks discharging. The meaning is not confirmed (the docs mark it as assumed). \
         Discharging in the cold does not harm a cell the way charging does; the cell only gives \
         less. Range −40…100 °C; the presets set −35 °C, colder than, for example, the −20 °C the \
         EVE LF280K allows for discharging.",
        "За підписом — занизька температура для розряду: нижче цієї температури батареї BMS \
         блокує розряд. Зміст не підтверджено (документація позначає його як припущення). Розряд \
         на холоді не шкодить комірці так, як заряд; вона лише віддає менше. Діапазон −40…100 °C; \
         набори ставлять −35 °C — холодніше, ніж, наприклад, −20 °C, дозволені для розряду \
         комірки EVE LF280K.")),
    ("mos_otp", h(E, "register-map 2.3; device-behaviour 1, 4; article mosOtp",
        "Over-temperature of the board's power MOSFETs: above it both charging and discharging \
         stop, and they come back below the MOS over-temperature recovery. It protects the board, \
         not the cells: if it trips, the board carries more current than its cooling allows. \
         Range 50–110 °C; the presets set 80 °C.",
        "Перегрів силових MOSFET плати: вище цієї температури зупиняються і заряд, і розряд, а \
         повертаються нижче за «Відновлення після перегріву MOS». Він захищає плату, не комірки: \
         якщо спрацьовує, через плату йде більший струм, ніж дозволяє її охолодження. Діапазон \
         50–110 °C; набори ставлять 80 °C.")),
    ("mos_otp_recovery", h(E, "register-map 2.3; device-behaviour 1, 4; article mosOtpr",
        "MOS over-temperature recovery: after a MOS over-temperature trip, charging and \
         discharging come back once the MOSFETs have cooled below this. It must stay below the \
         MOS over-temperature. Range 50–110 °C; the presets set 70 °C.",
        "Відновлення після перегріву MOS: після спрацювання захисту заряд і розряд повертаються, \
         коли MOSFET охолонуть нижче за цю температуру. Значення має лишатися нижче за «Перегрів \
         MOS». Діапазон 50–110 °C; набори ставлять 70 °C.")),

    // Short Circuit
    ("scp_delay", h(E,
        "register-map 2.2; device-behaviour 1, 4; capabilities limits; article scpDelay",
        "How long a short-circuit current must last before both MOS turn off, in microseconds. A \
         short has to be cut within microseconds, before the current damages the MOSFETs. The \
         firmware accepts only 0–50 µs, although the app's field takes up to a second; advice \
         written for other boards (1500 µs is often quoted) cannot be entered here. The presets \
         set 5 µs.",
        "Скільки має тривати струм короткого замикання, перш ніж обидва MOS вимкнуться, у \
         мікросекундах. Коротке замикання треба відсікти за мікросекунди, поки струм не пошкодив \
         MOSFET. Прошивка приймає лише 0–50 мкс, хоча поле застосунку бере до секунди; поради для \
         інших плат (часто згадують 1500 мкс) сюди не ввести. Набори ставлять 5 мкс.")),
    ("scp_recovery", h(E, "register-map 2.2; device-behaviour 1, 4; article scprTime",
        "After a short-circuit trip the board waits this long, in seconds, then tries to switch \
         on again: a real short trips it again at once, a passing one lets the battery come back \
         by itself. Range 2–600 s; the presets set 5 s.",
        "Після спрацювання за коротким замиканням плата чекає стільки секунд, а потім пробує \
         ввімкнутися знову: справжнє замикання одразу її знову відключить, а короткочасне дасть \
         батареї повернутися самій. Діапазон 2–600 с; набори ставлять 5 с.")),

    // Heating
    ("heating", h(V,
        "register-map 2.6 (0x1114 bit 0, the heating test); device-behaviour 7; article dsgHeat",
        "Enables the heater output: with it On, the heater turns on below the heating start \
         temperature and, from the firmware, off above the stop temperature. On a device the \
         heating flag came on only while a charger supplied current, so heating needs charge \
         current. The presets leave it Off. Turn it on only when a heating pad is fitted. The JK \
         app labels it \"Dsg Heat\".",
        "Дозволяє вихід підігріву: коли «Увімкнено», підігрів вмикається нижче за температуру \
         ввімкнення і, за прошивкою, вимикається вище за температуру вимкнення. На пристрої \
         ознака підігріву загорялася, лише поки зарядний пристрій давав струм, тож підігріву \
         потрібен струм заряду. Набори лишають «Вимкнено». Вмикайте лише тоді, коли встановлено \
         нагрівальну плівку. Застосунок JK називає цей перемикач «Dsg Heat».")),
    ("heating_stop", h(E, "register-map 2.6 (0x1116); device-behaviour 4, 7; article heaterStop",
        "Above this battery temperature the heater switches off. It must stay above the heating \
         start temperature. Range −40…100 °C; the presets set 0 °C. It matters only with heating \
         enabled and a heater fitted.",
        "Вище цієї температури батареї підігрів вимикається. Значення має лишатися вище за \
         температуру ввімкнення. Діапазон −40…100 °C; набори ставлять 0 °C. Має значення лише з \
         дозволеним підігрівом і встановленим нагрівачем.")),
    ("heating_start", h(V,
        "register-map 2.6 (0x1116, the heating test); device-behaviour 4, 7; article heaterStart",
        "Below this battery temperature the heater switches on, if heating is enabled. It must \
         stay below the heating stop temperature. Range −40…100 °C; the presets set −10 °C. \
         Heating was seen to need charge current, and charging is blocked below the charge \
         under-temperature: compare the two when you set them. Its write was tried on a device.",
        "Нижче цієї температури батареї підігрів вмикається, якщо його дозволено. Значення має \
         лишатися нижче за температуру вимкнення. Діапазон −40…100 °C; набори ставлять −10 °C. \
         Перевірено: підігріву потрібен струм заряду. А нижче за поріг «Занизька температура \
         для заряду» заряд заблоковано: звіряйте ці два пороги, коли їх ставите. Його запис \
         випробувано на пристрої.")),

    // Alarm and Emergency
    ("intermittent_alarm", h(E,
        "register-map 2.6 (0x1114 bit 11); device-behaviour 10; article intermittent",
        "Makes a dry contact pulse instead of staying closed while its condition holds. A relay \
         or a generator start expects a contact that stays closed; a pulsing one suits a lamp or \
         a siren. The presets leave it Off.",
        "Змушує сухий контакт пульсувати замість лишатися замкненим, поки діє його умова. Реле чи \
         запуск генератора чекають на контакт, що лишається замкненим; пульсуючий годиться для \
         лампи чи сирени. Набори лишають «Вимкнено».")),
    ("buzzer_source", h(E,
        "register-map 4 (0x14E4, the source table); device-behaviour 10; article buzzerTrigger",
        "Which condition sounds the display's buzzer, chosen from the list (0 Off, 1 Low SOC, … \
         14 MOSFET abnormal). It switches on when that source crosses the trigger value and off \
         at the release value. It only decides when the display beeps: nothing is switched off by \
         it.",
        "Яка умова вмикає зумер дисплея, зі списку (0 — вимкнено, 1 — низький SOC, … 14 — \
         несправність MOSFET). Він вмикається, коли це джерело перетне поріг увімкнення, і \
         вимикається на порозі вимкнення. Це лише сигнал дисплея: нічого не вимикається.")),
    ("buzzer_trigger", h(E, "register-map 4 (0x14E8, the source table); article buzzerVals",
        "The level at which the display's buzzer switches on, in the unit of its source: whole °C \
         for a temperature (seen on a device) and, not yet checked, % for SOC, mV for a voltage \
         and mA for a current. The firmware does no range check. The release value is where it \
         switches off again.",
        "Рівень, на якому вмикається зумер дисплея, в одиницях його джерела: цілі °C для \
         температури (перевірено на пристрої), а також, ще не перевірено, % для SOC, мВ для \
         напруги і мА для струму. Межі прошивка не перевіряє. Поріг вимкнення — де зумер \
         вимкнеться знову.")),
    ("buzzer_release", h(E, "register-map 4 (0x14EC, the source table); article buzzerVals",
        "The level at which the display's buzzer switches off again, in the same unit as the \
         trigger value (whole °C for a temperature source). The firmware does no range check. It \
         is the level of a signal, not of a protection.",
        "Рівень, на якому зумер дисплея знову вимикається, у тих самих одиницях, що й поріг \
         увімкнення (цілі °C для температурного джерела). Межі прошивка не перевіряє. Це рівень \
         сигналу, а не захисту.")),
    ("dry1_source", h(E,
        "register-map 4 (0x14E4, the source table); device-behaviour 10; article dry1Trigger",
        "The condition that closes dry contact 1, a volt-free relay output for a signal lamp, a \
         generator start or a contactor, chosen from the same list as the buzzer's. It closes \
         when the source crosses the trigger value and opens at the release value. With nothing \
         wired to the contact it does nothing.",
        "Умова, що замикає сухий контакт 1 — безпотенційний вихід реле для сигнальної лампи, \
         запуску генератора чи контактора, — з того самого списку, що й для зумера. Контакт \
         замикається, коли джерело перетне поріг увімкнення, і розмикається на порозі вимкнення. \
         Якщо до контакту нічого не під'єднано, це нічого не робить.")),
    ("dry1_trigger", h(E, "register-map 4 (0x14F0, the source table); article dry1Vals",
        "The level at which dry contact 1 closes, in the unit of its source (whole °C for a \
         temperature; %, mV and mA not yet checked). The firmware does no range check. Choose it \
         for the device wired to the contact.",
        "Рівень, на якому замикається сухий контакт 1, в одиницях його джерела (цілі °C для \
         температури; %, мВ і мА ще не перевірено). Межі прошивка не перевіряє. Обирайте його під \
         пристрій, під'єднаний до контакту.")),
    ("dry1_release", h(E, "register-map 4 (0x14F4); article dry1Vals",
        "The level at which dry contact 1 opens again, in the same unit as its trigger value. The \
         firmware does no range check. It matters only with something wired to the contact.",
        "Рівень, на якому сухий контакт 1 знову розмикається, у тих самих одиницях, що й поріг \
         замикання. Межі прошивка не перевіряє. Має значення лише тоді, коли до контакту щось \
         під'єднано.")),
    ("dry2_source", h(E,
        "register-map 4 (0x14E6, the source table); device-behaviour 10; article dry2",
        "The condition that closes dry contact 2, chosen from the same list as the buzzer's; 0 \
         leaves the contact unused. It closes when the source crosses the trigger value and opens \
         at the release value. With nothing wired to the contact it does nothing.",
        "Умова, що замикає сухий контакт 2, з того самого списку, що й для зумера; 0 лишає \
         контакт без дії. Контакт замикається, коли джерело перетне поріг увімкнення, і \
         розмикається на порозі вимкнення. Якщо до контакту нічого не під'єднано, це нічого не \
         робить.")),
    ("dry2_trigger", h(E, "register-map 4 (0x14F8, the source table); article dry2",
        "The level at which dry contact 2 closes, in the unit of its source (whole °C for a \
         temperature; %, mV and mA not yet checked). The firmware does no range check.",
        "Рівень, на якому замикається сухий контакт 2, в одиницях його джерела (цілі °C для \
         температури; %, мВ і мА ще не перевірено). Межі прошивка не перевіряє.")),
    ("dry2_release", h(E, "register-map 4 (0x14FC); article dry2",
        "The level at which dry contact 2 opens again, in the same unit as its trigger value. The \
         firmware does no range check. It matters only with something wired to the contact.",
        "Рівень, на якому сухий контакт 2 знову розмикається, у тих самих одиницях, що й поріг \
         замикання. Межі прошивка не перевіряє. Має значення лише тоді, коли до контакту щось \
         під'єднано.")),
    ("button_emergency", h(G,
        "register-map 2.6 (0x1114 bit 10); capabilities switchStatus; bluetooth-jk02 6.3",
        "By its label, lets the BMS's button start an emergency start; what exactly it does is \
         not confirmed. The presets leave it Off. V19.30 answered \"not supported\" to its code, \
         and the register map lists the bit as not writable.",
        "За підписом — дозволяє запускати аварійний пуск кнопкою BMS; що саме він робить, не \
         підтверджено. Набори лишають «Вимкнено». V19.30 на його код відповіла «не \
         підтримується», а карта регістрів вважає цей біт незаписуваним.")),
    ("emergency_duration", h(E, "register-map 4 (0x1506); device-behaviour 3; article emergTime",
        "How long an emergency start lasts, 1 to 30 minutes: for that time the discharge MOS is \
         meant to stay on even while a protection holds it off (from the firmware; not tried on a \
         device). Writing this value starts the emergency start at once with the new duration, \
         even when only the number changes (seen on a device). \"Emergency start off\" on the \
         Service page, or \"emergency_off\" on the command line, stops it.",
        "Скільки триває аварійний пуск, від 1 до 30 хвилин: стільки часу MOS розряду має лишатися \
         увімкненим, навіть коли його тримає вимкненим захист (з прошивки; на пристрої не \
         випробувано). Запис цього значення одразу запускає аварійний пуск з новою тривалістю, \
         навіть якщо змінилося лише число (перевірено на пристрої). Зупиняє його «Вимкнути \
         аварійний пуск» на сторінці «Сервіс» або «emergency_off» у командному рядку.")),

    // Smart Sleep
    ("smart_sleep", h(E, "register-map 2.6 (0x1114 bit 6); device-behaviour 9; article smartSleep",
        "Lets the board fall into a low-power sleep after the smart sleep delay without current, \
         depending on the cell voltage against the smart sleep voltage. The docs give the \
         condition as the cells at or below that voltage, not checked on a device, and other \
         sources disagree on the side. It is meant for a battery that stands unused. The presets \
         leave it Off.",
        "Дозволяє платі перейти в сон із малим споживанням після часу «Затримка розумного сну» \
         без струму, залежно від напруги комірок відносно значення «Напруга розумного сну». \
         Документація описує умову як комірки на цій напрузі або нижче, на пристрої це не \
         перевірено, а інші джерела розходяться в тому, з якого боку. Він задуманий для батареї, \
         що стоїть без роботи. Набори лишають «Вимкнено».")),
    ("smart_sleep_voltage", h(E, "register-map 2.1; device-behaviour 4, 9; article smartSleepVolt",
        "The cell voltage the smart-sleep rule compares with. Range 1.2–4.4 V; the LiFePO4 preset \
         sets 3.500 V. With smart sleep off it is not used.",
        "Напруга комірки, з якою порівнює правило розумного сну. Діапазон 1.2–4.4 В; набір \
         LiFePO4 ставить 3.500 В. Із вимкненим розумним сном не використовується.")),
    ("smart_sleep_delay", h(V,
        "register-map 2.6 (0x1118); device-behaviour 3, 9; article smartSleepTime",
        "Hours without current before the board may sleep. Range 1–100 h; the presets set 24 h. A \
         write, even of the same value, restarts the countdown that the Status page shows as \
         \"Time until sleep\" (seen on a device). With smart sleep off it is not used.",
        "Скільки годин без струму, перш ніж плата може заснути. Діапазон 1–100 год; набори \
         ставлять 24 год. Запис, навіть того самого значення, перезапускає відлік, який сторінка \
         «Стан» показує як «Час до сну» (перевірено на пристрої). Із вимкненим розумним сном не \
         використовується.")),

    // Data and Communication
    ("device_address", h(V,
        "register-map 2.6 (0x1108); serial-ports 4; bluetooth-jk02 6.2; article deviceAddress",
        "The pack's address, set by the four DIP switches on the board (all off = 0); the two \
         digits at the end of the Bluetooth name are the same number. By summaries of the \
         vendor manual and owners' reports, 0 is a single battery or the host of a parallel set \
         and 1–15 the others, the host being the one wired to the inverter. This BMS does not \
         take the address over Bluetooth: V19.30 answered \"not supported\" to the write. \
         Change it with the DIP switches. On another installation, with two packs at the \
         addresses 0 and 1 on one inverter, the inverter showed the mean charge level of both \
         (51 % with packs at 55 % and 47 %).",
        "Адреса батареї, яку задають чотири DIP-перемикачі на платі (усі вимкнені — 0); дві \
         цифри в кінці назви Bluetooth — те саме число. За переказами інструкції виробника і \
         звітами власників, 0 — одна батарея або головна в паралельному наборі, 1–15 — решта, а \
         головна — та, що під'єднана до інвертора. Через Bluetooth ця BMS адреси не приймає: \
         V19.30 на запис відповіла «не підтримується». Змінюйте її DIP-перемикачами. На іншій \
         установці з двома батареями з адресами 0 і 1 інвертор показував середній рівень заряду \
         обох (51 % при 55 % і 47 %).")),
    ("timed_logging", h(E,
        "register-map 2.6 (0x1114 bit 8); device-behaviour 12; article timedData",
        "With it On, the board stores a record every data logging period, on top of the events it \
         logs anyway (every protection and every switch). The presets leave it Off.",
        "Коли «Увімкнено», плата зберігає запис кожен «Період запису даних», на додачу до подій, \
         які вона записує й так (кожен захист і кожне перемикання). Набори лишають «Вимкнено».")),
    ("logging_period", h(E, "register-map 4 (0x1500); device-behaviour 12; article timedData",
        "How often the board stores a timed record while timed data logging is On, in seconds. \
         Range 5–864000 s (10 days). It is not used while timed logging is Off.",
        "Як часто плата зберігає запис за часом, поки «Запис даних за часом» увімкнено, у \
         секундах. Діапазон 5–864000 с (10 днів). Поки запис за часом вимкнено, не \
         використовується.")),
    ("device_name", h(V, "register-map 4 (0x1460); app inventory 2.2 (0x9F); article userData",
        "A free text of up to 12 printable characters; the JK app calls it \"User Data 1\", the \
         docs \"Device name\". It reads JK-BMS from the factory and does not change how the \
         battery works: use it for your own note, the battery's number in a set for example. It \
         is not the Bluetooth name.",
        "Довільний текст до 12 друкованих символів; застосунок JK називає його «User Data 1», \
         документація — «Device name». Із заводу там JK-BMS, і на роботу батареї він не впливає: \
         пишіть свою позначку, наприклад номер батареї в наборі. Це не назва Bluetooth.")),
    ("user_data", h(V,
        "register-map 4 (0x1480); app inventory 2.2 (0xA2); article userData; bench 2026-12-20",
        "A second free text of up to 12 printable characters (\"User Data 2\" in the JK app), \
         JK-BMS from the factory. It does not change how the battery works. Its write was tried \
         on a device: another value and back.",
        "Другий довільний текст до 12 друкованих символів («User Data 2» у застосунку JK), із \
         заводу JK-BMS. На роботу батареї не впливає. Його запис випробувано на пристрої: інше \
         значення і назад.")),
    ("can_protocol", h(E, "serial-ports 1, 3; register-map 4 (0x14B2); article canProtocol",
        "The protocol and bit rate the BMS speaks on CAN, chosen from the list this BMS allows (a \
         bitmap in its device info). 0 is JK's own protocol at 250 kbit/s; the others are \
         inverter makers' battery protocols. Pick the number your inverter's manual names for its \
         battery protocol, then the same protocol on the inverter. A change can cut the link of \
         whatever is on the CAN bus until both sides match; whether it applies at once or only \
         after a restart is not confirmed.",
        "Протокол і швидкість, якими BMS говорить по CAN, з переліку, який ця BMS дозволяє \
         (бітова маска в даних про пристрій). 0 — власний протокол JK на 250 кбіт/с; решта — \
         протоколи батарей від виробників інверторів. Оберіть номер, який інструкція вашого \
         інвертора називає для протоколу батареї, а потім той самий протокол на інверторі. Зміна \
         може обірвати зв'язок того, що на шині CAN, доки обидві сторони не збіжуться; чи діє \
         вона одразу, чи лише після перезапуску, не підтверджено.")),
    ("uart1_protocol", h(V, "serial-ports-and-can 1, 2; register-map 4 (0x14B2); article uart1",
        "The protocol of the first serial port, chosen from the list this BMS allows for it (a \
         bitmap in its device info). The number sets the baud rate and the frame format: 1 is \
         JK's own RS485 Modbus at 115200 baud, the one monitoring devices use. Which connector on \
         the board is this port can differ between board revisions: on a test unit the RS485 \
         connector that answered Modbus was not this port. A device on this port can stop hearing \
         the BMS when the protocol changes, possibly only after the next restart (not confirmed); \
         it can be switched back from the display or over Bluetooth.",
        "Протокол першого послідовного порту, з переліку, який ця BMS для нього дозволяє (бітова \
         маска в даних про пристрій). Номер задає швидкість і формат кадрів: 1 — власний RS485 \
         Modbus від JK на 115200 бод, яким користуються пристрої моніторингу. Який роз'єм на \
         платі відповідає цьому порту, може залежати від ревізії плати: на тестовому пристрої \
         роз'єм RS485, що відповідав по Modbus, був не цим портом. Пристрій на цьому порту може \
         перестати чути BMS після зміни протоколу, можливо, лише після наступного перезапуску (не \
         підтверджено); повернути протокол можна з дисплея або через Bluetooth.")),
    ("uart2_protocol", h(E,
        "serial-ports 1, 2, 4; register-map 4 (0x14D4); bluetooth-jk02 6.7; article uart23",
        "The protocol of the second serial port. On a pack with address 0 the BMS sets 21 here \
         itself (presumably as the host of a parallel set; the number is not in the JK app's \
         list). On one test device this port, not the first, seemed to be the RS485 connector \
         that answered Modbus. The register map lists it as not writable over Modbus, and V19.30 \
         does not list its Bluetooth code (0xA8): a write may be answered \"not supported\". \
         Changing it can cut the link of a device on this port.",
        "Протокол другого послідовного порту. На батареї з адресою 0 BMS сама ставить тут 21 \
         (імовірно, як головна в паралельному наборі; у списку застосунку JK цього номера немає). \
         На одному тестовому пристрої саме цей порт, а не перший, схоже, був роз'ємом RS485, що \
         відповідав по Modbus. Карта регістрів вважає його незаписуваним через Modbus, а V19.30 \
         не має його коду Bluetooth (0xA8) у списку: на запис може відповісти «не підтримується». \
         Зміна може обірвати зв'язок пристрою на цьому порту.")),
    ("uart3_protocol", h(E, "serial-ports 1, 2; register-map 4 (0x1508); article uart23",
        "The protocol of the third serial port, chosen from the list this BMS allows for it. On \
         the test battery it is 15, \"JK BMS PBxx SERIES LCD Protocol\", the protocol of JK's own \
         display: changing it can silence the display. The firmware takes a number below 32 that \
         the port's bitmap enables.",
        "Протокол третього послідовного порту, з переліку, який ця BMS для нього дозволяє. На \
         тестовій батареї тут 15, «JK BMS PBxx SERIES LCD Protocol» — протокол власного дисплея \
         JK: зміна може вимкнути дисплей. Прошивка приймає номер, менший за 32, дозволений \
         бітовою маскою порту.")),
    ("uart4_protocol", h(G, "app inventory 1.6, 2.2 (0xB8); register-map 4 (0x1510)",
        "The protocol of a fourth serial port, as the JK app reads and writes it (code 0xB8). \
         The register map sees this byte as a copy of a settings byte instead: 0 after a start, \
         it takes a value when a setting next changes (161 on the test device). So what it is \
         on this board is not confirmed. V19.30 does not list the code: a write may be answered \
         \"not supported\".",
        "Протокол четвертого послідовного порту, як його читає і записує застосунок JK (код \
         0xB8). Карта регістрів натомість вважає цей байт копією байта налаштувань: після \
         увімкнення там 0, а значення з'являється з наступною зміною будь-якого налаштування \
         (на тестовому пристрої — 161). Тож що це на цій платі, не підтверджено. V19.30 не має \
         цього коду в списку: на запис може відповісти «не підтримується».")),
    ("uart1_protocols", h(V, "register-map 4 (0x14B4); serial-ports 1",
        "The protocols this BMS allows on its first serial port: bit n set means protocol n can \
         be chosen. The JK app and JK Pulse build the list of \"UART1 protocol\" from it. Read \
         only.",
        "Протоколи, які ця BMS дозволяє на першому послідовному порту: встановлений біт n \
         означає, що протокол n можна обрати. Застосунок JK і JK Pulse будують з нього перелік \
         для поля «Протокол UART1 (перший послідовний порт)». Лише для читання.")),
    ("can_protocols", h(V, "register-map 4 (0x14C4); serial-ports 1",
        "The CAN protocols this BMS allows: bit n set means protocol n can be chosen. The JK app \
         and JK Pulse build the list of \"CAN protocol\" from it. Read only.",
        "Протоколи CAN, які ця BMS дозволяє: встановлений біт n означає, що протокол n можна \
         обрати. Застосунок JK і JK Pulse будують з нього перелік для поля «Протокол CAN». Лише \
         для читання.")),
    ("uart2_protocols", h(V, "register-map 4 (0x14D4); serial-ports 1",
        "The protocols this BMS allows on its second serial port: bit n set means protocol n can \
         be chosen. The JK app and JK Pulse build the list of \"UART2 protocol\" from it; when \
         it allows none, only the value read is shown. Read only.",
        "Протоколи, які ця BMS дозволяє на другому послідовному порту: встановлений біт n \
         означає, що протокол n можна обрати. Застосунок JK і JK Pulse будують з нього перелік \
         для поля «Протокол UART2 (другий послідовний порт)»; коли не дозволено жодного, видно \
         лише прочитане значення. Лише для читання.")),
    ("uart3_protocols", h(E, "register-map 4 (0x1508); serial-ports 1",
        "The protocols this BMS allows on its third serial port: bit n set means protocol n can \
         be chosen. The JK app and JK Pulse build the list of \"UART3 protocol\" from it. Read \
         only.",
        "Протоколи, які ця BMS дозволяє на третьому послідовному порту: встановлений біт n \
         означає, що протокол n можна обрати. Застосунок JK і JK Pulse будують з нього перелік \
         для поля «Протокол UART3 (третій послідовний порт)». Лише для читання.")),

    // Charge Control
    ("special_charger", h(G,
        "register-map 2.6 (0x1114 bit 5); capabilities switchStatus; app inventory 2.2 (0x2C)",
        "By its label, the detection of a special charger; what it does is not confirmed. The \
         Status page's \"Special charger\" shows whether one is plugged in. The register map \
         lists this bit as not writable, and V19.30 does not list its code (0x2C): a write may be \
         answered \"not supported\".",
        "За підписом — виявлення спеціального зарядного пристрою; що він робить, не підтверджено. \
         Рядок «Спеціальне зарядне» на сторінці «Стан» показує, чи такий під'єднано. Карта \
         регістрів вважає цей біт незаписуваним, а V19.30 не має його коду (0x2C) у списку: на \
         запис може відповісти «не підтримується».")),
    ("charging_float_mode", h(V,
        "charging-and-soc 1.1, 2.1; register-map 2.6; article floatMode; bench 2026-12-20",
        "Turns on the three charge stages. In Bulk and Absorption the BMS asks the inverter for \
         RCV × cells, in Float for RFV × cells (from the firmware); Float ends when the state of \
         charge has fallen by the re-bulk SOC drop (seen on a device). Off: the BMS always asks \
         for RCV. It matters when the inverter takes its charge voltage from the BMS over CAN or \
         RS485. The presets leave it Off.",
        "Вмикає три етапи заряду. На Bulk і Absorption BMS просить в інвертора RCV × кількість \
         комірок, на Float — RFV × кількість комірок (з прошивки); Float закінчується, коли \
         рівень заряду впаде на «Падіння SOC до нового заряду» (перевірено на пристрої). \
         «Вимкнено»: BMS завжди просить RCV. Має значення, коли інвертор бере напругу заряду \
         від BMS через CAN або RS485. Набори лишають «Вимкнено».")),
    ("rcv_time", h(V, "charging-and-soc 1.1, 2.1; register-map 4 (0x1504); article rcvTime",
        "How long Absorption lasts once the pack has passed RCV × cells, in hours (stored in \
         tenths of an hour). The BMS ends Absorption on this timer, not when the current has died \
         away, and nothing restarts it (seen on a device). At its end the pack must still be \
         above the SOC 100 % voltage × cells to enter Float, else the BMS goes back to Bulk. \
         Range 0.1–25 h.",
        "Скільки триває Absorption після того, як батарея перевищила RCV × кількість комірок, у \
         годинах (зберігається в десятих частках години). BMS закінчує Absorption за цим \
         таймером, а не тоді, коли струм зійшов нанівець, і ніщо його не перезапускає (перевірено \
         на пристрої). Наприкінці батарея має бути вище за напругу SOC 100 % × кількість комірок, \
         щоб перейти у Float, інакше BMS повертається до Bulk. Діапазон 0.1–25 год.")),
    ("rfv_time", h(V, "register-map 4 (0x1504); charging-and-soc 1.2, 2.2; bluetooth-jk02 6.4",
        "The time at RFV after which older firmware left Float. Since V19.10 the timer is gone \
         and Float ends by the state of charge instead (the re-bulk SOC drop). V19.30 answered \
         \"not supported\" to this write, and, from the firmware, the value is not used.",
        "Час на напрузі RFV, після якого старіші прошивки виходили з Float. З V19.10 цього \
         таймера немає, і Float закінчується за рівнем заряду («Падіння SOC до нового заряду»). \
         V19.30 на цей запис відповіла «не підтримується», і, за прошивкою, значення не \
         використовується.")),
    ("cell_rfv", h(E,
        "register-map 2.1; charging-and-soc 1.1, 1.5; device-behaviour 4, 5; article cellRfv",
        "The charge voltage per cell the BMS asks the inverter for in Float, with float mode on: \
         RFV × cells. LiFePO4 needs no trickle charge, so a value near the voltage a full cell \
         settles at keeps almost no current flowing in Float. Equal to RCV, Float changes \
         nothing. Range 1.2–4.4 V; the LiFePO4 preset sets 3.350 V.",
        "Напруга заряду на комірку, яку BMS просить в інвертора на етапі Float, коли режим \
         підтримки ввімкнено: RFV × кількість комірок. LiFePO4 не потребує підзаряду, тож \
         значення біля напруги, на якій повна комірка встановлюється сама, майже не пускає струм \
         у Float. Якщо воно дорівнює RCV, Float нічого не змінює. Діапазон 1.2–4.4 В; набір \
         LiFePO4 ставить 3.350 В.")),
    ("rebulk_soc", h(V, "charging-and-soc 1.1, 1.5, 2.1; register-map 4 (0x1510); article reBulk",
        "How many percent the state of charge may fall during Float before the BMS goes back to \
         Bulk and asks for the full charge voltage again, counted from the state of charge when \
         Float began. Range 1–50 %. At 1 Float ends at 99 %, after about half a percent of the \
         capacity (seen on a device), so the battery moves between stages all day; a larger value \
         lets Float survive small loads.",
        "На скільки відсотків рівень заряду може впасти під час Float, перш ніж BMS повернеться \
         до Bulk і знову попросить повну напругу заряду; рахується від рівня заряду на початку \
         Float. Діапазон 1–50 %. З 1 Float закінчується на 99 %, приблизно після пів відсотка \
         ємності (перевірено на пристрої), тож батарея цілий день переходить між етапами; більше \
         значення дає Float пережити невеликі навантаження.")),

    // Factory
    ("kers", h(G, "app inventory 2.2 (0x3C); bluetooth-jk02 6.7",
        "A factory switch the JK app labels \"KERS\" (bit 0 of settings byte 0x1121). Its meaning \
         is not confirmed: no source describes it. V19.30 does not list its code, so a write may \
         be answered \"not supported\".",
        "Заводський перемикач, який застосунок JK називає «KERS» (біт 0 байта налаштувань \
         0x1121). Що він робить, не підтверджено: жодне джерело цього не описує. V19.30 не має \
         його коду в списку, тож на запис може відповісти «не підтримується».")),
    ("cell_voltage_filter", h(G, "app inventory 2.2 (0x3D, 0x1121 bit 1); bluetooth-jk02 6.7",
        "A factory switch the JK app labels \"Cell Vtg Filter\" (bit 1 of settings byte 0x1121). \
         By its name it filters the cell voltage readings; what it does is not confirmed. V19.30 \
         does not list its code, so a write may be answered \"not supported\".",
        "Заводський перемикач, який застосунок JK називає «Cell Vtg Filter» (біт 1 байта \
         налаштувань 0x1121). За назвою він фільтрує показання напруги комірок; що він робить, не \
         підтверджено. V19.30 не має його коду в списку, тож на запис може відповісти «не \
         підтримується».")),
    ("charge_discharge_mutex", h(G, "app inventory 2.2 (0x3E, 0x1121 bit 2); bluetooth-jk02 6.7",
        "A factory switch the JK app labels \"Chg&Dsg Mutex\" (bit 2 of settings byte 0x1121). By \
         its name charging and discharging would exclude each other; what it does is not \
         confirmed. V19.30 does not list its code, so a write may be answered \"not supported\".",
        "Заводський перемикач, який застосунок JK називає «Chg&Dsg Mutex» (біт 2 байта \
         налаштувань 0x1121). За назвою заряд і розряд мали б виключати одне одного; що він \
         робить, не підтверджено. V19.30 не має його коду в списку, тож на запис може відповісти \
         «не підтримується».")),
    ("distributor_id", h(E, "app inventory 2.2 (0xA4), 3; register-map 4 (0x14B0)",
        "An identifier of the BMS's distributor, read and written by the JK app. The app refuses \
         to work with a BMS whose distributor ID is not 0 (it says to contact the dealer and \
         disconnects), so leave it at 0. The firmware does not check its range.",
        "Ідентифікатор дистриб'ютора BMS, який читає і записує застосунок JK. Застосунок \
         відмовляється працювати з BMS, чий ідентифікатор не 0 (просить звернутися до продавця і \
         від'єднується), тож лишайте 0. Межі прошивка не перевіряє.")),
    ("current_range", h(G,
        "app inventory 2.2 (0x26); register-map 2.6 (0x1110); bluetooth-jk02 6.2",
        "A factory setting the JK app calls \"Current Range\": by its name the range of the \
         current sensor, in A. The docs call 0x1110 an undocumented factory constant, so the \
         meaning is not confirmed. A wrong value would give a wrong current and state of charge. \
         V19.30 answered \"not supported\" to this write.",
        "Заводське налаштування, яке застосунок JK називає «Current Range»: за назвою — діапазон \
         датчика струму, в А. Документація вважає 0x1110 неописаною заводською сталою, тож зміст \
         не підтверджено. Хибне значення дало б хибні струм і рівень заряду. V19.30 на цей запис \
         відповіла «не підтримується».")),

    // Wire Resistance
    ("wire_resistance_", h(E, "register-map 2.5; article wireRes",
        "The resistance of the busbar or cable between this cell and the next, in mΩ. Under \
         current the BMS subtracts current × this resistance from the cell's reading. 0 means no \
         correction and is the factory value. Write only a value you measured: a guess distorts \
         the cell voltages under load. Range 0–2000 mΩ. Write only the slots of the cells there \
         are: a write past the cell count once coincided with both MOS switching off for a \
         second.",
        "Опір шини або кабелю між цією коміркою і наступною, у мОм. Під струмом BMS віднімає від \
         показу комірки струм × цей опір. 0 — без поправки, заводське значення. Записуйте лише \
         виміряне: вгадане спотворить напруги комірок під навантаженням. Діапазон 0–2000 мОм. \
         Записуйте лише позиції наявних комірок: запис за межами кількості комірок одного разу \
         збігся з вимкненням обох MOS на секунду.")),

    // Device
    ("model", h(V, "register-map 4 (0x1400); app inventory 1.7",
        "The BMS's model name as the BMS reports it, for example JK-PB2A16S20P (the JK app reads \
         15 characters of it). The Overview shows it with the hardware and firmware versions.",
        "Назва моделі BMS, як її повідомляє BMS, наприклад JK-PB2A16S20P (застосунок JK читає 15 \
         її символів). Сторінка «Огляд» показує її разом із версіями апаратури й прошивки.")),
    ("max_cells", h(E, "app inventory 3; capabilities maxCells; register-map 2.4",
        "The most cells this board can manage in series, as the BMS reports it. The cell count \
         may not go above it (JK Pulse warns when a typed one does); the JK app sizes its cell \
         grid by it.",
        "Найбільша кількість послідовних комірок, яку підтримує ця плата, як її повідомляє BMS. \
         «Кількість комірок» не може бути більшою (JK Pulse попереджає, коли введено більше); \
         застосунок JK будує за нею сітку комірок.")),
    ("hardware_version", h(V, "register-map 4 (0x1410)",
        "The board's hardware version, as the BMS reports it (19A on the test board). Read only.",
        "Версія апаратури плати, як її повідомляє BMS (19A на тестовій платі). Лише для \
         читання.")),
    ("firmware_version", h(V, "register-map 4 (0x1418), 5; charging-and-soc 1.2",
        "The firmware version (19.30 on the test board). Some facts in this help depend on it: \
         V19.10 replaced the RFV timer with the re-bulk SOC drop, and V19.36 added SOC and SOH \
         calibration. Read only.",
        "Версія прошивки (19.30 на тестовій платі). Від неї залежать деякі речі в цих підказках: \
         V19.10 замінила таймер RFV на «Падіння SOC до нового заряду», а V19.36 додала \
         калібрування SOC і SOH. Лише для читання.")),
    ("serial", h(V, "register-map 4 (0x1450); app inventory 1.7",
        "The factory identifier, the JK app's serial number: the same text as the factory \
         Bluetooth name. Read only. Keep it out of screenshots you share.",
        "Заводський ідентифікатор, серійний номер у застосунку JK: той самий текст, що й \
         заводська назва Bluetooth. Лише для читання. Не показуйте його на знімках екрана, якими \
         ділитеся.")),
    ("manufacturing_date", h(E, "register-map 4 (0x1448); app inventory 1.7, 2.2 (0x9E)",
        "The manufacturing date, as YYMMDD; the JK app calls it \"First On Date\". It can be \
         written only while it reads 000000, and the JK app then writes today's date by itself, a \
         second after connecting. Once written it cannot be changed, so check a \
         typed date twice.",
        "Дата виготовлення, у вигляді РРММДД; застосунок JK називає її «First On Date». Записати \
         її можна, лише поки там 000000, і тоді застосунок JK сам записує сьогоднішню дату за \
         секунду після підключення. Після запису змінити її не можна, тож двічі перевірте введену \
         дату.")),
    ("total_run_time", h(V, "register-map 4 (0x1420); device-behaviour 12",
        "How long the BMS has run in all since it was made, in seconds; a restart does not reset \
         it (seen on a device). The window shows it in days and hours.",
        "Скільки BMS пропрацювала загалом від виготовлення, у секундах; перезапуск його не скидає \
         (перевірено на пристрої). Вікно показує його в днях і годинах.")),
    ("power_on_count", h(V, "register-map 4 (0x1424), 5 (0x1616); device-behaviour 12",
        "How many times the BMS has started; a restart adds one (seen on a device).",
        "Скільки разів BMS запускалася; кожен перезапуск додає одиницю (перевірено на \
         пристрої).")),
    ("can_library_version", h(V, "register-map 4 (0x1506); serial-ports 3.1",
        "The version of the BMS's library of CAN protocols (1 on the test device). Read only.",
        "Версія бібліотеки протоколів CAN у BMS (1 на тестовому пристрої). Лише для читання.")),
    ("hardware_option", h(G, "app inventory 1.7 (0x14B8)",
        "The JK app's \"Hardware option\" from its About screen, a text of up to 12 characters. \
         What it encodes is not confirmed.",
        "«Hardware option» з екрана «About» застосунку JK, текст до 12 символів. Що він кодує, не \
         підтверджено.")),
    ("mptl_version", h(G, "app inventory 1.7 (0x14E7); capabilities uartMPTLVer, canMPTLVer",
        "A version byte the JK app's About screen shows as an \"MPTL\" version. The vendor's \
         model calls it \"UART MPT L Ver\", next to \"CAN MPT L Ver\", which is the CAN protocol \
         library's version, so it is probably the serial protocol library's; that is not \
         confirmed.",
        "Байт версії, який екран «About» застосунку JK показує як версію «MPTL». Модель виробника \
         називає його «UART MPT L Ver», поруч із «CAN MPT L Ver» — версією бібліотеки протоколів \
         CAN, тож це, імовірно, версія бібліотеки протоколів послідовних портів; це не \
         підтверджено.")),
    ("bt_name", h(E,
        "register-map 4 (0x1428); device-behaviour 3; serial-ports 4; bluetooth-jk02 6.5",
        "The name the Bluetooth module advertises, with the pack address added as -NN (-00, -01, \
         …). A write renames the module at once: the link drops, and apps that knew the old name \
         lose the BMS until they find the new one. At most 12 characters can be written, while \
         the factory name can be longer (15 characters on a test device), so writing the same \
         name back would cut it.",
        "Назва, яку оголошує модуль Bluetooth, з адресою батареї в кінці як -NN (-00, -01, …). \
         Запис одразу перейменовує модуль: зв'язок рветься, а застосунки, що знали стару назву, \
         втрачають BMS, доки не знайдуть нову. Записати можна щонайбільше 12 символів, а \
         заводська назва буває довшою (15 символів на тестовому пристрої), тож запис тієї самої \
         назви її обрізав би.")),
    ("bt_passcode", h(E, "app inventory 2.3; register-map 4 (0x1438); design 9.4",
        "The passcode the JK app asks for when it connects, if the BMS's device info requests the \
         prompt. The BMS itself never checks it: the app compares it inside the phone, and any \
         client that reads the device info, JK Pulse included, can see it. Treat it as a guard \
         against a neighbour's accidental taps, not as security. The window shows it only after \
         Show, the command line only with \"info --show-passcodes\"; at most 12 characters. Write \
         the new one down.",
        "Пароль, який застосунок JK питає під час підключення, якщо дані про пристрій BMS \
         вимагають запиту. Сама BMS його не перевіряє: застосунок порівнює його в телефоні, а \
         будь-який клієнт, що читає дані про пристрій, зокрема JK Pulse, може його побачити. Це \
         запобіжник від випадкових натискань сусіда, а не захист. Вікно показує його лише після \
         «Показати», командний рядок — лише з «info --show-passcodes»; щонайбільше 12 символів. \
         Запишіть новий.")),
    ("setup_passcode", h(E,
        "app inventory 2.3; register-map 3 (alarm bit 19), 4 (0x1470); design 9.4",
        "The passcode the JK app asks for before it lets you change settings. As with the \
         Bluetooth passcode, the BMS never checks it: the app compares it inside the phone. JK \
         Pulse writes without it. While it is still the factory one, alarm bit 19 (\"Setup \
         passcode is still the factory one\") stays on, and another value clears it (seen on \
         another JK model). The window shows it only after Show, the command line only with \
         \"info --show-passcodes\"; at most 12 characters. Write the new one down.",
        "Пароль, який застосунок JK питає, перш ніж дозволити змінювати налаштування. Як і пароль \
         Bluetooth, BMS його не перевіряє: застосунок порівнює його в телефоні. JK Pulse записує \
         без нього. Поки він заводський, біт тривоги 19 («Пароль налаштувань досі заводський») \
         лишається ввімкненим, а інше значення його знімає (бачили на іншій моделі JK). Вікно \
         показує його лише після «Показати», командний рядок — лише з «info --show-passcodes»; \
         щонайбільше 12 символів. Запишіть новий.")),

    // Commands
    ("restart", h(V, "register-map 5 (0x1616); bluetooth-jk02 6.6, 6.7",
        "Restarts the BMS's controller. Over Modbus it was seen: the BMS answered, restarted \
         within about a second, kept its settings and state of charge, and counted one more \
         power-on. Over Bluetooth the code is not in V19.30's command list and has not been \
         tried.",
        "Перезапускає контролер BMS. Через Modbus це бачили: BMS відповіла, перезапустилася \
         приблизно за секунду, зберегла налаштування й рівень заряду і додала одне ввімкнення до \
         лічильника. Через Bluetooth цього коду немає в списку команд V19.30, і його не \
         випробовували.")),
    ("shutdown", h(E, "register-map 5 (0x1604); bluetooth-jk02 6.6, 6.7",
        "Turns the BMS off about a second after the command (from the firmware): the load loses \
         power. Over Bluetooth the code is not in V19.30's command list and has not been tried. \
         A BMS that switched itself off at the power-off voltage wakes with its button or a \
         charger; after this command the same is expected, not tried.",
        "Вимикає BMS приблизно за секунду після команди (з прошивки): навантаження лишається \
         без живлення. Через Bluetooth цього коду немає в списку команд V19.30, і його не \
         випробовували. BMS, яка вимкнулася сама на напрузі вимкнення, прокидається від кнопки \
         або зарядного пристрою; після цієї команди очікується те саме, але не випробувано.")),
    ("factory_reset", h(E, "register-map 5 (0x1618); bluetooth-jk02 6.6, 6.7",
        "Returns every setting to the factory defaults while keeping the voltage and current \
         calibration (from the firmware, not tried). Every value you set has to be entered again. \
         JK Pulse never sends the full reset that also erases the calibration. Over Bluetooth the \
         code is not in V19.30's command list.",
        "Повертає всі налаштування до заводських, зберігаючи калібрування напруги і струму (з \
         прошивки, не випробувано). Усе, що ви налаштували, доведеться вводити знову. Повного \
         скидання, що стирає й калібрування, JK Pulse ніколи не надсилає. Через Bluetooth цього \
         коду немає в списку команд V19.30.")),
    ("preset_ncm", h(E, "register-map 5 (0x160A); device-behaviour 2.2, 4",
        "Loads the Li-ion (NCM) preset: every setting but the pack address is overwritten with \
         the preset's values (for example Cell OVP 4.200 V, Cell UVP 2.820 V, RCV 4.190 V), and \
         the state of charge is estimated afresh from the cell voltages. Never load it on a \
         LiFePO4 battery. Undoing it means writing every field back by hand. From the firmware; \
         not tried.",
        "Завантажує набір Li-ion (NCM): усі налаштування, крім адреси батареї, переписуються \
         значеннями набору (наприклад OVP 4.200 В, UVP 2.820 В, RCV 4.190 В), а рівень заряду \
         оцінюється заново з напруги комірок. Ніколи не завантажуйте його на батарею LiFePO4. \
         Скасувати — лише записавши кожне поле назад вручну. З прошивки; не випробувано.")),
    ("preset_lfp", h(V, "register-map 5 (0x160C); device-behaviour 2.2, 4; article chemPreset",
        "Loads the LiFePO4 preset: every setting but the pack address is overwritten with the \
         preset's values (Cell OVP 3.650 V, Cell UVP 2.500 V, RCV 3.450 V, capacity 200 Ah, \
         charging allowed down to −10 °C, float mode off), and the state of charge is estimated \
         afresh from the cell voltages (seen on a device over Modbus). Check the capacity and the \
         low-temperature limits afterwards. Undoing it means writing every field back by hand.",
        "Завантажує набір LiFePO4: усі налаштування, крім адреси батареї, переписуються \
         значеннями набору (OVP 3.650 В, UVP 2.500 В, RCV 3.450 В, ємність 200 А·год, заряд \
         дозволено до −10 °C, режим підтримки вимкнено), а рівень заряду оцінюється заново з \
         напруги комірок (перевірено на пристрої через Modbus). Потім перевірте ємність і \
         температурні межі. Скасувати — лише записавши кожне поле назад вручну.")),
    ("preset_lto", h(E, "register-map 5 (0x160E); device-behaviour 2.2, 4",
        "Loads the LTO (lithium titanate) preset: every setting but the pack address is \
         overwritten (for example Cell OVP 2.700 V, Cell UVP 1.800 V, RCV 2.680 V), and the state \
         of charge is estimated afresh. Only for LTO cells. Undoing it means writing every field \
         back by hand. From the firmware; not tried.",
        "Завантажує набір LTO (літій-титанат): усі налаштування, крім адреси батареї, \
         переписуються (наприклад OVP 2.700 В, UVP 1.800 В, RCV 2.680 В), а рівень заряду \
         оцінюється заново. Лише для комірок LTO. Скасувати — лише записавши кожне поле назад \
         вручну. З прошивки; не випробувано.")),
    ("emergency_on", h(E,
        "register-map 5 (0x1610); device-behaviour 8; app inventory 2.2 (0x6B); article emergency",
        "Starts the emergency start: the discharge MOS turns on for the emergency duration even \
         while a protection holds it off, so that an inverter can start from a battery that cut \
         out on low voltage. The same code toggles, and a second one cancels it, so JK Pulse \
         sends it only while no emergency start runs (the time left is 0). The cells are already \
         low: start charging at once. Seen over Modbus: the countdown started and a second \
         command stopped it; the bypass of a protection and the Bluetooth command were not \
         tried.",
        "Вмикає аварійний пуск: MOS розряду вмикається на «Тривалість аварійного пуску», навіть \
         коли захист тримає його вимкненим, щоб інвертор міг запуститися від батареї, яка \
         відключилася через низьку напругу. Той самий код перемикає, і друга команда скасовує \
         пуск, тож JK Pulse надсилає її, лише поки аварійний пуск не діє (залишок 0). Комірки вже \
         майже порожні: одразу починайте заряд. Через Modbus бачили, що відлік запускається, а \
         друга команда його зупиняє; обхід захисту і команду через Bluetooth не випробовували.")),
    ("emergency_off", h(V, "register-map 5 (0x1610); device-behaviour 8; app inventory 2.2 (0x6B)",
        "Cancels a running emergency start: it is the same code a second time (seen over Modbus: \
         the time left went to 0). JK Pulse sends it only while the time left is above 0, \
         since on a stopped one it could start it. Over Bluetooth not tried.",
        "Скасовує аварійний пуск, що діє: це той самий код удруге (через Modbus перевірено: \
         залишок упав до 0). JK Pulse надсилає його, лише поки залишок більший за 0, бо на \
         зупиненому він міг би запустити пуск. Через Bluetooth не випробовували.")),
    ("voltage_calibration", h(V, "register-map 5 (0x1600); device-behaviour 11; article voltCal",
        "Tells the BMS the true pack voltage, in mV (53.2 V is 53200), measured with a good \
         meter on the battery's own terminals with no current flowing; the BMS rescales its \
         voltage readings (new factor = old × true ÷ measured). It refuses a result outside \
         2.95–3.05 (seen on a device), so only a small correction is possible: about −1.5 % to \
         +1.8 % from a factor of 2.995; the Status page's \"Pack voltage calibration factor\" \
         shows yours. A wrong value gives wrong voltages to every protection. Over Bluetooth not \
         tried.",
        "Повідомляє BMS справжню напругу батареї, у мВ (53.2 В — це 53200), виміряну добрим \
         мультиметром на клемах самої батареї без струму; BMS змінює масштаб своїх вимірів \
         напруги (новий коефіцієнт = старий × справжня ÷ виміряна). Результат поза 2.95–3.05 вона \
         відхиляє (перевірено на пристрої), тож можлива лише мала поправка: приблизно від −1.5 % \
         до +1.8 % при коефіцієнті 2.995; ваш показує рядок «Коефіцієнт калібрування напруги» на \
         сторінці «Стан». Хибне значення дає хибні напруги всім захистам. Через Bluetooth не \
         випробовували.")),
    ("current_calibration", h(E, "register-map 5 (0x1606); device-behaviour 11; article currCal",
        "Calibrates the current reading, in mA, not in amperes as in the JK app: 5 A is 5000. \
         With no current flowing, send 0 (or anything below 51) to set the zero point; while \
         current flows, that would make every later reading wrong. Under a known load, send the \
         true current to set the gain, which must stay within ±20 % (from the firmware, not \
         tried). The state of charge is counted from this reading: calibrate only with a \
         trustworthy clamp meter or shunt.",
        "Калібрує показ струму, у мА, а не в амперах, як у застосунку JK: 5 А — це 5000. Без \
         струму надішліть 0 (або будь-що менше за 51), щоб задати нуль; поки струм тече, це \
         зробило б хибними всі подальші покази. Під відомим навантаженням — справжній струм, щоб \
         задати коефіцієнт, який має лишатися в межах ±20 % (з прошивки, не випробувано). Рівень \
         заряду рахується саме з цього показу: калібруйте лише за надійними струмовими кліщами \
         або шунтом.")),
    ("soc_calibration", h(E,
        "register-map 5 (0x1630); device-behaviour 2.2; bluetooth-jk02 6.6; bench 2026-12-21",
        "Sets the state of charge, 1–99 %, on firmware V19.36 and later (the vendor's release \
         notes). V19.30 answered \"not supported\" (seen on the bench), so on this firmware the \
         state of charge cannot be set from outside: it corrects itself at the next full charge.",
        "Задає рівень заряду, 1–99 %, на прошивках з V19.36 (за примітками виробника до випуску). \
         V19.30 відповіла «не підтримується» (перевірено на стенді), тож на цій прошивці задати \
         рівень заряду ззовні не можна: він виправляється на наступному повному заряді.")),
    ("soh_calibration", h(E, "register-map 5 (0x1632); bluetooth-jk02 6.6; bench 2026-12-21",
        "Sets the state of health, 50–100 %, on firmware V19.36 and later (the vendor's release \
         notes call it battery capacity calibration). V19.30 answered \"not supported\" (seen on \
         the bench).",
        "Задає стан батареї (SOH), 50–100 %, на прошивках з V19.36 (примітки виробника до випуску \
         називають це калібруванням ємності батареї). V19.30 відповіла «не підтримується» \
         (перевірено на стенді).")),
    ("cycle_capacity_calibration", h(G,
        "register-map 5 (0x1634, marked ?); app inventory 2.2 (0x70); bench 2026-12-21",
        "By the JK app's label (\"CycleCapacity Cal.\"), it writes the total charged capacity \
         counter, in mAh; the vendor's release notes for V19.36 mention \"cycle capacity \
         writing\". Which counter it sets is not confirmed, and the jkbms docs list the code \
         among the service functions not to use. V19.30 answered \"not supported\", and the \
         counters stayed as they were (seen on the bench).",
        "За підписом застосунку JK («CycleCapacity Cal.») — записує лічильник загальної \
         зарядженої ємності, у мА·год; примітки виробника до V19.36 згадують «запис циклової \
         ємності». Який саме лічильник вона задає, не підтверджено, а документація jkbms \
         відносить цей код до службових функцій, яких не варто вживати. V19.30 відповіла «не \
         підтримується», і лічильники лишилися як були (перевірено на стенді).")),
    ("heater_test", h(G,
        "app inventory 2.2 (0x6D); register-map 5; bluetooth-jk02 6.6; bench 2026-12-21",
        "The JK app's \"Heater Test\" button: by its name a test run of the heater. What it does \
         is not confirmed, and the jkbms docs list the code among the service functions not to \
         use. V19.30 answered \"not supported\" and the heater stayed off (seen on the bench).",
        "Кнопка «Heater Test» застосунку JK: за назвою — пробний запуск нагрівача. Що вона \
         робить, не підтверджено, а документація jkbms відносить цей код до службових функцій, \
         яких не варто вживати. V19.30 відповіла «не підтримується», і нагрівач лишився вимкненим \
         (перевірено на стенді).")),
    ("clock", h(V,
        "register-map 5 (0x1612); app inventory 2.2; bench 2026-12-21 (UTC+8); article timeCal",
        "Sets the BMS's clock. The value is unix time; JK Pulse sends it as seconds since \
         2020-01-01 00:00 China time (UTC+8), as the JK phone app does (a V19.30 unit read that \
         base on the bench); other software may have used another zone. With no value it \
         sends this PC's time at the moment of sending. The clock only stamps the event log, so a \
         drift does no harm. Seen over Modbus; over Bluetooth not tried.",
        "Виставляє годинник BMS. Значення — час Unix; JK Pulse надсилає його як секунди від \
         2020-01-01 00:00 за часом Китаю (UTC+8), як і застосунок JK на телефоні (таку основу \
         показав пристрій V19.30 на стенді); інші програми могли вживати інший пояс. Без \
         значення надсилається час цього ПК у мить надсилання. Годинник лише позначає часом \
         записи журналу, тож розбіжність не шкодить. Через Modbus перевірено; через Bluetooth не \
         випробовували.")),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::{COMMANDS, FIELDS};

    /// Every key of the two tables, fields first.
    fn keys() -> impl Iterator<Item = &'static str> {
        FIELDS.iter().map(|f| f.key).chain(COMMANDS.iter().map(|c| c.key))
    }

    #[test]
    fn lookup_takes_fields_commands_and_families() {
        let ovp = help("cell_ovp").expect("cell_ovp");
        assert!(ovp.text.0.starts_with("Cell over-voltage protection"), "{}", ovp.text.0);
        assert_eq!(help("restart").map(|h| h.sure), Some(Sure::Verified));
        // A numbered key reads its family's entry; the family's stem is no key of its own.
        assert_eq!(help("cell_07"), help("cell_32"));
        assert_eq!(help("wire_resistance_01"), help("wire_resistance_17"));
        assert_ne!(help("cell_07"), help("lead_resistance_07"));
        assert_eq!(help("temperature_3"), help("temperature_1"));
        for k in ["cell_", "cell_33", "cell_7x", "nope", "", "temperature_"] {
            assert_eq!(help(k), None, "{k:?}");
        }
        // Not a family: a stem followed by words.
        assert_eq!(entry_key("cell_mask"), "cell_mask");
        assert_eq!(entry_key("temperature_sensors"), "temperature_sensors");
        assert_eq!(entry_key("lead_resistance_alarms"), "lead_resistance_alarms");
    }

    /// Every field and every command has its help, in both languages, from a named source.
    #[test]
    fn every_key_has_help() {
        let missing: Vec<&str> = keys().filter(|k| help(k).is_none()).collect();
        assert_eq!(missing, Vec::<&str>::new(), "keys without help");
        for k in keys() {
            let h = help(k).unwrap();
            assert!(!h.text.0.trim().is_empty() && !h.text.1.trim().is_empty(), "{k}");
            assert!(!h.source.trim().is_empty(), "{k}");
        }
    }

    /// Every entry is a key of the tables or a family with members; none twice; no key is
    /// both a field and a command.
    #[test]
    fn table_keys_are_real_and_unique() {
        for (n, (k, _)) in TABLE.iter().enumerate() {
            let family = FAMILIES.contains(k) && keys().any(|x| entry_key(x) == *k);
            assert!(family || field(k).is_some() || command(k).is_some(), "{k}");
            assert!(TABLE[..n].iter().all(|x| x.0 != *k), "{k} twice");
        }
        for c in COMMANDS {
            assert!(field(c.key).is_none(), "{} is a field and a command", c.key);
        }
    }

    /// (English, Ukrainian), never swapped or copied; the help's own words: no link, no
    /// passcode, no placeholder left from a template.
    #[test]
    fn texts_are_the_windows_own() {
        let cyrillic = |s: &str| s.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c));
        for (k, h) in TABLE {
            assert!(!cyrillic(h.text.0), "{k}: Ukrainian in the English text");
            assert!(!h.text.0.contains(['«', '»']), "{k}: Ukrainian quotes in the English text");
            assert!(cyrillic(h.text.1), "{k}: the Ukrainian text is not Ukrainian");
            for s in [h.text.0, h.text.1, h.source] {
                let low = s.to_lowercase();
                for bad in ["http", "solar", "123456", "1111", "{", "}"] {
                    assert!(!low.contains(bad), "{k}: {bad:?} in {s:?}");
                }
            }
        }
    }

    /// A guessed meaning says so in the text, in both languages.
    #[test]
    fn guessed_says_not_confirmed() {
        for (k, h) in TABLE.iter().filter(|(_, h)| h.sure == Sure::Guessed) {
            assert!(h.text.0.contains("not confirmed"), "{k}: {}", h.text.0);
            assert!(h.text.1.contains("не підтвердж"), "{k}: {}", h.text.1);
        }
    }

    /// The line under the text: range and unit, guard, not verified, register and code, how
    /// sure; read-only fields, bits and commands their own way.
    #[test]
    fn facts_line() {
        let f = |k, uk| facts(k, uk).unwrap_or_else(|| panic!("{k}"));
        assert_eq!(
            f("cell_ovp", false),
            "1.2…4.4 V · write: Careful, not verified · register 0x100C, code 0x04 · \
             meaning: seen on a device"
        );
        assert_eq!(
            f("cell_ovp", true),
            "1.2…4.4 В · запис: обережний, не перевірено · регістр 0x100C, код 0x04 · \
             зміст: перевірено на пристрої"
        );
        assert!(f("pack_current", false).starts_with("unit A · read only · register 0x1298 ·"));
        assert!(f("pack_current", true).starts_with("одиниця А · лише читання · регістр 0x1298"));
        // A switch: no range; a bit of a word; a verified write.
        assert!(f("charging_float_mode", false)
            .starts_with("write: Normal · register 0x1114, bit 9, code 0x30"));
        assert!(f("charge_utp", true).starts_with("−45…20 °C · запис: звичайний, не перевірено"));
        assert!(f("wire_resistance_17", false).contains("register 0x10C8, code 0x23"));
        // The cell count's top is the board's; the address has no range (DIP switches).
        assert!(f("cell_count", false).starts_with("2…the board's maximum · write: Careful"));
        assert!(f("cell_count", true).starts_with("2…максимум плати · запис: обережний"));
        assert!(f("device_address", false).starts_with("write: Careful, not verified · register"));
        assert!(f("restart", false).starts_with("Service command, not verified · code 0x66"));
        assert!(f("emergency_duration", false).starts_with("1…30 min · write: Service, not"));
        // A calibration: its range as a field's.
        let ma = f("current_calibration", false);
        assert!(ma.starts_with("0…2000000 mA · Service command, not verified · code 0x67"), "{ma}");
        let ma = f("current_calibration", true);
        assert!(ma.starts_with("0…2000000 мА · службова команда, не перевірено · код"), "{ma}");
        assert_eq!(facts("nope", false), None);
        // A device that is only read: the unit and the meaning.
        let bare = |k, uk| facts_for(k, uk, false).unwrap();
        assert_eq!(bare("cell_ovp", false), "unit V · meaning: seen on a device");
        assert_eq!(bare("cell_ovp", true), "одиниця В · зміст: перевірено на пристрої");
        assert_eq!(bare("restart", false), "Service command · meaning: seen on a device");
        let text = |k, uk| read_text(k, uk).unwrap();
        assert!(help("cell_rfv").unwrap().text.0.contains(" Range 1.2–4.4 V; the LiFePO4"));
        assert!(text("cell_rfv", false).ends_with("Equal to RCV, Float changes nothing."));
        assert!(text("cell_rfv", true).ends_with("Float нічого не змінює."));
        // In the middle of a text: what stands after it stays.
        assert!(text("rebulk_soc", false).contains("when Float began. At 1 Float ends at 99 %"));
        let all = FIELDS.iter().map(|f| f.key).chain(COMMANDS.iter().map(|c| c.key));
        for k in all {
            for uk in [false, true] {
                let line = bare(k, uk);
                for word in ["0x", "…", "write", "запис", "read only", "лише читання",
                    "not verified", "не перевірено ·"] {
                    assert!(!line.contains(word), "{k}: {line}");
                }
            }
        }
    }

    /// The text on a device that is only read, for every field an older protocol sends: no limit
    /// of the JK02_32S board and nothing of writing, in whatever words, and something is left.
    #[test]
    fn a_read_only_text_has_no_range_and_no_write() {
        use crate::proto::Protocol;
        // A limit reads "2–600 s"; the only ones left are of a named model.
        let limit = |s: &str| {
            let c: Vec<char> = s.chars().collect();
            c.windows(3).any(|w| w[0].is_ascii_digit() && "–…".contains(w[1])
                && (w[2].is_ascii_digit() || w[2] == '−'))
        };
        let all = crate::frame::Frame::from([0xFF; 300]);
        let old = |f: &&Field| {
            Protocol::Jk02_24s.reports(f, &all) || Protocol::Jk04.reports(f, &all)
        };
        let mut n = 0;
        for f in FIELDS.iter().filter(old) {
            for uk in [false, true] {
                let t = read_text(f.key, uk).unwrap();
                let low = format!(" {}", t.to_lowercase());
                assert!(!t.is_empty(), "{}", f.key);
                for w in [" range ", "accepts 1", "write", "written", "0x", "діапазон ", "запис",
                    "запиш"] {
                    assert!(!low.contains(w), "{}: {w:?} in {t}", f.key);
                }
                let named = t.contains("JK-PB2A16S20P");
                assert!(f.write.is_none() || named || !limit(&t), "{}: {t}", f.key);
                n += 1;
            }
        }
        assert!(n > 100, "{n}");
        assert_eq!(read_text("restart", false).unwrap(), help("restart").unwrap().text.0);
        assert_eq!(read_text("nope", false), None);
    }

    /// `jkpulse keys KEY` prints these texts too: none speaks as the window alone, and what is
    /// done or allowed there names the command line's way beside it.
    #[test]
    fn texts_fit_the_window_and_the_command_line() {
        for key in keys() {
            let (en, uk) = help(key).unwrap().text;
            let (en, uk) = (en.to_lowercase(), uk.to_lowercase());
            for bad in ["this window", "the window sends", "це вікно", "вікно надсилає"] {
                assert!(!en.contains(bad) && !uk.contains(bad), "{key}: {bad}");
            }
        }
        for (key, way) in [
            ("emergency_duration", "emergency_off"),
            ("emergency_time_left", "emergency_off"),
            ("rtc", "clock"),
            ("bt_passcode", "info --show-passcodes"),
            ("setup_passcode", "info --show-passcodes"),
        ] {
            let (en, uk) = help(key).unwrap().text;
            let (in_en, in_uk) = (format!("\"{way}\""), format!("«{way}»"));
            assert!(en.contains(&in_en) && uk.contains(&in_uk), "{key}");
        }
        let Some(Guard::Service { why }) =
            field("emergency_duration").and_then(|f| f.write.as_ref()).map(|w| w.guard)
        else { panic!() };
        assert!(why.0.contains("\"emergency_off\"") && why.1.contains("«emergency_off»"));
    }

    /// A passcode's help never shows a value: the line is made of the tables alone.
    #[test]
    fn passcode_help_shows_no_value() {
        let info: [u8; 300] = *include_bytes!("../tests/vectors/v19.30-info.bin");
        for f in FIELDS.iter().filter(|f| f.secret) {
            let crate::fields::Value::Text(v) = f.read(&info) else { panic!("{}", f.key) };
            for uk in [false, true] {
                let line = facts(f.key, uk).unwrap();
                assert!(!line.contains(v.as_str()), "{}: {line}", f.key);
                if let Some(h) = help(f.key) {
                    assert!(!h.text.0.contains(v.as_str()) && !h.text.1.contains(v.as_str()));
                }
            }
        }
    }

    /// A few texts carry the facts that matter most.
    #[test]
    fn texts_carry_the_facts() {
        let en = |k: &str| help(k).unwrap().text.0;
        let uk = |k: &str| help(k).unwrap().text.1;
        // The cell count: its alarm and the firmware's limit, not the app's.
        assert!(en("cell_count").contains("cell-count alarm"));
        assert!(en("cell_count").contains("16 on a 16S board"));
        assert!(uk("cell_count").contains("тривогу кількості комірок"));
        // The emergency duration: a write starts the emergency start.
        assert!(en("emergency_duration").contains("starts the emergency start at once"));
        assert!(uk("emergency_duration").contains("одразу запускає аварійний пуск"));
        // A protocol: what the number sets, and the device on the port.
        assert!(en("uart1_protocol").contains("115200 baud"));
        assert!(en("uart1_protocol").contains("can stop hearing the BMS"));
        assert!(en("uart1_protocol").contains("only after the next restart (not confirmed)"));
        assert!(uk("uart1_protocol").contains("може перестати чути BMS"));
        // The emergency start's bypass of a protection is not seen: hedged.
        assert!(en("emergency_duration").contains("(from the firmware; not tried on a device)"));
    }

    /// The reference has every key once (a numbered family at its first and last key), every
    /// link of its contents leads to a section and every section is in the contents, and it
    /// links nothing but the protocol docs.
    #[test]
    fn reference_is_complete_and_linked() {
        for uk in [false, true] {
            let md = reference_markdown(uk);
            // The sections, after the header (whose example names `cell_01` too).
            let sections = &md[md.find("## <a id=").unwrap()..];
            for k in keys() {
                let members = field(k).map_or(1, |f| family(f).len());
                let at_end = |f: &Field| family(f).first().is_some_and(|m| m.key == k)
                    || family(f).last().is_some_and(|m| m.key == k);
                let listed = members == 1 || field(k).is_some_and(at_end);
                let n = sections.matches(&format!("`{k}`")).count();
                assert_eq!(n, usize::from(listed), "{k} (Ukrainian: {uk})");
            }
            for link in md.split("](#").skip(1) {
                let id = link.split(')').next().unwrap();
                assert!(md.contains(&format!("<a id=\"{id}\"></a>")), "no section {id}");
            }
            // And every section is in the contents: a new group without its line fails here.
            for anchor in sections.split("<a id=\"").skip(1) {
                let id = anchor.split('"').next().unwrap();
                assert!(md.contains(&format!("](#{id})")), "section {id} is not in the contents");
            }
            assert!(!md.to_lowercase().contains("solar"));
            let ours = md.matches("https://github.com/thebitrock/jkbms").count();
            let links = md.matches("http").count();
            assert_eq!((links, ours), (1, 1), "the only link out is the protocol docs");
            assert!(md.contains("V19.30") && md.contains("JKPULSE_WRITE_DOCS=1"));
        }
    }

    /// The committed references (`docs/fields.md`, `docs/fields.uk.md`) are what
    /// `reference_markdown` renders now: a help text, a label or a table row changed without
    /// regenerating them fails here. `JKPULSE_WRITE_DOCS=1` writes them instead.
    #[test]
    fn docs_are_current() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/docs");
        let write = std::env::var("JKPULSE_WRITE_DOCS").is_ok_and(|v| v == "1");
        for (name, uk) in [("fields.md", false), ("fields.uk.md", true)] {
            let (path, want) = (format!("{dir}/{name}"), reference_markdown(uk));
            if write {
                std::fs::write(&path, &want).unwrap();
                continue;
            }
            // A checkout may have turned the line ends into CRLF (Windows, autocrlf).
            let have = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            let have = have.replace("\r\n", "\n");
            let at = have.lines().zip(want.lines()).position(|(a, b)| a != b);
            let at = at.map_or("the end".into(), |n| format!("line {}", n + 1));
            assert!(
                have == want,
                "docs/{name} is not what src/help.rs renders (first difference at {at}); \
                 run JKPULSE_WRITE_DOCS=1 cargo test docs_are_current"
            );
        }
    }
}
