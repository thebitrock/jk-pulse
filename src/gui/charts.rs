//! The Charts page: the current device's history (the last 2 hours of this session, x in
//! minutes before now), one plot per quantity stacked as in FlatJack's history: pack voltage,
//! current, SOC, cell spread, temperatures; and the CSV recording (rfd's save dialog, then
//! `Hub::record`), its state, its file and Stop.

use super::i18n::Lang;
use super::settings::{button, called};
use super::theme::{GAP, Pal, bold, card, note, pill, primary};
use super::waiting;
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Shape, Stroke, pos2, vec2};
use egui_plot::{
    AxisHints, GridInput, GridMark, HLine, HoverPosition, Line, LineStyle, Plot, PlotPoints,
};
use std::sync::{Arc, OnceLock};
use jkpulse::hub::{Device, HISTORY, HISTORY_KEYS, LinkState, Sample};
use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// A gap between two frames longer than this breaks a line: a lost link shows as a break, not
/// as a slope.
const GAP_FRAMES: Duration = Duration::from_secs(10);
/// Buckets across a plot: a line has at most two points in each.
const BUCKETS: f64 = 600.0;
/// Room above and below the lines, a fraction of the range.
const MARGIN: f64 = 0.08;
/// The y axis's width, the same on every plot so their x axes line up.
const Y_AXIS: f32 = 52.0;

/// What a click on the page asks for.
pub enum Act {
    /// Choose a file (rfd's save dialog) and record into it.
    Record,
    Stop,
}

/// How a line is drawn.
#[derive(Clone, Copy)]
enum Look {
    Solid,
    Dashed,
    Dotted,
    /// Green above zero (charging), orange below (discharging), each washed down to zero.
    Polarity,
}

/// One plot: its title, its lines (a history key, its name in the key, its look), the hover's
/// unit and decimals, the scale from the history's unit, the least span of its y range, whether
/// the range holds zero, and its bounds.
struct Panel {
    title: (&'static str, &'static str),
    lines: &'static [(&'static str, (&'static str, &'static str), Look)],
    unit: &'static str,
    decimals: usize,
    scale: f64,
    span: f64,
    zero: bool,
    bounds: (f64, f64),
}

const ANY: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);
const NONE: (&str, &str) = ("", "");

const PANELS: [Panel; 5] = [
    Panel {
        title: ("Pack voltage, V", "Напруга батареї, В"),
        lines: &[("pack_voltage", NONE, Look::Solid)],
        unit: "V",
        decimals: 3,
        scale: 1.0,
        span: 0.2,
        zero: false,
        bounds: ANY,
    },
    Panel {
        title: ("Current, A (+ charge, − discharge)", "Струм, А (+ заряд, − розряд)"),
        lines: &[("pack_current", NONE, Look::Polarity)],
        unit: "A",
        decimals: 2,
        scale: 1.0,
        span: 2.0,
        zero: true,
        bounds: ANY,
    },
    Panel {
        title: ("SOC, %", "SOC, %"),
        lines: &[("soc", NONE, Look::Solid)],
        unit: "%",
        decimals: 0,
        scale: 1.0,
        span: 2.0,
        zero: false,
        bounds: (0.0, 100.0),
    },
    Panel {
        title: ("Cell spread, mV", "Розкид комірок, мВ"),
        lines: &[("cell_delta", NONE, Look::Solid)],
        unit: "mV",
        decimals: 0,
        scale: 1000.0,
        span: 10.0,
        zero: false,
        bounds: (0.0, f64::INFINITY),
    },
    Panel {
        title: ("Temperature, °C", "Температура, °C"),
        lines: &[
            ("temperature_1", ("T1", "T1"), Look::Solid),
            ("temperature_2", ("T2", "T2"), Look::Dashed),
            ("mos_temperature", ("MOSFET", "MOSFET"), Look::Dotted),
        ],
        unit: "°C",
        decimals: 1,
        scale: 1.0,
        span: 2.0,
        zero: false,
        bounds: ANY,
    },
];

/// The page for device `d`: the recording, then the plots. `saving`: a save dialog is open;
/// `error`: why the last recording could not start.
pub fn show(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    d: &Device,
    saving: bool,
    error: Option<&io::Error>,
) -> Option<Act> {
    let mut act = None;
    card(ui, p, |ui| act = recording(ui, p, l, d, saving, error));
    ui.add_space(GAP);
    card(ui, p, |ui| plots(ui, p, l, d, Instant::now()));
    act
}

