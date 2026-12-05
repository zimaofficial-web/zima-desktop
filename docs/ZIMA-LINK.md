# Zima Link: design

Zima Link connects a person's devices: Windows, macOS and Linux (Zima Desktop), Android (Zima launcher) and iOS
(Zima Link app). It shares files, the clipboard, notifications and screens between them, and Zima OS relays when
they are not on the same network.

Status: design, not built yet (roadmap step 3).

## The two rules

1. **A device that joined stays joined.** Nothing given to a device when it is set up ever expires: not its key,
   not its certificate, not its pairing. A device leaves only when its owner removes it, or when it is reset.
2. **Old devices keep working.** A new version of Zima never stops talking to an older one, and features an old
   device cannot do are hidden for that device instead of breaking the rest.

Everything below follows from these two rules.

## Device identity

- On first start, each device creates one **identity key pair** (Ed25519) and a random **device id**. This is
  its identity for life.
- The private key never leaves the device. It is kept in the system's protected storage:

  | System | Where the private key is kept |
  |---|---|
  | Windows | DPAPI-encrypted, in Zima's database (`win32/dpapi.rs`, already used for account secrets) |
  | macOS, iOS | Keychain |
  | Linux | Secret Service (GNOME Keyring, KWallet); a file readable only by the user when there is none |
  | Android | Android Keystore wraps the key (available from Android 4.3, so on every supported phone) |

- For TLS, the device wraps its public key in a **self-signed certificate** whose end date is
  `99991231235959Z`, the value RFC 5280 defines for "no expiration date". The certificate is only a container
  for the key: no device ever checks its dates.
- Ed25519 comes from Zima's own code on every system (the Rust backend on desktop, a bundled library on Android and
  iOS), never from the operating system, so a 2014 Android phone has the same cryptography as a 2026 PC.

## Pairing (onboarding)

1. Device A shows a 6-digit code and a QR code. Device B scans it or types the code.
2. Over the local network, both devices exchange their public keys inside a key exchange bound to that code
   (SPAKE2), so a device that does not know the code cannot slip in.
3. Each side shows the other's name and a short fingerprint. The person confirms.
4. Each device stores the other in its **trust list**: device id, name, kind, public key, the protocol versions it
   speaks, its features, and when it joined. Nothing in the entry has an end date.

From then on, devices recognise each other by **pinned public key** only: no certificate authority, no expiry
dates, no dependence on the system's list of trusted roots. Pinning also sidesteps the problem of old phones that
no longer trust today's public certificate roots (Android 7.0 and older, for example, do not trust current
Let's Encrypt chains).

## Keeping devices joined

- **No expiry anywhere.** Trust entries, keys, certificates and relay registrations have no time limit. A phone
  left in a drawer for three years connects again as soon as it is switched on.
- **Key replacement without re-pairing.** If a device ever has to change its key (a security fix, a new
  algorithm), it signs the new public key with the old one and sends the signed change to its paired devices.
  They accept it because the old key vouches for it. The device stays joined.
- **Removing a device** is always a person's choice: "Remove device" on any of their other devices, or a reset of
  the device itself. The removal is signed and spread to the others, and Zima OS forgets it too.
- **A lost device** can be removed from any other device of the same person. Nothing expires on its own to do
  this for them.
- **Backups.** The trust list is part of Zima's local data. A device restored from a backup keeps its pairings.

## Old devices

- **Versioned protocol.** Every message carries a protocol version. Devices agree on the highest version both
  speak, and every Zima release keeps speaking all earlier versions. Removing support for an old version is a
  breaking change and is not done.
- **Features per device.** At pairing (and whenever a device updates), it lists what it can do, for example
  `files`, `clipboard`, `notifications`, `screen-view`, `screen-share`. Other devices only offer what both sides
  can do. A phone too old to share its screen still sends files and its clipboard.
- **Plain building blocks.** TLS 1.2 (on by default from Android 5), Ed25519, X25519, AES-GCM and ChaCha20-Poly1305
  are all available in Zima's own code on every supported system.
- **Oldest supported systems:** Windows 10 (8.1 experimental), macOS 10.15, Ubuntu 22.04 or similar,
  Android 5.0, iOS 13.

## Finding devices and connecting

- **Same network:** devices announce themselves with mDNS (`_zima-link._tcp`), with a UDP broadcast fallback for
  networks that block mDNS. They connect over TLS with the pinned keys above.
- **Different networks:** both devices keep a connection to **Zima OS**, which forwards encrypted data between them.
  Zima OS only sees encrypted bytes and device ids: the devices encrypt end to end with their own keys. A device is
  registered with Zima OS by its public key, without a login that expires. The apps pin Zima OS's key too, so old
  phones reach it without relying on their system's certificate roots.

## What Zima Link does

| Feature | First version |
|---|---|
| Send files and folders | Yes |
| Shared clipboard (text, images) | Yes, with a per-device switch |
| Phone notifications on the computer | Yes (Android) |
| See another device's screen | Yes |
| Control another device's screen | Later, asks on the controlled device every time |
| Battery, ring my phone, media remote | Later |

## Privacy

- Pairing needs a code shown on one device and entered or scanned on the other: nobody joins by accident.
- The clipboard is never shared from password managers (the Windows clipboard widget already skips them).
- Screen sharing always shows a visible indicator on the shared device and can be stopped there.
- No accounts and no telemetry. Zima OS relays bytes; it does not store files, clipboards or screens.

## Prior art (ideas only)

- [KDE Connect](https://invent.kde.org/network/kdeconnect-kde): pairing with pinned self-signed certificates,
  clipboard and notification sync. GPL: its code is not copied into Zima.
- [LocalSend](https://github.com/localsend/localsend): local discovery and file transfer. MIT.
- [RustDesk](https://github.com/rustdesk/rustdesk): screen sharing and a relay server. AGPL: its code is not
  copied into Zima.
