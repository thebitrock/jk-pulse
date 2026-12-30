//! What the window remembers for the next start, in one small text file of the user's: the
//! language chosen by hand, the window's size, and the batteries that were connected (name, id and
//! address type). Never a passcode, a serial number or a reading: no field of a BMS goes into it.

use super::i18n::Lang;
use jkpulse::bt::Found;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The window's smallest size, and its size at the very first start.
pub const MIN: [u32; 2] = [900, 600];
pub const FIRST: [u32; 2] = [1280, 860];
/// A change is written once nothing has changed for so long: a window being resized is written
/// once, not at every step.
const SETTLED: Duration = Duration::from_secs(1);
/// More of a file than this is not read: it is not one of ours.
const LONGEST: u64 = 1 << 20;

const HEAD: &str = "# What JK Pulse remembers: the language, the window, the tray, the batteries used.\n";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prefs {
    /// Only when chosen by hand: else the system's.
    pub lang: Option<Lang>,
    /// The window's size while it is not maximized, without the zoom.
    pub size: Option<[u32; 2]>,
    pub maximized: bool,
    /// The tray icon is on.
    pub tray: bool,
    /// With no RSSI: that is a search's.
    pub batteries: Vec<Found>,
}

/// A battery's name with nothing in it that could end its line.
fn one_line(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).collect()
}

/// A battery's line without its key: "random C0:… JK-NAME"; the name goes last, it may have
/// spaces.
fn battery(line: &str) -> Option<Found> {
    let mut parts = line.splitn(3, ' ');
    let random = match parts.next()? {
        "public" => false,
        "random" => true,
        _ => return None,
    };
    let id = parts.next().filter(|id| !id.is_empty())?.to_string();
    Some(Found { name: one_line(parts.next().unwrap_or_default()), id, rssi: None, random })
}

impl Prefs {
    /// What `text` says. A line that is not known (a newer version's) or is damaged is left out.
    fn parse(text: &str) -> Prefs {
        let mut p = Prefs::default();
        for (key, rest) in text.lines().filter_map(|l| l.split_once(' ')) {
            match key {
                "language" => p.lang = Lang::from_code(rest).or(p.lang),
                "window" => {
                    let size = rest.split_once(' ').and_then(|(w, h)| {
                        let side = |s: &str, min: u32| Some(s.parse::<u32>().ok()?.max(min));
                        // eframe keeps the size within the screen's.
                        Some([side(w, MIN[0])?, side(h, MIN[1])?])
                    });
                    p.size = size.or(p.size);
                }
                "maximized" => p.maximized = rest == "yes",
                "tray" => p.tray = rest == "yes",
                "battery" => {
                    let new = battery(rest).filter(|b| p.batteries.iter().all(|x| x.id != b.id));
                    p.batteries.extend(new);
                }
                _ => {}
            }
        }
        p
    }

    fn text(&self) -> String {
        let mut t = HEAD.to_string();
        if let Some(l) = self.lang {
            t += &format!("language {}\n", l.code());
        }
        if let Some([w, h]) = self.size {
            t += &format!("window {w} {h}\n");
        }
        if self.maximized {
            t += "maximized yes\n";
        }
        if self.tray {
            t += "tray yes\n";
        }
        for b in &self.batteries {
            let kind = if b.random { "random" } else { "public" };
            t += &format!("battery {kind} {} {}\n", b.id, one_line(&b.name));
        }
        t
    }
}

/// Where the file is on this system; `None` when the system does not say where settings go.
pub fn path() -> Option<PathBuf> {
    place(std::env::consts::OS, |k| std::env::var_os(k))
}

/// `path` with the system and its variables given (tests).
fn place(os: &str, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    // The XDG rules: a path that is not absolute counts as unset.
    let var = |k| var(k).map(PathBuf::from).filter(|p| p.is_absolute());
    let folder = match os {
        "windows" => var("APPDATA")?,
        "macos" => var("HOME")?.join("Library/Application Support"),
        _ => var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?,
    };
    Some(folder.join("jkpulse").join("remembered.txt"))
}

/// Writes `text` to `path` through a file beside it and a rename, so the file is always whole. On
/// Linux and macOS only its owner can read it.
fn put(path: &Path, text: &str) -> io::Result<()> {
    let mut folder = DirBuilder::new();
    let mut file = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
        folder.mode(0o700);
        file.mode(0o600);
    }
    folder.recursive(true).create(path.parent().unwrap_or(path))?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    // One left by a crash; made anew, so that it has the mode above.
    let _ = fs::remove_file(&temporary);
    let mut file = file.write(true).create_new(true).open(&temporary)?;
    let written = file.write_all(text.as_bytes());
    drop(file); // Windows renames no open file
    let done = written.and_then(|()| fs::rename(&temporary, path));
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    done
}

