# Zima Files

A file manager of its own in the Zima family: tabs, split view, search in plain words, archives, a storage view, duplicates, checksums, servers and a terminal. Version 0.1.0, for Linux and Windows, from the same interface and engine. The Android version is a native app of its own, in the launcher project.

- [Which systems it runs on](#which-systems)
- [How it is built](ARCHITECTURE.md)
- [Safety: what it guards against and what it doesn't](SECURITY.md)
- [Measurements](BENCHMARKS.md)

## Install on Windows

Needs 64-bit Windows 10 (version 1809 or later) or Windows 11. All files are on the [download page](https://github.com/zimaofficial-web/zima-downloads#zima-files).

1. Open `Zima-Files_0.1.0_x64-setup.exe`. It is not signed yet, so Windows may say "Windows protected your PC": choose **More info**, then **Run anyway**.
2. It installs for your account only and never asks for an administrator.

**Without installing:** unpack `Zima-Files_0.1.0_portable.zip` anywhere, a USB stick included, and open `zima-files.exe`. Its settings are still kept in your account, not beside the program.

**Folders keep opening in Explorer.** Right-click a folder and choose Zima Files, or switch on *Use Zima Files instead of Explorer* in its settings: folders opened from other programs, and Windows + E, then come here. Explorer stays in charge of the desktop and the taskbar.

**Update:** run the newer installer over the old one. It doesn't update by itself yet.

**Remove:** Settings › Apps › Zima Files. Folders go back to Explorer by themselves.

## Install on Linux

Needs a 64-bit Intel or AMD computer and a system from 2022 or later (Ubuntu 22.04, Debian 12, Fedora 38, Linux Mint 21 and newer).

Ubuntu, Debian, Mint:

```bash
sudo apt install ./Zima-Files_0.1.0_amd64.deb
```

Fedora:

```bash
sudo dnf install ./Zima-Files-0.1.0-1.x86_64.rpm
```

Anything else: build the AppImage (below), make it runnable and open it. It isn't on the download page: it is 84 MB.

```bash
chmod +x "Zima Files_0.1.0_amd64.AppImage"
```

Folders keep opening in the file manager you already use. To change that:

```bash
xdg-mime default "Zima Files.desktop" inode/directory
```

Remove it with `sudo apt remove zima-files`. Its settings and search list stay in `~/.config/zima-files` and `~/.cache/zima-files`; both can be deleted.

## Which systems

| | | Tested how |
|---|---|---|
| Windows Server 2022 (the core of Windows 10) | works | every change: installed, used with mouse and keyboard, uninstalled |
| Windows 11, Windows 10 | expected to work | not yet tried on a real one |
| Windows on ARM | may run through Windows' own translation | not tried |
| Windows 7, 8 | no | |
| Ubuntu 22.04 | works | every change, on the finished package |
| Debian 12, Mint 21, Fedora 38 and newer | expected to work | not tried on each |

## What works

| | |
|---|---|
| Files | create, rename (one or many, with a preview), copy, move, delete, Trash and restore, undo |
| Views | list and grid, tabs, split view, preview panel, hidden files, sorting, filter, folders of a million files |
| Drag and drop | between folders, tabs, panes, windows and other programs; Ctrl copies, Shift moves |
| Search | words, kinds, sizes and dates in one sentence ("photos larger than 5 mb last week"), from a private list on this computer |
| Archives | opens zip, tar, tar.gz, tar.xz, tar.bz2, tar.zst, 7z; creates all but 7z and tar.bz2 |
| Details | permissions, owner and group, symbolic and hard links, checksums (and checking against one) |
| Space | map of what takes the space, biggest files, duplicates |
| Drives | USB drives and discs: open and eject. Linux: SFTP, SMB, FTP and WebDAV through the desktop's own gvfs. Windows: shared folders (`\\computer\folder`) and network drives |
| Tidy up | proposes folders by kind or month; nothing moves until you agree, and undo puts it all back |
| Terminal | in the folder on screen (F4); PowerShell on Windows |
| Windows' own things | the Recycle Bin, the Properties window with its Security page, the full right-click menu of other programs, OneDrive folders, long paths, shortcuts, "came from the internet" marks |

## What doesn't, yet

- Archives locked with a password.
- Administrator work: there is no "open as administrator". On Linux use the terminal with `sudo`. If you start it as administrator on Windows, it says so in red.
- Linux: thumbnails of videos and PDFs appear only if another program already made them. Windows makes its own.
- Windows: SFTP, FTP and WebDAV servers.
- Searching inside files. Names, kinds, sizes and dates only.
- "Search in plain words" is a set of rules, not an AI service. Nothing is sent anywhere.
- ARM computers: it should build there but hasn't been tried.
- Not tried by a person on real hardware yet: ejecting a USB drive (both systems), a shared folder that asks for a password (Windows), a Wayland desktop, SMB, FTP and WebDAV servers (Linux). SFTP was tested against a real server program.

## Build it

Needs Node 22, Rust (stable) and these libraries:

```bash
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev patchelf rpm file
```

Then, from the repository:

```bash
npm ci
```

```bash
cd files/app && npx tauri build
```

The packages land in `files/target/release/bundle`. On Windows only Node 22 and Rust with Visual Studio's build tools are needed, and the same two commands make the installer.

### Tests

| | |
|---|---|
| `files/test.sh`, `files/test.ps1` | the engine on real files in temporary folders, never with administrator powers |
| `files/e2e/run.mjs` | clicks and types in the finished app, then looks at the disk: 23 checks on Windows, 20 on Linux |
| `files/e2e/drag.sh` | 5 checks with a real pointer: dragging, other windows, "show in folder" from other programs |
| `files/e2e/windows.ps1` | 6 checks on Windows with a real pointer: dragging, a second window, the installer's folder menu |

All of them run online on every change (`.github/workflows/files.yml`), on the finished package.

## Dependencies

| Part | Uses |
|---|---|
| Window | Tauri 2; WebKitGTK 4.1 and GTK 3 on Linux, WebView2 on Windows |
| Interface | React 19, Lucide icons, xterm.js, the Inter font |
| Desktop | Linux: GIO and gvfs (drives, servers, default apps), D-Bus. Windows: the shell itself |
| Filesystem | rustix, nix, libc, rayon; the windows crate on Windows |
| Archives | zip, tar, sevenz-rust2, flate2, bzip2, liblzma, zstd |
| Checksums | sha2, sha1, md-5, blake3 |
| Pictures | image, png |

The exact versions are in `files/Cargo.lock` and `package-lock.json`.

## Getting it to people

1. **Now:** the packages as downloads next to Zima's, with their checksums.
1. **Windows, next:** a code-signing certificate (paid, yearly), which removes the SmartScreen warning, and updates like Zima's own.
2. **Next:** an apt and dnf repository, so updates arrive with the system's own. It needs a signing key kept outside this project.
3. **Later:** the AUR for Arch.
4. **Not Flatpak or Snap for now.** Their sandbox hides most of the disk; a file manager there needs so many exceptions that the sandbox protects nothing, and mounts, Trash and terminal stop working properly.

It isn't part of Zima's own installer, so either can be updated or removed without the other.
