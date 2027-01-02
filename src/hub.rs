//! The BMSes the window is connected to. Each device has a thread that opens its link, runs plan
//! 1's `drive` on a second thread (passing its events on) and reconnects when the link drops;
//! `poll` takes in what came (the last frame of each type, a 2-hour history of the main readings,
//! the answer to the window's last write) and never waits.

use crate::bt::Found;
use crate::csv;
use crate::fields::{Value, field};
use crate::frame::{AckStatus, Frame, Request};
use crate::guard::{Closed, writable};
#[cfg(any(test, debug_assertions))]
use crate::link::Reader;
use crate::link::{DeviceEvent, Link, drive, lasting};
use crate::proto::{Protocol, Unknown};
use crate::session::Event;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Opens a link to a BMS a scan found (production: `bt::open`).
pub type Opener = Arc<dyn Fn(&Found) -> io::Result<Box<dyn Link>> + Send + Sync>;

/// The wait before the next connect after the first failure in a row, the second, then every
/// later one. A session that got Ready starts the count again.
const BACKOFF: [Duration; 3] =
    [Duration::from_secs(3), Duration::from_secs(10), Duration::from_secs(30)];
/// How far back `Device::history` goes.
pub const HISTORY: Duration = Duration::from_secs(2 * 3600);
/// Telemetry younger than this is fresh: shown as live, and what the emergency start goes by.
pub const FRESH: Duration = Duration::from_secs(5);
/// Why a session ended: `drive` does not say whether the link dropped or went silent for 20 s.
/// (The window says it in its language.)
pub const LOST: &str = "the link dropped or went silent";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    Connecting,
    /// The link is open; the device info and the settings are being read.
    Handshake,
    /// Requests may go.
    Ready,
    /// The link dropped or did not open; the next connect starts at `retry_at`.
    Lost { reason: String, retry_at: Instant },
    /// No thread, no link (`reconnect` starts it again): disconnected by the window, or the thread
    /// gave up on a lasting failure (`Device::connect_error` says why).
    Off,
}

/// Why opening a link failed: the transport's own words (English, as the OS's texts are), and
/// whether trying again cannot help (`link::lasting`: the module cannot be used as it stands).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectError {
    pub reason: String,
    pub lasting: bool,
}

/// The codes that may start or stop the emergency start: its command, which may toggle it, and its
/// duration, a write of which starts it at once.
const EMERGENCY: [u8; 2] = [0x6B, 0xB5];

/// The window's last write to a device, and what became of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteState {
    /// Waiting for its answer.
    Sent { code: u8 },
    /// `certain` false: the answer may be an earlier request's (see `session::Event::Ack`).
    Answered { code: u8, status: AckStatus, certain: bool },
    /// No answer in 3 s; the session reads the settings back.
    NoAnswer { code: u8 },
    /// The link dropped first: what the BMS did with it is unknown (read it back).
    Lost { code: u8 },
}

/// Why `Hub::send` did not take a request. A value, not a text, as `fields::Warning`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// There is no link, or it is not Ready.
    NotConnected,
    /// The request before it still waits for its answer.
    Waiting { code: u8 },
    /// This device is never sent it, connected or not (`guard::writable`).
    Closed(Closed),
}

impl Refused {
    /// The reason in words: Ukrainian when `uk`, else English.
    pub fn text(&self, uk: bool) -> String {
        match (*self, uk) {
            (Refused::NotConnected, false) => "The device is not connected.".into(),
            (Refused::NotConnected, true) => "Пристрій не підключено.".into(),
            (Refused::Waiting { code }, false) => {
                format!("Request 0x{code:02X} is still waiting for its answer.")
            }
            (Refused::Waiting { code }, true) => {
                format!("Запит 0x{code:02X} ще чекає на відповідь.")
            }
            (Refused::Closed(why), uk) => why.text(uk),
        }
    }
}

/// When a frame came, by two clocks: `Instant` stands still while a Linux computer sleeps, and the
/// wall clock may be set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Came {
    pub at: Instant,
    pub wall: SystemTime,
}

impl Came {
    pub fn now() -> Came {
        Came { at: Instant::now(), wall: SystemTime::now() }
    }

    /// How old a frame that came then is at `now`: the larger of the two clocks' ages, so that a
    /// night asleep counts. A clock that went back counts as 0.
    pub fn age(self, now: Came) -> Duration {
        let wall = now.wall.duration_since(self.wall).unwrap_or_default();
        now.at.saturating_duration_since(self.at).max(wall)
    }

    /// `age` ago by both clocks (by the wall clock alone when this computer has not been up that
    /// long), for the tests and the screenshots.
    #[cfg(any(test, debug_assertions))]
    pub fn ago(age: Duration) -> Came {
        let now = Came::now();
        Came { at: now.at.checked_sub(age).unwrap_or(now.at), wall: now.wall - age }
    }
}

/// The readings `Device::history` keeps, in the order of `Sample::v`.
pub const HISTORY_KEYS: [&str; 8] = [
    "pack_voltage",
    "pack_current",
    "pack_power",
    "soc",
    "cell_delta",
    "mos_temperature",
    "temperature_1",
    "temperature_2",
];

/// The `HISTORY_KEYS` readings of one telemetry frame, in their units; NaN for an absent sensor
/// and for what the device does not send.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub t: Instant,
    pub v: [f32; HISTORY_KEYS.len()],
}

/// The readings of telemetry frame `t`, taken at `at`.
fn sample(t: &[u8; 300], at: Instant) -> Sample {
    let v = HISTORY_KEYS.map(|k| {
        let f = field(k).expect("history keys are in the table");
        match f.read(t) {
            // "NA" is an absent sensor: never −200 °C on a chart.
            Value::Num(n) if f.show(t, false) != "NA" => n as f32,
            _ => f32::NAN,
        }
    });
    Sample { t: at, v }
}

/// What the module added to its Bluetooth name `name` when it advertised `advertised`: nothing, or
/// `-NN` (the pack address; jkbms docs). None: `advertised` is not that name.
fn suffix<'a>(advertised: &'a str, name: &str) -> Option<&'a str> {
    let suffix = advertised.strip_prefix(name)?;
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    (suffix.is_empty() || suffix.strip_prefix('-').is_some_and(digits)).then_some(suffix)
}

/// The name a module advertises once renamed from `old` to `new` (the Bluetooth name in two
/// Info frames), if it advertised `advertised`: its `suffix` is kept. None: not renamed, or
/// `advertised` is not `old` (what the module adds is not known then).
fn renamed(advertised: &str, old: &str, new: &str) -> Option<String> {
    if old.is_empty() || new.is_empty() || old == new {
        return None;
    }
    suffix(advertised, old).map(|s| format!("{new}{s}"))
}

/// The Bluetooth name in Info frame `f`.
fn bt_name(f: &[u8; 300]) -> String {
    match field("bt_name").map(|k| k.read(f)) {
        Some(Value::Text(t)) => t,
        _ => String::new(),
    }
}

/// What a device's thread tells the hub, in order.
enum Msg {
    State(LinkState),
    /// An open failed (a passing one is followed by its `Lost` with the wait; a lasting one ends
    /// the thread).
    Failed(ConnectError),
    /// A link is open: its requests go here.
    Opened(Sender<Request>),
    /// An event and when it came: the window may not poll for a while (minimized), and a
    /// sample's or a CSV row's time is the frame's, not the poll's.
    Event(DeviceEvent, Instant, SystemTime),
}

/// A BMS the window connected to.
pub struct Device {
    pub found: Found,
    pub state: LinkState,
    /// The last frame of each type (0x01, 0x02, 0x03); kept while the link is down.
    pub settings: Option<Frame>,
    pub telemetry: Option<Frame>,
    pub info: Option<Frame>,
    /// What the device speaks, or why that is not known; `None` until its frames on this link
    /// tell it. Nothing is written unless it is JK02_32S (`Hub::send`).
    pub protocol: Option<Result<Protocol, Unknown>>,
    /// A sample per telemetry frame, the last 2 hours, oldest first.
    pub history: VecDeque<Sample>,
    /// When the last telemetry frame came (kept past the history's 2 hours): see
    /// `telemetry_age`.
    pub telemetry_at: Option<Came>,
    /// When the last settings frame came: see `settings_age`.
    pub settings_at: Option<Came>,
    /// When the last info frame came. A 0x96 brings one after the settings frame, and either may be
    /// lost.
    pub info_at: Option<Came>,
    pub write: Option<WriteState>,
    /// Why the last open failed: kept through the waits and tries that follow (`Lost`,
    /// `Connecting`), gone once a link opens, on Disconnect and on Connect. A lasting one means
    /// the thread stopped trying and the device is `Off`: Connect again tries once more. A
    /// session that drops later is no connect error (its `Lost` says `LOST`).
    pub connect_error: Option<ConnectError>,
    /// A link has opened for this device once (kept across Disconnect and Connect): from then on
    /// a lasting kind is no verdict (the module worked), and the thread goes on trying.
    opened: bool,
    /// A link has opened for this battery, in this run or in an earlier one (`Hub::remember`):
    /// the window keeps it for the next start.
    pub known: bool,
    /// The window does not show it (`Hub::forget`); a Connect brings it back.
    pub forgotten: bool,
    /// Frames stored so far.
    pub frames_seen: u64,
    /// When the last frame of each type (0x01, 0x02, 0x03) came and when the window's write was
    /// answered (or lost), as counts of `frames_seen`: a frame whose count is the larger came
    /// after the answer, a read-back (one `poll` may take in both, in either order).
    pub frame_no: [u64; 3],
    pub answer_no: u64,
    /// The code of the request that ended last, answered or not, the session's own too: 0x96 after
    /// a write's answer says that its read-back is over, whether it brought the value or not.
    pub ended: Option<u8>,
    /// As `answer_no`, of the last request that may have started or stopped the emergency start
    /// (`EMERGENCY`); `u64::MAX` while it waits for its answer, `None` when none went: see
    /// `before_emergency`.
    pub emergency_no: Option<u64>,
    /// Why the CSV recording stopped by itself (a failed write): its kind, which the window
    /// words, and the system's own text.
    pub csv_error: Option<(io::ErrorKind, String)>,
    /// The last request `send` took (the screenshots' demo device answers none).
    #[cfg(any(test, debug_assertions))]
    pub last_sent: Option<Request>,
    msgs: Receiver<Msg>,
    /// The open link's requests; `None` between links.
    requests: Option<Sender<Request>>,
    /// The last thread's stop flag and handle, kept once it is stopped or has ended: the next one
    /// waits for it (`start`). `None` for the demo device.
    worker: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
    csv: Option<(PathBuf, File)>,
}

