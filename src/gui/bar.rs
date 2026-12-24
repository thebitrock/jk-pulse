//! The top bar: the brand and the page tabs, the current device's name and signal, the
//! language switch, the marks of the batteries with a fault; on Linux also the title bar
//! (`frame`).

use super::*;

impl App {
    /// The tabs, the current device and the language; on Linux also the title bar (`frame`):
    /// the bar's own sense is below its widgets, so they keep their clicks. The room it keeps for
    /// the window buttons (`frame::buttons`), which are drawn last.
    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui, p: Pal, maximized: bool) -> Rect {
        let l = self.lang;
        let names = devices::names(l, &self.hub);
        let wait = switch_wait(&self.edit, l);
        // The other batteries with a fault. On a line of their own: the tabs keep their row.
        let other = |(i, d)| Some((i, Faults::of(l, d).filter(|_| self.cur != Some(i))?));
        let others: Vec<_> = self.hub.devices.iter().enumerate().filter_map(other).collect();
        let margin = Margin { left: 24, right: 24, top: 12, bottom: 12 };
        // Not `click_and_drag()`: the empty bar would be a stop of the keyboard's focus.
        let sense = if frame::OWN { Sense::CLICK | Sense::DRAG } else { Sense::hover() };
        let mut buttons = Rect::NOTHING;
        let row = |ui: &mut egui::Ui| {
            // The row's height first, so the right side centres on the tabs.
            ui.set_min_height(34.0);
            // Right to left first, so a narrow window wraps the tabs instead of overlapping.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if frame::OWN {
                    buttons = ui.allocate_exact_size(frame::BUTTONS, Sense::hover()).0;
                    ui.add_space(14.0);
                }
                let lang = TabSize { text: 13.0, pad: theme::TAB_PAD };
                for (x, name) in [(Lang::En, "Eng"), (Lang::Uk, "Укр")] {
                    if bar_tab(ui, p, name, self.lang == x, lang, 22.0) {
                        self.lang = x;
                    }
                }
                let (fit, open) = match self.cur.and_then(|i| Some((i, self.hub.devices.get(i)?)))
                {
                    Some((i, d)) => {
                        ui.add_space(10.0);
                        link(ui, p, l, (i, d, &names[i]))
                    }
                    None => (tab_fit(ui, l, ui.available_width() - CHIP_GAP), None),
                };
                ui.add_space(CHIP_GAP);
                let left = Layout::left_to_right(Align::Center).with_main_wrap(true);
                ui.with_layout(left, |ui| {
                    if let Some(pg) = tab_row(ui, p, l, self.page, fit) {
                        self.page = pg;
                    }
                });
                open
            })
            .inner
        };
        let bar = ui.scope_builder(UiBuilder::new().sense(sense), |ui| {
            let all = |ui: &mut egui::Ui| {
                let mut open = ui.horizontal(row).inner;
                if !others.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, f) in &others {
                            let text = f.or_old(l, format!("⚠ {}", names[*i]));
                            if mark(ui, p, l, (*i, &names[*i], f), &text, wait) {
                                open = Some(*i);
                            }
                        }
                    });
                }
                open
            };
            Frame::new().inner_margin(margin).show(ui, all).inner
        });
        if frame::OWN {
            frame::title_bar(&bar.response, maximized);
        }
        // As Show on the Devices page: refused while a write waits.
        if let Some(i) = bar.inner
            && self.switch(i)
        {
            self.page = Page::Status;
        }
        buttons
    }
}

/// The faults of a battery as its marks tell them: in the bar and in its row on Devices.
pub(super) struct Faults {
    names: Vec<String>,
    /// How old the readings are and why, when they are not live.
    old: Option<String>,
}

impl Faults {
    /// `None`: no fault (`model::faults`), no mark.
    pub(super) fn of(l: Lang, d: &Device) -> Option<Faults> {
        let all = model::faults(d);
        let names: Vec<_> = all.iter().map(|a| l.t(&a.en, &a.uk).to_string()).collect();
        let old = old_data(l, Page::Status, d).map(|old| data_from(l, old));
        (!names.is_empty()).then_some(Faults { names, old })
    }

    /// "⚠ 3".
    pub(super) fn count(&self) -> String {
        format!("⚠ {}", self.names.len())
    }

    pub(super) fn is_old(&self) -> bool {
        self.old.is_some()
    }

    /// `mark`, "⚠ 3" or "⚠ JK-TEST"; old readings are told as old, not by the colour alone.
    pub(super) fn or_old(&self, l: Lang, mark: String) -> String {
        if self.is_old() { format!("{mark} · {}", old_words(l)) } else { mark }
    }

    /// The text's colour and the one behind it.
    pub(super) fn colours(&self, p: Pal) -> (egui::Color32, egui::Color32) {
        if self.is_old() { (p.muted, p.grey_bg) } else { (p.warn, p.warn_bg) }
    }

