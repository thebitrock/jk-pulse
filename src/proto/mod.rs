//! Which protocol a BMS speaks, told from its own frames (`tell`), and the way from an older
//! protocol's frames to the one map this program reads: the JK02_32S addresses of `fields.rs`.
//!
//! One module per protocol, all of one shape, called through `Protocol`: `translate` turns a raw
//! frame into one with the JK02_32S map, `reports` says whether the device sends a field at all.
//! A code means another thing in another protocol (0x21 is the short-circuit delay in JK02_32S
//! and the voltage calibration in JK02_24S), so a guess never ends in a protocol: signs that
//! disagree are `Unknown`.

use crate::fields::{Block, Field, Value, byte, field, protocol_byte};
use crate::frame::{Frame, sum8};
use std::fmt;

pub mod jk02_24s;
pub mod jk02_32s;
pub mod jk04;

/// A protocol this program knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Jk02_24s,
    Jk04,
    /// `firmware`: the major number of the version (19 of 19.30), which `reports` depends on.
    Jk02_32s { firmware: u32 },
}

/// What the frames that came so far say (`tell`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    Known(Protocol),
    /// Not JK02_32S; the settings frame, not here yet, says which of the older two.
    Older,
    Unknown(Unknown),
}

/// Why the protocol is not known. A value, not a text, as `fields::Warning`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unknown {
    /// The firmware version does not begin with a number and a dot.
    Firmware,
    /// A command map, as JK02_32S has, with a firmware below 11.
    MapOnOldFirmware { firmware: u32 },
    /// Firmware 11 or newer with an empty command map.
    NoMapOnNewFirmware { firmware: u32 },
    /// Byte 298 says JK02_32S; the command map and the firmware say an older one.
    ByteOnOldFirmware { firmware: u32 },
    /// Byte 298 is neither 0 nor 2.
    Byte { byte: u8 },
    /// An older device whose settings frame is neither of the two older protocols'.
    Settings,
}

impl Unknown {
    /// The reason in words: Ukrainian when `uk`, else English.
    pub fn text(&self, uk: bool) -> String {
        match (*self, uk) {
            (Unknown::Firmware, false) => "Its firmware version cannot be read".into(),
            (Unknown::Firmware, true) => "Не вдається прочитати версію її прошивки".into(),
            (Unknown::MapOnOldFirmware { firmware }, false) => format!(
                "It sends a command list, as JK02_32S does, but its firmware is {firmware}, and \
                 that protocol begins with 11"
            ),
            (Unknown::MapOnOldFirmware { firmware }, true) => format!(
                "Вона надсилає список команд, як у JK02_32S, але її прошивка — {firmware}, а цей \
                 протокол починається з 11"
            ),
            (Unknown::NoMapOnNewFirmware { firmware }, false) => format!(
                "With firmware {firmware} it should speak JK02_32S, but its command list is empty"
            ),
            (Unknown::NoMapOnNewFirmware { firmware }, true) => format!(
                "З прошивкою {firmware} вона мала б говорити протоколом JK02_32S, але її список \
                 команд порожній"
            ),
            (Unknown::ByteOnOldFirmware { firmware }, false) => format!(
                "It names its protocol as JK02_32S, but its firmware is {firmware} and its \
                 command list is empty"
            ),
            (Unknown::ByteOnOldFirmware { firmware }, true) => format!(
                "Вона називає свій протокол JK02_32S, але її прошивка — {firmware}, а список \
                 команд порожній"
            ),
            (Unknown::Byte { byte }, false) => {
                format!("It gives its protocol the number {byte}; only 0 and 2 are known")
            }
            (Unknown::Byte { byte }, true) => {
                format!("Вона позначає свій протокол числом {byte}, а відомі лише 0 і 2")
            }
            (Unknown::Settings, false) => {
                "It is an older device, but its settings fit neither JK02_24S nor JK04".into()
            }
            (Unknown::Settings, true) => "Це старіший пристрій, але його налаштування не схожі \
                 ні на JK02_24S, ні на JK04"
                .into(),
        }
    }
}

