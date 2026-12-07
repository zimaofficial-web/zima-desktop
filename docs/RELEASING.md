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

## Signed automatic updates (one-time setup)

Settings › "Check for updates" downloads the newest release, but only once updates are signed. To set that up:

1. On your own computer, in this repository, generate the key pair (pick a password, or press Enter for none):

   ```bash
   npx tauri signer generate -w ~/.tauri/zima.key
   ```

2. Keep `~/.tauri/zima.key` safe and backed up. Without it, installed copies can never update again.
3. Paste the public key (the contents of `~/.tauri/zima.key.pub`) into `src-tauri/tauri.conf.json` at
   `plugins.updater.pubkey`, and commit.
4. In GitHub: **Settings › Secrets and variables › Actions › New repository secret**:
   - `TAURI_SIGNING_PRIVATE_KEY`: the contents of `~/.tauri/zima.key`
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: the password (leave it out if you chose none)

From the next tag on, the release also carries `latest.json` and the `.sig` signatures, and Zima updates itself.