/// The CSV recording: Start… or, while it runs, its file, Stop and what it waits for.
fn recording(
    ui: &mut egui::Ui,
    p: Pal,
    l: Lang,
    d: &Device,
    saving: bool,
    error: Option<&io::Error>,
) -> Option<Act> {
    let mut act = None;
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        let t = RichText::new(l.t("CSV recording", "Запис у CSV")).size(16.0).family(bold());
        ui.label(t.color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| match d.recording() {
            Some(path) => {
                let stop = l.t("Stop: CSV recording", "Зупинити: запис у CSV");
                if called(ui, stop, |ui| button(ui, p, l.t("Stop", "Зупинити"))) {
                    act = Some(Act::Stop);
                }
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                let t = RichText::new(name).size(14.5).family(bold()).color(p.text);
                ui.label(t);
                pill(ui, l.t("● Recording", "● Запис"), p.danger, p.grey_bg);
            }
            None => {
                let (t, name) = (l.t("Start…", "Почати…"), "Start: CSV recording");
                let name = l.t(name, "Почати: запис у CSV");
                if called(ui, name, |ui| primary(ui, p, t, !saving, None)) {
                    act = Some(Act::Record);
                }
            }
        });
    });
    let what = l.t(
        "One row per telemetry frame: the time and every reading; no settings, names or \
         passcodes.",
        "Один рядок на кожен кадр телеметрії: час і всі показники; без налаштувань, назв \
         і паролів.",
    );
    note(ui, p, what, 13.0);
    if let Some(path) = d.recording() {
        note(ui, p, format!("{} {}", l.t("The file:", "Файл:"), path.display()), 13.0);
    } else if saving {
        // Why the page's one button is off.
        let open = l.t("Choose the file in the dialog.", "Виберіть файл у діалозі.");
        note(ui, p, open, 13.0);
    }
    // A known failure in the window's words, the system's on the hover; else the system's.
    let danger = |ui: &mut egui::Ui, head: &str, kind, system: &str| {
        let t = |t: String| RichText::new(t).size(13.5).color(p.danger);
        match refused(l, kind) {
            Some(why) => ui.label(t(format!("{head} {why}"))).on_hover_text(system),
            None => ui.label(t(format!("{head} {system}"))),
        };
    };
    if d.recording().is_some() && d.state != LinkState::Ready {
        let t = match d.state {
            LinkState::Off => l.t(
                "The device is disconnected: no rows until it is connected again.",
                "Пристрій відключено: рядків не буде, доки його не підключите знову.",
            ),
            _ => l.t(
                "No link now: the rows go on once it is back.",
                "Зараз немає зв'язку: рядки підуть далі, щойно він відновиться.",
            ),
        };
        ui.label(RichText::new(t).size(13.5).color(p.warn));
    }
    if let Some((kind, e)) = &d.csv_error {
        danger(ui, l.t("The recording stopped:", "Запис зупинився:"), *kind, e);
    }
    if let Some(e) = error {
        let say = |ui: &mut egui::Ui, t: &str| {
            ui.label(RichText::new(t).size(13.5).color(p.danger));
        };
        match e.kind() {
            io::ErrorKind::AlreadyExists => say(ui, l.t(
                    "That file exists: an earlier capture is never overwritten. Choose a new \
                     name.",
                    "Такий файл уже є: попередній запис ніколи не перезаписується. Виберіть нову \
                     назву.",
                )),
            // `App::saved`: rfd answered at once, so no dialog appeared.
            io::ErrorKind::Unsupported => say(ui, l.t(
                    "No save dialog appeared. On Linux it needs the desktop portal \
                     (xdg-desktop-portal) or zenity.",
                    "Діалог збереження не з'явився. У Linux для нього потрібен портал робочого \
                     столу (xdg-desktop-portal) або zenity.",
                )),
            kind => {
                let no = l.t("Cannot record into that file:", "Не вдається писати в цей файл:");
                danger(ui, no, kind, &e.to_string());
            }
        }
    }
    act
}

/// The usual failures of writing a file, in words.
fn refused(l: Lang, kind: io::ErrorKind) -> Option<&'static str> {
    use io::ErrorKind as K;
    Some(match kind {
        K::StorageFull | K::QuotaExceeded => {
            l.t("there is no space left on the disk.", "на диску немає місця.")
        }
        K::PermissionDenied => l.t("no permission to write there.", "немає прав на запис туди."),
        K::ReadOnlyFilesystem => l.t("the disk is read only.", "диск лише для читання."),
        K::NotFound => l.t("there is no such folder.", "такої теки немає."),
        _ => return None,
    })
}

/// rfd's save dialog for a new CSV file, `window` its parent (in front of it, never behind).
/// Built here, on the GUI thread (macOS wants it there), and awaited on a thread of its own
/// (rfd's `examples/async.rs`), so the window goes on polling the hub while it is open. The
/// path chosen (None: cancelled) comes on the channel.
pub fn ask_file(
    ctx: &egui::Context,
    window: &eframe::Frame,
    l: Lang,
) -> Receiver<Option<PathBuf>> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_parent(window)
        .set_title(l.t("Record to CSV", "Запис у CSV"))
        .add_filter("CSV", &["csv"])
        .set_file_name(file_name(crate::unix_now() as i64))
        .save_file();
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let path = futures::executor::block_on(dialog).map(|f| f.path().to_path_buf());
        let _ = tx.send(path);
        ctx.request_repaint();
    });
    rx
}

