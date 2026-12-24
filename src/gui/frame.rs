//! The window's own frame on Linux (the user's choice, 2026-12-20: winit's own title bar looks
//! foreign on GNOME): no system decorations, the top bar is the title bar (a drag on its empty
//! area moves the window, a double-click maximizes it), GNOME's round window buttons, resize
//! bands along the edges and a 1 px border. Windows and macOS keep the system frame.

use super::i18n::Lang;
use super::theme::{self, Pal};
use eframe::egui::{
    self, CursorIcon, Id, LayerId, Order, PointerButton, Pos2, Rect, ResizeDirection, Sense,
    Stroke, StrokeKind, Vec2, ViewportCommand, pos2, vec2,
};

/// Linux draws its own frame. A constant rather than `#[cfg]`, so the frame's code is built
/// (and checked) for every system and only runs on Linux.
pub const OWN: bool = cfg!(target_os = "linux");

/// The resize band along the window's edges.
const BAND: f32 = 6.0;

/// How far the page keeps clear of the right and bottom edges: nothing it can grab (its scroll
/// bar) lies under a resize band, which would take the drag.
pub fn inset(maximized: bool) -> f32 {
    if OWN && !maximized { BAND } else { 0.0 }
}

/// A top bar tab's sense: with the own frame a drag that starts on the tab is the tab's, not the
/// bar's below it (egui gives a click-only button's drag to a dragged widget beneath).
pub fn tab_sense() -> Sense {
    if OWN { Sense::click_and_drag() } else { Sense::click() }
}

/// The resize direction of a point less than `band` px inside an edge of `rect`; a corner where
/// two bands meet. None inside the bands or outside the rect.
pub fn resize_direction(pos: Pos2, rect: Rect, band: f32) -> Option<ResizeDirection> {
    use ResizeDirection::*;
    if !rect.contains(pos) {
        return None;
    }
    let n = pos.y - rect.top() < band;
    let s = rect.bottom() - pos.y < band;
    let w = pos.x - rect.left() < band;
    let e = rect.right() - pos.x < band;
    Some(match (n, s, w, e) {
        (true, _, true, _) => NorthWest,
        (true, _, _, true) => NorthEast,
        (_, true, true, _) => SouthWest,
        (_, true, _, true) => SouthEast,
        (true, ..) => North,
        (_, true, ..) => South,
        (_, _, true, _) => West,
        (.., true) => East,
        _ => return None,
    })
}

fn cursor(d: ResizeDirection) -> CursorIcon {
    use ResizeDirection::*;
    match d {
        North => CursorIcon::ResizeNorth,
        South => CursorIcon::ResizeSouth,
        East => CursorIcon::ResizeEast,
        West => CursorIcon::ResizeWest,
        NorthEast => CursorIcon::ResizeNorthEast,
        SouthEast => CursorIcon::ResizeSouthEast,
        NorthWest => CursorIcon::ResizeNorthWest,
        SouthWest => CursorIcon::ResizeSouthWest,
    }
}

