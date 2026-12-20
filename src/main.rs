//! jkble: JK-BMS Bluetooth client (JK02). The CLI; the window comes later.
//!
//! Every command but `scan` and `keys` connects: a scan, the one device NAME names, the link, the
//! session on a driver thread; its events are read here.

use jkble::bt::{self, Found};
use jkble::fields::{self, Block, COMMANDS, FIELDS, Field, Guard, Value, command_request, field};
use jkble::frame::{AckStatus, Frame, Request};
use jkble::link::{DeviceEvent, drive};
use jkble::session::Event;
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Write as _};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const USAGE: &str = "usage:
  jkble scan                          the JK-BMS devices in range: name, RSSI, id
  jkble keys                          every field key and command
  jkble info NAME [--show-passcodes]  device info and settings, `key = value` per line
  jkble watch NAME [--csv FILE]       a line per telemetry frame; connects and reconnects until
                                      Ctrl-C
  jkble get NAME KEY...               the fields named
  jkble set NAME KEY VALUE [--confirm KEY] [--service NAME]
                                      write one setting, then read it back
  jkble cmd NAME KEY [VALUE] --service NAME
                                      send a command (`clock` with no VALUE: now)
NAME: the device's advertised name or its id, as `scan` shows them; exactly one must match.
      info, get and watch stop scanning once NAME is heard, so a second device of that name
      may go unseen; set and cmd listen the whole 20 s and refuse a NAME heard twice.
VALUE: `,` or `.` as the decimal point, the unit may follow (3,6 or 3.6V).
--csv FILE      a new file: an existing one is refused, never overwritten
--confirm KEY   needed by a Careful field and by any write with a warning
--service NAME  the device's advertised name: needed by a Service field and by every command
Without a flag it needs, `set` or `cmd` shows what it would do and sends nothing.
info, get, set and cmd try a failing connect up to 4 times, 2 s apart (a weak signal often kills
the first seconds of a link); watch keeps trying until Ctrl-C. A NAME that matches no device or
several ends any of them at once.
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
        ["info", name] => info(name, a.flags.contains("--show-passcodes")),
        ["watch", name] => watch(name, opt("--csv")),
        ["get", name, keys @ ..] if !keys.is_empty() => get(name, keys),
        ["set", name, key, value] => set(name, key, value, opt("--confirm"), opt("--service")),
        ["cmd", name, key] => cmd(name, key, None, opt("--service")),
        ["cmd", name, key, value] => cmd(name, key, Some(value), opt("--service")),
        _ => die(USAGE),
    };
    if let Err(e) = r {
        die(&e);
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

/// The devices seen, one per line: name, RSSI, id.
fn list(found: &[Found]) -> String {
    if found.is_empty() {
        return "  (none)".into();
    }
    let line = |f: &Found| {
        let name = if f.name.is_empty() { "(no name)" } else { &f.name };
        let rssi = f.rssi.map_or("?".into(), |r| r.to_string());
        format!("  {name:<20} {rssi:>4} dBm  {}", f.id)
    };
    found.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Whether `f` is the device `name` names: its advertised name, or its id in any case.
fn named(f: &Found, name: &str) -> bool {
    f.name == name || f.id.eq_ignore_ascii_case(name)
}

/// Whether the scan before a connect can stop: once the device `name` names is heard, for a
/// command that only reads. A second device with the same name, heard later, is then missed
/// (`pick` can refuse only what it sees), so a command that writes listens to the end.
fn heard(found: &[Found], name: &str, writes: bool) -> bool {
    !writes && found.iter().any(|f| named(f, name))
}

/// The device whose advertised name or id is exactly `name`. None or several: refused, with
/// every device seen listed (never a guess between two batteries).
pub fn pick<'a>(found: &'a [Found], name: &str) -> Result<&'a Found, String> {
    // An unset shell variable must not pick a device whose name the scan missed.
    if name.is_empty() {
        return Err("NAME is empty".into());
    }
    let hits: Vec<&Found> = found.iter().filter(|f| named(f, name)).collect();
    match hits.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!("no device named {name:?}; seen:\n{}", list(found))),
        _ => Err(format!(
            "{} devices match {name:?}: give the id instead; seen:\n{}",
            hits.len(),
            list(found)
        )),
    }
}

