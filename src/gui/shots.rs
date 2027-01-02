//! Debug builds only: the demo data (devices made from the test vectors) and the pictures
//! of `JKPULSE_SHOTS`.

use super::*;
use jkpulse::hub::Came;

/// The V19.30 test vectors (dummy name and passcodes).
pub(super) const INFO: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-info.bin");
pub(super) const SETTINGS: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-settings.bin");
pub(super) const TELEMETRY: &[u8; 300] = include_bytes!("../../tests/vectors/v19.30-telemetry.bin");

/// The demo device as the scan saw it: the test vectors' dummy name.
pub(super) fn demo_found() -> jkpulse::bt::Found {
    use jkpulse::fields::{Value, field};
    let name = match field("bt_name").map(|f| f.read(INFO)) {
        Some(Value::Text(t)) => t,
        _ => "JK-TEST".into(),
    };
    jkpulse::bt::Found { name, id: "demo".into(), rssi: Some(-85), random: false }
}

/// One Ready device whose frames are the test vectors, no thread: what `JKPULSE_SHOTS` shows.
pub(super) fn demo_hub() -> Hub {
    Hub::demo(demo_found(), (*SETTINGS).into(), (*TELEMETRY).into(), (*INFO).into())
}

/// A Ready device of the raw frames `tests/vectors/<name>-….bin` (dummies for every identifier),
/// told, translated and locked as a real one: an older BMS, or an older firmware.
macro_rules! vector_hub {
    ($name:literal) => {{
        macro_rules! raw {
            ($kind:literal) => {{
                const F: &[u8; 300] =
                    include_bytes!(concat!("../../tests/vectors/", $name, "-", $kind, ".bin"));
                (*F).into()
            }};
        }
        Hub::demo(demo_found(), raw!("settings"), raw!("telemetry"), raw!("info"))
    }};
}
#[cfg(test)]
pub(super) use vector_hub;

/// A Ready device whose protocol is not known: the vectors with a protocol number (byte 298) no
/// BMS seen has.
pub(super) fn unknown_hub() -> Hub {
    let mut info = *INFO;
    info[298] = 3;
    info[299] = jkpulse::frame::sum8(&info[..299]);
    Hub::demo(demo_found(), (*SETTINGS).into(), (*TELEMETRY).into(), info.into())
}

/// The demo hub with its balancer switched off (`balancer_enable` 0) and at rest.
pub(super) fn balancer_off_hub() -> Hub {
    let mut s = *SETTINGS;
    poke(&mut s, "balancer_enable", &0u32.to_le_bytes());
    Hub::demo(demo_found(), s.into(), (*TELEMETRY).into(), (*INFO).into())
}

/// A Ready JK04 balancer at work: the 8.0 vectors, 11 mV apart, the highest cell discharged at
/// 2.6 A. That capture has no info frame: the 3.3 one with the model and firmware of the 8.0.
pub(super) fn balancer_hub() -> Hub {
    balancer_doing(2, true)
}

/// `balancer_hub` with the balancer's state byte `state`, as a JK04 numbers it (1 charges a
/// cell, 2 discharges one), and its switch `on` or off.
pub(super) fn balancer_doing(state: u8, on: bool) -> Hub {
    const S: &[u8; 300] = include_bytes!("../../tests/vectors/jk04-8.0-settings.bin");
    const T: &[u8; 300] = include_bytes!("../../tests/vectors/jk04-8.0-telemetry.bin");
    let (mut s, mut t) = (*S, *T);
    let mut info = *include_bytes!("../../tests/vectors/jk04-3.3-info.bin");
    (s[114], t[220]) = (on as u8, state);
    if state == 0 {
        t[222..226].fill(0); // at rest: no current
    }
    poke(&mut info, "model", b"JK-B5A24S");
    poke(&mut info, "firmware_version", b"8.0.3M\0\0");
    for f in [&mut s, &mut t, &mut info] {
        f[299] = jkpulse::frame::sum8(&f[..299]);
    }
    Hub::demo(demo_found(), s.into(), t.into(), info.into())
}

/// Another BMS a search finds (a dummy name and id).
pub(super) fn other_found() -> jkpulse::bt::Found {
    let (name, id) = ("JK-TEST-2".into(), "demo-2".into());
    jkpulse::bt::Found { name, id, rssi: Some(-72), random: false }
}

/// The demo hub with a second Ready device (`other_found`, the same frames) in slot 1.
pub(super) fn demo_hub2() -> Hub {
    let mut hub = demo_hub();
    let (s, t, i) = ((*SETTINGS).into(), (*TELEMETRY).into(), (*INFO).into());
    hub.devices.append(&mut Hub::demo(other_found(), s, t, i).devices);
    hub
}

/// Ten minutes of history up to `now`, a sample a second: five minutes charging at about 12 A,
/// then discharging at about 20 A, the voltage and SOC following; the link lost for 30 s.
pub(super) fn demo_history(now: Instant) -> std::collections::VecDeque<jkpulse::hub::Sample> {
    let sample = |k: u64| {
        let t = now.checked_sub(Duration::from_secs(600 - k))?;
        let (x, w) = (k as f32, (k as f32 / 23.0).sin());
        let (i, v) = match k < 300 {
            true => (12.5 + 1.2 * (x / 9.0).sin(), 53.20 + 0.0006 * x + 0.01 * w),
            false => (-20.0 + 1.5 * (x / 7.0).sin(), 53.38 - 0.0012 * (x - 300.0) + 0.01 * w),
        };
        let soc = match k < 300 {
            true => 96.0 + (x / 300.0).floor(),
            false => 97.0 - ((x - 300.0) / 200.0).floor(),
        };
        let spread = 0.004 + 0.002 * w + if k < 300 { 0.0 } else { 0.002 };
        let (t1, t2, mos) = (20.0 + x / 400.0, 19.6 + x / 600.0 + 0.1 * w, 21.0 + x / 200.0);
        Some(jkpulse::hub::Sample { t, v: [v, i, v * i, soc, spread, mos, t1, t2] })
    };
    (0..600).filter(|k| !(200..230).contains(k)).filter_map(sample).collect()
}

/// `demo_history` as a balancer has it (`Device::keep`): the pack voltage and the difference of
/// the cells, which ends near the vector's 11 mV; NaN for what a JK04 does not send.
pub(super) fn balancer_history(now: Instant) -> std::collections::VecDeque<jkpulse::hub::Sample> {
    let mut h = demo_history(now);
    for s in &mut h {
        for (v, k) in s.v.iter_mut().zip(jkpulse::hub::HISTORY_KEYS) {
            match k {
                "pack_voltage" => {}
                "cell_delta" => *v += 0.0035,
                _ => *v = f32::NAN,
            }
        }
    }
    h
}

