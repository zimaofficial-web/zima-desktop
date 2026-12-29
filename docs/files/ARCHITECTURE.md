# How Zima Files is built

```
files/ui       the interface: React, draws only the rows on screen
   |  commands and events (typed in ui/src/api.ts)
files/app      the program: windows, jobs, desktop services, terminal
   |  plain function calls
files/engine   every filesystem operation, no interface, no desktop
```

## Why a separate program

Zima's bar must never freeze. A file manager talks to slow drives and dead network folders all day. As its own program it can hang, crash or be updated without touching the bar, and people who only want one of the two can have it.

## Engine

- **Listing.** A folder is read once into compact memory (about 60 bytes a file) and the interface asks for rows 400–460 when it needs them. Names appear before sorting is done; sizes and dates are read only when shown or sorted by.
- **Paths are bytes, not text.** Linux names may be invalid text. They travel to the interface encoded and come back exactly the same.
- **Open folders, not path strings.** Copying, deleting and extracting work relative to a folder that is already open and never follow links on the way, so nobody can swap a folder for a link in the middle.
- **Jobs.** Anything that may take long runs as a job: progress, pause, stop, and questions ("replace or keep both?") that wait for an answer. A copy is written under a temporary name and only then given its real one, so stopping never leaves half a file.
- **Undo.** Each job says how it can be undone. A copy is undone by moving the copies to the Trash, never by deleting.
- **Trash.** Follows the freedesktop.org rules, so other file managers see the same Trash, on every drive.
- **Search.** A list of names, sizes and dates in the person's cache folder, readable only by them. Without the list the disk is read directly.
- **Guard.** One place decides what may never be deleted, moved or renamed. Every operation asks it.

## App

- One process, many windows. A second start asks the first, over D-Bus, to open a window. It also answers `org.freedesktop.FileManager1` ("show in folder") when no other file manager does.
- Desktop services come from GIO on the main thread. Calls from elsewhere wait with a time limit.
- The interface has no file access of its own. It can only call the listed commands.

## Interface

- Plain CSS, two looks (midnight and paper), Zima's font and logo.
- One small store; the parts that show a folder subscribe to that folder only.
- All dialogs trap the keyboard, close with Escape and give the keyboard back.

## Other systems

The engine's listing, search language, archives, checksums, duplicates, tidy and undo are the same everywhere. What differs is `sys`, `mounts`, `trash`, `guard`, `meta` and `watch`, and the app's `desktop` and `bus`.

| | Linux | Windows | Android |
|---|---|---|---|
| Interface | shared | shared | Kotlin, in the launcher project |
| Engine | shared | shared, with its own system layer | storage must go through Android's own services |
| Bin | freedesktop Trash | Recycle Bin | the app's own, or the system's for media |
