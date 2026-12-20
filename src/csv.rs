//! The CSV of a telemetry capture (`watch --csv`, the window's "save"): `time`, then every
//! telemetry key. Nothing of the settings or of frame 0x03 (passcodes, serial, names) goes in.

use crate::fields::{Block, FIELDS, Field};
use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;

fn telemetry_fields() -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().filter(|f| f.block == Block::Telemetry)
}

/// A new CSV file at `path` with its header. An existing file is refused, never overwritten: it
/// may hold an earlier capture.
pub fn open_new(path: &Path) -> io::Result<File> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(format!("{}\n", header()).as_bytes())?;
    Ok(file)
}

/// The header: `time`, then every telemetry key.
pub fn header() -> String {
    let keys = telemetry_fields().map(|f| f.key);
    std::iter::once("time").chain(keys).collect::<Vec<_>>().join(",")
}

/// One row: unix time, then every telemetry value as a plain number (`NA`: no sensor).
pub fn row(unix_secs: f64, telemetry: &[u8; 300]) -> String {
    let plain = |f: &Field| {
        let s = f.show(telemetry, false);
        s.strip_suffix(f.unit).unwrap_or(&s).trim_end().to_string()
    };
    let values = telemetry_fields().map(plain);
    std::iter::once(format!("{unix_secs:.3}")).chain(values).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fields::{Block, FIELDS, field};
    use std::io::ErrorKind;

    fn telemetry() -> [u8; 300] {
        *include_bytes!("../tests/vectors/v19.30-telemetry.bin")
    }

    #[test]
    fn csv_header_lists_telemetry_keys() {
        let h = header();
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
        let r = row(1_766_000_000.25, &telemetry());
        let vals: Vec<&str> = r.split(',').collect();
        assert_eq!(vals.len(), cols.len());
        assert_eq!(vals[0], "1766000000.250");
        let v = field("pack_voltage").unwrap().show(&telemetry(), false);
        let i = cols.iter().position(|&c| c == "pack_voltage").unwrap();
        assert_eq!(format!("{} V", vals[i]), v);
    }

    #[test]
    fn row_matches_header() {
        let cols = header().split(',').count();
        assert_eq!(row(0.0, &telemetry()).split(',').count(), cols);
        // A telemetry frame of zeros has as many fields too: the count never depends on the data.
        let mut zeros = [0; 300];
        zeros[4] = Block::Telemetry as u8;
        assert_eq!(row(0.0, &zeros).split(',').count(), cols);
    }

    #[test]
    fn csv_file_is_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("jkpulse-csv-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir); // left by a failed run whose pid came back
        std::fs::create_dir_all(&dir).unwrap();
        // A new path: the header, once.
        let new = dir.join("new.csv");
        drop(open_new(&new).unwrap());
        assert_eq!(std::fs::read_to_string(&new).unwrap(), format!("{}\n", header()));
        // A file that is there (an earlier capture): refused, left as it was.
        let old = dir.join("old.csv");
        std::fs::write(&old, "time,soc\n1766000000.000,87\n").unwrap();
        assert_eq!(open_new(&old).unwrap_err().kind(), ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "time,soc\n1766000000.000,87\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
