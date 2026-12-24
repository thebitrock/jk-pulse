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
use jkpulse::values::extremes;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, ErrorKind, Write as _};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const USAGE: &str = "usage:
  jkpulse                               the window: devices, readings, settings, charts
  jkpulse scan                          the JK-BMS devices in range: name, RSSI, id
  jkpulse keys                          every field key and command
  jkpulse keys KEY                      one key's help: what it is and does, then its range,
                                        write guard, register and code
  jkpulse --version                     the version of this program
  jkpulse info NAME [--show-passcodes]  `protocol = JK02_32S` (or JK02_24S, JK04), then device
                                        info and settings, a line each: `key = value`,
                                        a code with its name: `port_switch = 0 (CAN)`; the
                                        value is the first word after `= `
  jkpulse watch NAME [--csv FILE]       a line per telemetry frame; connects, and reconnects to
                                        the same device, until Ctrl-C
  jkpulse get NAME KEY...               the fields named, as `info` shows them
  jkpulse set NAME KEY VALUE [--confirm KEY] [--service NAME]
                                        write one setting, then read it back
  jkpulse cmd NAME KEY [VALUE] [--confirm KEY] --service NAME
                                        send a command (`clock` with no VALUE: now);
                                        emergency_on / emergency_off print the time left
                                        first and go only while it is 0 / above 0 (0x6B may
                                        toggle: a second one may cancel a running start);
                                        a calibration is shown first, beside the reading it
                                        replaces: `5 mA = 0.005 A, now 5.020 A`
NAME: the device's advertised name or its id, as `scan` shows them; exactly one must match.
      info, get and watch stop scanning once NAME is heard, so a second device of that name
      may go unseen; set and cmd listen the whole 20 s and refuse a NAME heard twice.
VALUE: `,` or `.` as the decimal point, `-` or `−` for a minus. The unit may follow, in English
      or in Ukrainian (3,6 or 3.6V or 3,6В); another unit is refused, never converted. `keys`
      lists the units; a calibration's is in its name. A VALUE with a space goes in quotes.
      The VALUE of a command is a whole number, without `,` and `.` (53200, not 53,200).
      For a passcode `-` reads one line from the standard input: a passcode typed as an argument
      stays in the shell's history and shows in the list of processes.
--csv FILE      a new file, made with its first row: an existing one is refused, never overwritten.
                An empty cell: the BMS does not send that value; NA: a temperature sensor that is
                not connected
--confirm KEY   needed by a Careful field and by any write or command with a warning: a value
                outside the range, a code this BMS does not list, the zero point of the current
                set (0 to 50 mA) while current flows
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
/// The longest wait for the answer to a request. The session tells it: "no answer" comes 3 s after
/// the send, which may take 5 s itself (Windows), as may a read sent before it.
const ANSWER_WAIT: Duration = Duration::from_secs(20);
/// The longest wait for the frame read back after a write (0x96 may go twice, as slowly).
const READBACK_WAIT: Duration = Duration::from_secs(20);
/// The pause between two connect attempts.
const RETRY: Duration = Duration::from_secs(2);
/// How many times a command tries to bring a link up: on a weak signal the first seconds of a
/// link (420 ms supervision timeout in the kernel) often die.
const ATTEMPTS: usize = 4;
/// `with_retries`' `n` for "until Ctrl-C".
const FOREVER: usize = usize::MAX;
/// What `Field::show` prints for a passcode.
const MASK: &str = "••••••";

struct Args {
    pos: Vec<String>,
    opts: BTreeMap<String, String>,
    flags: BTreeSet<String>,
}

/// Whether `s` is an option. Only `--…` and `-h` are: a value such as `-10` stays a value.
fn option(s: &str) -> bool {
    s.starts_with("--") || s == "-h"
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut a = Args { pos: vec![], opts: BTreeMap::new(), flags: BTreeSet::new() };
    let mut it = args.into_iter();
    while let Some(s) = it.next() {
        let wrong = |why: String| wrong(&why, a.pos.first().map(String::as_str));
        match s.as_str() {
            "--show-passcodes" | "-h" | "--help" | "--version" => {
                a.flags.insert(s);
            }
            "--csv" | "--confirm" | "--service" => match it.next() {
                None => return Err(wrong(format!("{s} needs a value"))),
                Some(v) if option(&v) => return Err(wrong(format!("{s} needs a value, not {v}"))),
                Some(v) => {
                    a.opts.insert(s, v);
                }
            },
            o if option(o) => return Err(wrong(format!("unknown option {o}"))),
            _ => a.pos.push(s),
        }
    }
    Ok(a)
}

/// The usage of the command `cmd`: its lines of `USAGE`, without what stands beside them. None:
/// there is no such command.
fn usage(cmd: &str) -> Vec<&'static str> {
    let lines = USAGE.lines().map(|l| l.trim_start().split("  ").next().unwrap_or(l));
    lines.filter(|l| l.split(' ').take(2).eq(["jkpulse", cmd])).collect()
}

/// `why` a command line is wrong, in one line, then the usage of its command, when it names one.
fn wrong(why: &str, cmd: Option<&str>) -> String {
    let usage = cmd.map(usage).unwrap_or_default().join("\n       ");
    if usage.is_empty() {
        return format!("{why} (`jkpulse --help` lists them)");
    }
    format!("{why}\nusage: {usage}")
}

/// What is wrong with the number of arguments of a command that has the usage `usage`: `given`
/// follow its name.
fn miscounted(usage: &str, given: usize) -> String {
    let named = usage.split(' ').skip(2).take_while(|w| !w.starts_with(['[', '-']));
    let missing = named.skip(given).collect::<Vec<_>>().join(" ");
    if missing.is_empty() {
        return "too many arguments (one with a space in it goes in quotes)".into();
    }
    format!("missing: {missing}")
}

/// Where a command finds the batteries and opens a link to one: Bluetooth, or a test's own.
trait Radio {
    /// The devices heard, until `done` says so about them (`bt::scan_until`).
    fn scan(&self, done: &dyn Fn(&[Found]) -> bool) -> std::io::Result<Vec<Found>>;
    /// Opens the link to `f` (`bt::open`) and starts its driver on a thread of its own: `drive`,
    /// with the command's `requests` and the `events` it reads.
    fn open(
        &self,
        f: &Found,
        requests: Receiver<Request>,
        events: Sender<DeviceEvent>,
    ) -> std::io::Result<()>;
}

struct Bluetooth;

impl Radio for Bluetooth {
    fn scan(&self, done: &dyn Fn(&[Found]) -> bool) -> std::io::Result<Vec<Found>> {
        bt::scan_until(FIND_SECS, done)
    }

    fn open(
        &self,
        f: &Found,
        requests: Receiver<Request>,
        events: Sender<DeviceEvent>,
    ) -> std::io::Result<()> {
        let link = bt::open(f)?;
        std::thread::spawn(move || drive(link, requests, events));
        Ok(())
    }
}

/// Where a command's lines go: stdout, or a test's list.
type Out<'a> = &'a mut dyn FnMut(String);

/// What is typed while a command runs: the standard input, or a test's text.
type In<'a> = &'a mut dyn BufRead;

fn main() {
    if std::env::args_os().len() == 1 {
        #[cfg(windows)]
        free_own_console();
        gui::run();
        return;
    }
    let args = utf8(std::env::args_os().skip(1));
    let ran = |args| run(args, &mut std::io::stdin().lock(), &Bluetooth, &mut print);
    if let Err(e) = args.and_then(ran) {
        note(&e);
        std::process::exit(1);
    }
}

/// The arguments as text. One that is not is named by its place alone: it may be a passcode.
fn utf8(args: impl Iterator<Item = OsString>) -> Result<Vec<String>, String> {
    let text = |(n, arg): (usize, OsString)| {
        arg.into_string().map_err(|_| format!("argument {n} is not UTF-8 text"))
    };
    (1..).zip(args).map(text).collect()
}

/// A line to stdout. Once nobody reads it (`| head -1`) the program ends, quietly and with exit
/// status 1, wherever it is: a request not sent yet is not sent, one that went is not sent again.
fn print(line: String) {
    if let Err(e) = writeln!(std::io::stdout(), "{line}") {
        if e.kind() != ErrorKind::BrokenPipe {
            note(&format!("cannot print: {e}"));
        }
        std::process::exit(1);
    }
}