/// The top bar's own response (it senses below the bar's widgets, which keep their clicks): a
/// drag on its empty area moves the window, a double-click maximizes or restores it.
pub fn title_bar(bar: &egui::Response, maximized: bool) {
    if bar.double_clicked() {
        bar.ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if bar.drag_started_by(PointerButton::Primary) {
        bar.ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// A glyph drawn with lines round its centre.
type Glyph = fn(&egui::Painter, Pos2, Stroke);

/// A window button's size and the gap between two; the room the three take in the top bar.
const SIZE: f32 = 24.0;
const GAP: f32 = 6.0;
pub const BUTTONS: Vec2 = vec2(3.0 * SIZE + 2.0 * GAP, SIZE);

/// Minimize, maximize (restore while maximized) and close, in `row`, the room the top bar left
/// for them (`BUTTONS`). Drawn after the page, so the keyboard's focus comes to them last: Tab
/// and Enter in a window just opened must not close it. GNOME's round 24 px buttons 6 px apart, a
/// shade of the text colour behind the glyph (deeper on hover, deeper again while pressed),
/// `theme::edge` round it. A drag on a button is its own, not the window's.
pub fn buttons(ui: &mut egui::Ui, p: Pal, l: Lang, maximized: bool, row: Rect) {
    let close: Glyph = |g, c, s| {
        g.line_segment([c + vec2(-4.0, -4.0), c + vec2(4.0, 4.0)], s);
        g.line_segment([c + vec2(4.0, -4.0), c + vec2(-4.0, 4.0)], s);
    };
    let maximize: Glyph = |g, c, s| {
        let r = Rect::from_center_size(c, vec2(9.0, 9.0));
        g.rect_stroke(r, 2, s, StrokeKind::Middle);
    };
    // Two squares: the front one low left, the back one's top and right edges beyond it.
    let restore: Glyph = |g, c, s| {
        let front = Rect::from_min_size(c + vec2(-4.5, -2.5), vec2(7.0, 7.0));
        g.rect_stroke(front, 1, s, StrokeKind::Middle);
        let back = [(-2.5, -2.5), (-2.5, -4.5), (4.5, -4.5), (4.5, 2.5), (2.5, 2.5)];
        g.line(back.map(|(x, y)| c + vec2(x, y)).to_vec(), s);
    };
    let minimize: Glyph = |g, c, s| {
        g.line_segment([c + vec2(-4.0, 3.5), c + vec2(4.0, 3.5)], s);
    };
    let (name, glyph) = match maximized {
        true => (l.t("Restore", "Відновити"), restore),
        false => (l.t("Maximize", "Розгорнути"), maximize),
    };
    let all = [
        (l.t("Close", "Закрити"), close, ViewportCommand::Close),
        (name, glyph, ViewportCommand::Maximized(!maximized)),
        (l.t("Minimize", "Згорнути"), minimize, ViewportCommand::Minimized(true)),
    ];
    for (k, (name, glyph, cmd)) in all.into_iter().enumerate() {
        let x = row.right() - SIZE - k as f32 * (SIZE + GAP);
        let r = Rect::from_min_size(pos2(x, row.top()), vec2(SIZE, SIZE));
        let resp = ui.interact(r, Id::unique(("window button", k)), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let shade = match (resp.is_pointer_button_down_on(), resp.hovered()) {
            (true, _) => 0.30,
            (_, true) => 0.15,
            _ => 0.10,
        };
        let g = ui.painter();
        g.circle_filled(r.center(), SIZE / 2.0, p.text.gamma_multiply(shade));
        let edge = theme::edge(&resp, p.accent, p.muted, Stroke::NONE);
        g.circle_stroke(r.center(), (SIZE - edge.width) / 2.0, edge);
        glyph(g, r.center(), Stroke::new(1.5, p.text));
        if resp.clicked() {
            ui.ctx().send_viewport_cmd(cmd);
        }
    }
}

/// Over everything drawn before it (call it last), unless the window is maximized: the 1 px
/// border (GNOME draws no shadow round an undecorated window, so a background of the same
/// colour would swallow it) and the resize bands, each with its cursor; a press in a band hands
/// the resize to the compositor.
pub fn edges(ui: &mut egui::Ui, p: Pal, maximized: bool) {
    if maximized {
        return;
    }
    let ctx = ui.ctx().clone();
    let w = ctx.viewport_rect();
    let top = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("window border")));
    top.rect_stroke(w, 0, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let bands = [
        Rect::from_min_max(w.min, pos2(w.max.x, w.min.y + BAND)),
        Rect::from_min_max(pos2(w.min.x, w.max.y - BAND), w.max),
        Rect::from_min_max(w.min, pos2(w.min.x + BAND, w.max.y)),
        Rect::from_min_max(pos2(w.max.x - BAND, w.min.y), w.max),
    ];
    // egui also gives a band a press that only comes near it: the direction is the judge.
    let at = |pos: Option<Pos2>| pos.and_then(|pos| resize_direction(pos, w, BAND));
    for (k, r) in bands.into_iter().enumerate() {
        // Not `Sense::drag()`: that takes the keyboard's focus too.
        let resp = ui.interact(r, Id::unique(("resize band", k)), Sense::DRAG);
        if let Some(d) = at(ctx.input(|i| i.pointer.hover_pos())).filter(|_| resp.hovered()) {
            ctx.set_cursor_icon(cursor(d));
        }
        if resp.drag_started_by(PointerButton::Primary)
            && let Some(d) = at(ctx.input(|i| i.pointer.press_origin()))
        {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ResizeDirection::*;

    /// The window buttons show the mouse and the keyboard's focus; the resize bands take none.
    #[cfg(debug_assertions)]
    #[test]
    fn window_buttons_show_mouse_and_focus() {
        let n = crate::gui::testing::each_shows_mouse_and_focus("a window button", |ui, p| {
            buttons(ui, p, Lang::En, false, Rect::from_min_size(pos2(50.0, 50.0), BUTTONS));
            edges(ui, p, false);
        });
        assert_eq!(n, 3);
    }

    #[test]
    fn resize_bands() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0));
        let at = |x, y| resize_direction(pos2(x, y), r, 6.0);
        // Each edge, at its middle.
        assert_eq!(at(450.0, 0.0), Some(North));
        assert_eq!(at(450.0, 599.5), Some(South));
        assert_eq!(at(3.0, 300.0), Some(West));
        assert_eq!(at(897.0, 300.0), Some(East));
        // Each corner, where two bands meet: the corner wins.
        assert_eq!(at(2.0, 5.0), Some(NorthWest));
        assert_eq!(at(899.0, 1.0), Some(NorthEast));
        assert_eq!(at(5.5, 598.0), Some(SouthWest));
        assert_eq!(at(900.0, 600.0), Some(SouthEast));
        // Just past each band, and the inside.
        let past = [(6.0, 300.0), (894.0, 300.0), (450.0, 6.0), (450.0, 594.0), (450.0, 300.0)];
        for (x, y) in past {
            assert_eq!(at(x, y), None, "{x}, {y}");
        }
        // Outside the window.
        for (x, y) in [(-1.0, 300.0), (901.0, 300.0), (450.0, -0.5), (450.0, 610.0)] {
            assert_eq!(at(x, y), None, "{x}, {y}");
        }
    }
}
