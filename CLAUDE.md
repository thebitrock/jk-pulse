# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.
Keep it short: it is loaded into every session. What is known about one area lives in `.claude/rules/`
(each file loads by itself when a file in its `paths:` is read or edited); see "Where the knowledge is".

## Goal

JK Pulse: a desktop Bluetooth client for JK-BMS batteries (JK-PB series, the JK02 protocol) on Linux,
Windows and macOS. One binary, `jkpulse`: with no arguments an egui window, else a CLI; both on one
library (`src/lib.rs`). The user's aim: read and write every parameter, everything JK's Android app does
and more. Public, MIT, github.com/thebitrock/jk-pulse; unofficial, not affiliated with JK BMS / Jikong.

Sources, all outside this repository:
- The design (the spec; a device-verified doc wins over it): `~/Projects/rea/docs/2026-12-20-jk-ble-client-design.md`.
  Plans: `~/Projects/rea/docs/2026-12-20-jkble-plan-1-core.md` (the CLI) and `…-plan-2-window.md` (the
  window, Tasks 0–14). JK Android app inventory: `~/Projects/rea/docs/2026-12-20-jk-android-app-inventory.md`.
  The approved look: `~/Projects/rea/docs/jkble-mockup/`.
- The protocol and register facts: `~/Projects/jkbms/docs/` (also github.com/thebitrock/jkbms), each fact
  marked ✔ verified / ○ expected / ? guessed. Use those marks when writing about a field.

## Name

