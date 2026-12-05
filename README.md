# Zima Desktop

A floating dock and launcher for your desktop: pinned and open apps, search, music, calendar, system stats, volume
and clock in one liquid-glass bar. Part of Zima, with the Zima launcher on Android and the Zima OS gateway.

**Today:** Windows 10/11 (x64). **Coming:** macOS and Linux, then Zima Link (files, clipboard and screen sharing
between your devices). See the [roadmap](#roadmap).

### [Download the latest Zima for Windows](https://github.com/zimaofficial-web/zima-desktop/releases/latest)

1. On that page, under **Assets**, click `Zima_<version>_x64-setup.exe`.
2. Run it. If SmartScreen warns you (the app is not signed), click **More info**, then **Run anyway**.
3. The bar appears at the bottom of the screen. Press **Ctrl + Alt + Shift + R** at any time to get the Windows taskbar back.

## Supported systems (x64)

- **Windows 11** and **Windows 10**: every feature. Live liquid glass needs Windows 10 version 2004 or later; on older builds the dock keeps a frosted surface.
- **Windows 8.1**: experimental, not yet tested on a real PC. The dock starts with the frosted surface. It needs the WebView2 runtime (version 109, the last one for Windows 8.1) and the Universal C Runtime update (KB2999226).

## Verify the download

Each release's notes give the SHA-256 hash of the installers. To compare:

```powershell
Get-FileHash .\Zima_*_x64-setup.exe -Algorithm SHA256
```

## Good to know

- **Ctrl + Alt + Shift + R** restores the Windows taskbar at any time (also: right-click the dock › "Restore and quit").
- **Hide the dock automatically** (Settings › Dock): the bar hides when the cursor moves away and comes back at the bottom edge of any screen.
- Automatic updates: the app checks GitHub Releases for new versions (no other data is sent).
- No telemetry. Your data stays in `%APPDATA%\zima`.
- **Windows key**: opens the Zima menu, and a second press closes it. Shortcuts like Win+E, Win+D or Win+Shift+S still work. If the dock stops answering, Ctrl+Alt+Shift+R restores the Windows taskbar.
- **Start button**: right-click it to use your own image or GIF, as a square icon or a wide banner.
- The app's interface is in English, French and 12 other languages, Arabic and Persian right to left (Settings › General).

## Build from source

Requirements: Windows 10/11 x64, Node 20+, Rust stable (MSVC), WebView2.

```bash
npm ci
npm run build                       # TypeScript check + bundle
cd src-tauri && cargo test --lib    # backend tests
cd .. && npm run tauri build        # NSIS + MSI installers in <target>/release/bundle/
npm run tauri dev                   # run in development
```

Standard release profile (`opt-level = "z"`, thin LTO, stripped symbols), no packer and no unusual linker options. The executable embeds a Windows manifest: `asInvoker` (never admin rights) and the supported Windows versions.

Stack: Tauri v2 (Rust, `windows` crate), React 19, TypeScript, Tailwind CSS v4, WebGL2.

## Antivirus transparency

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

Zima never reads or writes another process's memory, injects no code and creates no remote threads. Network: GitHub Releases (updates) and the services you configure (Open-Meteo weather by default). No telemetry.

## Code signing policy

Installers are built by GitHub Actions from this repository (`.github/workflows/release.yml`). Each release's notes
give the SHA-256 hash of every installer. Automatic updates are signed with a dedicated key once it is set up
(see [docs/RELEASING.md](docs/RELEASING.md)). Zima collects no personal data.

## Roadmap

1. **Zima Desktop on Windows**: the dock, rebranded from Lucent, with releases built by GitHub Actions. *(now)*
2. **macOS and Linux**: the Windows-only parts (`src-tauri/src/win32/`, `src-tauri/src/graphics/`) get macOS and
   Linux counterparts; the Zima command bar and AI join, connected to Zima OS.
3. **Zima Link**: pair your devices, then share files, the clipboard, notifications and screens between Windows,
   macOS, Linux, Android and iOS. Zima OS relays when the devices are not on the same network.
4. **Mobile**: the Android launcher gets the same look; an iOS app for Zima Link.

## Credits

Zima Desktop is based on [Lucent](https://github.com/Ayoub-Yone/Lucent) by Ayoub-Yone, under the MIT License
(see [LICENSE](LICENSE) and [CREDITS.md](CREDITS.md)).
