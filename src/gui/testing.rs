//! What the tests of the pages share: the drawing helpers and the devices to draw. A test
//! module takes it with `use crate::gui::testing::*`.

pub(super) use super::shots::*;
pub(super) use super::*;
pub(super) use eframe::App as _;
pub(super) use jkpulse::hub::Came;

/// Every text a frame of `app` draws, one line each (the shapes' galleys).
pub(super) fn drawn(ctx: &egui::Context, app: &mut App) -> String {
    drawn_at(ctx, app, 1600.0, vec![]).into_iter().map(|(t, _)| t + "\n").collect()
}

/// One frame of `app` in a window 1280 wide and `h` high, `events` given: every text drawn
/// and where. What is below the window is not drawn: a whole page needs a high one.
pub(super) fn drawn_at(
    ctx: &egui::Context,
    app: &mut App,
    h: f32,
    events: Vec<egui::Event>,
) -> Vec<(String, Rect)> {
    drawn_in(ctx, app, vec2(1280.0, h), events)
}

/// The smallest window (`prefs::MIN`).
pub(super) const SMALL: egui::Vec2 = vec2(900.0, 600.0);

/// `drawn_at` in a window of this `size`.
pub(super) fn drawn_in(
    ctx: &egui::Context,
    app: &mut App,
    size: egui::Vec2,
    events: Vec<egui::Event>,
) -> Vec<(String, Rect)> {
    fn texts(s: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match s {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().into(), t.galley.rect.translate(t.pos.to_vec2())));
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }
    let mut frame = eframe::Frame::_new_kittest();
    let screen = Rect::from_min_size(pos2(0.0, 0.0), size);
    let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
    out.textures_delta.clear(); // no painter takes them
    let mut all = Vec::new();
    out.shapes.iter().for_each(|s| texts(&s.shape, &mut all));
    all
}

/// A page as high as the longest one.
pub(super) const WHOLE: f32 = 6000.0;

/// The devices whose frames lack fields of the table, by name.
pub(super) fn older_hubs() -> [(&'static str, Hub); 5] {
    [
        ("24S 10.07", vector_hub!("jk02_24s-10.07")),
        ("24S 7.1", vector_hub!("jk02_24s-7.1")),
        ("JK04 3.3", vector_hub!("jk04-3.3")),
        ("JK04 8.0", balancer_hub()),
        ("32S 11.17", vector_hub!("v11.17")),
    ]
}

/// Clicks at `at`: the frames of a press and a release there.
pub(super) fn click_at(ctx: &egui::Context, app: &mut App, at: egui::Pos2) {
    click_in(ctx, app, vec2(1280.0, WHOLE), at);
}

/// `click_at` in a window of this `size`.
pub(super) fn click_in(ctx: &egui::Context, app: &mut App, size: egui::Vec2, at: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    for e in [egui::Event::PointerMoved(at), button(true), button(false)] {
        drawn_in(ctx, app, size, vec![e]);
    }
}

/// Device `i` of `app` sends these `bits` of the alarm word `key`; its other readings stay.
pub(super) fn alarm(app: &mut App, i: usize, key: &str, bits: u32) {
    let d = &mut app.hub.devices[i];
    let mut t = **d.telemetry.as_ref().expect("telemetry");
    let size = if key == "alarms" { 4 } else { 2 };
    poke(&mut t, key, &bits.to_le_bytes()[..size]);
    d.telemetry = Some(t.into());
}

/// The accessibility tree of a frame of `app`, drawn whole: what a screen reader is told.
pub(super) fn tree(ctx: &egui::Context, app: &mut App) -> Vec<egui::accesskit::Node> {
    tree_ids(ctx, app).into_iter().map(|(_, n)| n).collect()
}

/// `tree` with each node's id.
pub(super) fn tree_ids(
    ctx: &egui::Context,
    app: &mut App,
) -> Vec<(egui::accesskit::NodeId, egui::accesskit::Node)> {
    ctx.enable_accesskit();
    let mut frame = eframe::Frame::_new_kittest();
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, WHOLE));
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
    out.textures_delta.clear(); // no painter takes them
    out.platform_output.accesskit_update.expect("a tree").nodes
}