/// A line to stderr: what goes on, or why the command failed. Whether anybody reads it changes
/// nothing: `eprintln!` would panic. Only its lines are kept out of a test run's output, though.
fn note(line: &str) {
    if cfg!(test) {
        return eprintln!("{line}");
    }
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// Runs the command `args` name; `Err` is what stands on stderr, with exit status 1. What works
/// on one battery reaches it through `radio`; every line goes to `out`. Only `set` reads `input`.
fn run(
    args: impl IntoIterator<Item = String>,
    input: In,
    radio: &dyn Radio,
    out: Out,
) -> Result<(), String> {
    let a = parse_args(args)?;
    if a.flags.contains("-h") || a.flags.contains("--help") {
        out(USAGE.into());
        return Ok(());
    }
    if a.flags.contains("--version") {
        out(format!("jkpulse {}", env!("CARGO_PKG_VERSION")));
        return Ok(());
    }
    let pos: Vec<&str> = a.pos.iter().map(String::as_str).collect();
    let Some(&cmd_name) = pos.first() else { return Err(wrong("no command", None)) };
    let usage = usage(cmd_name).join("\n");
    if usage.is_empty() {
        return Err(wrong(&format!("unknown command {cmd_name:?}"), None));
    }
    if let Some(o) = a.opts.keys().chain(&a.flags).find(|o| !usage.contains(o.as_str())) {
        return Err(wrong(&format!("{o} is not an option of `{cmd_name}`"), Some(cmd_name)));
    }
    let opt = |k: &str| a.opts.get(k).map(String::as_str);
    let (confirm, service) = (opt("--confirm"), opt("--service"));
    match pos.as_slice() {
        ["scan"] => scan(out),
        ["keys"] => {
            keys(out);
            Ok(())
        }
        ["keys", key] => key_help(key).map(out),
        ["info", name] => info(radio, out, name, a.flags.contains("--show-passcodes")),
        ["watch", name] => watch(radio, out, name, opt("--csv")),
        ["get", name, keys @ ..] if !keys.is_empty() => get(radio, out, name, keys),
        ["set", name, key, value] => {
            set(radio, out, name, key, &typed_for(key, value, input)?, confirm, service)
        }
        ["cmd", name, key] => cmd(radio, out, name, key, None, confirm, service),
        ["cmd", name, key, value] => cmd(radio, out, name, key, Some(value), confirm, service),
        _ => Err(wrong(&miscounted(&usage, pos.len() - 1), Some(cmd_name))),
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

fn scan(out: Out) -> Result<(), String> {
    let found = bt::scan(SCAN_SECS).map_err(|e| format!("scan failed: {e}"))?;
    if found.is_empty() {
        return Err("no JK-BMS seen".into());
    }
    out(list(&found));
    Ok(())
}

/// Whether the scan before a connect can stop: once the device `name` names is heard, for a
/// command that only reads. A second device with the same name, heard later, is then missed
/// (`pick` can refuse only what it sees), so a command that writes listens to the end.
fn heard(found: &[Found], name: &str, writes: bool) -> bool {
    !writes && found.iter().any(|f| named(f, name))
}

fn keys(out: Out) {
    let seen = |verified: bool| if verified { "" } else { ", not verified" };
    out(format!("{:<30} {:<4} {:<24} write", "key", "unit", "group"));
    for f in FIELDS {
        let w = f.write.as_ref().map_or(String::new(), |w| {
            let g = match w.guard {
                Guard::Normal => "normal",
                Guard::Careful { .. } => "careful",
                Guard::Service { .. } => "service",
            };
            format!("0x{:02X} {g}{}", w.code, seen(w.verified))
        });
        let line = format!("{:<30} {:<4} {:<24} {w}", f.key, f.unit, f.group);
        out(line.trim_end().into());
    }
    out("\ncommands (jkpulse cmd NAME KEY [VALUE] [--confirm KEY] --service NAME):".into());
    for c in COMMANDS {
        out(format!("{:<30} 0x{:02X} service{}  {}", c.key, c.code, seen(c.verified), c.label.0));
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

/// The field `key`; a command's key is told with how that is sent.
fn known(key: &str) -> Result<&'static Field, String> {
    field(key).ok_or_else(|| {
        let Some(c) = fields::command(key) else {
            return format!("unknown key {key:?} (`jkpulse keys` lists them)");
        };
        let value = match c.enc {
            None => "",
            Some(_) if key == "clock" => " [VALUE]",
            Some(_) => " VALUE",
        };
        format!("{key} is a command, not a field: `jkpulse cmd NAME {key}{value} --service NAME`")
    })
}

/// `known` for `get`: who reads is told what to read, never how to send the command.
fn readable(key: &str) -> Result<&'static Field, String> {
    let Some(c) = fields::command(key) else { return known(key) };
    let reads = match c.key {
        "clock" => Some("rtc"),
        "emergency_on" | "emergency_off" => Some("emergency_time_left"),
        _ => c.reading,
    };
    let how = match reads {
        Some(f) => format!("`jkpulse get NAME {f}` reads what it sets"),
        None => "it has nothing to read".into(),
    };
    Err(format!("{key} is a command, not a field: {how}"))
}

/// The command `key`; a field's key is told with how that is set or read.
fn known_command(key: &str) -> Result<&'static Command, String> {
    fields::command(key).ok_or_else(|| match field(key) {
        None => format!("unknown command {key:?} (`jkpulse keys` lists them)"),
        Some(f) if f.write.is_some() => {
            format!("{key} is a setting, not a command: `jkpulse set NAME {key} VALUE`")
        }
        Some(_) => format!("{key} is read only, not a command: `jkpulse get NAME {key}`"),
    })
}

/// How the value of `f` is read by hand after a write that ended without its read-back. `get`
/// masks a passcode.
fn read_back(f: &Field) -> String {
    let how = match f.secret {
        true => "info NAME --show-passcodes".into(),
        false => format!("get NAME {}", f.key),
    };
    format!("read it back: `jkpulse {how}`")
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
                note(&format!("connect failed: {}; trying again{count}", e.text));
                std::thread::sleep(pause);
            }
        }
    }
    f(n.max(1)).map_err(|e| e.into().text)
}

/// Scans for the device `name` names (`heard` says how long), and picks it. Before a write the
/// scan is long (`FIND_SECS`), so it is told.
fn find(radio: &dyn Radio, name: &str, writes: bool) -> Result<Found, String> {
    if writes {
        note(&format!("looking for {name}: listening for {FIND_SECS} s"));
    }
    let found = radio.scan(&|f| heard(f, name, writes));
    let found = found.map_err(|e| format!("scan failed: {e}"))?;
    Ok(pick(&found, name)?.clone())
}

/// What a failed `bt::open` of device `id` says, and whether it is lasting.
fn cannot_connect(id: &str, e: &std::io::Error) -> Failed {
    Failed { text: format!("cannot connect to {id}: {e}"), lasting: jkpulse::link::lasting(e) }
}

/// Opens the link to `f` and starts its driver.
fn start(radio: &dyn Radio, f: &Found) -> Result<Dev, Failed> {
    note(&format!("connecting to {} ({})", f.name, f.id));
    let (tx, requests) = channel();
    let (events, rx) = channel();
    radio.open(f, requests, events).map_err(|e| cannot_connect(&f.id, &e))?;
    Ok(Dev { found: f.clone(), tx, rx, frames: Default::default(), ready: false })
}

