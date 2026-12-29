# Zima Link: design

Zima Link connects a person's devices: Windows, macOS and Linux (Zima Desktop), Android (Zima launcher) and iOS
(Zima Link app). It shares files, the clipboard, notifications and screens between them, and Zima OS relays when
they are not on the same network.

Status: **first version built** in Zima Desktop (Windows, macOS, Linux), the Zima launcher for Android and the Zima
Link app for iOS: pairing, files and the clipboard on the local network, ringing a phone, and the phone's battery
(feature `status`: the computer sends `{"type":"status"}`, the phone answers `{"type":"status","status":{"battery":81,"charging":false}}`
before the computer's `bye`; devices without the feature are never asked), and an Android phone's screen on a
computer. Notifications and the Zima OS relay come next (see the table at the end).

## The two rules

1. **A device that joined stays joined.** Nothing given to a device when it is set up ever expires: not its key,
   not its pairing. There is no certificate at all, so there is no certificate to run out. A device leaves only
   when its owner removes it, or when it is reset.
2. **Old devices keep working.** A new version of Zima never stops talking to an older one, and features an old
   device cannot do are hidden for that device instead of breaking the rest.

Everything below follows from these two rules.

## Device identity

- On first start, each device creates one **identity key pair** (X25519, the static key of the
  [Noise protocol](https://noiseprotocol.org/)) and derives its **device id** from it (the first 8 bytes of the
  key's SHA-256). This is its identity for life.
- The private key never leaves the device. It is sealed with the system's protection before it is stored:

  | System | Where the private key is kept |
  |---|---|
  | Windows | DPAPI-encrypted, in Zima's database (`win32/dpapi.rs`, also used for account secrets) |
  | macOS, Linux | ChaCha20-Poly1305 under a per-user key file readable only by the user (`unix/dpapi.rs`); the Keychain / Secret Service come later |
  | Android, iOS | ChaCha20-Poly1305 under a key file in the app's private storage (the system's per-app sandbox); the Keystore / Keychain come later |

- There is **no certificate**: a device is known by its public key alone. Nothing about it carries a date, so
  nothing can expire, and no device ever checks a clock to decide whether to trust another one.
- The cryptography is Zima's own code on every system (Rust crates `snow`, `spake2`, `chacha20poly1305`;
  bundled libraries on Android and iOS), never the operating system's, so a 2014 Android phone has the same
  cryptography as a 2026 PC.

## Pairing (onboarding)

1. Device A shows a 6-digit code (Settings › Devices › Show a pairing code). It is valid for 5 minutes and is
   spent by the first pairing.
2. Device B picks A in **Nearby** (or types A's address when the network hides devices) and types the code.
3. Both devices run **SPAKE2** on the code, and the key it gives is mixed into the prologue of a
   **Noise XX** handshake (`Noise_XX_25519_ChaChaPoly_BLAKE2s`). A device that does not know the code ends up with
   a different prologue and the handshake fails: nobody can slip in, and the code cannot be guessed offline.
4. Inside the encrypted session they exchange names, kinds, protocol versions and features.
5. Each device stores the other in its **trust list**: device id, name, kind, public key, fingerprint, protocol
   version, features, when it joined, when it was last seen and its last address. Nothing in the entry has an end
   date. Both sides show the other's fingerprint (`XXXX-XXXX-XXXX`) in Settings.

From then on, devices recognise each other by **pinned public key** only: every later connection is a Noise XX
handshake without a code, and a device whose key is not in the trust list is refused. There is no certificate
authority and no dependence on the system's list of trusted roots, which also sidesteps old phones that no longer
trust today's public roots (Android 7.0 and older, for example, do not trust current Let's Encrypt chains).

## Showing a phone's screen

1. The computer may ask: `{"type":"screen-ask"}`. The phone shows who asks; nothing is shared by asking.
2. The owner agrees on the phone, in Android's own dialog, **every time**. The phone then opens a connection and sends
   `{"type":"screen"}`, and the computer opens a window.
3. Each picture is `{"type":"frame","size":n}` and a JPEG in chunks, answered with `{"type":"frame-ok"}` before the next
   one is sent: a slow network skips pictures instead of falling behind. `size` 0 is a sign of life while nothing moves.
4. While it lasts, the phone shows a notification with *Stop sharing*. It also ends when the computer's window is closed
   (the answer is then `{"type":"screen-stop"}`), when the device is removed, or after 10 seconds without a sign of life.

Pictures are never written to disk. Apps that forbid screenshots (banks, private browsing) appear black. Sound is not
shared. Seeing the screen is not controlling it: that is the next section.

## Controlling a phone from the computer

Only from the computer that sees the phone's screen, only while it does (Android 7 or newer, feature `screen-control`).

1. The computer asks: `{"type":"control-ask"}`. The phone shows who asks; asking changes nothing.
2. The owner says yes on the phone, **every time**. The first time, Android also makes them turn on *Zima: control from
   your computer* in its accessibility settings; no app can do that for them.
3. The phone's pictures then carry `"control":true`, and the computer sends over a second connection, in order:
   `{"type":"input","input":…}` with `{"do":"stroke","path":[[x,y],…],"ms":n}` (0..1 of the picture: a tap, long press or
   swipe), `{"do":"key","key":"back|home|recents|enter|erase"}`, `{"do":"text","text":…}` or `{"do":"release"}`.
4. The phone checks each one against what its owner allowed now, whatever the computer believes.
5. A red label with *Stop* stays on the phone's screen while it lasts. Control ends there, in the notification, on the
   computer, when the sharing ends, and when the phone is locked. It is never remembered.

The accessibility service receives no events from other apps. It looks for the text field in use when text arrives, and
nothing it sees is stored or sent. What is typed is never logged. Before Android 13 a password that was begun on the phone
itself cannot be continued from the computer, because Android shows Zima only dots.

## Keeping devices joined

- **No expiry anywhere.** Trust entries, keys and relay registrations have no time limit, and there are no
  certificates. A phone left in a drawer for three years connects again as soon as it is switched on.
- **Key replacement without re-pairing** (planned, not built yet). If a device ever has to change its key (a
  security fix, a new algorithm), it signs the new public key with the old one and sends the signed change to its paired devices.
  They accept it because the old key vouches for it. The device stays joined.
- **Removing a device** is always a person's choice: "Remove" in Settings › Devices, or a reset of the device
  itself. The removed device is told over the encrypted link (when it can be reached) and forgets the pairing too.
- **A lost device** can be removed from any other device of the same person. Nothing expires on its own to do
  this for them.
- **Backups.** The trust list is part of Zima's local data. A device restored from a backup keeps its pairings.

## Old devices

- **Versioned protocol.** Every connection starts with a plain hello (`ZLNK`, the lowest and highest version each
  side speaks). Devices agree on the highest version both speak, and every Zima release keeps speaking all earlier
  versions: `MIN_VERSION` in `link/wire.rs` is never raised. Unknown message types are ignored, so newer devices
  can add messages without breaking older ones.
- **Features per device.** At pairing (and whenever a device updates), it lists what it can do, for example
  `files`, `clipboard`, `notifications`, `screen-view`, `screen-share`. Other devices only offer what both sides
  can do. A phone too old to share its screen still sends files and its clipboard.
- **Plain building blocks.** X25519, ChaCha20-Poly1305, BLAKE2s and SHA-256, in Zima's own code on every supported
  system: nothing depends on the TLS version or certificate store of the operating system.
- **Oldest supported systems:** Windows 10 (8.1 experimental), macOS 10.15, Ubuntu 22.04 or similar,
  Android 5.0, iOS 13.

## Finding devices and connecting

- **Same network:** devices announce themselves with mDNS (`_zima-link._tcp`, TXT `id`, `name`, `kind`, `v`,
  `vmin`) and connect over TCP with the Noise handshake above. Paired devices are also tried at their last known
  address, and a device can be paired by typing its address, for networks that block mDNS.
- **Different networks:** both devices keep a connection to **Zima OS**, which forwards encrypted data between them.
  Zima OS only sees encrypted bytes and device ids: the devices encrypt end to end with their own keys. A device is
  registered with Zima OS by its public key, without a login that expires. The apps pin Zima OS's key too, so old
  phones reach it without relying on their system's certificate roots.

### Without Wi-Fi

A computer on the phone's **hotspot**, or on a cable with **USB tethering**, is on a network with the phone, and the phone is
its router. Zima listens on port 47653 when it is free, so a computer that joins another network greets its paired phones at
the router's address (`Link::greet_router`), and tries it on every send. Whoever answers must still prove it has the paired
phone's key. This uses no mobile data. Two devices that share no network at all cannot reach each other: that would need a
relay server on the internet, which Zima does not have.

## What Zima Link does

| Feature | Status |
|---|---|
| Pair with a code, stay paired for good | Built (desktop) |
| Send files (drop them on a device in Settings › Devices) | Built (desktop); checked with SHA-256, saved in Downloads/Zima |
| Send the clipboard (text) | Built (desktop) |
| Android launcher (Android 5+) and iOS app (iOS 13+) | Built; phones find computers with NsdManager / Bonjour |
| Find my phone: **Ring** a paired Android phone from Settings › Devices (same Wi-Fi). It rings on the alarm volume, turned up, for up to a minute, even on silent; *Found it*, a volume key or *Stop ringing* stops it | Built (desktop, Android). Feature `ring`, message `{"type":"ring","stop":false}` |
| Phone notifications on the computer | Planned (Android) |
| See an Android phone's screen on a computer (same Wi-Fi). Start it on the phone (*Share my screen*), or ask from the computer (*See screen*): the phone's owner agrees every time | Built (desktop, Android 5+). Features `screen-share` (phone) and `screen-view` (computer) |
| See a computer's screen on a phone | Planned |
| Control another device's screen | Later, asks on the controlled device every time |
| Zima OS relay between networks | Planned |
| Key replacement signed by the old key | Planned |

## Code

| File | What it does |
|---|---|
| `src-tauri/src/link/wire.rs` | Version hello, SPAKE2 + Noise XX handshake, framed encrypted messages |
| `src-tauri/src/link/core.rs` | Identity, trust list, pairing, listener, files and clipboard (no Tauri: tested with two devices in one process) |
| `crates/zima-link/src/screen.rs` | Showing a phone's screen: both sides of the exchange |
| `src/components/PhoneScreen.tsx` | The computer's window with the phone's screen |
| `src-tauri/src/link/discovery.rs` | mDNS announce and browse |
| `src-tauri/src/link/app.rs` | Storage in Zima's database, toasts, clipboard, Tauri commands |
| `src/components/SettingsModal.tsx` (`DevicesTab`) | Settings › Devices |
| `crates/zima-link/src/mobile.rs` | The phone API (JSON in and out) used by Android and iOS |
| `crates/zima-link-ios`, `ios/` | iOS: C interface and the SwiftUI app |
| `zima-launcher`: `rust/zima-link-android`, `app/.../link` | Android: JNI layer, NsdManager, Devices screen, Share target |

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