The product is JK Pulse (the user's choice, 2026-12-20): crate, lib and binary `jkpulse`, window title
"JK Pulse", repository `thebitrock/jk-pulse` (renamed from `jkble`; GitHub redirects the old name). Kept on
purpose: the local folder `~/Projects/rea/tools/jkble` and the branch names `jkble-plan-*`.

## Commands

```sh
cargo test                                  # everything (lib, bin, doc tests); one test: cargo test NAME
cargo build --release                       # target/release/jkpulse
PATH="$HOME/.cargo/bin:$PATH" cargo check --all-targets --target x86_64-pc-windows-msvc   # Windows check
tools/shots.sh DIR          # every page from the test vectors as PNGs, off the desktop (needs mutter)
tools/shots.sh DIR a b      # only the shots whose names contain a or b
JKPULSE_WRITE_DOCS=1 cargo test docs_are_current   # regenerate docs/fields*.md from src/help.rs
tools/readme/render.sh                      # the README pictures (needs mutter, Chrome, ffmpeg, magick)
python3 tools/notices.py --target T --out F # THIRD-PARTY-NOTICES.txt for a target (CI runs it)
./target/release/jkpulse --help             # the CLI
```

- The rustup toolchain is in `~/.cargo/bin`; `/usr/bin/cargo` (Fedora's) has no Windows standard library,
  so the Windows check needs the PATH above.
- `rustfmt` and `clippy` are not installed; installing them is a download: ask the user first. CI runs
  neither. Keep lines under 100 columns by hand.

## Architecture

- Library, from the wire up: `frame.rs` (20-byte requests, 300-byte frames, acks; `Reassembler`) →
  `session.rs` (the request / answer discipline as a pure state machine: one request in flight) →
  `link.rs` (`Link` trait; `drive` runs a session on its own thread, tells which protocol the device
  speaks and hands each frame on with the JK02_32S map through `proto/`; it writes only to a device known to
  speak JK02_32S) ← the transports: `att.rs` (Linux: an
  own ATT client over an L2CAP socket), `win.rs` (Windows: an own GATT link over WinRT), `gatt.rs` (the
  FFE1 pick all of them share) and `bt.rs` (scan with btleplug everywhere; open: ATT on Linux, `win.rs`
  on Windows, btleplug on macOS, which still cannot use a module with two FFE1). On top: `fields.rs` (the field and
  command table), `values.rs` (values in words), `help.rs` (a help text per key), `guard.rs` (what a
  write or a command must pass; shared by CLI and window), `hub.rs` (the window's devices: a thread each,
  reconnect, 2 h history, CSV), `csv.rs`.
- Binary: `main.rs` is the CLI and starts the window (`gui/`) with no arguments. The window never waits on
  Bluetooth: it polls the hub in `App::logic`. It has one `Edit` (`gui/edit.rs`): one write or command at a
  time, through the one send gate in `gui/settings.rs`, which the Device and Service pages also use.
  Its files: `gui/mod.rs` the app, `gui/bar.rs` the top bar, a file a page, `gui/shots.rs` the demo data
  and pictures of a debug build, `gui/testing.rs` what its tests share.
- Tests run on the V19.30 vectors in `tests/vectors/` (dummies for every identifier) and a demo hub.

## Rules that hold everywhere

- The bench battery is a live installation. Connecting to it needs the user's yes each time. Writes from
  a session: only Normal, reversible fields, each announced in chat first; Careful and Service writes and
  every command need a yes for that action. Save the settings before, read them back after, and restore
  anything that changed. A subagent never scans or connects. Bluetooth is off in every session
  (`JKPULSE_NO_BLUETOOTH` in `.claude/settings.json`); `bench.md` says how a yes lifts it.
- Never send 0xFF, 0xA3, 0xC4 or 0xFE (the library refuses them). Never print or log the bytes of a type-3
  (info) frame. `info --show-passcodes` is run only by the user.
- Nothing with a real serial, Bluetooth name, MAC, passcode or LAN address goes into a commit, a test vector,
  a picture, a log, a transcript or the public repository. Keep a device's name in a private file and pass
  it by `$(cat file)`; filter command output that would show it. The private captures in
  `~/Projects/rea/captures/` hold real passcodes: never read them into a subagent.
- The repository is public. Pushing needs the user's yes (given for the branch being worked on and its
  later commits); a tag (a release) needs its own yes. Check CI after every push that starts it
  (`gh run list --repo thebitrock/jk-pulse`): it was red unnoticed for three pushes once.
- Newest crate versions (the user's wish): upgrade rather than pin. eframe / egui 0.38, egui_plot 0.39.
- Every visible text is an `(en, uk)` pair; the Ukrainian must read naturally (`.claude/rules/window.md`).

## Where the knowledge is

| Area | `.claude/rules/` | Loads with |
|---|---|---|
| JK02 and the older protocols, the session, Linux ATT, Windows GATT, scanning, radio | `protocol.md` | `frame.rs`, `session.rs`, `link.rs`, `proto/`, `att.rs`, `win.rs`, `gatt.rs`, `bt.rs`, `tests/vectors/` |
| The field table, values in words, guards, verified writes | `fields.md` | `fields.rs`, `values.rs`, `guard.rs` |
| The write path: edit, lock, send gate, read-back, passcodes | `writes.md` | `gui/edit.rs`, `gui/settings.rs`, `gui/device.rs`, `gui/service.rs`, `guard.rs` |
| The window: pages, look, language, shots, own frame | `window.md` | `src/gui/**` |
| The hub and CSV | `hub.md` | `hub.rs`, `csv.rs` |
| The CLI | `cli.md` | `main.rs` |
| Help texts and the docs reference | `help-docs.md` | `help.rs`, `gui/help.rs`, `docs/*.md` |
| CI, releases, notices, README and its pictures | `release.md` | `.github/`, `tools/`, `README.md`, `docs/img/`, `Cargo.*` |
| Work on the bench battery | `bench.md` | nothing: read it before any bench session |
| Milestones carried out by parallel sessions | `.claude/milestone.md` | the `milestone` plugin reads it |

## Not done yet (plan 3 and open questions)

- Plan 3: a Logs page, advertisements and battery groups, `.jkcfg` / snapshot import and export, the
  display flags, writing to the older 24-cell BMSes (JK02_24S: #12, #13; they and the JK04 balancers are
  read since 0.2.0), a macOS `.app` bundle, a user guide.
- Open: which way `balance_state` 1 / 2 goes (named as the JK app marks it, not seen on a device); a
  Bluetooth rename's `-NN` suffix and the module advertising the new name at once (W-5); whether
  `[LE] ConnectionSupervisionTimeout` reaches the own ATT socket; a run on Windows by the user.

## Conventions

The user writes in Russian: reply in Russian. Code, comments and commit messages in English. Commits as
`thebitrock` (the repository's local git config), messages starting `jkpulse:`, `docs:` or `README:`.
Work so far ran as plans executed by subagents with a review per task; `.superpowers/` holds their
scratch and ledgers and is git-ignored. New knowledge about one area goes into its rule file; a new
source file is added to the `paths:` of its rule file.
