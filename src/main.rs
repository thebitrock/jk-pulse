//! jkpulse: JK-BMS Bluetooth client (JK02). With no arguments the window (`gui`), else the CLI.
//!
//! Every command but `scan` and `keys` connects: a scan, the one device NAME names, the link, the
//! session on a driver thread; its events are read here.

mod gui;

use jkpulse::bt::{self, Found};
use jkpulse::csv;
use jkpulse::fields::{
    self, Block, COMMANDS, Command, FIELDS, Field, Guard, Value, command_request, field,
};
use jkpulse::frame::{AckStatus, Frame, Request};
use jkpulse::guard::{
    Closed, Missing, Toggle, command_ok, guard_ok, list, named, pick, writable,
};
use jkpulse::help::{facts, help};
use jkpulse::link::{DeviceEvent, drive};
use jkpulse::proto::{Protocol, Unknown};
use jkpulse::session::Event;
use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Write as _};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const USAGE: &str = "usage:
  jkpulse                               the window: devices, readings, settings, charts
  jkpulse scan                          the JK-BMS devices in range: name, RSSI, id
  jkpulse keys                          every field key and command
  jkpulse keys KEY                      one key's help: what it is and does, then its range,
                                        write guard, register and code
  jkpulse info NAME [--show-passcodes]  `protocol = JK02_32S` (or JK02_24S, JK04), then device
                                        info and settings, a line each: `key = value`,
                                        a code with its name: `port_switch = 0 (CAN)`; the
                                        value is the first word after `= `
  jkpulse watch NAME [--csv FILE]       a line per telemetry frame; connects and reconnects until
                                        Ctrl-C
  jkpulse get NAME KEY...               the fields named, as `info` shows them
  jkpulse set NAME KEY VALUE [--confirm KEY] [--service NAME]
                                        write one setting, then read it back
  jkpulse cmd NAME KEY [VALUE] [--confirm KEY] --service NAME
                                        send a command (`clock` with no VALUE: now);
                                        emergency_on / emergency_off print the time left
                                        first and go only while it is 0 / above 0 (0x6B may
                                        toggle: a second one may cancel a running start)
NAME: the device's advertised name or its id, as `scan` shows them; exactly one must match.
      info, get and watch stop scanning once NAME is heard, so a second device of that name
      may go unseen; set and cmd listen the whole 20 s and refuse a NAME heard twice.
VALUE: `,` or `.` as the decimal point, the unit may follow (3,6 or 3.6V).
--csv FILE      a new file: an existing one is refused, never overwritten. An empty cell: the BMS
                does not send that value; NA: a temperature sensor that is not connected
--confirm KEY   needed by a Careful field, by any write with a warning and by a command this
                BMS does not list
--service NAME  the device's advertised name: needed by a Service field and by every command
What can be changed: set and cmd work on a BMS that speaks JK02_32S (firmware 11 and newer), and
set only on a field it sends. An older one (JK02_24S, JK04) is only read: whatever the flags, set
and cmd send nothing, print the reason and end with 1. On a BMS that can be changed, without a flag
it needs, `set` or `cmd` shows what it would do and sends nothing.
What a BMS does not send (an older one sends less) is never printed as 0: info and watch leave it
out, and get of it prints nothing and fails. A cell that is not there is sent, as 0.000 V: get and
the CSV have it so, and `cell_mask` names the cells that exist (`cell_mask = 65535 (1–16)`; in the
CSV the number alone: bit 0 is cell 1).
Of a BMS whose protocol is not known, info prints the model, the versions and the reason, with exit
status 1; watch, get of a reading, set and cmd end with the reason and 1 too. Please tell us about
it at https://github.com/thebitrock/jk-pulse/issues: the model, the versions and the reason, without
the device's Bluetooth name and address.
info, get, set and cmd try a failing connect up to 4 times, 2 s apart (a weak signal often kills
the first seconds of a link); watch keeps trying until Ctrl-C. A NAME that matches no device or
several ends any of them at once, and so does a module this program cannot use (it has FFE0
but no FFE1 to write and to notify with): that is reported at once, with no retry.
Exit status 0 only on success; for `set`: the BMS accepted and the value read back is the one
written; for `cmd`: the BMS accepted, and that answer is sure to be the command's (an answer
may belong to an earlier request that got none in time). Passcodes stay masked except in
`info --show-passcodes`.";

/// How long `scan` listens (a bench BMS at -85 dBm was missed in 5 s, found in 10).
const SCAN_SECS: u64 = 12;
/// How long the scan before a connect listens: all of it for a write, until the device is heard
/// for a read.
const FIND_SECS: u64 = 20;
/// The longest wait for the handshake and the frames a command needs (the session itself gives
/// up 20 s after the start without Ready).
const READY_WAIT: Duration = Duration::from_secs(30);
/// The longest wait for the answer to a request (the session says "no answer" after 3 s).
const ANSWER_WAIT: Duration = Duration::from_secs(10);
/// The longest wait for the frame read back after a write (0x96 may go twice, 3 s each).
const READBACK_WAIT: Duration = Duration::from_secs(10);
/// The pause between two connect attempts.
const RETRY: Duration = Duration::from_secs(2);
/// How many times a command tries to bring a link up: on a weak signal the first seconds of a
/// link (420 ms supervision timeout in the kernel) often die.
const ATTEMPTS: usize = 4;
/// `with_retries`' `n` for "until Ctrl-C".
const FOREVER: usize = usize::MAX;
const UNKNOWN: &str = "the write may or may not have been applied: read it back";
/// What `Field::show` prints for a passcode.
const MASK: &str = "••••••";

struct Args {
    pos: Vec<String>,
    opts: HashMap<String, String>,
    flags: HashSet<String>,
}

/// Only `--…` and `-h` are options: a value such as `-10` stays a value.
fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut a = Args { pos: vec![], opts: HashMap::new(), flags: HashSet::new() };
    let mut it = args.into_iter();
    while let Some(s) = it.next() {
        match s.as_str() {
            "--show-passcodes" | "-h" | "--help" => {
                a.flags.insert(s);
            }
            "--csv" | "--confirm" | "--service" => {
                let v = it.next().ok_or_else(|| format!("{s} needs a value"))?;
                a.opts.insert(s, v);
            }
            o if o.starts_with("--") => return Err(format!("unknown option {o}\n{USAGE}")),
            _ => a.pos.push(s),
        }
    }
    Ok(a)
}

fn die(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(1)
}

fn main() {
    if std::env::args().len() == 1 {
        #[cfg(windows)]
        free_own_console();
        gui::run();
        return;
    }
    let a = parse_args(std::env::args().skip(1)).unwrap_or_else(|e| die(&e));
    if a.flags.contains("-h") || a.flags.contains("--help") {
        println!("{USAGE}");
        return;
    }
    let opt = |k: &str| a.opts.get(k).map(String::as_str);
    let pos: Vec<&str> = a.pos.iter().map(String::as_str).collect();
    let r = match pos.as_slice() {
        ["scan"] => scan(),
        ["keys"] => {
            keys();
            Ok(())
        }
        ["keys", key] => key_help(key).map(|h| println!("{h}")),
        ["info", name] => info(name, a.flags.contains("--show-passcodes")),
        ["watch", name] => watch(name, opt("--csv")),
        ["get", name, keys @ ..] if !keys.is_empty() => get(name, keys),
        ["set", name, key, value] => set(name, key, value, opt("--confirm"), opt("--service")),
        ["cmd", name, key] => cmd(name, key, None, opt("--confirm"), opt("--service")),
        ["cmd", name, key, value] => {
            cmd(name, key, Some(value), opt("--confirm"), opt("--service"))
        }
        _ => die(USAGE),
    };
    if let Err(e) = r {
        die(&e);
    }
}

/// Started with no arguments by a double click, the program got a console of its own from
/// Windows, which would stay open beside the window and close it with itself: let it go. A
/// console shared with another process (the terminal it was started from) is kept, so a run
/// from a terminal keeps its output.
#[cfg(windows)]
fn free_own_console() {
    use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    let mut ids = [0u32; 2];
    // SAFETY: the buffer holds the 2 process ids its length says.
    if unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) } == 1 {
        // SAFETY: no handle of the console is held here.
        unsafe { FreeConsole() };
    }
}

fn scan() -> Result<(), String> {
    let found = bt::scan(SCAN_SECS).map_err(|e| format!("scan failed: {e}"))?;
    if found.is_empty() {
        return Err("no JK-BMS seen".into());
    }
    println!("{}", list(&found));
    Ok(())
}

/// Whether the scan before a connect can stop: once the device `name` names is heard, for a
/// command that only reads. A second device with the same name, heard later, is then missed
/// (`pick` can refuse only what it sees), so a command that writes listens to the end.
fn heard(found: &[Found], name: &str, writes: bool) -> bool {
    !writes && found.iter().any(|f| named(f, name))
}