impl Device {
    fn new(found: Found, state: LinkState) -> Device {
        Device {
            found,
            state,
            settings: None,
            telemetry: None,
            info: None,
            protocol: None,
            history: VecDeque::new(),
            telemetry_at: None,
            settings_at: None,
            info_at: None,
            write: None,
            connect_error: None,
            opened: false,
            known: false,
            forgotten: false,
            frames_seen: 0,
            frame_no: [0; 3],
            answer_no: 0,
            ended: None,
            emergency_no: None,
            csv_error: None,
            #[cfg(any(test, debug_assertions))]
            last_sent: None,
            msgs: channel().1,
            requests: None,
            worker: None,
            csv: None,
        }
    }

    /// How old the last telemetry is; `None`: none came.
    pub fn telemetry_age(&self) -> Option<Duration> {
        Some(self.telemetry_at?.age(Came::now()))
    }

    /// How old the last settings are; `None`: none came.
    pub fn settings_age(&self) -> Option<Duration> {
        Some(self.settings_at?.age(Came::now()))
    }

    /// How old the last info frame is; `None`: none came.
    pub fn info_age(&self) -> Option<Duration> {
        Some(self.info_at?.age(Came::now()))
    }

    /// Whether the last telemetry is fresh (`FRESH`), whatever the link's state.
    pub fn fresh(&self) -> bool {
        self.telemetry_age().is_some_and(|a| a < FRESH)
    }

    /// Whether the last telemetry is from before the last request that may have started or stopped
    /// the emergency start was answered (or its link dropped): its time left tells neither what
    /// that request did nor which way the next 0x6B goes.
    pub fn before_emergency(&self) -> bool {
        self.emergency_no.is_some_and(|n| self.frame_no[1] <= n)
    }

    /// The CSV file being written.
    pub fn recording(&self) -> Option<&Path> {
        self.csv.as_ref().map(|(p, _)| p.as_path())
    }

    /// Takes in every message the thread sent so far; whether there was any.
    fn drain(&mut self) -> bool {
        let mut any = false;
        while let Ok(m) = self.msgs.try_recv() {
            self.take(m);
            any = true;
        }
        any
    }

    fn take(&mut self, m: Msg) {
        match m {
            Msg::State(s) => {
                if let LinkState::Lost { .. } = s {
                    self.link_gone();
                }
                self.state = s;
            }
            Msg::Failed(e) => {
                if e.lasting {
                    // The thread returns: nothing more comes, nothing is retried.
                    self.link_gone();
                    self.state = LinkState::Off;
                }
                self.connect_error = Some(e);
            }
            Msg::Opened(tx) => {
                self.requests = Some(tx);
                (self.connect_error, self.opened, self.known) = (None, true, true);
                // `drive` tells it anew on every link, and writes nothing before.
                self.protocol = None;
                self.state = LinkState::Handshake;
            }
            Msg::Event(DeviceEvent::Session(e), at, wall) => match e {
                Event::Frame(f) => self.frame(f, at, wall),
                Event::Ready => self.state = LinkState::Ready,
                Event::Ack { code, status, certain } => {
                    self.ended = Some(code);
                    self.answer(code, WriteState::Answered { code, status, certain })
                }
                Event::NoAnswer { code } => {
                    self.ended = Some(code);
                    self.answer(code, WriteState::NoAnswer { code })
                }
                // `drive` ends the session on it; the thread's Lost follows.
                Event::Silent => {}
            },
            // `Hub::send` asks the same lock, so none is expected. If one comes, the edit that
            // waits for it is let go as after no answer: it promises less than is known (nothing
            // was sent), never more.
            Msg::Event(DeviceEvent::Refused { code, .. }, ..) => {
                self.answer(code, WriteState::NoAnswer { code })
            }
            Msg::Event(DeviceEvent::Withheld, ..) => {}
            // The thread's Lost follows, with the wait.
            Msg::Event(DeviceEvent::Lost { .. }, ..) => {}
        }
    }

    /// No more requests go; a write still waiting for its answer has an unknown result, whatever
    /// `drive` said was in flight (it may still have been queued).
    fn link_gone(&mut self) {
        self.requests = None;
        if let Some(WriteState::Sent { code }) = self.write {
            self.over(code, WriteState::Lost { code });
        }
    }

    /// The write of `code` is over, as `w` says: what comes from now on came after it.
    fn over(&mut self, code: u8, w: WriteState) {
        self.write = Some(w);
        self.answer_no = self.frames_seen;
        if EMERGENCY.contains(&code) {
            self.emergency_no = Some(self.frames_seen);
        }
    }

    /// Stops the device's thread without waiting for it (the window never waits). Nothing more is
    /// written to the BMS; the link closes once `drive` next reads it (Linux: within 100 ms;
    /// Windows: the same, or up to 5 s after a write in flight, not measured; btleplug on macOS: a
    /// second or so more, then its disconnect), or once an open in progress returns.
    fn stop(&mut self) {
        if let Some((stop, t)) = &self.worker {
            stop.store(true, Relaxed);
            t.thread().unpark();
        }
    }

    /// `w` answers the window's write if it is the one sent: the acks of the session's own reads
    /// (the handshake, a read-back) are no write's.
    fn answer(&mut self, code: u8, w: WriteState) {
        if self.write == Some(WriteState::Sent { code }) {
            self.over(code, w);
        }
    }

    fn frame(&mut self, f: Frame, at: Instant, wall: SystemTime) {
        if f[4] == 2 {
            let mut s = sample(&f, at);
            for (v, k) in s.v.iter_mut().zip(HISTORY_KEYS) {
                if !field(k).is_some_and(|x| f.reports(x)) {
                    *v = f32::NAN;
                }
            }
            self.history.push_back(s);
            self.telemetry_at = Some(Came { at, wall });
            self.row(&f, wall);
        }
        if f[4] == 1 {
            self.settings_at = Some(Came { at, wall });
        }
        if f[4] == 3 {
            self.info_at = Some(Came { at, wall });
        }
        // A write of the Bluetooth name renames the module (and drops the link): the name kept
        // follows, so the chip and the Service confirmation show what it advertises now (W-5).
        // From the jkbms docs (the `-NN` suffix); a rename is not seen on a device yet.
        if let (3, Some(old)) = (f[4], self.info.as_deref())
            && let Some(n) = renamed(&self.found.name, &bt_name(old), &bt_name(&f))
        {
            self.found.name = n;
        }
        // A scan that heard no name (the module advertises none, or BlueZ missed it) is repaired
        // by the Info frame's Bluetooth name, as a search's name repairs an empty one in
        // `connect`: the window, the tray and the Service confirmation then have the name the
        // module set. With no Bluetooth name in the frame either, the name stays empty and
        // `devices::names` shows the model instead of "(no name)".
        if f[4] == 3 && self.found.name.is_empty() {
            let name = bt_name(&f);
            if !name.is_empty() {
                self.found.name = name;
            }
        }
        let t = f[4];
        if self.keep(f) {
            self.frames_seen += 1;
            self.frame_no[t as usize - 1] = self.frames_seen;
        }
    }

    /// Keeps `f` as the last of its type, and the protocol it came with; false for another type.
    fn keep(&mut self, f: Frame) -> bool {
        self.protocol = f.protocol().or(self.protocol);
        let slot = match f[4] {
            1 => &mut self.settings,
            2 => &mut self.telemetry,
            3 => &mut self.info,
            _ => return false,
        };
        *slot = Some(f);
        true
    }

