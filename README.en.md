<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="140" alt="Notivago owl" />

# Notivago

**Your laptop, awake for as long as you need it.**

Keeps the screen on, keeps running with the lid closed<br />and shows what matters on your machine. Light, and collects nothing.

[**Download**](https://github.com/Salientekill/notivago/releases) · [How it works](#how-it-works) · [Build](#build) · [Português](README.md)

<br />

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/panel-dark-en.png" />
  <img src="docs/images/panel-light-en.png" width="380" alt="Notivago panel with CPU and GPU gauges, both modes and the list of ports in use" />
</picture>

</div>

*Notivago* is Portuguese for "night owl".

## What it does

| | |
|---|---|
| 🖥️ **Screen always on** | For 1 hour, 2 hours or until you turn it off. |
| 💻 **Lid closed, work running** | Builds, downloads and servers keep going. Your original setting comes back when you turn the mode off. |
| 🌡️ **Real protection** | Too hot or low on battery, the mode turns itself off and the laptop sleeps. |
| 📊 **Your machine at a glance** | CPU, NVIDIA GPU, RAM, disk, battery and temperatures. |
| 🔌 **Ports in use** | Find out who is holding `:3000` and end it in two clicks. |

## Install

Get it from the [releases page](https://github.com/Salientekill/notivago/releases):

| System | File | Status |
|---|---|---|
| Windows 10 and 11 | `Notivago_…_x64-setup.exe` | Tested in real use on Windows 11 |
| Linux with systemd | `.AppImage` or `.deb` | 🧪 **Experimental** |

The Windows installer needs no administrator. It isn't signed yet, so SmartScreen may warn you: choose *More info*, then *Run anyway*.

On Linux it builds, passes the automated tests and opens on a virtual screen, but **nobody has tried it by closing a real Linux laptop's lid yet**. Check it before relying on it, and [tell us how it went](https://github.com/Salientekill/notivago/issues). Clicking the icon opens a menu; GNOME needs the AppIndicator extension; on Wayland the system decides where the panel goes.

## How it works

> [!WARNING]
> **Don't put the laptop in a bag with lid mode on.** The protection lowers the risk but doesn't remove it.

Lid mode turns itself off when the battery reaches 20% while unplugged, when the GPU stays at 85 °C or the CPU at 95 °C for 30 seconds, or when the time you chose is up. If the lid is closed at that point, Notivago does what the lid would normally do, such as sleeping. If that fails because of heat or low battery, it tries to hibernate and, as a last resort, shuts the laptop down.

On Windows the original lid setting is saved to disk before anything changes. If the app closes unexpectedly, the setting comes back the next time it opens. On Linux nothing is changed: the block disappears with the app.

**Known limits**

- On Windows the CPU temperature is approximate (hence the `~`) and only shows up once the sensor has moved.
- Only NVIDIA GPUs are shown.
- On Modern Standby (S0) laptops running on battery, Windows may sleep even with the mode on. Check yours with `powercfg /a`.

## Build

You need [Node.js](https://nodejs.org), [Rust](https://rustup.rs) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
npm install
npm run tauri dev      # run in development mode
npm run tauri build    # create the installer
```

Tests: `npm test` and, inside `src-tauri`, `cargo test`. They never change your computer's power settings.

## License

[MIT](LICENSE)
