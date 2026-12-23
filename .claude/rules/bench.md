---
paths:
  - "src/bt.rs"
---

# Work on the bench battery

Read this before any session that scans for or connects to a real BMS; no code file loads it by itself
except `bt.rs`.

## The installation

- The bench battery is a JK-PB2A16S20P (hardware 19A, firmware V19.30, 16 LiFePO4 cells, 100 Ah) in a live
  installation, charged by the user's FlatJack controller, which reads it over RS485 and may be switched
  off (its web page then does not answer; that is not a fault).
- Connecting needs the user's yes each time. The user must be near the battery with the PC (−65 dBm held a
  75 s run; −86 dBm dropped often) and the JK phone app must be closed: the module takes one connection.

## How a session goes

1. Build the release binary; never let a subagent scan or connect. The program refuses the radio while
   `JKPULSE_NO_BLUETOOTH` is set, and every session has it set: after the user's yes put
   `env -u JKPULSE_NO_BLUETOOTH` in front of that one command. Never in a session of a milestone run.
2. Scan into a private file in the scratchpad (`chmod 700` its folder) and print only what identifies
   nothing (RSSI, a count). Keep the name in a file and pass it as `"$(cat file)"`; filter every output that
   would show the name, the address or the serial (`sed` them to `<name>`, `<addr>`).
3. Read first: `info` into the private file (it holds the settings to restore), `get` for the few values you
   need. Never print the Info frame's bytes; never run `info --show-passcodes`.
4. A write or a command: announce it in chat (key, value, why), then send it. Normal, reversible writes may go
   on the user's standing word for the plan; Careful and Service writes and every command need a yes for that
   action. Never 0xFF / 0xA3 / 0xC4 / 0xFE.
5. After: `info` again and compare with the saved copy (counters such as `total_run_time` move by themselves);
   restore anything that changed, then report what was sent, what the BMS answered and what was restored.

## What the bench has shown (2026-12-20 / 21)

- Writes accepted and read back on V19.30: 0x06, 0x13, 0x23, 0x2B, 0x30, 0x37, 0xA2.
- "Not supported" on V19.30: 0x6D (heater test), 0x6E, 0x6F, 0x70 (cycle capacity, a V19.36+ feature).
- The clock counts on the UTC+8 base (`CLOCK_EPOCH`, drift +2 s); the cell min / max indexes count from 0
  (384 of 451 frames fit, 2 the other way); 0 drops in 451 frames at −66 dBm.
- Still to see: `balance_state` 1 / 2 while the balancer runs; a Bluetooth rename (W-5).