/// The file and what it holds. Written when what the window wants kept is something else.
// ponytail: two windows at once each write the whole file, the last one wins; merge what is on
// the disk before a write if people run several.
pub struct Keeper {
    path: PathBuf,
    /// What the file says, as far as it could be read.
    pub saved: Prefs,
    want: Prefs,
    since: Instant,
}

impl Keeper {
    /// Reads the file at `path`; none yet is an empty one. `None` for one that is there and cannot
    /// be read: it is not written over either.
    pub fn open(path: PathBuf) -> Option<Keeper> {
        let mut bytes = Vec::new();
        match File::open(&path).and_then(|f| f.take(LONGEST).read_to_end(&mut bytes)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return None,
            _ => {}
        }
        let saved = Prefs::parse(&String::from_utf8_lossy(&bytes));
        Some(Keeper { path, want: saved.clone(), saved, since: Instant::now() })
    }

    /// Takes in what is to be kept at `now`, and writes it once it has settled. The time left
    /// until then, when there is something to write.
    pub fn keep(&mut self, want: Prefs, now: Instant) -> Option<Duration> {
        if self.want != want {
            (self.want, self.since) = (want, now);
        }
        if self.want == self.saved {
            return None;
        }
        let left = SETTLED.saturating_sub(now.saturating_duration_since(self.since));
        if left.is_zero() {
            self.write();
            return None;
        }
        Some(left)
    }

