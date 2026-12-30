---
paths:
  - ".github/**"
  - "tools/**"
  - "README.md"
  - "docs/img/**"
  - "Cargo.toml"
  - "Cargo.lock"
  - ".cargo/**"
  - "LICENSE"
  - "CHANGELOG.md"
  - ".gitignore"
  - "assets/**"
  - "build.rs"
---

# CI, releases, notices, the README

## CI (`.github/workflows/build.yml`)

- Only GitHub-hosted runners (the user's wish), never a self-hosted one: the repository is public.
- A pull request and a push to `main` run `cargo test --locked` and `tools/notices.py` on four runners. A
  change of texts and pictures only (`*.md`, `docs/img/`, `tools/readme/`) starts no run; `docs/fields*.md`
  do, a test compares them. A push to another branch runs nothing until it has a pull request.
- The release build runs only on a tag `v*` or by hand (`gh workflow run build.yml --ref <branch>`): do that
  before a tag, macOS x86_64 is compiled nowhere else. Runners: Ubuntu 22.04 x86_64 and arm64 (glibc
  2.35 floor; libdbus built from the vendored source, nothing from apt), Windows x86_64, and one macOS job
  for arm64 and x86_64 (a second macOS job was repeatedly dropped by the hosted pool). Each archive holds the
  binary, README, LICENSE, `docs/` (the pages and pictures the README links to) and
  `THIRD-PARTY-NOTICES.txt`; the Linux ones also `jkpulse.desktop` and `jkpulse.png`.
- `assets/icon.png` (256 px) and `icon.ico` are the battery sign of `tools/readme/hero.html`. `build.rs`
  puts the icon, name and version into the .exe (`winresource`, only when the build runs on Windows).
  The desktop entry's name is the window's app id (`jkpulse`): Wayland takes the icon from it.
- `.cargo/config.toml` links the C runtime into the Windows .exe (`+crt-static`): it must start without
  Microsoft's Visual C++ redistributable. A `RUSTFLAGS` variable would replace that line, so set none.
  To check: `objdump -p jkpulse.exe | grep 'DLL Name'` names no `VCRUNTIME140.dll`.
- A tag must be `v` and the version of `Cargo.toml`, and `CHANGELOG.md` must have a `## <version>` part
  with text: a step before the build fails otherwise. That part stands in front of the fixed release
  notes (`gh release create --verify-tag`). A change that users see goes under `## Unreleased`; the
  release renames that part.
  One line per entry (GitHub keeps the line breaks in release notes) and full URLs for links. The first
  five or six lines are the main things, in bold what they are; the rest stands under `###` headings by where
  it is seen, never `##` (the build cuts the part there), and leaves out what a user does not notice.
- A tag `v*` publishes a GitHub pre-release after every target succeeded, with SHA256SUMS. Releases come only
  from CI; a tag needs the user's yes. The release notes, the README and `docs/devices*.md` do not list what
  was not tested (the user's wish, 2026-12-24): they ask to open an issue, and never claim a test that was
  not made. What is verified stands in `fields.rs`'s pinning test and `docs/fields*.md`.
- After a push that starts a run, check it (`gh run list --repo thebitrock/jk-pulse`); the Ubuntu runners' fonts differ
  from this machine's, which once broke a layout test for three pushes before anyone looked.

## Licences (`tools/notices.py`)

Python 3 standard library only (`python3`, on the Windows runner `python`): the packages `cargo tree -e
normal,build` names for the target (`cargo metadata` alone adds optional ones no feature turns on), each
one's licence expression and licence / notice files from the cargo registry, the Rust standard library of
the `rustc` that runs, the fonts egui embeds (OFL, Ubuntu Font Licence, …) and, on Linux, the vendored
libdbus (AFL-2.1 / GPL-2.0+). It fails when the list differs from `cargo tree`'s or a package has no licence
text. The output is git-ignored. The project itself is MIT (`LICENSE`).

## Dependencies

Newest versions (the user's wish; `cargo update` within range, a new major with a look at its changelog).
eframe is built without default features (`egui` is named for its sign fonts alone; `default_fonts`, `glow`, `wayland`, `x11`, `accesskit`, as
jkflash); `dbus` is vendored on Linux; `windows-sys` only for the console call; `windows` /
`windows-future` for the GATT link (`win.rs`) at the versions btleplug pulls in (0.62 / 0.3), so the
binary has one copy: move them with btleplug, not alone (0.101 exists). btleplug still keys
characteristics by UUID (see `protocol.md`).

## README and its pictures

- `README.md`: English, then Ukrainian, with the same parts: the unofficial note, the hero, badges, six
  feature cards, the GIF, light / dark shots, install (Releases; `cargo build --release`), the CLI in brief,
  "Safe by design", Contributing, MIT, links to `docs/`. Every claim must be true of the code (commands and
  flags as `--help` prints them; the guards as `guard.rs` has them).
- `docs/img/readme/` comes from `tools/readme/render.sh` (see `tools/readme/README.md`): only the `show-…`
  shots (the demo device charging with no fault), the hero from `hero.html` with headless Chrome at
  1600 × 870, the GIF with an ffmpeg palette. Dummies only, metadata stripped; look at every picture; replace
  pictures in one commit so the public history stays lean.
- Nothing personal in the public repository: no real serial, MAC, Bluetooth name, passcode, LAN address,
  home path or e-mail, in text, pictures or commit messages.