/// A search's state as a shot shows it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Scan {
    Idle,
    /// 4 s in, one BMS heard so far.
    Running,
    /// Three BMSes, the demo device first.
    Found,
    /// The same three, the last without a name.
    Nameless,
    /// Nothing found.
    Nothing,
    /// No adapter.
    Failed,
}

impl Scan {
    pub(super) fn search(self) -> devices::Search {
        use devices::Search;
        let third = jkpulse::bt::Found {
            name: "JK-TEST-3".into(),
            id: "demo-3".into(),
            rssi: Some(-91),
            random: false,
        };
        let mut near = vec![demo_found(), other_found(), third];
        if self == Scan::Nameless {
            near[2].name.clear();
        }
        let now = Instant::now();
        match self {
            Scan::Idle => Search::Idle,
            Scan::Running => Search::Running {
                rx: std::sync::mpsc::channel().1,
                stop: Arc::default(),
                since: now.checked_sub(Duration::from_secs(4)).unwrap_or(now),
                heard: near[..1].to_vec(),
            },
            Scan::Found | Scan::Nameless => Search::Done(Ok(near)),
            Scan::Nothing => Search::Done(Ok(vec![])),
            Scan::Failed => Search::Done(Err(io::Error::other("no Bluetooth adapter"))),
        }
    }
}

/// `key`'s bytes of a frame replaced by `le`.
pub(super) fn poke(f: &mut [u8; 300], key: &str, le: &[u8]) {
    let k = jkpulse::fields::field(key).unwrap_or_else(|| panic!("no field {key}"));
    let b = jkpulse::fields::byte(k.block, k.addr);
    f[b..b + le.len()].copy_from_slice(le);
}

/// The telemetry vector charging, with no fault (the README's pictures, `tools/readme`): 12.5 A
/// in absorption, the highest cell (#8) balanced at 420 mA; no alarm, every sensor present.
pub(super) fn showcase_telemetry() -> [u8; 300] {
    let mut t = *TELEMETRY;
    poke(&mut t, "pack_current", &12_500i32.to_le_bytes());
    poke(&mut t, "pack_power", &665_363u32.to_le_bytes());
    poke(&mut t, "charge_stage", &[1]);
    poke(&mut t, "balance_state", &[1]);
    poke(&mut t, "balance_current", &420i16.to_le_bytes());
    t
}

/// The telemetry vector with the states it does not show (its type byte kept): the showcase's
/// charge and balancing, and cell 3's lead alarm at 180 mΩ, alarm bits 0 (a fault: the balance
/// wire) and 4 (a state: fully charged, its countdown at 30 s), three bits of user alarm word 2
/// (a bitmask row that wraps), the discharge MOSFET closed and sensor T3 absent.
pub(super) fn busy_telemetry() -> [u8; 300] {
    let mut t = showcase_telemetry();
    poke(&mut t, "user_alarms_2", &(1u16 << 3 | 1 << 8 | 1 << 12).to_le_bytes());
    poke(&mut t, "discharge_mos_on", &[0]);
    poke(&mut t, "temperature_3", &(-2000i16).to_le_bytes());
    poke(&mut t, "lead_resistance_alarms", &(1u32 << 2).to_le_bytes());
    poke(&mut t, "lead_resistance_03", &180u16.to_le_bytes());
    poke(&mut t, "alarms", &(1u32 | 1 << 4).to_le_bytes());
    poke(&mut t, "ovp_release", &30u16.to_le_bytes());
    t
}

/// The telemetry vector discharging at 20 A with the pre-discharge on (the shots show it as
/// data 42 s old, the link lost).
pub(super) fn drain_telemetry() -> [u8; 300] {
    let mut t = *TELEMETRY;
    poke(&mut t, "pack_current", &(-20_000i32).to_le_bytes());
    poke(&mut t, "pack_power", &1_064_580u32.to_le_bytes());
    poke(&mut t, "precharge_on", &[1]);
    t
}

/// The info vector with an empty command map (0x1490–0x14AF): no code listed.
pub(super) fn unlisted_info() -> [u8; 300] {
    let mut i = *INFO;
    let at = jkpulse::fields::byte(jkpulse::fields::Block::Info, 0x1490);
    i[at..at + 32].fill(0);
    i
}

/// What a shot's device sends.
#[derive(Clone, Copy, PartialEq)]
enum Data {
    /// The telemetry vector.
    Vector,
    /// `busy_telemetry`.
    Busy,
    /// `showcase_telemetry`.
    Showcase,
    /// `drain_telemetry` 42 s old and settings 5 min old, the link lost.
    Stale,
    /// The same telemetry, the link up and nothing newer come (`stale-up-…`).
    Waiting,
    /// A device that is off and sent nothing (`stale-none-…`).
    Nothing,
    /// A battery of an earlier run that cannot be reached (`unreached-…`): it sent nothing.
    Unreached,
    /// The link lost 8 hours ago: the history has run empty (`night-…`).
    Night,
    /// Two batteries of an earlier run (`remembered-…`), as the hub has them after a start.
    Remembered,
    /// The telemetry vector with the emergency start running, 754 s left; it came after the last
    /// answer.
    Emergency,
    /// The telemetry vector; the last request that ended is a read-back.
    Unread,
    /// An older BMS (`old24-…`): every frame of the JK02_24S 10.07 vectors.
    Older,
    /// A BMS of an unknown protocol (`unknown-…`, `unknown_hub`).
    Unknown,
    /// A JK04 balancer (`jk04-…`, `balancer_hub`).
    Balancer,
    /// A BMS with its balancer switched off (`off-…`, `balancer_off_hub`).
    Off,
    /// A JK04 balancer switched off (`jk04-off-…`).
    BalancerOff,
}

/// One screenshot of `JKPULSE_SHOTS`.
struct Shot {
    name: String,
    page: Page,
    theme: egui::Theme,
    lang: Lang,
    /// False: no device chosen.
    device: bool,
    data: Data,
    /// Where the page is scrolled to: its top, middle or end (the Status page's alarms).
    at: Align,
    /// 900 × 600, the minimum size: these come last, the window stays small.
    small: bool,
    /// The Settings page's edit (its group shown).
    edit: Option<Edit>,
    /// The Settings group shown; without one, the edit's.
    group: Option<&'static str>,
    /// Drawn as maximized (the restore button, no border).
    max: bool,
    /// The device chip's widest case: a 16-character dummy name at -100 dBm.
    long_name: bool,
    /// 1600 × 900 (a screen may clamp it): the name has room to spare.
    wide: bool,
    /// The info frame's command map empty: every command "not listed by this BMS".
    unlisted: bool,
    /// The devices in the hub: none, the demo device, or it and `other_found` (Ready).
    devices: usize,
    /// Which of them have the busy telemetry's faults (`alarm-…`).
    alarms: [bool; 2],
    /// The Devices page's search.
    scan: Scan,
    /// The demo device records a CSV (into the shots' folder).
    rec: bool,
    /// The help popup of this key open (`help-…`).
    help: Option<&'static str>,
    /// The second device has the first one's name (`twins-…`).
    twins: bool,
    /// A close held for an answer (`closing-…`).
    closing: bool,
    /// A save dialog that never appeared (`no-dialog-…`).
    no_dialog: bool,
    /// The save dialog of a recording is open.
    saving: bool,
    /// The demo device's last failed connect (`connect-…`): a lasting one leaves it off, a
    /// passing one lost, trying again in 9 s.
    connect_error: Option<jkpulse::hub::ConnectError>,
    /// Shift+Tab pressed so many times (`focus-…`): the focus on one of the last things.
    back: u64,
}

