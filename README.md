# Zima Desktop

A floating dock and launcher for your desktop: pinned and open apps, search, music, calendar, system stats, volume
and clock in one liquid-glass bar, and cards for your desktop. Part of Zima, with the Zima launcher on Android.

| Windows 10/11 (8.1 experimental) | macOS 10.15 Catalina and later | Linux |
|---|---|---|
| Full dock | Early preview | Early preview |

**⬇ [Download Zima](https://github.com/zimaofficial-web/zima-downloads)** for Windows, Linux and Android · [how to install](#download)

**✉ [Join the Zima waiting list](https://forms.gle/w9U9NefZxMAjWBdCA)**: be among the first to try Zima 1.0, or sign up to test it
before release.

On macOS and Linux the dock opens, draws and searches your apps, and some features are still Windows-only
(see [What works where](#what-works-where)).

**New in 1.1.15: cards on your desktop (Windows).** A large clock, a month, your photos, batteries (this PC and a linked
phone), processor and memory, weather, and a player with lyrics. They lie on the desktop, behind your windows. Icons
in their way move to the left edge by themselves and go back afterwards; *Clean desktop* hides them all. Settings ›
Appearance › **Desktop widgets**, then **+** at the bottom of the desktop.

**New: Zima Files.** A file manager for Windows and Linux, as an app of its own: tabs, split view, search in plain
words, what takes the space, duplicates, archives and undo ([what it does, and what it doesn't yet](docs/files/README.md)).

**New: Zima Link.** Pair your computers in Settings › Devices, then drop files on a device or send it your
clipboard, end-to-end encrypted, on Windows, macOS and Linux. A paired device stays paired until you remove it:
nothing expires. Phones too: the [Zima launcher for Android](https://github.com/zimaofficial-web/zima-launcher) and
the Zima Link app for iPhone ([`ios/`](ios/README.md)) pair the same way, and a lost Android phone can be rung from
the computer (*Ring*, same Wi-Fi). *See screen* shows an
Android phone's screen in a window, once its owner agrees on the phone. Notifications come next
([roadmap](#roadmap)).

**New on the dock:** a **Phone** tile shows your paired phone's battery next to the PC's; click it to find the
phone, send it a screenshot, files or the clipboard, or drop files on it. A **Wi-Fi** tile shows the connection and
signal, and briefly lights up with a short alert when the connection changes. In the search bar, type
*find my phone*, *screenshot to phone*, *send to phone*, or *focus 25* (Do not disturb for 25 minutes, with a
countdown on the clock; *stop focus* ends it).

**New: your wallpaper's colours.** Settings › Appearance › **Your wallpaper**: the dock takes its colour and accent
from your desktop picture and follows it when you change it (the same picture never leaves your PC). Glass themes
get a *wallpaper* tint too. **App icons › Tinted** draws the dock and Start menu icons in the accent colour, and a
change of colours spreads out from where you clicked, the icons popping one after another.

**New: Zima wallpapers.** Settings › Appearance › **Zima wallpapers**: a collection of 30 finished 4K pictures in five
series (*Silk*, *Horizon*, *Glass*, *Orbit*, *Calm*), for your desktop and, on Windows, your lock screen. Each is
downloaded once from this repository, when you choose it, and kept on your PC. *Your own* puts your previous picture
back.

**New: music rhythm (Windows).** While a song plays, the dock moves with it, in the cover's colours (or your accent):
**Pulse** (the glow breathes on the beat, the default), **Bounce** (the bar swells slightly) or **Light bar** (a thin
line that follows the loudness). Settings › Appearance › Surface › *Music rhythm*. Zima only reads how loud your
speakers are, about 30 times a second; nothing is recorded or stored. Slower in eco mode, off with reduced motion.

## Screenshots

![Zima moving the dock to the left, top, right and bottom of the screen, then searching for an app and opening the to-do list](docs/screenshots/demo.webp)

<sub>The dock on every edge, search and a widget, in under half a minute ([MP4 version](docs/screenshots/demo.mp4)).</sub>

![The Zima dock at the bottom of the screen: pinned apps, search, music, calendar, to-dos, pomodoro, world clocks and the clock](docs/screenshots/dock.webp)

| | |
|---|---|
| ![Search: typing "libre" lists the matching apps](docs/screenshots/search.webp) | ![The to-do list opened from its tile](docs/screenshots/todos.webp) |
| **Search** your apps, or type a web address | **Widgets** open in place: to-dos, calendar, music and more |
| ![The dock as a column on the left, in the Obsidian Black colour](docs/screenshots/side-dark.webp) | ![Settings › Devices: this computer's name and address, pairing code, nearby and paired devices](docs/screenshots/devices.webp) |
| **Any edge**, nine colours (here Obsidian Black on the left) | **Zima Link**: pair devices, send files and the clipboard |
| ![Settings › Dock & taskbar: position, bar style, visibility](docs/screenshots/settings-dock.webp) | |
| **Settings**: position, floating or full width, auto-hide, 14 languages | |

<sub>Screenshots taken on Linux; the dock looks the same on Windows and macOS.</sub>

## Download

The public [zima-downloads](https://github.com/zimaofficial-web/zima-downloads) repository has the newest installer. This repository holds the code.

### Windows

1. Download the installer: [**zima-downloads**](https://github.com/zimaofficial-web/zima-downloads).
2. Run it. If SmartScreen warns you (the app is not signed), click **More info**, then **Run anyway**.
3. The bar appears at the bottom of the screen. Press **Ctrl + Alt + Shift + R** at any time to close Zima and get the Windows taskbar back.

### macOS

1. Download `Zima_<version>_universal.dmg` (Apple silicon and Intel).
2. Open it and drag **Zima** into **Applications**.
3. The first time, macOS says it cannot check the developer (the app is not notarized yet): open **System Settings ›
   Privacy & Security**, scroll down and click **Open Anyway**.

### Linux

- **Any distribution:** download `Zima_<version>_amd64.AppImage`, make it executable, run it:

  ```bash
  chmod +x Zima_*_amd64.AppImage
  ```

  ```bash
  ./Zima_*_amd64.AppImage
  ```

- **Debian, Ubuntu, Mint:** download `Zima_<version>_amd64.deb`, then:

  ```bash
  sudo apt install ./Zima_*_amd64.deb
  ```

- **Fedora, openSUSE:** download `Zima-<version>-1.x86_64.rpm`, then:

  ```bash
  sudo dnf install ./Zima-*.x86_64.rpm
  ```

Zima needs WebKitGTK 4.1 (installed with GNOME and KDE; the `.deb` and `.rpm` pull it in).

### Oldest supported systems

Zima keeps old devices working: once a device is set up, it is not dropped by later versions.

| System | Oldest version |
|---|---|
| Windows | 10 (8.1 experimental: needs the WebView2 runtime 109 and update KB2999226) |
| macOS | 10.15 Catalina |
| Linux | Ubuntu 22.04, Debian 12, Fedora 36 or newer (WebKitGTK 4.1) |
| Android (Zima launcher) | Android 5.0 |
| iOS (Zima Link, planned) | iOS 13 |

Devices you pair with Zima Link stay paired: their keys never expire (see [docs/ZIMA-LINK.md](docs/ZIMA-LINK.md)).

### Verify the download

Each release's notes give the SHA-256 hash of every file. To compare:

```powershell
Get-FileHash .\Zima_*_x64-setup.exe -Algorithm SHA256
```

```bash
shasum -a 256 Zima_*
```

## What works where

| | Windows | macOS | Linux |
|---|---|---|---|
| Dock, widgets, themes, settings, 14 languages | Yes | Yes | Yes |
| App search and launch | Yes | Yes (`/Applications`) | Yes (`.desktop` apps) |
| Clock, calendar, weather, prayer times, notes, to-dos | Yes | Yes | Yes |
| Launch at login | Yes | Yes | Yes |
| Live liquid glass (the desktop seen through the bar) | Yes | Frosted for now | Frosted for now |
| Pinned apps on the dock | Yes | Yes | Yes |
| Dock on any screen edge: bottom, top, left or right (Settings › Dock, or right-click the dock) | Yes | Yes | Yes |
| Open windows: see, switch, minimise and close them from the dock | Yes | Not yet | Yes on X11 (Linux Mint, XFCE, Ubuntu on Xorg); on Wayland only some apps for now |
| Pictures of the windows on hover | Yes | Not yet | Not yet (their titles) |
| Volume and mute | Yes | Yes | Yes (PipeWire or PulseAudio) |
| System meter: processor, memory, temperature, network, battery, storage | Yes | Not yet | Yes |
| Power menu: lock, sleep, restart, shut down, sign out | Yes | Not yet | Yes |
| Per-app volume, media controls, brightness, Wi-Fi, Bluetooth | Yes | Not yet | Not yet |
| Replace the system taskbar, Windows key menu | Yes | No | No |
| Auto-hide, hide behind fullscreen apps | Yes | Not yet | Not yet |
| Cards on the desktop | Yes | Not yet | Yes on X11 with desktop effects (XFCE, MATE, Cinnamon) |
| Click the wallpaper: windows and icons turn aside | Yes | Not yet | X11 with desktop effects: XFCE 4.18 or newer, MATE, Cinnamon |
| Musical desktop, sound bars | Yes | Yes (moves with any sound; no cover or lyrics yet; needs `parec`) | Not yet |
| Icons making room for the cards | Yes | Not yet | Not yet |
| Zima Files, the file manager (a separate app) | Yes | Not yet | Yes |
| Zima Link: pair devices, send files and the clipboard | Yes | Yes | Yes |
| Zima Link: ring a lost Android phone | Yes | Yes | Yes |
| Phone tile: phone battery, screenshot to phone | Yes | Yes | Yes (needs grim or gnome-screenshot) |
| Zima Link: see an Android phone's screen | Yes | Yes | Yes |
| Wi-Fi tile with connection alerts | Yes | Not yet | Not yet |
| Focus timer from the search bar (*focus 25*) | Yes | Yes | Yes |

## Good to know

- **Windows: Ctrl + Alt + Shift + R** closes Zima and restores the Windows taskbar at any time; your settings stay as they are (also: right-click the dock › "Restore and quit").
- **Hide the dock automatically** (Settings › Dock, Windows): the bar hides when the cursor moves away and comes back at the bottom edge of any screen.
- Updates: Zima looks at its download page for a new version (no other data is sent). On Windows it installs it when you agree; on Linux and macOS it opens the page.
- No telemetry. Your data stays on your computer: `%APPDATA%\zima` on Windows, `~/Library/Application Support/zima`
  on macOS, `~/.local/share/zima` on Linux.
- **Windows key** (Windows): opens the Zima menu, and a second press closes it. Shortcuts like Win+E, Win+D or Win+Shift+S still work. If the dock stops answering, Ctrl+Alt+Shift+R restores the Windows taskbar.
- **Start button**: right-click it to use your own image or GIF, as a square icon or a wide banner.
- The app's interface is in English, French and 12 other languages, Arabic and Persian right to left (Settings › General).
- Running from a terminal, `ZIMA_DEBUG=1` prints the interface's errors.
- Development builds: `ZIMA_OPEN=settings:dock` opens Settings at a tab on launch, and `node scripts/check-dock-edges.mjs
  src-tauri/target/debug/zima` puts the dock on each edge and checks where the system really placed it (CI runs it on
  macOS and Linux).
- **Zima Link** (Settings › Devices): on one computer, *Show a pairing code*; on the other, pick it under *Nearby*
  and type the code. Then drop files on a paired device (they arrive in `Downloads/Zima`) or press *Send
  clipboard*. Lost your phone? Press *Ring* next to it: it rings loudly for a minute, even on silent. If the devices cannot see each other (some Wi-Fi networks block it), pair by typing the address
  shown under *This device*. Zima Link listens on a random TCP port and announces itself with mDNS
  (`_zima-link._tcp`); allow Zima through the firewall when the system asks.

## Build from source

You need Node 20+ and Rust stable, plus:

- **Windows 10/11 x64:** the MSVC build tools and WebView2.
- **macOS 10.15+:** the Xcode command line tools (`xcode-select --install`).
- **Linux (Debian / Ubuntu):**

  ```bash
  sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf build-essential
  ```

Then:

```bash
npm ci
npm run build                       # TypeScript check + bundle
cd src-tauri && cargo test --lib    # backend tests
cd .. && npm run tauri build        # installers in src-tauri/target/release/bundle/
npm run tauri dev                   # run in development
```

How the code is laid out:

- `src/`: the interface (React 19, TypeScript, Tailwind CSS v4, WebGL2), the same on every system.
- `src-tauri/src/`: the Rust backend (Tauri v2). `win32/` and `graphics/` are the Windows integration;
  `unix/` is the macOS and Linux counterpart with the same functions, mounted in their place on those systems.
  Features not done there yet are stand-ins that return nothing.
- `.github/workflows/`: `ci.yml` builds and tests every push on all three systems; `release.yml` builds the
  installers for a version tag ([docs/RELEASING.md](docs/RELEASING.md)).

Standard release profile (`opt-level = "z"`, thin LTO, stripped symbols), no packer and no unusual linker options. The Windows executable embeds a manifest: `asInvoker` (never admin rights) and the supported Windows versions.

## Antivirus transparency (Windows)

An unsigned NSIS installer is sometimes flagged by one or two antivirus heuristics (false positive). These are the sensitive system APIs Zima uses, and why:

| API | Why | When |
|---|---|---|
| DXGI desktop duplication + `WDA_EXCLUDEFROMCAPTURE` | The liquid glass shows what is behind the dock. Frames stay in memory, never saved or sent. | Liquid glass theme or Settings open, Windows 10 2004+ |
| `SetWinEventHook` (out of process) | Know which window comes to the foreground, to hide the dock in front of a fullscreen game. | Always |
| `SetWindowsHookEx(WH_MOUSE_LL)`, read-only | Spot a click on a window's Minimize button for the window animation. | Only when window animations are on |
| `SendInput` | Ctrl+V to paste a clipboard item back, media keys, Windows key. | On a user click |
| `AddClipboardFormatListener` | Clipboard history. Copies from password managers are ignored. | Only with the Clipboard widget |
| Registry `NotifyIconSettings` / `TrayNotify\IconStreams` | List the hidden notification-area icons. | When the ^ chevron opens |
| SetupAPI, `DeviceIoControl` (disk number), `CM_Request_Device_EjectW` | List USB sticks and drives, "Safely remove hardware". Nothing is forced: a drive in use is refused. | Only with the Eject USB widget |

Zima never reads or writes another process's memory, injects no code and creates no remote threads. Network: GitHub (updates, and a collection wallpaper when you choose one) and the services you configure (Open-Meteo weather by default). No telemetry.

## Code signing policy

Installers are built by GitHub Actions from this repository (`.github/workflows/release.yml`). Each release's notes
give the SHA-256 hash of every installer. Automatic updates are signed with a dedicated key once it is set up
(see [docs/RELEASING.md](docs/RELEASING.md)). Zima collects no personal data.

## Roadmap

1. **Zima Desktop on Windows**: the dock, rebranded from Lucent, with releases built by GitHub Actions. *Done.*
2. **macOS and Linux**: *In progress.* The dock builds and opens on both, with app search, pinned apps and volume, and releases include a
   `.dmg`, `.AppImage`, `.deb` and `.rpm`. Next: open windows and previews, media controls,
   live glass, auto-hide; then the Zima command bar and AI, connected to Zima OS.
3. **Zima Link**: *In progress.* Pairing with a code, files and the clipboard work between Windows, macOS, Linux,
   Android and iOS on the same network. Next: notifications, screen sharing, and Zima OS relaying when the
   devices are on different networks. Paired devices stay paired for good, and old devices keep working:
   [design](docs/ZIMA-LINK.md).
4. **Mobile**: *In progress.* The [Android launcher](https://github.com/zimaofficial-web/zima-launcher) has the
   dock's look and Zima Link (Android 5 and later); the [iOS app](ios/README.md) brings Zima Link to iPhone and
   iPad (iOS 13 and later). Both run the same Rust Link code as the desktop (`crates/zima-link`).

## Credits

Zima Desktop is based on [Lucent](https://github.com/Ayoub-Yone/Lucent) by Ayoub-Yone, under the MIT License
(see [LICENSE](LICENSE) and [CREDITS.md](CREDITS.md)).
