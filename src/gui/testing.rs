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
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, h));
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
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    for e in [egui::Event::PointerMoved(at), button(true), button(false)] {
        drawn_at(ctx, app, WHOLE, vec![e]);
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
    ctx.enable_accesskit();
    let mut frame = eframe::Frame::_new_kittest();
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, WHOLE));
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
    out.textures_delta.clear(); // no painter takes them
    let update = out.platform_output.accesskit_update.expect("a tree");
    update.nodes.into_iter().map(|(_, n)| n).collect()
}

/// The names of what can be pressed or typed into: what takes the keyboard's focus, and a button
/// or a field that is off. "?" and the node for one without a name.
pub(super) fn controls(tree: &[egui::accesskit::Node]) -> Vec<String> {
    use egui::accesskit::{Action, Node, Role};
    let own = |n: &&Node| match n.role() {
        // The title bar and the resize bands, which only the mouse drags, until #34 takes the
        // focus from them.
        Role::GenericContainer | Role::Unknown => false,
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
    let mut all = controls(&tree(ctx, app));
    all.sort();
    assert!(all.len() > 5, "{what}: {all:?}");
    assert!(!all.iter().any(|n| n.starts_with("? ")), "{what}: a control without a name: {all:?}");
    let twice: Vec<_> = all.windows(2).filter(|w| w[0] == w[1]).map(|w| &w[0]).collect();
    assert!(twice.is_empty(), "{what}: twice on the page: {twice:?}");
}