    /// The faults by name, a line each, then the readings' age.
    pub(super) fn hover(&self) -> String {
        self.names.iter().chain(&self.old).map(String::as_str).collect::<Vec<_>>().join("\n")
    }
}

fn old_words(l: Lang) -> &'static str {
    l.t("old data", "старі дані")
}

/// The mark of battery `i`, a small button; true when clicked (its Status page opens). `off`: why
/// a click does nothing now. A live region, named by the battery and its faults without the age: a
/// screen reader reads it out when a fault comes, not from old readings. Its id is the battery's,
/// wherever in the bar it stands: nothing is read again when another battery is shown.
fn mark(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    (i, name, f): (usize, &str, &Faults),
    text: &str,
    off: Option<&str>,
) -> bool {
    let (fg, bg) = f.colours(p);
    // One line of the bar at most, "…" at the end of a longer one.
    let (font, room) = (egui::FontId::new(13.0, bold()), ui.max_rect().width() - 18.0);
    let text = egui::WidgetText::from(text);
    let text = text.into_galley(ui, Some(egui::TextWrapMode::Truncate), room, font);
    let (_, rect) = ui.allocate_space(text.size() + vec2(18.0, 6.0));
    let sense = if off.is_none() { frame::tab_sense() } else { Sense::hover() };
    let r = ui.interact(rect, egui::Id::unique(("alarms", i)), sense);
    let mut said = format!("{}, {name}: {}", l.t("Alarms", "Тривоги"), f.names.join(", "));
    if f.is_old() {
        said += &format!(", {}", old_words(l));
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, off.is_none(), &said));
    use egui::accesskit::Live;
    let live = if f.is_old() { Live::Off } else { Live::Assertive };
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(live));
    let edge = theme::edge(&r, p.accent, fg, Stroke::NONE);
    ui.painter().rect(rect, theme::R_SMALL, bg, edge, egui::StrokeKind::Inside);
    let mut hover = f.hover();
    if text.elided {
        hover = format!("{name}\n{hover}");
    }
    ui.painter().galley(rect.min + vec2(9.0, 3.0), text, fg);
    if let Some(why) = off {
        hover += &format!("\n{why}");
    }
    r.on_hover_text(hover).clicked()
}

/// The top bar's tab row: the brand, then the pages. Its sizes and gaps are shared by the drawing
/// (`top_bar`) and the measure (`tabs_need`).
const BRAND_SIZE: f32 = 17.0;
/// The page tabs' sizes, the largest first (`tab_fit`): when the row is short of room (a wider
/// font, as DejaVu or Noto on Ubuntu; a narrow window) the padding steps down to 4 (at 3 the
/// selected tab's bold text all but touches its border), then the text by half a point to 12.5
/// (2 pt below 14.5) before the row wraps.
const FITS: [TabSize; 8] = [
    TabSize { text: 14.5, pad: 7.0 },
    TabSize { text: 14.5, pad: 6.0 },
    TabSize { text: 14.5, pad: 5.0 },
    TabSize { text: 14.5, pad: 4.0 },
    TabSize { text: 14.0, pad: 4.0 },
    TabSize { text: 13.5, pad: 4.0 },
    TabSize { text: 13.0, pad: 4.0 },
    TabSize { text: 12.5, pad: 4.0 },
];
/// The row's item spacing, and the gap after the brand: 4 (it was 6). Every tab is as wide as
/// its bold text now (`theme::tab_width`): the 2 pt less a gap pays for that, so the row is as
/// wide as it was and the Ukrainian one keeps its one row at 1152 pt
/// (`tabs_keep_one_row_at_1152`).
const TAB_GAP: f32 = 4.0;
const BRAND_GAP: f32 = 14.0;
/// Between the device chip and the tab row.
const CHIP_GAP: f32 = 12.0;
/// The link's dot.
const DOT: f32 = 10.0;
/// The device name's least width: below it the tabs wrap (as in a narrow window).
const NAME_MIN: f32 = 68.0;

/// A tab of the bar: the page tabs and the language switch.
fn bar_tab(ui: &mut egui::Ui, p: Pal, text: &str, selected: bool, s: TabSize, h: f32) -> bool {
    theme::tab_sensed(ui, p, text, selected, s, h, frame::tab_sense()).clicked()
}

/// The brand and the pages, left to right, wrapping when the room is short (`tabs_need` is its
/// width on one line): the page clicked. Tight spacing and a slot of the brand's own width: the
/// Ukrainian tabs (the widest) fit one row at 1152 pt, this screen's clamp of the 1280 pt window
/// (the shots' width); a fixed slot for "JK Pulse" and the old spacing did not. The tabs are
/// `fit` in size (`tab_fit`).
fn tab_row(ui: &mut egui::Ui, p: Pal, l: Lang, page: Page, fit: TabSize) -> Option<Page> {
    ui.spacing_mut().item_spacing.x = TAB_GAP;
    let name = RichText::new("JK Pulse").size(BRAND_SIZE).family(bold()).color(p.text);
    // The title is the bar's: a drag on it moves the window, not selects it.
    let title = egui::Label::new(name).selectable(!frame::OWN);
    ui.add_sized(vec2(brand_width(ui), 34.0), title);
    ui.add_space(BRAND_GAP);
    let mut clicked = None;
    for pg in Page::ALL {
        if bar_tab(ui, p, pg.title(l), page == pg, fit, 34.0) {
            clicked = Some(pg);
        }
    }
    clicked
}