/// An edit of `key` on the demo device, `text` typed.
pub(super) fn demo_edit(key: &str, text: &str) -> Edit {
    let f = jkpulse::fields::field(key).unwrap_or_else(|| panic!("no field {key}"));
    let frame = if f.block == jkpulse::fields::Block::Info { INFO } else { SETTINGS };
    let mut e = Edit::new(0, f, &f.read(frame));
    e.text = text.into();
    e
}

/// The command `key` on the demo device, `text` as its value, `typed` as the name, its
/// warnings ticked.
pub(super) fn demo_cmd(key: &str, text: &str, typed: &str) -> Edit {
    let c = jkpulse::fields::command(key).unwrap_or_else(|| panic!("no command {key}"));
    let mut e = Edit::new_command(0, c);
    (e.text, e.typed_name) = (text.into(), typed.into());
    let shown = e.check(&(*SETTINGS).into(), &(*INFO).into(), typed, None).warnings;
    e.understand(true, &shown);
    e
}

/// 5 typed for 5 A in the current calibration, the name typed too, nothing ticked.
pub(super) fn zero_cmd() -> Edit {
    let mut e = demo_cmd("current_calibration", "5", &demo_found().name);
    e.understand(false, &[]);
    e
}

/// The emergency start sent (its name typed), then answered `w`, through `Edit`'s own steps.
pub(super) fn cmd_written(w: Option<jkpulse::hub::WriteState>) -> Edit {
    let mut e = demo_cmd("emergency_on", "", &demo_found().name);
    e.sent(0x6B, None);
    if let Some(w) = w {
        e.on_write(&w);
    }
    e
}

/// The answers a command can get, as the shots show them.
pub(super) fn cmd_stages() -> Vec<(&'static str, Option<jkpulse::hub::WriteState>)> {
    use jkpulse::frame::AckStatus::{Accepted, Other, Unsupported};
    use jkpulse::hub::WriteState::{Answered, Lost, NoAnswer};
    let code = 0x6B;
    vec![
        ("sent", None),
        ("accepted", Some(Answered { code, status: Accepted, certain: true })),
        ("refused", Some(Answered { code, status: Unsupported, certain: true })),
        ("unsure", Some(Answered { code, status: Accepted, certain: false })),
        ("strange", Some(Answered { code, status: Other(3, 7), certain: false })),
        ("noanswer", Some(NoAnswer { code })),
        ("unknown", Some(Lost { code })),
    ]
}

/// A Device page field `key` written as `text`, answered `w` (no read-back yet).
pub(super) fn info_written(key: &str, text: &str, w: Option<jkpulse::hub::WriteState>) -> Edit {
    let mut e = demo_edit(key, text);
    let f = e.field().expect("a field");
    e.sent(f.write.as_ref().map_or(0, |w| w.code), Some(f.read(INFO)));
    if let Some(w) = w {
        e.on_write(&w);
    }
    e
}

/// The balance delta written as 0.011 V (it was 0.010 V), answered `w` and read back as `back`
/// mV, through `Edit`'s own steps.
pub(super) fn written(w: Option<jkpulse::hub::WriteState>, back: Option<u32>) -> Edit {
    let key = "balance_trigger_delta";
    let mut e = demo_edit(key, "0.011");
    let code = e.field().and_then(|f| f.write.as_ref()).map_or(0, |w| w.code);
    e.sent(code, Some(jkpulse::fields::Value::Num(0.010)));
    if let Some(w) = w {
        e.on_write(&w);
    }
    if let Some(mv) = back {
        let mut s = *SETTINGS;
        poke(&mut s, key, &mv.to_le_bytes());
        e.on_frame(&s);
    }
    e
}

/// The stages a write goes through, as the shots show them: name, the answer, the read-back.
pub(super) fn stages() -> Vec<(&'static str, Option<jkpulse::hub::WriteState>, Option<u32>)> {
    use jkpulse::frame::AckStatus::{Accepted, Other, OutOfRange};
    use jkpulse::hub::WriteState::{Answered, Lost, NoAnswer};
    let code = 0x06;
    let ok = Some(Answered { code, status: Accepted, certain: true });
    let refused = Some(Answered { code, status: OutOfRange, certain: true });
    let strange = Some(Answered { code, status: Other(3, 7), certain: false });
    vec![
        ("sent", None, None),
        ("accepted", ok, None),
        ("done", ok, Some(11)),
        ("differs", ok, Some(10)),
        ("refused", refused, None),
        ("refused-done", refused, Some(10)),
        ("unsure", Some(Answered { code, status: OutOfRange, certain: false }), None),
        ("unsure-done", Some(Answered { code, status: OutOfRange, certain: false }), Some(11)),
        ("strange", strange, None),
        ("strange-done", strange, Some(11)),
        ("noanswer", Some(NoAnswer { code }), None),
        ("unknown", Some(Lost { code }), None),
    ]
}