    /// Writes what is not written yet, settled or not. One that fails is tried again at the next
    /// change: the window works without it.
    pub fn write(&mut self) {
        if self.want == self.saved {
            return;
        }
        self.saved = self.want.clone();
        if let Err(e) = put(&self.path, &self.want.text()) {
            // Not `eprintln!`: it panics where nobody listens.
            let _ = writeln!(io::stderr(), "cannot write {}: {e}", self.path.display());
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A folder of a test's own, removed at its end: never the user's.
    pub struct Temp(pub PathBuf);

    impl Temp {
        pub fn new(name: &str) -> Temp {
            let dir = format!("jkpulse-prefs-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir(&dir).unwrap();
            Temp(dir)
        }

        /// The file's place, in a folder that is not there yet.
        pub fn file(&self) -> PathBuf {
            self.0.join("jkpulse").join("remembered.txt")
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn found(name: &str, id: &str, random: bool) -> Found {
        Found { name: name.into(), id: id.into(), rssi: None, random }
    }

    fn some() -> Prefs {
        let batteries = vec![
            found("JK-TEST", "AA:BB:CC:00:00:01", false),
            found(" JK  Батарея 2 ", "AA:BB:CC:00:00:02", true),
            found("", "demo-3", false),
        ];
        let (lang, size) = (Some(Lang::Uk), Some([1100, 700]));
        Prefs { lang, size, maximized: true, tray: true, batteries }
    }

    /// What is written is read again, by way of the disk; what is not set stays so.
    #[test]
    fn a_round_trip() {
        let dir = Temp::new("round");
        for want in [some(), Prefs { lang: Some(Lang::En), ..Prefs::default() }] {
            let mut k = Keeper::open(dir.file()).expect("no file yet is no error");
            let now = Instant::now();
            assert_eq!(k.keep(want.clone(), now), Some(SETTLED));
            assert_eq!(k.keep(want.clone(), now + SETTLED), None);
            assert_eq!(Keeper::open(dir.file()).unwrap().saved, want);
        }
        let left: Vec<_> = fs::read_dir(dir.0.join("jkpulse")).unwrap().collect();
        assert_eq!(left.len(), 1, "no temporary file is left: {left:?}");
        assert_eq!(Prefs::parse(&Prefs::default().text()), Prefs::default());
    }

    /// Written once a change has settled, and only then; `write` (the window closes) at once.
    #[test]
    fn written_when_a_change_has_settled() {
        let dir = Temp::new("settled");
        let mut k = Keeper::open(dir.file()).unwrap();
        let (now, half) = (Instant::now(), SETTLED / 2);
        assert_eq!(k.keep(Prefs::default(), now), None, "nothing changed");
        let sized = |w| Prefs { size: Some([w, 700]), ..Prefs::default() };
        assert_eq!(k.keep(sized(1000), now), Some(SETTLED));
        assert_eq!(k.keep(sized(1001), now + half), Some(SETTLED), "it still changes");
        assert_eq!(k.keep(sized(1001), now + SETTLED), Some(half));
        assert!(!dir.file().exists());
        k.write();
        assert_eq!(Keeper::open(dir.file()).unwrap().saved, sized(1001));
        fs::remove_file(dir.file()).unwrap();
        assert_eq!(k.keep(sized(1001), now + 9 * SETTLED), None);
        k.write();
        assert!(!dir.file().exists(), "nothing changed since: not written again");
    }

    /// Of a damaged file the lines that can be read count, and no line stops the start.
    #[test]
    fn a_damaged_file() {
        let dir = Temp::new("damaged");
        fs::create_dir(dir.0.join("jkpulse")).unwrap();
        let text = b"\xff\xfe\0language\nlanguage xx\nlanguage uk\nwindow 1000\nwindow x 700\n\
            window -5 99999999999\nmaximized perhaps\nbattery\nbattery public\nbattery public \n\
            battery odd id-1 A\nbattery random id-2 B \xff\nbattery public id-2 again\nbattery pub";
        fs::write(dir.file(), text).unwrap();
        let p = Keeper::open(dir.file()).unwrap().saved;
        assert_eq!((p.lang, p.size, p.maximized), (Some(Lang::Uk), None, false));
        assert_eq!(p.batteries, [found("B \u{fffd}", "id-2", true)]);
        fs::write(dir.file(), b"").unwrap();
        assert_eq!(Keeper::open(dir.file()).unwrap().saved, Prefs::default());
        // A size no window can have: the smallest one.
        assert_eq!(Prefs::parse("window 0 5000\r\n").size, Some([MIN[0], 5000]));
    }

    /// A newer version's lines are left out, the known ones count.
    #[test]
    fn unknown_lines_are_left_out() {
        let text = format!("version 9\n{}theme dark\n\nbatteries 3\nbattery9 x\n", some().text());
        assert_eq!(Prefs::parse(&text), some());
    }

    /// Whoever is in range chooses the name: it cannot write a line of its own.
    #[test]
    fn a_name_stays_on_its_line() {
        let bad = found("JK\nlanguage en\r\nbattery public x y", "id-1", false);
        let p = Prefs { batteries: vec![bad], ..some() };
        let got = Prefs::parse(&p.text());
        assert_eq!((got.lang, got.batteries.len()), (Some(Lang::Uk), 1));
        assert_eq!(got.batteries[0].name, "JKlanguage enbattery public x y");
    }

    /// A folder that cannot be written (here: a file stands in its place) stops nothing, and the
    /// failed write is not tried at every frame. A file that cannot be read is let alone.
    #[test]
    fn a_folder_that_cannot_be_written() {
        let dir = Temp::new("unwritable");
        let place = dir.0.join("taken");
        fs::write(&place, "a file").unwrap();
        assert!(put(&place.join("remembered.txt"), "x").is_err());
        let mut k = Keeper { path: place.join("remembered.txt"), ..blank() };
        let now = Instant::now();
        k.keep(some(), now);
        assert_eq!(k.keep(some(), now + SETTLED), None);
        assert_eq!(k.keep(some(), now + 2 * SETTLED), None, "not tried again");
        assert_eq!(fs::read(&place).unwrap(), b"a file");
        assert!(Keeper::open(dir.0.clone()).is_none(), "a folder is no file to read");
    }

    fn blank() -> Keeper {
        let (saved, want) = Default::default();
        Keeper { path: PathBuf::new(), saved, want, since: Instant::now() }
    }

    #[cfg(unix)]
    #[test]
    fn only_its_owner_can_read_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = Temp::new("mode");
        put(&dir.file(), "one").unwrap();
        // Also when the file was open to all before.
        fs::set_permissions(dir.file(), fs::Permissions::from_mode(0o644)).unwrap();
        put(&dir.file(), "two").unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&dir.file()), mode(&dir.0.join("jkpulse"))), (0o600, 0o700));
        assert_eq!(fs::read(dir.file()).unwrap(), b"two");
    }

    /// Each system's own folder; Linux by the XDG rules.
    #[cfg(unix)]
    #[test]
    fn the_file_is_in_the_systems_folder() {
        let at = |os, vars: &[(&str, &str)]| {
            let var = |k: &str| Some(vars.iter().find(|v| v.0 == k)?.1.into());
            place(os, var).map(|p| p.display().to_string())
        };
        let (home, xdg) = (("HOME", "/home/x"), ("XDG_CONFIG_HOME", "/cfg"));
        let is = |p: &str| Some(p.to_string());
        assert_eq!(at("linux", &[home, xdg]), is("/cfg/jkpulse/remembered.txt"));
        for unset in ["", "relative"] {
            let vars = [home, ("XDG_CONFIG_HOME", unset)];
            assert_eq!(at("linux", &vars), is("/home/x/.config/jkpulse/remembered.txt"));
        }
        let mac = "/home/x/Library/Application Support/jkpulse/remembered.txt";
        assert_eq!(at("macos", &[home, xdg]), is(mac));
        assert_eq!(at("windows", &[home, ("APPDATA", "/app")]), is("/app/jkpulse/remembered.txt"));
        assert_eq!((at("linux", &[]), at("windows", &[home])), (None, None));
    }
}
