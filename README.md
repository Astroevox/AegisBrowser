<div align="center">

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/logo-black.svg">
  <img src="docs/logo-white.svg" alt="AegisBrowser logo" width="96">
</picture>

# AegisBrowser

**A lean, private browser written in Rust, for Windows, Linux and macOS.**

[![Release](https://img.shields.io/github/v/release/Astroevox/AegisBrowser?style=flat-square&color=7c8cff&label=release)](https://github.com/Astroevox/AegisBrowser/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/Astroevox/AegisBrowser/ci.yml?branch=main&style=flat-square&label=windows)](https://github.com/Astroevox/AegisBrowser/actions/workflows/ci.yml)
[![Linux and macOS](https://img.shields.io/github/actions/workflow/status/Astroevox/AegisBrowser/unix.yml?branch=main&style=flat-square&label=linux%20%26%20macos)](https://github.com/Astroevox/AegisBrowser/actions/workflows/unix.yml)
[![Downloads](https://img.shields.io/github/downloads/Astroevox/AegisBrowser/total?style=flat-square&color=2ea043)](https://github.com/Astroevox/AegisBrowser/releases)
![Rust](https://img.shields.io/badge/built%20with-Rust-dea584?style=flat-square)

[![Windows](https://img.shields.io/badge/Windows-.exe-0078D6?style=for-the-badge)](https://github.com/Astroevox/AegisBrowser/releases/latest/download/AegisBrowser-Setup.exe)
[![Debian / Ubuntu](https://img.shields.io/badge/Debian%20%2F%20Ubuntu-.deb-A81D33?style=for-the-badge&logo=debian&logoColor=white)](https://github.com/Astroevox/AegisBrowser/releases/latest/download/AegisBrowser-linux-amd64.deb)
[![Linux](https://img.shields.io/badge/Linux-AppImage-FCC624?style=for-the-badge&logo=linux&logoColor=black)](https://github.com/Astroevox/AegisBrowser/releases/latest/download/AegisBrowser-linux-x86_64.AppImage)
[![macOS](https://img.shields.io/badge/macOS-.dmg-A2AAAD?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/Astroevox/AegisBrowser/releases/latest/download/AegisBrowser-macos.dmg)

[Install](#-install) · [Features](#-features) · [Updates](#-updates) · [Linux and macOS](#-linux-and-macos) · [Architecture](ARCHITECTURE.md) · [License](#-license)

<br>

<img src="docs/home.png" alt="AegisBrowser new tab page in the dark theme" width="860">

</div>

---

## ✨ Why Aegis

Aegis is a native shell written in Rust around the web engine already on your system: **Microsoft Edge WebView2** (Chromium) on Windows, **WebKit** on Linux and macOS. It does not ship an engine of its own, so the download is small and the engine gets security fixes from your OS.

What Aegis adds is the browser around it: vertical tabs, split view, a side panel, real ad blocking, a built-in password manager, on-device translation, a reading mode for dyslexia, and a dark interface that stays out of the way.

> [!NOTE]
> The interface is currently in Italian.

<table>
<tr>
<td width="33%" valign="top">

### 🛡️ Private by default
Ads, trackers and cookie banners blocked with Brave's adblock-rust engine, fingerprinting protection, encrypted DNS, private windows, per-site permissions. Crash reports never leave your PC.

</td>
<td width="33%" valign="top">

### ⚡ Light on memory
About **93 MB** and **5 processes** at startup on Windows. Idle tabs are paused after 10 seconds and unloaded after 5 minutes.

</td>
<td width="33%" valign="top">

### 🔐 Signed updates
One click to update. Every package is checked against an **Ed25519 signature** built into the browser before it is installed.

</td>
</tr>
</table>

## 📦 Install

Pick the file for your system from the [latest release](https://github.com/Astroevox/AegisBrowser/releases/latest), or use the buttons above.

| System | File | Requirements |
| --- | --- | --- |
| **Windows 10 / 11** x64 | `AegisBrowser-Setup.exe` | Microsoft Edge WebView2 Runtime (already on Windows 11) |
| **Debian / Ubuntu** x86-64 | `AegisBrowser-linux-amd64.deb` | Ubuntu 22.04, Debian 12 or newer |
| **Any Linux** x86-64 | `AegisBrowser-linux-x86_64.AppImage` | WebKitGTK 4.1 and glibc 2.35 or newer |
| **macOS 12+** Intel and Apple Silicon | `AegisBrowser-macos.dmg` | — |

<details>
<summary><b>Windows</b></summary>

<br>

Run `AegisBrowser-Setup.exe`. The installer is not Authenticode-signed yet, so SmartScreen may ask you to confirm: choose **More info → Run anyway**.

</details>

<details>
<summary><b>Debian and Ubuntu (.deb)</b></summary>

<br>

```bash
sudo apt install ./AegisBrowser-linux-amd64.deb
```

The package pulls in WebKitGTK and adds AegisBrowser to your applications menu.

</details>

<details>
<summary><b>Any Linux distribution (AppImage)</b></summary>

<br>

```bash
chmod +x AegisBrowser-linux-x86_64.AppImage
./AegisBrowser-linux-x86_64.AppImage
```

The AppImage uses the WebKitGTK already installed on your system. If it is missing:

| Distribution | Command |
| --- | --- |
| Debian, Ubuntu, Mint | `sudo apt install libwebkit2gtk-4.1-0` |
| Fedora | `sudo dnf install webkit2gtk4.1` |
| Arch, Manjaro | `sudo pacman -S webkit2gtk-4.1` |
| openSUSE | `sudo zypper install libwebkit2gtk-4_1-0` |

If your system has no FUSE support, start it with `--appimage-extract-and-run`. Keep the file in a folder you can write to, such as `~/Applications`, so that updates can replace it.

</details>

<details>
<summary><b>macOS</b></summary>

<br>

Open `AegisBrowser-macos.dmg` and drag AegisBrowser to Applications. The app is not notarized by Apple, so macOS blocks the first launch: right-click the app and choose **Open**. On macOS 15 and newer, try to open it once, then go to **System Settings → Privacy & Security** and choose **Open Anyway**.

</details>

## 🧩 Features

The full list is for Windows. The [feature table](#-linux-and-macos) shows what each system has.

<table>
<tr>
<td width="50%" valign="top">

**Tabs and layout**
- Vertical tabs, tab groups and split view
- Side panel with notes, Discord, WhatsApp, Telegram and YouTube Music: drag its edge to resize it (280–1000 px), add or remove sites and set each site's zoom in Settings
- Address bar suggestions from bookmarks, history and open tabs, with site icons
- Drop a link on the tab bar to open it in a new tab, or on the screen edge to open it in a new window
- Tab preview on hover
- Bookmarks bar, shown by default under the address bar: each site with its icon and a short name, folders and hover preview
- Collapsed vertical tabs show only the site icons; right-click a tab for pin, close, duplicate, group, split view and more
- Workspaces (for example Work, Study, Servers): each keeps its own tabs, switch with one click next to the tab list
- Command palette (`Ctrl+K`): one search box for tabs, commands, workspaces, side panel sites, page tools, settings, bookmarks and history
- Server shortcuts: add the open page to the side panel in one click (Proxmox, a mail panel…), and the password manager fills its login there too
- Restore the open tabs at startup (optional), and a list of recently closed tabs with **Reopen all**
- When you close a tab, Aegis opens the one on its right or, if you choose, the last one you used

**Privacy**
- Ad and tracker blocking: EasyList and EasyPrivacy through Brave's [adblock-rust](https://github.com/brave/adblock-rust), with path rules, exceptions and cosmetic filters
- Cookie banners hidden with the Fanboy Cookie Monster list (switch in Settings → Privacy)
- Fingerprinting protection: generic CPU, memory, WebGL and font answers, plus a tiny per-site noise on canvas, audio and text measurement that changes at every launch; a site can be excluded from the shield menu
- Clear a site's cookies and storage when its last tab closes (off by default), with per-site exceptions
- Per-site switch, private windows and site permissions
- Privacy panel with the number of blocked requests and trackers
- Per-site settings from the shield menu: JavaScript off, images off, muted by default and remembered zoom, listed in Settings with a reset button
- Encrypted DNS with Cloudflare, Quad9, Google or your own server
- Separate profiles, each with its own cookies, history, bookmarks and extensions
- Crash reports stay on your PC

</td>
<td width="50%" valign="top">

**Tools**
- Built-in password manager: encrypted on this device, asks before saving, fills only when you choose, password generator, CSV import and export
- Animated download button with live progress and recent files
- Full-page screenshot (`Ctrl+Shift+S`, menu or command palette): saved as PNG in Downloads and listed with your downloads (very long pages are cut at 16,384 pixels, 14,400 on macOS)
- Multi-connection downloads on Windows: large files are split into parallel parts when the server supports it (8 connections by default, 1–32 in Settings), otherwise a normal single download
- On-device English to Italian translation (Mozilla Bergamot): the page text never leaves your PC
- Online translation with Google Translate into 13 languages, for public pages only and only when you choose it (Google receives the page address)
- 16 page styles (night mode, warm light, large text, reading column…) and on-demand tools: clean link, QR code, page outline, reading time, video speed, mute; pin the ones you use to the toolbar
- Print, and zoom from the main menu, with a default zoom for every site (75–200%) in Settings
- Dyslexia-friendly reading mode and read aloud
- Chrome Web Store extensions (Manifest V3, experimental)
- Import bookmarks from Chrome, Edge, Brave, Vivaldi, Opera, Firefox or an HTML file, and import tab sessions
- End-to-end encrypted sync through your own PHP server ([setup](server/sync/README.md))

**New tab and look**
- New tab page with a search box and a quick switch between DuckDuckGo, Google and Bing, quick links you can drag to reorder, and a clock with the date (can be hidden)
- Eight wallpapers drawn on your PC, nothing downloaded: plain colour, alpine lake, sunset, northern lights, misty valley, desert, open sea and city at night, each with a light and a dark version; or your own image
- Light, dark and OLED black themes, accent colour, address bar tinted with the site's colour, optional Home button
- In Settings only the switch, menu or button of a row reacts to the click, not the whole row
- The installed version is shown in Settings

**Memory**
- Idle tabs are paused after 10 seconds, 1, 5 or 15 minutes (your choice) and unloaded after 5 minutes; free one at once from its right-click menu

</td>
</tr>
</table>

<div align="center">
<img src="docs/menu.png" alt="Main menu" width="420">&nbsp;&nbsp;<img src="docs/settings.png" alt="Settings" width="420">
</div>

## 🪶 Memory and processes

Measured on Windows 11 with a fresh profile and the new tab page open. The figures cover the whole app, including every WebView2 process.

| Version | Processes | Private memory |
| --- | --- | --- |
| 0.20.0 | 7 | about 115 MB |
| 0.20.1 and later | **5** | **about 93 MB** |

Each website you open adds one process, like in Chrome or Edge, and each extension with a background worker (such as Bitwarden) adds one more.

<details>
<summary>How Aegis keeps memory low</summary>

<br>

- **Fewer processes.** Graphics and networking run inside the main WebView2 process.
- **Light mode** (on by default): GPU acceleration off and one renderer per site. It can be turned off in Settings; a restart is needed. With it on, video and WebGL use more CPU.
- **Idle tabs** are paused after 10 seconds (up to 15 minutes, in Settings) and unloaded after 5 minutes, then reloaded when you open them. Pinned tabs, tabs playing audio or video, tabs with unsent text, split view and tabs with running downloads are left alone.
- **The side panel** is freed when closed.
- **Block lists** are compiled once into a memory-mapped file shared between windows.

With five real websites open, 0.17.0 used about 135–145 MB of private memory, down from 190–290 MB in 0.16.0.

</details>

## 🔄 Updates

When a new version is out, Aegis shows a banner. Save your work and click **Scarica** (Download): Aegis downloads the package, verifies it, installs it and restarts. If you choose **Più tardi** (Later), select **Aggiorna AegisBrowser** in the main menu to bring the notice back.

- Only the official GitHub release for your platform is installed automatically.
- Every package is checked against its size, its SHA-256 digest and an **Ed25519 signature** made with a key that is not stored on GitHub. A release without a valid signature is refused.
- **Windows:** close other Aegis windows first.
- **Debian / Ubuntu:** installs through `pkexec` and `dpkg`, and may ask for your password.
- **AppImage:** replaces the file in place, without administrator rights. The folder must be writable.
- **macOS:** the app must be in a writable folder, such as Applications.

## 🐧 Linux and macOS

These versions use WebKit instead of WebView2. Every ✅ below was checked in the code, and most are also tested automatically on GitHub's virtual machines at every change: blocking, cookie banners, fingerprinting protection, clearing site data on close, full-page screenshots, translation, tools, styles, tab previews, downloads (progress, cancel, completion), read aloud on macOS, light mode, bookmarks, menus, window resizing and updates. Passwords, sync and bookmark import are covered by unit tests on both systems. Nothing has been tested on real hardware yet.

| Feature | Windows | Linux | macOS |
| --- | :---: | :---: | :---: |
| Tabs, vertical tabs, groups, split view | ✅ | ✅ | ✅ |
| Side panel, resizable, with custom sites | ✅ | ✅ | ✅ |
| Address bar suggestions, link drop on the tab bar | ✅ | ✅ | ✅ |
| Link drop on the screen edge opens a new window | ✅ | ✅ ⁸ | ✅ |
| Tab preview on hover | ✅ | ✅ | ✅ |
| Bookmarks, history, bookmark import | ✅ | ✅ | ✅ |
| Password manager, also in the side panel | ✅ | ✅ | ✅ |
| Workspaces and command palette (`Ctrl+K`) | ✅ | ✅ | ✅ |
| Restore tabs at startup, recently closed tabs | ✅ | ✅ | ✅ |
| New tab: eight wallpapers or your image, quick links, clock | ✅ | ✅ | ✅ |
| Default page zoom, idle-tab delay, which tab opens after closing one | ✅ | ✅ | ✅ |
| Online translation with Google Translate | ✅ | ✅ | ✅ |
| Full-page screenshot | ✅ | ✅ | ✅ |
| Per-site JavaScript, images, sound and zoom | ✅ | ✅ | ✅ |
| Ad and tracker blocking, per-site switch | ✅ | ✅ ¹ | ✅ ¹ |
| Cookie banners hidden | ✅ | ✅ ¹ | ✅ ¹ |
| Fingerprinting protection, per-site exclusion | ✅ | ✅ | ✅ |
| Clear site data when its last tab closes | ✅ | ✅ | ✅ |
| Private windows | ✅ | ✅ | ✅ |
| Protected content (Spotify, Netflix, Prime Video…) | ✅ | — ⁹ | ✅ ¹⁰ |
| On-device translation | ✅ | ✅ | ✅ |
| Page styles and on-demand tools | ✅ | ✅ | ✅ |
| Reading mode | ✅ | ✅ | ✅ |
| Read aloud | ✅ | — ² | ✅ |
| Downloads with live progress | ✅ | ✅ | ✅ ³ |
| Cancel a running download | ✅ | ✅ | — ³ |
| Multi-connection downloads | ✅ | — | — |
| Light mode (GPU off) | ✅ | ✅ (off by default) | — ⁴ |
| Encrypted sync, themes, one-click signed updates | ✅ | ✅ | ✅ |
| Chrome Web Store extensions | ✅ | — ⁵ | — ⁵ |
| Blocked-request counter | ✅ | — ⁶ | — ⁶ |
| Encrypted DNS (DoH) | ✅ | — ⁷ | — ⁷ |
| Site permissions page, tab session import, profiles, crash reports | ✅ | — | — |

Speed on Linux and macOS: after the first page, Aegis keeps one page view started in the background, so a new tab or a search from the new tab page does not wait for WebKit to start a process (about half a second on Linux). It is skipped in light mode and, on Linux, when less than 1.5 GB of memory is free. While you type in the address bar, the name of the first suggestion is resolved in advance, but only for sites you have already visited or saved and for the search engine: a name you are still typing is never sent to DNS. On Windows WebView2 does not need the spare view, and the name is resolved in advance only with encrypted DNS off, because with DoH Chromium does not use the system cache.

1. WebKit content filters with the same lists, limited to domain rules and simple cosmetic filters. They are compiled on the first run and reused afterwards. Generic hiding rules tied to a class or id (most of EasyList and of the cookie list) are sent to a page only for the names it contains, as on Windows, instead of a stylesheet of almost 30,000 selectors in every page.
2. WebKitGTK has no speech engine.
3. macOS saves the file itself: progress is read from the file size and the download cannot be stopped from Aegis.
4. macOS manages the GPU on its own.
5. WebKit cannot load Chrome extensions.
6. WebKit content filters do not report what they block.
7. WebKit has no API to change the DNS resolver; use the one of your system.
8. X11 only. Wayland does not tell apps where the pointer is, so on Wayland sessions the drop does nothing; dropping on the tab bar still works.
9. WebKitGTK has no Widevine, the DRM these services require. Aegis recognises the site and offers to open it in a browser installed on your PC that plays it (Brave, Chrome, Edge, Chromium, Vivaldi or Firefox, Flatpak included).
10. WebKit uses Apple's FairPlay, like Safari. Tested only up to the DRM check: playback needs an account.

### What each system is missing

Compared with the other two, from the table above:

- **Windows**: nothing; it has every feature.
- **Linux**: read aloud, multi-connection downloads, protected content (DRM) inside Aegis, Chrome Web Store extensions, the blocked-request counter, encrypted DNS, the site permissions page, tab session import, profiles and crash reports.
- **macOS**: cancelling a running download, multi-connection downloads, light mode, Chrome Web Store extensions, the blocked-request counter, encrypted DNS, the site permissions page, tab session import, profiles and crash reports.

On macOS the only features that exist on Windows and Linux but not on Mac are cancelling a running download and light mode; everything else macOS lacks is also missing on Linux.

Other differences: saved secrets use a key file in your user folder, weaker than Windows DPAPI, and each launch starts a new window process.

## ⌨️ Keyboard shortcuts

On macOS use `Cmd` instead of `Ctrl`.

| Shortcut | Action | Shortcut | Action |
| --- | --- | --- | --- |
| `Ctrl+T` | New tab | `Ctrl+N` | New window |
| `Ctrl+W` | Close tab | `Ctrl+Shift+N` | New private window |
| `Ctrl+L` | Address bar | `Ctrl+Shift+T` | Reopen closed tab |
| `Ctrl+D` | Bookmark page | `Ctrl+Shift+A` | Search tabs |
| `Ctrl+H` | History | `Ctrl+Tab` | Next tab |
| `Ctrl+J` | Downloads | `Ctrl+K` | Command palette |
| `Ctrl+B` | Bookmarks | `Ctrl+Shift+S` | Full-page screenshot |

## 🛠️ Build from source

The source is visible for reference only; see the [license](#-license).

**Windows** needs Rust with the `x86_64-pc-windows-gnu` toolchain, `windres` and Inno Setup 6:

```powershell
.\installer\build-setup.ps1
```

**Linux and macOS** packages (`.deb`, AppImage and `.dmg`) are built by [`unix.yml`](.github/workflows/unix.yml) with the scripts in [`crates/aegis-lite/packaging`](crates/aegis-lite/packaging).

<details>
<summary>Releasing and checks</summary>

<br>

The version lives in `crates/aegis-desktop/Cargo.toml` and `crates/aegis-lite/Cargo.toml`, which must match. To publish, sign the four packages with `installer\sign-release.ps1`, create a tag `vX.Y.Z` and attach the packages with their `.sig` files.

```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
node installer/full.cjs
.\installer\check-shell.ps1 -Release
```

</details>

| Path | Contents |
| --- | --- |
| `crates/aegis-desktop` | The Windows browser and the shared interface |
| `crates/aegis-lite` | The Linux and macOS browser |
| `crates/aegis-extension-host` | WebView2 bindings |
| `installer` | Build, signing and test scripts |
| `server/sync` | PHP sync server |
| `vendor/wry` | Wry with a local patch |

## 📄 License

Proprietary software. All rights reserved. You may download the official releases and use them for free. Copying, redistribution and reuse of the code or installer are not permitted without written permission. Third-party components keep their own licenses. See [LICENSE](LICENSE).
