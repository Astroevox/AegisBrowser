<div align="center">

# AegisBrowser

A lean, private browser written in Rust for Windows, Linux and macOS.

![Version](https://img.shields.io/github/v/release/astroplanet04/AegisBrowser)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-0078D6)
![Rust](https://img.shields.io/badge/built%20with-Rust-DEA584)
![License](https://img.shields.io/badge/license-Proprietary-lightgrey)

[Download](https://github.com/astroplanet04/AegisBrowser/releases/latest) · [Architecture](ARCHITECTURE.md) · [License](LICENSE)

</div>

---

## Why Aegis

Aegis is a native shell written in Rust around the web engine of your system: Microsoft Edge WebView2 (Chromium) on Windows, WebKit on Linux and macOS. It does not ship an engine of its own. What Aegis adds is the browser around it: vertical tabs, split view, a side panel, content blocking, on-device translation, a reading mode for dyslexia, and an interface that stays out of the way.

The user interface is currently in Italian.

## Built to use little memory

This section applies to the Windows version. Memory use on Linux and macOS has not been measured.

Measured with five real websites open, on one Windows 11 PC. The figures cover the whole app, including all WebView2 processes.

| Version | Private memory | Committed memory |
| --- | --- | --- |
| 0.16.0 | about 190–290 MB | about 705–735 MB |
| 0.17.0 | about 135–145 MB | about 460 MB |

The Aegis Rust process alone uses about 7 MB. Results vary with the sites you open, your extensions and your hardware.

- **Fewer processes.** Graphics and networking run inside the main WebView2 process, so Task Manager shows five Aegis entries instead of seven, plus one per open site.
- **GPU acceleration disabled and one renderer per site** (Light mode, on by default). It can be turned off in Settings, and a restart is needed. With it on, video and 3D/WebGL content use more CPU.
- **Background tabs are suspended after 10 seconds.**
- **Suspended tabs are unloaded after 5 minutes** and reloaded when reopened. Pinned tabs, tabs playing audio or video, tabs with unsent text, split view, and tabs open while downloads are running are left alone.
- **The side panel is freed when closed.**
- **Block lists are compiled once into a file that is memory-mapped** and shared between windows, so the rules do not count as private memory.

## Features

The full list is for Windows. See [Linux and macOS](#linux-and-macos) for what differs there.

**Tabs and layout**
- Vertical tabs, tab groups and split view
- Side panel with notes, Discord, WhatsApp, Telegram and YouTube Music
- Bookmarks bar with folders and hover preview

**Privacy**
- Ad and tracker blocking with a built-in list plus EasyList and EasyPrivacy (GPLv3 or CC BY-SA 3.0). The lists are downloaded on first run and updated weekly. On Windows, Brave's [adblock-rust](https://github.com/brave/adblock-rust) engine (MPL-2.0) applies path and resource-type rules, exceptions and cosmetic filters that hide leftover ad boxes. Scriptlets and procedural filters are not supported.
- Per-site switch, private windows, and site permission management
- Encrypted DNS (DNS-over-HTTPS) for web pages with Cloudflare, Quad9, Google or your own server
- Separate profiles, each with its own cookies, history, bookmarks and extensions
- Crash reports stay on your PC and are never sent

**Tools**
- An animated download button with live progress, recent files and a shortcut to the full download history
- On-device English to Italian page translation, using Mozilla's model and the Bergamot engine
- Dyslexia-friendly reading mode, and read aloud
- Chrome Web Store extensions (Manifest V3, experimental compatibility)
- Import bookmarks from Chrome, Edge, Brave, Vivaldi, Opera, Firefox or an HTML file
- Import tab sessions
- Built-in password manager: encrypted on this device, asks before saving, fills only when you choose, strong password generator, CSV import and export
- End-to-end encrypted sync of bookmarks and new-tab shortcuts through your own PHP server (see `server/sync/README.md`)

**Look**
- OLED black theme, accent colour, custom wallpaper, clock

## Install

Download the file for your system from the [latest release](https://github.com/astroplanet04/AegisBrowser/releases/latest).

**Windows x64:** run `AegisBrowser-Setup.exe`. You need the Microsoft Edge WebView2 Runtime. The installer is not signed, so Windows SmartScreen may ask you to confirm.

**Linux x86-64** (Ubuntu 22.04, Debian 12 or newer):

```bash
sudo apt install ./AegisBrowser-linux-amd64.deb
```

**macOS 12 or newer** (Intel and Apple Silicon): open `AegisBrowser-macos.dmg` and drag AegisBrowser to Applications. The app is not notarized by Apple, so macOS blocks the first launch. Right-click the app and choose Open. On macOS 15 and newer, try to open it, then go to System Settings, Privacy & Security, and choose Open Anyway.

**Updates** — Save your work, close any other Aegis windows on Windows and click **Scarica** (Download). Aegis downloads and verifies the update, installs it and restarts. If you choose **Più tardi** (Later), select **Aggiorna AegisBrowser** in the main menu to reopen the notice.

Automatic installation uses only the official GitHub release for your platform. Aegis checks its size and SHA-256 digest before running the installer. Custom update feeds provide a link for manual installation. Linux uses `pkexec` and `dpkg` and may request administrator approval. On macOS, the installed app must be in a writable folder.

## Linux and macOS

These versions are smaller than the Windows one. They are tested automatically on GitHub's virtual machines, not yet on real hardware.

They have tabs, vertical tabs, split view, side panel, bookmarks and import, history, downloads, private windows, reading mode, encrypted sync, themes and one-click updates. Ads and trackers are blocked by WebKit using the same lists, limited to domain rules and simple cosmetic filters.

Not available:

- Chrome Web Store extensions
- On-device translation
- Blocked-request counter
- Site permission management and tab session import
- Read aloud on Linux
- Encrypted DNS setting, separate profiles and crash reports

Other differences:

- Right after startup, blocking is not active until the lists are compiled. This can take a while on the first run.
- Saved secrets are encrypted with a key file in your user folder, which protects less than Windows DPAPI.
- Each launch starts a new window process.

## Keyboard shortcuts

On macOS use `Cmd` in place of `Ctrl`.

| Shortcut | Action |
| --- | --- |
| `Ctrl+T` | New tab |
| `Ctrl+W` | Close tab |
| `Ctrl+L` | Focus address bar |
| `Ctrl+D` | Bookmark page |
| `Ctrl+H` | History |
| `Ctrl+J` | Downloads |
| `Ctrl+N` | New window |
| `Ctrl+Shift+N` | New private window |
| `Ctrl+Shift+T` | Reopen closed tab |
| `Ctrl+Shift+A` | Search tabs |
| `Ctrl+Tab` | Next tab |

## Build from source

The source is visible for reference only; see the [License](#license).

You need Rust with the `x86_64-pc-windows-gnu` toolchain, `windres` and Inno Setup 6.

```powershell
.\installer\build-setup.ps1
```

Linux and macOS packages are built by `.github/workflows/unix.yml`, using the scripts in `crates/aegis-lite/packaging`.

The version is set in `crates/aegis-desktop/Cargo.toml` and `crates/aegis-lite/Cargo.toml`, which must match. To publish a release, create a tag `vX.Y.Z` and attach the three packages.

Checks:

```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
.\installer\check-shell.ps1 -Release
```

## Project layout

| Path | Contents |
| --- | --- |
| `crates/aegis-desktop` | The Windows browser and the shared interface |
| `crates/aegis-lite` | The Linux and macOS browser |
| `crates/aegis-extension-host` | WebView2 bindings |
| `installer` | Build and check scripts |
| `server/sync` | PHP sync server |
| `vendor/wry` | Wry with a local patch |

## License

Proprietary software. All rights reserved. You may download the official releases and use them for free. Copying, redistribution and reuse of the code or installer are not permitted without written permission. Third-party components keep their own licenses. See [LICENSE](LICENSE).