    /// A CSV row of telemetry `t`, if recording. A failed write stops the recording, and says so.
    fn row(&mut self, t: &Frame, wall: SystemTime) {
        let Some((_, file)) = &mut self.csv else { return };
        let unix = wall.duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        // One write per row: a crash leaves no half line.
        let line = format!("{}\n", csv::row(unix, t));
        if let Err(e) = file.write_all(line.as_bytes()) {
            self.csv_error = Some((e.kind(), e.to_string()));
            self.csv = None;
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts `d`'s thread: it connects to `d.found` and keeps it connected (open, `drive`, then after
/// a drop a wait of 3 s, 10 s, then 30 s each time, the count reset by a Ready). Only for an `Off`
/// device: its thread before this one is stopped or gave up, and this one waits for it to end
/// (`Connecting` meanwhile), for a BMS takes one connection.
fn start(d: &mut Device, opener: &Opener, waits: [Duration; 3]) {
    // ponytail: unbounded while nobody polls (~3 events/s per device; the window repaints every
    // 250 ms while connected, also minimized): a bound if a window ever stops polling.
    let (tx, msgs) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    d.connect_error = None;
    let (found, open, flag) = (d.found.clone(), opener.clone(), stop.clone());
    let (opened, before) = (d.opened, d.worker.take());
    let t = thread::spawn(move || {
        // Also when this one is stopped meanwhile: the next one waits for this one only. A thread
        // that panicked has dropped its link too.
        if let Some((_, t)) = before {
            let _ = t.join();
        }
        run(found, open, tx, flag, waits, opened)
    });
    (d.msgs, d.state) = (msgs, LinkState::Connecting);
    d.worker = Some((stop, t));
}

/// Every BMS the window connected to. `poll` it often (every frame): nothing here waits.
///
/// The hub never writes to a link itself: a request goes into the channel the device's `drive`
/// reads, so the session keeps its rules (one request in flight, the hold after an answer that
/// may be another's, a write read back before the next request). A `Link::send` from here would
/// go around all three.
pub struct Hub {
    pub devices: Vec<Device>,
    opener: Opener,
    backoff: [Duration; 3],
    /// How far back the history goes.
    keep: Duration,
}

impl Hub {
    pub fn new(opener: Opener) -> Hub {
        Hub::with_timing(opener, BACKOFF, HISTORY)
    }

    /// `new` with other waits and history (tests).
    fn with_timing(opener: Opener, backoff: [Duration; 3], keep: Duration) -> Hub {
        Hub { devices: Vec::new(), opener, backoff, keep }
    }

    /// One Ready device that sent these raw frames, told and translated as `drive` does it, and
    /// no thread, for the window's screenshots: `send` takes a request (see `last_sent`),
    /// nothing answers it. Its frames stay fresh until a test gives them an age: on a loaded
    /// computer a test may take longer than `FRESH`.
    #[cfg(any(test, debug_assertions))]
    pub fn demo(found: Found, settings: Frame, telemetry: Frame, info: Frame) -> Hub {
        let (mut d, now) = (Device::new(found, LinkState::Ready), Came::now());
        // A clock that went back counts as 0: no older for a day.
        let day = Duration::from_secs(24 * 3600);
        let came = Came { at: now.at + day, wall: now.wall + day };
        let mut reader = Reader::default();
        for raw in [info, settings, telemetry] {
            for f in reader.take(raw).expect("one device's frames") {
                d.keep(f);
            }
        }
        d.frames_seen = 3;
        d.telemetry_at = d.telemetry.as_ref().map(|_| came);
        d.settings_at = d.settings.as_ref().map(|_| came);
        d.info_at = d.info.as_ref().map(|_| came);
        let opener: Opener = Arc::new(|_: &Found| Err(io::Error::other("a demo opens nothing")));
        Hub { devices: vec![d], ..Hub::new(opener) }
    }

    /// Starts a thread that connects to `f` and keeps it connected until `disconnect`; returns
    /// the device's index. Indices never move: a device already in the list keeps its slot (one
    /// that is `Off` is started again, as `reconnect`).
    pub fn connect(&mut self, f: Found) -> usize {
        if let Some(i) = self.devices.iter().position(|d| d.found.id == f.id) {
            let d = &self.devices[i];
            if d.state == LinkState::Off {
                // The search's id, RSSI and address type; its name unless none was heard yet or
                // it is not the Info frame's (the search is from before a rename: W-5).
                let older = |x: &Frame| {
                    let now = bt_name(x);
                    !now.is_empty() && suffix(&f.name, &now).is_none()
                };
                let stale = !d.found.name.is_empty() && d.info.as_ref().is_some_and(older);
                let name = if f.name.is_empty() || stale { d.found.name.clone() } else { f.name };
                self.devices[i].found = Found { name, ..f };
                self.reconnect(i);
            }
            return i;
        }
        let mut d = Device::new(f, LinkState::Off);
        start(&mut d, &self.opener, self.backoff);
        self.devices.push(d);
        self.devices.len() - 1
    }

    /// Stops device `i`'s thread (its link closes) and leaves it `Off` in its slot, with its last
    /// frames and history: the window keys edits and the shown passcodes by index, so no other
    /// device ever moves into it.
    pub fn disconnect(&mut self, i: usize) {
        let Some(d) = self.devices.get_mut(i) else { return };
        d.stop();
        // What came is kept (a write's answer, the last frames); what the thread sends after this
        // goes with its channel, so nothing comes after Off.
        d.drain();
        d.link_gone();
        d.connect_error = None;
        (d.msgs, d.state) = (channel().1, LinkState::Off);
    }

    /// Starts device `i` again if it is `Off` (the back-off count from the start).
    pub fn reconnect(&mut self, i: usize) {
        if let Some(d) = self.devices.get_mut(i).filter(|d| d.state == LinkState::Off) {
            d.forgotten = false;
            start(d, &self.opener, self.backoff);
        }
    }

    /// Adds `f`, a battery of an earlier run, as a device that is `Off`: nothing connects until
    /// `reconnect` or `connect`. One that is in the list already stays as it is.
    pub fn remember(&mut self, f: Found) {
        if self.devices.iter().all(|d| d.found.id != f.id) {
            let mut d = Device::new(f, LinkState::Off);
            d.known = true;
            self.devices.push(d);
        }
    }

    /// Disconnects device `i`, ends its recording and hides it until it is connected again. Its
    /// slot stays: no other device's index moves.
    pub fn forget(&mut self, i: usize) {
        self.disconnect(i);
        if let Some(d) = self.devices.get_mut(i) {
            (d.known, d.forgotten, d.csv) = (false, true, None);
        }
    }

    /// Takes in what the devices' threads sent, and drops history older than 2 hours before
    /// `now`. Never waits. True when anything changed.
    pub fn poll(&mut self, now: Instant) -> bool {
        let (keep, mut changed) = (self.keep, false);
        for d in &mut self.devices {
            changed |= d.drain();
            while d.history.front().is_some_and(|s| now.saturating_duration_since(s.t) > keep) {
                d.history.pop_front();
                changed = true;
            }
        }
        changed
    }

    /// Queues `r` for device `i`'s session. Refused unless the device is Ready, no write of the
    /// window is still waiting for its answer, and `r` may go to this device at all
    /// (`guard::writable`: a read to any, the rest only to a JK02_32S one that sends the field).
    pub fn send(&mut self, i: usize, r: Request) -> Result<(), Refused> {
        let d = self.devices.get_mut(i).ok_or(Refused::NotConnected)?;
        if d.state != LinkState::Ready {
            return Err(Refused::NotConnected);
        }
        writable(&r, d.protocol, d.settings.as_deref(), d.info.as_deref())
            .map_err(Refused::Closed)?;
        if let Some(WriteState::Sent { code }) = d.write {
            return Err(Refused::Waiting { code });
        }
        match &d.requests {
            Some(tx) => tx.send(r).map_err(|_| Refused::NotConnected)?,
            // The demo device: Ready with no thread (any other has one whenever it is Ready),
            // the request is only noted.
            #[cfg(any(test, debug_assertions))]
            None if d.worker.is_none() => {}
            None => return Err(Refused::NotConnected),
        }
        #[cfg(any(test, debug_assertions))]
        {
            d.last_sent = Some(r);
        }
        d.write = Some(WriteState::Sent { code: r.code() });
        if EMERGENCY.contains(&r.code()) {
            d.emergency_no = Some(u64::MAX);
        }
        Ok(())
    }

    /// Starts device `i`'s CSV recording into a new file at `path` (an existing file is refused,
    /// never overwritten), or stops it (`None`). A row goes in per telemetry frame.
    pub fn record(&mut self, i: usize, path: Option<&Path>) -> io::Result<()> {
        let none = || io::Error::new(io::ErrorKind::NotFound, format!("no device {i}"));
        let d = self.devices.get_mut(i).ok_or_else(none)?;
        d.csv = match path {
            Some(p) => Some((p.to_path_buf(), csv::open_new(p)?)),
            None => None,
        };
        d.csv_error = None;
        Ok(())
    }
}

/// The wait after `fails` failures in a row (0: the first).
fn step(backoff: &[Duration; 3], fails: usize) -> Duration {
    backoff[fails.min(backoff.len() - 1)]
}

/// A device's thread: open, run the session, wait, again; until the device is dropped, or an open
/// fails for a lasting reason (never once a link has opened for the device: `opened`).
fn run(
    found: Found,
    open: Opener,
    msgs: Sender<Msg>,
    stop: Arc<AtomicBool>,
    waits: [Duration; 3],
    mut opened: bool,
) {
    let stopped = || stop.load(Relaxed);
    let mut fails = 0;
    while !stopped() && msgs.send(Msg::State(LinkState::Connecting)).is_ok() {
        // ponytail: an open in progress is not cancelled (`bt::open` may take ~30 s, on Windows
        // up to its 45 s deadline); the stop is seen when it returns, and a Connect pressed
        // meanwhile waits for that. A cancellable opener if a disconnect must free the BMS sooner.
        let reason = match open(&found) {
            Err(e) => {
                // A module that worked once cannot become unsupported: the OS stack failed.
                let lasting = lasting(&e) && !opened;
                let failed = ConnectError { reason: e.to_string(), lasting };
                let (reason, again) = (failed.reason.clone(), !failed.lasting);
                // A lasting failure ends the thread: the window offers Connect again by hand.
                if msgs.send(Msg::Failed(failed)).is_err() || !again {
                    return;
                }
                reason
            }
            Ok(_) if stopped() => return,
            Ok(link) => {
                opened = true;
                let link = Box::new(Stoppable { link, stop: stop.clone() });
                let (requests, rx) = channel();
                let (events, got) = channel();
                if msgs.send(Msg::Opened(requests)).is_err() {
                    return;
                }
                // `drive` on a thread of its own, so this one sees Ready (it resets the count).
                thread::scope(|s| {
                    s.spawn(move || drive(link, rx, events));
                    for e in got {
                        if matches!(e, DeviceEvent::Session(Event::Ready)) {
                            fails = 0;
                        }
                        // Nobody listens: the device was dropped, its stop ends `drive`.
                        let _ = msgs.send(Msg::Event(e, Instant::now(), SystemTime::now()));
                    }
                });
                LOST.into()
            }
        };
        let retry_at = Instant::now() + step(&waits, fails);
        fails += 1;
        if msgs.send(Msg::State(LinkState::Lost { reason, retry_at })).is_err() {
            return;
        }
        while !stopped() && Instant::now() < retry_at {
            thread::park_timeout(retry_at.saturating_duration_since(Instant::now()));
        }
    }
}

/// A device's link that is lost once the device is stopped: nothing more is written, and `drive`
/// returns at its next read instead of at the next frame or the 20-s silence.
struct Stoppable {
    link: Box<dyn Link>,
    stop: Arc<AtomicBool>,
}

impl Stoppable {
    fn stopped(&self) -> io::Result<()> {
        match self.stop.load(Relaxed) {
            true => Err(io::Error::new(io::ErrorKind::ConnectionAborted, "disconnected")),
            false => Ok(()),
        }
    }
}

impl Link for Stoppable {
    fn send(&mut self, req: &Request) -> io::Result<()> {
        self.stopped()?;
        self.link.send(req)
    }

    fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
        self.stopped()?;
        self.link.recv(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::{Block, byte, command, command_request};
    use crate::frame::sum8;
    use crate::link::unsupported;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    const INFO: &[u8; 300] = include_bytes!("../tests/vectors/v19.30-info.bin");
    const SETTINGS: &[u8; 300] = include_bytes!("../tests/vectors/v19.30-settings.bin");
    const TELEMETRY: &[u8; 300] = include_bytes!("../tests/vectors/v19.30-telemetry.bin");

    fn found() -> Found {
        Found { name: "JK-TEST".into(), id: "test-1".into(), rssi: Some(-60), random: false }
    }

    fn other() -> Found {
        Found { name: "JK-TEST-2".into(), id: "test-2".into(), ..found() }
    }

    /// Balance trigger delta 11 mV: a Normal write.
    fn write() -> Request {
        field("balance_trigger_delta").unwrap().request(&Value::Num(0.011)).unwrap()
    }

    /// An ack: accepted.
    fn ack() -> Vec<u8> {
        let mut a = vec![0xAA, 0x55, 0x90, 0xEB, 0xC8, 0x01, 0x01];
        a.resize(19, 0);
        a.push(sum8(&a));
        a
    }

    /// What the fake BMS does besides answering the two reads.
    #[derive(Clone, Copy, PartialEq)]
    enum Bms {
        /// Accepts every write.
        Accepts,
        /// Never answers a write.
        Mute,
        /// The link drops at the first write, before its answer.
        DropsOnWrite,
        /// The link drops right after the answer to 0x96.
        DropsAfterReady,
    }

    /// A BMS as the vectors show it: 0x97 → frame 0x03, ack; 0x96 → frames 0x01 and 0x03, ack,
    /// then two frames 0x02. A frame comes in two notifications, as the radio cuts it.
    struct Fake {
        bms: Bms,
        pending: VecDeque<Vec<u8>>,
        lost: bool,
        /// The codes it was sent.
        sent: Arc<Mutex<Vec<u8>>>,
    }

    impl Fake {
        fn frames(&mut self, frames: &[&[u8; 300]]) {
            for f in frames {
                self.pending.extend([f[..150].to_vec(), f[150..].to_vec()]);
            }
        }
    }

    impl Link for Fake {
        fn send(&mut self, req: &Request) -> io::Result<()> {
            self.sent.lock().unwrap().push(req.code());
            match (req.code(), self.bms) {
                (0x97, _) => {
                    self.frames(&[INFO]);
                    self.pending.push_back(ack());
                }
                (0x96, _) => {
                    self.frames(&[SETTINGS, INFO]);
                    self.pending.push_back(ack());
                    self.frames(&[TELEMETRY, TELEMETRY]);
                    self.lost |= self.bms == Bms::DropsAfterReady;
                }
                (_, Bms::DropsOnWrite) => self.lost = true,
                (_, Bms::Mute) => {}
                _ => self.pending.push_back(ack()),
            }
            Ok(())
        }

        fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            if let Some(n) = self.pending.pop_front() {
                return Ok(Some(n));
            }
            if self.lost {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "link lost"));
            }
            thread::sleep(wait.min(Duration::from_millis(5)));
            Ok(None)
        }
    }

    /// The tests' opener: each open takes the next link (or error) the test gave, waiting for
    /// it; once the rig is dropped, it fails.
    struct Rig {
        feed: Sender<io::Result<Fake>>,
        opens: Arc<AtomicUsize>,
        /// Each device thread holds a copy until it ends.
        opener: Opener,
    }

    fn rig() -> Rig {
        let (feed, next) = channel::<io::Result<Fake>>();
        let next = Mutex::new(next);
        let opens = Arc::new(AtomicUsize::new(0));
        let n = opens.clone();
        let opener: Opener = Arc::new(move |_: &Found| {
            n.fetch_add(1, Relaxed);
            let got = next.lock().unwrap().recv();
            let got = got.unwrap_or_else(|_| Err(io::Error::other("no more links")));
            got.map(|f| Box::new(f) as Box<dyn Link>)
        });
        Rig { feed, opens, opener }
    }

    impl Rig {
        /// A hub with these waits (ms) and the 2-hour history.
        fn hub(&self, backoff_ms: [u64; 3]) -> Hub {
            Hub::with_timing(self.opener.clone(), backoff_ms.map(Duration::from_millis), HISTORY)
        }

        /// The next open gives a link to a `bms`; the codes it is sent.
        fn link(&self, bms: Bms) -> Arc<Mutex<Vec<u8>>> {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let fake = Fake { bms, pending: VecDeque::new(), lost: false, sent: sent.clone() };
            self.feed.send(Ok(fake)).unwrap();
            sent
        }

        /// The next open fails with `why`.
        fn refuse(&self, why: &str) {
            self.feed.send(Err(io::Error::other(why.to_string()))).unwrap();
        }

        /// Drops `hub` and waits for every device thread to end.
        fn shut(self, hub: Hub) {
            let Rig { feed, opener, .. } = self;
            drop(hub);
            drop(feed); // an open waiting for its link fails
            assert!(wait(|| Arc::strong_count(&opener) == 1), "a device thread still runs");
        }
    }

    /// A battery of an earlier run is there, off, and no link is opened for it until Connect,
    /// by its row or from a search; a second one with its id is not added.
    #[test]
    fn a_remembered_battery_is_off_until_connected() {
        for by_row in [true, false] {
            let rig = rig();
            let mut hub = rig.hub([1, 1, 1]);
            hub.remember(found());
            hub.remember(Found { name: "another".into(), ..found() });
            assert_eq!(hub.devices.len(), 1);
            let d = &hub.devices[0];
            assert!(d.known && !d.forgotten && d.state == LinkState::Off && d.worker.is_none());
            assert_eq!((&d.found, rig.opens.load(Relaxed)), (&found(), 0));
            rig.link(Bms::Accepts);
            match by_row {
                true => hub.reconnect(0),
                false => assert_eq!(hub.connect(found()), 0, "its own slot"),
            }
            assert!(until(&mut hub, |d| d.state == LinkState::Ready));
            rig.shut(hub);
        }
    }

    /// Only a battery a link has opened for is kept for the next start.
    #[test]
    fn a_battery_is_known_once_its_link_opened() {
        let rig = rig();
        let mut hub = rig.hub([1, 1, 1]);
        rig.refuse("not seen");
        hub.connect(found());
        assert!(until(&mut hub, |d| d.connect_error.is_some()) && !hub.devices[0].known);
        rig.link(Bms::Accepts);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready) && hub.devices[0].known);
        hub.disconnect(0);
        assert!(hub.devices[0].known, "also when it is off");
        rig.shut(hub);
    }

    /// Forget turns the battery off and hides it; the others keep their indices, and Connect
    /// brings it back into its own slot.
    #[test]
    fn a_forgotten_battery_keeps_its_slot() {
        let rig = rig();
        let mut hub = rig.hub([1, 1, 1]);
        let second = Found { id: "second".into(), ..found() };
        hub.remember(found());
        hub.remember(second.clone());
        rig.link(Bms::Accepts);
        hub.reconnect(0);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready));
        let csv = std::env::temp_dir().join(format!("jkpulse-forget-{}.csv", std::process::id()));
        let _ = std::fs::remove_file(&csv); // left by a failed run whose pid came back
        hub.record(0, Some(&csv)).unwrap();
        hub.forget(0);
        std::fs::remove_file(&csv).unwrap();
        let d = &hub.devices[0];
        assert!(d.forgotten && !d.known && d.state == LinkState::Off);
        assert!(d.recording().is_none(), "nobody could stop it");
        assert_eq!((hub.devices.len(), &hub.devices[1].found), (2, &second));
        assert!(!hub.devices[1].forgotten);
        rig.link(Bms::Accepts);
        assert_eq!(hub.connect(found()), 0);
        assert!(!hub.devices[0].forgotten);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready) && hub.devices[0].known);
        rig.shut(hub);
    }

    /// Calls `done` every 2 ms until it holds, for 5 s at most; whether it held.
    fn wait(mut done: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(5);
        while !done() {
            if Instant::now() > end {
                return false;
            }
            thread::sleep(Duration::from_millis(2));
        }
        true
    }

    /// Polls `hub` until `done` holds of its first device (5 s at most); whether it did.
    fn until(hub: &mut Hub, done: impl Fn(&Device) -> bool) -> bool {
        wait(|| {
            hub.poll(Instant::now());
            done(&hub.devices[0])
        })
    }

    fn frame(b: &[u8; 300]) -> Frame {
        Frame::from(*b)
    }

    /// Frame `f`, come at `at`.
    fn event(f: Frame, at: Instant) -> Msg {
        Msg::Event(DeviceEvent::Session(Event::Frame(f)), at, SystemTime::now())
    }

    /// The demo hub, its device's messages given by the test (no thread).
    fn fed() -> (Hub, Sender<Msg>) {
        let mut hub = Hub::demo(found(), frame(SETTINGS), frame(TELEMETRY), frame(INFO));
        let (tx, rx) = channel();
        hub.devices[0].msgs = rx;
        (hub, tx)
    }

    /// A frame's age is the larger of the two clocks': a night asleep, in which only the wall
    /// clock moved, counts; a wall clock set back does not make it younger than `Instant` says.
    #[test]
    fn a_frames_age_is_the_larger_of_two_clocks() {
        let (s, h) = (Duration::from_secs, Duration::from_secs(3600));
        let came = Came { at: Instant::now(), wall: UNIX_EPOCH + h * 480_000 };
        let age = |at, wall| came.age(Came { at: came.at + at, wall });
        assert_eq!(age(s(12), came.wall + s(12)), s(12));
        assert_eq!(age(s(12), came.wall + h * 8), h * 8, "the computer slept");
        assert_eq!(age(s(12), came.wall - h * 8), s(12), "the wall clock was set back");
        assert_eq!(age(s(0), came.wall - h * 8), s(0), "never less than 0");
    }

    /// A frame's event carries both clocks into the device's ages: read in after 8 hours asleep,
    /// it is 8 hours old and not fresh.
    #[test]
    fn a_frame_is_as_old_as_its_event_says() {
        let (mut hub, tx) = fed();
        let h8 = Duration::from_secs(8 * 3600);
        let d = &hub.devices[0];
        assert!(d.fresh() && d.settings_age() == Some(Duration::ZERO), "the demo's are fresh");
        for f in [SETTINGS, TELEMETRY] {
            let e = DeviceEvent::Session(Event::Frame(frame(f)));
            tx.send(Msg::Event(e, Instant::now(), SystemTime::now() - h8)).unwrap();
        }
        hub.poll(Instant::now());
        let d = &hub.devices[0];
        let ages = [d.telemetry_age(), d.settings_age()].map(Option::unwrap);
        assert!(ages.iter().all(|a| (h8..h8 * 2).contains(a)), "{ages:?}");
        assert!(!d.fresh());
        tx.send(event(frame(TELEMETRY), Instant::now())).unwrap();
        hub.poll(Instant::now());
        assert!(hub.devices[0].fresh(), "a new frame");
        hub.devices[0].telemetry_at = None;
        assert!(!hub.devices[0].fresh(), "none came");
    }

    #[test]
    fn connects_and_gets_ready() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        assert_eq!(hub.connect(found()), 0);
        assert_eq!(hub.devices[0].state, LinkState::Connecting);
        assert_eq!(hub.connect(found()), 0, "connected already: the same device");
        rig.link(Bms::Accepts);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready && d.telemetry.is_some()));
        let d = &hub.devices[0];
        assert!(d.info.as_deref() == Some(INFO), "info");
        assert!(d.settings.as_deref() == Some(SETTINGS), "settings");
        assert!(d.telemetry.as_deref() == Some(TELEMETRY), "telemetry");
        assert!(!d.history.is_empty());
        assert_eq!(d.write, None, "the handshake's acks are no write's");
        assert_eq!((hub.devices.len(), rig.opens.load(Relaxed)), (1, 1));
        rig.shut(hub);
    }

    #[test]
    fn send_refused_until_ready_and_while_pending() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        hub.connect(found());
        assert!(hub.send(0, write()).is_err(), "connecting");
        assert!(hub.send(1, write()).is_err(), "no such device");
        let sent = rig.link(Bms::Accepts);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready));
        let code = write().code();
        hub.send(0, write()).unwrap();
        assert_eq!(hub.devices[0].write, Some(WriteState::Sent { code }));
        assert!(hub.send(0, write()).is_err(), "the first is still waiting");
        assert!(until(&mut hub, |d| !matches!(d.write, Some(WriteState::Sent { .. }))));
        let n = sent.lock().unwrap().iter().filter(|&&c| c == code).count();
        assert_eq!(n, 1, "sent once");
        rig.shut(hub);
    }

    #[test]
    fn ack_answers_the_write() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        hub.connect(found());
        rig.link(Bms::Accepts);
        // The handshake's frames: 0x03, 0x01, 0x03, 0x02, 0x02.
        assert!(until(&mut hub, |d| d.frames_seen == 5));
        let code = write().code();
        hub.send(0, write()).unwrap();
        let status = AckStatus::Accepted;
        let answered = Some(WriteState::Answered { code, status, certain: true });
        assert!(until(&mut hub, |d| d.write == answered));
        // The read-back's four frames, its own ack among them: still the write's answer.
        assert!(until(&mut hub, |d| d.frames_seen == 9));
        assert_eq!(hub.devices[0].write, answered);
        rig.shut(hub);
    }

    #[test]
    fn lost_link_marks_write_lost_and_retries() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        hub.connect(found());
        let first = rig.link(Bms::DropsOnWrite);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready));
        let code = write().code();
        hub.send(0, write()).unwrap();
        assert!(until(&mut hub, |d| d.write == Some(WriteState::Lost { code })));
        assert!(matches!(hub.devices[0].state, LinkState::Lost { .. } | LinkState::Connecting));
        assert!(hub.send(0, write()).is_err(), "not connected");
        // The thread opens again after the wait; the new link is sent the handshake only.
        let second = rig.link(Bms::Accepts);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready));
        assert_eq!(rig.opens.load(Relaxed), 2);
        assert_eq!(*first.lock().unwrap(), [0x97, 0x96, code]);
        assert_eq!(*second.lock().unwrap(), [0x97, 0x96]);
        // Connected again, the write's result is still unknown.
        assert_eq!(hub.devices[0].write, Some(WriteState::Lost { code }));
        rig.shut(hub);
    }

    /// Waits of 10 ms, 30 ms, then 60 s: two failed opens, a session that got Ready (the count
    /// starts again), two more failed opens. Only the fourth failure in a row waits 60 s, and
    /// that wait ends at once on disconnect.
    #[test]
    fn back_off_grows_and_ready_resets_it() {
        let rig = rig();
        let mut hub = rig.hub([10, 30, 60_000]);
        rig.refuse("refused 1");
        rig.refuse("refused 2");
        rig.link(Bms::DropsAfterReady);
        rig.refuse("refused 3");
        rig.refuse("refused 4");
        hub.connect(found());
        let last = |d: &Device| {
            matches!(&d.state, LinkState::Lost { reason, .. } if reason == "refused 4")
        };
        assert!(until(&mut hub, last));
        let LinkState::Lost { retry_at, .. } = hub.devices[0].state else { unreachable!() };
        assert!(retry_at > Instant::now() + Duration::from_secs(50));
        assert_eq!(rig.opens.load(Relaxed), 5);
        assert!(hub.devices[0].settings.is_some(), "the session ran");
        hub.disconnect(0);
        assert_eq!(hub.devices[0].state, LinkState::Off);
        assert!(wait(|| Arc::strong_count(&rig.opener) == 2), "the 60-s wait goes on");
        rig.shut(hub);
    }

    #[test]
    fn waits_are_3_10_then_30_s_and_history_2_h() {
        let waits = [0, 1, 2, 3, 10].map(|n| step(&BACKOFF, n).as_secs());
        assert_eq!(waits, [3, 10, 30, 30, 30]);
        assert_eq!(HISTORY, Duration::from_secs(2 * 3600));
    }

    #[test]
    fn disconnect_stops_the_thread() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        hub.connect(found());
        let sent = rig.link(Bms::Accepts);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready));
        hub.disconnect(0);
        assert_eq!(hub.devices[0].state, LinkState::Off);
        // Well before the session's 20-s silence: the link is closed (the fake dropped) and the
        // thread has ended (it held the opener).
        assert!(wait(|| Arc::strong_count(&sent) == 1), "the link is still open");
        assert!(wait(|| Arc::strong_count(&rig.opener) == 2), "the thread still runs");
        assert_eq!(rig.opens.load(Relaxed), 1, "no reconnect");
        rig.shut(hub);
    }

    /// Ruling P5: indices never move, so an edit or a shown passcode of one device can never
    /// land on another.
    #[test]
    fn disconnect_keeps_the_slot() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        // Mute: the write's answer never comes, so it is Lost however late the disconnect is.
        let links = [rig.link(Bms::Mute), rig.link(Bms::Mute)];
        assert_eq!((hub.connect(found()), hub.connect(other())), (0, 1));
        // The handshake's telemetry comes after Ready.
        let ready = |h: &Hub| {
            h.devices.iter().all(|d| d.state == LinkState::Ready && !d.history.is_empty())
        };
        assert!(wait(|| {
            hub.poll(Instant::now());
            ready(&hub)
        }));
        let code = write().code();
        hub.send(0, write()).unwrap();
        hub.disconnect(0);
        let d = &hub.devices[0];
        assert_eq!((d.found.id.as_str(), &d.state), ("test-1", &LinkState::Off));
        assert!(d.settings.is_some() && d.info.is_some() && !d.history.is_empty(), "kept");
        assert_eq!(d.write, Some(WriteState::Lost { code }), "no answer came");
        assert!(hub.send(0, write()).is_err(), "off");
        let d = &hub.devices[1];
        assert_eq!((d.found.id.as_str(), &d.state), ("test-2", &LinkState::Ready));
        // One link closed and one thread ended; the other device's still run.
        let open = || links.iter().filter(|l| Arc::strong_count(l) == 2).count();
        assert!(wait(|| open() == 1), "{} links open", open());
        assert!(wait(|| Arc::strong_count(&rig.opener) == 3), "device 0's thread still runs");
        // Nothing its thread sent last (the drop, a Lost) turns Off into anything else.
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].state, LinkState::Off);
        rig.shut(hub);
    }

    /// What came before the disconnect and was not polled yet is taken in, not dropped.
    #[test]
    fn disconnect_keeps_what_came() {
        let (mut hub, tx) = fed();
        let code = write().code();
        hub.send(0, write()).unwrap();
        let ack = Event::Ack { code, status: AckStatus::Accepted, certain: true };
        tx.send(Msg::Event(DeviceEvent::Session(ack), Instant::now(), SystemTime::now())).unwrap();
        tx.send(event(frame(TELEMETRY), Instant::now())).unwrap();
        hub.disconnect(0);
        let d = &hub.devices[0];
        let answered = WriteState::Answered { code, status: AckStatus::Accepted, certain: true };
        assert_eq!((&d.state, d.write, d.history.len()), (&LinkState::Off, Some(answered), 1));
        // Sent after the disconnect: never seen.
        assert!(tx.send(event(frame(TELEMETRY), Instant::now())).is_err());
    }

    /// A settings frame that came after the write's answer is told from one that came before,
    /// though one poll takes in both.
    #[test]
    fn frame_counts_tell_a_read_back() {
        let code = write().code();
        let ack = || {
            let a = Event::Ack { code, status: AckStatus::Accepted, certain: true };
            Msg::Event(DeviceEvent::Session(a), Instant::now(), SystemTime::now())
        };
        for ack_first in [false, true] {
            let (mut hub, tx) = fed();
            hub.send(0, write()).unwrap();
            let at = Instant::now() + Duration::from_secs(7);
            let settings = || event(frame(SETTINGS), at);
            let msgs = if ack_first { [ack(), settings()] } else { [settings(), ack()] };
            msgs.into_iter().for_each(|m| tx.send(m).unwrap());
            tx.send(event(frame(TELEMETRY), Instant::now())).unwrap();
            let info_at = at + Duration::from_secs(1);
            tx.send(event(frame(INFO), info_at)).unwrap();
            hub.poll(Instant::now());
            let d = &hub.devices[0];
            assert_eq!(d.frame_no[0] > d.answer_no, ack_first, "ack first: {ack_first}");
            assert_eq!(d.settings_at.map(|c| c.at), Some(at), "when the settings frame came");
            assert_eq!(d.info_at.map(|c| c.at), Some(info_at), "when the info frame came");
            assert!(d.frame_no[1] > d.frame_no[0]);
        }
        // Lost while waiting: the frames of the next session come after it.
        let (mut hub, tx) = fed();
        hub.send(0, write()).unwrap();
        tx.send(event(frame(SETTINGS), Instant::now())).unwrap();
        let (reason, retry_at) = (LOST.to_string(), Instant::now());
        tx.send(Msg::State(LinkState::Lost { reason, retry_at })).unwrap();
        hub.poll(Instant::now());
        let d = &hub.devices[0];
        assert_eq!((d.write, d.frame_no[0]), (Some(WriteState::Lost { code }), d.answer_no));
    }

    /// The emergency start's command and a write of its duration, which starts it at once, make
    /// the telemetry of before them say nothing of it, until one comes after the answer or the lost
    /// link, whatever else is asked meanwhile. No other write does.
    #[test]
    fn telemetry_from_before_an_emergency_request_is_told() {
        let command = crate::fields::command("emergency_on").unwrap();
        let command = crate::fields::command_request(command, None).unwrap();
        let duration = field("emergency_duration").unwrap().request(&Value::Num(10.0)).unwrap();
        for (r, emergency) in [(command, true), (duration, true), (write(), false)] {
            let code = r.code();
            let ack = Event::Ack { code, status: AckStatus::Accepted, certain: true };
            let (reason, retry_at) = (LOST.to_string(), Instant::now());
            let said = |e| Msg::Event(DeviceEvent::Session(e), Instant::now(), SystemTime::now());
            for end in [
                said(ack),
                said(Event::NoAnswer { code }),
                Msg::State(LinkState::Lost { reason, retry_at }),
            ] {
                let (mut hub, tx) = fed();
                let before = |hub: &mut Hub, m: Option<Msg>| {
                    m.into_iter().for_each(|m| tx.send(m).unwrap());
                    hub.poll(Instant::now());
                    hub.devices[0].before_emergency()
                };
                let telemetry = || Some(event(frame(TELEMETRY), Instant::now()));
                assert!(!before(&mut hub, telemetry()), "{code:#x}: none went");
                hub.send(0, r).unwrap();
                assert_eq!(before(&mut hub, None), emergency, "{code:#x}: sent");
                assert_eq!(before(&mut hub, telemetry()), emergency, "{code:#x}: it waits");
                assert_eq!(before(&mut hub, Some(end)), emergency, "{code:#x}: it ended");
                hub.devices[0].state = LinkState::Ready;
                hub.send(0, crate::frame::read_settings()).unwrap();
                let read = Event::Ack { code: 0x96, status: AckStatus::Accepted, certain: true };
                assert_eq!(before(&mut hub, Some(said(read))), emergency, "{code:#x}: a read since");
                assert!(!before(&mut hub, telemetry()), "{code:#x}: a new reading");
            }
        }
    }

    #[test]
    fn reconnect_restarts() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        hub.connect(found());
        rig.link(Bms::Accepts);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready));
        for again in 2..=3 {
            hub.disconnect(0);
            assert!(wait(|| Arc::strong_count(&rig.opener) == 2), "the old thread still runs");
            // Once by `reconnect`, once by `connect` of the same id: the same slot either way.
            if again == 2 {
                hub.reconnect(0);
            } else {
                assert_eq!(hub.connect(found()), 0);
            }
            assert_eq!(hub.devices[0].state, LinkState::Connecting);
            rig.link(Bms::Accepts);
            assert!(until(&mut hub, |d| d.state == LinkState::Ready));
            assert_eq!((hub.devices.len(), rig.opens.load(Relaxed)), (1, again));
        }
        hub.reconnect(0);
        assert_eq!(hub.devices[0].state, LinkState::Ready, "not Off: nothing to restart");
        rig.shut(hub);
    }

    /// How many links there are to the BMS, from the start of an open until the link is dropped
    /// (now, the most at once): one of these is held by each.
    struct Held(Arc<[AtomicUsize; 2]>);

    impl Held {
        fn new(n: &Arc<[AtomicUsize; 2]>) -> Held {
            let now = n[0].fetch_add(1, SeqCst) + 1;
            n[1].fetch_max(now, SeqCst);
            Held(n.clone())
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            self.0[0].fetch_sub(1, SeqCst);
        }
    }

    /// A link that takes a while to close.
    struct Slow {
        link: Fake,
        _held: Held,
    }

    impl Link for Slow {
        fn send(&mut self, req: &Request) -> io::Result<()> {
            self.link.send(req)
        }

        fn recv(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
            self.link.recv(wait)
        }
    }

    impl Drop for Slow {
        fn drop(&mut self) {
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// A battery takes one connection: Disconnect and Connect pressed four times, while the link
    /// is being opened and again while it is up, never make a second link beside the first. The
    /// window does not wait for it: it says "Connecting".
    #[test]
    fn one_link_at_a_time() {
        let links = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
        let opens = Arc::new(AtomicUsize::new(0));
        let (n, count) = (links.clone(), opens.clone());
        let opener: Opener = Arc::new(move |_: &Found| {
            let _held = Held::new(&n);
            count.fetch_add(1, SeqCst);
            thread::sleep(Duration::from_millis(300));
            let link = Fake {
                bms: Bms::Accepts,
                pending: VecDeque::new(),
                lost: false,
                sent: Arc::default(),
            };
            Ok(Box::new(Slow { link, _held }) as Box<dyn Link>)
        });
        let mut hub = Hub::with_timing(opener.clone(), [Duration::from_millis(10); 3], HISTORY);
        hub.connect(found());
        assert!(wait(|| opens.load(SeqCst) == 1), "the first open");
        for round in ["while it opens", "while it is up"] {
            let pressed = Instant::now();
            for _ in 0..4 {
                hub.disconnect(0);
                hub.connect(found());
                hub.poll(Instant::now());
                assert_eq!(hub.devices[0].state, LinkState::Connecting, "{round}");
            }
            assert!(pressed.elapsed() < Duration::from_millis(600), "{round}: the window waited");
            assert!(until(&mut hub, |d| d.state == LinkState::Ready), "{round}");
            assert_eq!(links[1].load(SeqCst), 1, "{round}: the most links at once");
        }
        drop(hub);
        assert!(wait(|| Arc::strong_count(&opener) == 1), "a device thread still runs");
        assert_eq!(links[0].load(SeqCst), 0, "a link is still open");
    }

    /// A thread stopped while it waits for the one before it opens nothing, and ends only after
    /// that one: else the next would open beside it.
    #[test]
    fn a_waiting_thread_that_is_stopped_opens_nothing() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        hub.connect(found());
        assert!(wait(|| rig.opens.load(Relaxed) == 1), "the first open");
        for _ in 0..2 {
            hub.disconnect(0);
            hub.reconnect(0);
        }
        // Time for a thread that does not wait to end or to open (nothing tells of a wait).
        thread::sleep(Duration::from_millis(50));
        assert_eq!(rig.opens.load(Relaxed), 1, "an open beside the first");
        // The rig, the hub and three threads: the one opening, the stopped one, the last.
        assert_eq!(Arc::strong_count(&rig.opener), 5, "the stopped one did not wait");
        rig.refuse("the first open ends");
        rig.link(Bms::Accepts);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready));
        assert_eq!(rig.opens.load(Relaxed), 2, "the stopped one opened a link");
        rig.shut(hub);
    }

    /// Disconnect while the link is being opened: the link that then opens is closed at once and
    /// nothing is sent on it.
    #[test]
    fn a_link_that_opens_after_disconnect_is_dropped() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        hub.connect(found());
        assert!(wait(|| rig.opens.load(Relaxed) == 1), "the open is in progress");
        hub.disconnect(0);
        let sent = rig.link(Bms::Accepts);
        assert!(wait(|| Arc::strong_count(&rig.opener) == 2), "the thread still runs");
        assert_eq!(Arc::strong_count(&sent), 1, "the link is still open");
        assert!(sent.lock().unwrap().is_empty(), "nothing was sent");
        assert_eq!((&hub.devices[0].state, rig.opens.load(Relaxed)), (&LinkState::Off, 1));
        rig.shut(hub);
    }

    /// Once the device is stopped nothing goes to the BMS, not even a write `drive` had taken
    /// before the stop.
    #[test]
    fn a_stopped_link_sends_nothing() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let (bms, pending) = (Bms::Accepts, VecDeque::new());
        let link = Box::new(Fake { bms, pending, lost: false, sent: sent.clone() });
        let stop = Arc::new(AtomicBool::new(false));
        let mut link = Stoppable { link, stop: stop.clone() };
        link.send(&write()).unwrap();
        assert_eq!(*sent.lock().unwrap(), [write().code()]);
        stop.store(true, Relaxed);
        assert!(link.send(&write()).is_err() && link.recv(Duration::ZERO).is_err());
        assert_eq!(sent.lock().unwrap().len(), 1, "written after the stop");
    }

    /// A lasting failure (the module can never be used: `link::lasting`) ends the reconnects: the
    /// device is `Off` and its thread has ended, whatever the waits; Connect again (`reconnect`)
    /// tries by hand, once.
    #[test]
    fn a_lasting_failure_stops_the_retries() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        rig.feed.send(Err(unsupported("no characteristic FFE1 in service FFE0"))).unwrap();
        hub.connect(found());
        assert!(until(&mut hub, |d| d.state == LinkState::Off), "gives up");
        // The thread held the opener: a retry would be inside it (nothing is fed), holding it.
        assert!(wait(|| Arc::strong_count(&rig.opener) == 2), "the thread still runs");
        assert_eq!(rig.opens.load(Relaxed), 1, "no second open");
        let reason = "no characteristic FFE1 in service FFE0".to_string();
        let said = ConnectError { reason, lasting: true };
        assert_eq!(hub.devices[0].connect_error, Some(said), "the reason is kept");
        assert!(hub.send(0, write()).is_err(), "off");
        // By hand: the same slot, one more try, and a link that opens clears the reason.
        hub.reconnect(0);
        assert_eq!(hub.devices[0].state, LinkState::Connecting);
        assert_eq!(hub.devices[0].connect_error, None, "a new try starts clean");
        rig.link(Bms::Accepts);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready));
        assert_eq!((hub.devices.len(), rig.opens.load(Relaxed)), (1, 2));
        assert_eq!(hub.devices[0].connect_error, None);
        rig.shut(hub);
    }

    /// A passing failure keeps trying and keeps its reason through the waits and the tries
    /// (`Lost`, `Connecting`) until a link opens; a session that drops later is no connect error.
    #[test]
    fn a_passing_failure_keeps_trying_and_its_reason() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        // A timeout is not a lasting kind, nor is any other that is not `Unsupported`.
        let timeout = io::Error::new(io::ErrorKind::TimedOut, "connect timed out");
        rig.feed.send(Err(timeout)).unwrap();
        hub.connect(found());
        let said = ConnectError { reason: "connect timed out".into(), lasting: false };
        assert!(until(&mut hub, |d| d.connect_error.is_some()));
        assert_eq!(hub.devices[0].connect_error, Some(said.clone()));
        // The next try is inside the opener (nothing is fed yet): the reason is still shown.
        assert!(until(&mut hub, |d| d.state == LinkState::Connecting));
        assert!(wait(|| rig.opens.load(Relaxed) == 2), "tried again");
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].connect_error, Some(said));
        // A link that opens and drops after the handshake (it may be Ready only between polls).
        rig.link(Bms::DropsAfterReady);
        assert!(until(&mut hub, |d| d.settings.is_some()));
        assert_eq!(hub.devices[0].connect_error, None, "the link opened");
        // The session dropped and the next try is inside the opener: lost, not a failed connect.
        assert!(wait(|| rig.opens.load(Relaxed) == 3), "tried again");
        hub.poll(Instant::now());
        let s = &hub.devices[0].state;
        assert!(matches!(s, LinkState::Lost { .. } | LinkState::Connecting), "{s:?}");
        assert_eq!(hub.devices[0].connect_error, None, "a drop is no connect error");
        rig.refuse("not seen in 10 s");
        assert!(until(&mut hub, |d| d.connect_error.is_some()));
        // Disconnect (by the user) forgets it: nothing failed, the device was let go.
        hub.disconnect(0);
        let d = &hub.devices[0];
        assert_eq!((&d.state, &d.connect_error), (&LinkState::Off, &None));
        rig.shut(hub);
    }

    /// A module whose link has opened once cannot become unsupported: a lasting kind after that is
    /// the OS stack failing (or something the user must fix), so the hub keeps reconnecting, and
    /// shows it muted. The same after a manual Connect: the device remembers.
    #[test]
    fn a_lasting_failure_after_a_link_worked_is_passing() {
        let rig = rig();
        let mut hub = rig.hub([10, 10, 10]);
        rig.link(Bms::DropsAfterReady);
        rig.feed.send(Err(unsupported("no characteristic FFE1 in service FFE0"))).unwrap();
        hub.connect(found());
        assert!(until(&mut hub, |d| d.connect_error.is_some()));
        let said = &hub.devices[0].connect_error;
        assert_eq!(said.as_ref().map(|e| e.lasting), Some(false), "{said:?}");
        // The thread tries a third time (inside the opener: nothing is fed yet), not Off.
        assert!(wait(|| rig.opens.load(Relaxed) == 3), "tried again");
        hub.poll(Instant::now());
        let s = &hub.devices[0].state;
        assert!(matches!(s, LinkState::Lost { .. } | LinkState::Connecting), "{s:?}");
        rig.link(Bms::Accepts);
        assert!(until(&mut hub, |d| d.state == LinkState::Ready));
        // Disconnect, Connect by hand: the same device, the same verdict.
        hub.disconnect(0);
        assert!(wait(|| Arc::strong_count(&rig.opener) == 2), "the old thread still runs");
        rig.feed.send(Err(unsupported("FFE1 has no notify property"))).unwrap();
        hub.reconnect(0);
        assert!(until(&mut hub, |d| d.connect_error.is_some()));
        assert_eq!(hub.devices[0].connect_error.as_ref().map(|e| e.lasting), Some(false));
        assert_ne!(hub.devices[0].state, LinkState::Off);
        rig.shut(hub);
    }

    /// What the thread sends, taken in one message at a time: a lasting failure turns the device
    /// `Off` and ends its requests (a write waiting is of unknown result); a passing one changes
    /// only the reason; an opened link clears it.
    #[test]
    fn failed_messages_set_the_reason_and_opened_clears_it() {
        let (mut hub, tx) = fed();
        let code = write().code();
        hub.send(0, write()).unwrap();
        let passing = ConnectError { reason: "not seen in 10 s".into(), lasting: false };
        tx.send(Msg::Failed(passing.clone())).unwrap();
        hub.poll(Instant::now());
        let d = &hub.devices[0];
        assert_eq!((&d.state, &d.connect_error), (&LinkState::Ready, &Some(passing)));
        let reason = "FFE1 has no notify property".to_string();
        let lasting = ConnectError { reason, lasting: true };
        tx.send(Msg::Failed(lasting.clone())).unwrap();
        hub.poll(Instant::now());
        let d = &hub.devices[0];
        assert_eq!((&d.state, &d.connect_error), (&LinkState::Off, &Some(lasting)));
        assert_eq!(d.write, Some(WriteState::Lost { code }));
        assert!(hub.send(0, write()).is_err(), "off");
        tx.send(Msg::Opened(channel().0)).unwrap();
        hub.poll(Instant::now());
        let d = &hub.devices[0];
        assert_eq!((&d.state, &d.connect_error), (&LinkState::Handshake, &None));
    }

    /// Review Focus 5: a frame a minute for 3 hours keeps the last 2 hours, never more.
    #[test]
    fn history_is_bounded_to_two_hours() {
        let (mut hub, tx) = fed();
        let t0 = Instant::now();
        let min = |k: u64| t0 + Duration::from_secs(60 * k);
        let mut most = 0;
        for k in 0..=180 {
            tx.send(event(frame(TELEMETRY), min(k))).unwrap();
            assert!(hub.poll(min(k)));
            most = most.max(hub.devices[0].history.len());
        }
        let h = &hub.devices[0].history;
        assert_eq!((h.len(), most), (121, 121), "minutes 60 to 180");
        assert_eq!(h[0].t, min(60));
        // No frame for two hours: the window moves on all the same.
        assert!(hub.poll(min(300)));
        assert_eq!(hub.devices[0].history.len(), 1);
        // A sample's time is its frame's, not the poll's (a minimized window polls late).
        tx.send(event(frame(TELEMETRY), min(301))).unwrap();
        hub.poll(min(302));
        let h = &hub.devices[0].history;
        assert_eq!((h.len(), h[0].t), (1, min(301)));
        // The last frame's time outlives its sample: a page can say how old its data is.
        hub.poll(min(500));
        let d = &hub.devices[0];
        assert_eq!((d.history.len(), d.telemetry_at.map(|c| c.at)), (0, Some(min(301))));
    }

    #[test]
    fn sample_holds_the_readings_and_nan_for_no_sensor() {
        for k in HISTORY_KEYS {
            assert!(field(k).is_some_and(|f| f.block == Block::Telemetry), "{k}");
        }
        let mut t = *TELEMETRY;
        let f = field("temperature_2").unwrap();
        let b = byte(f.block, f.addr);
        t[b..b + 2].copy_from_slice(&(-2000i16).to_le_bytes());
        let v = sample(&t, Instant::now()).v;
        let want = [53.229, 0.0, 0.0, 98.0, 0.002, 21.4, 20.0];
        for (i, w) in want.iter().enumerate() {
            assert!((v[i] - w).abs() < 1e-4, "{}: {} != {w}", HISTORY_KEYS[i], v[i]);
        }
        assert!(v[7].is_nan(), "no sensor: {}", v[7]);
    }

    #[test]
    fn frames_by_type_others_ignored() {
        let (mut hub, tx) = fed();
        let mut odd = *TELEMETRY;
        odd[4] = 5;
        tx.send(event(Frame::from(odd), Instant::now())).unwrap();
        hub.poll(Instant::now());
        let d = &hub.devices[0];
        assert_eq!((d.frames_seen, d.history.len()), (3, 0));
        assert!(d.telemetry.as_deref() == Some(TELEMETRY));
    }

    #[test]
    fn records_csv_rows() {
        let dir = std::env::temp_dir().join(format!("jkpulse-hub-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); // left by a failed run whose pid came back
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("capture.csv");
        let (mut hub, tx) = fed();
        hub.record(0, Some(&path)).unwrap();
        assert_eq!(hub.devices[0].recording(), Some(path.as_path()));
        for _ in 0..2 {
            tx.send(event(frame(TELEMETRY), Instant::now())).unwrap();
        }
        hub.poll(Instant::now());
        hub.record(0, None).unwrap();
        assert_eq!(hub.devices[0].recording(), None);
        tx.send(event(frame(TELEMETRY), Instant::now())).unwrap();
        hub.poll(Instant::now());
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "the header and the two rows while recording");
        assert_eq!(lines[0], csv::header());
        let values = |r: &str| r.split_once(',').unwrap().1.to_string();
        let want = values(&csv::row(0.0, &frame(TELEMETRY)));
        assert!(lines[1..].iter().all(|r| values(r) == want));
        // An earlier capture is never overwritten.
        let e = hub.record(0, Some(&path)).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(hub.devices[0].recording(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Only an answer with the write's code answers it (not the session's own 0x96, e.g. the
    /// previous write's read-back), once; an answer that may be another's says so.
    #[test]
    fn only_the_writes_own_answer_counts() {
        let (mut hub, tx) = fed();
        let give = |e: Event| {
            let m = Msg::Event(DeviceEvent::Session(e), Instant::now(), SystemTime::now());
            tx.send(m).unwrap()
        };
        let (code, ok, refused) = (write().code(), AckStatus::Accepted, AckStatus::OutOfRange);
        hub.send(0, write()).unwrap();
        give(Event::Ack { code: 0x96, status: ok, certain: true });
        give(Event::NoAnswer { code: 0x96 });
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].write, Some(WriteState::Sent { code }));
        give(Event::Ack { code, status: refused, certain: false });
        hub.poll(Instant::now());
        let answered = WriteState::Answered { code, status: refused, certain: false };
        assert_eq!(hub.devices[0].write, Some(answered));
        hub.send(0, write()).unwrap();
        give(Event::NoAnswer { code });
        give(Event::Ack { code, status: ok, certain: true }); // nothing waits for it now
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].write, Some(WriteState::NoAnswer { code }));
    }

    /// The request that ended last, answered or not, the session's own too: a 0x96 after a
    /// write's answer is the end of its read-back.
    #[test]
    fn the_end_of_a_read_back_is_told() {
        let (mut hub, tx) = fed();
        let code = write().code();
        hub.send(0, write()).unwrap();
        let ack = |code| Event::Ack { code, status: AckStatus::Accepted, certain: true };
        let no_answer = |code| Event::NoAnswer { code };
        for (e, ended) in [
            (ack(0x96), 0x96),
            (ack(code), code),
            (no_answer(0x96), 0x96),
            (no_answer(code), code),
            (ack(0x96), 0x96),
        ] {
            let m = DeviceEvent::Session(e);
            tx.send(Msg::Event(m, Instant::now(), SystemTime::now())).unwrap();
            hub.poll(Instant::now());
            assert_eq!(hub.devices[0].ended, Some(ended));
        }
    }

    /// W-5: after the Bluetooth name is written the module advertises the new one, so the name
    /// the window shows and asks to type follows the next Info frame, the suffix the module adds
    /// (`-NN`, the pack address) kept. The first Info frame (no earlier one to compare) and one
    /// with the same name leave the scan's name.
    #[test]
    fn name_follows_a_renamed_module() {
        assert_eq!(renamed("JK-TEST-01", "JK-TEST", "JK-NEW").as_deref(), Some("JK-NEW-01"));
        assert_eq!(renamed("JK-TEST", "JK-TEST", "JK-NEW").as_deref(), Some("JK-NEW"));
        assert_eq!(renamed("JK-TEST-01", "JK-TEST", "JK-TEST"), None, "not renamed");
        assert_eq!(renamed("OTHER-01", "JK-TEST", "JK-NEW"), None, "no known suffix: left");
        assert_eq!(renamed("JK-TEST-01", "", "JK-NEW"), None);
        assert_eq!(renamed("JK-TEST-01", "JK-TEST", ""), None);
        // Only the docs' suffix (`-NN`) or none: "JK-TEST2-01" is not "JK-TEST" + a suffix.
        assert_eq!(renamed("JK-TEST2-01", "JK-TEST", "JK-TEST2"), None);
        assert_eq!(renamed("JK-TEST-1a", "JK-TEST", "JK-NEW"), None);
        let with_name = info_named;
        let (mut hub, tx) = fed();
        hub.devices[0].found.name = "JK-TEST-01".into();
        tx.send(event(with_name(b"JK-TEST"), Instant::now())).unwrap();
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].found.name, "JK-TEST-01", "the same name");
        tx.send(event(with_name(b"JK-NEW"), Instant::now())).unwrap();
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].found.name, "JK-NEW-01");
        // A device whose first Info frame comes now: nothing to compare with.
        hub.devices[0].info = None;
        tx.send(event(with_name(b"JK-NEWER"), Instant::now())).unwrap();
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].found.name, "JK-NEW-01");
    }

    /// A scan that heard no name is repaired by the Info frame's Bluetooth name (the module
    /// advertises none, or BlueZ missed it): the window and the tray then have the name the
    /// module set. No Bluetooth name in the frame either, and the name stays empty, for the
    /// window to show the model instead.
    #[test]
    fn an_empty_name_is_repaired_by_the_info_frame() {
        let (mut hub, tx) = fed();
        hub.devices[0].found.name = String::new();
        tx.send(event(info_named(b"JK-NEW"), Instant::now())).unwrap();
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].found.name, "JK-NEW");
        hub.devices[0].found.name = String::new();
        tx.send(event(info_named(b""), Instant::now())).unwrap();
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].found.name, "", "no name in the frame either");
    }

    /// The Info vector with Bluetooth name `name`.
    fn info_named(name: &[u8]) -> Frame {
        let mut i = *INFO;
        let f = field("bt_name").unwrap();
        let b = byte(f.block, f.addr);
        i[b..b + 16].fill(0);
        i[b..b + name.len()].copy_from_slice(name);
        frame(&i)
    }

    /// W-5 through Connect again (review I-1): a search from before the rename, or a name not
    /// heard yet, keeps the name the module advertises now; a fresh search's name, or one that
    /// repairs an empty name, is taken; the id, RSSI and address type are the search's.
    #[test]
    fn connect_again_keeps_the_advertised_name() {
        let (mut hub, tx) = fed();
        hub.devices[0].found.name = "JK-TEST-01".into();
        tx.send(event(info_named(b"JK-NEW"), Instant::now())).unwrap();
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].found.name, "JK-NEW-01");
        let again = |hub: &mut Hub, name: &str| {
            hub.disconnect(0);
            assert_eq!(hub.connect(Found { name: name.into(), rssi: Some(-70), ..found() }), 0);
            let f = &hub.devices[0].found;
            (f.name.clone(), f.rssi)
        };
        let old = again(&mut hub, "JK-TEST-01");
        assert_eq!(old, ("JK-NEW-01".into(), Some(-70)), "an older search");
        assert_eq!(again(&mut hub, ""), ("JK-NEW-01".into(), Some(-70)), "no name heard yet");
        let fresh = again(&mut hub, "JK-NEW-02").0;
        assert_eq!(fresh, "JK-NEW-02", "a fresh search, another pack address");
        hub.devices[0].found.name = String::new();
        assert_eq!(again(&mut hub, "JK-TEST-01").0, "JK-TEST-01", "an empty name repaired");
    }

    /// A rename to the beginning of the old name: the old name starts with the new one, and is
    /// not taken for it all the same. (The Service page asks to type this name.)
    #[test]
    fn connect_again_after_a_rename_to_a_shorter_name() {
        for (old, new) in [("JK-TEST", "JK"), ("JK-TEST-01", "JK-01")] {
            let (mut hub, tx) = fed();
            hub.devices[0].found.name = old.into();
            tx.send(event(info_named(b"JK-TEST"), Instant::now())).unwrap();
            tx.send(event(info_named(b"JK"), Instant::now())).unwrap();
            hub.poll(Instant::now());
            assert_eq!(hub.devices[0].found.name, new);
            hub.disconnect(0);
            hub.connect(Found { name: old.into(), ..found() });
            assert_eq!(hub.devices[0].found.name, new, "an older search");
        }
        // As before, the search's name is taken: no Info frame, or no Bluetooth name in it.
        for info in [None, Some(info_named(b""))] {
            let (mut hub, _tx) = fed();
            hub.devices[0].info = info;
            hub.disconnect(0);
            hub.connect(Found { name: "JK-OTHER".into(), ..found() });
            assert_eq!(hub.devices[0].found.name, "JK-OTHER");
        }
    }

    #[test]
    fn demo_is_ready_and_notes_sends() {
        let mut hub = Hub::demo(found(), frame(SETTINGS), frame(TELEMETRY), frame(INFO));
        let d = &hub.devices[0];
        assert_eq!(d.state, LinkState::Ready);
        assert!(d.settings.as_deref() == Some(SETTINGS) && d.info.as_deref() == Some(INFO));
        hub.send(0, write()).unwrap();
        assert_eq!(hub.devices[0].last_sent, Some(write()));
        assert_eq!(hub.devices[0].write, Some(WriteState::Sent { code: write().code() }));
        assert!(!hub.poll(Instant::now()), "nothing answers");
    }

    fn vector(name: &str) -> Frame {
        crate::proto::tests::vector(name).into()
    }

    /// A demo device of an older BMS's raw frames.
    fn older(name: &str) -> Hub {
        let [s, t, i] = ["settings", "telemetry", "info"].map(|k| vector(&format!("{name}-{k}")));
        Hub::demo(found(), s, t, i)
    }

    /// The lock stands before the session: a write and a command to an older BMS are refused
    /// with the reason in both languages, and nothing is queued; a read goes.
    #[test]
    fn nothing_is_written_to_an_older_bms() {
        let restart = command_request(command("restart").unwrap(), None).unwrap();
        for (name, protocol) in [
            ("jk02_24s-10.07", Protocol::Jk02_24s),
            ("jk02_24s-7.1", Protocol::Jk02_24s),
            ("jk04-3.3", Protocol::Jk04),
        ] {
            let mut hub = older(name);
            assert_eq!(hub.devices[0].protocol, Some(Ok(protocol)));
            for r in [write(), restart] {
                let e = hub.send(0, r).unwrap_err();
                let en = "This BMS speaks an older protocol; JK Pulse only reads it so far.";
                let uk = "Ця BMS працює за старим протоколом; поки що JK Pulse лише читає її дані.";
                assert_eq!((&*e.text(false), &*e.text(true)), (en, uk), "{name}");
            }
            assert_eq!((hub.devices[0].last_sent, hub.devices[0].write), (None, None), "{name}");
            hub.send(0, crate::frame::read_settings()).unwrap();
        }
    }

    /// A device of an unknown protocol: its info frame alone, and no write, with the reason.
    #[test]
    fn nothing_is_written_to_an_unknown_bms() {
        let mut info = *INFO;
        info[298] = 3;
        info[299] = sum8(&info[..299]);
        let mut hub = Hub::demo(found(), frame(SETTINGS), frame(TELEMETRY), info.into());
        let d = &hub.devices[0];
        assert!(d.info.is_some() && d.settings.is_none() && d.telemetry.is_none());
        let why = Unknown::Byte { byte: 3 };
        assert_eq!(d.protocol, Some(Err(why)));
        let e = hub.send(0, write()).unwrap_err();
        assert_eq!(e, Refused::Closed(Closed::Unknown(why)));
        for uk in [false, true] {
            assert!(e.text(uk).contains(&why.text(uk)), "{}", e.text(uk));
        }
    }

    /// A new link tells the protocol anew: until it does, nothing is written, whatever the link
    /// before it said.
    #[test]
    fn a_new_link_forgets_the_protocol() {
        let (mut hub, tx) = fed();
        assert!(matches!(hub.devices[0].protocol, Some(Ok(Protocol::Jk02_32s { .. }))));
        let ready = DeviceEvent::Session(Event::Ready);
        tx.send(Msg::Opened(channel().0)).unwrap();
        tx.send(Msg::Event(ready, Instant::now(), SystemTime::now())).unwrap();
        hub.poll(Instant::now());
        assert_eq!(hub.devices[0].protocol, None);
        assert_eq!(hub.send(0, write()), Err(Refused::Closed(Closed::NotTold)));
    }

    /// What the BMS does not send is absent from the history, not 0: a JK04 has only the pack
    /// voltage and the cell spread.
    #[test]
    fn history_has_no_zero_for_what_is_not_sent() {
        let (mut hub, tx) = fed();
        let raw = vector("jk04-3.3-telemetry");
        let told = Protocol::Jk04.translate(raw).unwrap().from_device(Ok(Protocol::Jk04));
        tx.send(event(told, Instant::now())).unwrap();
        hub.poll(Instant::now());
        let v = hub.devices[0].history.back().unwrap().v;
        let there: Vec<_> =
            HISTORY_KEYS.into_iter().zip(v).filter(|(_, v)| !v.is_nan()).map(|(k, _)| k).collect();
        assert_eq!(there, ["pack_voltage", "cell_delta"]);
    }
}
