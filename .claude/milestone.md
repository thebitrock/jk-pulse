# Milestones in JK Pulse

What the `milestone` plugin has to know about this repository. The roles, the waves, the labels and the journal are the same in every project and live in the plugin; its files point here by section name. A section that does not apply says «none»; it is not left out, because a role looks for it. The tool reads the lists «Merges easily» and «Owner's paths».

## Before a run

```bash
gh run list --branch main --limit 1 --json status,conclusion,displayTitle --jq '.[]|"build on main: \(.status) \(.conclusion) \(.displayTitle)"'
[ "$JKPULSE_NO_BLUETOOTH" = 1 ] || echo "Bluetooth is not switched off in this session: do not start"
~/.cargo/bin/cargo --version && ~/.cargo/bin/rustup target list --installed
```

- **Checks:** the newest `build` on `main` green (a merge of texts only starts none). The macOS job may wait long for a machine.
- **Computer:** a build of three workers at once is heavy on the processor, not on memory. The build folder is 12 GB, copied without taking the space twice («Set up»).
- **The sources of the design lie outside this repository** (`CLAUDE.md` «Goal»), and a worker has only the issue: what a task needs from them is written into the issue, without anything personal.

### Not proven yet

Take a line out when a run has shown it.

- Nothing at the moment.

## Set up

In a new worktree, after its branch is on today's `main`:

```bash
MAIN=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")
[ -e target ] || cp -a --reflink=always "$MAIN/target" .   # seconds, and no space: btrfs shares the blocks
export PATH="$HOME/.cargo/bin:$PATH"                       # Fedora's cargo has no Windows library
```

A folder of its own for each worktree, never a shared `CARGO_TARGET_DIR`: with a shared one a verifier would run the program another worker has just built.

## Check

- While you work: `cargo test NAME`.
- Once, when you are done, both (about 15 seconds after a small change):

  ```bash
  cargo test --locked
  cargo check --all-targets --target x86_64-pc-windows-msvc
  ```

- On the pull request: `build`, the tests in four jobs (two Linux, Windows, macOS); none when only texts and pictures changed (`.claude/rules/release.md`). GitHub does not refuse a red merge here. No `rustfmt` and no `clippy`: lines under 100 columns by hand.

## Files

- **Shared by everything, so `run:solo`:** `Cargo.lock`, a new major version of eframe, a rename across the tree.
- **Where merges break:** `src/gui/mod.rs` (the app, the shots and their tests in one file) and `src/help.rs`. Keep the tasks that write there few.
- `docs/fields.md` and `docs/fields.uk.md` are made from `src/help.rs`: after a merge make them again with `JKPULSE_WRITE_DOCS=1 cargo test docs_are_current`, do not merge them by hand.
- `README.md` says the same in English and in Ukrainian: a change goes into both.

### Merges easily

These never keep two tasks apart:

- `*.md`

## Texts

Every visible text is an `(en, uk)` pair, and the Ukrainian must read naturally (`.claude/rules/window.md`). A page is looked at in both languages, light and dark, at 1280 × 860 and at the smallest window, 900 × 600.

## Worst mistakes

A write or a command that reaches a battery without its guard, or with another value than the one shown: a wrong limit can ruin cells or start a fire. Then: a stale or wrong reading shown as live. Then: a serial, a MAC, a Bluetooth name, a passcode or a LAN address in this public repository, its issues and pictures included.

## Run it here

**Bluetooth is off in a session** (`JKPULSE_NO_BLUETOOTH`, set in `.claude/settings.json`): the program refuses to scan and to connect. The battery on the bench is a live installation. No role of a run lifts this, for whatever reason; what needs the battery is the owner's own task.

- **Logic, the protocol, values, guards:** tests on the vectors in `tests/vectors/`; no device is needed.
- **The command line:** `./target/debug/jkpulse keys`, `--help`, and what `set` and `cmd` refuse before they connect.
- **The window:** a debug build takes its own pictures from the demo device and closes. Off the desktop about a hundred take a minute, several sessions at once (three runs side by side gave the same pictures); on the desktop it is slow, and one run stopped after 11 pictures. Name the pages all the same:

  ```bash
  export JKPULSE_SHOTS=<dir> JKPULSE_SHOTS_ONLY=<part of a name>,<another>
  dbus-run-session -- mutter --headless --wayland --no-x11 --virtual-monitor 1600x1000 -- ./target/debug/jkpulse
  magick <dir>/<name>.ppm -resize 50% <dir>/<name>.png
  ```

- **Windows and macOS:** only the build is seen. Say «not run» for how it behaves there.

Pictures for a pull request go into a commit under `refs/pictures/<issue>`, dummies only: no branch, no build.

## Release

- «Production» is `main`: nothing is deployed, and no role makes a release. A tag `v*` publishes one, and it needs a yes of its own (`.claude/rules/release.md`).
- **Live** means: merged, and `build` green on that very commit of `main`, all four jobs; a merge of texts and pictures only starts no `build` and is live once merged.
- **Take it back:** `git revert -m 1 <merge>` on a fresh branch from `origin/main`, push to `main`, wait for a green `build`.
- **After it is live:** delete the git branches of the merged pull requests (only branches of this run) and their `refs/pictures/<issue>` once the owner has the report.

## Only with the owner

Bluetooth, in any form. A tag or a release, and the version in `Cargo.toml`. A guard made weaker, a new command or a new field that can be written. The checks. The licence. A new dependency; a newer version of one that is there needs no yes. An answer to somebody else's issue or pull request.

The owner's yes is their own words, quoted on the issue. It lifts the ban for that one item and for nothing else.

### Owner's paths

A task that touches these is named before the start:

- `.github/`
- `LICENSE`
- `src/guard.rs`

## Never

- Unset or change `JKPULSE_NO_BLUETOOTH`, or reach a battery by another program.
- Read `~/Projects/rea/captures/`: it holds real passcodes. `info --show-passcodes`.
- Send 0xFF, 0xA3, 0xC4 or 0xFE, or log the bytes of a type-3 (info) frame.
- Install `rustfmt`, `clippy` or a toolchain.