/// The names of what can be pressed or typed into: what takes the keyboard's focus, and a button
/// or a field that is off. "?" and the node for one without a name.
pub(super) fn controls(tree: &[egui::accesskit::Node]) -> Vec<String> {
    use egui::accesskit::{Action, Node, Role};
    let own = |n: &&Node| match n.role() {
        Role::Button | Role::TextInput => true,
        _ => n.supports_action(Action::Focus),
    };
    // A text's name is its value.
    let name = |n: &Node| match n.role() {
        Role::Label => n.value().map(str::to_string),
        _ => n.label().map(str::to_string),
    };
    let named = |n: &Node| name(n).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("? {n:?}"));
    tree.iter().filter(own).map(named).collect()
}

/// Every control of `app`'s page has a name, and no other control has the same.
pub(super) fn each_control_has_its_name(ctx: &egui::Context, app: &mut App, what: &str) {
    let nodes = tree(ctx, app);
    // `called` with something else drawn first names a node that nothing drew.
    let stray = nodes.iter().find(|n| n.role() == egui::accesskit::Role::Unknown);
    assert!(stray.is_none_or(|n| n.label().is_none()), "{what}: a name of nothing: {stray:?}");
    let mut all = controls(&nodes);
    all.sort();
    assert!(all.len() > 5, "{what}: {all:?}");
    assert!(!all.iter().any(|n| n.starts_with("? ")), "{what}: a control without a name: {all:?}");
    let twice: Vec<_> = all.windows(2).filter(|w| w[0] == w[1]).map(|w| &w[0]).collect();
    assert!(twice.is_empty(), "{what}: twice on the page: {twice:?}");
}

/// What a screen reader calls the widgets `ids` of `app` in a window of this `size` ("": it
/// has no name).
pub(super) fn names_of(
    ctx: &egui::Context,
    app: &mut App,
    size: egui::Vec2,
    ids: &[egui::Id],
) -> Vec<String> {
    ctx.enable_accesskit();
    let screen = Some(Rect::from_min_size(pos2(0.0, 0.0), size));
    let input = egui::RawInput { screen_rect: screen, ..Default::default() };
    let mut frame = eframe::Frame::_new_kittest();
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
    out.textures_delta.clear(); // no painter takes them
    let nodes = out.platform_output.accesskit_update.expect("a tree").nodes;
    let node = |id: &egui::Id| nodes.iter().find(|(n, _)| *n == id.accesskit_id());
    let name = |id| node(id).and_then(|(_, n)| n.label()).unwrap_or_default().to_string();
    ids.iter().map(name).collect()
}

/// A key pressed.
pub(super) fn key(key: egui::Key) -> egui::Event {
    let modifiers = Default::default();
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

/// The stops of the keyboard's focus among the widgets of the last frame, in no order.
pub(super) fn stops(ctx: &egui::Context) -> Vec<egui::WidgetRect> {
    let stop = |w: &&egui::WidgetRect| w.enabled && w.sense.is_focusable();
    ctx.viewport(|v| {
        let all = &v.prev_pass.widgets;
        all.layers().flat_map(|(_, w)| w.iter().filter(stop).copied()).collect()
    })
}

/// Draws `add` alone in a small window and checks each thing to press in it: at rest, under the
/// mouse and with the keyboard's focus it looks different. How many there are.
pub(super) fn each_shows_mouse_and_focus(name: &str, add: impl Fn(&mut egui::Ui, Pal)) -> usize {
    let looks = |events: Vec<egui::Event>| {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        theme::setup_style(&ctx);
        ctx.set_theme(egui::Theme::Light);
        let screen = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0)));
        let mut shapes = String::new();
        // An event a frame, then two for the hover, which follows a frame later.
        let none = [None, None, None];
        for e in none.into_iter().chain(events.into_iter().map(Some)).chain([None, None]) {
            let events = e.into_iter().collect();
            let input = egui::RawInput { screen_rect: screen, events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| add(ui, theme::light()));
            out.textures_delta.clear(); // no painter takes them
            shapes = format!("{:?}", out.shapes);
        }
        (shapes, stops(&ctx), ctx.memory(|m| m.focused()))
    };
    let (rest, all, _) = looks(vec![]);
    for n in 0..all.len() {
        let (focus, _, id) = looks(vec![key(egui::Key::Tab); n + 1]);
        let w = all.iter().find(|w| Some(w.id) == id).expect("a stop of the focus");
        let (mouse, ..) = looks(vec![egui::Event::PointerMoved(w.rect.center())]);
        assert!(rest != focus, "{name}, {n}: the focus does not show");
        assert!(rest != mouse, "{name}, {n}: the mouse does not show");
        assert!(mouse != focus, "{name}, {n}: the focus looks like the mouse");
    }
    all.len()
}
