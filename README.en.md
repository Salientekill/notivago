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
| 📊 **Your machine at a glance** | CPU, NVIDIA GPU, RAM, disk, battery and temperatures, SSD included. |
| 🔌 **Ports in use** | Find out who is holding `:3000` and end it in two clicks. |
| 📱 **On your phone** | Heat, battery and power alerts, with buttons to act from wherever you are. |
| ⌨️ **Keyboard shortcut** | Pick the keys in Settings and open Notivago from anywhere. |

## Install

Get it from the [releases page](https://github.com/Salientekill/notivago/releases):

| System | File | Status |
|---|---|---|
| Windows 10 and 11 | `Notivago_…_x64-setup.exe` | Tested in real use on Windows 11 |
| Android 8 or newer | `Notivago_…_android.apk` | Tested in real use |
| iPhone on iOS 16.4 or newer | `Notivago_…_iphone_unsigned.ipa` | 🧪 **Experimental**, [you sign it](#on-iphone) |
| Linux with systemd | `.AppImage` or `.deb` | 🧪 **Experimental** |

The Windows installer needs no administrator. It isn't signed yet, so SmartScreen may warn you: choose *More info*, then *Run anyway*.

On Linux it builds, passes the automated tests and opens on a virtual screen, but **nobody has tried it by closing a real Linux laptop's lid yet**. Check it before relying on it, and [tell us how it went](https://github.com/Salientekill/notivago/issues). Clicking the icon opens a menu; GNOME needs the AppIndicator extension; on Wayland the system decides where the panel goes, and the keyboard shortcut is not offered.

## On your phone

1. On Android, install the APK. It isn't on the Play Store, so the system asks you to allow the install. On iPhone, see [how to sign it](#on-iphone).
2. On the laptop, open **Settings** and **Connect phone**, and choose which way the alerts travel.
3. On the phone, scan the code on the laptop's screen.

| Way | For whom |
|---|---|
| **My server** | You have an Ubuntu or Debian VPS (x86-64), an address pointing to it and port 443 free. Notivago checks, installs and configures everything. |
| **ntfy.sh** | You want to start now. It's a public, free service with a daily message limit. |

Messages are encrypted on the laptop and only open on your phone. The server can't read them, but it does see internet addresses and times. Ending programs and suspending always ask for confirmation.

With no phone connected, Notivago doesn't use the internet.

> [!TIP]
> Some phones, such as Xiaomi's, stop apps in the background. If alerts arrive late, allow Notivago with the buttons at the bottom of the app.

### On iPhone

The app isn't on the App Store. The `.ipa` comes **unsigned**, and each person signs it for their own device.

1. Get the `.ipa` from the [releases page](https://github.com/Salientekill/notivago/releases).
2. Sign and install it with the tool you prefer, such as AltStore, SideStore or Sideloadly.
3. If the iPhone asks, turn on **Developer Mode** and trust your certificate in *Settings › General › VPN & Device Management*.
4. Connect it to the laptop as on Android.

Before choosing the iPhone, know that:

- **Alerts only arrive while the app is open on screen.** When you open it, the history shows the last 12 hours.
- With a free Apple account the signature lasts 7 days. After that you have to sign it again.
- It was tried on a simulated iPhone, **not on a real device yet**. [Tell us how it went](https://github.com/Salientekill/notivago/issues).

> [!CAUTION]
> Whoever signs the app for you can change it. Prefer tools that use your own Apple account, and only get the `.ipa` from here.

## How it works

> [!WARNING]
> **Don't put the laptop in a bag with lid mode on.** The protection lowers the risk but doesn't remove it.

Lid mode turns itself off when the battery reaches 20% while unplugged, when the GPU stays at 85 °C or the CPU at 95 °C for 30 seconds, or when the time you chose is up. If the lid is closed at that point, Notivago does what the lid would normally do, such as sleeping. If that fails because of heat or low battery, it tries to hibernate and, as a last resort, shuts the laptop down.

On Windows the original lid setting is saved to disk before anything changes. If the app closes unexpectedly, the setting comes back the next time it opens. On Linux nothing is changed: the block disappears with the app.

**Known limits**

- On Windows the CPU temperature is approximate (hence the `~`) and only shows up once the sensor has moved.
- The battery temperature only shows up on computers that report it, and many do not.
- Only NVIDIA GPUs are shown.
- On Modern Standby (S0) laptops running on battery, Windows may sleep even with the mode on. Check yours with `powercfg /a`.

## Build

You need [Node.js](https://nodejs.org), [Rust](https://rustup.rs) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
npm install
npm run tauri dev      # run in development mode
npm run tauri build    # create the installer
```

The phone app lives in `phone` and the server program in `relay`.

Tests: `npm test` and, inside `src-tauri`, `cargo test`. They never change your computer's power settings.

## License

[MIT](LICENSE)
