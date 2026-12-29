# Zima Files

A file manager of its own in the Zima family: tabs, split view, search in plain words, archives, a storage view, duplicates, checksums, servers and a terminal. Version 0.1.0, for Linux. Windows shares this interface and engine; Android is a native app in the launcher project.

- [How it is built](ARCHITECTURE.md)
- [Safety: what it guards against and what it doesn't](SECURITY.md)
- [Measurements](BENCHMARKS.md)

## Install

Needs a 64-bit Intel or AMD computer and a system from 2022 or later (Ubuntu 22.04, Debian 12, Fedora 38, Linux Mint 21 and newer).

Ubuntu, Debian, Mint:

```bash
sudo apt install "./Zima Files_0.1.0_amd64.deb"
```

Fedora:

```bash
sudo dnf install "./Zima Files-0.1.0-1.x86_64.rpm"
```

Anything else: make the AppImage runnable and open it.

```bash
chmod +x "Zima Files_0.1.0_amd64.AppImage"
```

Folders keep opening in the file manager you already use. To change that:

```bash
xdg-mime default "Zima Files.desktop" inode/directory
```

Remove it with `sudo apt remove zima-files`. Its settings and search list stay in `~/.config/zima-files` and `~/.cache/zima-files`; both can be deleted.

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
| Drives | USB drives and discs: open and eject; SFTP, SMB, FTP and WebDAV through the desktop's own gvfs |
| Tidy up | proposes folders by kind or month; nothing moves until you agree, and undo puts it all back |
| Terminal | in the folder on screen (F4) |

## What doesn't, yet

- Archives locked with a password.
- Administrator work: there is no "open as administrator". Use the terminal with `sudo`.
- Thumbnails of videos and PDFs appear only if another program already made them.
- Searching inside files. Names, kinds, sizes and dates only.
- "Search in plain words" is a set of rules, not an AI service. Nothing is sent anywhere.
- ARM computers: it should build there but hasn't been tried.
- Not tried by a person on real hardware yet: ejecting a USB drive, a Wayland desktop, SMB, FTP and WebDAV servers. SFTP was tested against a real server program.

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

The packages land in `files/target/release/bundle`.

### Tests

| | |
|---|---|
| `files/test.sh` | 46 engine tests on real files in temporary folders, never with administrator powers |
| `files/e2e/run.mjs` | 20 checks that click and type in the finished app, then look at the disk |
| `files/e2e/drag.sh` | 5 checks with a real pointer: dragging, other windows, "show in folder" from other programs |

All of them run online on every change (`.github/workflows/files.yml`), on the finished package.

## Dependencies

| Part | Uses |
|---|---|
| Window | Tauri 2, the system's WebKitGTK 4.1 and GTK 3 |
| Interface | React 19, Lucide icons, xterm.js, the Inter font |
| Desktop | GIO and gvfs (drives, servers, default apps), D-Bus |
| Filesystem | rustix, nix, libc, rayon |
| Archives | zip, tar, sevenz-rust2, flate2, bzip2, liblzma, zstd |
| Checksums | sha2, sha1, md-5, blake3 |
| Pictures | image, png |

The exact versions are in `files/Cargo.lock` and `package-lock.json`.

## Getting it to people

1. **Now:** the three packages as downloads next to Zima's, with their checksums.
2. **Next:** an apt and dnf repository, so updates arrive with the system's own. It needs a signing key kept outside this project.
3. **Later:** the AUR for Arch.
4. **Not Flatpak or Snap for now.** Their sandbox hides most of the disk; a file manager there needs so many exceptions that the sandbox protects nothing, and mounts, Trash and terminal stop working properly.

It isn't part of Zima's own installer, so either can be updated or removed without the other.
