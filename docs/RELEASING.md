# Releasing Zima Desktop

## Two repositories

The code (this repository) is private. `zimaofficial-web/zima-downloads` is public and holds only what people and the app
download: `windows/` (the newest installer), `wallpapers/` and the README. No code goes there. Issues are reported there.

## Every push

The `ci` workflow builds and tests on Linux and runs Zima on a real Windows desktop. **Actions › ci › Run workflow** adds
the Windows and macOS installers and tests.

## A release

1. Set the version in `package.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`, and
   write `docs/releases/<version>.md`.
2. **Actions › release › Run workflow**, with the version (`v1.1.13`) and the systems to build. It makes a draft release here.
3. When the tests are green, put the installer in `windows/` of zima-downloads and update its README and checksum. The
   draft here can stay a draft.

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

With the secrets in place, `release` signs every installer and publishes `latest.json`. Installed copies of Zima
look for it 3 minutes after starting and every 6 hours (`src-tauri/src/updater.rs`); a newer version is announced
with a notification and on Settings' version badge, and installs when the user clicks it (or the ↻ button).
