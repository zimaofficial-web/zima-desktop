# Releasing Zima Desktop

## Every push

The `ci` workflow builds the interface, runs the backend tests and builds the installers on Windows, macOS and
Linux. Download them from GitHub: **Actions › ci › the run › Artifacts** (`zima-windows`, `zima-macos`, `zima-linux`).

## A release

1. Set the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` (for example `0.2.0`).
2. Commit, then tag and push:

   ```bash
   git tag v0.2.0
   git push origin v0.2.0
   ```

3. The `release` workflow builds the installers on all three systems and attaches them to one **draft** release
   named "Zima v0.2.0": `Zima_0.2.0_x64-setup.exe` and `.msi` (Windows), `Zima_0.2.0_universal.dmg` (macOS),
   `.AppImage`, `.deb` and `.rpm` (Linux). Each job's run summary shows the SHA-256 table of its files.
4. Open the draft on the Releases page, write the notes and paste the table, then **Publish**.
5. In `README.md`, change the version in the two direct download links (top of the page and *Download › Windows*),
   so the README always offers the newest installer.

Or by hand, without a tag: **Actions › release › Run workflow**, with the version (`v0.5.0`), the systems to
build (`windows`, or `windows,macos,linux`) and whether to publish at once. The notes come from
`docs/releases/<version>.md` when it exists (see `docs/releases/v0.5.0.md`).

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