/// The file name offered: the time in UTC to the second, "jkpulse-2026-12-21-101233.csv".
fn file_name(unix: i64) -> String {
    let t = super::device::utc(unix);
    format!("jkpulse-{}.csv", t.replace(' ', "-").replace(':', ""))
}

/// The plots of `d`'s history, `now` the right edge.
fn plots(ui: &mut egui::Ui, p: Pal, l: Lang, d: &Device, now: Instant) {
    let h = &d.history;
    // From the oldest sample (a minute at least) to now.
    let age = |s: &Sample| now.saturating_duration_since(s.t).as_secs_f64() / 60.0;
    let span = h.front().map_or(1.0, age).max(1.0);
    // Whole seconds per bucket: the buckets keep their edges as the span grows (`origin`).
    let (width, at) = ((span * 60.0 / BUCKETS).ceil() as i64, (now, origin()));
    let col = |key: &str| HISTORY_KEYS.iter().position(|k| *k == key).expect("a history key");
    // The plots with a reading, each with its lines that have one.
    let shown: Vec<_> = PANELS
        .iter()
        .filter_map(|pl| {
            type Spec = (&'static str, (&'static str, &'static str), Look);
            let line = |&(key, name, look): &Spec| {
                (l.t(name.0, name.1), look, runs(h, at, col(key), pl.scale, width))
            };
            let lines: Vec<_> =
                pl.lines.iter().map(line).filter(|(.., r)| !r.is_empty()).collect();
            let ys: Vec<f64> =
                lines.iter().flat_map(|(.., r)| r.iter().flatten().map(|q| q[1])).collect();
            let range = y_range(&ys, pl.span, pl.zero, pl.bounds)?;
            Some((pl, lines, range))
        })
        .collect();
    if shown.is_empty() {
        // The history has run empty: no reading for longer than it goes back.
        if h.is_empty() && d.telemetry_age().is_some_and(|a| a >= HISTORY) {
            let old = l.t(
                "The last readings are older than the two hours that the charts show.",
                "Останні дані старіші за дві години, які показують графіки.",
            );
            return note(ui, p, old, 14.5);
        }
        let gone = matches!(d.state, LinkState::Off | LinkState::Lost { .. });
        if gone || d.connect_error.is_some() {
            return waiting(ui, p, l, d);
        }
        let none = l.t(
            "No readings yet: the charts fill in as the telemetry comes.",
            "Даних ще немає: графіки заповнюються, щойно надходить телеметрія.",
        );
        return note(ui, p, none, 14.5);
    }
    // One cursor across the plots: the same moment in each.
    let (n, group) = (shown.len(), ui.make_persistent_id("charts"));
    for (k, (pl, lines, (lo, hi))) in shown.into_iter().enumerate() {
        let last = k + 1 == n;
        let title = RichText::new(l.t(pl.title.0, pl.title.1)).size(13.5).family(bold());
        ui.label(title.color(p.text));
        if lines.len() > 1 {
            key(ui, p, lines.iter().map(|(name, look, _)| (*name, *look)));
        }
        // The top mark's label reaches above the plot.
        ui.add_space(6.0);
        let unit = l.unit(pl.unit);
        let dec = pl.decimals;
        let hover = move |h: &HoverPosition| match h {
            HoverPosition::NearDataPoint { plot_name, position, .. } => {
                let v = format!("{:.dec$} {unit}", position.y).replace('-', "\u{2212}");
                let name = match plot_name.is_empty() {
                    true => String::new(),
                    false => format!("{plot_name}: "),
                };
                let (min, back) = (l.t("min", "хв"), l.t("ago", "тому"));
                let ago = format!("{:.1} {min} {back}", -position.x);
                Some(format!("{name}{v}\n{ago}"))
            }
            HoverPosition::Elsewhere { .. } => None,
        };
        // egui_plot fades a number whose neighbour is nearer than the range's end, below the
        // contrast of small text: the range is its default's start alone, the same numbers shown.
        let x_axis = AxisHints::new_x().label_spacing(60.0..=60.0);
        let x_axis = x_axis.formatter(move |m, _| ago(l, m));
        let y_axis = AxisHints::new_y().label_spacing(20.0..=20.0).min_thickness(Y_AXIS);
        let y_axis = y_axis.formatter(|m, _| tick(m));
        let plot = Plot::new(("chart", k))
            .height(if last { 132.0 } else { 104.0 })
            .show_background(false)
            .show_axes([last, true])
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .allow_boxed_zoom(false)
            .allow_double_click_reset(false)
            .allow_axis_zoom_drag(false)
            .sense(Sense::hover())
            .grid_color(p.border)
            .grid_fade(0.0)
            .x_grid_spacer(minutes)
            .y_grid_spacer(steps)
            .custom_x_axes(vec![x_axis])
            .custom_y_axes(vec![y_axis])
            .label_formatter(hover)
            .link_cursor(group, [true, false]);
        let shown = plot.show(ui, |pu| {
            // Room right of now for its label.
            pu.set_plot_bounds_x(-span..=span * 0.025);
            pu.set_plot_bounds_y(lo..=hi);
            for (name, look, runs) in lines {
                for r in runs {
                    draw(pu, p, name, look, r);
                }
            }
            if pl.zero {
                pu.hline(HLine::new("", 0.0).color(p.muted).width(1.0).allow_hover(false));
            }
        });
        let name = || egui::WidgetInfo::labeled(egui::Role::Image, true, in_words(l, pl, h));
        shown.response.widget_info(name);
        if !last {
            ui.add_space(8.0);
        }
    }
}

/// Plot `pl` of history `h` for a screen reader: each line's last, least and greatest value.
fn in_words(l: Lang, pl: &Panel, h: &VecDeque<Sample>) -> String {
    let line = |(key, name, _): &(&str, (&str, &str), Look)| {
        let k = HISTORY_KEYS.iter().position(|x| x == key).expect("a history key");
        let mut all = h.iter().map(|s| f64::from(s.v[k])).filter(|v| !v.is_nan());
        let first = all.next()?;
        let (last, lo, hi) =
            all.fold((first, first, first), |(_, lo, hi), v| (v, v.min(lo), v.max(hi)));
        let [last, lo, hi] = [last, lo, hi].map(|v| {
            let v = format!("{:.*} {}", pl.decimals, v * pl.scale, l.unit(pl.unit));
            v.replace('-', "\u{2212}")
        });
        let (now, least) = (l.t("last", "останнє"), l.t("least", "найменше"));
        let most = l.t("greatest", "найбільше");
        let t = format!("{} {now} {last}, {least} {lo}, {most} {hi}", l.t(name.0, name.1));
        Some(t.trim_start().to_string())
    };
    let lines: Vec<_> = pl.lines.iter().filter_map(line).collect();
    format!("{}: {}", l.t(pl.title.0, pl.title.1), lines.join("; "))
}

/// One run of a line.
fn draw(pu: &mut egui_plot::PlotUi, p: Pal, name: &str, look: Look, r: Vec<[f64; 2]>) {
    let line = |pts: Vec<[f64; 2]>, c: Color32| {
        Line::new(name, PlotPoints::new(pts)).color(c).width(1.6)
    };
    match look {
        Look::Polarity => {
            let (up, down) = (p.green, p.hi);
            let sign = Arc::new(move |q: egui_plot::PlotPoint| if q.y < 0.0 { down } else { up });
            pu.line(line(r, up).fill(0.0).fill_alpha(0.16).gradient_color(sign, true));
        }
        Look::Solid => pu.line(line(r, p.text)),
        Look::Dashed => pu.line(line(r, p.text).style(LineStyle::Dashed { length: 6.0 })),
        Look::Dotted => pu.line(line(r, p.text).style(LineStyle::Dotted { spacing: 4.0 })),
    }
}

/// The key of a plot with several lines: a short stroke of each look, its name.
fn key<'a>(ui: &mut egui::Ui, p: Pal, items: impl Iterator<Item = (&'a str, Look)>) {
    ui.horizontal(|ui| {
        for (name, look) in items {
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 12.0), Sense::hover());
            let (a, b) = (pos2(r.left(), r.center().y), pos2(r.right(), r.center().y));
            let stroke = Stroke::new(1.6, p.text);
            let shapes = match look {
                Look::Dashed => Shape::dashed_line(&[a, b], stroke, 6.0, 3.7),
                Look::Dotted => Shape::dotted_line(&[a, b], p.text, 4.0, 1.6),
                _ => vec![Shape::line_segment([a, b], stroke)],
            };
            ui.painter().extend(shapes);
            ui.label(RichText::new(name).size(12.5).color(p.muted));
            ui.add_space(10.0);
        }
    });
}

