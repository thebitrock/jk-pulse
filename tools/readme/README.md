# The README's pictures

`docs/img/readme/` is made by `render.sh` from the window's own demo shots:

```sh
tools/readme/render.sh              # takes the shots first: the window opens for about 2 minutes
tools/readme/render.sh SHOTS        # or from the folder of an earlier JKPULSE_SHOTS run
```

It needs a desktop session (the shot walk opens the window), `google-chrome`, `ffmpeg` and
ImageMagick (`magick`). The shots come from `JKPULSE_SHOTS=<dir> ./target/debug/jkpulse` (debug
builds only, `shot_list()` in `src/gui/mod.rs`): every page drawn from the test vectors, with the
dummy name "JK-TEST", the serial "TESTSERIAL0" and the passcodes masked. No picture may come from a
real battery: no serial, MAC, passcode or Bluetooth name of a real device.

Only the `show-…` shots are used: the demo device charging (12.5 A, absorption, cell 8 balanced)
with no fault: no alarm, both switches on, every sensor present, no wire alarm
(`showcase_telemetry`). The other shots (`busy-…` and the rest) are the window's checks, faults
included: keep them out of the README.

| File | From | Size |
|---|---|---|
| `hero-{en,uk}.png` | `hero.html`: `show-overview-light` (its top: the cards) in front of `show-cells-dark`, headless Chrome | 1600 × 870 |
| `pages-{en,uk}.gif` | `show-` Overview, Cells, Status, Settings (`edit-`), Device, Service (`svc-right-`), Charts, Devices (`two-`), light, 2.5 s each, one palette (`palettegen=stats_mode=full`, `paletteuse=dither=none`) | 1280 × 800 |
| `{en,uk}/light.png` | `show-edit-settings-light` (a Careful edit with its warning) | 1280 × 800 |
| `{en,uk}/dark.png` | `show-device-dark` (a page that fills the window, as the light one does) | 1280 × 800 |

- The shots' own size follows the screen (the window asks for 1280 × 860 pt; a smaller screen
  clamps it, here to 16:10, 2592 × 1620 px, and the scale multiplies it): `render.sh` resizes each to a fixed
  width (Lanczos) and keeps its top, so a taller window only loses the empty bottom of its page.
- The hero is rendered as FlatJack's front page is: Chrome at
  1600 × 870, `--allow-file-access-from-files`, `--default-background-color=00000000` for the
  rounded corners (the gradient is on a div), `--force-device-scale-factor=1`. Its colours are the
  window's dark palette (`src/gui/theme.rs`); its font is Adwaita Sans where installed.
- No PNG optimiser is used (none installed here): ImageMagick at compression level 9, metadata
  stripped.
- Look at every picture before committing it.