fn keys() {
    let note = |verified: bool| if verified { "" } else { ", not verified" };
    println!("{:<30} {:<4} {:<24} write", "key", "unit", "group");
    for f in FIELDS {
        let w = f.write.as_ref().map_or(String::new(), |w| {
            let g = match w.guard {
                Guard::Normal => "normal",
                Guard::Careful { .. } => "careful",
                Guard::Service => "service",
            };
            format!("0x{:02X} {g}{}", w.code, note(w.verified))
        });
        let line = format!("{:<30} {:<4} {:<24} {w}", f.key, f.unit, f.group);
        println!("{}", line.trim_end());
    }
    println!("\ncommands (jkble cmd NAME KEY [VALUE] --service NAME):");
    for c in COMMANDS {
        println!("{:<30} 0x{:02X} service{}  {}", c.key, c.code, note(c.verified), c.label.0);
    }
}

fn known(key: &str) -> Result<&'static Field, String> {
    field(key).ok_or_else(|| format!("unknown key {key:?} (`jkble keys` lists them)"))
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

/// Calls `f` with the attempt number (from 1) until it succeeds or `n` attempts have failed,
/// `pause` apart. Each failure but the last is reported on stderr; the last is returned.
/// `n` = `FOREVER` never gives up.
fn with_retries<T>(
    n: usize,
    pause: Duration,
    mut f: impl FnMut(usize) -> Result<T, String>,
) -> Result<T, String> {
    for attempt in 1..n {
        match f(attempt) {
            Ok(v) => return Ok(v),
            Err(e) => {
                let of = if n == FOREVER { String::new() } else { format!("/{n}") };
                eprintln!("connect failed: {e}; trying again ({}{of})", attempt + 1);
                std::thread::sleep(pause);
            }
        }
    }
    f(n.max(1))
}

/// Scans for the device `name` names (`heard` says how long), and picks it.
fn find(name: &str, writes: bool) -> Result<Found, String> {
    let found = bt::scan_until(FIND_SECS, |f| heard(f, name, writes));
    let found = found.map_err(|e| format!("scan failed: {e}"))?;
    Ok(pick(&found, name)?.clone())
}

/// Opens the link to `f` and starts its driver.
fn start(f: &Found) -> Result<Dev, String> {
    eprintln!("connecting to {} ({})", f.name, f.id);
    let link = bt::open(f).map_err(|e| format!("cannot connect to {}: {e}", f.id))?;
    let (tx, requests) = channel();
    let (events, rx) = channel();
    std::thread::spawn(move || drive(link, requests, events));
    Ok(Dev { found: f.clone(), tx, rx, frames: Default::default(), ready: false })
}

/// One attempt: the scan, the device `name` names, the link. `watch` repeats it until it works.
fn connect(name: &str) -> Result<Dev, String> {
    start(&find(name, false)?)
}

/// `find` once, then `attempt` on what it found, up to `n` times (`with_retries`). Only the
/// attempts are repeated: a `find` error (a NAME that matches no device or several) ends the
/// command at once, with the list of what was seen.
fn connect_with<F, T>(
    find: impl FnOnce() -> Result<F, String>,
    n: usize,
    pause: Duration,
    mut attempt: impl FnMut(&F) -> Result<T, String>,
) -> Result<T, String> {
    let found = find()?;
    with_retries(n, pause, |_| attempt(&found))
}