/// The x grid: round steps of minutes (or of seconds below a minute), at most six.
fn minutes(input: GridInput) -> Vec<GridMark> {
    let (lo, hi) = input.bounds;
    let steps = [0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0];
    let step = steps.into_iter().find(|s| (hi - lo) / s <= 6.0).unwrap_or(60.0);
    let (first, last) = ((lo / step).ceil() as i64, (hi / step).floor() as i64);
    (first..=last).map(|k| GridMark { value: k as f64 * step, step_size: step }).collect()
}

/// The y grid: three or four marks a plot, at steps of 1, 2 or 5 times a power of ten.
fn steps(input: GridInput) -> Vec<GridMark> {
    let (lo, hi) = input.bounds;
    let rough = (hi - lo) / 3.0;
    let pow = 10f64.powf(rough.log10().floor());
    let off = |s: &f64| (s / rough).ln().abs();
    let nice = [1.0, 2.0, 5.0, 10.0].map(|k| k * pow);
    let step = nice.into_iter().min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(pow);
    let (first, last) = ((lo / step).ceil() as i64, (hi / step).floor() as i64);
    (first..=last).map(|k| GridMark { value: k as f64 * step, step_size: step }).collect()
}

/// An x mark in words: "now", "−5 min", "−30 s".
fn ago(l: Lang, m: GridMark) -> String {
    let t = match m.value {
        v if v.abs() < 1e-9 => return l.t("now", "зараз").into(),
        v if m.step_size < 1.0 => format!("{:.0} {}", v * 60.0, l.unit("s")),
        v => format!("{v:.0} {}", l.unit("min")),
    };
    t.replace('-', "\u{2212}")
}

