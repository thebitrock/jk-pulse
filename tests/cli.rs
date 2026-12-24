//! The program as a process: what only its arguments, its streams and its exit status show. No
//! battery is needed or reached: Bluetooth is switched off for every run.

use std::ffi::OsString;
use std::process::{Command, Output, Stdio};

/// `jkpulse ARGS`; never without one, that opens the window.
fn jkpulse<A: Into<OsString>>(args: impl IntoIterator<Item = A>) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_jkpulse"));
    c.args(args.into_iter().map(Into::into)).env("JKPULSE_NO_BLUETOOTH", "1");
    c.stdin(Stdio::null());
    c
}

/// What a run printed to stdout and to stderr, and its exit status.
fn ended(o: Output) -> (String, String, Option<i32>) {
    let text = |b| String::from_utf8(b).unwrap();
    (text(o.stdout), text(o.stderr), o.status.code())
}

fn typed(line: &str) -> (String, String, Option<i32>) {
    ended(jkpulse(line.split(' ')).output().unwrap())
}

#[test]
fn version_is_printed() {
    let version = format!("jkpulse {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(typed("--version"), (version, String::new(), Some(0)));
}

/// `jkpulse keys | head -1`, the reader gone before the first line: the end is quiet, with exit
/// status 1 (a panic's is 101).
#[test]
fn a_closed_pipe_ends_it_quietly() {
    for line in ["keys", "keys cell_ovp", "--help", "--version"] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let run = jkpulse([line].iter().flat_map(|l| l.split(' '))).stdout(writer).output();
        assert_eq!(ended(run.unwrap()), (String::new(), String::new(), Some(1)), "{line}");
    }
    // `2>&1 | head -1`: what goes to stderr finds no reader either.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let mut run = jkpulse("set JK-TEST cell_ovp 3.65".split(' '));
    let run = run.stdout(writer.try_clone().unwrap()).stderr(writer).status();
    assert_eq!(run.unwrap().code(), Some(1));
}

/// An argument that is not UTF-8 is an error that names its place and not its text: it may be a
/// passcode.
#[test]
fn an_argument_that_is_not_utf8_is_an_error() {
    #[cfg(unix)]
    let bad: OsString = std::os::unix::ffi::OsStringExt::from_vec(b"caf\xE9".to_vec());
    #[cfg(windows)]
    let bad: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0x63, 0xD800]);
    let args = ["set", "JK-TEST", "bt_passcode"].map(OsString::from).into_iter().chain([bad]);
    let why = "argument 4 is not UTF-8 text\n".to_string();
    assert_eq!(ended(jkpulse(args).output().unwrap()), (String::new(), why, Some(1)));
}

/// `set` and `cmd` listen the whole 20 s: they say so before it, once what was typed is good.
#[test]
fn a_write_says_that_it_looks_for_the_device() {
    let off = "scan failed: Bluetooth is switched off: JKPULSE_NO_BLUETOOTH is set\n";
    let looks = format!("looking for JK-TEST: listening for 20 s\n{off}");
    for (line, says) in [
        ("set JK-TEST cell_ovp 3.65", looks.as_str()),
        ("cmd JK-TEST restart --service JK-TEST", &looks),
        ("info JK-TEST", off),
        ("set JK-TEST soc abc", "soc is read only\n"),
    ] {
        assert_eq!(typed(line), (String::new(), says.into(), Some(1)), "{line}");
    }
}