fn keys() {
    let note = |verified: bool| if verified { "" } else { ", not verified" };
    println!("{:<30} {:<4} {:<24} write", "key", "unit", "group");
    for f in FIELDS {
        let w = f.write.as_ref().map_or(String::new(), |w| {
            let g = match w.guard {
                Guard::Normal => "normal",
                Guard::Careful { .. } => "careful",
                Guard::Service { .. } => "service",
            };
            format!("0x{:02X} {g}{}", w.code, note(w.verified))
        });
        let line = format!("{:<30} {:<4} {:<24} {w}", f.key, f.unit, f.group);
        println!("{}", line.trim_end());
    }
    println!("\ncommands (jkpulse cmd NAME KEY [VALUE] [--confirm KEY] --service NAME):");
    for c in COMMANDS {
        println!("{:<30} 0x{:02X} service{}  {}", c.key, c.code, note(c.verified), c.label.0);
    }
}

/// `keys KEY`: the key and its label, its help (English) and the facts line under it.
fn key_help(key: &str) -> Result<String, String> {
    let label = match (field(key), fields::command(key)) {
        (Some(f), _) => f.label.0,
        (_, Some(c)) => c.label.0,
        _ => return Err(format!("unknown key {key:?} (`jkpulse keys` lists them)")),
    };
    let h = help(key).ok_or_else(|| format!("{key}: no help yet"))?;
    Ok(format!("{key}: {label}\n{}\n{}", h.text.0, facts(key, false).unwrap_or_default()))
}

fn known(key: &str) -> Result<&'static Field, String> {
    field(key).ok_or_else(|| format!("unknown key {key:?} (`jkpulse keys` lists them)"))
}

/// A connected BMS: its driver thread's channels and what came from it so far.
struct Dev {
    found: Found,
    tx: Sender<Request>,
    rx: Receiver<DeviceEvent>,
    /// The last frame of each type 0x01..=0x03.
    frames: [Option<Frame>; 3],
    ready: bool,
}

/// A failed connect attempt: its words, and whether another cannot help (`link::lasting`: the
/// module can never be used as it stands). A plain `String` is a passing failure.
struct Failed {
    text: String,
    lasting: bool,
}

impl From<String> for Failed {
    fn from(text: String) -> Failed {
        Failed { text, lasting: false }
    }
}

/// Calls `f` with the attempt number (from 1) until it succeeds or `n` attempts have failed,
/// `pause` apart. Each failure but the last is reported on stderr; the last is returned. A
/// lasting failure is returned at once, whatever attempt it came on. `n` = `FOREVER` never gives
/// up on a passing one.
fn with_retries<T, E: Into<Failed>>(
    n: usize,
    pause: Duration,
    mut f: impl FnMut(usize) -> Result<T, E>,
) -> Result<T, String> {
    for attempt in 1..n {
        match f(attempt) {
            Ok(v) => return Ok(v),
            Err(e) => {
                let e: Failed = e.into();
                if e.lasting {
                    return Err(e.text);
                }
                let count = match n {
                    FOREVER => String::new(),
                    _ => format!(" ({}/{n})", attempt + 1),
                };
                eprintln!("connect failed: {}; trying again{count}", e.text);
                std::thread::sleep(pause);
            }
        }
    }
    f(n.max(1)).map_err(|e| e.into().text)
}

/// Scans for the device `name` names (`heard` says how long), and picks it.
fn find(name: &str, writes: bool) -> Result<Found, String> {
    let found = bt::scan_until(FIND_SECS, |f| heard(f, name, writes));
    let found = found.map_err(|e| format!("scan failed: {e}"))?;
    Ok(pick(&found, name)?.clone())
}

/// What a failed `bt::open` of device `id` says, and whether it is lasting.
fn cannot_connect(id: &str, e: &std::io::Error) -> Failed {
    Failed { text: format!("cannot connect to {id}: {e}"), lasting: jkpulse::link::lasting(e) }
}

/// Opens the link to `f` and starts its driver.
fn start(f: &Found) -> Result<Dev, Failed> {
    eprintln!("connecting to {} ({})", f.name, f.id);
    let link = bt::open(f).map_err(|e| cannot_connect(&f.id, &e))?;
    let (tx, requests) = channel();
    let (events, rx) = channel();
    std::thread::spawn(move || drive(link, requests, events));
    Ok(Dev { found: f.clone(), tx, rx, frames: Default::default(), ready: false })
}

/// One attempt: the scan, the device `name` names, the link. `watch` repeats it until it works.
fn connect(name: &str) -> Result<Dev, Failed> {
    start(&find(name, false)?)
}

/// `find` once, then `attempt` on what it found, up to `n` times (`with_retries`). Only the
/// attempts are repeated: a `find` error (a NAME that matches no device or several) ends the
/// command at once, with the list of what was seen.
fn connect_with<F, T, E: Into<Failed>>(
    find: impl FnOnce() -> Result<F, String>,
    n: usize,
    pause: Duration,
    mut attempt: impl FnMut(&F) -> Result<T, E>,
) -> Result<T, String> {
    let found = find()?;
    with_retries(n, pause, |_| attempt(&found))
}

/// The scan once, then up to `ATTEMPTS` times the link and the wait for the handshake and a
/// frame of each block in `need`. The handshake reads go out, but no user request is queued
/// before this returns, so an attempt repeated can never repeat a write.
fn connect_ready(name: &str, need: &[Block], writes: bool) -> Result<Dev, String> {
    let ready = |d: &mut Dev| d.wait_ready(need);
    connect_with_ready(|| find(name, writes), ATTEMPTS, RETRY, start, ready)
}

/// `connect_with` over two steps: `open` the link, then wait until it is `ready`. Once a link has
/// opened in this command, a lasting kind on a later try is passing, as in the hub
/// (`Device::opened`): the module worked, so it is the OS stack failing.
fn connect_with_ready<F, D>(
    find: impl FnOnce() -> Result<F, String>,
    n: usize,
    pause: Duration,
    mut open: impl FnMut(&F) -> Result<D, Failed>,
    mut ready: impl FnMut(&mut D) -> Result<(), String>,
) -> Result<D, String> {
    let mut opened = false;
    connect_with(find, n, pause, |f| -> Result<D, Failed> {
        let mut d = open(f).map_err(|e| Failed { lasting: e.lasting && !opened, ..e })?;
        opened = true;
        ready(&mut d)?;
        Ok(d)
    })
}

impl Dev {
    /// The next event within `wait`, noted first: frames kept, Ready seen. A driver gone without
    /// a word counts as a lost link.
    fn next(&mut self, wait: Duration) -> Option<DeviceEvent> {
        let e = match self.rx.recv_timeout(wait) {
            Ok(e) => e,
            Err(RecvTimeoutError::Timeout) => return None,
            Err(RecvTimeoutError::Disconnected) => DeviceEvent::Lost { in_flight: None },
        };
        match &e {
            DeviceEvent::Session(Event::Frame(f)) if (1..=3).contains(&f[4]) => {
                self.frames[f[4] as usize - 1] = Some(f.clone());
            }
            DeviceEvent::Session(Event::Ready) => self.ready = true,
            _ => {}
        }
        Some(e)
    }

    /// The next event before `until`; `None` once it has passed.
    fn before(&mut self, until: Instant) -> Option<DeviceEvent> {
        let left = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?;
        self.next(left)
    }

    fn frame(&self, b: Block) -> Option<&Frame> {
        self.frames[b as usize - 1].as_ref()
    }

    /// What the device speaks, or why that is not known: as its frames say (`drive` told it).
    fn protocol(&self) -> Option<Result<Protocol, Unknown>> {
        self.frames.iter().flatten().find_map(Frame::protocol)
    }

    /// `info`'s and `get`'s line for `f` (`line`); `Err` when the BMS does not send it.
    fn line(&self, f: &Field, reveal: bool) -> Result<String, String> {
        let frame = self.read(f.block)?;
        if frame.reports(f) {
            return Ok(line(f, frame, reveal));
        }
        let speaks = match self.protocol() {
            Some(Ok(p)) => p.to_string(),
            Some(Err(why)) => return Err(unknown(why)),
            None => "protocol not told".into(),
        };
        let version = known("firmware_version")?;
        let firmware = version.show(self.read(Block::Info)?, false);
        Err(format!("{}: this BMS does not report it ({speaks}, firmware {firmware})", f.key))
    }

    /// `frame` of a block that was waited for; `Err` with the reason when the protocol is not
    /// known: only an info frame comes then.
    fn read(&self, b: Block) -> Result<&Frame, String> {
        self.frame(b).ok_or_else(|| match self.protocol() {
            Some(Err(why)) => unknown(why),
            _ => "the BMS did not send what was asked".into(),
        })
    }

    /// The lock (`guard::writable`): whether `req` may go to this device at all.
    fn may_send(&self, req: &Request) -> Result<(), String> {
        let bytes = |b| self.frame(b).map(|f| &**f);
        let (settings, info) = (bytes(Block::Settings), bytes(Block::Info));
        writable(req, self.protocol(), settings, info).map_err(closed)
    }

