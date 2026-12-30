---
paths:
  - "src/help.rs"
  - "src/gui/help.rs"
  - "docs/*.md"
---

# Help texts and the docs reference

## `help.rs`

- `help(key) -> Option<Help { text: (en, uk), source, sure }>` for every field and every command; a test
  walks `FIELDS` and `COMMANDS` and fails on a missing or empty entry in either language.
- Each text, a few plain sentences: what the value is, what changing it does to the battery, the range and
  unit, the default if known, what to watch out for. Under it the facts line (`facts_line`, also the docs'):
  range and unit, the write guard, the register address and the write code, and how sure
  the meaning is.
- `Sure`: Verified / Expected / Guessed. From the user's SolarStack article's `evidence` (seen → Verified,
  firmware → Expected, label → Guessed) and the jkbms docs' marks (✔ / ○ / ?); bench results of the
  sessions count as Verified for what they showed. A text never states more than its source: a guessed
  meaning is said to be not confirmed.
- No visible text says "not verified", "not checked" or "not tried" (the user's wish, 2026-12-30): it names
  its source instead ("from the firmware"), and never claims a test that was not made.
- Sources, in order: the user's article on every JK setting (its source, read only:
  `~/Projects/SolarStack/src/content/blog/jk-bms-settings-data.ts`, `jk-bms-settings.tsx`, the per-field
  texts in `~/Projects/SolarStack/messages/{ua,en}/`, `jk-bms-charging-data.ts` / `.tsx`); then the jkbms
  docs, the JK app inventory, the design doc. The user's decisions (2026-12-21): no link to the article
  anywhere (the app, the docs, the README); its suggested values are not copied (they are for 16-cell
  LiFePO4 with a hybrid inverter).
- The CLI prints one key's help with `jkpulse keys KEY`, so a text fits both: "JK Pulse", never "this
  window", and what is done on a page names the command beside it, in quotes (the window shows a text as it
  is: no backticks). A page is named freely where it only shows something.

## The popup (`gui/help.rs`)

A small «i» after every field's and command's label; a click opens the help by the label, a click outside or
Esc closes it, another «i» takes over, and it closes when its page is left. Hover and the accessible name:
«Докладніше: <label>» / "More: <label>". It must not change a row's height or the tab measure. A passcode's
help never shows a value. Composite Overview / Cells rows show their main field's help only.

## `docs/`

- `docs/fields.md` and `docs/fields.uk.md` are generated (`reference_markdown`): every field by the window's
  page and group, then every command, with a table of contents. Do not edit them by hand: change
  `help.rs` / `fields.rs`, then `JKPULSE_WRITE_DOCS=1 cargo test docs_are_current`. That test fails in CI
  when they drift, and another checks every section is in the contents.
- `docs/troubleshooting.md` / `.uk.md` are hand-written: one connection at a time, Linux (`bluetoothd`, the
  own ATT socket, the supervision timeout — inferred, not measured), Windows and macOS notes, issues at
  github.com/thebitrock/jk-pulse/issues, the protocol at github.com/thebitrock/jkbms. Keep them in step with
  `scan_message` and the README, and say what was measured and what was inferred.
- The CSV is described in `README.md` («The CSV file», both languages), from `src/csv.rs`: keep it in
  step, the units and the size (a 19.30 row, ~540 bytes every ~0.37 s) included.
- Ukrainian wording: «Приватність і безпека» (the macOS menu), «працює напряму через ATT / GATT», not
  «говорить».
- `docs/devices.md` / `.uk.md` are hand-written: the protocol rule, what each one reads and changes, and
  the models with the firmware syssi/esphome-jk-bms's README reports (commit `aeb83c2`). ✅ only for what
  was run on a device (19.30), ◇ for published frames; no list of what was not tested, an invitation to
  open an issue instead (`release.md`). Keep them in step with `src/proto/` and the README.
- The user chose `docs/` over the GitHub wiki (versioned, reviewed with the code).