/// The protocol of the device that sent these two raw frames; `settings` is `None` until its
/// settings frame is here.
///
/// The info frame has three signs: the command map (empty on the older protocols), the firmware
/// (11 and newer is JK02_32S) and byte 298 (2 is JK02_32S, 0 says nothing). The map and the
/// firmware must agree and the byte must not speak against them. The model and the hardware
/// version say nothing: JK-B2A8S20P exists with both protocols.
pub fn tell(info: &[u8; 300], settings: Option<&[u8; 300]>) -> Told {
    let Some(firmware) = firmware(info) else { return Told::Unknown(Unknown::Firmware) };
    let at = byte(Block::Info, 0x1490);
    let map = info[at..at + 32].iter().any(|&b| b != 0);
    Told::Unknown(match (protocol_byte(info), map, firmware >= 11) {
        (0 | 2, true, true) => return Told::Known(Protocol::Jk02_32s { firmware }),
        (0, false, false) => return settings.map_or(Told::Older, older),
        (2, false, false) => Unknown::ByteOnOldFirmware { firmware },
        (0 | 2, true, false) => Unknown::MapOnOldFirmware { firmware },
        (0 | 2, false, true) => Unknown::NoMapOnNewFirmware { firmware },
        (byte, ..) => Unknown::Byte { byte },
    })
}

/// Which of the two older protocols a settings frame is of, by its first value: the float 1.0 in
/// JK04, a cell voltage in mV in JK02_24S (600 on every capture). Nothing else is guessed at.
fn older(settings: &[u8; 300]) -> Told {
    debug_assert!(settings[4] == Block::Settings as u8, "a frame of type {}", settings[4]);
    match u32::from_le_bytes([settings[6], settings[7], settings[8], settings[9]]) {
        0x3F80_0000 => Told::Known(Protocol::Jk04),
        1..=5000 => Told::Known(Protocol::Jk02_24s),
        _ => Told::Unknown(Unknown::Settings),
    }
}

/// The major number of the firmware version: 7 of "7.1.0H", 11 of "11.288H".
fn firmware(info: &[u8; 300]) -> Option<u32> {
    let Value::Text(version) = field("firmware_version")?.read(info) else { return None };
    let (major, _) = version.split_once('.')?;
    // `parse` alone would take "+19".
    major.bytes().all(|b| b.is_ascii_digit()).then(|| major.parse().ok())?
}

/// A frame with its last byte made the sum of the others again: the end of every `translate`
/// that builds one.
pub fn sealed(mut f: [u8; 300]) -> Frame {
    f[299] = sum8(&f[..299]);
    Frame::from(f)
}

impl Protocol {
    /// Reads the info frame of a device whose protocol is not known: JK04 has the least in it
    /// (the model, the versions, the counters, the Bluetooth name and passcode), and all three
    /// protocols have that in the same place.
    pub(crate) const COMMON_INFO: Protocol = Protocol::Jk04;

    /// A raw frame of this protocol as one with the JK02_32S map, its sum good, so that
    /// `Field::read` reads it. `None`: it holds something that cannot be read (a float that is
    /// no number), and the whole frame is to be dropped. What the device does not send is 0 in
    /// the new frame: ask `reports` before showing it.
    pub fn translate(self, raw: Frame) -> Option<Frame> {
        match self {
            Protocol::Jk02_24s => jk02_24s::translate(raw),
            Protocol::Jk04 => jk04::translate(raw),
            Protocol::Jk02_32s { .. } => jk02_32s::translate(raw),
        }
    }

    /// Whether the device sends `f` at all. `frame` is the newest translated frame of `f`'s
    /// block: for some fields a value of 0 means "not sent".
    pub fn reports(self, f: &Field, frame: &[u8; 300]) -> bool {
        match self {
            Protocol::Jk02_24s => jk02_24s::reports(f, frame),
            Protocol::Jk04 => jk04::reports(f, frame),
            Protocol::Jk02_32s { firmware } => jk02_32s::reports(f, frame, firmware),
        }
    }
}

impl fmt::Display for Protocol {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Protocol::Jk02_24s => "JK02_24S",
            Protocol::Jk04 => "JK04",
            Protocol::Jk02_32s { .. } => "JK02_32S",
        })
    }
}