/// The brand's slot: its text's width, whole points.
fn brand_width(ui: &egui::Ui) -> f32 {
    theme::text_width(ui, "JK Pulse", BRAND_SIZE, bold()).ceil()
}

/// The tab row's width on one line, as `tab_row` draws it with tabs `fit` in size, with a point
/// over for rounding. A tab is as wide whichever page is selected (`theme::tab_width`).
fn tabs_need(ui: &egui::Ui, l: Lang, fit: TabSize) -> f32 {
    let tab = |pg: Page| theme::tab_width(ui, pg.title(l), fit);
    let tabs: f32 = Page::ALL.into_iter().map(tab).sum();
    let gaps = TAB_GAP * Page::ALL.len() as f32; // after the brand and between the pages
    brand_width(ui) + BRAND_GAP + tabs + gaps + 1.0
}

/// The largest of `FITS` whose tab row fits in `room`; the smallest when none does (the row
/// wraps then).
fn tab_fit(ui: &egui::Ui, l: Lang, room: f32) -> TabSize {
    let fits = FITS.into_iter().find(|&f| tabs_need(ui, l, f) <= room);
    fits.unwrap_or(FITS[FITS.len() - 1])
}

/// The device name's width: all the bar has free, but `NAME_MIN` at least.
fn name_cap(free: f32) -> f32 {
    free.max(NAME_MIN)
}

/// The device's name, at most `cap` wide; a longer one ends in "…" and the hover shows it whole.
fn name_chip(ui: &mut egui::Ui, p: Pal, name: &str, cap: f32) -> egui::Response {
    let text = RichText::new(name).size(14.0).family(bold()).color(p.text);
    ui.scope(|ui| {
        ui.set_max_width(cap);
        ui.add(egui::Label::new(text).truncate())
    })
    .inner
}

/// A signal strength as the pages write it: "−85 dBm".
pub(super) fn rssi(l: Lang, r: i16) -> String {
    format!("{r} {}", l.t("dBm", "дБм")).replace('-', "\u{2212}")
}

/// The state of `d`'s link in words, and its colour. After a failed connect no link is lost: a
/// battery of an earlier run may never have had one.
pub(super) fn link_words(p: Pal, l: Lang, d: &Device) -> (egui::Color32, &'static str) {
    match d.state {
        LinkState::Ready => (p.green, l.t("Connected", "Підключено")),
        LinkState::Connecting | LinkState::Handshake => {
            (p.warn, l.t("Connecting…", "Підключаюся…"))
        }
        LinkState::Lost { .. } if d.connect_error.is_some() => {
            (p.muted, l.t("Not connected, trying again", "Не підключено, пробую знову"))
        }
        LinkState::Lost { .. } => {
            (p.muted, l.t("Link lost, reconnecting", "Зв'язок втрачено, підключаюся знову"))
        }
        LinkState::Off => (p.muted, l.t("Disconnected", "Відключено")),
    }
}

/// A device's RSSI at the search, in the muted grey: it is not updated while connected (M7),
/// and the hover says so.
pub(super) fn signal(ui: &mut egui::Ui, p: Pal, l: Lang, r: i16) {
    let t = RichText::new(rssi(l, r)).size(13.0).color(p.muted);
    let at = l.t(
        "Signal at the search (not updated while connected)",
        "Сигнал під час пошуку (поки підключено, не оновлюється)",
    );
    ui.add(egui::Label::new(t).selectable(false)).on_hover_text(at);
}