/// Every page in light and dark and both languages (`<page>-<theme>-<lang>`); the bar with no
/// device (`empty-…`); the busy telemetry on the three readout pages (`busy-…`); the stale
/// discharging one, the link lost (`stale-…`) or up (`stale-up-…`, the page scrolled to its end),
/// and a device that is off and sent nothing (`stale-none-…`), at both sizes; a battery of an
/// earlier run that cannot be reached (`unreached-…`) and the charts after a night without a
/// link (`night-…`), at both sizes; the marks of two
/// batteries' faults (`alarm-…`), at both sizes; the batteries of an earlier run
/// (`remembered-…`), at both sizes; the reasons in a line (`lost-…`, `connect-other-…`, `rec-…`,
/// `result-…`, `held-…`, `saving-…`), at both sizes; the Settings page
/// with the mock-up's RCV edit (`edit-…`), a
/// Service field's (`named-…`) and each stage of a write (`stage-<stage>-…`); the Device page
/// with a passcode's edit (`pass-…`, never shown), the Bluetooth name's (`btname-…`, also its
/// link lost: `btname-unknown-…`), the date's (`made-…`) and the clock's Sync (`sync-…`); the
/// Service page with the name typed wrong or right (`svc-wrong-…`, `svc-right-…`), the tick not
/// given (`svc-unticked-…`), a value it cannot take (`svc-value-…`), one that sets the current's
/// zero point under load (`svc-zero-…`, `min-svc-zero-…`) and each answer of a
/// command (`svc-<stage>-…`); every Settings group (`group-…`), a switch's and lists' edits
/// (`switch-…`, `list-…`) and the Status page's middle (`words-…`), the values in words; the
/// window drawn as maximized (`max-…`); the README's pictures, with the showcase telemetry
/// (`show-…`); most pages at the minimum size (`min-…`, the Status page also at its middle and
/// end, the top bar also dark, the Device and Service pages also with an edit, the Settings
/// page's Data group and a protocol's list); a help popup open on the Settings, Status and
/// Service pages (`help-…`), a protocol's and the emergency duration's (`help-protocol-…`,
/// `help-duration-…`); an older BMS on every page that shows it (`old24-…`), one of an unknown
/// protocol (`unknown-…`), a balancer (`jk04-…`), and a balancer switched off (`off-…`,
/// `jk04-off-…`), at both sizes.
fn shot_list() -> Vec<Shot> {
    use egui::Theme::{Dark, Light};
    use Data::{Busy, Nothing, Stale, Vector, Waiting};
    let shot = |prefix: &str, page: Page, theme, lang, data, at, small| {
        let t = if theme == Light { "light" } else { "dark" };
        let l = if lang == Lang::Uk { "uk" } else { "en" };
        let pg = page.title(Lang::En).to_lowercase();
        let name = format!("{prefix}{pg}-{t}-{l}");
        let (device, edit, max, long_name, wide) = (true, None, false, false, false);
        Shot {
            name,
            page,
            theme,
            lang,
            device,
            data,
            at,
            small,
            edit,
            group: None,
            max,
            long_name,
            wide,
            unlisted: false,
            devices: 1,
            alarms: [false; 2],
            scan: Scan::Idle,
            rec: false,
            help: None,
            twins: false,
            closing: false,
            no_dialog: false,
            saving: false,
            connect_error: None,
            back: 0,
        }
    };
    let mut v = Vec::new();
    for theme in [Light, Dark] {
        for lang in [Lang::Uk, Lang::En] {
            for page in Page::ALL {
                v.push(shot("", page, theme, lang, Vector, Align::Min, false));
            }
        }
    }
    let empty = shot("empty-", Page::Overview, Light, Lang::Uk, Vector, Align::Min, false);
    v.push(Shot { device: false, ..empty });
    let readouts = [Page::Overview, Page::Status];
    // The widest chip, in the widest bar (Ukrainian): the tabs must stay on one row.
    let long = shot("long-name-", Page::Overview, Light, Lang::Uk, Busy, Align::Min, false);
    v.push(Shot { long_name: true, ..long });
    for theme in [Light, Dark] {
        for lang in [Lang::Uk, Lang::En] {
            for page in readouts {
                v.push(shot("busy-", page, theme, lang, Busy, Align::Min, false));
            }
        }
    }
    let stale = |v: &mut Vec<Shot>, small| {
        for theme in [Light, Dark] {
            for lang in [Lang::Uk, Lang::En] {
                let mut add = |prefix: &str, page, data, at| {
                    let prefix = format!("{}{prefix}", if small { "min-" } else { "" });
                    v.push(shot(&prefix, page, theme, lang, data, at, small));
                };
                for page in [Page::Overview, Page::Settings, Page::Device] {
                    add("stale-", page, Stale, Align::Min);
                }
                add("stale-up-", Page::Status, Waiting, Align::Max);
                add("stale-none-", Page::Overview, Nothing, Align::Min);
                for page in [Page::Overview, Page::Devices] {
                    add("unreached-", page, Data::Unreached, Align::Min);
                }
                add("night-", Page::Charts, Data::Night, Align::Min);
            }
        }
    };
    stale(&mut v, false);
    // A fault of the second battery on the Devices page, of both on the Overview: their marks.
    let alarm = |v: &mut Vec<Shot>, small| {
        for (theme, lang) in [Light, Dark].into_iter().flat_map(|t| [(t, Lang::Uk), (t, Lang::En)])
        {
            for (page, first) in [(Page::Overview, true), (Page::Devices, false)] {
                let prefix = if small { "min-alarm-" } else { "alarm-" };
                let s = shot(prefix, page, theme, lang, Vector, Align::Min, small);
                v.push(Shot { devices: 2, scan: Scan::Found, alarms: [first, true], ..s });
            }
        }
    };
    alarm(&mut v, false);
    // The Devices page after a start: the batteries used before, nothing searched for yet.
    let remembered = |v: &mut Vec<Shot>, small| {
        for (theme, lang) in [Light, Dark].into_iter().flat_map(|t| [(t, Lang::Uk), (t, Lang::En)])
        {
            let prefix = if small { "min-remembered-" } else { "remembered-" };
            let data = Data::Remembered;
            let s = shot(prefix, Page::Devices, theme, lang, data, Align::Min, small);
            v.push(Shot { device: false, ..s });
        }
    };
    remembered(&mut v, false);
    let settings = |prefix: &str, theme, lang, e| {
        let s = shot(prefix, Page::Settings, theme, lang, Vector, Align::Min, false);
        Shot { edit: Some(e), ..s }
    };
    for (theme, lang) in [(Light, Lang::Uk), (Light, Lang::En), (Dark, Lang::Uk)] {
        v.push(settings("edit-", theme, lang, demo_edit("cell_rcv", "3.620")));
    }
    let mut ticked = demo_edit("cell_rcv", "3.620");
    let shown = ticked.check(&(*SETTINGS).into(), &(*INFO).into(), "", None).warnings;
    ticked.understand(true, &shown);
    v.push(settings("ticked-", Dark, Lang::En, ticked));
    for lang in [Lang::Uk, Lang::En] {
        let named = settings("named-", Light, lang, demo_edit("emergency_duration", "10"));
        v.push(Shot { at: Align::Max, ..named }); // the group's last row
        v.push(settings("bad-", Light, lang, demo_edit("balance_trigger_delta", "0.0115")));
        for (name, w, back) in stages() {
            v.push(settings(&format!("stage-{name}-"), Light, lang, written(w, back)));
        }
        let ok = stages().into_iter().find(|s| s.0 == "accepted").and_then(|s| s.1);
        let s = settings("stage-unread-", Light, lang, written(ok, None));
        v.push(Shot { data: Data::Unread, ..s });
    }
    // Every Settings group, its values in words (`group-<group>-…`); a switch's edit (On / Off
    // to choose: `switch-…`, a Careful one ticked: `switch-ticked-…`) and lists' (`list-…`: the
    // first serial port's protocols as this BMS allows them, the second's 21 that it allows
    // alone, the buzzer's sources).
    for lang in [Lang::Uk, Lang::En] {
        for g in settings::groups() {
            let slug = format!("group-{}-", g.to_lowercase().replace(' ', "-"));
            let s = shot(&slug, Page::Settings, Light, lang, Vector, Align::Min, false);
            v.push(Shot { group: Some(g), ..s });
        }
        v.push(settings("switch-", Light, lang, demo_edit("heating", "1")));
        let mut mos = demo_edit("charge_mos_enable", "0");
        let shown = mos.check(&(*SETTINGS).into(), &(*INFO).into(), "", None).warnings;
        mos.understand(true, &shown);
        v.push(settings("switch-ticked-", Light, lang, mos));
        // The value chosen: another protocol, the one read (21), another source.
        for (key, text, at) in [
            ("uart1_protocol", "4", Align::Max),
            ("uart2_protocol", "21", Align::Max),
            ("buzzer_source", "4", Align::Min),
        ] {
            let s = settings(&format!("list-{key}-"), Light, lang, demo_edit(key, text));
            v.push(Shot { at, ..s });
        }
    }
    v.push(settings("list-uart1_protocol-", Dark, Lang::Uk, demo_edit("uart1_protocol", "4")));
    for lang in [Lang::Uk, Lang::En] {
        // The Status page's middle: the alarms, the sensors present, the 0/1 flags in words.
        v.push(shot("words-", Page::Status, Light, lang, Busy, Align::Center, false));
    }
    // The Device and Service pages: edits, the Service confirmation, the answers. Passcodes are
    // never shown (no shot presses Show): the input is a password field.
    let on = |prefix: &str, page, theme, lang, e, small| {
        let s = shot(prefix, page, theme, lang, Vector, Align::Min, small);
        Shot { edit: Some(e), ..s }
    };
    let name = demo_found().name;
    for (theme, lang) in [(Light, Lang::Uk), (Light, Lang::En), (Dark, Lang::Uk)] {
        v.push(on("pass-", Page::Device, theme, lang, demo_edit("bt_passcode", "123456"), false));
    }
    for lang in [Lang::Uk, Lang::En] {
        let (dev, svc) = (Page::Device, Page::Service);
        v.push(on("btname-", dev, Light, lang, demo_edit("bt_name", "JK-NEW"), false));
        v.push(on("made-", dev, Light, lang, demo_edit("manufacturing_date", "261220"), false));
        v.push(on("sync-", dev, Light, lang, demo_cmd("clock", "", &name), false));
        let lost = Some(jkpulse::hub::WriteState::Lost { code: 0x9B });
        let unknown = info_written("bt_name", "JK-NEW", lost);
        v.push(on("btname-unknown-", dev, Light, lang, unknown, false));
        v.push(on("svc-wrong-", svc, Light, lang, demo_cmd("restart", "", "JK-TES"), false));
        v.push(on("svc-right-", svc, Light, lang, demo_cmd("restart", "", &name), false));
        let mut unticked = demo_cmd("restart", "", &name);
        unticked.understand(false, &[]);
        v.push(on("svc-unticked-", svc, Light, lang, unticked, false));
        let bad = demo_cmd("soc_calibration", "50.5", "");
        let value = on("svc-value-", svc, Light, lang, bad, false);
        v.push(Shot { at: Align::Max, ..value });
        for (stage, w) in cmd_stages() {
            v.push(on(&format!("svc-{stage}-"), svc, Light, lang, cmd_written(w), false));
            // Its link still lost; a fresh reading since.
            let after = |name, data| {
                Shot { data, ..on(name, svc, Light, lang, cmd_written(w), false) }
            };
            match stage {
                "unknown" => v.push(after("svc-lost-", Data::Stale)),
                "accepted" => v.push(after("svc-told-", Data::Emergency)),
                _ => {}
            }
        }
    }
    v.push(on("svc-right-", Page::Service, Dark, Lang::En, demo_cmd("restart", "", &name), false));
    for lang in [Lang::Uk, Lang::En] {
        // 0x6B may toggle: Off only while it runs, On only while it does not (the shots above).
        v.push(shot("emergency-", Page::Service, Light, lang, Data::Emergency, Align::Min, false));
        let calib = demo_cmd("voltage_calibration", "53300", &name);
        let s = on("calib-", Page::Service, Light, lang, calib, false);
        v.push(Shot { at: Align::Center, ..s });
        // 5 typed for amperes while 12.5 A flows: the zero point's warning, not ticked.
        for theme in [Light, Dark] {
            let s = on("svc-zero-", Page::Service, theme, lang, zero_cmd(), false);
            v.push(Shot { data: Data::Showcase, at: Align::Center, ..s });
        }
    }
    // The Devices page: nothing connected, a search running, what it found, two devices (the
    // first recording), nothing found, a failed search.
    for theme in [Light, Dark] {
        for lang in [Lang::Uk, Lang::En] {
            let dev = |prefix: &str, devices, scan| {
                let s = shot(prefix, Page::Devices, theme, lang, Vector, Align::Min, false);
                Shot { devices, scan, device: devices > 0, rec: devices == 2, ..s }
            };
            v.push(dev("empty-", 0, Scan::Idle));
            v.push(dev("searching-", 0, Scan::Running));
            v.push(dev("found-", 1, Scan::Found));
            v.push(dev("nameless-", 1, Scan::Nameless));
            v.push(dev("two-", 2, Scan::Found));
            v.push(dev("nothing-", 0, Scan::Nothing));
            v.push(dev("failed-", 0, Scan::Failed));
        }
    }
    for lang in [Lang::Uk, Lang::En] {
        // Two batteries of one name, told apart (the bar and the rows); a close held for the
        // answer to a write; a save dialog that never appeared.
        let twins = shot("twins-", Page::Devices, Light, lang, Vector, Align::Min, false);
        v.push(Shot { devices: 2, scan: Scan::Found, twins: true, ..twins });
        let mut sent = demo_edit("balance_trigger_delta", "0.011");
        sent.sent(0x06, Some(jkpulse::fields::Value::Num(0.010)));
        let closing = settings("closing-", Light, lang, sent);
        v.push(Shot { closing: true, ..closing });
        let none = shot("no-dialog-", Page::Charts, Light, lang, Vector, Align::Min, false);
        v.push(Shot { no_dialog: true, ..none });
        // The lists without their empty slots: the fourth serial port (no bitmap) and CAN.
        for key in ["uart4_protocol", "can_protocol"] {
            let s = settings(&format!("list-{key}-"), Light, lang, demo_edit(key, "1"));
            v.push(Shot { at: Align::Max, ..s });
        }
    }
    // What stands in a line of its own, not on a hover: why the link is lost (the widest row too:
    // a long name, faults, recording; the other device off), the details of a failed connect, the
    // file of a recording, why the buttons beside a sent write wait, on its page and on another.
    let other = jkpulse::hub::ConnectError {
        reason: "discovery: service FFE0 has no characteristic FFE1".into(),
        lasting: true,
    };
    for (small, min) in [(false, ""), (true, "min-")] {
        for (theme, lang) in [Light, Dark].into_iter().flat_map(|t| [(t, Lang::Uk), (t, Lang::En)])
        {
            let on = |prefix: &str, page, data| {
                shot(&format!("{min}{prefix}"), page, theme, lang, data, Align::Min, small)
            };
            let lost = on("lost-", Page::Devices, Stale);
            let lost = Shot { devices: 2, alarms: [true, false], scan: Scan::Found, ..lost };
            v.push(Shot { rec: true, long_name: true, ..lost });
            let failed = on("connect-other-", Page::Devices, Vector);
            v.push(Shot { scan: Scan::Found, connect_error: Some(other.clone()), ..failed });
            v.push(Shot { rec: true, ..on("rec-", Page::Charts, Vector) });
            let done = || {
                let (_, w, back) = stages().into_iter().find(|s| s.0 == "done").expect("a stage");
                Some(written(w, back))
            };
            v.push(Shot { edit: done(), ..on("result-", Page::Settings, Vector) });
            for page in [Page::Service, Page::Device] {
                v.push(Shot { edit: done(), ..on("held-", page, Vector) });
            }
            let other = on("held-", Page::Settings, Vector);
            v.push(Shot { edit: done(), group: Some("Voltage"), ..other });
            // Show waits for the answer to a write; Start for the file, in the save dialog.
            let two = Shot { devices: 2, ..on("held-", Page::Devices, Vector) };
            v.push(Shot { edit: Some(written(None, None)), ..two });
            v.push(Shot { saving: true, ..on("saving-", Page::Charts, Vector) });
        }
    }
    // Why a connect failed, under the device's row: a module this program cannot use (the hub
    // gave up: red, the device off), and one not heard in time (it tries again: muted).
    let lasting = jkpulse::hub::ConnectError {
        reason: jkpulse::bt::SEPARATE_FFE1.into(),
        lasting: true,
    };
    let passing = jkpulse::hub::ConnectError {
        reason: "the device was not seen in 10 s".into(),
        lasting: false,
    };
    for (theme, lang) in [(Light, Lang::Uk), (Dark, Lang::En)] {
        let kinds = [
            ("connect-lasting-", &lasting),
            ("connect-passing-", &passing),
        ];
        for (prefix, e) in kinds {
            let s = shot(prefix, Page::Devices, theme, lang, Vector, Align::Min, false);
            v.push(Shot { scan: Scan::Found, connect_error: Some(e.clone()), ..s });
        }
    }
    for (theme, lang) in [(Light, Lang::Uk), (Dark, Lang::En)] {
        // The temperatures and the time axis.
        v.push(shot("bottom-", Page::Charts, theme, lang, Vector, Align::Max, false));
    }
    for lang in [Lang::Uk, Lang::En] {
        // Recording while the link is lost: its state and Stop.
        let rec = shot("rec-stale-", Page::Charts, Light, lang, Data::Stale, Align::Min, false);
        v.push(Shot { rec: true, ..rec });
    }
    for (theme, lang) in [(Light, Lang::Uk), (Dark, Lang::En)] {
        let max = shot("max-", Page::Overview, theme, lang, Vector, Align::Min, false);
        v.push(Shot { max: true, ..max });
    }
    // The README's pictures (`tools/readme`), `show-…`: the showcase's charge, no fault, on the
    // pages they show.
    let show = |s: Shot| Shot { data: Data::Showcase, name: format!("show-{}", s.name), ..s };
    for lang in [Lang::Uk, Lang::En] {
        for page in readouts {
            v.push(show(shot("", page, Light, lang, Vector, Align::Min, false)));
        }
        v.push(show(shot("", Page::Charts, Dark, lang, Vector, Align::Min, false)));
        v.push(show(settings("edit-", Light, lang, demo_edit("cell_rcv", "3.620"))));
        for theme in [Light, Dark] {
            v.push(show(shot("", Page::Device, theme, lang, Vector, Align::Min, false)));
        }
        let restart = demo_cmd("restart", "", &name);
        v.push(show(on("svc-right-", Page::Service, Light, lang, restart, false)));
        v.push(show(shot("", Page::Charts, Light, lang, Vector, Align::Min, false)));
        let two = shot("two-", Page::Devices, Light, lang, Vector, Align::Min, false);
        v.push(show(Shot { devices: 2, scan: Scan::Found, rec: true, ..two }));
    }
    // A help popup open on the Settings, Status and Service pages (`help-…`).
    for theme in [Light, Dark] {
        for lang in [Lang::Uk, Lang::En] {
            let open = [(Page::Settings, "cell_ovp"), (Page::Status, "pack_current")];
            for (page, key) in open.into_iter().chain([(Page::Service, "restart")]) {
                let s = shot("help-", page, theme, lang, Vector, Align::Min, false);
                let group = (page == Page::Settings).then_some("Voltage");
                v.push(Shot { help: Some(key), group, ..s });
            }
        }
    }
    // A protocol's help and the emergency duration's (`help-protocol-…`, `help-duration-…`).
    for lang in [Lang::Uk, Lang::En] {
        let s = shot("help-protocol-", Page::Settings, Light, lang, Vector, Align::Min, false);
        let group = Some("Data and Communication");
        v.push(Shot { help: Some("uart1_protocol"), group, ..s });
        let s = shot("help-duration-", Page::Service, Light, lang, Vector, Align::Min, false);
        v.push(Shot { help: Some("emergency_duration"), ..s });
    }
    // An older BMS on the pages that show it, one of an unknown protocol, a balancer.
    let old = [
        Page::Overview,
        Page::Status,
        Page::Settings,
        Page::Service,
        Page::Device,
    ];
    let none = [Page::Overview, Page::Device];
    let balancer = [Page::Overview, Page::Charts];
    let older = |v: &mut Vec<Shot>, small| {
        for theme in [Light, Dark] {
            for lang in [Lang::Uk, Lang::En] {
                let mut add = |prefix: &str, page, data| {
                    let prefix = format!("{}{prefix}", if small { "min-" } else { "" });
                    v.push(shot(&prefix, page, theme, lang, data, Align::Min, small));
                };
                old.into_iter().for_each(|page| add("old24-", page, Data::Older));
                none.into_iter().for_each(|page| add("unknown-", page, Data::Unknown));
                balancer.into_iter().for_each(|page| add("jk04-", page, Data::Balancer));
                add("off-", Page::Overview, Data::Off);
                add("jk04-off-", Page::Overview, Data::BalancerOff);
            }
        }
        if !small {
            let (pg, data) = (Page::Settings, Data::Older);
            let s = shot("old24-help-", pg, Light, Lang::En, data, Align::Min, false);
            v.push(Shot { help: Some("cell_ovp"), group: Some("Voltage"), ..s });
        }
    };
    // The keyboard's focus, the page scrolled to it: on the last "Run…" (its «i» comes after it),
    // and on Cancel of an open edit. The window's three buttons are the last of all.
    let focus = |v: &mut Vec<Shot>, small| {
        let prefix = if small { "min-focus-" } else { "focus-" };
        for (theme, lang) in [Light, Dark].into_iter().flat_map(|t| [(t, Lang::Uk), (t, Lang::En)])
        {
            let run = shot(prefix, Page::Service, theme, lang, Vector, Align::Min, small);
            let edit = demo_edit("power_off_voltage", "2.610");
            let edit = on(prefix, Page::Settings, theme, lang, edit, small);
            for (s, back) in [(run, 2), (edit, 1)] {
                v.push(Shot { back: back + if frame::OWN { 3 } else { 0 }, ..s });
            }
        }
    };
    focus(&mut v, false);
    older(&mut v, false);
    // Before the small ones, which keep the window small.
    let wide = shot("wide-long-name-", Page::Overview, Light, Lang::Uk, Busy, Align::Min, false);
    v.push(Shot { long_name: true, wide: true, ..wide });
    for lang in [Lang::Uk, Lang::En] {
        for page in readouts {
            v.push(shot("min-", page, Light, lang, Busy, Align::Min, true));
        }
        v.push(shot("min-middle-", Page::Status, Light, lang, Busy, Align::Center, true));
        v.push(shot("min-bottom-", Page::Status, Light, lang, Busy, Align::Max, true));
        v.push(shot("min-", Page::Overview, Dark, lang, Busy, Align::Min, true));
        v.push(shot("min-", Page::Device, Light, lang, Vector, Align::Min, true));
        v.push(shot("min-", Page::Service, Light, lang, Vector, Align::Min, true));
        v.push(on("min-pass-", Page::Device, Light, lang, demo_edit("bt_passcode", "1"), true));
        let sync = on("min-sync-", Page::Device, Light, lang, demo_cmd("clock", "", &name), true);
        v.push(Shot { at: Align::Center, ..sync }); // the Clock card, mid-page in one column
        let restart = demo_cmd("restart", "", &name);
        v.push(on("min-svc-right-", Page::Service, Light, lang, restart, true));
        for theme in [Light, Dark] {
            let s = on("min-svc-zero-", Page::Service, theme, lang, zero_cmd(), true);
            v.push(Shot { data: Data::Showcase, at: Align::Max, ..s });
        }
        let none = shot("min-unlisted-", Page::Service, Light, lang, Vector, Align::Min, true);
        v.push(Shot { unlisted: true, ..none });
        let two = shot("min-two-", Page::Devices, Light, lang, Vector, Align::Min, true);
        v.push(Shot { devices: 2, scan: Scan::Found, rec: true, ..two });
        let name = "min-connect-lasting-";
        let gave_up = shot(name, Page::Devices, Light, lang, Vector, Align::Min, true);
        v.push(Shot { scan: Scan::Found, connect_error: Some(lasting.clone()), ..gave_up });
        v.push(shot("min-", Page::Charts, Light, lang, Vector, Align::Min, true));
        let data = shot("min-group-data-", Page::Settings, Light, lang, Vector, Align::Max, true);
        v.push(Shot { group: Some("Data and Communication"), ..data });
        let e = demo_edit("uart1_protocol", "4");
        let list = on("min-list-uart1_protocol-", Page::Settings, Light, lang, e, true);
        v.push(Shot { at: Align::Max, ..list });
    }
    focus(&mut v, true);
    older(&mut v, true);
    stale(&mut v, true);
    alarm(&mut v, true);
    remembered(&mut v, true);
    v
}