/// A y mark: as many decimals as its step needs, a typographic minus.
fn tick(m: GridMark) -> String {
    let d = (-m.step_size.log10()).ceil().max(0.0) as usize;
    let v = if m.value.abs() < m.step_size / 2.0 { 0.0 } else { m.value };
    format!("{v:.d$}").replace('-', "\u{2212}")
}

/// Where the thinning's buckets are counted from: fixed for the session, so they stay put while
/// `now` moves (a line does not shimmer from one repaint to the next).
fn origin() -> Instant {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    *ORIGIN.get_or_init(Instant::now)
}

/// Whole seconds from `origin` to `t`, rounded down (negative before it).
fn secs(origin: Instant, t: Instant) -> i64 {
    match t.checked_duration_since(origin) {
        Some(d) => d.as_secs() as i64,
        None => -(origin.duration_since(t).as_secs_f64().ceil() as i64),
    }
}

/// The points of history column `k` times `scale`, x in minutes before `now`, as runs of one line
/// each: a run ends at an absent value (NaN, no sensor) and at a gap in the frames longer than
/// `GAP_FRAMES` (a lost link shows as a break). At most two points per `width` seconds counted
/// from `origin` (the lowest and the highest), so two hours of frames draw as fast as ten
/// minutes.
fn runs(
    h: &VecDeque<Sample>,
    (now, origin): (Instant, Instant),
    k: usize,
    scale: f64,
    width: i64,
) -> Vec<Vec<[f64; 2]>> {
    // Each point with its bucket.
    type Run = Vec<(i64, [f64; 2])>;
    let (mut out, mut open, mut prev) = (Vec::<Run>::new(), false, None);
    for s in h {
        let gap = prev.is_none_or(|t| s.t.saturating_duration_since(t) > GAP_FRAMES);
        prev = Some(s.t);
        if s.v[k].is_nan() {
            open = false;
            continue;
        }
        if gap || !open {
            out.push(Vec::new());
            open = true;
        }
        let x = -now.saturating_duration_since(s.t).as_secs_f64() / 60.0;
        let bucket = secs(origin, s.t).div_euclid(width.max(1));
        out.last_mut().expect("a run").push((bucket, [x, f64::from(s.v[k]) * scale]));
    }
    out.iter().map(|r| thin(r)).collect()
}

/// The lowest and the highest point of each bucket of run `r`, in time order.
fn thin(r: &[(i64, [f64; 2])]) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for chunk in r.chunk_by(|a, b| a.0 == b.0) {
        let (mut lo, mut hi) = (0, 0);
        for (n, (_, q)) in chunk.iter().enumerate() {
            if q[1] < chunk[lo].1[1] {
                lo = n;
            }
            if q[1] > chunk[hi].1[1] {
                hi = n;
            }
        }
        out.push(chunk[lo.min(hi)].1);
        if lo != hi {
            out.push(chunk[lo.max(hi)].1);
        }
    }
    out
}