/// Messages here name files, fields and offsets, never bytes: the CI log is public.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fields::FIELDS;
    use std::path::Path;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors");

    /// `tests/vectors/<name>.bin`, for the tests of the translators and of who calls them.
    pub(crate) fn vector(name: &str) -> [u8; 300] {
        let b = std::fs::read(Path::new(DIR).join(format!("{name}.bin")));
        let b = b.unwrap_or_else(|e| panic!("{name}: {e}"));
        // Not `expect`: it would print the bytes.
        <[u8; 300]>::try_from(b).unwrap_or_else(|b| panic!("{name}: {} bytes, not 300", b.len()))
    }

    /// Every 300-byte vector there is, a file added later included.
    fn vectors() -> Vec<(String, [u8; 300])> {
        let files = std::fs::read_dir(DIR).expect("tests/vectors").map(|e| e.unwrap().path());
        let mut names: Vec<String> = files
            .filter(|p| p.extension().is_some_and(|x| x == "bin"))
            .map(|p| p.file_stem().unwrap().to_str().unwrap().to_owned())
            .collect();
        names.sort();
        names.into_iter().map(|n| (n.clone(), vector(&n))).collect()
    }

    /// `info` with another firmware version.
    fn with_firmware(mut info: [u8; 300], version: &str) -> [u8; 300] {
        info[30..38].fill(0);
        info[30..30 + version.len()].copy_from_slice(version.as_bytes());
        info
    }

    fn with_byte(mut f: [u8; 300], at: usize, b: u8) -> [u8; 300] {
        f[at] = b;
        f
    }

    #[test]
    fn older_devices_are_told_in_two_steps() {
        for (name, want) in [
            ("jk02_24s-7.1", Protocol::Jk02_24s),
            ("jk02_24s-10.07", Protocol::Jk02_24s),
            ("jk04-3.3", Protocol::Jk04),
        ] {
            let info = vector(&format!("{name}-info"));
            let settings = vector(&format!("{name}-settings"));
            assert_eq!(tell(&info, None), Told::Older, "{name}");
            assert_eq!(tell(&info, Some(&settings)), Told::Known(want), "{name}");
        }
        // No whole info frame of the JK-B5A24S 8.0.3M was at hand: 3.3's with its version.
        let info = with_firmware(vector("jk04-3.3-info"), "8.0.3M");
        assert_eq!(tell(&info, None), Told::Older);
        let settings = vector("jk04-8.0-settings");
        assert_eq!(tell(&info, Some(&settings)), Told::Known(Protocol::Jk04));
    }

    #[test]
    fn jk02_32s_is_told_by_the_info_frame_alone() {
        // 19.30 stands for 19.27: byte 298 is 2 on both.
        for (name, firmware) in [("v11.17", 11), ("v14.20", 14), ("v15.38", 15), ("v19.30", 19)] {
            let want = Told::Known(Protocol::Jk02_32s { firmware });
            assert_eq!(tell(&vector(&format!("{name}-info")), None), want, "{name}");
        }
        assert_eq!(vector("v19.30-info")[298], 2);
        // A settings frame changes nothing.
        let (info, settings) = (vector("v11.17-info"), vector("v11.17-settings"));
        assert_eq!(tell(&info, Some(&settings)), tell(&info, None));
    }

    #[test]
    fn signs_that_disagree_are_unknown() {
        let (new, old) = (vector("v11.17-info"), vector("jk02_24s-10.07-info"));
        let mut no_map = new;
        no_map[150..182].fill(0);
        let newest = vector("v19.30-info"); // byte 298 is 2
        let mut no_map_2 = newest;
        no_map_2[150..182].fill(0);
        for (info, want) in [
            (with_firmware(new, "10.07"), Unknown::MapOnOldFirmware { firmware: 10 }),
            // One bit anywhere in the map is a map.
            (with_byte(old, 181, 0x80), Unknown::MapOnOldFirmware { firmware: 10 }),
            (with_firmware(newest, "9.1"), Unknown::MapOnOldFirmware { firmware: 9 }),
            (no_map, Unknown::NoMapOnNewFirmware { firmware: 11 }),
            (no_map_2, Unknown::NoMapOnNewFirmware { firmware: 19 }),
            (with_firmware(old, "11.0"), Unknown::NoMapOnNewFirmware { firmware: 11 }),
            (with_byte(old, 298, 2), Unknown::ByteOnOldFirmware { firmware: 10 }),
            (with_byte(old, 298, 1), Unknown::Byte { byte: 1 }),
            (with_byte(new, 298, 3), Unknown::Byte { byte: 3 }),
            (with_firmware(new, ""), Unknown::Firmware),
            (with_firmware(old, "H"), Unknown::Firmware),
        ] {
            // The settings frame does not settle it.
            for settings in [None, Some(&vector("jk02_24s-10.07-settings"))] {
                assert_eq!(tell(&info, settings), Told::Unknown(want));
            }
        }
    }

    #[test]
    fn settings_of_neither_older_protocol_are_unknown() {
        let info = vector("jk02_24s-10.07-info");
        let settings = |v: u32| {
            let mut s = vector("jk02_24s-10.07-settings");
            s[6..10].copy_from_slice(&v.to_le_bytes());
            tell(&info, Some(&s))
        };
        for mv in [1, 600, 5000] {
            assert_eq!(settings(mv), Told::Known(Protocol::Jk02_24s), "{mv}");
        }
        assert_eq!(settings(1f32.to_bits()), Told::Known(Protocol::Jk04));
        // 0 is both 0 mV and 0.0; the others are no cell voltage in mV and no 1.0.
        for v in [0, 5001, 0.6f32.to_bits(), 1f32.to_bits() + 1, u32::MAX] {
            assert_eq!(settings(v), Told::Unknown(Unknown::Settings), "{v:#x}");
        }
    }

    #[test]
    fn firmware_major() {
        let of = |s: &str| firmware(&with_firmware(vector("v19.30-info"), s));
        for (s, n) in [("7.1.0H", 7), ("8.0.3M", 8), ("10.07", 10), ("11.288H", 11)] {
            assert_eq!(of(s), Some(n), "{s}");
        }
        for s in ["", ".", ".30", "1930", "V19.30", "+19.30", " 9.1", "1x.30"] {
            assert_eq!(of(s), None, "{s:?}");
        }
    }

    #[test]
    fn every_reason_has_words_in_both_languages() {
        for u in [
            Unknown::Firmware,
            Unknown::MapOnOldFirmware { firmware: 10 },
            Unknown::NoMapOnNewFirmware { firmware: 10 },
            Unknown::ByteOnOldFirmware { firmware: 10 },
            Unknown::Byte { byte: 10 },
            Unknown::Settings,
        ] {
            let (en, uk) = (u.text(false), u.text(true));
            let cyrillic = |s: &str| s.chars().any(|c| ('а'..='я').contains(&c));
            assert!(!en.is_empty() && !cyrillic(&en), "{en}");
            assert!(cyrillic(&uk), "{uk}");
            let number = !matches!(u, Unknown::Firmware | Unknown::Settings);
            assert_eq!((en.contains("10"), uk.contains("10")), (number, number), "{en} / {uk}");
        }
    }

    #[test]
    fn names_as_people_write_them() {
        assert_eq!(Protocol::Jk02_24s.to_string(), "JK02_24S");
        assert_eq!(Protocol::Jk04.to_string(), "JK04");
        assert_eq!(Protocol::Jk02_32s { firmware: 19 }.to_string(), "JK02_32S");
    }

    #[test]
    fn jk02_32s_frames_pass_byte_for_byte() {
        for (name, f) in vectors().into_iter().filter(|(n, _)| n.starts_with('v')) {
            let p = Protocol::Jk02_32s { firmware: 11 };
            assert!(p.translate(Frame::from(f)) == Some(Frame::from(f)), "{name}");
        }
    }

    /// Whatever the three modules answer, `Protocol` asks the right one.
    #[test]
    fn each_protocol_asks_its_own_module() {
        for (name, f) in vectors() {
            let raw = || Frame::from(f);
            let p = Protocol::Jk02_24s;
            assert!(p.translate(raw()) == jk02_24s::translate(raw()), "{p}, {name}");
            let p = Protocol::Jk04;
            assert!(p.translate(raw()) == jk04::translate(raw()), "{p}, {name}");
            for x in FIELDS.iter().filter(|x| x.block as u8 == f[4]) {
                let key = x.key;
                assert_eq!(Protocol::Jk02_24s.reports(x, &f), jk02_24s::reports(x, &f), "{key}");
                assert_eq!(Protocol::Jk04.reports(x, &f), jk04::reports(x, &f), "{key}");
                for firmware in [11, 14, 15, 19] {
                    let got = Protocol::Jk02_32s { firmware }.reports(x, &f);
                    assert_eq!(got, jk02_32s::reports(x, &f, firmware), "{key}, {firmware}");
                }
            }
        }
    }

    #[test]
    fn sealed_makes_the_sum_good() {
        let f = with_byte(vector("v19.30-telemetry"), 6, 0x55);
        assert!(sum8(&f[..299]) != f[299]);
        let s = sealed(f);
        assert!(sum8(&s[..299]) == s[299] && s[..299] == f[..299]);
    }

    /// What stands where an info frame holds an identifier: (offset, dummies). The v19.30 ones;
    /// the text ends at the first zero and the rest of the 16 bytes is zero too.
    const DUMMIES: [(&str, usize, usize, &[&str]); 7] = [
        ("Bluetooth name", 46, 16, &["JK-TEST"]),
        ("passcode", 62, 16, &["1111"]),
        ("manufacturing date", 78, 8, &["", "230101", "260925"]),
        ("serial", 86, 16, &["TESTSERIAL0"]),
        ("user data 1", 102, 16, &[""]),
        ("setup passcode", 118, 16, &["222222"]),
        ("user data 2", 134, 16, &["JK-BMS"]),
    ];

    /// The identifiers of an info frame that are not a dummy.
    fn real_identifiers(info: &[u8; 300]) -> Vec<&'static str> {
        let dummy = |b: &[u8], d: &str| {
            b.starts_with(d.as_bytes()) && b[d.len()..].iter().all(|&x| x == 0)
        };
        let real = DUMMIES.iter().filter(|(_, at, len, dummies)| {
            !dummies.iter().any(|d| dummy(&info[*at..at + len], d))
        });
        real.map(|(what, ..)| *what).collect()
    }

    #[test]
    fn vectors_hold_no_real_identifier() {
        let info = Block::Info as u8;
        let infos: Vec<_> = vectors().into_iter().filter(|(_, f)| f[4] == info).collect();
        assert!(infos.len() >= 7, "info vectors: {}", infos.len());
        for (name, f) in &infos {
            let real = real_identifiers(f);
            assert!(real.is_empty(), "{name}: not a dummy: {real:?}");
        }
    }

    #[test]
    fn one_changed_byte_of_an_identifier_is_found() {
        let info = vector("jk02_24s-10.07-info");
        for (what, at, len, _) in DUMMIES {
            for i in at..at + len {
                let bad = with_byte(info, i, info[i] ^ 0x01);
                assert_eq!(real_identifiers(&bad), [what], "offset {i}");
            }
        }
    }

    #[test]
    fn dummies_stand_where_the_table_reads_them() {
        for (key, at) in [
            ("bt_name", 46),
            ("bt_passcode", 62),
            ("manufacturing_date", 78),
            ("serial", 86),
            ("device_name", 102),
            ("setup_passcode", 118),
            ("user_data", 134),
        ] {
            let f = field(key).unwrap();
            assert_eq!((byte(f.block, f.addr), f.block), (at, Block::Info), "{key}");
            assert!(DUMMIES.iter().any(|d| d.1 == at), "{key}");
        }
    }

    #[test]
    fn vectors_are_whole_frames_of_the_type_they_are_named_for() {
        let all = vectors();
        assert!(all.len() >= 21, "vectors: {}", all.len());
        for (name, f) in all {
            let kind = match name.rsplit('-').next() {
                Some("settings") => Block::Settings,
                Some("telemetry") => Block::Telemetry,
                Some("info") => Block::Info,
                _ => panic!("{name}: no type in the name"),
            };
            assert!(f[..4] == [0x55, 0xAA, 0xEB, 0x90], "{name}: header");
            assert_eq!(f[4], kind as u8, "{name}: type");
            assert!(sum8(&f[..299]) == f[299], "{name}: sum");
        }
    }
}