/// The scan once, then up to `ATTEMPTS` times the link and the wait for the handshake and a
/// frame of each block in `need`. Nothing is sent to the BMS before this returns, so an attempt
/// repeated can never repeat a write.
fn connect_ready(name: &str, need: &[Block], writes: bool) -> Result<Dev, String> {
    connect_with(|| find(name, writes), ATTEMPTS, RETRY, |f| {
        let mut d = start(f)?;
        d.wait_ready(need)?;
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
                let p = fields::protocol_byte(f);
                if f[4] == 3 && self.frames[2].is_none() && p != 2 {
                    eprintln!("note: protocol byte {p}, not 2: values may be read wrongly");
                }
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

    fn frame(&self, b: Block) -> Option<&[u8; 300]> {
        self.frames[b as usize - 1].as_deref()
    }

    /// Waits for the handshake and a frame of each block in `need`.
    fn wait_ready(&mut self, need: &[Block]) -> Result<(), String> {
        let until = Instant::now() + READY_WAIT;
        while !(self.ready && need.iter().all(|&b| self.frame(b).is_some())) {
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
            return Err(format!("not written: the BMS answered: {said}"));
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
        let same = f.read(&back) == *v;
        let how = if same { "as written" } else { "NOT as written" };
        println!("read back: {} ({how})", f.show(&back, false));
        let back = "the value read back is";
        match (accepted, same) {
            (true, true) => Ok(()),
            (true, false) => Err(format!("{said}, but {back} not the one written")),
            (false, true) => Err(format!("{said}, though {back} the one written")),
            (false, false) => Err(format!("{said}, and {back} not the one written")),
        }
    }
}

/// Whether the flags given allow writing `f`: a Careful field, or any write with a warning,
/// needs `--confirm KEY`; a Service field needs `--service` with the device's advertised name.
fn guard_ok(
    f: &Field,
    warnings: &[String],
    confirm: Option<&str>,
    service: Option<&str>,
    name: &str,
) -> Result<(), String> {
    let w = f.write.as_ref().ok_or_else(|| format!("{} is read only", f.key))?;
    let careful = matches!(w.guard, Guard::Careful { .. });
    if (careful || !warnings.is_empty()) && confirm != Some(f.key) {
        let why = if careful { "a Careful field" } else { "a write with a warning" };
        return Err(format!("not sent: {why} needs --confirm {}", f.key));
    }
    if w.guard == Guard::Service {
        service_ok(service, name)?;
    }
    Ok(())
}

/// A Service action needs `--service` with the device's advertised name.
fn service_ok(service: Option<&str>, name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("not sent: this device advertises no name to confirm a Service action".into());
    }
    if service != Some(name) {
        return Err(format!("not sent: a Service action needs the name: --service {name:?}"));
    }
    Ok(())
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

fn info(name: &str, reveal: bool) -> Result<(), String> {
    let d = connect_ready(name, &[Block::Settings, Block::Info], false)?;
    for f in FIELDS.iter().filter(|f| f.block != Block::Telemetry) {
        println!("{} = {}", f.key, f.show(d.frame(f.block).expect("waited for"), reveal));
    }
    Ok(())
}

fn get(name: &str, keys: &[&str]) -> Result<(), String> {
    let fs = keys.iter().map(|k| known(k)).collect::<Result<Vec<_>, _>>()?;
    let need: Vec<Block> = fs.iter().map(|f| f.block).collect();
    let d = connect_ready(name, &need, false)?;
    for f in fs {
        println!("{} = {}", f.key, f.show(d.frame(f.block).expect("waited for"), false));
    }
    Ok(())
}

fn set(
    name: &str,
    key: &str,
    value: &str,
    confirm: Option<&str>,
    service: Option<&str>,
) -> Result<(), String> {
    let f = known(key)?;
    let w = f.write.as_ref().ok_or_else(|| format!("{key} is read only"))?;
    let v = f.parse(value)?;
    let req = f.request(&v)?;
    let mut d = connect_ready(name, &[Block::Settings, Block::Info, f.block], true)?;
    let settings = *d.frame(Block::Settings).expect("waited for");
    let info = *d.frame(Block::Info).expect("waited for");
    let was = f.show(d.frame(f.block).expect("waited for"), false);
    let warnings = f.warnings(&v, &settings, &info);
    println!("{key}: {was} → {}", shown(f, &v));
    if !w.verified {
        println!("note: write 0x{:02X} has not been tried on a device yet", w.code);
    }
    if let Guard::Careful { why } = w.guard {
        println!("careful: {}", why.0);
    }
    for x in &warnings {
        println!("warning: {x}");
    }
    guard_ok(f, &warnings, confirm, service, &d.found.name)?;
    d.send(req, Some((f, &v)))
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

fn cmd(name: &str, key: &str, value: Option<&str>, service: Option<&str>) -> Result<(), String> {
    let c = COMMANDS.iter().find(|c| c.key == key);
    let c = c.ok_or_else(|| format!("unknown command {key:?} (`jkble keys` lists them)"))?;
    let v = value.map(number).transpose()?;
    // `clock` with no value: now, taken when it is sent.
    let request = || match (c.key, &v) {
        ("clock", None) => command_request(c, Some(&Value::Num(unix_now().floor()))),
        _ => command_request(c, v.as_ref()),
    };
    request()?;
    let mut d = connect_ready(name, &[Block::Info], true)?;
    println!("{key}: {}", c.label.0);
    if !fields::listed(d.frame(Block::Info).expect("waited for"), c.code) {
        let code = c.code;
        println!("note: code 0x{code:02X} is not listed by this BMS: it may answer not supported");
    }
    if !c.verified {
        println!("note: this command has not been tried on a device yet");
    }
    service_ok(service, &d.found.name)?;
    d.send(request()?, None)
}

fn watch(name: &str, csv: Option<&str>) -> Result<(), String> {
    let mut out = match csv {
        Some(p) => match open_csv(p) {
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
        match d.next(Duration::from_secs(60)) {
            Some(DeviceEvent::Session(Event::Frame(t))) if t[4] == Block::Telemetry as u8 => {
                println!("{:8.1} s  {}", t0.elapsed().as_secs_f64(), watch_line(&t));
                // Straight to the file, a row at a time: Ctrl-C loses nothing written.
                if let Some((p, file)) = &mut out {
                    let row = format!("{}\n", csv_row(unix_now(), &t));
                    file.write_all(row.as_bytes()).map_err(|e| format!("{p}: {e}"))?;
                }
            }
            Some(DeviceEvent::Lost { .. }) => {
                eprintln!("link lost, reconnecting");
                d = reconnect(name);
            }
            _ => {}
        }
    }
}

/// A new CSV file at `path` with its header. An existing file is refused, never overwritten: it
/// may hold an earlier capture.
fn open_csv(path: impl AsRef<Path>) -> io::Result<File> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(format!("{}\n", csv_header()).as_bytes())?;
    Ok(file)
}

/// Connects to `name`, however many attempts it takes (Ctrl-C ends it).
fn reconnect(name: &str) -> Dev {
    loop {
        match connect(name) {
            Ok(d) => return d,
            Err(e) => {
                eprintln!("connect failed: {e}; trying again");
                std::thread::sleep(RETRY);
            }
        }
    }
}

/// One telemetry frame in a line: pack V / A / W, SOC, cell min / max / delta, temperatures.
fn watch_line(t: &[u8; 300]) -> String {
    let show = |k: &str| field(k).map_or("?".into(), |f| f.show(t, false));
    // The lowest / highest cell: its voltage and number (the frame gives its index from 0).
    let cell = |k: &str| match field(k).map(|f| f.read(t)) {
        Some(Value::Num(i)) => {
            let n = i as usize + 1;
            format!("{} #{n}", show(&format!("cell_{n:02}")))
        }
        _ => "?".into(),
    };
    let mut line = format!(
        "{}  {}  {}  SOC {}  min {}  max {}  delta {}  MOS {}",
        show("pack_voltage"),
        show("pack_current"),
        show("pack_power"),
        show("soc"),
        cell("cell_min_index"),
        cell("cell_max_index"),
        show("cell_delta"),
        show("mos_temperature"),
    );
    for i in 1..=5 {
        let s = show(&format!("temperature_{i}"));
        if s != "NA" {
            line += &format!("  T{i} {s}");
        }
    }
    line
}

fn telemetry_fields() -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().filter(|f| f.block == Block::Telemetry)
}

/// The CSV header of `watch --csv`: `time`, then every telemetry key. Nothing of the settings
/// or of frame 0x03 (passcodes, serial, names) goes into the file.
fn csv_header() -> String {
    let keys = telemetry_fields().map(|f| f.key);
    std::iter::once("time").chain(keys).collect::<Vec<_>>().join(",")
}

/// One CSV row: unix time, then every telemetry value as a plain number (`NA`: no sensor).
fn csv_row(time: f64, t: &[u8; 300]) -> String {
    let plain = |f: &Field| {
        let s = f.show(t, false);
        s.strip_suffix(f.unit).unwrap_or(&s).trim_end().to_string()
    };
    let values = telemetry_fields().map(plain);
    std::iter::once(format!("{time:.3}")).chain(values).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use jkble::fields::{FIELDS, byte, field};
    use jkble::frame::AckStatus;
    use jkble::session::Event;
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
                    Ok(())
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
    fn pick_refuses_ambiguous_name() {
        let seen = [dev("JK-01", "id-1"), dev("JK-01", "id-2"), dev("JK-02", "id-3")];
        // Two devices with that name: refused, and every device seen is listed.
        let e = pick(&seen, "JK-01").unwrap_err();
        assert!(["id-1", "id-2", "id-3"].iter().all(|id| e.contains(id)), "{e}");
        // A prefix is no name.
        let e = pick(&seen, "JK").unwrap_err();
        assert!(["id-1", "id-2", "id-3"].iter().all(|id| e.contains(id)), "{e}");
        // An exact name, or an id.
        assert_eq!(pick(&seen, "JK-02"), Ok(&seen[2]));
        assert_eq!(pick(&seen, "id-2"), Ok(&seen[1]));
        assert!(pick(&[], "JK-01").is_err());
        // An empty NAME (an unset shell variable) never picks a device that has no name.
        assert!(pick(&[dev("", "id-4")], "").is_err());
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
    fn confirm_rules() {
        let f = |k| field(k).unwrap();
        let none: &[String] = &[];
        // Careful: only `--confirm KEY` will do.
        assert!(guard_ok(f("cell_count"), none, None, None, "JK-01").is_err());
        assert!(guard_ok(f("cell_count"), none, Some("cell_ovp"), None, "JK-01").is_err());
        assert!(guard_ok(f("cell_count"), none, Some("cell_count"), None, "JK-01").is_ok());
        // Normal: free without a warning, `--confirm KEY` with one.
        let k = "balance_trigger_delta";
        assert!(guard_ok(f(k), none, None, None, "JK-01").is_ok());
        let warn = ["0.001 V is outside the range 0.003 to 0.998 V".to_string()];
        assert!(guard_ok(f(k), &warn, None, None, "JK-01").is_err());
        assert!(guard_ok(f(k), &warn, Some(k), None, "JK-01").is_ok());
        // Service: `--service` with the advertised name; `--confirm` is no substitute.
        let k = "emergency_duration";
        assert!(guard_ok(f(k), none, None, None, "JK-01").is_err());
        assert!(guard_ok(f(k), none, Some(k), None, "JK-01").is_err());
        assert!(guard_ok(f(k), none, None, Some("JK-02"), "JK-01").is_err());
        assert!(guard_ok(f(k), none, None, Some("JK-01"), "JK-01").is_ok());
        // A Service field with a warning needs both; a device with no name cannot be confirmed.
        assert!(guard_ok(f(k), &warn, None, Some("JK-01"), "JK-01").is_err());
        assert!(guard_ok(f(k), &warn, Some(k), Some("JK-01"), "JK-01").is_ok());
        assert!(guard_ok(f(k), none, None, Some(""), "").is_err());
    }

    fn telemetry() -> [u8; 300] {
        *include_bytes!("../tests/vectors/v19.30-telemetry.bin")
    }

    #[test]
    fn csv_header_lists_telemetry_keys() {
        let h = csv_header();
        let cols: Vec<&str> = h.split(',').collect();
        assert_eq!(cols[0], "time");
        let tel: Vec<&str> =
            FIELDS.iter().filter(|f| f.block == Block::Telemetry).map(|f| f.key).collect();
        assert_eq!(cols[1..], tel[..]);
        assert!(cols.contains(&"pack_voltage") && cols.contains(&"cell_32"));
        // Telemetry only: no settings, and none of frame 0x03 (passcodes, serial, names).
        for k in ["bt_passcode", "setup_passcode", "serial", "bt_name", "cell_ovp", "model"] {
            assert!(!cols.contains(&k), "{k}");
        }
        // A row has a value under every column: plain numbers, no units.
        let row = csv_row(1_766_000_000.25, &telemetry());
        let vals: Vec<&str> = row.split(',').collect();
        assert_eq!(vals.len(), cols.len());
        assert_eq!(vals[0], "1766000000.250");
        let v = field("pack_voltage").unwrap().show(&telemetry(), false);
        let i = cols.iter().position(|&c| c == "pack_voltage").unwrap();
        assert_eq!(format!("{} V", vals[i]), v);
    }

    #[test]
    fn csv_file_is_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("jkble-csv-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); // left by a failed run whose pid came back
        std::fs::create_dir_all(&dir).unwrap();
        // A new path: the header, once.
        let new = dir.join("new.csv");
        drop(open_csv(&new).unwrap());
        assert_eq!(std::fs::read_to_string(&new).unwrap(), format!("{}\n", csv_header()));
        // A file that is there (an earlier capture): refused, left as it was.
        let old = dir.join("old.csv");
        std::fs::write(&old, "time,soc\n1766000000.000,87\n").unwrap();
        assert_eq!(open_csv(&old).unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "time,soc\n1766000000.000,87\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn watch_line_names_real_keys() {
        let line = watch_line(&telemetry());
        assert!(!line.contains('?'), "{line}");
        assert!(line.contains("SOC") && line.contains(" V") && line.contains(" A"), "{line}");
    }

    /// Settings frame with `balance_trigger_delta` (0x1014, u32 mV) = `mv`.
    fn settings(mv: u32) -> DeviceEvent {
        let mut f = Box::new(*include_bytes!("../tests/vectors/v19.30-settings.bin"));
        let i = byte(Block::Settings, 0x1014);
        f[i..i + 4].copy_from_slice(&mv.to_le_bytes());
        DeviceEvent::Session(Event::Frame(f))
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
        let (mut d, req_rx) = device(events);
        let f = field("balance_trigger_delta").unwrap();
        let v = f.parse("0,010 V").unwrap();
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
}
