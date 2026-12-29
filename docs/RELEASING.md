# Releasing Zima Desktop

## Two repositories

The code is in this repository. `zimaofficial-web/zima-downloads` is public and holds only what people and the app
download: `windows/`, `linux/` and `android/` (the newest packages), `latest.json` (what installed copies read), `wallpapers/` and the README. No code goes there. Issues are reported there.

## Every push

The `ci` workflow builds and tests on Linux and runs Zima on a real Windows desktop. **Actions › ci › Run workflow** adds
the Windows and macOS installers and tests.

## A release

1. Set the version in `package.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`, and
   write `docs/releases/<version>.md`.
2. **Actions › release › Run workflow**, with the version (`v1.1.13`) and the systems to build. It makes a draft release here.
   It stops at once if the signing key is missing or wrong.
3. When the tests are green, download `Zima_<version>_x64-setup.exe` and its `.sig` from the draft into one folder, then
   run `node scripts/update-file.mjs <folder>/Zima_<version>_x64-setup.exe ../zima-downloads`. It checks the signature,
   copies the installer, updates the README's link and checksum, and writes `latest.json`.
4. For Linux, download the draft's `.deb` and `.rpm` into one folder and run
   `node scripts/page-files.mjs <folder> ../zima-downloads`: it changes the page's links, versions, sizes and checksums, and
   removes the older packages.
5. Update "New in ..." on the page. Commit and push zima-downloads: installed copies now see the new version. The draft
   here can stay a draft.

Zima Files has its own version (`files/Cargo.toml`, `files/app/tauri.conf.json`). **Actions › files › Run workflow** tests it on
Linux and Windows and, when all is green, leaves a draft release `files-v<version>`. Download its four packages into one
folder and run `page-files.mjs` on it, as above.

Release notes, in the same shape every time:

```markdown
What's new:
- ...

Fixes:
- ... (#12)

If something still goes wrong on your computer, Ctrl + Alt + Shift + B and a GitHub issue with the report help a lot.

| File | SHA-256 |
|---|---|
| Zima_0.2.0_x64-setup.exe | ... |
| Zima_0.2.0_x64_en-US.msi | ... |
```

## Signed automatic updates

The key pair exists. Its public half is in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`); the private
half and its password are kept only in the owner's private Google Drive folder ("Private - Zima update key") and,
once added, in the repository's Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
Never commit either. If the private key is lost, installed copies can no longer update by themselves.

Installed copies of Zima (1.1.13 and later) read `latest.json` 3 minutes after starting and every 6 hours
(`src-tauri/src/updater.rs`); a newer version is announced with a notification and on Settings' version badge, and
installs when the user clicks it (or the update button). A failed look is written in Zima's exit log.

The signature covers the version number, so an old installer cannot be announced as a new one. Copies up to 1.1.12 look at
this repository's releases instead, where no update file was ever published: those must be updated by hand once.

To withdraw a bad version, release a higher one: installed copies never go back.
