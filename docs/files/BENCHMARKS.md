# Measurements

29 December 2026, on a rented server: 4 cores (Intel Xeon, 2.1 GHz), fast virtual disk, Linux 6.18. A laptop will differ; a hard disk will be much slower on the first reading. Run it yourself:

```bash
cd files && cargo run --release -p zima-files-engine --example bench 1000000
```

## One folder with 1,000,000 files

| | Time |
|---|---|
| First names on screen (nothing cached) | 103 ms |
| Everything read and sorted | 2.1 s, 60 MB of memory |
| Showing another screenful anywhere in it | 0.6 ms |
| Sort by size | 2.7 s |
| Sort by date, by name | 0.6 s, 0.5 s |
| Filter while typing | 30 ms |

## Search over 1,010,100 items

| | Time |
|---|---|
| Building the list the first time | 1.4 s, 48 MB on disk |
| Refreshing it | 0.24 s |
| Searching | 8 to 110 ms |

## Work

| | |
|---|---|
| Copy 10,100 small items | 0.5 s |
| Delete them | 0.06 s |
| Copy 1 GB | 0.4 s (into memory; Linux writes it to the disk afterwards) |
| Five checksums of 1 GB at once | 2.4 s |
| Find duplicates among 2 GB | 14 s |
| Pack 1 GB as tar.zst, unpack | 0.6 s, 0.8 s (easily compressed data) |
| What takes the space, 1,010,100 items | 1.7 s |
| Most memory used by all of the above | 255 MB |

In the finished app, a folder of 100,000 files shows its first names about 0.12 s after pressing Enter.

## Windows

A rented Windows Server 2022 (4 cores): in the finished app, a folder of 100,000 files shows its first names 0.10 to 0.18 s after pressing Enter, over several runs. The installer is 4 MB. The larger tests above haven't been run on Windows.

These compare Zima Files with nothing: no other file manager was measured.
