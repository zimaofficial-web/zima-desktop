# Safety assessment

Version 0.1.0 for Linux, reviewed 29 December 2026 by its author (an AI assistant) while building it. Nobody outside has reviewed it.

## What could go wrong, and what stops it

| Danger | What Zima Files does | Checked by |
|---|---|---|
| Deleting something the system or account needs | `/`, `/usr`, everyone's home folder and mounted drives are refused, whoever asks. Items inside system folders need a second, explicit yes | rules tested without touching anything; every operation tested to ask them |
| Losing a file by mistake | Delete means Trash. Deleting for good always asks. Nothing is overwritten without a question | tests |
| Half-written files after a stop or a full disk | Written under a temporary name first | test |
| An archive that writes outside its folder (`../`, absolute names, links) | Each entry is created inside an already open folder, without following links; links leading outside are left out and reported | hostile zip and tar tests |
| An archive that unpacks to fill the disk | Never more than the size it declared; stops when the drive is nearly full | code |
| A folder swapped for a link during a delete or copy | Works on open folders and refuses links | test for links; the race itself is not tested |
| A downloaded program started by a double click | Programs, scripts' launchers (`.desktop`), AppImages and `.jar` files are never started from a folder | code |
| A file name that is really code | Shown as text; the page may load no script but its own | content policy |
| A harmful picture | Pictures are read by memory-safe code, with size limits | code |
| Other people on the computer reading the search list | Readable only by its owner | code |
| Passwords for servers | Handed to the desktop's gvfs, never logged or stored by Zima Files; "remember" uses the desktop's own keyring | code |
| Getting administrator powers | It never asks for them and has no way to | design |

## Privacy

No account, no tracking, no network connection of its own. Servers are reached only when you connect to one.

## Known holes in libraries

Scanned with `cargo audit` on 29 December 2026. The first scan found nine in the zip and 7z libraries. Zima Files doesn't use their extraction code, which is where most of them were, but both were updated, and the scan is now clean. Three warnings remain: two libraries no longer looked after (chrono, proc-macro-error) and one in glib 0.18, in a function Zima Files doesn't call; it goes away when Tauri moves to GTK 4.

## What is left

- The terminal is a real shell. It can do whatever you can.
- "Open with" starts the program you choose with the file you choose.
- The packages aren't signed yet. Compare the checksum with the one on the download page.
- A drive without permissions (FAT, exFAT) can't keep files private from other accounts.
- Deleting for good doesn't scrub the disk; recovery tools may still find the data.

Found a problem? Please report it privately to the project's owner on GitHub before posting it.