/// Scans until the device `to` is heard again. By its id alone: another may have its name.
fn find_again(radio: &dyn Radio, to: &Found) -> Result<Found, String> {
    let same = |f: &&Found| f.id == to.id;
    let found = radio.scan(&|f| f.iter().any(|f| same(&f)));
    let found = found.map_err(|e| format!("scan failed: {e}"))?;
    found.iter().find(same).cloned().ok_or_else(|| format!("{} ({}) not heard", to.name, to.id))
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
fn connect_ready(
    radio: &dyn Radio,
    name: &str,
    need: &[Block],
    writes: bool,
) -> Result<Dev, String> {
    let (find, open) = (|| find(radio, name, writes), |f: &Found| start(radio, f));
    connect_with_ready(find, ATTEMPTS, RETRY, open, |d| d.wait_ready(need))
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

    /// Sends `req` and prints the BMS's answer to `out`; for a write (`f`, `v`), also the value
    /// read back from the next frame of `f`'s block. `Ok` only when the BMS accepted the request
    /// and, for a write, `v` was read back; for a command, only when that answer is sure to be
    /// its own.
    fn send(
        &mut self,
        out: Out,
        req: Request,
        write: Option<(&Field, &Value)>,
    ) -> Result<(), String> {
        let code = req.code();
        let in_doubt = || match write {
            Some((f, _)) => {
                format!("the write may or may not have been applied; {}", read_back(f))
            }
            None => "whether the BMS ran it is unknown: check the BMS".into(),
        };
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
                Some(DeviceEvent::Lost { .. }) => return Err(format!("link lost; {}", in_doubt())),
                None => return Err(format!("no answer in time; {}", in_doubt())),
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
        let unknown = matches!(answer, Some(AckStatus::Other(..)));
        // An ack carries no code: after a request that got no answer or went twice, the ack
        // taken as this one's may be that request's.
        let maybe = match (unknown, write) {
            (true, Some(_)) => ": check the value read back",
            (true, None) => "",
            _ if certain => "",
            _ => " (this answer may belong to an earlier request)",
        };
        out(format!("BMS: {said}{maybe}"));
        let accepted = answer == Some(AckStatus::Accepted);
        let Some((f, v)) = write else {
            return match (accepted, certain) {
                (true, true) => Ok(()),
                (false, true) => Err(format!("the BMS answered: {said}")),
                (_, false) => {
                    let why = match unknown {
                        true => "it gave an unknown answer",
                        false => "the answer may belong to an earlier request",
                    };
                    Err(format!("whether the BMS ran it is unknown: {why}; check the BMS"))
                }
            };
        };
        // Only a frame that came after the answer counts: the session asks for one (0x96) after
        // every write, a refused one too (an answer that came very late only looks sure).
        let until = Instant::now() + READBACK_WAIT;
        let back = loop {
            match self.before(until) {
                Some(DeviceEvent::Session(Event::Frame(fr))) if fr[4] == f.block as u8 => break fr,
                Some(DeviceEvent::Session(Event::NoAnswer { code: 0x96 })) | None => {
                    return Err(format!("{said}, but nothing was read back; {}", read_back(f)));
                }
                Some(DeviceEvent::Lost { .. }) => {
                    let lost = "but the link was lost before the read-back";
                    return Err(format!("{said}, {lost}; {}", read_back(f)));
                }
                Some(_) => {}
            }
        };
        // In whole steps, as it was sent.
        let same = f.same(&f.read(&back), v);
        let how = if same { "as written" } else { "NOT as written" };
        out(format!("read back: {} ({how})", worded(f, &f.read(&back), f.show(&back, false))));
        let back = "the value read back is";
        match (accepted, same) {
            (true, true) => Ok(()),
            (true, false) => Err(format!("{said}, but {back} not the one written")),
            (false, true) => Err(format!("{said}, though {back} the one written")),
            // A sure refusal, and the value bears it out.
            (false, false) if answer.is_some() && certain => {
                Err(format!("not written: the BMS answered: {said}"))
            }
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

/// A typed value as `show` prints one: with its decimals and unit, a passcode masked.
fn shown(f: &Field, v: &Value) -> String {
    if f.secret { MASK.into() } else { f.shown(v) }
}

/// A line of the texts the window shows too, with the minus sign `get` and `info` print: one sign
/// in all that a command says, and one a script reads as a number.
fn plain(text: String) -> String {
    text.replace('−', "-")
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

fn info(radio: &dyn Radio, out: Out, name: &str, reveal: bool) -> Result<(), String> {
    let d = connect_ready(radio, name, &[Block::Settings, Block::Info], false)?;
    let (lines, ok) = info_lines(&d, reveal);
    lines.into_iter().for_each(out);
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

fn get(radio: &dyn Radio, out: Out, name: &str, keys: &[&str]) -> Result<(), String> {
    let fs = keys.iter().map(|k| readable(k)).collect::<Result<Vec<_>, _>>()?;
    // The info frame too: a refusal names the firmware.
    let need: Vec<Block> = fs.iter().map(|f| f.block).chain([Block::Info]).collect();
    let d = connect_ready(radio, name, &need, false)?;
    get_lines(&d, &fs)?.into_iter().for_each(out);
    Ok(())
}

/// What `get` prints: all of `fs`, or nothing and why when the BMS does not send one of them.
fn get_lines(d: &Dev, fs: &[&Field]) -> Result<Vec<String>, String> {
    fs.iter().map(|f| d.line(f, false)).collect()
}

/// The VALUE of `set` for the field `key`: `value` as typed, but for a passcode `-` is one line of
/// `input`. An argument stays in the shell's history and shows in the list of processes.
fn typed_for(key: &str, value: &str, input: In) -> Result<String, String> {
    if value != "-" || !field(key).is_some_and(|f| f.secret) {
        return Ok(value.into());
    }
    note("the new passcode, one line on the standard input:");
    let mut line = String::new();
    input.read_line(&mut line).map_err(|e| format!("the passcode was not read: {e}"))?;
    let line = line.strip_suffix('\n').map_or(&*line, |l| l.strip_suffix('\r').unwrap_or(l));
    // `echo 1234 | jkpulse …` at the Windows prompt adds one, and nothing would show it: the value
    // is masked everywhere.
    if line.starts_with(' ') || line.ends_with(' ') {
        return Err("the passcode read begins or ends with a space".into());
    }
    Ok(line.into())
}

fn set(
    radio: &dyn Radio,
    out: Out,
    name: &str,
    key: &str,
    value: &str,
    confirm: Option<&str>,
    service: Option<&str>,
) -> Result<(), String> {
    let f = known(key)?;
    let v = f.parse(value)?;
    let req = f.request(&v)?;
    let mut d = connect_ready(radio, name, &[Block::Settings, Block::Info, f.block], true)?;
    set_on(&mut d, out, f, &v, req, confirm, service)
}

/// `set` on a device that is ready: the lock first, then the guards, then `req` (`v` to `f`).
fn set_on(
    d: &mut Dev,
    out: Out,
    f: &Field,
    v: &Value,
    req: Request,
    confirm: Option<&str>,
    service: Option<&str>,
) -> Result<(), String> {
    d.may_send(&req)?;
    let frames = (d.read(Block::Settings)?, d.read(Block::Info)?);
    let (lines, ok) = before_set(f, v, frames, confirm, service, &d.found.name);
    lines.into_iter().for_each(&mut *out);
    ok?;
    d.send(out, req, Some((f, v)))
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
    lines.extend(warnings.iter().map(|x| plain(format!("warning: {}", x.text(false)))));
    let ok = guard_ok(f, &warnings, confirm, service, name).map_err(|m| needs(m, f.key, name));
    (lines, ok)
}

fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn cmd(
    radio: &dyn Radio,
    out: Out,
    name: &str,
    key: &str,
    value: Option<&str>,
    confirm: Option<&str>,
    service: Option<&str>,
) -> Result<(), String> {
    let c = known_command(key)?;
    let v = value.map(|s| c.parse(s)).transpose()?;
    // `clock` with no value: now, taken when it is sent.
    let request = || match (c.key, &v) {
        ("clock", None) => command_request(c, Some(&Value::Num(unix_now().floor()))),
        _ => command_request(c, v.as_ref()),
    };
    request()?;
    // This link's telemetry first: 0x6B may toggle and goes by its time left, a calibration is
    // judged and shown beside the reading it replaces.
    let need: &[Block] = match c.code {
        0x6B => &[Block::Info, Block::Telemetry],
        _ if c.reading.is_some() => &[Block::Info, Block::Telemetry],
        _ => &[Block::Info],
    };
    let mut d = connect_ready(radio, name, need, true)?;
    cmd_on(&mut d, out, c, v.as_ref(), request, confirm, service)
}

/// `cmd` on a device that is ready: the lock first, then the guards, then `request` of `c` with
/// `v`, its value as typed.
fn cmd_on(
    d: &mut Dev,
    out: Out,
    c: &Command,
    v: Option<&Value>,
    request: impl Fn() -> Result<Request, String>,
    confirm: Option<&str>,
    service: Option<&str>,
) -> Result<(), String> {
    d.may_send(&request()?)?;
    let frames = (d.read(Block::Info)?, d.frame(Block::Telemetry));
    let (lines, ok) = before_cmd(c, v, frames, confirm, service, &d.found.name);
    lines.into_iter().for_each(&mut *out);
    ok?;
    d.send(out, request()?, None)
}

/// What `cmd` prints before it sends `c` with `v`, judged with the frames read (`info`,
/// `telemetry`): the label, a calibration's value beside the reading it replaces, the emergency
/// start's time left, every warning, the note; and whether it may send: the window's rules
/// (`command_ok`), `Err` with the flag that is missing or why it cannot go.
fn before_cmd(
    c: &Command,
    v: Option<&Value>,
    (info, telemetry): (&Frame, Option<&Frame>),
    confirm: Option<&str>,
    service: Option<&str>,
    name: &str,
) -> (Vec<String>, Result<(), String>) {
    let left = telemetry.and_then(|t| match field("emergency_time_left")?.read(t) {
        Value::Num(n) => Some(n),
        Value::Text(_) => None,
    });
    let warnings = c.warnings(v, info, telemetry);
    let mut lines = vec![format!("{}: {}", c.key, c.label.0)];
    let compared = v.and_then(|v| c.compared(v, telemetry, false));
    lines.extend(compared.map(|x| plain(format!("to send: {x}"))));
    if c.code == 0x6B {
        let left = match left {
            None => "unknown".into(),
            Some(s) if s > 0.0 => format!("{s} s"),
            Some(_) => "0 s (not running)".into(),
        };
        lines.push(format!("time left: {left}"));
    }
    lines.extend(warnings.iter().map(|x| plain(format!("warning: {}", x.text(false)))));
    if !c.verified {
        lines.push("note: this command is not verified on a device yet".into());
    }
    let ok = command_ok(c, &warnings, left, confirm, service, name).map_err(|m| match m {
        Missing::Confirm { .. } => {
            format!("not sent: a command with a warning needs --confirm {}", c.key)
        }
        m => needs(m, c.key, name),
    });
    (lines, ok)
}

/// `watch_on` with the links to `name`. A failed first link is a drop like any other: keep
/// trying. A NAME that matches none or several ends the command at once. Once a link has opened
/// it is that device's `watch`: after a drop only its id counts, however long it is not heard.
fn watch(radio: &dyn Radio, out: Out, name: &str, csv: Option<&str>) -> Result<(), String> {
    let mut began: Option<Found> = None;
    watch_on(out, csv, || {
        if let Some(f) = &began {
            return reconnect(radio, f);
        }
        let first = |f: &Found| start(radio, f);
        let d = connect_with(|| find(radio, name, false), FOREVER, RETRY, first)?;
        began = Some(d.found.clone());
        Ok(d)
    })
}

/// A line to `out` and a row to the file `csv` for each telemetry frame, over the links `link`
/// gives: the first, then one for each that was lost. It ends when `link` fails, which in `watch`
/// only the first can. The file is made for its first row, so a `watch` without one leaves none;
/// a path it could not be made at is refused before the first link.
fn watch_on(
    out: Out,
    csv: Option<&str>,
    mut link: impl FnMut() -> Result<Dev, String>,
) -> Result<(), String> {
    let refused = |p: &str, e: std::io::Error| match e.kind() {
        ErrorKind::AlreadyExists => format!("{p} already exists: pick another name or remove it"),
        _ => format!("{p}: {e}"),
    };
    if let Some(p) = csv {
        // Made and taken away again: a folder that is missing or closed to us shows only so. What
        // is removed is the empty file made here, never one that was there (`create_new`).
        let made = File::create_new(p).map(drop);
        made.and_then(|()| std::fs::remove_file(p)).map_err(|e| refused(p, e))?;
    }
    let mut file = None;
    let mut d = link()?;
    let t0 = Instant::now();
    loop {
        let e = d.next(Duration::from_secs(60));
        // No telemetry will ever come.
        if let Some(Err(why)) = d.protocol() {
            return Err(unknown(why));
        }
        match e {
            Some(DeviceEvent::Session(Event::Frame(t))) if t[4] == Block::Telemetry as u8 => {
                out(format!("{:8.1} s  {}", t0.elapsed().as_secs_f64(), watch_line(&t)));
                // Straight to the file, a row at a time: Ctrl-C loses nothing written.
                if let Some(p) = csv {
                    let new = || csv::open_new(Path::new(p)).map_err(|e| refused(p, e));
                    let file = match &mut file {
                        Some(file) => file,
                        none => none.insert(new()?),
                    };
                    let row = format!("{}\n", csv::row(unix_now(), &t));
                    file.write_all(row.as_bytes()).map_err(|e| format!("{p}: {e}"))?;
                }
            }
            Some(DeviceEvent::Lost { .. }) => {
                note("link lost, reconnecting");
                d = link()?;
            }
            _ => {}
        }
    }
}

/// Connects to the device `to` again after a session that worked, however many attempts it takes
/// (Ctrl-C ends it).
fn reconnect(radio: &dyn Radio, to: &Found) -> Result<Dev, String> {
    reconnect_with(RETRY, || start(radio, &find_again(radio, to)?))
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
    // The lowest / highest cell: its voltage and number, the window's (`values::extremes`).
    let ends = extremes(t);
    let cell = |name: &str, i: Option<usize>| {
        let n = i? + 1;
        Some(format!("{} #{n}", show(name, &format!("cell_{n:02}"))?))
    };
    let parts = [
        show("", "pack_voltage"),
        show("", "pack_current"),
        show("", "pack_power"),
        show("SOC ", "soc"),
        cell("min ", ends.map(|e| e.0)),
        cell("max ", ends.map(|e| e.1)),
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
    use jkpulse::fields::{Kind, byte, field};
    use jkpulse::frame::{AckStatus, sum8};
    use jkpulse::link::Link;
    use jkpulse::session::Event;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::path::PathBuf;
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

    /// A command line that is wrong: what is wrong in one line, then that command's own usage.
    /// Nothing is looked for, so nothing is sent.
    #[test]
    fn a_wrong_command_line_says_what_is_wrong() {
        let set = "jkpulse set NAME KEY VALUE [--confirm KEY] [--service NAME]";
        let cmd = "jkpulse cmd NAME KEY [VALUE] [--confirm KEY] --service NAME";
        let get = "jkpulse get NAME KEY...";
        let info = "jkpulse info NAME [--show-passcodes]";
        let watch = "jkpulse watch NAME [--csv FILE]";
        let many = "too many arguments (one with a space in it goes in quotes)";
        for (line, why, usage) in [
            // An option of another command, one that is none.
            ("get N soc --show-passcodes", "--show-passcodes is not an option of `get`", get),
            ("set N cell_ovp 3.6 --csv f", "--csv is not an option of `set`", set),
            ("--confirm cell_ovp watch N", "--confirm is not an option of `watch`", watch),
            ("scan --service N", "--service is not an option of `scan`", "jkpulse scan"),
            ("set N cell_ovp 3.6 --confrim cell_ovp", "unknown option --confrim", set),
            // An option for an option's value, or none.
            ("cmd N restart --confirm --service N", "--confirm needs a value, not --service", cmd),
            ("set N cell_ovp 3.6 --confirm", "--confirm needs a value", set),
            // A wrong number of arguments.
            ("set N", "missing: KEY VALUE", set),
            ("set N cell_ovp", "missing: VALUE", set),
            ("cmd N --service N", "missing: KEY", cmd),
            ("get N", "missing: KEY...", get),
            ("info", "missing: NAME", info),
            ("set N cell_ovp 3,6 V", many, set),
            ("cmd N soc_calibration 80 % --service N", many, cmd),
            ("scan 5", many, "jkpulse scan"),
            ("keys soc soh", many, "jkpulse keys\n       jkpulse keys KEY"),
        ] {
            let ended = run(
                line.split(' ').map(String::from),
                &mut std::io::empty(),
                &InTurn::default(),
                &mut |l| panic!("{line}: {l}"),
            );
            assert_eq!(ended, Err(format!("{why}\nusage: {usage}")), "{line}");
        }
        for (line, why) in [
            ("sacn", "unknown command \"sacn\""),
            ("the", "unknown command \"the\""),
            ("--csv f", "no command"),
            ("--foo scan", "unknown option --foo"),
        ] {
            let e = typed(line, &[]).1.unwrap_err();
            assert_eq!(e, format!("{why} (`jkpulse --help` lists them)"), "{line}");
        }
    }

    /// `--help` and `--version` are answered whatever stands beside them, and nothing is done.
    #[test]
    fn help_and_version_do_nothing_else() {
        let version = format!("jkpulse {}", env!("CARGO_PKG_VERSION"));
        for (flag, says) in [("--help", USAGE), ("-h", USAGE), ("--version", version.as_str())] {
            for line in [flag.to_string(), format!("cmd JK-TEST clock --service JK-TEST {flag}")] {
                let (said, ended, sent) = typed(&line, &[vectors("v19.30")]);
                assert_eq!((said, ended), (vec![says.to_string()], Ok(())), "{line}");
                assert_eq!(sent, [], "{line}");
            }
        }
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
        let info = Frame::from(vectors("v19.30")[2]);
        let c = |k| fields::command(k).unwrap();
        let name = Some("JK-TEST");
        let before = |k, left: Option<u16>, confirm| {
            let t = left.map(|s| Frame::from(with_time_left(s)[1]));
            before_cmd(c(k), None, (&info, t.as_ref()), confirm, name, "JK-TEST")
        };
        let (lines, ok) = before("emergency_on", Some(754), None);
        assert_eq!(lines[1], "time left: 754 s", "{lines:?}");
        let e = ok.unwrap_err();
        assert!(e.starts_with("not sent: the emergency start is running"), "{e}");
        assert!(e.contains("emergency_off"), "{e}");
        let (lines, ok) = before("emergency_off", Some(0), Some("emergency_off"));
        assert_eq!(lines[1], "time left: 0 s (not running)", "{lines:?}");
        assert!(ok.unwrap_err().starts_with("not sent: the emergency start is not running"));
        let (lines, ok) = before("emergency_on", None, None);
        assert_eq!(lines[1], "time left: unknown", "{lines:?}");
        assert!(ok.unwrap_err().contains("time left is unknown"));
        assert_eq!(before("emergency_on", Some(0), None).1, Ok(()));
        assert_eq!(before("emergency_off", Some(754), None).1, Ok(()));
        // 0x66 is not listed on V19.30: a warning, then `--confirm restart`.
        let (lines, ok) = before("restart", None, None);
        let warned =
            "warning: Code 0x66 is not listed by this BMS: it may answer \"not supported\"";
        assert!(lines.iter().any(|l| l == warned), "{lines:?}");
        assert!(lines.iter().all(|l| !l.starts_with("time left")), "{lines:?}");
        let need = "not sent: a command with a warning needs --confirm restart";
        assert_eq!(ok, Err(need.into()));
        assert_eq!(before("restart", None, Some("cell_ovp")).1, Err(need.into()));
        assert_eq!(before("restart", None, Some("restart")).1, Ok(()));
        // The name, as before.
        let c = c("restart");
        let ok = before_cmd(c, None, (&info, None), Some("restart"), None, "JK-TEST").1;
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
        let r = d.send(&mut drop, req, Some((f, &v)));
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
        // No answer (even if the value is there after all).
        let no_answer = DeviceEvent::Session(Event::NoAnswer { code: 0x06 });
        assert!(write_010(vec![no_answer, settings(10)]).is_err());
        // The link dies with the write in flight: unknown, never "accepted".
        let e = write_010(vec![DeviceEvent::Lost { in_flight: Some(0x06) }]).unwrap_err();
        let how = "read it back: `jkpulse get NAME balance_trigger_delta`";
        assert_eq!(e, format!("link lost; the write may or may not have been applied; {how}"));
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
        // A refusal is read back too, and is never a success: it may be an earlier request's
        // that came late.
        let refused = || ack(0x06, AckStatus::OutOfRange);
        let e = write_010(vec![refused(), settings(5)]).unwrap_err();
        assert_eq!(e, "not written: the BMS answered: out of range");
        let e = write_010(vec![refused(), settings(10)]).unwrap_err();
        assert_eq!(e, "out of range, though the value read back is the one written");
        let e = write_010(vec![refused()]).unwrap_err();
        let lost = "out of range, but the link was lost before the read-back";
        assert_eq!(e, format!("{lost}; {how}"));
    }

    /// What `set` prints and how it ends when the BMS refuses, or gives an answer the program
    /// does not know: the session reads the settings back once, `set` shows the value and ends
    /// with 1. A command has nothing to read back: nobody knows whether it was done.
    #[test]
    fn a_refused_or_unknown_answer_is_told_as_what_it_is() {
        let told = |line: &str, answer| {
            let (mut air, _, codes) = air(&[vectors("v19.30")]);
            air.answer = answer;
            let mut said = vec![];
            let args = line.split(' ').map(String::from);
            let ended = run(args, &mut "".as_bytes(), &air, &mut |l| said.push(l));
            drop(air);
            (said, ended.unwrap_err(), codes.iter().collect::<Vec<_>>())
        };
        let set = "set JK-TEST balance_trigger_delta 0.011";
        let (said, ended, codes) = told(set, [1, 0]);
        let back = "read back: 0.010 V (NOT as written)";
        assert_eq!(said[said.len() - 2..], ["BMS: out of range", back]);
        assert_eq!(ended, "not written: the BMS answered: out of range");
        assert_eq!(codes, [0x97, 0x96, 0x06, 0x96]);
        let (said, ended, codes) = told(set, [3, 7]);
        let unknown = "BMS: unknown answer 03 07: check the value read back";
        assert_eq!(said[said.len() - 2..], [unknown, back]);
        assert_eq!(ended, "unknown answer 03 07, and the value read back is not the one written");
        assert_eq!(codes, [0x97, 0x96, 0x06, 0x96]);
        let restart = "cmd JK-TEST restart --confirm restart --service JK-TEST";
        let (said, ended, _) = told(restart, [3, 7]);
        assert_eq!(said[said.len() - 1], "BMS: unknown answer 03 07");
        let unknown = "whether the BMS ran it is unknown: it gave an unknown answer; check the BMS";
        assert_eq!(ended, unknown);
    }

    /// A write that ends without its read-back says how to read the value: a passcode's `get` is
    /// masked. A command has none to read.
    #[test]
    fn a_write_not_read_back_says_how_to_read_it() {
        let ok = AckStatus::Accepted;
        let lost = |code| DeviceEvent::Lost { in_flight: Some(code) };
        let none = |code| DeviceEvent::Session(Event::NoAnswer { code });
        let how = "read it back: `jkpulse get NAME balance_trigger_delta`";
        for (events, says) in [
            (vec![ack(0x06, ok), lost(0x96)],
                "accepted, but the link was lost before the read-back"),
            (vec![ack(0x06, ok), none(0x96)], "accepted, but nothing was read back"),
            (vec![none(0x06), none(0x96)], "no answer, but nothing was read back"),
        ] {
            assert_eq!(write_010(events), Err(format!("{says}; {how}")));
        }
        let (mut d, _requests) = device(vec![lost(0x9C)]);
        let f = field("bt_passcode").unwrap();
        let v = f.parse("654321").unwrap();
        let e = d.send(&mut drop, f.request(&v).unwrap(), Some((f, &v))).unwrap_err();
        assert!(e.ends_with("read it back: `jkpulse info NAME --show-passcodes`"), "{e}");
        let e = restart(vec![lost(0x66)]).unwrap_err();
        assert_eq!(e, "link lost; whether the BMS ran it is unknown: check the BMS");
    }

    /// `restart` sent to a device whose events are `events`.
    fn restart(events: Vec<DeviceEvent>) -> Result<(), String> {
        let (mut d, req_rx) = device(events);
        let c = COMMANDS.iter().find(|c| c.key == "restart").unwrap();
        let req = command_request(c, None).unwrap();
        let r = d.send(&mut drop, req, None);
        assert_eq!(req_rx.try_recv(), Ok(req), "the command was sent once");
        assert!(req_rx.try_recv().is_err());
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

    /// The settings, the telemetry and the info of a BMS.
    type Frames = [[u8; 300]; 3];

    /// A BMS on a link: it answers 0x97 and 0x96 with its frames, and any write with `answer`.
    /// Once asked for its settings it streams telemetry, as a real one does. The codes it is sent
    /// are kept.
    struct Bms {
        frames: Frames,
        pending: VecDeque<Vec<u8>>,
        streams: bool,
        /// The telemetry frames left to send; after the last one the link is lost.
        telemetry: usize,
        /// The last two bytes of its answer to a write: 1, 1 is accepted, and only then the
        /// value is taken.
        answer: [u8; 2],
        sent: Sender<u8>,
    }

    impl Bms {
        /// Takes the value of a write into its field, to be read back: a field with a register
        /// of its own or a text, not one switch of a word.
        fn take(&mut self, req: &Request) {
            let writes = |f: &&Field| f.write.as_ref().is_some_and(|w| w.code == req.code());
            let Some(f) = FIELDS.iter().find(writes) else { return };
            let (at, len) = (byte(f.block, f.addr), req.bytes()[5] as usize);
            let frame = &mut self.frames[f.block as usize - 1];
            if let Kind::Text(n) = f.kind {
                frame[at..at + n as usize].fill(0);
            }
            frame[at..at + len].copy_from_slice(&req.bytes()[6..6 + len]);
            *frame = sealed(*frame);
        }
    }

    impl Link for Bms {
        fn send(&mut self, req: &Request) -> std::io::Result<()> {
            let _ = self.sent.send(req.code());
            if self.answer == [1, 1] {
                self.take(req);
            }
            let [settings, _, info] = self.frames.map(|f| f.to_vec());
            let [a, b] = if matches!(req.code(), 0x96 | 0x97) { [1, 1] } else { self.answer };
            let mut ack = vec![0xAA, 0x55, 0x90, 0xEB, 0xC8, a, b];
            ack.resize(19, 0);
            ack.push(sum8(&ack));
            self.streams |= req.code() == 0x96;
            self.pending.extend(match req.code() {
                0x97 => vec![info, ack],
                0x96 => vec![settings, info, ack],
                _ => vec![ack],
            });
            Ok(())
        }

        fn recv(&mut self, wait: Duration) -> std::io::Result<Option<Vec<u8>>> {
            if self.pending.is_empty() {
                std::thread::sleep(wait.min(Duration::from_millis(5)));
                if self.streams {
                    let left = self.telemetry.checked_sub(1);
                    self.telemetry = left.ok_or(ErrorKind::ConnectionAborted)?;
                    self.pending.push_back(self.frames[1].to_vec());
                }
            }
            Ok(self.pending.pop_front())
        }
    }

    /// The batteries in the air: a scan hears one after another, a link goes to the one with that
    /// id.
    struct Air {
        batteries: Vec<(Found, Frames)>,
        /// `Bms::telemetry` of each link.
        telemetry: usize,
        /// `Bms::answer` of each.
        answer: [u8; 2],
        asked: Sender<(String, Request)>,
        sent: Sender<u8>,
    }

    impl Radio for Air {
        fn scan(&self, done: &dyn Fn(&[Found]) -> bool) -> std::io::Result<Vec<Found>> {
            let mut found = vec![];
            for (f, _) in &self.batteries {
                found.push(f.clone());
                if done(&found) {
                    break;
                }
            }
            Ok(found)
        }

        /// Every request is noted on its way to the driver: the driver of a command that has
        /// ended may stop before it sends the last ones, so the battery's side would miss some.
        fn open(
            &self,
            f: &Found,
            requests: Receiver<Request>,
            events: Sender<DeviceEvent>,
        ) -> std::io::Result<()> {
            let (_, frames) = self.batteries.iter().find(|b| b.0 == *f).unwrap();
            let (frames, telemetry, sent) = (*frames, self.telemetry, self.sent.clone());
            let (pending, answer) = (VecDeque::new(), self.answer);
            let bms = Bms { frames, pending, streams: false, telemetry, answer, sent };
            let (pass_on, passed) = channel();
            std::thread::spawn(move || drive(Box::new(bms), passed, events));
            let (id, asked) = (f.id.clone(), self.asked.clone());
            std::thread::spawn(move || {
                for r in requests {
                    let _ = asked.send((id.clone(), r));
                    let _ = pass_on.send(r);
                }
            });
            Ok(())
        }
    }

    /// Batteries of these frames, each named JK-TEST, with the ids id-1, id-2…; every request a
    /// command makes, with the id of the battery it is for; and every code that reaches one.
    fn air(batteries: &[Frames]) -> (Air, Receiver<(String, Request)>, Receiver<u8>) {
        let ((asked, requests), (sent, codes)) = (channel(), channel());
        let found = |i| dev("JK-TEST", &format!("id-{i}"));
        let batteries = (1..).map(found).zip(batteries.iter().copied()).collect();
        (Air { batteries, telemetry: usize::MAX, answer: [1, 1], asked, sent }, requests, codes)
    }

    /// A device of these frames, ready as a command waits for it, and the codes it was sent.
    fn ready(frames: Frames) -> (Dev, Receiver<u8>) {
        let (air, _, codes) = air(&[frames]);
        let mut d = start(&air, &air.batteries[0].0).unwrap_or_else(|e| panic!("{}", e.text));
        d.wait_ready(&[Block::Settings, Block::Info, Block::Telemetry]).unwrap();
        (d, codes)
    }

    /// The lines a command printed, how it ended, and every request it made, sent yet or not, with
    /// the id of the battery it was for.
    type Typed = (Vec<String>, Result<(), String>, Vec<(String, Request)>);

    /// `jkpulse LINE` with these `batteries` in the `air`.
    fn typed(line: &str, batteries: &[Frames]) -> Typed {
        typed_in(line, &mut "".as_bytes(), batteries)
    }

    /// `typed` with `input` as the standard input: what is left in it was not read.
    fn typed_in(line: &str, input: &mut &[u8], batteries: &[Frames]) -> Typed {
        let (air, asked, _) = air(batteries);
        let mut said = vec![];
        let ended = run(line.split(' ').map(String::from), input, &air, &mut |l| said.push(l));
        drop(air);
        // Ends when the command has let go of every device: nothing more can be asked for.
        (said, ended, asked.iter().collect())
    }

    /// The request that writes `typed` to the field `key`.
    fn write_of(key: &str, typed: &str) -> Request {
        let f = field(key).unwrap();
        f.request(&f.parse(typed).unwrap()).unwrap()
    }

    /// The request of the command `key`, which takes no value.
    fn command_of(key: &str) -> Request {
        command_request(fields::command(key).unwrap(), None).unwrap()
    }

    /// Without the flag it needs `set` or `cmd` shows what it would do and sends nothing: none
    /// given, another key's, the two flags in each other's place, an id for the name.
    #[test]
    fn a_write_its_guard_refuses_is_not_sent() {
        let ovp = "cell_ovp: 3.600 V → 3.650 V";
        let delta = "balance_trigger_delta: 0.010 V → 2.000 V";
        let minutes = "emergency_duration: 30 min → 5 min";
        let restart = "restart: Restart the BMS";
        let careful = "a Careful field needs --confirm cell_ovp";
        let warned = "a write with a warning needs --confirm balance_trigger_delta";
        let unlisted = "a command with a warning needs --confirm restart";
        let name = "a Service action needs the name: --service \"JK-TEST\"";
        for (line, shows, why) in [
            ("set JK-TEST cell_ovp 3.65", ovp, careful),
            ("set JK-TEST cell_ovp 3.65 --confirm cell_uvp", ovp, careful),
            ("set JK-TEST cell_ovp 3.65 --service cell_ovp", ovp, careful),
            ("set JK-TEST balance_trigger_delta 2", delta, warned),
            ("set JK-TEST emergency_duration 5", minutes, name),
            ("set JK-TEST emergency_duration 5 --confirm JK-TEST", minutes, name),
            ("cmd JK-TEST restart --service JK-TEST", restart, unlisted),
            ("cmd JK-TEST restart --confirm restart", restart, name),
            ("cmd id-1 restart --confirm restart --service id-1", restart, name),
        ] {
            let (said, ended, sent) = typed(line, &[vectors("v19.30")]);
            assert_eq!(said[0], shows, "{line}");
            assert_eq!(ended, Err(format!("not sent: {why}")), "{line}");
            assert_eq!(sent, [], "{line}");
        }
    }

    /// With its flags a write or a command goes once, with the value shown, and what the BMS says
    /// of it is told.
    #[test]
    fn a_write_its_guard_lets_through_is_sent_once() {
        let id = || "id-1".to_string();
        let (said, ended, sent) =
            typed("set JK-TEST cell_ovp 3,65 --confirm cell_ovp", &[vectors("v19.30")]);
        assert_eq!((ended, sent), (Ok(()), vec![(id(), write_of("cell_ovp", "3.65"))]));
        assert_eq!(said[0], "cell_ovp: 3.600 V → 3.650 V");
        assert_eq!(said[said.len() - 2..], ["BMS: accepted", "read back: 3.650 V (as written)"]);
        let clock = fields::command("clock").unwrap();
        let at = command_request(clock, Some(&Value::Num(1_766_000_000.0))).unwrap();
        for (line, req) in [
            ("cmd JK-TEST restart --confirm restart --service JK-TEST", command_of("restart")),
            ("cmd JK-TEST clock 1766000000 --service JK-TEST", at),
        ] {
            let (said, ended, sent) = typed(line, &[vectors("v19.30")]);
            assert_eq!((ended, sent), (Ok(()), vec![(id(), req)]), "{line}");
            assert_eq!(said.last().unwrap(), "BMS: accepted", "{line}");
        }
    }

    /// Two batteries of one name: `set` and `cmd` hear both, choose neither and list them. By its
    /// id the write reaches that one alone.
    #[test]
    fn a_write_never_chooses_between_two_of_one_name() {
        let two = [vectors("v19.30"); 2];
        for command in ["set NAME cell_ovp 3.65 --confirm cell_ovp",
            "cmd NAME restart --confirm restart --service JK-TEST"] {
            let (said, ended, sent) = typed(&command.replace("NAME", "JK-TEST"), &two);
            let e = ended.unwrap_err();
            assert!(e.starts_with("2 devices match") && e.contains("id-1") && e.contains("id-2"));
            assert!(said.is_empty() && sent.is_empty(), "{said:?} {sent:?}");
            let (_, ended, sent) = typed(&command.replace("NAME", "id-2"), &two);
            assert_eq!((ended, sent.len(), sent[0].0.as_str()), (Ok(()), 1, "id-2"), "{command}");
        }
    }

    /// The emergency start goes only the way its time left says, read from this link's telemetry.
    #[test]
    fn the_emergency_start_goes_by_the_time_left() {
        let (stopped, running) = (with_time_left(0), with_time_left(754));
        for (key, frames, left, refused) in [
            ("emergency_on", running, "754 s", Some("the emergency start is running")),
            ("emergency_off", running, "754 s", None),
            ("emergency_on", stopped, "0 s (not running)", None),
            ("emergency_off", stopped, "0 s (not running)", Some("the emergency start is not")),
        ] {
            let line = format!("cmd JK-TEST {key} --service JK-TEST");
            let (said, ended, sent) = typed(&line, &[frames]);
            assert_eq!(said[1], format!("time left: {left}"), "{key}");
            match refused {
                None => {
                    assert_eq!((ended, sent), (Ok(()), vec![("id-1".into(), command_of(key))]));
                }
                Some(why) => {
                    let e = ended.unwrap_err();
                    assert!(e.starts_with(&format!("not sent: {why}")), "{e}");
                    assert_eq!(sent, [], "{key}, {left}");
                }
            }
        }
    }

    /// The V19.30 vectors with `raw` in the telemetry field `key`.
    fn with_reading(key: &str, raw: &[u8]) -> Frames {
        let mut frames = vectors("v19.30");
        let at = byte(Block::Telemetry, field(key).unwrap().addr);
        frames[1][at..at + raw.len()].copy_from_slice(raw);
        frames[1] = sealed(frames[1]);
        frames
    }

    /// The V19.30 vectors with the emergency start's time left, `s` seconds.
    fn with_time_left(s: u16) -> Frames {
        with_reading("emergency_time_left", &s.to_le_bytes())
    }

    /// The V19.30 vectors with `amps` flowing.
    fn with_current(amps: f64) -> Frames {
        with_reading("pack_current", &((amps * 1000.0).round() as i32).to_le_bytes())
    }

    /// 5 for the 5 A on the meter would go as 5 mA and set the zero point under load: it is shown
    /// in A beside the current it replaces, and not sent without `--confirm KEY`.
    #[test]
    fn a_calibration_that_cannot_be_right_needs_confirm() {
        let zero = "warning: 0 to 50 mA sets the zero point";
        let volts = "warning: Outside the range 1000 to 200000 mV";
        for (key, value, amps, shows, warned) in [
            ("current_calibration", 5, 5.02, "5 mA = 0.005 A, now 5.020 A", Some(zero)),
            ("current_calibration", 0, -5.02, "0 mA = 0.000 A, now -5.020 A", Some(zero)),
            ("current_calibration", 5, 0.0, "5 mA = 0.005 A, now 0.000 A", None),
            ("current_calibration", 5000, 5.02, "5000 mA = 5.000 A, now 5.020 A", None),
            ("voltage_calibration", 53, 0.0, "53 mV = 0.053 V, now 53.229 V", Some(volts)),
            ("voltage_calibration", 53200, 0.0, "53200 mV = 53.200 V, now 53.229 V", None),
        ] {
            let c = fields::command(key).unwrap();
            let req = command_request(c, Some(&Value::Num(value.into()))).unwrap();
            let once = vec![("id-1".to_string(), req)];
            let line = format!("cmd JK-TEST {key} {value} --service JK-TEST");
            let (said, ended, sent) = typed(&line, &[with_current(amps)]);
            assert_eq!(said[1], format!("to send: {shows}"), "{line}");
            let warnings: Vec<_> = said.iter().filter(|l| l.starts_with("warning: ")).collect();
            assert_eq!(warnings.len(), warned.iter().count(), "{line}: {said:?}");
            let Some(warned) = warned else {
                assert_eq!((ended, sent), (Ok(()), once), "{line}");
                continue;
            };
            assert!(warnings[0].starts_with(warned), "{line}: {said:?}");
            let need = format!("not sent: a command with a warning needs --confirm {key}");
            assert_eq!((ended, sent), (Err(need), vec![]), "{line}");
            let (_, ended, sent) = typed(&format!("{line} --confirm {key}"), &[with_current(amps)]);
            assert_eq!((ended, sent), (Ok(()), once), "{line}, confirmed");
        }
    }

    /// Only `info --show-passcodes` prints a passcode: not `info`, not `get`, and `set` neither
    /// the old one nor the new one, sent or not.
    #[test]
    fn passcodes_are_printed_only_when_asked_for() {
        let v19 = [vectors("v19.30")];
        let has = |said: &[String], what: &str| said.iter().any(|l| l.contains(what));
        let (shown, ended, _) = typed("info JK-TEST --show-passcodes", &v19);
        assert_eq!(ended, Ok(()));
        let (info, ended, _) = typed("info JK-TEST", &v19);
        assert_eq!(ended, Ok(()));
        for (key, old) in [("bt_passcode", "1111"), ("setup_passcode", "222222")] {
            let masked = format!("{key} = ••••••");
            assert!(shown.contains(&format!("{key} = {old}")), "{key}");
            assert!(info.contains(&masked) && !has(&info, old), "{key}");
            assert_eq!(typed(&format!("get JK-TEST {key}"), &v19).0, [masked]);
            let set = format!("set JK-TEST {key} 654321");
            let (said, ended, sent) = typed(&set, &v19);
            assert_eq!(said[0], format!("{key}: •••••• → ••••••"));
            assert_eq!(ended, Err(format!("not sent: a Careful field needs --confirm {key}")));
            assert!(sent.is_empty() && !has(&said, old) && !has(&said, "654321"), "{key}");
            let (said, ended, sent) = typed(&format!("{set} --confirm {key}"), &v19);
            assert_eq!((ended, sent), (Ok(()), vec![("id-1".into(), write_of(key, "654321"))]));
            assert_eq!(said.last().unwrap(), "read back: •••••• (as written)");
            assert!(!has(&said, old) && !has(&said, "654321"), "{key}");
        }
    }

    /// For a passcode `-` is one line of the standard input, without its line end: it is what is
    /// sent, and it is printed nowhere.
    #[test]
    fn a_passcode_is_read_from_the_standard_input() {
        let v19 = [vectors("v19.30")];
        for key in ["bt_passcode", "setup_passcode"] {
            let line = format!("set JK-TEST {key} -");
            for end in ["\n", "\r\n", ""] {
                let text = format!("654321{end}");
                let (said, ended, sent) =
                    typed_in(&format!("{line} --confirm {key}"), &mut text.as_bytes(), &v19);
                let once = vec![("id-1".into(), write_of(key, "654321"))];
                assert_eq!((ended, sent), (Ok(()), once));
                assert_eq!(said[0], format!("{key}: •••••• → ••••••"));
                assert!(said.iter().all(|l| !l.contains("654321")), "{key}");
            }
            // The guard is the same.
            let (_, ended, sent) = typed_in(&line, &mut "654321".as_bytes(), &v19);
            assert_eq!(ended, Err(format!("not sent: a Careful field needs --confirm {key}")));
            assert_eq!(sent, []);
        }
        // The one line, no more.
        let mut two = "654321\nnext\n".as_bytes();
        typed_in("set JK-TEST bt_passcode - --confirm bt_passcode", &mut two, &v19).1.unwrap();
        assert_eq!(two, b"next\n");
    }

    /// A line that would give a passcode nobody meant is refused before the search and not
    /// repeated: none, a space at an end (the Windows prompt's `echo 654321 | …` adds one, and
    /// the masked value would not show it), too long, not text.
    #[test]
    fn a_passcode_line_that_is_no_passcode_is_refused() {
        let ends = "the passcode read begins or ends with a space";
        let takes = "bt_passcode: 1 to 12 printable ASCII characters are allowed";
        for (text, why) in [
            (&b""[..], takes),
            (b"\n", takes),
            (b"654321 \r\n", ends),
            (b" 654321\n", ends),
            (b"6543216543216\n", takes),
            (b"654321\xE9\n", "the passcode was not read: stream did not contain valid UTF-8"),
        ] {
            let line = "set JK-TEST bt_passcode - --confirm bt_passcode";
            let args = line.split(' ').map(String::from);
            let ended = run(args, &mut { text }, &InTurn::default(), &mut |l| panic!("{l}"));
            assert_eq!(ended, Err(why.into()));
        }
    }

    /// `-` is the standard input for a passcode alone: of another text it is the text, of a number
    /// no number, and nothing is read.
    #[test]
    fn a_dash_is_a_value_of_any_other_field() {
        let mut input = "654321\n".as_bytes();
        let v19 = [vectors("v19.30")];
        let (said, ended, sent) = typed_in("set JK-TEST user_data -", &mut input, &v19);
        assert_eq!((ended, sent), (Ok(()), vec![("id-1".into(), write_of("user_data", "-"))]));
        assert!(said[0].ends_with(" → -"), "{said:?}");
        let e = typed_in("set JK-TEST cell_ovp -", &mut input, &v19).1.unwrap_err();
        assert_eq!(e, "cell_ovp: \"-\" is not a number in V");
        assert_eq!(input, b"654321\n");
    }

    /// What our own help shows can be typed: `−10`, a unit in either language, a calibration's
    /// unit. The value shown is the one sent, and a wrong unit sends nothing.
    #[test]
    fn units_and_the_minus_sign_go_as_the_number() {
        let v19 = [vectors("v19.30")];
        let volts = |n| command_request(fields::command("voltage_calibration").unwrap(), Some(&n));
        for (line, req, shows) in [
            ("set JK-TEST charge_utp −10", write_of("charge_utp", "-10"), " → -10.0 °C"),
            ("set JK-TEST cell_ovp 3,65В --confirm cell_ovp", write_of("cell_ovp", "3.65"),
                "cell_ovp: 3.600 V → 3.650 V"),
            ("cmd JK-TEST voltage_calibration 53200mV --service JK-TEST",
                volts(Value::Num(53200.0)).unwrap(), "voltage_calibration: "),
        ] {
            let (said, ended, sent) = typed(line, &v19);
            assert_eq!((ended, sent), (Ok(()), vec![("id-1".into(), req)]), "{line}");
            assert!(said[0].contains(shows), "{said:?}");
        }
        for (line, why) in [
            ("set JK-TEST max_balance_current 1V",
                "max_balance_current: \"1V\" is not a number in A"),
            ("cmd JK-TEST voltage_calibration 53V --service JK-TEST",
                "voltage_calibration: \"53V\" is not a number in mV"),
            ("cmd JK-TEST current_calibration 5A --service JK-TEST",
                "current_calibration: \"5A\" is not a number in mA"),
            ("cmd JK-TEST voltage_calibration 53,000mV --service JK-TEST",
                "voltage_calibration: \"53,000mV\" can be read two ways: write the whole number \
                 without `,` and `.`"),
            ("cmd JK-TEST restart now --service JK-TEST", "restart takes no value"),
        ] {
            let (said, ended, sent) = typed(line, &v19);
            assert_eq!((said, ended), (vec![], Err(why.into())), "{line}");
            assert_eq!(sent, [], "{line}");
        }
    }

    /// What cannot be sent, and a key of the other command, are told before the search, in words
    /// that say what to type instead.
    #[test]
    fn a_wrong_value_or_key_says_what_to_type() {
        let clock = "jkpulse cmd NAME clock [VALUE] --service NAME";
        for (line, why) in [
            ("cmd N clock 123 --service N",
                "clock: 123 cannot be sent: it takes unix time in seconds (2020 to 2156)"),
            ("cmd N clock 1797760633000 --service N",
                "clock: 1797760633000 cannot be sent: it takes unix time in seconds (2020 to \
                 2156)"),
            ("cmd N current_calibration -5000 --service N",
                "current_calibration: -5000 mA cannot be sent: it takes a whole number from 0 to \
                 2000000 mA"),
            ("set N uart1_protocol 999",
                "uart1_protocol: 999 cannot be sent: it takes a whole number from 0 to 127"),
            ("set N heating on", "heating: a switch takes 0 or 1"),
            ("cmd N heating 1 --service N",
                "heating is a setting, not a command: `jkpulse set NAME heating VALUE`"),
            ("cmd N soc --service N",
                "soc is read only, not a command: `jkpulse get NAME soc`"),
            ("set N clock 1", &format!("clock is a command, not a field: `{clock}`")),
            // Who reads is told what to read, never how to send.
            ("get N soc clock",
                "clock is a command, not a field: `jkpulse get NAME rtc` reads what it sets"),
            ("get N soh_calibration",
                "soh_calibration is a command, not a field: `jkpulse get NAME soh` reads what it \
                 sets"),
            ("get N emergency_on",
                "emergency_on is a command, not a field: `jkpulse get NAME emergency_time_left` \
                 reads what it sets"),
            ("get N restart", "restart is a command, not a field: it has nothing to read"),
            ("set N restart 1",
                "restart is a command, not a field: `jkpulse cmd NAME restart --service NAME`"),
            ("set N soc_calibration 80",
                "soc_calibration is a command, not a field: `jkpulse cmd NAME soc_calibration \
                 VALUE --service NAME`"),
            ("set N nope 1", "unknown key \"nope\" (`jkpulse keys` lists them)"),
            ("cmd N nope", "unknown command \"nope\" (`jkpulse keys` lists them)"),
        ] {
            let args = line.split(' ').map(String::from);
            let ended =
                run(args, &mut std::io::empty(), &InTurn::default(), &mut |l| panic!("{l}"));
            assert_eq!(ended, Err(why.into()), "{line}");
        }
    }

    /// One minus sign and the field's decimals in all that `set` prints of a value, and the way to
    /// cancel an emergency start that the command line has.
    #[test]
    fn a_write_is_shown_with_one_sign_and_the_fields_digits() {
        let v19 = [vectors("v19.30")];
        let (said, ended, sent) = typed("set JK-TEST charge_utp −50", &v19);
        assert!(said[0].ends_with(" °C → -50.0 °C"), "{said:?}");
        assert!(said.contains(&"warning: Outside the range -45.0 to 20.0 °C".into()), "{said:?}");
        assert!(said.iter().all(|l| !l.contains('−')), "{said:?}");
        assert!(ended.is_err() && sent.is_empty());
        let (said, ..) = typed("set JK-TEST cell_rcv 3,7", &v19);
        assert!(said[0].ends_with(" V → 3.700 V"), "{said:?}");
        let rule = "warning: Breaks the rule RCV < OVP (the other value is 3.600 V)";
        assert!(said.contains(&rule.into()), "{said:?}");
        let (said, ..) = typed("set JK-TEST emergency_duration 5", &v19);
        let service = said.iter().find(|l| l.starts_with("service: ")).unwrap();
        assert!(service.contains("\"emergency_off\""), "{service}");
    }

    /// `watch` prints a line and writes a row for each telemetry frame, on the next link too, and
    /// ends when there is none.
    #[test]
    fn watch_writes_a_row_for_each_frame() {
        let dir = folder("rows");
        let file = path(&dir, "two-links.csv");
        let (mut air, ..) = air(&[vectors("v19.30")]);
        air.telemetry = 3;
        let (mut said, mut links) = (vec![], 0);
        let ended = watch_on(&mut |l| said.push(l), Some(&file), || {
            links += 1;
            match links {
                1 | 2 => start(&air, &air.batteries[0].0).map_err(|e| e.text),
                _ => Err("no link".into()),
            }
        });
        assert_eq!(ended, Err("no link".into()));
        let t = Frame::from(telemetry());
        let line = watch_line(&t);
        assert!(said.len() == 6 && said.iter().all(|l| l.ends_with(&line)), "{said:?}");
        let text = std::fs::read_to_string(&file).unwrap();
        let (head, rows) = text.split_once('\n').unwrap();
        assert_eq!(head, csv::header());
        // All but the time, the first cell.
        let values = |row: &str| row.split_once(',').unwrap().1.to_string();
        let want = values(&csv::row(0.0, &t));
        assert_eq!(rows.lines().map(values).collect::<Vec<_>>(), vec![want; 6]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An empty folder for the files of the test `name`.
    fn folder(name: &str) -> PathBuf {
        let name = format!("jkpulse-watch-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir); // left by a failed run whose pid came back
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn path(dir: &Path, name: &str) -> String {
        dir.join(name).to_str().unwrap().to_string()
    }

    /// What is in the air changes: each scan hears the next of `airs`, and a link after it goes
    /// there. A scan too many is a panic, so a `watch` that goes on ends too.
    #[derive(Default)]
    struct InTurn {
        airs: Vec<Air>,
        scans: Cell<usize>,
        /// The id each link was opened to.
        opened: RefCell<Vec<String>>,
    }

    impl Radio for InTurn {
        fn scan(&self, done: &dyn Fn(&[Found]) -> bool) -> std::io::Result<Vec<Found>> {
            let n = self.scans.replace(self.scans.get() + 1);
            self.airs.get(n).expect("a scan too many").scan(done)
        }

        fn open(
            &self,
            f: &Found,
            requests: Receiver<Request>,
            events: Sender<DeviceEvent>,
        ) -> std::io::Result<()> {
            self.opened.borrow_mut().push(f.id.clone());
            self.airs[self.scans.get() - 1].open(f, requests, events)
        }
    }

    /// Two batteries of one name, and the link to the first is lost: `watch` waits while only the
    /// other is in the air, passes it by when it is heard first, and goes on with the first. No
    /// line, no row and no link of the other.
    #[test]
    fn watch_stays_with_the_battery_it_began_with() {
        let other = vectors("jk02_24s-10.07");
        let both = air(&[vectors("v19.30"), other]).0;
        let mut alone = air(&[vectors("v19.30"), other]).0;
        alone.batteries.remove(0);
        // The first again, as a BMS that ends the command.
        let mut back = air(&[no_protocol(), other]).0;
        back.batteries.reverse();
        let mut airs = vec![both, alone, back];
        airs.iter_mut().for_each(|a| a.telemetry = 3);
        let radio = InTurn { airs, ..Default::default() };
        let dir = folder("same");
        let file = path(&dir, "one.csv");
        let args = ["watch", "JK-TEST", "--csv", &file].map(String::from);
        let mut said = vec![];
        let ended = run(args, &mut std::io::empty(), &radio, &mut |l| said.push(l));
        assert!(ended.unwrap_err().contains(ISSUES));
        assert_eq!(*radio.opened.borrow(), ["id-1", "id-1"]);
        let line = watch_line(&Frame::from(telemetry()));
        assert!(said.len() == 3 && said.iter().all(|l| l.ends_with(&line)), "{said:?}");
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1 + 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The file `--csv` names is made for its first row: a `watch` that ends without one leaves
    /// none, and the corrected command may name it again.
    #[test]
    fn watch_without_a_row_leaves_no_file() {
        let dir = folder("none");
        let file = path(&dir, "new.csv");
        let watch = |batteries: &[Frames]| {
            let args = ["watch", "JK-TEST", "--csv", &file].map(String::from);
            run(args, &mut std::io::empty(), &air(batteries).0, &mut drop).unwrap_err()
        };
        for (e, why) in [(watch(&[]), "no device named"), (watch(&[no_protocol()]), ISSUES)] {
            assert!(e.contains(why), "{e}");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "{why}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file that is there (an earlier capture) and a folder that is not are refused before the
    /// search, and the file stays as it was.
    #[test]
    fn watch_refuses_its_file_before_the_search() {
        let dir = folder("refused");
        let old = path(&dir, "old.csv");
        std::fs::write(&old, "time,soc\n").unwrap();
        let watch = |file: &str| {
            let args = ["watch", "JK-TEST", "--csv", file].map(String::from);
            run(args, &mut std::io::empty(), &InTurn::default(), &mut drop).unwrap_err()
        };
        assert_eq!(watch(&old), format!("{old} already exists: pick another name or remove it"));
        let lost = path(&dir.join("no-such-folder"), "new.csv");
        assert!(watch(&lost).starts_with(&format!("{lost}: ")));
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "time,soc\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `frame` with its sum good again after a change.
    fn sealed(mut frame: [u8; 300]) -> [u8; 300] {
        frame[299] = sum8(&frame[..299]);
        frame
    }

    fn vectors(name: &str) -> Frames {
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
            let set = set_on(&mut d, &mut drop, f, &v, req, given(f.key), name);
            let restart = || command_request(c, None);
            let cmd = cmd_on(&mut d, &mut drop, c, None, restart, given(c.key), name);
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
    fn no_protocol() -> Frames {
        let mut frames = vectors("v19.30");
        frames[2][298] = 3;
        frames[2] = sealed(frames[2]);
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
            "78.735 V  0.000 A  0.000 W  SOC 85 %  min 3.279 V #3  max 3.285 V #23  delta 0.005 V  \
             MOS 23.4 °C  T1 20.7 °C  T2 20.7 °C"
        );
        assert_eq!(
            of("v11.17"),
            "26.052 V  0.000 A  0.000 W  SOC 60 %  min 3.215 V #7  max 3.299 V #5  delta 0.085 V  \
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