/// Debug builds only: `JKPULSE_SHOTS=<dir>` takes the shots of `shot_list` (a PPM each), then
/// closes. `JKPULSE_SHOTS_ONLY=<a>,<b>` takes only those whose names contain `a` or `b` (all of
/// them take half an hour in a window on the desktop: `tools/shots.sh` runs them off it).
impl App {
    pub(super) fn shots(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.shots.clone() else { return };
        // Frames per shot: set the state, let it settle, take it.
        const N: u64 = 20;
        let f = ctx.cumulative_frame_nr();
        let (k, t) = ((f / N) as usize, f % N);
        ctx.request_repaint();
        if f == 0 {
            // What a plain start shows, before the walk sets its own.
            eprintln!("theme at start: {:?}", ctx.options(|o| o.theme_preference));
        }
        let csv = dir.join("jkpulse-demo.csv");
        let only = std::env::var("JKPULSE_SHOTS_ONLY").unwrap_or_default();
        let wanted = |s: &Shot| only.is_empty() || only.split(',').any(|o| s.name.contains(o));
        let Some(s) = shot_list().into_iter().filter(wanted).nth(k) else {
            let _ = self.hub.record(0, None);
            let _ = std::fs::remove_file(&csv);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        if t == 0 {
            (self.page, self.lang, self.cur) = (s.page, s.lang, s.device.then_some(0));
            let first = settings::groups().next().unwrap_or_default();
            self.group = s.group.or(s.edit.as_ref().and_then(group_of)).unwrap_or(first);
            self.edit = s.edit;
            self.scroll = Some(s.at);
            self.shot_max = s.max;
            // The demo device alone (a shot before may have left none, two or an older one).
            self.hub.devices = demo_hub().devices;
            let tel = match s.data {
                Data::Vector | Data::Older | Data::Unknown | Data::Nothing => *TELEMETRY,
                Data::Remembered | Data::Unreached | Data::Night | Data::Unread => *TELEMETRY,
                Data::Balancer | Data::Off | Data::BalancerOff => *TELEMETRY,
                Data::Busy => busy_telemetry(),
                Data::Showcase => showcase_telemetry(),
                Data::Stale | Data::Waiting => drain_telemetry(),
                Data::Emergency => {
                    let mut t = *TELEMETRY;
                    poke(&mut t, "emergency_time_left", &754u16.to_le_bytes());
                    t
                }
            };
            // Its frames are fresh however long the picture takes (`Hub::demo`), so opening the
            // Settings page reads nothing.
            let d = &mut self.hub.devices[0];
            d.telemetry = Some(tel.into());
            // The command sent in a picture is over; only `Data::Emergency` came after it.
            let commanded = |e: &Edit| e.key == "emergency_on" && e.stage != Stage::Editing;
            d.emergency_no = self.edit.as_ref().filter(|e| commanded(e)).map(|_| 0);
            d.state = LinkState::Ready;
            d.found = demo_found();
            d.info = Some(if s.unlisted { unlisted_info() } else { *INFO }.into());
            if s.long_name {
                (d.found.name, d.found.rssi) = ("JK-TEST-LONGNAME".into(), Some(-100));
            }
            if matches!(s.data, Data::Stale | Data::Waiting) {
                d.telemetry_at = Some(Came::ago(Duration::from_secs(42)));
            }
            if s.data == Data::Stale {
                d.settings_at = Some(Came::ago(Duration::from_secs(300)));
                let reason = jkpulse::hub::LOST.into();
                let retry_at = Instant::now() + Duration::from_secs(9);
                d.state = LinkState::Lost { reason, retry_at };
            }
            d.connect_error = s.connect_error.clone();
            if let Some(e) = &s.connect_error {
                d.state = match e.lasting {
                    true => LinkState::Off,
                    false => {
                        let retry_at = Instant::now() + Duration::from_secs(9);
                        LinkState::Lost { reason: e.reason.clone(), retry_at }
                    }
                };
            }
            d.history = demo_history(Instant::now());
            match s.data {
                Data::Older => self.hub.devices = vector_hub!("jk02_24s-10.07").devices,
                Data::Unknown => self.hub.devices = unknown_hub().devices,
                Data::Balancer => {
                    self.hub.devices = balancer_hub().devices;
                    self.hub.devices[0].history = balancer_history(Instant::now());
                }
                Data::Off => self.hub.devices = balancer_off_hub().devices,
                Data::BalancerOff => self.hub.devices = balancer_doing(0, false).devices,
                Data::Emergency => d.frame_no[1] = d.frames_seen,
                Data::Unread => d.ended = Some(0x96),
                Data::Nothing => {
                    let d = &mut self.hub.devices[0];
                    (d.settings, d.telemetry, d.info) = (None, None, None);
                    (d.settings_at, d.telemetry_at) = (None, None);
                    (d.state, d.history) = (LinkState::Off, Default::default());
                }
                Data::Unreached => {
                    self.hub.devices.clear();
                    self.hub.remember(jkpulse::bt::Found { rssi: None, ..demo_found() });
                    // As `att.rs` words it.
                    let reason = "the BMS is out of range, or another app holds it: Host is down \
                                  (os error 112)";
                    let retry_at = Instant::now() + Duration::from_secs(9);
                    let d = &mut self.hub.devices[0];
                    d.state = LinkState::Lost { reason: reason.into(), retry_at };
                    let reason = reason.into();
                    d.connect_error = Some(jkpulse::hub::ConnectError { reason, lasting: false });
                }
                Data::Night => {
                    let d = &mut self.hub.devices[0];
                    let night = Some(Came::ago(Duration::from_secs(8 * 3600)));
                    (d.telemetry_at, d.settings_at, d.info_at) = (night, night, night);
                    let reason = jkpulse::hub::LOST.into();
                    let retry_at = Instant::now() + Duration::from_secs(9);
                    d.state = LinkState::Lost { reason, retry_at };
                    d.history.clear();
                }
                Data::Remembered => {
                    self.hub.devices.clear();
                    let long = "JK-TEST-LONGNAME".to_string();
                    for f in [demo_found(), jkpulse::bt::Found { name: long, ..other_found() }] {
                        self.hub.remember(jkpulse::bt::Found { rssi: None, ..f });
                    }
                }
                _ => {}
            }
            let _ = self.hub.record(0, None);
            let _ = std::fs::remove_file(&csv);
            if s.rec {
                // A new file of the header only: the demo device sends no frames.
                let _ = self.hub.record(0, Some(&csv));
            }
            match s.devices {
                0 => self.hub.devices.clear(),
                2 => self.hub.devices.append(&mut demo_hub2().devices.split_off(1)),
                _ => {}
            }
            if let (2, Data::Stale) = (s.devices, s.data) {
                // The Devices page's other link states: the first lost, the second off.
                self.hub.devices[1].state = LinkState::Off;
            }
            for (d, _) in self.hub.devices.iter_mut().zip(s.alarms).filter(|x| x.1) {
                d.telemetry = Some(busy_telemetry().into());
            }
            if s.twins {
                self.hub.devices[1].found.name = demo_found().name;
            }
            self.closing = s.closing.then(Instant::now);
            self.record_error = s.no_dialog.then(|| {
                (0, io::Error::new(io::ErrorKind::Unsupported, "no save dialog appeared"))
            });
            self.save = s.saving.then(|| {
                let (tx, rx) = std::sync::mpsc::channel();
                std::mem::forget(tx); // no answer comes: the dialog stays open
                (0, rx, Instant::now())
            });
            self.search = s.scan.search();
            ctx.set_theme(s.theme);
            if s.small {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(900.0, 600.0)));
            } else if s.wide {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(1600.0, 900.0)));
            }
        }
        // The page just opened shows the edit's group: the shot's own a frame later, as by a click.
        if let (1, Some(g)) = (t, s.group) {
            self.group = g;
        }
        let clock = s.page == Page::Device && !matches!(s.data, Data::Older | Data::Unknown);
        if let Some(d) = self.hub.devices.first_mut().filter(|_| clock) {
            // The vector's clock is hours old: the BMS 42 s ahead of this PC instead, in every
            // frame, for a picture may take seconds.
            let came = crate::unix_now() - d.telemetry_age().unwrap_or_default().as_secs_f64();
            let rtc = (came.round() - jkpulse::fields::CLOCK_EPOCH + 42.0) as u32;
            if let Some(mut t) = d.telemetry.as_deref().copied() {
                poke(&mut t, "rtc", &rtc.to_le_bytes());
                d.telemetry = Some(t.into());
            }
        }
        match s.help {
            // Opened before the page is drawn, each frame: the «i» keeps it open.
            Some(key) if t > 0 => egui::Popup::open_id(ctx, help::id(key)),
            _ if t == 0 => egui::Popup::close_all(ctx),
            _ => {}
        }
        // Each step takes a frame more.
        if t == 1 {
            ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
        } else if t > 0 && t % 2 == 0 && t / 2 <= s.back {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::Previous));
        }
        if t == 15 {
            let path = dir.join(format!("{}.ppm", s.name));
            ctx.request_screenshot(move |im| {
                let mut b = format!("P6 {} {} 255\n", im.width(), im.height()).into_bytes();
                for c in im.pixels() {
                    b.extend_from_slice(&[c.r(), c.g(), c.b()]);
                }
                if let Err(e) = std::fs::write(&path, b) {
                    eprintln!("{}: {e}", path.display());
                }
            });
        }
    }
}