    /// Waits for the handshake and a frame of each block in `need`; of a device whose protocol
    /// is not known, for the handshake alone.
    fn wait_ready(&mut self, need: &[Block]) -> Result<(), String> {
        let until = Instant::now() + READY_WAIT;
        let came = |d: &Dev| need.iter().all(|&b| d.frame(b).is_some());
        while !(self.ready && (came(self) || matches!(self.protocol(), Some(Err(_))))) {
            match self.before(until) {
                None => return Err("the BMS did not complete the handshake in time".into()),
                Some(DeviceEvent::Lost { .. }) => {
                    return Err("link lost before the BMS was ready".into());
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// Sends `req` and prints the BMS's answer; for a write (`f`, `v`), also the value read back
    /// from the next frame of `f`'s block. `Ok` only when the BMS accepted the request and, for
    /// a write, `v` was read back; for a command, only when that answer is sure to be its own.
    fn send(&mut self, req: Request, write: Option<(&Field, &Value)>) -> Result<(), String> {
        let code = req.code();
        self.tx.send(req).map_err(|_| "link lost before the request was sent")?;
        let until = Instant::now() + ANSWER_WAIT;
        let (answer, certain) = loop {
            match self.before(until) {
                Some(DeviceEvent::Session(Event::Ack { code: c, status, certain }))
                    if c == code =>
                {
                    break (Some(status), certain);
                }
                Some(DeviceEvent::Session(Event::NoAnswer { code: c })) if c == code => {
                    break (None, true);
                }
                Some(DeviceEvent::Refused { code: c, why }) if c == code => {
                    return Err(closed(why));
                }
                Some(DeviceEvent::Lost { .. }) => return Err(format!("link lost; {UNKNOWN}")),
                None => return Err(format!("no answer in time; {UNKNOWN}")),
                Some(_) => {}
            }
        };
        let said = match answer {
            Some(AckStatus::Accepted) => "accepted".to_string(),
            Some(AckStatus::OutOfRange) => "out of range".into(),
            Some(AckStatus::Unsupported) => "not supported".into(),
            Some(AckStatus::Other(a, b)) => format!("unknown answer {a:02X} {b:02X}"),
            None => "no answer".into(),
        };
        // An ack carries no code: after a request that got no answer or went twice, the ack
        // taken as this one's may be that request's.
        let maybe = if certain { "" } else { " (this answer may belong to an earlier request)" };
        println!("BMS: {said}{maybe}");
        let accepted = answer == Some(AckStatus::Accepted);
        let Some((f, v)) = write else {
            return match (accepted, certain) {
                (true, true) => Ok(()),
                (false, true) => Err(format!("the BMS answered: {said}")),
                (_, false) => Err(format!(
                    "whether the BMS ran it is unknown: the answer may belong to an earlier \
                     request; check the BMS"
                )),
            };
        };
        // An answer that may be another request's decides nothing: the read-back does.
        if answer.is_some() && !accepted && certain {
            let get = format!("jkpulse get NAME {}", f.key);
            return Err(format!("not written: the BMS answered: {said} (read it back: {get})"));
        }
        // Only a frame that came after the answer counts: the session asks for one (0x96) after
        // an accepted write and after no answer.
        let until = Instant::now() + READBACK_WAIT;
        let back = loop {
            match self.before(until) {
                Some(DeviceEvent::Session(Event::Frame(fr))) if fr[4] == f.block as u8 => break fr,
                Some(DeviceEvent::Session(Event::NoAnswer { code: 0x96 })) | None => {
                    return Err(format!("{said}, but nothing was read back: read it back"));
                }
                Some(DeviceEvent::Lost { .. }) => {
                    return Err(format!("{said}, but the link was lost before the read-back"));
                }
                Some(_) => {}
            }
        };
        // In whole steps, as it was sent.
        let same = f.same(&f.read(&back), v);
        let how = if same { "as written" } else { "NOT as written" };
        println!("read back: {} ({how})", worded(f, &f.read(&back), f.show(&back, false)));
        let back = "the value read back is";
        match (accepted, same) {
            (true, true) => Ok(()),
            (true, false) => Err(format!("{said}, but {back} not the one written")),
            (false, true) => Err(format!("{said}, though {back} the one written")),
            (false, false) => Err(format!("{said}, and {back} not the one written")),
        }
    }
}

/// Where to write about a BMS whose protocol is not known.
const ISSUES: &str = "https://github.com/thebitrock/jk-pulse/issues";

/// What the user can do about a BMS whose protocol is not known. Not "the output of `info`": it
/// begins with the device's name and address (`start`), and the issues are public.
fn tell_us() -> String {
    format!(
        "Please tell us at {ISSUES}: the model and the versions `jkpulse info` prints and this \
         reason, without the Bluetooth name and address"
    )
}

/// Why nothing but the model and the versions can be read from a device, in the CLI's words.
fn unknown(why: Unknown) -> String {
    format!("the protocol of this BMS is not known: {}. {}", why.text(false), tell_us())
}

/// What the lock says of a request, in the CLI's words.
fn closed(why: Closed) -> String {
    let said = format!("not sent: {}", why.text(false));
    if let Closed::Unknown(_) = why { format!("{said} {}", tell_us()) } else { said }
}

/// A Careful or Service field's consequence, printed before the write is confirmed.
fn consequence(g: Guard) -> Option<String> {
    match g {
        Guard::Normal => None,
        Guard::Careful { why } => Some(format!("careful: {}", why.0)),
        Guard::Service { why } => Some(format!("service: {}", why.0)),
    }
}

/// What a write still needs, in the CLI's words: the flag that gives it.
fn needs(m: Missing, key: &str, name: &str) -> String {
    match m {
        Missing::ReadOnly => format!("{key} is read only"),
        Missing::Confirm { careful: true } => {
            format!("not sent: a Careful field needs --confirm {key}")
        }
        Missing::Confirm { careful: false } => {
            format!("not sent: a write with a warning needs --confirm {key}")
        }
        Missing::Name => format!("not sent: a Service action needs the name: --service {name:?}"),
        Missing::NoName => {
            "not sent: this device advertises no name to confirm a Service action".into()
        }
        Missing::Toggle(Toggle::Running) => {
            let why = "a second 0x6B may cancel it (emergency_off ends it)";
            format!("not sent: the emergency start is running: {why}")
        }
        Missing::Toggle(Toggle::Stopped) => {
            let why = "0x6B may start it (emergency_on starts it)";
            format!("not sent: the emergency start is not running: {why}")
        }
        Missing::Toggle(Toggle::Unknown) => {
            "not sent: no telemetry: the emergency start's time left is unknown".into()
        }
    }
}

/// A typed value as `show` prints one: with its unit, a passcode masked.
fn shown(f: &Field, v: &Value) -> String {
    match v {
        _ if f.secret => MASK.into(),
        Value::Text(s) => s.clone(),
        Value::Num(n) if f.unit.is_empty() => n.to_string(),
        Value::Num(n) => format!("{n} {}", f.unit),
    }
}

/// `shown` (`v` as shown) with `v`'s name after it when it is a code: "21 (Not in the JK
/// app's list: …)", "1 (On)" (`Field::word`, the window's words too).
fn worded(f: &Field, v: &Value, shown: String) -> String {
    match v {
        &Value::Num(n) => match f.word(n, false) {
            Some(w) => format!("{shown} ({w})"),
            None => shown,
        },
        Value::Text(_) => shown,
    }
}

/// `info`'s and `get`'s line for `f` in its frame: `key = value`, `key = value (name)` for a
/// code; a passcode masked unless `reveal`.
fn line(f: &Field, frame: &[u8; 300], reveal: bool) -> String {
    format!("{} = {}", f.key, worded(f, &f.read(frame), f.show(frame, reveal)))
}

fn info(name: &str, reveal: bool) -> Result<(), String> {
    let d = connect_ready(name, &[Block::Settings, Block::Info], false)?;
    let (lines, ok) = info_lines(&d, reveal);
    for l in lines {
        println!("{l}");
    }
    ok
}

/// What `info` prints, and how it ends: the protocol and every field outside the telemetry that
/// the BMS sends; of an unknown protocol the model and the versions, then `Err` with the reason.
fn info_lines(d: &Dev, reveal: bool) -> (Vec<String>, Result<(), String>) {
    let protocol = match d.protocol() {
        Some(Ok(p)) => p,
        told => {
            let rows = ["model", "hardware_version", "firmware_version"];
            let rows = rows.iter().filter_map(|k| d.line(field(k)?, reveal).ok()).collect();
            let why = told.and_then(Result::err).map(unknown);
            return (rows, Err(why.unwrap_or("the BMS did not send what was asked".into())));
        }
    };
    let sent = |f: &&Field| {
        f.block != Block::Telemetry && d.frame(f.block).is_some_and(|x| x.reports(f))
    };
    let rows = FIELDS.iter().filter(sent).filter_map(|f| d.line(f, reveal).ok());
    (std::iter::once(format!("protocol = {protocol}")).chain(rows).collect(), Ok(()))
}

fn get(name: &str, keys: &[&str]) -> Result<(), String> {
    let fs = keys.iter().map(|k| known(k)).collect::<Result<Vec<_>, _>>()?;
    // The info frame too: a refusal names the firmware.
    let need: Vec<Block> = fs.iter().map(|f| f.block).chain([Block::Info]).collect();
    let d = connect_ready(name, &need, false)?;
    for l in get_lines(&d, &fs)? {
        println!("{l}");
    }
    Ok(())
}

/// What `get` prints: all of `fs`, or nothing and why when the BMS does not send one of them.
fn get_lines(d: &Dev, fs: &[&Field]) -> Result<Vec<String>, String> {
    fs.iter().map(|f| d.line(f, false)).collect()
}

fn set(
    name: &str,
    key: &str,
    value: &str,
    confirm: Option<&str>,
    service: Option<&str>,
) -> Result<(), String> {
    let f = known(key)?;
    let v = f.parse(value)?;
    let req = f.request(&v)?;
    let mut d = connect_ready(name, &[Block::Settings, Block::Info, f.block], true)?;
    set_on(&mut d, f, &v, req, confirm, service)
}

/// `set` on a device that is ready: the lock first, then the guards, then `req` (`v` to `f`).
fn set_on(
    d: &mut Dev,
    f: &Field,
    v: &Value,
    req: Request,
    confirm: Option<&str>,
    service: Option<&str>,
) -> Result<(), String> {
    d.may_send(&req)?;
    let frames = (d.read(Block::Settings)?, d.read(Block::Info)?);
    let (lines, ok) = before_set(f, v, frames, confirm, service, &d.found.name);
    for l in lines {
        println!("{l}");
    }
    ok?;
    d.send(req, Some((f, v)))
}

/// What `set` prints before it sends `v` to `f`, judged with the frames read (`settings`,
/// `info`): was → becomes, the notes, the consequence, every warning; and whether it may send:
/// the guards (`guard_ok`), `Err` with the flag that is missing.
fn before_set(
    f: &Field,
    v: &Value,
    (settings, info): (&Frame, &Frame),
    confirm: Option<&str>,
    service: Option<&str>,
    name: &str,
) -> (Vec<String>, Result<(), String>) {
    let Some(w) = f.write.as_ref() else { return (vec![], Err(format!("{} is read only", f.key))) };
    let frame = if f.block == Block::Info { info } else { settings };
    let was = worded(f, &f.read(frame), f.show(frame, false));
    let warnings = f.warnings(v, settings, info);
    let mut lines = vec![format!("{}: {was} → {}", f.key, worded(f, v, shown(f, v)))];
    if !w.verified {
        lines.push(format!("note: write 0x{:02X} is not verified on a device yet", w.code));
    }
    lines.extend(consequence(w.guard));
    lines.extend(warnings.iter().map(|x| format!("warning: {}", x.text(false))));
    let ok = guard_ok(f, &warnings, confirm, service, name).map_err(|m| needs(m, f.key, name));
    (lines, ok)
}

/// A number typed with `,` or `.` as the decimal point.
fn number(s: &str) -> Result<Value, String> {
    match s.trim().replace(',', ".").parse::<f64>() {
        Ok(n) if n.is_finite() => Ok(Value::Num(n)),
        _ => Err(format!("{s:?} is not a number")),
    }
}

fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn cmd(
    name: &str,
    key: &str,
    value: Option<&str>,
    confirm: Option<&str>,
    service: Option<&str>,
) -> Result<(), String> {
    let c = COMMANDS.iter().find(|c| c.key == key);
    let c = c.ok_or_else(|| format!("unknown command {key:?} (`jkpulse keys` lists them)"))?;
    let v = value.map(number).transpose()?;
    // `clock` with no value: now, taken when it is sent.
    let request = || match (c.key, &v) {
        ("clock", None) => command_request(c, Some(&Value::Num(unix_now().floor()))),
        _ => command_request(c, v.as_ref()),
    };
    request()?;
    // 0x6B may toggle: its time left first, from this link's telemetry.
    let need: &[Block] = match c.code {
        0x6B => &[Block::Info, Block::Telemetry],
        _ => &[Block::Info],
    };
    let mut d = connect_ready(name, need, true)?;
    cmd_on(&mut d, c, request, confirm, service)
}

/// `cmd` on a device that is ready: the lock first, then the guards, then `request` of `c`.
fn cmd_on(
    d: &mut Dev,
    c: &Command,
    request: impl Fn() -> Result<Request, String>,
    confirm: Option<&str>,
    service: Option<&str>,
) -> Result<(), String> {
    d.may_send(&request()?)?;
    let left = d.frame(Block::Telemetry).and_then(|t| match field("emergency_time_left")?.read(t) {
        Value::Num(n) => Some(n),
        Value::Text(_) => None,
    });
    let info = d.read(Block::Info)?;
    let (lines, ok) = before_cmd(c, info, left, confirm, service, &d.found.name);
    for l in lines {
        println!("{l}");
    }
    ok?;
    d.send(request()?, None)
}

/// What `cmd` prints before it sends `c`, judged with the info frame and, for the emergency
/// start, its time left (`left`): the label, the time left, the warning and note; and whether
/// it may send: the window's rules (`command_ok`), `Err` with the flag that is missing or why
/// it cannot go.
fn before_cmd(
    c: &Command,
    info: &[u8; 300],
    left: Option<f64>,
    confirm: Option<&str>,
    service: Option<&str>,
    name: &str,
) -> (Vec<String>, Result<(), String>) {
    let mut lines = vec![format!("{}: {}", c.key, c.label.0)];
    if c.code == 0x6B {
        let left = match left {
            None => "unknown".into(),
            Some(s) if s > 0.0 => format!("{s} s"),
            Some(_) => "0 s (not running)".into(),
        };
        lines.push(format!("time left: {left}"));
    }
    if !fields::listed(info, c.code) {
        let code = c.code;
        lines.push(format!(
            "warning: code 0x{code:02X} is not listed by this BMS: it may answer not supported"
        ));
    }
    if !c.verified {
        lines.push("note: this command is not verified on a device yet".into());
    }
    let ok = command_ok(c, info, left, confirm, service, name).map_err(|m| match m {
        Missing::Confirm { .. } => {
            format!("not sent: a command this BMS does not list needs --confirm {}", c.key)
        }
        m => needs(m, c.key, name),
    });
    (lines, ok)
}

fn watch(name: &str, csv: Option<&str>) -> Result<(), String> {
    let mut out = match csv {
        Some(p) => match csv::open_new(Path::new(p)) {
            Ok(file) => Some((p, file)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                return Err(format!("{p} already exists: pick another name or remove it"));
            }
            Err(e) => return Err(format!("{p}: {e}")),
        },
        None => None,
    };
    // A failed first link is a drop like any other: keep trying. A NAME that matches none or
    // several ends the command at once (once it has worked, a drop that finds none is retried).
    let mut d = connect_with(|| find(name, false), FOREVER, RETRY, start)?;
    let t0 = Instant::now();
    loop {
        let e = d.next(Duration::from_secs(60));
        // No telemetry will ever come.
        if let Some(Err(why)) = d.protocol() {
            return Err(unknown(why));
        }
        match e {
            Some(DeviceEvent::Session(Event::Frame(t))) if t[4] == Block::Telemetry as u8 => {
                println!("{:8.1} s  {}", t0.elapsed().as_secs_f64(), watch_line(&t));
                // Straight to the file, a row at a time: Ctrl-C loses nothing written.
                if let Some((p, file)) = &mut out {
                    let row = format!("{}\n", csv::row(unix_now(), &t));
                    file.write_all(row.as_bytes()).map_err(|e| format!("{p}: {e}"))?;
                }
            }
            Some(DeviceEvent::Lost { .. }) => {
                eprintln!("link lost, reconnecting");
                d = reconnect(name)?;
            }
            _ => {}
        }
    }
}

/// Connects to `name` again after a session that worked, however many attempts it takes (Ctrl-C
/// ends it).
fn reconnect(name: &str) -> Result<Dev, String> {
    reconnect_with(RETRY, || connect(name))
}

/// `reconnect` over any attempt: the module worked, so no failure is lasting any more (a lasting
/// kind now is the OS stack failing); only the first connect of `watch` stops on one.
fn reconnect_with<T>(
    pause: Duration,
    mut attempt: impl FnMut() -> Result<T, Failed>,
) -> Result<T, String> {
    with_retries(FOREVER, pause, |_| attempt().map_err(|f| f.text))
}

/// One telemetry frame in a line: pack V / A / W, SOC, cell min / max / delta, temperatures. A
/// part the BMS does not send is left out, and so is a temperature 1..5 with no sensor.
fn watch_line(t: &Frame) -> String {
    let sent = |k: &str| field(k).filter(|f| t.reports(f));
    let show = |name: &str, k: &str| Some(format!("{name}{}", sent(k)?.show(t, false)));
    // The lowest / highest cell: its voltage and number (the frame gives its index from 0).
    let cell = |name: &str, k: &str| match sent(k)?.read(t) {
        Value::Num(i) => {
            let n = i as usize + 1;
            Some(format!("{} #{n}", show(name, &format!("cell_{n:02}"))?))
        }
        Value::Text(_) => None,
    };
    let parts = [
        show("", "pack_voltage"),
        show("", "pack_current"),
        show("", "pack_power"),
        show("SOC ", "soc"),
        cell("min ", "cell_min_index"),
        cell("max ", "cell_max_index"),
        show("delta ", "cell_delta"),
        show("MOS ", "mos_temperature"),
    ];
    let sensors = (1..=5).map(|i| show(&format!("T{i} "), &format!("temperature_{i}")));
    let sensors = sensors.filter(|s| !s.as_ref().is_some_and(|s| s.ends_with(" NA")));
    parts.into_iter().chain(sensors).flatten().collect::<Vec<_>>().join("  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkpulse::fields::{byte, field};
    use jkpulse::frame::AckStatus;
    use jkpulse::session::Event;
    use std::sync::mpsc::channel;

    fn dev(name: &str, id: &str) -> Found {
        Found { name: name.into(), id: id.into(), rssi: Some(-70), random: false }
    }

    #[test]
    fn retries_until_it_works() {
        let mut calls = vec![];
        let r = with_retries(4, Duration::ZERO, |n| {
            calls.push(n);
            if n < 3 { Err(format!("fail {n}")) } else { Ok("up") }
        });
        assert_eq!(r, Ok("up"));
        assert_eq!(calls, [1, 2, 3], "stops at the first success");
    }

    #[test]
    fn retries_give_up_with_the_last_error() {
        let mut calls = 0;
        let r: Result<(), String> = with_retries(4, Duration::ZERO, |n| {
            calls += 1;
            Err(format!("fail {n}"))
        });
        assert_eq!(r, Err("fail 4".to_string()));
        assert_eq!(calls, 4);
    }

    /// A lasting failure (`link::lasting`: the module can never be used as it stands) is the
    /// answer at once: one call, no "trying again", for a command and for `watch` alike. A
    /// passing one before it is still retried.
    #[test]
    fn a_lasting_failure_is_never_retried() {
        for n in [1, ATTEMPTS, FOREVER] {
            let mut calls = 0;
            let r: Result<(), String> = with_retries(n, Duration::ZERO, |_| {
                calls += 1;
                Err(Failed { text: "no FFE1".into(), lasting: true })
            });
            assert_eq!((r, calls), (Err("no FFE1".to_string()), 1), "{n} attempts");
        }
        let mut calls = vec![];
        let r: Result<(), String> = with_retries(ATTEMPTS, Duration::ZERO, |k| {
            calls.push(k);
            Err(Failed { text: format!("try {k}"), lasting: k == 3 })
        });
        assert_eq!((r, calls), (Err("try 3".to_string()), vec![1, 2, 3]));
        // The scan's one go, then one link attempt.
        let mut tries = 0;
        let r: Result<(), String> = connect_with(|| Ok(()), FOREVER, Duration::ZERO, |_| {
            tries += 1;
            Err(Failed { text: "no FFE1".into(), lasting: true })
        });
        assert_eq!((r, tries), (Err("no FFE1".to_string()), 1));
    }

    /// A command's tries: once a link has opened for the device (and its wait failed), a lasting
    /// kind on a later try is passing, as in the hub (`Device::opened`): the module worked. A
    /// lasting kind on the first open still ends the command at once.
    #[test]
    fn a_command_retries_a_lasting_failure_after_an_open() {
        let (mut opens, mut waits) = (0, 0);
        let r = connect_with_ready(|| Ok(()), ATTEMPTS, Duration::ZERO, |_| {
            opens += 1;
            match opens {
                2 => Err(Failed { text: "no FFE1".into(), lasting: true }),
                _ => Ok(opens),
            }
        }, |&mut d| {
            waits += 1;
            if d == 1 { Err("no handshake".to_string()) } else { Ok(()) }
        });
        assert_eq!((r, opens, waits), (Ok(3), 3, 2));
        let mut opens = 0;
        let r: Result<(), String> = connect_with_ready(|| Ok(()), ATTEMPTS, Duration::ZERO, |_| {
            opens += 1;
            Err(Failed { text: "no FFE1".into(), lasting: true })
        }, |_| Ok(()));
        assert_eq!((r, opens), (Err("no FFE1".to_string()), 1));
    }

    /// `watch` after a session that worked keeps going whatever the failure: the module worked, so
    /// a lasting kind now is the OS stack failing. The first connect is another matter (above).
    #[test]
    fn watch_keeps_reconnecting_after_a_session_that_worked() {
        let mut calls = 0;
        let r = reconnect_with(Duration::ZERO, || {
            calls += 1;
            match calls {
                1 => Err(Failed { text: "no FFE1".into(), lasting: true }),
                2 => Err(Failed { text: "timed out".into(), lasting: false }),
                _ => Ok("up"),
            }
        });
        assert_eq!((r, calls), (Ok("up"), 3));
    }

    /// The kind decides, the text only says it: an unsupported module is lasting, a timeout or a
    /// device not seen is not; both name the device.
    #[test]
    fn a_connect_error_is_lasting_by_its_kind() {
        let words = "this module has separate write and notify FFE1 characteristics";
        let lasting = cannot_connect("id-1", &jkpulse::link::unsupported(words));
        assert!(lasting.lasting && lasting.text == format!("cannot connect to id-1: {words}"));
        for kind in [ErrorKind::TimedOut, ErrorKind::NotFound, ErrorKind::Other] {
            let e = cannot_connect("id-1", &std::io::Error::new(kind, words));
            assert!(!e.lasting && e.text.contains(words), "{kind:?}");
        }
    }

    #[test]
    fn a_wrong_name_is_never_retried() {
        let seen = [dev("JK-01", "id-1"), dev("JK-01", "id-2"), dev("JK-02", "id-3")];
        for n in [ATTEMPTS, FOREVER] {
            for name in ["JK-01", "JK-09"] {
                let (mut finds, mut tries) = (0, 0);
                let find = || {
                    finds += 1;
                    pick(&seen, name).cloned()
                };
                let r = connect_with(find, n, Duration::ZERO, |_| {
                    tries += 1;
                    Ok::<_, String>(())
                });
                // Ended at once, with the devices seen listed; nothing was opened.
                let e = r.unwrap_err();
                assert!(["id-1", "id-2", "id-3"].iter().all(|id| e.contains(id)), "{e}");
                assert_eq!((finds, tries), (1, 0), "{name} with {n} attempts");
            }
        }
    }

    #[test]
    fn only_the_link_is_retried() {
        for n in [ATTEMPTS, FOREVER] {
            let (mut finds, mut tries) = (0, 0);
            let r = connect_with(
                || {
                    finds += 1;
                    Ok("JK-01")
                },
                n,
                Duration::ZERO,
                |d| {
                    tries += 1;
                    if tries < 3 { Err("timed out".to_string()) } else { Ok(*d) }
                },
            );
            assert_eq!(r, Ok("JK-01"));
            assert_eq!((finds, tries), (1, 3), "scanned once, linked on the third try");
        }
        // Given up after `n` link failures: the last one is the error.
        let mut tries = 0;
        let r: Result<(), String> = connect_with(|| Ok(()), 4, Duration::ZERO, |_| {
            tries += 1;
            Err(format!("timed out {tries}"))
        });
        assert_eq!(r, Err("timed out 4".to_string()));
    }

    #[test]
    fn scan_stops_when_the_name_is_heard() {
        let seen = [dev("JK-01", "AA:BB:CC:00:00:01"), dev("JK-02", "AA:BB:CC:00:00:02")];
        // Nothing heard yet, or only other batteries: keep scanning.
        assert!(!heard(&[], "JK-02", false));
        assert!(!heard(&seen[..1], "JK-02", false));
        // The name, or the id (in any case, as `pick` takes it): done.
        assert!(heard(&seen, "JK-02", false));
        assert!(heard(&seen, "aa:bb:cc:00:00:02", false));
        // A prefix is no name.
        assert!(!heard(&seen, "JK", false));
        // Whatever stops the scan is what `pick` then finds.
        assert_eq!(pick(&seen, "JK-02"), Ok(&seen[1]));
    }

    #[test]
    fn a_write_scans_to_the_end() {
        let first = [dev("JK-01", "AA:BB:CC:00:00:01")];
        let both = [first[0].clone(), dev("JK-01", "AA:BB:CC:00:00:02")];
        // Heard, but a write keeps listening, so the second battery of that name is seen...
        assert!(!heard(&first, "JK-01", true));
        assert!(!heard(&both, "JK-01", true));
        // ...and `pick` refuses to choose between the two.
        assert!(pick(&both, "JK-01").is_err());
    }

    /// `keys KEY`: the label, the text and the facts line of a field, a wire slot and a
    /// command; a passcode's without a value; an unknown key refused.
    #[test]
    fn keys_prints_one_keys_help() {
        let ovp = key_help("cell_ovp").unwrap();
        let mut lines = ovp.lines();
        assert_eq!(lines.next(), Some("cell_ovp: Cell OVP (over-voltage protection)"));
        assert!(lines.next().unwrap().starts_with("Cell over-voltage protection."));
        assert!(lines.next().unwrap().starts_with("1.2…4.4 V · write: Careful"));
        assert_eq!(lines.next(), None);
        let wire = key_help("wire_resistance_17").unwrap();
        assert!(wire.contains("register 0x10C8, code 0x23"), "{wire}");
        let pass = key_help("bt_passcode").unwrap();
        assert!(pass.starts_with("bt_passcode: Bluetooth passcode\n"), "{pass}");
        let info: [u8; 300] = *include_bytes!("../tests/vectors/v19.30-info.bin");
        let Value::Text(code) = field("bt_passcode").unwrap().read(&info) else { panic!() };
        assert!(!pass.contains(code.as_str()), "{pass}");
        let restart = key_help("restart").unwrap();
        assert!(restart.starts_with("restart: Restart the BMS\n"), "{restart}");
        assert!(restart.ends_with("meaning: seen on a device"), "{restart}");
        let e = key_help("nope").unwrap_err();
        assert!(e.starts_with("unknown key \"nope\""), "{e}");
    }

    #[test]
    fn negative_values_are_not_options() {
        let args = |s: &str| parse_args(s.split(' ').map(String::from));
        let a = args("set JK-01 charge_utp -10 --confirm charge_utp").unwrap();
        assert_eq!(a.pos, ["set", "JK-01", "charge_utp", "-10"]);
        assert_eq!(a.opts.get("--confirm").map(String::as_str), Some("charge_utp"));
        assert!(args("info JK-01 --show-passcode").is_err());
        assert!(args("set JK-01 balance_trigger_delta 0.01 --confirm").is_err());
    }

    #[test]
    fn missing_flags_are_named() {
        let careful = needs(Missing::Confirm { careful: true }, "cell_count", "JK-01");
        assert!(careful.ends_with("a Careful field needs --confirm cell_count"), "{careful}");
        let k = "balance_trigger_delta";
        let warned = needs(Missing::Confirm { careful: false }, k, "JK-01");
        assert!(warned.ends_with("a write with a warning needs --confirm balance_trigger_delta"));
        let service = needs(Missing::Name, "restart", "JK-01");
        assert!(service.ends_with("--service \"JK-01\""), "{service}");
        // A Service field's consequence is printed before the name is asked for (ruling P12).
        let guard = |k: &str| field(k).unwrap().write.as_ref().unwrap().guard;
        let said = consequence(guard("emergency_duration")).unwrap();
        assert!(said.starts_with("service: Writing this value arms the emergency start"));
        let said = consequence(guard("cell_count")).unwrap();
        assert!(said.starts_with("careful: A wrong cell count"), "{said}");
        assert_eq!(consequence(guard("balance_trigger_delta")), None);
    }

    fn telemetry() -> [u8; 300] {
        *include_bytes!("../tests/vectors/v19.30-telemetry.bin")
    }

    #[test]
    fn watch_line_names_real_keys() {
        let line = watch_line(&Frame::from(telemetry()));
        assert!(!line.contains('?'), "{line}");
        assert!(line.contains("SOC") && line.contains(" V") && line.contains(" A"), "{line}");
    }

    /// `info` and `get`: `key = value (name)` for a code, the plain line for anything else; a
    /// passcode never named.
    #[test]
    fn lines_name_the_codes() {
        let info: [u8; 300] = *include_bytes!("../tests/vectors/v19.30-info.bin");
        let settings: [u8; 300] = *include_bytes!("../tests/vectors/v19.30-settings.bin");
        let at = |key: &str, frame: &[u8; 300]| line(field(key).unwrap(), frame, false);
        assert_eq!(at("uart1_protocol", &info), "uart1_protocol = 1 (JK BMS RS485 Modbus V1.0)");
        assert_eq!(at("buzzer_source", &info), "buzzer_source = 9 (MOSFET over-temperature)");
        let allowed = "uart1_protocols = 59131 (0, 1, 3–7, 9, 10, 13–15)";
        assert_eq!(at("uart1_protocols", &info), allowed);
        assert_eq!(at("charging_float_mode", &settings), "charging_float_mode = 1 (On)");
        assert_eq!(at("disable_temp_sensors", &settings), "disable_temp_sensors = 0 (No)");
        assert_eq!(at("port_switch", &settings), "port_switch = 0 (CAN)");
        assert_eq!(at("cell_count", &settings), "cell_count = 16");
        assert_eq!(at("cell_ovp", &settings), "cell_ovp = 3.600 V");
        assert_eq!(at("model", &info), "model = JK-PB2A16S20P");
        assert_eq!(at("bt_passcode", &info), format!("bt_passcode = {MASK}"));
        let t = telemetry();
        assert_eq!(at("charge_mos_on", &t), "charge_mos_on = 1 (On)");
        assert_eq!(at("alarms", &t), "alarms = 0 (none)");
        // `set`'s was → becomes: the value typed named the same way. The vector's UART2 at 21,
        // which only the BMS sets: its short name.
        assert_eq!(
            at("uart2_protocol", &info),
            "uart2_protocol = 21 (Set by the BMS when the address is 0)"
        );
        let f = field("uart1_protocol").unwrap();
        let v = f.parse("4").unwrap();
        assert_eq!(worded(f, &v, shown(f, &v)), "4 (PACE_RS485_Modbus_V1.3)");
    }

    /// A protocol this BMS does not offer for the port (0x14B4 does not enable 2): `set` names
    /// why and sends nothing without `--confirm`; one it offers, only the Careful confirm.
    #[test]
    fn set_of_an_unoffered_protocol_needs_confirm() {
        let info: [u8; 300] = *include_bytes!("../tests/vectors/v19.30-info.bin");
        let settings: [u8; 300] = *include_bytes!("../tests/vectors/v19.30-settings.bin");
        let f = field("uart1_protocol").unwrap();
        let frames = (&settings.into(), &info.into());
        let (lines, ok) = before_set(f, &f.parse("2").unwrap(), frames, None, None, "JK-TEST");
        assert_eq!(lines[0], "uart1_protocol: 1 (JK BMS RS485 Modbus V1.0) → 2 (NIU U SERIES)");
        let why = "warning: This BMS does not offer 2 here";
        assert!(lines.iter().any(|l| l.starts_with(why)), "{lines:?}");
        assert_eq!(ok, Err("not sent: a Careful field needs --confirm uart1_protocol".into()));
        let confirmed = before_set(f, &f.parse("2").unwrap(), frames, Some(f.key), None, "");
        assert_eq!(confirmed.1, Ok(()));
        let (lines, _) = before_set(f, &f.parse("4").unwrap(), frames, None, None, "JK-TEST");
        assert!(lines.iter().all(|l| !l.contains("does not offer")), "{lines:?}");
        // A Normal field with a list: its own list's value is free, one outside it is not.
        let f = field("buzzer_source").unwrap();
        let (_, ok) = before_set(f, &f.parse("4").unwrap(), frames, None, None, "JK-TEST");
        assert_eq!(ok, Ok(()));
        let (lines, ok) = before_set(f, &f.parse("15").unwrap(), frames, None, None, "JK-TEST");
        assert!(lines.iter().any(|l| l.contains("does not offer 15")), "{lines:?}");
        let warned = "not sent: a write with a warning needs --confirm buzzer_source";
        assert_eq!(ok, Err(warned.into()));
    }

    /// `cmd` follows the window's rules (`guard::command_ok`): the emergency start only the way
    /// its time left says, the time left printed first; `--confirm KEY` for a code this BMS does
    /// not list; the name.
    #[test]
    fn cmd_follows_the_windows_guards() {
        let info: [u8; 300] = *include_bytes!("../tests/vectors/v19.30-info.bin");
        let c = |k| fields::command(k).unwrap();
        let name = Some("JK-TEST");
        let before = |k, left, confirm| before_cmd(c(k), &info, left, confirm, name, "JK-TEST");
        let (lines, ok) = before("emergency_on", Some(754.0), None);
        assert_eq!(lines[1], "time left: 754 s", "{lines:?}");
        let e = ok.unwrap_err();
        assert!(e.starts_with("not sent: the emergency start is running"), "{e}");
        assert!(e.contains("emergency_off"), "{e}");
        let (lines, ok) = before("emergency_off", Some(0.0), Some("emergency_off"));
        assert_eq!(lines[1], "time left: 0 s (not running)", "{lines:?}");
        assert!(ok.unwrap_err().starts_with("not sent: the emergency start is not running"));
        let (lines, ok) = before("emergency_on", None, None);
        assert_eq!(lines[1], "time left: unknown", "{lines:?}");
        assert!(ok.unwrap_err().contains("time left is unknown"));
        assert_eq!(before("emergency_on", Some(0.0), None).1, Ok(()));
        assert_eq!(before("emergency_off", Some(754.0), None).1, Ok(()));
        // 0x66 is not listed on V19.30: a warning, then `--confirm restart`.
        let (lines, ok) = before("restart", None, None);
        let warned = "warning: code 0x66 is not listed by this BMS: it may answer not supported";
        assert!(lines.iter().any(|l| l == warned), "{lines:?}");
        assert!(lines.iter().all(|l| !l.starts_with("time left")), "{lines:?}");
        let need = "not sent: a command this BMS does not list needs --confirm restart";
        assert_eq!(ok, Err(need.into()));
        assert_eq!(before("restart", None, Some("cell_ovp")).1, Err(need.into()));
        assert_eq!(before("restart", None, Some("restart")).1, Ok(()));
        // The name, as before.
        let c = c("restart");
        let ok = before_cmd(c, &info, None, Some("restart"), None, "JK-TEST").1;
        let need = "not sent: a Service action needs the name: --service \"JK-TEST\"";
        assert_eq!(ok, Err(need.into()));
    }

    /// Settings frame with `balance_trigger_delta` (0x1014, u32 mV) = `mv`.
    fn settings(mv: u32) -> DeviceEvent {
        let mut f = *include_bytes!("../tests/vectors/v19.30-settings.bin");
        let i = byte(Block::Settings, 0x1014);
        f[i..i + 4].copy_from_slice(&mv.to_le_bytes());
        DeviceEvent::Session(Event::Frame(Frame::from(f)))
    }

    fn ack(code: u8, status: AckStatus) -> DeviceEvent {
        DeviceEvent::Session(Event::Ack { code, status, certain: true })
    }

    /// An ack the session cannot tie to its request for sure (`Event::Ack::certain`).
    fn maybe_ack(code: u8, status: AckStatus) -> DeviceEvent {
        DeviceEvent::Session(Event::Ack { code, status, certain: false })
    }

    /// A device whose events are `events`, then a lost link (never a wait), and what was sent.
    fn device(events: Vec<DeviceEvent>) -> (Dev, Receiver<Request>) {
        let (tx, req_rx) = channel();
        let (ev_tx, rx) = channel();
        for e in events {
            ev_tx.send(e).unwrap();
        }
        drop(ev_tx);
        let frames = Default::default();
        (Dev { found: dev("JK-01", "id-1"), tx, rx, frames, ready: true }, req_rx)
    }

    /// Writes balance_trigger_delta = 0.010 V to a device whose events are `events`.
    fn write_010(events: Vec<DeviceEvent>) -> Result<(), String> {
        write(events, "0,010 V")
    }

    /// Writes balance_trigger_delta = `typed` to a device whose events are `events`.
    fn write(events: Vec<DeviceEvent>, typed: &str) -> Result<(), String> {
        let (mut d, req_rx) = device(events);
        let f = field("balance_trigger_delta").unwrap();
        let v = f.parse(typed).unwrap();
        let req = f.request(&v).unwrap();
        let r = d.send(req, Some((f, &v)));
        assert_eq!(req_rx.try_recv(), Ok(req), "the write was sent once");
        assert!(req_rx.try_recv().is_err());
        r
    }

    #[test]
    fn write_ok_only_when_accepted_and_read_back() {
        let ok = AckStatus::Accepted;
        assert_eq!(write_010(vec![ack(0x06, ok), settings(10)]), Ok(()));
        // An ack of another request is not this write's.
        assert_eq!(write_010(vec![ack(0x96, ok), ack(0x06, ok), settings(10)]), Ok(()));
        // Read back another value.
        assert!(write_010(vec![ack(0x06, ok), settings(5)]).is_err());
        // A frame from before the ack is no read-back: the one after it counts.
        assert!(write_010(vec![settings(10), ack(0x06, ok), settings(5)]).is_err());
        // Refused, or no answer (even if the value is there after all).
        assert!(write_010(vec![ack(0x06, AckStatus::OutOfRange)]).is_err());
        let no_answer = DeviceEvent::Session(Event::NoAnswer { code: 0x06 });
        assert!(write_010(vec![no_answer, settings(10)]).is_err());
        // The link dies with the write in flight: unknown, never "accepted".
        let e = write_010(vec![DeviceEvent::Lost { in_flight: Some(0x06) }]).unwrap_err();
        assert!(e.contains("may or may not have been applied: read it back"), "{e}");
        // Accepted, then lost before the read-back.
        let lost = DeviceEvent::Lost { in_flight: Some(0x96) };
        assert!(write_010(vec![ack(0x06, ok), lost]).is_err());
        // An answer that may be another request's: the read-back decides.
        assert_eq!(write_010(vec![maybe_ack(0x06, ok), settings(10)]), Ok(()));
        assert!(write_010(vec![maybe_ack(0x06, ok), settings(5)]).is_err());
        let e = write_010(vec![maybe_ack(0x06, AckStatus::OutOfRange), settings(5)]).unwrap_err();
        assert!(e.starts_with("out of range, and the value read back"), "{e}");
        // Compared in whole steps (M3): typed within float noise of 10 mV, sent as 10.
        assert_eq!(write(vec![ack(0x06, ok), settings(10)], "0.0100000001"), Ok(()));
        // A sure refusal reads nothing back by itself: the message says how to.
        let e = write_010(vec![ack(0x06, AckStatus::OutOfRange)]).unwrap_err();
        assert!(e.ends_with("(read it back: jkpulse get NAME balance_trigger_delta)"), "{e}");
    }

    /// `restart` sent to a device whose events are `events`.
    fn restart(events: Vec<DeviceEvent>) -> Result<(), String> {
        let (mut d, req_rx) = device(events);
        let c = COMMANDS.iter().find(|c| c.key == "restart").unwrap();
        let req = command_request(c, None).unwrap();
        let r = d.send(req, None);
        assert_eq!(req_rx.try_recv(), Ok(req), "the command was sent once");
        r
    }

    #[test]
    fn command_ok_only_when_its_own_answer_accepts_it() {
        assert_eq!(restart(vec![ack(0x66, AckStatus::Accepted)]), Ok(()));
        assert!(restart(vec![ack(0x66, AckStatus::Unsupported)]).is_err());
        // An ack that may be an earlier request's: never "accepted", whatever it says.
        for st in [AckStatus::Accepted, AckStatus::OutOfRange] {
            let e = restart(vec![maybe_ack(0x66, st)]).unwrap_err();
            assert!(e.contains("may belong to an earlier request"), "{e}");
        }
    }

    /// A BMS on a link: it answers 0x97 and 0x96 with its frames (settings, telemetry, info), and
    /// any write with "accepted" and the same settings again. What it is sent is kept.
    struct Bms {
        frames: [[u8; 300]; 3],
        pending: std::collections::VecDeque<Vec<u8>>,
        sent: Sender<u8>,
    }

    impl jkpulse::link::Link for Bms {
        fn send(&mut self, req: &Request) -> std::io::Result<()> {
            let _ = self.sent.send(req.code());
            let [settings, telemetry, info] = self.frames.map(|f| f.to_vec());
            let mut ack = vec![0xAA, 0x55, 0x90, 0xEB, 0xC8, 1, 1];
            ack.resize(19, 0);
            ack.push(ack.iter().fold(0, |a: u8, b| a.wrapping_add(*b)));
            self.pending.extend(match req.code() {
                0x97 => vec![info, ack],
                0x96 => vec![settings, info, ack, telemetry],
                _ => vec![ack],
            });
            Ok(())
        }

        fn recv(&mut self, wait: Duration) -> std::io::Result<Option<Vec<u8>>> {
            if self.pending.is_empty() {
                std::thread::sleep(wait.min(Duration::from_millis(5)));
            }
            Ok(self.pending.pop_front())
        }
    }

    /// A device of these frames, ready as a command waits for it, and the codes it was sent.
    fn ready(frames: [[u8; 300]; 3]) -> (Dev, Receiver<u8>) {
        let (sent, codes) = channel();
        let bms = Bms { frames, pending: Default::default(), sent };
        let (tx, requests) = channel();
        let (events, rx) = channel();
        std::thread::spawn(move || drive(Box::new(bms), requests, events));
        let found = dev("JK-TEST", "id-1");
        let mut d = Dev { found, tx, rx, frames: Default::default(), ready: false };
        d.wait_ready(&[Block::Settings, Block::Info, Block::Telemetry]).unwrap();
        (d, codes)
    }

    fn vectors(name: &str) -> [[u8; 300]; 3] {
        ["settings", "telemetry", "info"].map(|kind| {
            let path = format!("{}/tests/vectors/{name}-{kind}.bin", env!("CARGO_MANIFEST_DIR"));
            // Not `unwrap` on the length: it would print the bytes.
            <[u8; 300]>::try_from(std::fs::read(path).unwrap())
                .unwrap_or_else(|b| panic!("{name}-{kind}: {} bytes, not 300", b.len()))
        })
    }

    /// `set` and `cmd` over a whole session, with every flag given: an older BMS or one of an
    /// unknown protocol is sent the two reads and nothing else, and the reason is told. The
    /// same commands do reach a V19.30.
    #[test]
    fn set_and_cmd_write_only_to_a_jk02_32s() {
        let f = field("balance_trigger_delta").unwrap();
        let c = fields::command("restart").unwrap();
        let both = |frames, flags: bool| {
            let (mut d, codes) = ready(frames);
            // The value it has: the read-back is the same settings frame.
            let v = f.read(&vectors("v19.30")[0]);
            let given = |s| Some(s).filter(|_| flags);
            let (req, name) = (f.request(&v).unwrap(), given("JK-TEST"));
            let set = set_on(&mut d, f, &v, req, given(f.key), name);
            let cmd = cmd_on(&mut d, c, || command_request(c, None), given(c.key), name);
            (set, cmd, codes.try_iter().filter(|c| !matches!(c, 0x96 | 0x97)).collect::<Vec<_>>())
        };
        assert_eq!(both(vectors("v19.30"), true), (Ok(()), Ok(()), vec![0x06, 0x66]));
        let older = "not sent: This BMS speaks an older protocol; JK Pulse only reads it so far.";
        for name in ["jk02_24s-10.07", "jk02_24s-7.1", "jk04-3.3"] {
            // Without the flags too: the user is not asked for one that would not help.
            for flags in [true, false] {
                let (set, cmd, sent) = both(vectors(name), flags);
                assert_eq!((set, cmd), (Err(older.into()), Err(older.into())), "{name}");
                assert!(sent.is_empty(), "{name}: {sent:02X?}");
            }
        }
        let (set, cmd, sent) = both(no_protocol(), true);
        for e in [set.unwrap_err(), cmd.unwrap_err()] {
            let why = "not sent: JK Pulse does not know the protocol of this BMS";
            assert!(e.starts_with(why) && e.contains(ISSUES), "{e}");
        }
        assert!(sent.is_empty(), "{sent:02X?}");
    }

    /// V19.30 frames with byte 298 a number no protocol has.
    fn no_protocol() -> [[u8; 300]; 3] {
        let mut frames = vectors("v19.30");
        frames[2][298] = 3;
        frames[2][299] = frames[2][..299].iter().fold(0, |a, b| a.wrapping_add(*b));
        frames
    }

    /// A BMS of an unknown protocol is ready without its settings, and a command that wants them
    /// ends with the reason: no wait for a frame that never comes, no panic.
    #[test]
    fn an_unknown_protocol_is_told_not_waited_for() {
        let (d, _codes) = ready(no_protocol());
        assert!(d.read(Block::Info).is_ok());
        let e = d.read(Block::Settings).unwrap_err();
        let why = "the protocol of this BMS is not known: ";
        assert!(e.starts_with(why) && e.contains(ISSUES), "{e}");
    }

    /// The keys of `info`'s lines.
    fn keys_of(lines: &[String]) -> Vec<&str> {
        lines.iter().map(|l| l.split(" = ").next().unwrap()).collect()
    }

    /// `info` of a V19.30: the protocol, then every row there is, as before; `watch` and `get`
    /// leave nothing out.
    #[test]
    fn a_v19_30_shows_everything() {
        let (d, _codes) = ready(vectors("v19.30"));
        let [settings, _, info] = vectors("v19.30");
        let (lines, ok) = info_lines(&d, false);
        assert_eq!(ok, Ok(()));
        let shown = FIELDS.iter().filter(|f| f.block != Block::Telemetry);
        let all = shown.map(|f| {
            line(f, if f.block == Block::Info { &info } else { &settings }, false)
        });
        let want: Vec<String> = std::iter::once("protocol = JK02_32S".into()).chain(all).collect();
        assert_eq!(lines, want);
        assert_eq!(
            watch_line(d.read(Block::Telemetry).unwrap()),
            "53.229 V  0.000 A  0.000 W  SOC 98 %  min 3.326 V #1  max 3.328 V #8  delta 0.002 V  \
             MOS 21.4 °C  T1 20.0 °C  T2 20.1 °C  T3 21.4 °C  T4 19.9 °C  T5 20.1 °C"
        );
        let every: Vec<&Field> = FIELDS.iter().collect();
        assert_eq!(get_lines(&d, &every).unwrap().len(), FIELDS.len());
    }

    /// `info` of an older BMS: what it sends and nothing else, its protocol first.
    #[test]
    fn info_leaves_out_what_is_not_sent() {
        let of = |name: &str| {
            let (lines, ok) = info_lines(&ready(vectors(name)).0, false);
            assert_eq!(ok, Ok(()), "{name}");
            lines
        };
        assert_eq!(of("jk04-3.3"), [
            "protocol = JK04",
            "cell_count = 16",
            "balancer_enable = 1 (On)",
            "balance_trigger_delta = 0.005 V",
            "max_balance_current = 2.000 A",
            "power_off_voltage = 3.000 V",
            "model = JK-B2A16S",
            "hardware_version = 3.0",
            "firmware_version = 3.3.0",
            "total_run_time = 36867600 s",
            "power_on_count = 19",
            "bt_name = JK-TEST",
            "bt_passcode = ••••••",
        ]);
        let lines = of("jk02_24s-10.07");
        assert_eq!(lines[0], "protocol = JK02_24S");
        let keys = keys_of(&lines);
        for k in ["model", "serial", "cell_count", "cell_ovp", "wire_resistance_24"] {
            assert!(keys.contains(&k), "{k}");
        }
        for k in ["max_cells", "rtc", "soc_100_voltage", "cell_rcv", "smart_sleep_voltage",
            "wire_resistance_25", "uart1_protocol", "port_switch"] {
            assert!(field(k).is_some() && !keys.contains(&k), "{k}");
        }
        let lines = of("v11.17");
        assert_eq!(lines[0], "protocol = JK02_32S");
        let keys = keys_of(&lines);
        for k in ["model", "wire_resistance_32", "cell_count"] {
            assert!(keys.contains(&k), "{k}");
        }
        for k in ["smart_sleep_voltage", "cell_rcv", "heating_start", "discharge_utp", "max_cells",
            "uart1_protocol", "rcv_time", "emergency_duration", "mptl_version"] {
            assert!(field(k).is_some() && !keys.contains(&k), "{k}");
        }
    }

    /// `watch` of an older BMS: the parts it sends, and no zero for the others.
    #[test]
    fn watch_leaves_out_what_is_not_sent() {
        let of = |name| watch_line(ready(vectors(name)).0.read(Block::Telemetry).unwrap());
        assert_eq!(of("jk04-3.3"), "53.800 V  min 3.357 V #2  max 3.367 V #1  delta 0.010 V");
        assert_eq!(
            of("jk02_24s-10.07"),
            "78.735 V  0.000 A  0.000 W  SOC 85 %  min 3.280 V #4  max 3.284 V #1  delta 0.005 V  \
             MOS 23.4 °C  T1 20.7 °C  T2 20.7 °C"
        );
        assert_eq!(
            of("v11.17"),
            "26.052 V  0.000 A  0.000 W  SOC 60 %  min 3.216 V #1  max 3.297 V #8  delta 0.085 V  \
             MOS 30.9 °C  T1 28.4 °C  T2 29.6 °C"
        );
    }

    /// `get` of a field the BMS does not send: refused with what it speaks, and nothing of the
    /// other fields named.
    #[test]
    fn get_refuses_what_is_not_sent() {
        let get = |d: &Dev, keys: &[&str]| {
            get_lines(d, &keys.iter().map(|k| known(k).unwrap()).collect::<Vec<_>>())
        };
        for (name, told) in [
            ("jk02_24s-10.07", "JK02_24S, firmware 10.07"),
            ("jk04-3.3", "JK04, firmware 3.3.0"),
            ("v11.17", "JK02_32S, firmware 11.17"),
        ] {
            let (d, _codes) = ready(vectors(name));
            let e = Err(format!("rtc: this BMS does not report it ({told})"));
            assert_eq!(get(&d, &["rtc"]), e, "{name}");
            assert_eq!(get(&d, &["cell_count", "rtc"]), e, "{name}");
            assert_eq!(get(&d, &["cell_count"]).unwrap().len(), 1, "{name}");
        }
    }

    /// Of a BMS of an unknown protocol `info` prints the model and the versions and ends with the
    /// reason and where to write; `get` of a reading ends with them too, also of one an info
    /// frame holds elsewhere.
    #[test]
    fn an_unknown_protocol_leaves_the_model_and_the_versions() {
        let (d, _codes) = ready(no_protocol());
        let (lines, ok) = info_lines(&d, false);
        assert_eq!(keys_of(&lines), ["model", "hardware_version", "firmware_version"]);
        assert!(lines[0] == "model = JK-PB2A16S20P", "{}", lines[0]);
        let why = "the protocol of this BMS is not known: It gives its protocol the number 3";
        let private = "without the Bluetooth name and address";
        let told = |e: String| {
            e.starts_with(why) && e.contains(ISSUES) && e.contains(private)
        };
        assert!(told(ok.unwrap_err()));
        for k in ["soc", "cell_ovp", "uart1_protocol"] {
            assert!(told(get_lines(&d, &[known(k).unwrap()]).unwrap_err()), "{k}");
        }
        assert_eq!(get_lines(&d, &[known("model").unwrap()]).unwrap(), lines[..1]);
    }
}