/// The y range of a plot of values `v`: at least `span` wide (a flat reading stays readable),
/// holding zero if `zero`, inside `bounds` (a spread is never below 0, a SOC never above
/// 100 %), with a margin; None without a value.
fn y_range(v: &[f64], span: f64, zero: bool, (floor, cap): (f64, f64)) -> Option<(f64, f64)> {
    let finite = v.iter().copied().filter(|x| x.is_finite());
    let (mut lo, mut hi) = finite.fold(None, |r: Option<(f64, f64)>, x| {
        Some(r.map_or((x, x), |(a, b)| (a.min(x), b.max(x))))
    })?;
    if zero {
        (lo, hi) = (lo.min(0.0), hi.max(0.0));
    }
    let pad = ((span - (hi - lo)) / 2.0).max(0.0);
    (lo, hi) = (lo - pad, hi + pad);
    if lo < floor {
        (lo, hi) = (floor, hi + floor - lo);
    }
    if hi > cap {
        (lo, hi) = (lo - (hi - cap), cap);
    }
    let m = (hi - lo) * MARGIN;
    Some((lo - m, hi + m))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recording's usual failures in both languages; any other stays in the system's words.
    #[test]
    fn a_recording_error_in_words() {
        use io::ErrorKind as K;
        for (kind, en, uk) in [
            (K::StorageFull, "there is no space left on the disk.", "на диску немає місця."),
            (K::QuotaExceeded, "there is no space left on the disk.", "на диску немає місця."),
            (K::PermissionDenied, "no permission to write there.", "немає прав на запис туди."),
            (K::ReadOnlyFilesystem, "the disk is read only.", "диск лише для читання."),
            (K::NotFound, "there is no such folder.", "такої теки немає."),
        ] {
            let said = (refused(Lang::En, kind), refused(Lang::Uk, kind));
            assert_eq!(said, (Some(en), Some(uk)), "{kind:?}");
        }
        assert_eq!(refused(Lang::Uk, K::Other), None);
    }
    use std::time::Duration;

    /// Samples whose column 0 is `v[n]`, `at[n]` seconds before `now`.
    fn history(now: Instant, v: &[f32], at: &[u64]) -> VecDeque<Sample> {
        let s = |(&x, &t): (&f32, &u64)| Sample { t: now - Duration::from_secs(t), v: [x; 8] };
        v.iter().zip(at).map(s).collect()
    }

    /// The axes' numbers are never faded: egui_plot's own fade takes them below the contrast of
    /// small text (#41; the colours themselves: `theme`'s test).
    #[cfg(debug_assertions)]
    #[test]
    fn no_text_of_the_charts_is_faded() {
        use crate::gui::testing::*;
        fn faded(s: &egui::Shape, out: &mut (usize, Vec<String>)) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| faded(s, out)),
                egui::Shape::Text(t) => {
                    out.0 += 1;
                    let pale = |c: Color32| c != Color32::PLACEHOLDER && c.a() < 255;
                    if t.galley.job.sections.iter().any(|x| pale(x.format.color)) {
                        out.1.push(t.galley.text().to_string());
                    }
                }
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        crate::gui::theme::setup_fonts(&ctx);
        let mut app = App::with(Lang::En, Page::Charts, demo_hub(), Some(0));
        app.hub.devices[0].history = crate::gui::shots::demo_history(Instant::now());
        let mut frame = eframe::Frame::_new_kittest();
        let screen = Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 860.0)));
        let mut got = (0, Vec::new());
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: screen, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear(); // no painter takes them
            got = (0, Vec::new());
            out.shapes.iter().for_each(|s| faded(&s.shape, &mut got));
        }
        assert!(got.0 > 20, "the charts are drawn: {} texts", got.0);
        assert!(got.1.is_empty(), "faded: {:?}", got.1);
    }

    /// A line breaks where a value is absent (NaN, no sensor) and at a gap in the frames (a lost
    /// link), never drawn across either; x is minutes before now.
    #[test]
    fn runs_break_at_absent_values_and_gaps() {
        let now = Instant::now() + Duration::from_secs(3600);
        let nan = f32::NAN;
        let v = [1.0, 2.0, 3.0, nan, 4.0, 5.0, 6.0, nan, nan];
        let at = [300, 299, 298, 297, 296, 295, 240, 239, 238];
        let r = runs(&history(now, &v, &at), (now, now), 0, 1000.0, 1);
        let lens: Vec<usize> = r.iter().map(Vec::len).collect();
        assert_eq!(lens, [3, 2, 1], "{r:?}");
        assert_eq!(r[0][0], [-5.0, 1000.0]);
        assert_eq!(r[2][0], [-4.0, 6000.0]);
        assert!(runs(&history(now, &[nan; 3], &[3, 2, 1]), (now, now), 0, 1.0, 1).is_empty());
        assert!(runs(&VecDeque::new(), (now, now), 0, 1.0, 1).is_empty());
    }

    /// Two hours of frames draw as at most two points per `width` seconds, a lone spike kept;
    /// the buckets count from a fixed origin, so a later repaint keeps the same points.
    #[test]
    fn runs_keep_each_buckets_lowest_and_highest() {
        let now = Instant::now() + Duration::from_secs(3 * 3600);
        let origin = now - Duration::from_millis(7_654_321);
        let at: Vec<u64> = (0..7200).rev().collect();
        let mut v: Vec<f32> = (0..7200).map(|k| (k as f32 / 7.0).sin()).collect();
        v[3600] = 99.0;
        v[3601] = -5.0;
        let h = history(now, &v, &at);
        let r = runs(&h, (now, origin), 0, 1.0, 12);
        assert_eq!(r.len(), 1);
        assert!(r[0].len() <= 2 * 601, "{}", r[0].len());
        let ys: Vec<f64> = r[0].iter().map(|p| p[1]).collect();
        assert!(ys.contains(&99.0) && ys.contains(&-5.0), "the spike kept");
        assert!(r[0].windows(2).all(|w| w[0][0] <= w[1][0]), "in time order");
        for later in [300, 700, 4500] {
            let then = now + Duration::from_millis(later);
            let again = runs(&h, (then, origin), 0, 1.0, 12);
            let again: Vec<f64> = again[0].iter().map(|p| p[1]).collect();
            assert_eq!(again, ys, "{later} ms later: the same points");
        }
        assert_eq!(file_name(1_797_760_633), "jkpulse-2026-12-20-095713.csv");
    }

    /// A flat reading still gets a readable range: the plot's least span around it, inside its
    /// bounds (a spread is never below 0, a SOC never above 100 %); a range that must hold zero
    /// (current) holds it.
    #[test]
    fn y_range_has_a_least_span() {
        let near = |r: Option<(f64, f64)>, lo: f64, hi: f64| {
            let (a, b) = r.expect("a range");
            let m = (hi - lo) * MARGIN;
            assert!((a - (lo - m)).abs() < 1e-9 && (b - (hi + m)).abs() < 1e-9, "{a}…{b}");
        };
        let any = (f64::NEG_INFINITY, f64::INFINITY);
        near(y_range(&[53.2, 53.2], 0.2, false, any), 53.1, 53.3);
        near(y_range(&[53.0, 54.0], 0.2, false, any), 53.0, 54.0);
        near(y_range(&[2.0, 4.0], 10.0, false, (0.0, f64::INFINITY)), 0.0, 10.0);
        near(y_range(&[98.0], 2.0, false, (0.0, 100.0)), 97.0, 99.0);
        near(y_range(&[100.0], 2.0, false, (0.0, 100.0)), 98.0, 100.0);
        near(y_range(&[0.0, 0.0], 2.0, true, any), -1.0, 1.0);
        near(y_range(&[12.5], 2.0, true, any), 0.0, 12.5);
        near(y_range(&[-20.0, -18.0], 2.0, true, any), -20.0, 0.0);
        near(y_range(&[-0.5], 2.0, false, any), -1.5, 0.5);
        assert_eq!(y_range(&[], 1.0, false, any), None);
        assert_eq!(y_range(&[f64::NAN], 1.0, true, any), None);
    }
}

