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

## Build

You need Windows and a recent [Rust toolchain](https://rustup.rs).

```powershell
cargo build --release
```

The app is at `target\release\rtcl.exe`. Closing its window keeps it running in the tray; quit from the tray menu or the Settings page.

Settings are saved in `%APPDATA%\RTCL`.

## Font

The interface uses [Geist](https://github.com/vercel/geist-font), included under the SIL Open Font License ([assets/fonts/OFL.txt](assets/fonts/OFL.txt)).

## Games and anti-cheat

RTCL does not read or change any game's memory or files. It is an ordinary window drawn on top of the screen. Some games and anti-cheat systems still restrict overlays, so check the rules of the games you play. Use at your own risk.

Overlays need borderless or windowed mode. Exclusive fullscreen hides them.

## License

[MIT](LICENSE). The Geist fonts keep their own [license](assets/fonts/OFL.txt).
