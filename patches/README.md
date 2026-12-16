# Patched dependencies

`miniquad/` is miniquad 0.4.11 from crates.io (MIT / Apache-2.0, see its license files) with
one fix in `src/native/windows.rs`: on 32-bit Windows it called `SetWindowLong` and
`GetWindowLong`, which winapi only offers as `SetWindowLongA` / `GetWindowLongA`, so the
game could not be built for Windows x86. The window-style call also picks its function by
pointer width now instead of by `x86` / `x86_64`, so it is no longer skipped on ARM64.

A second fix is in `src/native/linux_x11.rs`, for the mouse lock on Linux. macroquad asks for
the cursor grab every frame, and miniquad released and grabbed the pointer again each time
without checking whether the grab worked. Under XWayland (Linux desktops running Wayland)
the pointer could slip out of the window, and after Alt+Tab the grab never came back. Now a
held grab is kept, a failed one is retried, and the grab is let go when the window loses
focus and taken again (only while it is focused) when it comes back.

The game now opens a native Wayland window where it can (`src/main.rs`, `conf()`), because
the X11 grab does not hold through XWayland bridges such as xwayland-satellite on niri;
Wayland's own pointer lock does. Two changes in `linux_wayland.rs` and `linux_x11.rs` make
the fallback to X11 safe: if EGL cannot start on Wayland, miniquad now falls back instead of
panicking, and both backends replace the display slot instead of panicking when Wayland
already filled it. `JURTGAME_X11=1` forces the X11 window.

A third change adds touchscreens, which only Android, Wayland and the browser had:
XInput 2.2 touch events in `linux_x11.rs` and `linux_x11/xi_input.rs`, and `WM_TOUCH` in
`windows.rs` (which also drops the mouse messages Windows makes up from a touch).

A fourth is in `java/MainActivity.java`, for typing on Android: the game's view now says it
is a text field and takes what the keyboard writes (`GameInput`), and the keyboard lies over
the game instead of shrinking it.

Cargo uses it through `[patch.crates-io]` in `Cargo.toml`. Remove both once a miniquad
release includes the fix.

`quad-snd/` is quad-snd 0.2.8 from crates.io (MIT / Apache-2.0), the sound library macroquad
uses, with two changes:

- `src/alsa_snd.rs` (Linux): the original linked libasound at build time and panicked when
  no sound device could be opened. Now libasound is loaded when the game starts (`dlopen`),
  so cross builds need no ALSA and the game still starts on a system without it; if there is
  no library or no device, sounds are mixed into nothing at the real-time rate and the game
  is silent. The `quad-alsa-sys` dependency is gone.
- `src/web_snd.rs` (browser): its imports are marked `#[link(wasm_import_module = "env")]`,
  which current Rust needs to link them. `js/audio.js` is copied into the web build by
  `packaging/build-web.sh`.

## Licenses

Both crates are by Fedor Logachev and licensed MIT or Apache-2.0, at your option. miniquad ships
its license files; quad-snd's published crate and repository only state the license in its
`Cargo.toml`, so `quad-snd/LICENSE-MIT` and `quad-snd/LICENSE-APACHE` hold the standard texts
(the same as miniquad's) to keep the license with the code. The rest of jurtgame is GPL-3.0
(see `LICENSE` at the top of the project); the MIT and Apache-2.0 licenses allow that.