/// The current device in the top bar, added right to left: RSSI (the search's), its mark when it
/// has a fault, `name` (with a tail when another device has its name: `devices::names`), the
/// link's dot (its state in words on hover); the tab row's size, and the device when its mark was
/// clicked. The tabs are sized to fit beside the dot, the gap and the name's least (`tab_fit`);
/// the name gets what is left of the row then, so the tabs keep their one row whatever the name.
fn link(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    (i, d, name): (usize, &Device, &str),
) -> (TabSize, Option<usize>) {
    if let Some(r) = d.found.rssi {
        signal(ui, p, l, r);
    }
    let clicked = match Faults::of(l, d) {
        // Short: that the readings are old is told by the page's notice, the row and the hover.
        Some(f) => mark(ui, p, l, (i, name, &f), &f.count(), None),
        None => {
            // The tabs keep their ids, so the one with the keyboard's focus keeps it.
            ui.skip_ahead_auto_ids(1);
            false
        }
    };
    let spacing = ui.spacing().item_spacing.x;
    let room = ui.available_width() - (spacing + DOT + spacing + CHIP_GAP);
    let fit = tab_fit(ui, l, room - NAME_MIN);
    name_chip(ui, p, name, name_cap(room - tabs_need(ui, l, fit)));
    let (dot, words) = link_words(p, l, d);
    let (r, resp) = ui.allocate_exact_size(vec2(DOT, DOT), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, dot);
    resp.on_hover_text(words);
    (fit, clicked.then_some(i))
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::gui::testing::*;

    /// The mark of an alarm shows the mouse and the keyboard's focus.
    #[test]
    fn a_mark_shows_mouse_and_focus() {
        let f = Faults { names: vec!["Cell over-voltage".into()], old: None };
        let n = each_shows_mouse_and_focus("a mark", |ui, p| {
            mark(ui, p, Lang::En, (0, "JK-TEST", &f), "⚠ 1", None);
        });
        assert_eq!(n, 1);
    }

    /// The top bar is the title bar on Linux (`frame::OWN`), nowhere else: a drag on its empty
    /// area or its title moves the window, a double-click there maximizes it, a press in an
    /// edge band resizes it (its cursor shown); a drag from a tab or the device chip does not
    /// move it, and a click along the bar still reaches every tab, both languages and the
    /// window buttons. Nothing of the page is under a band: a drag on the scroll bar's outer
    /// edge scrolls; a drag from a Settings group tab moves nothing.
    #[test]
    fn top_bar_is_the_title_bar() {
        use egui::{CursorIcon, Event, PointerButton, ResizeDirection, ViewportCommand as Cmd};
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 860.0));
        let mut app = App::with(Lang::En, Page::Overview, demo_hub(), Some(0));
        let mut time = 0.0;
        // Frames of events, the first a second after the last gesture (no double-click across
        // gestures), the rest 50 ms apart: the window's commands, the last cursor and the
        // page's first text drawn (below the bar).
        let mut play = |app: &mut App, frames: Vec<Vec<Event>>| {
            let (mut cmds, mut cursor, mut first) = (Vec::new(), CursorIcon::Default, None);
            for (k, events) in frames.into_iter().enumerate() {
                time += if k == 0 { 1.0 } else { 0.05 };
                let (screen_rect, time) = (Some(screen), Some(time));
                let input = egui::RawInput { screen_rect, time, events, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear(); // no painter takes them
                if let Some(v) = out.viewport_output.remove(&egui::ViewportId::ROOT) {
                    cmds.extend(v.commands);
                }
                cursor = out.platform_output.cursor_icon;
                let page = out.shapes.iter().filter(|s| s.clip_rect.min.y > 40.0);
                first = page.into_iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                });
            }
            (cmds, cursor, first)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let at = |pos| vec![Event::PointerMoved(pos)];
        let click = |pos| vec![at(pos), vec![button(pos, true)], vec![button(pos, false)]];
        let drag = |from: egui::Pos2, to| {
            let mid = from + (to - from) / 2.0;
            vec![at(from), vec![button(from, true)], at(mid), at(to), vec![button(to, false)]]
        };
        let own = frame::OWN;
        play(&mut app, vec![vec![]]); // the bar's rect, from the frame before
        // The bar's left margin: empty, clear of the band. Its row's middle is 12 + 34 / 2.
        let empty = pos2(12.0, 29.0);
        let (cmds, ..) = play(&mut app, drag(empty, pos2(80.0, 60.0)));
        assert_eq!(cmds.contains(&Cmd::StartDrag), own, "a drag on the empty area");
        let title = pos2(50.0, 29.0);
        let (cmds, ..) = play(&mut app, drag(title, pos2(80.0, 60.0)));
        assert_eq!(cmds.contains(&Cmd::StartDrag), own, "a drag on the title");
        // The device chip's labels keep their text selection (the text cursor shows on them).
        let mut text = |pos| play(&mut app, vec![at(pos)]).1 == CursorIcon::Text;
        let chip = (700..1100).step_by(4).map(|x| pos2(x as f32, 29.0)).find(|&p| text(p));
        let chip = chip.expect("the device chip");
        let (cmds, ..) = play(&mut app, drag(chip, pos2(chip.x, 80.0)));
        assert!(!cmds.contains(&Cmd::StartDrag), "a drag from the device chip");
        let mut twice = click(empty);
        twice.extend(click(empty).into_iter().skip(1));
        let (cmds, ..) = play(&mut app, twice);
        assert_eq!(cmds.contains(&Cmd::Maximized(true)), own, "a double-click");
        for (pos, d, icon) in [
            (pos2(2.0, 400.0), ResizeDirection::West, CursorIcon::ResizeWest),
            (pos2(1279.0, 859.0), ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
            (pos2(640.0, 1.0), ResizeDirection::North, CursorIcon::ResizeNorth),
        ] {
            let (_, cursor, _) = play(&mut app, vec![at(pos)]);
            assert_eq!(cursor == icon, own, "{d:?}'s cursor");
            let (cmds, ..) = play(&mut app, click(pos));
            assert_eq!(cmds.contains(&Cmd::BeginResize(d)), own, "{d:?}");
            assert!(!cmds.contains(&Cmd::StartDrag), "{d:?}: no move");
        }
        // The first tab, Devices: a click selects it, a drag from it moves nothing.
        let devices = pos2(130.0, 29.0);
        play(&mut app, click(devices));
        assert_eq!(app.page, Page::Devices);
        let (cmds, ..) = play(&mut app, drag(devices, pos2(200.0, 80.0)));
        assert!(!cmds.contains(&Cmd::StartDrag), "a drag from a tab");
        // The Status page is longer than the window: a drag down its scroll bar's outer edge,
        // next to the right band, scrolls it and resizes nothing.
        app.page = Page::Status;
        let (.., top) = play(&mut app, vec![vec![], vec![]]);
        let edge = 1280.0 - frame::inset(false) - 1.0;
        let (cmds, _, now) = play(&mut app, drag(pos2(edge, 200.0), pos2(edge, 700.0)));
        assert!(cmds.is_empty(), "the scroll bar: {cmds:?}");
        assert!(top.is_some() && now != top, "scrolled: {top:?}, now {now:?}");
        // A Settings group tab (the page's first row, 80 + 30 / 2 down): a click selects its
        // group, a drag from it moves nothing.
        app.page = Page::Settings;
        play(&mut app, vec![vec![], vec![]]);
        let first = app.group;
        let row = (60..700).step_by(8).map(|x| pos2(x as f32, 95.0));
        let mut picks = |pos| {
            play(&mut app, click(pos));
            app.group != first
        };
        let other = row.into_iter().find(|&pos| picks(pos)).expect("a group tab at y = 95");
        let (cmds, ..) = play(&mut app, drag(other, pos2(other.x + 60.0, 300.0)));
        assert!(!cmds.contains(&Cmd::StartDrag), "a drag from a Settings group tab");
        // A click every 6 px along the row reaches every tab, both languages and the window
        // buttons.
        let (mut pages, mut langs, mut cmds) = (Vec::new(), Vec::new(), Vec::new());
        for x in (0..1280).step_by(6) {
            cmds.extend(play(&mut app, click(pos2(x as f32, 29.0))).0);
            pages.push(app.page);
            langs.push(app.lang);
        }
        for pg in Page::ALL {
            assert!(pages.contains(&pg), "{pg:?} not reached");
        }
        assert!(langs.contains(&Lang::Uk) && langs.contains(&Lang::En), "{langs:?}");
        for c in [Cmd::Minimized(true), Cmd::Maximized(true), Cmd::Close] {
            assert_eq!(cmds.contains(&c), own, "{c:?}");
        }
    }

    /// One frame of `app` in a window `w` wide: the texts drawn in the top bar, with their
    /// positions.
    fn bar_texts(ctx: &egui::Context, app: &mut App, w: f32) -> Vec<(String, egui::Pos2)> {
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 860.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
        out.textures_delta.clear(); // no painter takes them
        let bar = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.pos.y < 58.0 => Some((t.galley.text().to_string(), t.pos)),
            _ => None,
        });
        bar.collect()
    }

    /// M12: two devices of one advertised name get a tail in the bar (their own names are alike
    /// in the vectors: the id's end); M7: the bar's RSSI is the search's, said on hover.
    #[test]
    fn bar_tells_twins_apart_and_says_the_rssi_is_the_searchs() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut hub = demo_hub2();
        hub.devices[1].found.name = demo_found().name;
        let mut app = App::with(Lang::En, Page::Overview, hub, Some(1));
        let texts = bar_texts(&ctx, &mut app, 1280.0);
        let chip = format!("{} · emo2", demo_found().name);
        assert!(texts.iter().any(|t| t.0 == chip), "{texts:?}");
        // Hovered a while, the RSSI says it is the search's.
        let at = texts.iter().find(|t| t.0 == "\u{2212}72 dBm").expect("the RSSI").1;
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 860.0)));
        let mut all = String::new();
        for k in 0..4 {
            // Moved there once, then still: a tooltip waits for a still pointer.
            // The bar is laid out right to left: a text's position is its right end.
            let moved = egui::Event::PointerMoved(at + vec2(-20.0, 6.0));
            let events = if k == 0 { vec![moved] } else { vec![] };
            let time = Some(100.0 + k as f64);
            let input = egui::RawInput { screen_rect: screen, events, time, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear(); // no painter takes them
            for s in &out.shapes {
                if let egui::Shape::Text(t) = &s.shape {
                    all += &format!("{}\n", t.galley.text());
                }
            }
        }
        assert!(all.contains("at the search"), "{all}");
    }

    /// Two batteries, the second with these faults.
    fn second_with(bits: u32) -> App {
        let mut app = App::with(Lang::En, Page::Overview, demo_hub2(), Some(0));
        alarm(&mut app, 1, "alarms", bits);
        app
    }

    /// The middle of the text `want` in the bar.
    fn find(ctx: &egui::Context, app: &mut App, want: &str) -> egui::Pos2 {
        let all = drawn_at(ctx, app, WHOLE, vec![]);
        let found = all.iter().find(|(t, _)| t == want);
        found.unwrap_or_else(|| panic!("no {want:?}: {all:?}")).1.center()
    }

    /// A click on a battery's mark opens its Status page, as Show does it: the open edit is
    /// cancelled, and nothing changes while a write waits for its answer (the page of the battery
    /// shown opens all the same).
    #[test]
    fn a_mark_opens_the_status_page_of_its_battery() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut app = second_with(1 << 5);
        app.edit = Some(demo_edit("balance_trigger_delta", "0.011"));
        let at = find(&ctx, &mut app, "⚠ JK-TEST-2");
        click_at(&ctx, &mut app, at);
        assert_eq!((app.cur, app.page), (Some(1), Page::Status));
        assert!(app.edit.is_none(), "cancelled");
        let mut app = second_with(1 << 5);
        alarm(&mut app, 0, "alarms", 1 << 6);
        let mut e = demo_edit("balance_trigger_delta", "0.011");
        e.sent(0x06, None);
        app.edit = Some(e);
        let at = find(&ctx, &mut app, "⚠ JK-TEST-2");
        click_at(&ctx, &mut app, at);
        assert_eq!((app.cur, app.page), (Some(0), Page::Overview), "refused");
        let at = find(&ctx, &mut app, "⚠ 1");
        click_at(&ctx, &mut app, at);
        assert_eq!((app.cur, app.page), (Some(0), Page::Status), "the battery shown");
        assert!(app.edit.is_some(), "its answer is still waited for");
    }

    /// Each mark is a live region, one node a battery, named by the battery and its faults: read
    /// out when a fault comes, not when the battery is shown or another page is opened. Readings
    /// that are not live are told as old, and nothing of them is read out.
    #[test]
    fn a_mark_is_a_live_region() {
        use egui::accesskit::{Live, Role};
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let mut with = |app: &mut App, live| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear(); // no painter takes them
            let nodes = out.platform_output.accesskit_update.expect("a tree").nodes.into_iter();
            let marks = nodes.filter(|(_, n)| n.live() == Some(live) && n.label().is_some());
            let told = |n: &egui::accesskit::Node| n.label().unwrap_or_default().to_string();
            marks.map(|(id, n)| (id, n.role(), told(&n))).collect::<Vec<_>>()
        };
        let mut live = |app: &mut App| with(app, Live::Assertive);
        assert_eq!(live(&mut second_with(1 << 4)), [], "no fault");
        let mut app = second_with(1 << 5);
        let one = live(&mut app);
        let name = "Alarms, JK-TEST-2: Battery over-voltage";
        assert_eq!(one.iter().map(|m| (m.1, m.2.as_str())).collect::<Vec<_>>(),
            [(Role::Button, name)]);
        (app.cur, app.page) = (Some(1), Page::Settings);
        assert_eq!(live(&mut app), one, "shown, on another page: nothing new to read out");
        alarm(&mut app, 1, "alarms", 1 << 5 | 1 << 6);
        let two = live(&mut app);
        assert_eq!((two.len(), two[0].0), (1, one[0].0), "the same node");
        assert_eq!(two[0].2, format!("{name}, Charge over-current"));
        app.cur = Some(0);
        app.hub.devices[1].telemetry_at = Some(Came::ago(Duration::from_secs(60)));
        assert_eq!(live(&mut app), [], "old: nothing is read out");
        let old = with(&mut app, Live::Off);
        assert_eq!((old.len(), old[0].0), (1, two[0].0), "the same node");
        assert_eq!(old[0].2, format!("{}, old data", two[0].2));
    }

    /// A long name, or one of several lines, is cut to one line of the bar, with "…"; the hover
    /// has the whole of it.
    #[test]
    fn a_long_name_is_cut_in_its_mark() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        ctx.all_styles_mut(|s| {
            s.interaction.tooltip_delay = 0.0;
            s.interaction.show_tooltips_only_when_still = false;
        });
        for name in ["JK-TEST-LONGNAME".repeat(12), "JK\nTEST".into()] {
            let mut app = second_with(1 << 5);
            app.hub.devices[1].found.name = name.clone();
            let all = drawn_at(&ctx, &mut app, 860.0, vec![]);
            let (_, rect) = all.iter().find(|(t, _)| t.starts_with("⚠ JK")).expect("the mark");
            assert!(rect.right() < 1280.0 - 24.0 && rect.height() < 20.0, "{name:?}: {rect:?}");
            let over = vec![egui::Event::PointerMoved(rect.center())];
            drawn_at(&ctx, &mut app, 860.0, over);
            let all = (0..3).flat_map(|_| drawn_at(&ctx, &mut app, 860.0, vec![]));
            let whole = format!("{name}\nBattery over-voltage");
            assert!(all.into_iter().any(|(t, _)| t == whole), "{name:?}: on hover");
        }
    }

    /// What has the focus keeps it when marks come and go, and grow old: a tab of the bar, a field
    /// typed into, a button of the battery's row.
    #[test]
    fn a_mark_takes_no_focus() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let places =
            [(Page::Overview, "Charts"), (Page::Settings, "0.011"), (Page::Devices, "Disconnect")];
        for (page, text) in places {
            let mut app = App::with(Lang::En, page, demo_hub2(), Some(0));
            app.edit = Some(demo_edit("balance_trigger_delta", "0.011"));
            app.group = app.edit.as_ref().and_then(group_of).expect("its group");
            let draw = |app: &mut App, events| drawn_at(&ctx, app, 860.0, events);
            draw(&mut app, vec![]); // the first frame lays the field out
            let all = draw(&mut app, vec![]);
            let at = all.iter().find(|(t, _)| t == text).expect(text).1.center();
            let focus = |app: &mut App| {
                (0..2).for_each(|_| drop(draw(app, vec![])));
                ctx.memory(|m| m.focused())
            };
            // By the Tab key, up to the one that is there (the bar has the focus too, before them).
            let (key, physical_key) = (egui::Key::Tab, None);
            let (pressed, repeat, modifiers) = (true, false, Default::default());
            let tab = egui::Event::Key { key, physical_key, pressed, repeat, modifiers };
            let had = (0..60).find_map(|_| {
                draw(&mut app, vec![tab.clone()]);
                let id = ctx.memory(|m| m.focused())?;
                let there = |r: &egui::Response| r.rect.contains(at) && r.rect.height() < 40.0;
                ctx.read_response(id).filter(there).map(|r| r.id)
            });
            assert!(had.is_some(), "{text}: not reached");
            for (i, bits) in [(0, 1 << 5), (1, 1 << 5), (0, 0), (1, 0)] {
                alarm(&mut app, i, "alarms", bits);
                assert_eq!(focus(&mut app), had, "{text}: battery {i}, {bits:#x}");
            }
            alarm(&mut app, 0, "alarms", 1 << 5);
            app.hub.devices[0].telemetry_at = Some(Came::ago(Duration::from_secs(60)));
            assert_eq!(focus(&mut app), had, "{text}: old");
        }
    }

    /// The name's cap is the free room, never below its floor.
    #[test]
    fn name_cap_is_the_free_space_above_a_floor() {
        assert_eq!(name_cap(300.0), 300.0);
        assert_eq!(name_cap(NAME_MIN + 0.5), NAME_MIN + 0.5);
        assert_eq!(name_cap(NAME_MIN), NAME_MIN);
        assert_eq!(name_cap(NAME_MIN - 1.0), NAME_MIN);
        assert_eq!(name_cap(-40.0), NAME_MIN);
    }

    /// The device chip's name is at most its cap wide however long it is, and a short one is
    /// drawn whole.
    #[test]
    fn device_name_is_capped_in_the_bar() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let p = theme::pal(&ctx);
        let width = |name: &str, cap: f32| {
            let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 100.0));
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut w = 0.0;
            let right = Layout::right_to_left(Align::Center);
            let mut out = ctx.run_ui(input, |ui| {
                ui.with_layout(right, |ui| w = name_chip(ui, p, name, cap).rect.width());
            });
            out.textures_delta.clear(); // no painter takes them
            w
        };
        let long = "JK-TEST-LONGNAME-AND-MORE";
        for cap in [NAME_MIN, 150.0] {
            let (short, cut) = (width("JK", cap), width(long, cap));
            assert!(short < NAME_MIN - 20.0, "{short}");
            assert!(cut <= cap && cut > cap - 20.0, "{cut} of {cap}");
        }
    }

    /// `tabs_need` is the row `tab_row` draws, to the point kept for rounding, whichever page is
    /// selected and at every size of `FITS`: the tabs' size and the name's room are computed from
    /// it. Both languages, a page of each width.
    #[test]
    fn tabs_need_is_the_row_drawn() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let p = theme::pal(&ctx);
        for (l, fit) in [Lang::Uk, Lang::En].into_iter().flat_map(|l| FITS.map(|f| (l, f))) {
            for page in [Page::Devices, Page::Settings, Page::Charts] {
                let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(2000.0, 100.0));
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                let (mut need, mut drawn) = (0.0, 0.0);
                let left = Layout::left_to_right(Align::Center);
                let mut out = ctx.run_ui(input, |ui| {
                    need = tabs_need(ui, l, fit);
                    ui.with_layout(left, |ui| {
                        tab_row(ui, p, l, page, fit);
                        drawn = ui.min_rect().width();
                    });
                });
                out.textures_delta.clear(); // no painter takes them
                let at = format!("{l:?} {page:?} {fit:?}");
                assert!((need - 1.0 - drawn).abs() < 0.01, "{at}: {need} for {drawn}");
            }
        }
    }

    /// The tabs step down only when the room is short: the largest size of `FITS` that fits,
    /// the padding first, then the text; the smallest when none does.
    #[test]
    fn tab_fit_steps_down_only_when_short() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let need = |f| tabs_need(ui, Lang::Uk, f);
            for w in FITS.windows(2) {
                assert!(need(w[1]) < need(w[0]), "{w:?}: a step narrower");
                assert!(w[1].pad < w[0].pad || w[1].text < w[0].text, "{w:?}: a step down");
            }
            assert_eq!(tab_fit(ui, Lang::Uk, need(FITS[0])), FITS[0]);
            assert_eq!(tab_fit(ui, Lang::Uk, need(FITS[0]) - 0.5), FITS[1]);
            assert_eq!(tab_fit(ui, Lang::Uk, need(FITS[5])), FITS[5]);
            assert_eq!(tab_fit(ui, Lang::Uk, 0.0), FITS[FITS.len() - 1]);
        });
        out.textures_delta.clear(); // no painter takes them
    }

    /// A device name too long for the bar leaves the tabs their one row: the name takes what
    /// is free, not more (Ukrainian, the widest row).
    #[test]
    fn long_name_leaves_the_tabs_one_row() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut hub = demo_hub();
        hub.devices[0].found.name = "JK-TEST-LONGNAME".repeat(12);
        hub.devices[0].found.rssi = Some(-100);
        let mut app = App::with(Lang::Uk, Page::Overview, hub, Some(0));
        one_row(&bar_texts(&ctx, &mut app, 1500.0), Lang::Uk, "this PC's");
    }

    /// The fonts the top bar must fit with, each picked by its files, not by `system_font` (one
    /// not installed is left out): this PC's Adwaita Sans; the wider DejaVu Sans and Noto Sans
    /// (Ubuntu 22.04's runners had one of them, CI on 2026-12-21); Ubuntu's own; egui's built-in
    /// one, always there.
    fn bar_fonts() -> Vec<(&'static str, Option<(egui::FontData, egui::FontData)>)> {
        // Under /usr/share/fonts (Debian's and Fedora's places); no bold file: a variable font.
        let files = [
            ("Adwaita Sans", "adwaita-sans-fonts/AdwaitaSans-Regular.ttf", ""),
            (
                "DejaVu Sans",
                "truetype/dejavu/DejaVuSans.ttf",
                "truetype/dejavu/DejaVuSans-Bold.ttf",
            ),
            (
                "DejaVu Sans",
                "dejavu-sans-fonts/DejaVuSans.ttf",
                "dejavu-sans-fonts/DejaVuSans-Bold.ttf",
            ),
            ("Noto Sans", "truetype/noto/NotoSans-Regular.ttf", "truetype/noto/NotoSans-Bold.ttf"),
            ("Noto Sans", "google-noto-vf/NotoSans[wght].ttf", ""),
            ("Ubuntu Sans", "truetype/ubuntu/UbuntuSans[wdth,wght].ttf", ""),
            ("Ubuntu", "truetype/ubuntu/Ubuntu-R.ttf", "truetype/ubuntu/Ubuntu-B.ttf"),
        ];
        let found = files.into_iter().filter_map(|(name, r, b)| {
            let at = |f: &str| format!("/usr/share/fonts/{f}");
            let font = theme::load_font(&at(r), &at(if b.is_empty() { r } else { b }))?;
            Some((name, Some(font)))
        });
        std::iter::once(("egui's built-in", None)).chain(found).collect()
    }

    /// The tabs keep their one row in a 1152 pt window, this screen's clamp of the 1280 pt one,
    /// beside the demo device's chip, in the window's own style, with each font of `bar_fonts`:
    /// a wider font makes them smaller (`tab_fit`), never two rows. Both languages, every page
    /// selected.
    #[test]
    fn tabs_keep_one_row_at_1152() {
        for (font, data) in bar_fonts() {
            let ctx = egui::Context::default();
            theme::setup_fonts_with(&ctx, data);
            theme::setup_style(&ctx);
            let all = [Lang::Uk, Lang::En].into_iter().flat_map(|l| Page::ALL.map(|p| (l, p)));
            for (l, page) in all {
                let mut app = App::with(l, page, demo_hub(), Some(0));
                app.hub.devices[0].found = demo_found();
                one_row(&bar_texts(&ctx, &mut app, 1152.0), l, font);
            }
        }
    }

    /// The bar's tabs in `l` are on one row (`bar_texts`), with `font`.
    fn one_row(texts: &[(String, egui::Pos2)], l: Lang, font: &str) {
        let tab = |pg: &Page| {
            // A tab on a second row is lower than the bar's texts taken.
            texts.iter().find(|t| t.0 == pg.title(l)).expect("a tab in the bar").1.y
        };
        let ys: Vec<f32> = Page::ALL.iter().map(tab).collect();
        let (lo, hi) = ys.iter().fold((f32::MAX, f32::MIN), |(a, b), &y| (a.min(y), b.max(y)));
        assert!(hi - lo < 4.0, "{font}, {l:?}: the tabs are on more than one row: {ys:?}");
    }
}