#[cfg(all(test, debug_assertions))]
mod demo_tests {
    use super::*;
    use crate::gui::testing::*;

    /// A battery without a reading for longer than the two hours of the charts, its history run
    /// empty: the page says that, whatever the link does, and not that readings are to come.
    #[test]
    fn a_history_run_empty_is_told_as_too_old() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let words = [
            (Lang::En, "The last readings are older than the two hours that the charts show.",
                "No readings yet"),
            (Lang::Uk, "Останні дані старіші за дві години, які показують графіки.",
                "Даних ще немає"),
        ];
        let night = Duration::from_secs(8 * 3600);
        let retry_at = Instant::now();
        let lost = LinkState::Lost { reason: "x".into(), retry_at };
        for (lang, old, none) in words {
            let mut app = App::with(lang, Page::Charts, demo_hub(), Some(0));
            app.hub.devices[0].history = demo_history(Instant::now());
            assert!(!drawn(&ctx, &mut app).contains(old), "there is a history");
            app.hub.poll(Instant::now() + night);
            let d = &mut app.hub.devices[0];
            assert!(d.history.is_empty(), "run empty");
            d.telemetry_at = Some(Came::ago(night));
            for state in [lost.clone(), LinkState::Connecting, LinkState::Ready, LinkState::Off] {
                app.hub.devices[0].state = state.clone();
                let all = drawn(&ctx, &mut app);
                assert!(all.lines().any(|t| t == old), "{state:?}: {all}");
                assert!(!all.contains(none), "{state:?}: {all}");
            }
            // None came at all: they are to come.
            let d = &mut app.hub.devices[0];
            (d.state, d.telemetry, d.telemetry_at) = (LinkState::Ready, None, None);
            let all = drawn(&ctx, &mut app);
            assert!(all.contains(none) && !all.contains(old), "{all}");
        }
    }

    /// The Charts page has a plot only of what the device sends: the rest is NaN in the history
    /// (the hub's test `history_has_no_zero_for_what_is_not_sent`).
    #[test]
    fn charts_show_only_what_the_device_sends() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let titles = ["Pack voltage, V", "Current, A (+ charge, − discharge)", "SOC, %",
            "Cell spread, mV", "Temperature, °C"];
        let now = Instant::now();
        for (name, mut hub, h, n) in [
            ("a balancer", balancer_hub(), balancer_history(now), 2),
            ("the usual", demo_hub(), demo_history(now), 5),
        ] {
            hub.devices[0].history = h;
            let mut app = App::with(Lang::En, Page::Charts, hub, Some(0));
            let all = drawn(&ctx, &mut app);
            let got: Vec<_> = titles.iter().filter(|t| all.lines().any(|x| x == **t)).collect();
            assert_eq!(got.len(), n, "{name}: {got:?}");
            assert!(got.contains(&&titles[0]) && got.contains(&&titles[3]), "{name}: {got:?}");
        }
    }

    /// Each chart is told to a screen reader by its last, least and greatest value, from every
    /// reading of the history, and by nothing it does not have.
    #[test]
    fn a_chart_says_its_last_least_and_greatest_value() {
        use egui::accesskit::Role;
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let mut hub = demo_hub();
        let now = Instant::now();
        let v = |volts, amps, delta, t2| [volts, amps, 0.0, 96.0, delta, 21.0, 20.0, t2];
        let rows = [
            v(53.2, -3.5, 0.004, f32::NAN),
            v(53.0, 12.25, 0.009, f32::NAN),
            v(53.1, -1.0, 0.005, f32::NAN),
        ];
        let at = |(k, v)| Sample { t: now - Duration::from_millis(300 - 100 * k as u64), v };
        hub.devices[0].history = rows.into_iter().enumerate().map(at).collect();
        let mut app = App::with(Lang::En, Page::Charts, hub, Some(0));
        let mut told = |lang| {
            app.lang = lang;
            let nodes = tree(&ctx, &mut app).into_iter().filter(|n| n.role() == Role::Image);
            let mut all: Vec<_> = nodes.map(|n| n.label().unwrap_or_default().into()).collect();
            // The tree has no order of its own.
            let at = |t: &String| {
                PANELS.iter().position(|p| t.starts_with(lang.t(p.title.0, p.title.1)))
            };
            all.sort_by_key(at);
            all
        };
        let en: Vec<String> = told(Lang::En);
        assert_eq!(en.len(), 5, "{en:?}");
        assert_eq!(en[0], "Pack voltage, V: last 53.100 V, least 53.000 V, greatest 53.200 V");
        assert!(en[1].ends_with(": last −1.00 A, least −3.50 A, greatest 12.25 A"), "{}", en[1]);
        assert_eq!(en[3], "Cell spread, mV: last 5 mV, least 4 mV, greatest 9 mV");
        let temperatures = "Temperature, °C: T1 last 20.0 °C, least 20.0 °C, greatest 20.0 °C; \
                            MOSFET last 21.0 °C, least 21.0 °C, greatest 21.0 °C";
        assert_eq!(en[4], temperatures, "no T2");
        let uk = told(Lang::Uk);
        let volts = "Напруга батареї, В: останнє 53.100 В, найменше 53.000 В, найбільше 53.200 В";
        assert_eq!(uk[0], volts);
    }

    /// The page's buttons say what they start and stop; the recording's whole path and why Start
    /// is off stand in a line, not on a hover.
    #[test]
    fn the_recording_is_told_in_lines() {
        let ctx = egui::Context::default();
        theme::setup_fonts(&ctx);
        let name = format!("jkpulse-told-{}.csv", std::process::id());
        let file = std::env::temp_dir().join(name);
        for (lang, start, stop, choose) in [
            (Lang::En, "Start: CSV recording", "Stop: CSV recording", "Choose the file in"),
            (Lang::Uk, "Почати: запис у CSV", "Зупинити: запис у CSV", "Виберіть файл у"),
        ] {
            let _ = std::fs::remove_file(&file);
            let mut app = App::with(lang, Page::Charts, demo_hub(), Some(0));
            app.hub.devices[0].history = demo_history(Instant::now());
            each_control_has_its_name(&ctx, &mut app, "Charts");
            assert!(controls(&tree(&ctx, &mut app)).iter().any(|n| n == start));
            assert!(!drawn(&ctx, &mut app).contains(choose));
            app.save = Some((0, channel().1, Instant::now()));
            assert!(drawn(&ctx, &mut app).contains(choose));
            app.save = None;
            app.hub.record(0, Some(&file)).expect("a new file");
            each_control_has_its_name(&ctx, &mut app, "Charts");
            assert!(controls(&tree(&ctx, &mut app)).iter().any(|n| n == stop));
            // A long path wraps: its line breaks are not a part of it.
            let all = drawn(&ctx, &mut app);
            assert!(all.contains(&file.display().to_string()), "{all}");
            let _ = app.hub.record(0, None);
        }
        let _ = std::fs::remove_file(&file);
    }
}
