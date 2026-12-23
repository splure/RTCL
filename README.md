# RTCL

A crosshair overlay for Windows, written in Rust. It draws a click-through window at the centre of your screen and lives in the tray.

## Features

- Designer tabs for lines, center dot, outline and drawing
- Line styles: rectangle, triangle, chevron in and out, arc, T shape, text and PNG image, with 1 to 12 arms, gap, rotation, blur and opacity
- Dot styles: square, diamond, circle and ring, in their own color if you like
- Pixel painter with 16, 24, 32 and 48 grids and mirroring
- Saved profiles with share codes
- Global hotkeys you can change (defaults: `Ctrl+Alt+X` shows or hides, `Ctrl+Alt+C` switches profile)
- Monitor selection, light and dark themes, optional start with Windows

## Behavior and profiles

New behavior options start off. The Behavior page assigns a global shortcut and a comma-separated list of executable names to the selected profile. Other behavior controls apply to all profiles.

- Automatic switching temporarily uses the first matching profile. The top bar still selects your fallback profile. Enable **Show only in listed applications** to hide the overlay elsewhere.
- The right mouse button supports hold or toggle hiding with separate hide and restore delays. Focus changes reset the toggle. Turn global aiming hide off for an Aim-only layer.
- The left mouse button animates the line gap. Choose expansion and recovery times in Behavior and a percentage per layer in Designer. This responds to mouse input and does not measure weapon accuracy.
- Cursor hiding follows the Windows cursor. Games drawing a custom cursor may behave differently. Scaling uses the selected monitor height, rounded to whole pixels and limited to the designer ranges. The main calibration offset stays in physical pixels.
- Layer controls support hiding, locking design edits, renaming, duplicating and dragging extra layers. The base stays first. Merge visible flattens unlocked, unconditional, visible layers to a static PNG if the rendered canvas fits 8?400 px. Undo restores the layers.
- Search profiles, assign folder names, filter favorites or switch using the thumbnail menu. Enable Ctrl+Alt+1 through 9 or one-pixel arrow nudges in Settings.
- File packs include PNGs and support up to 1,000 profiles and 64 MB. Use the updated RTCL to open version 2 packs. Clipboard codes omit PNGs. Global shortcuts and application rules stay on this PC. Settings save failures appear in the window and are retried while running.

## Build

You need Windows and a recent [Rust toolchain](https://rustup.rs).

```powershell
cargo build --release
```

The app is at `target\release\rtcl.exe`. Closing its window keeps it running in the tray; quit from the tray menu or the Settings page.

Settings are saved in `%APPDATA%\RTCL`.

## Font

The interface uses bundled Rubik Regular and SemiBold ([license](assets/fonts/Rubik-OFL.txt)) with built-in fallbacks. Text crosshairs still use [Geist](https://github.com/vercel/geist-font), included under the SIL Open Font License ([assets/fonts/OFL.txt](assets/fonts/OFL.txt)).

## Games and anti-cheat

RTCL does not read or change any game's memory or files. It is an ordinary window drawn on top of the screen. Some games and anti-cheat systems still restrict overlays, so check the rules of the games you play. Use at your own risk.

Overlays need borderless or windowed mode. Exclusive fullscreen hides them.

## License

[MIT](LICENSE). The Geist fonts keep their own [license](assets/fonts/OFL.txt).
